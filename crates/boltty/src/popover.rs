//! The popover: the one floating element under the palette, the menus, the agent picker, the completion list and the
//! find bar. A `card` box with the large radius, a one-device-pixel `border` edge and the popover shadow, drawn above
//! the window, placed next to what opened it and never over it, kept inside the window. While it is open the keyboard
//! stays in it (Tab and Shift+Tab walk only its controls); Esc closes it and gives the keyboard back to whatever had it
//! when it opened, and so does a click outside it.
//!
//! A window keeps one [`Popover`] (one popover is open at a time), opens it with [`Popover::open`] from an
//! [`Opener`], sends it its keys first ([`Popover::key`]) and draws it with [`Popover::element`] around the screen's
//! own content. Each floating screen has its own name in the control record, given at open, and its controls are
//! built under that name.
//!
//! gpui's `anchored` keeps an element on screen but, when it overflows, flips it onto the point it was anchored to,
//! which covers the opener; so the side is chosen here ([`place`]) from the opener's box, the popover's measured size
//! and the window, and gpui has no focus restore of its own, so the popover saves `Window::focused` at open.

use boltty_state::{
    keys::{Chord, Key, Mods},
    list_selection::{ListKey, ListSelection},
    themes::Colors,
};
use gpui::{
    AnyElement, App, Bounds, Display, Element, FocusHandle, GlobalElementId, InspectorElementId,
    InteractiveElement, IntoElement, KeyDownEvent, LayoutId, ParentElement, Pixels, Point,
    Position, Style, Styled, Window, deferred, div, point, px,
};

use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    control_record::Faults,
    controls::Kit,
    motion::{self, Curve},
    tokens as t,
};

/// How far (logical px) a popover starts back toward where it opens from, and ends after it closes.
const POPOVER_SHIFT: f32 = 4.0;

/// A box in logical pixels, from the window's top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub fn of(bounds: Bounds<Pixels>) -> Self {
        Area {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            w: f32::from(bounds.size.width),
            h: f32::from(bounds.size.height),
        }
    }

    fn right(self) -> f32 {
        self.x + self.w
    }

    fn bottom(self) -> f32 {
        self.y + self.h
    }

    fn logical(self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h]
    }
}

/// Which side of its opener a popover went to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Below,
    Above,
    Right,
    Left,
}

/// Where a popover goes: beside its opener (menus, the completion list, the find bar's own buttons), or centred
/// across the window with its top at `top` (a search-and-pick list such as the palette).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    Beside,
    Centred { top: f32 },
}

/// The popover's top-left corner for its size, next to the opener: below it when it fits, else above, else to its
/// right, else to its left, `POPOVER_OPENER_GAP` away, and slid along that side to stay `POPOVER_WINDOW_MARGIN` inside
/// the window. An opener that is a point (a right-click) is a corner instead, as in desktop menus: the popover starts at
/// it, or ends at it when the window has no room past it. A popover that fits on no side is only slid inside the
/// window, as near its opener as it can be, and may then cover it; the side named is the one with more room, below or
/// above.
pub fn place(opener: Area, size: (f32, f32), window: (f32, f32)) -> (f32, f32, Side) {
    let (gap, margin) = (t::POPOVER_OPENER_GAP, t::POPOVER_WINDOW_MARGIN);
    let (width, height) = size;
    let along_x = along(opener.x, opener.w, width, window.0);
    let along_y = along(opener.y, opener.h, height, window.1);
    let room_below = window.1 - margin - (opener.bottom() + gap);
    let room_above = opener.y - gap - margin;
    if height <= room_below {
        return (along_x, opener.bottom() + gap, Side::Below);
    }
    if height <= room_above {
        return (along_x, opener.y - gap - height, Side::Above);
    }
    if width <= window.0 - margin - (opener.right() + gap) {
        return (opener.right() + gap, along_y, Side::Right);
    }
    if width <= opener.x - gap - margin {
        return (opener.x - gap - width, along_y, Side::Left);
    }
    let side = if room_below >= room_above {
        Side::Below
    } else {
        Side::Above
    };
    (along_x, along_y, side)
}

/// Where along one axis a popover of `length` goes beside an opener at `start` of `size` on that axis: a point's far
/// side when there is room past it, else its near side; a box's start, slid inside the window.
fn along(start: f32, size: f32, length: f32, window: f32) -> f32 {
    let margin = t::POPOVER_WINDOW_MARGIN;
    if size == 0.0 && start + length > window - margin {
        return (start - length).max(margin);
    }
    slide(start, length, window)
}

/// Where along one axis a popover of `length` starting at `start` stays inside `0..window` with the margin: moved
/// back from the far edge, and never before the near margin.
fn slide(start: f32, length: f32, window: f32) -> f32 {
    let margin = t::POPOVER_WINDOW_MARGIN;
    start.min(window - margin - length).max(margin)
}

/// What opened a popover: the box it goes next to, and what gets the keyboard back.
#[derive(Clone, Debug, PartialEq)]
pub struct Opener {
    pub area: Area,
    /// The control that opened it, by id.
    pub control: Option<u32>,
    /// The pane that opened it (a right-click, or a key typed in the pane), by id.
    pub pane: Option<String>,
}

impl Opener {
    /// A control of the window, as last drawn; None when it is not drawn.
    pub fn control(kit: &Kit, screen: &'static str, id: u32) -> Option<Self> {
        Some(Opener {
            area: Area::of(kit.bounds_of(screen, id)?),
            control: Some(id),
            pane: None,
        })
    }

    /// The control that has the keyboard, if one has.
    pub fn focused_control(kit: &Kit, window: &Window) -> Option<Self> {
        let (_, id, bounds) = kit.focused_control(window)?;
        Some(Opener {
            area: Area::of(bounds),
            control: Some(id),
            pane: None,
        })
    }

    /// A point in a pane, such as where a right-click landed: a box of no size.
    pub fn point(at: Point<Pixels>, pane: String) -> Self {
        Opener {
            area: Area {
                x: f32::from(at.x),
                y: f32::from(at.y),
                ..Area::default()
            },
            control: None,
            pane: Some(pane),
        }
    }
}

struct Open {
    screen: &'static str,
    opener: Opener,
    placement: Placement,
    /// What had the keyboard when the popover opened.
    give_back: Option<FocusHandle>,
    /// The popover's own focus, which it holds until a control of its own takes the keyboard.
    focus: FocusHandle,
    /// The selected row of the list it shows, if it shows one.
    list: ListSelection,
}

/// `card`, drawn over other parts of the window, with the mouse kept to itself: a press, a middle click or the wheel
/// on it never reaches what lies under it (a pane would paste the primary selection). For the cards that
/// are no popover. The planted fault `card-lets-mouse-through` leaves it open.
pub fn keeps_mouse<E: InteractiveElement>(card: E) -> E {
    if crate::control_record::Faults::from_environment().is("card-lets-mouse-through") {
        return card;
    }
    card.occlude()
}

/// The window's popover: closed, or one screen open.
#[derive(Default)]
pub struct Popover {
    open: Option<Open>,
    /// The popover last closed, drawn while it fades out; it takes no key and no pointer.
    closing: Option<Open>,
    /// The closing popover's fade has drawn its last frame.
    faded: std::cell::Cell<bool>,
}

impl Popover {
    /// Opens a screen's popover and takes the keyboard. A popover opened over another one replaces it and keeps what
    /// the first one would give the keyboard back to.
    pub fn open(
        &mut self,
        screen: &'static str,
        opener: Opener,
        placement: Placement,
        window: &mut Window,
        cx: &mut App,
    ) {
        let give_back = match self.open.take() {
            Some(open) => open.give_back,
            None => window.focused(cx),
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.closing = None;
        self.open = Some(Open {
            screen,
            opener,
            placement,
            give_back,
            focus,
            list: ListSelection::default(),
        });
    }

    /// The open popover's list now holds `len` rows, with its first row selected: a screen calls this when it opens
    /// and after each change to what the list holds (a keystroke that filters it). A menu, which opens with no row
    /// selected, calls [`Popover::resize_list`] instead.
    pub fn restart_list(&mut self, len: usize) {
        if let Some(open) = self.open.as_mut() {
            open.list = ListSelection::first_of(len);
        }
    }

    /// The open popover's list now holds `len` rows; the selection stays where it was, or on the new last row.
    pub fn resize_list(&mut self, len: usize) {
        if let Some(open) = self.open.as_mut() {
            open.list.resize(len);
        }
    }

    /// Selects a row of the open popover's list: as the pointer resting on it does in a search-and-pick list, or for a
    /// list that starts elsewhere than its first row. A row past the end selects nothing.
    pub fn select_row(&mut self, row: usize) {
        if let Some(open) = self.open.as_mut() {
            open.list.select(row);
        }
    }

    /// The selected row of the open popover's list.
    pub fn selected_row(&self) -> Option<usize> {
        self.open.as_ref().and_then(|open| open.list.selected())
    }

    /// A key for the open popover's list: the arrows, Home and End move its selection, Enter picks the selected row.
    /// [`ListKey::Ignored`] while closed. The screen acts on a pick (and usually closes the popover).
    pub fn list_key(&mut self, chord: Chord) -> ListKey {
        self.open
            .as_mut()
            .map_or(ListKey::Ignored, |open| open.list.key(chord))
    }

    /// As [`Popover::list_key`], under a field: Home and End are the field's while it holds text, and Ctrl+Home and
    /// Ctrl+End reach the list's ends always.
    pub fn list_key_under(&mut self, chord: Chord, field_empty: bool) -> ListKey {
        let ends = matches!(chord.key, Key::Home | Key::End);
        if ends && chord.mods == Mods::CTRL {
            return self.list_key(Chord::new(Mods::NONE, chord.key));
        }
        if ends && !field_empty {
            return ListKey::Ignored;
        }
        self.list_key(chord)
    }

    /// The popover's own focus, while it is open.
    pub fn own_focus(&self) -> Option<FocusHandle> {
        self.open.as_ref().map(|open| open.focus.clone())
    }

    /// Closes the popover and gives the keyboard back to what had it at open. False when none was open.
    pub fn close(&mut self, kit: &Kit, window: &mut Window, cx: &mut App) -> bool {
        let Some(mut open) = self.open.take() else {
            return false;
        };
        // The keyboard goes back to the control that had it at open; when none had (the pane had it, or nothing),
        // to the control that opened the popover, so Tab goes on from there. A popover a pane opened (a right-click,
        // a key typed there) gives the keyboard back to what had it, that pane.
        let back = open.give_back.take().filter(|handle| open.opener.control.is_none() || kit.is_control(handle));
        let back = back.or_else(|| {
            let id = open.opener.control?;
            let area = open.opener.area;
            kit.control_focus(id, |bounds| Area::of(bounds) == area)
        });
        if let Some(handle) = back
            && !kit.record().faults().esc_loses_focus()
        {
            window.focus(&handle, cx);
        }
        self.closing = Some(open);
        self.faded.set(false);
        true
    }

    /// Whether the popover drawn is still fading in or out.
    pub fn moving(&self) -> bool {
        self.drawn_screen()
            .and_then(|screen| motion::peek("popover", screen))
            .is_some_and(|sample| !sample.done)
    }

    /// The open popover's screen name.
    pub fn screen(&self) -> Option<&'static str> {
        self.open.as_ref().map(|open| open.screen)
    }

    /// The screen to draw: the open popover's, or the one fading out after it closed until its fade has ended.
    pub fn drawn_screen(&self) -> Option<&'static str> {
        self.screen().or_else(|| {
            self.closing
                .as_ref()
                .filter(|_| !self.faded.get())
                .map(|closing| closing.screen)
        })
    }

    /// What opened the open popover.
    pub fn opener(&self) -> Option<&Opener> {
        self.open.as_ref().map(|open| &open.opener)
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Whether the popover's own focus has the keyboard (none of its controls has it yet).
    pub fn holds_keyboard(&self, window: &Window) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| open.focus.is_focused(window))
    }

    /// The popover itself takes the keyboard back from a control of its own, as after a click on one of its buttons.
    pub fn take_keyboard(&self, window: &mut Window, cx: &mut App) {
        if let Some(open) = &self.open {
            window.focus(&open.focus, cx);
        }
    }

    /// Whether what is typed belongs to the popover's field `field`: the popover itself has the keyboard, or the field
    /// has it, as after a click in it. The planted fault `field-click-drops-keys` counts only the popover itself.
    pub fn takes_typing(&self, kit: &Kit, field: u32, window: &Window) -> bool {
        self.holds_keyboard(window)
            || (!kit.record().faults().is("field-click-drops-keys")
                && self.screen().is_some_and(|screen| {
                    kit.focused_control(window).is_some_and(|(on, id, _)| on == screen && id == field)
                }))
    }

    /// The window's keys go here first while a popover is open: Esc closes it; Tab and Shift+Tab walk its controls
    /// and wrap, never leaving it. True when the key was one of these.
    pub fn key(&mut self, chord: Chord, kit: &Kit, window: &mut Window, cx: &mut App) -> bool {
        if self.open.is_none() || chord.mods.ctrl || chord.mods.alt {
            return false;
        }
        match chord.key {
            Key::Escape => self.close(kit, window, cx),
            Key::Tab => {
                if !kit.focus_step(!chord.mods.shift, window, cx) {
                    kit.focus_first_control(window, cx);
                }
                true
            }
            _ => false,
        }
    }

    /// The open popover around a screen's content, drawn above the window; None while closed. `keys` takes the keys
    /// the popover's own focus gets (a list's arrows and Enter before a row has the keyboard); `dismiss` runs on a
    /// press outside the popover and should close it.
    pub fn element(
        &self,
        kit: &Kit,
        colors: &Colors,
        content: impl IntoElement,
        keys: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
        dismiss: impl Fn(&mut Window, &mut App) + 'static,
        window: &Window,
    ) -> Option<AnyElement> {
        let (open, closing) = match (&self.open, &self.closing) {
            (Some(open), _) => (open, false),
            (None, Some(closing)) if !self.faded.get() => (closing, true),
            _ => return None,
        };
        let faults = kit.record().faults();
        // Opening fades in on the rulebook's curve; closing is faster and even (the planted `menu-out-slow` closes on
        // the opening's curve).
        let how = if closing && !faults.is("menu-out-slow") {
            kit.moves(motion::MENU_CLOSE_MS, Curve::Linear, window)
        } else {
            kit.moves(t::MOTION_FAST_MS, Curve::Ease, window)
        };
        let target = if closing { 0.0 } else { 1.0 };
        let sample = motion::drive("popover", open.screen, Some(0.0), target, how);
        let shift = POPOVER_SHIFT * (1.0 - sample.value);
        // The planted `menu-scaled` fault grows the popover from 0.96 while it opens, as the record says.
        let scale = if faults.is("menu-scaled") {
            0.96 + 0.04 * sample.value
        } else {
            1.0
        };
        let mut fields = serde_json::Map::new();
        fields.insert("opacity".into(), serde_json::json!(sample.value));
        fields.insert("offset".into(), serde_json::json!(shift));
        fields.insert("scale".into(), serde_json::json!(scale));
        kit.record().motion("popover", open.screen, sample, fields);
        // The fade's last frame draws nothing: its line above holds the final values, and with nothing of the
        // popover painted the record shows its screen closed, so no further frame is needed to say so. (The planted
        // `close-fade-keeps-last-frame` fault still draws that frame at opacity 0, recorded open.)
        if closing && sample.done {
            self.faded.set(true);
            if !faults.is("close-fade-keeps-last-frame") {
                return None;
            }
        }
        if !closing {
            kit.trap(open.screen);
        }
        let shadow = t::SHADOW_POPOVER;
        let mut card = div();
        if !closing {
            card = keeps_mouse(card.track_focus(&open.focus));
        }
        let card = card
            .flex()
            .flex_col()
            .rounded_surface(kit.record(), "popover", t::RADIUS_LARGE)
            .border(px(t::hairline(window.scale_factor())))
            .border_color(paint(colors.border, 1.0))
            .bg(paint(colors.card, 1.0))
            .shadow(vec![gpui::BoxShadow {
                color: paint(shadow.color(), 1.0).into(),
                offset: point(px(0.0), px(shadow.offset_y)),
                blur_radius: px(shadow.sigma()),
                spread_radius: px(0.0),
                inset: false,
            }])
            .child(content);
        // A closing popover only fades: keys and presses go to what lies under it.
        let card = if closing {
            card
        } else {
            card.on_key_down(move |event, window, cx| keys(event, window, cx))
                .on_mouse_down_out(move |_, window, cx| dismiss(window, cx))
        };
        // The measuring child is the wrapper's, which has no edge of its own, so it measures the card's outer box.
        let measured =
            div()
                .relative()
                .opacity(sample.value)
                .child(card)
                .child(kit.record().popover(
                    open.screen,
                    open.opener.area.logical(),
                    open.opener.control,
                    open.opener.pane.clone(),
                ));
        let placed = Placed {
            opener: open.opener.area,
            placement: open.placement,
            faults: kit.record().faults(),
            shift,
            child: measured.into_any_element(),
        };
        Some(deferred(placed).priority_auto().into_any_element())
    }
}

/// An invisible box with the popover's shadow, drawn in every frame of the window. The first shadow a window draws costs
/// about 60 ms on a software renderer (llvmpipe builds the shadow shader's code on its first draw), so without this the
/// first popover opened took 72 to 76 ms to show instead of 7 to 9; this moves that cost to the window's first frame.
pub fn shadow_warmup() -> AnyElement {
    let shadow = t::SHADOW_POPOVER;
    div()
        .absolute()
        .top_0()
        .left_0()
        .size(px(t::BORDER_WIDTH))
        .shadow(vec![gpui::BoxShadow {
            color: paint(shadow.color(), 0.0).into(),
            offset: point(px(0.0), px(shadow.offset_y)),
            blur_radius: px(shadow.sigma()),
            spread_radius: px(0.0),
            inset: false,
        }])
        .into_any_element()
}

/// Lays its child out at its own size, then moves it to where [`place`] (or the centred placement) puts it, on whole
/// device pixels.
struct Placed {
    opener: Area,
    placement: Placement,
    faults: Faults,
    /// How far (logical px) the popover is drawn back toward where it opens from while it fades in or out.
    shift: f32,
    child: AnyElement,
}

impl Placed {
    /// The child's top-left corner in the window for its laid-out size.
    fn origin(&self, size: (f32, f32), window: (f32, f32)) -> (f32, f32) {
        if self.faults.popover_over_opener() {
            return (self.opener.x, self.opener.y);
        }
        let shift = self.shift;
        match self.placement {
            Placement::Beside => {
                let (x, y, side) = place(self.opener, size, window);
                match side {
                    Side::Below => (x, y - shift),
                    Side::Above => (x, y + shift),
                    Side::Right => (x - shift, y),
                    Side::Left => (x + shift, y),
                }
            }
            // A list centred across the window opens from above.
            Placement::Centred { top } => (
                slide((window.0 - size.0) / 2.0, size.0, window.0),
                top - shift,
            ),
        }
    }
}

impl IntoElement for Placed {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Placed {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        let style = Style {
            position: Position::Absolute,
            display: Display::Flex,
            ..Style::default()
        };
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        child: &mut LayoutId,
        window: &mut Window,
        cx: &mut App,
    ) {
        let laid_out = window.layout_bounds(*child);
        let viewport = window.viewport_size();
        let (x, y) = self.origin(
            (
                f32::from(laid_out.size.width),
                f32::from(laid_out.size.height),
            ),
            (f32::from(viewport.width), f32::from(viewport.height)),
        );
        let scale = window.scale_factor();
        let whole = |value: f32| (value * scale).round() / scale;
        let offset = point(px(whole(x)), px(whole(y))) - bounds.origin;
        window.with_element_offset(offset, |window| self.child.prepaint(window, cx));
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _child: &mut LayoutId,
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gate's window: 1200 x 800 logical px. Gap 4 and margin 8 are the tokens' values.
    const WINDOW: (f32, f32) = (1200.0, 800.0);

    fn area(x: f32, y: f32, w: f32, h: f32) -> Area {
        Area { x, y, w, h }
    }

    #[test]
    fn a_popover_goes_below_its_opener_when_it_fits() {
        assert_eq!(
            place(area(100.0, 10.0, 28.0, 28.0), (236.0, 100.0), WINDOW),
            (100.0, 42.0, Side::Below)
        );
    }

    #[test]
    fn with_no_room_below_it_goes_above() {
        // Below would start at 760 + 28 + 4 = 792, leaving 0 of the 100 it needs before the margin.
        assert_eq!(
            place(area(100.0, 760.0, 28.0, 28.0), (236.0, 100.0), WINDOW),
            (100.0, 656.0, Side::Above)
        );
    }

    #[test]
    fn near_the_right_edge_it_slides_left_to_stay_inside() {
        // 1200 - 8 - 236 = 956.
        assert_eq!(
            place(area(1180.0, 10.0, 10.0, 10.0), (236.0, 100.0), WINDOW),
            (956.0, 24.0, Side::Below)
        );
    }

    #[test]
    fn too_tall_for_above_or_below_it_goes_beside() {
        // Below has 800 - 8 - 412 = 380, above 380 - 4 - 8 = 368: neither holds 500. Right of 628 + 4 = 632 there is
        // 560; it slides up to 800 - 8 - 500 = 292.
        assert_eq!(
            place(area(600.0, 380.0, 28.0, 28.0), (200.0, 500.0), WINDOW),
            (632.0, 292.0, Side::Right)
        );
        // Against the right edge it goes left: 1150 - 4 - 200 = 946.
        assert_eq!(
            place(area(1150.0, 380.0, 28.0, 28.0), (200.0, 500.0), WINDOW),
            (946.0, 292.0, Side::Left)
        );
    }

    #[test]
    fn a_right_click_in_the_bottom_right_corner_opens_up_and_left() {
        // The point 1170, 760; the menu 236 x 140 fits neither below (800 - 8 - 764 = 28) nor right of it
        // (1170 + 236 > 1200 - 8), so it ends at the point: 1170 - 236 = 934, 760 - 4 - 140 = 616.
        let (x, y, side) = place(area(1170.0, 760.0, 0.0, 0.0), (236.0, 140.0), WINDOW);
        assert_eq!((x, y, side), (934.0, 616.0, Side::Above));
        assert!(y + 140.0 <= 760.0, "clear of the point it opened at");
        assert!(x + 236.0 <= 1170.0, "left of the point it opened at");
    }

    #[test]
    fn a_popover_larger_than_the_window_is_kept_at_its_top_left_margin() {
        assert_eq!(
            place(area(600.0, 300.0, 28.0, 28.0), (1300.0, 900.0), WINDOW),
            (8.0, 8.0, Side::Below)
        );
    }
}
