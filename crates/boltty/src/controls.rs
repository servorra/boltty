//! The window's controls: buttons, icon buttons, chips, tabs, switches, fields, menu items, list rows and segmented
//! switchers, built by this one module so that every control of a kind has one height, one radius and one look per
//! state, and answers the pointer and the keyboard the same way. Screens never draw a control by hand.
//!
//! A screen describes a control with [`Control`] and hands it to [`Kit::build`]. The kit gives it its state's look
//! (the design rulebook's states table: rest, hover, pressed, keyboard focus, disabled) and its behaviour:
//! - it fires on release inside, through gpui's click, which a release outside cancels; Enter and Space fire the
//!   focused control the same way;
//! - Tab and Shift+Tab reach every enabled control in the order the screen builds them, which is reading order (of
//!   a set of theme cards, only the one that holds the set's place);
//! - the arrows move within a group (a menu, a list, a segmented switcher);
//! - keyboard focus is drawn only after keyboard input, never after a click;
//! - a pointer click leaves the keyboard where it was (with the pane), except on a field or a menu item, which take
//!   it ([`Kind::takes_focus_on_click`]).
//!
//! Every control is wrapped by the control record ([`ControlRecord::wrap`]), so the gates list each one with its
//! painted box, hit box and state. The element that takes the clicks is the one the record wraps, and it fills the
//! wrapper, as the record's rule asks.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

use boltty_state::themes::{Color, Colors};
use gpui::{
    AnyElement, App, AppContext, Bounds, Context, CursorStyle, ElementId, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, px, svg,
};

/// A control's tooltip: its words in a small card in the window's own colours (background, foreground, border).
struct Tip {
    text: SharedString,
    colors: (Color, Color, Color),
    /// The window's record, for the card's `tooltip` surface line.
    record: ControlRecord,
}

impl Render for Tip {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (background, foreground, edge) = self.colors;
        let radius = t::radius(t::RADIUS_SMALL, window.scale_factor());
        // The surface line measures the borderless wrapper: the card's outer box, border included.
        div()
            .relative()
            .child(
                div()
                    .px(px(t::SPACE_8))
                    .py(px(t::SPACE_4))
                    .rounded(px(t::painted(radius, t::RADIUS_SMALL)))
                    .border(px(t::BORDER_WIDTH))
                    .border_color(paint(edge, 1.0))
                    .bg(paint(background, 1.0))
                    .text_color(paint(foreground, 1.0))
                    .text_size(px(t::TEXT_DESCRIPTION))
                    .font_family(interface_font())
                    .child(self.text.clone()),
            )
            .child(self.record.surface("tooltip", radius))
    }
}

pub use crate::control_look::Kind;
use crate::{
    control_look::{Pointer, State, border, fill, hover_progress, paint, ring_width, with_alpha},
    control_record::{ControlRecord, ControlSpec, Part, Via, cursor_name},
    icons::Icon,
    theme_card, tokens as t,
};

/// The interface font when the config names none: Inter, bundled with the window.
pub const DEFAULT_INTERFACE_FONT: &str = "Inter";

thread_local! {
    /// The interface font the window draws its menus, tabs, bars and Settings with. gpui draws on one thread, and
    /// text in free functions and closures that have no context reads it too, so it lives here rather than in a
    /// gpui global.
    static INTERFACE_FONT: RefCell<SharedString> =
        const { RefCell::new(SharedString::new_static(DEFAULT_INTERFACE_FONT)) };
}

/// The interface font now: the config's `ui_font_family`, else Inter.
pub fn interface_font() -> SharedString {
    INTERFACE_FONT.with(|font| font.borrow().clone())
}

/// Sets the interface font; the window draws with it from its next frame.
pub fn set_interface_font(family: SharedString) {
    INTERFACE_FONT.with(|font| *font.borrow_mut() = family);
}

/// The direction the arrows move in within a group: menus and lists go down, switchers across.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

impl Axis {
    fn name(self) -> &'static str {
        match self {
            Axis::Vertical => "vertical",
            Axis::Horizontal => "horizontal",
        }
    }

    /// One step back (-1) or forward (1) for an arrow key along this axis; other keys do not move.
    fn step(self, key: &str) -> Option<isize> {
        match (self, key) {
            (Axis::Vertical, "up") | (Axis::Horizontal, "left") => Some(-1),
            (Axis::Vertical, "down") | (Axis::Horizontal, "right") => Some(1),
            _ => None,
        }
    }
}

/// Controls the arrow keys move between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: &'static str,
    pub axis: Axis,
}

impl Group {
    pub const fn vertical(name: &'static str) -> Self {
        Group {
            name,
            axis: Axis::Vertical,
        }
    }

    pub const fn horizontal(name: &'static str) -> Self {
        Group {
            name,
            axis: Axis::Horizontal,
        }
    }
}

/// What a control does when it fires.
pub type Action = Rc<dyn Fn(&mut Window, &mut App)>;

/// One control, as a screen describes it.
pub struct Control {
    id: u32,
    kind: Kind,
    /// The text shown, and the control's name in the record; an icon button's label is only its name.
    label: SharedString,
    icon: Option<Icon>,
    enabled: bool,
    primary: bool,
    /// A tab's active state, a switch's value, a segment's selection.
    checked: Option<bool>,
    group: Option<Group>,
    /// A shortcut shown at a row's right end.
    keys: Option<SharedString>,
    /// A muted word at a menu item's right end, in the interface font: "default" beside a style.
    detail: Option<SharedString>,
    /// A row's width is its container's; other kinds size to their content unless given one.
    width: Option<f32>,
    /// A field's text and caret, drawn by its owner.
    content: Option<AnyElement>,
    /// Something at the control's right end, inside it: a tab's close button.
    trailing: Option<AnyElement>,
    /// A row of a tree: how deep it sits, and its chevron (open or closed) for a folder, none for a file, whose
    /// chevron's room stays so names line up.
    tree: Option<(usize, Option<bool>)>,
    /// A tree row's indent a level, and where the element its hierarchy lines end at leaves its box: a folder's
    /// chevron, a file's name.
    tree_anchor: Option<(f32, crate::tree_lines::Slot)>,
    /// The focus of an owner that handles the control's keys itself (a field's editor).
    focus: Option<FocusHandle>,
    action: Option<Action>,
    /// Set for a control inside another control (a tab's close): its press stays with it and never reaches what
    /// holds it (the tab's press would start a drag), and the value says whether Tab reaches it (not while it is
    /// kept hidden with its room reserved, as on an inactive tab).
    inside: Option<bool>,
    /// A height other than the kind's: the side column's filter field and tab rows.
    height: Option<f32>,
    /// A list row that stands for a tab (the side column's): its active state is the active tab's pill, and its
    /// trailing close button shows over its right end only under the pointer or the keyboard.
    tab_row: bool,
    /// The control may be narrower than its label in a narrow column: its label is cut with an ellipsis.
    shrinks: bool,
    /// A segment of a switcher in a narrow column: padded by `SPACE_6` at its sides instead of `SPACE_8`.
    narrow: bool,
    /// Something before the label, inside the control: a top tab's state dot.
    leading: Option<AnyElement>,
    /// A field's text as typed, for the record.
    field_text: Option<String>,
    /// A slider's value and range: `[value, min, max]`.
    slider: Option<[f64; 3]>,
    /// The control sits in a body that scrolls (a Settings page): the record says whether it is in view.
    scrolls: bool,
    /// Words shown in a small card while the pointer rests on the control; the record writes them as `tooltip`.
    tooltip: Option<SharedString>,
    /// A theme card's miniature and mark, drawn in place of a label.
    card: Option<theme_card::Face>,
    /// Whether Tab reaches the control; false for the cards of a set but one, which the arrows move between.
    tab_stop: bool,
}

impl Control {
    pub fn new(kind: Kind, id: u32, label: impl Into<SharedString>) -> Self {
        Control {
            id,
            kind,
            label: label.into(),
            icon: None,
            enabled: true,
            primary: false,
            checked: if kind == Kind::Switch {
                Some(false)
            } else {
                None
            },
            group: None,
            keys: None,
            detail: None,
            width: None,
            content: None,
            trailing: None,
            tree: None,
            tree_anchor: None,
            focus: None,
            action: None,
            inside: None,
            height: None,
            tab_row: false,
            shrinks: false,
            narrow: false,
            leading: None,
            field_text: None,
            slider: None,
            scrolls: false,
            tooltip: None,
            card: None,
            tab_stop: true,
        }
    }

    /// The miniature and mark of a theme card.
    #[must_use]
    pub fn card(mut self, face: theme_card::Face) -> Self {
        self.card = Some(face);
        self
    }

    /// Whether Tab reaches the control (the one card of a set that holds its place in the Tab order).
    #[must_use]
    pub fn tab_stop(mut self, reached: bool) -> Self {
        self.tab_stop = reached;
        self
    }

    /// Words shown under the pointer while it rests on the control.
    #[must_use]
    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// A slider's value within `min..=max`: the knob's place along the track, written to the record.
    #[must_use]
    pub fn slider(mut self, value: f64, min: f64, max: f64) -> Self {
        self.slider = Some([value, min, max]);
        self
    }

    /// The control lies in a body that scrolls, so the record writes whether its whole box is in view.
    #[must_use]
    pub fn scrolls(mut self) -> Self {
        self.scrolls = true;
        self
    }

    #[must_use]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// The row stands for a tab: it is drawn active as the active tab is, and its close button shows only under the
    /// pointer or the keyboard.
    #[must_use]
    pub fn tab_row(mut self) -> Self {
        self.tab_row = true;
        self
    }

    /// The control gives way to a narrow column: never wider than its container, its label cut to fit.
    #[must_use]
    pub fn shrinks(mut self) -> Self {
        self.shrinks = true;
        self
    }

    /// A segment padded for a switcher in a narrow column.
    #[must_use]
    pub fn narrow(mut self) -> Self {
        self.narrow = true;
        self
    }

    #[must_use]
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// A field's text as typed now, written to the record as `field_text`.
    #[must_use]
    pub fn field_text(mut self, text: impl Into<String>) -> Self {
        self.field_text = Some(text.into());
        self
    }

    /// The control's height: its own where it sets one, else its kind's.
    fn own_height(&self) -> f32 {
        self.height.unwrap_or_else(|| self.kind.height())
    }

    /// The control sits inside another control; `reachable`: whether Tab reaches it now.
    #[must_use]
    pub fn inside(mut self, reachable: bool) -> Self {
        self.inside = Some(reachable);
        self
    }

    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// The primary button of a dialog.
    #[must_use]
    pub fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    #[must_use]
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    #[must_use]
    pub fn group(mut self, group: Group) -> Self {
        self.group = Some(group);
        self
    }

    #[must_use]
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }

    /// A muted word at the row's right end, written to the record as `detail`.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    #[must_use]
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    #[must_use]
    pub fn tree(mut self, depth: usize, chevron: Option<bool>) -> Self {
        self.tree = Some((depth, chevron));
        self
    }

    /// A tree row under hierarchy lines: `indent` px a level, and its anchor's box left in `anchor`.
    #[must_use]
    pub fn tree_anchor(mut self, indent: f32, anchor: crate::tree_lines::Slot) -> Self {
        self.tree_anchor = Some((indent, anchor));
        self
    }

    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }

    #[must_use]
    pub fn focus(mut self, focus: FocusHandle) -> Self {
        self.focus = Some(focus);
        self
    }

    #[must_use]
    pub fn on_click(mut self, action: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.action = Some(Rc::new(action));
        self
    }
}

/// The elements a screen hands a control to hold, taken out of the [`Control`] so its description can be borrowed
/// while they are placed.
struct Inside {
    content: Option<AnyElement>,
    trailing: Option<AnyElement>,
    leading: Option<AnyElement>,
}

/// What a control keeps from frame to frame.
struct Kept {
    focus: FocusHandle,
    /// When the pointer came over it; `None` while it is elsewhere.
    hover_since: Option<Instant>,
    /// The left button went down on it and has not come up yet.
    pressed: bool,
}

/// The focus handles of each group's enabled controls in the frame being built, in build order.
type Groups = Rc<RefCell<BTreeMap<(&'static str, &'static str), Vec<FocusHandle>>>>;

/// An enabled control Tab reaches: its screen and id, and its box as last drawn.
struct Stop {
    screen: &'static str,
    id: u32,
    focus: FocusHandle,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// Builds a window's controls. One per window, cloned freely: the clones share the record and the frame's groups.
#[derive(Clone)]
pub struct Kit {
    record: ControlRecord,
    colors: Colors,
    /// Animations on (the config's `animations`); off, hover shows at once.
    motion: bool,
    groups: Groups,
    /// Enabled controls built so far in this frame: their places in the Tab order.
    tab_stops: Rc<Cell<usize>>,
    /// The frame's controls that Tab reaches, with their drawn boxes, for walking them in reading order.
    stops: Rc<RefCell<Vec<Stop>>>,
    /// The screen of the open popover, set while it is drawn: Tab, Shift+Tab and Ctrl+F6 then stay among its
    /// controls.
    trap: Rc<Cell<Option<&'static str>>>,
    /// The trapped screen scrolls: Tab walks its controls in the order they were built, since their drawn boxes
    /// move with the scroll and a control scrolled out above would sort before the screen's fixed header.
    build_order: Rc<Cell<bool>>,
}

impl Kit {
    pub fn new(record: ControlRecord, colors: Colors, motion: bool) -> Self {
        Kit {
            record,
            colors,
            motion,
            groups: Rc::default(),
            tab_stops: Rc::default(),
            stops: Rc::default(),
            trap: Rc::default(),
            build_order: Rc::default(),
        }
    }

    pub fn record(&self) -> &ControlRecord {
        &self.record
    }

    /// Whether animations are on (the config's `animations`); off is reduced motion.
    pub fn motion(&self) -> bool {
        self.motion
    }

    pub fn set_colors(&mut self, colors: Colors) {
        self.colors = colors;
    }

    /// Animations on or off, as the config's `animations` changes while the window is open.
    pub fn set_motion(&mut self, motion: bool) {
        self.motion = motion;
    }

    /// Called at the start of every frame the window draws, before any control is built.
    pub fn begin_frame(&self) {
        self.record.begin_frame();
        self.begin_own_frame();
    }

    /// As [`Kit::begin_frame`] for a kit of a view drawn inside another's frame, which has begun the record's: only
    /// this kit's own groups and stops start again.
    pub fn begin_own_frame(&self) {
        self.groups.borrow_mut().clear();
        self.tab_stops.set(0);
        self.stops.borrow_mut().clear();
        self.trap.set(None);
        self.build_order.set(false);
    }

    /// Keeps the keyboard's walk among one screen's controls for this frame: the open popover's.
    pub fn trap(&self, screen: &'static str) {
        self.trap.set(Some(screen));
        self.build_order.set(false);
    }

    /// Keeps the keyboard's walk among the controls of a screen whose body scrolls, in the order they were built
    /// (which is the screen's reading order however far it is scrolled).
    pub fn trap_in_build_order(&self, screen: &'static str) {
        self.trap.set(Some(screen));
        self.build_order.set(true);
    }

    /// The box a control of the window was last drawn in, if Tab reaches it.
    pub fn bounds_of(&self, screen: &'static str, id: u32) -> Option<Bounds<Pixels>> {
        self.stops
            .borrow()
            .iter()
            .find(|stop| stop.screen == screen && stop.id == id)
            .and_then(|stop| stop.bounds.get())
    }

    /// The control that has the keyboard: its screen, id and last drawn box.
    pub fn focused_control(&self, window: &Window) -> Option<(&'static str, u32, Bounds<Pixels>)> {
        let stops = self.stops.borrow();
        let stop = stops.iter().find(|stop| stop.focus.is_focused(window))?;
        Some((stop.screen, stop.id, stop.bounds.get()?))
    }

    /// Whether the keyboard is on one of a group's controls built so far in this frame. Unlike `focused_control`, it
    /// answers during the frame that builds them, before any is drawn.
    pub fn group_has_focus(&self, screen: &'static str, group: Group, window: &Window) -> bool {
        self.groups
            .borrow()
            .get(&(screen, group.name))
            .is_some_and(|handles| handles.iter().any(|handle| handle.is_focused(window)))
    }

    /// Gives the keyboard to a group's control by its place among the group's enabled controls.
    pub fn focus_in_group(
        &self,
        screen: &'static str,
        group: Group,
        index: usize,
        window: &mut Window,
        cx: &mut App,
    ) {
        let handle = self
            .groups
            .borrow()
            .get(&(screen, group.name))
            .and_then(|handles| handles.get(index).cloned());
        if let Some(handle) = handle {
            window.focus(&handle, cx);
        }
    }

    /// The controls Tab reaches, in reading order: by the centre line of their drawn box, then its left, as a reader
    /// scans the window. The centre, not the top, so controls of different heights side by side (a title bar's field,
    /// its buttons and a tab's inline close) read as one line. A control not drawn yet goes last.
    fn reading_order(&self) -> Vec<FocusHandle> {
        let stops = self.stops.borrow();
        let trap = self.trap.get();
        let mut placed: Vec<(f32, f32, &FocusHandle)> = stops
            .iter()
            .filter(|stop| trap.is_none_or(|screen| stop.screen == screen))
            .map(|stop| {
                let at = stop.bounds.get().map_or((f32::MAX, f32::MAX), |b| {
                    (
                        (f32::from(b.origin.y) + f32::from(b.size.height) / 2.0).round(),
                        f32::from(b.origin.x).round(),
                    )
                });
                (at.0, at.1, &stop.focus)
            })
            .collect();
        if !self.build_order.get() {
            placed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        }
        placed
            .into_iter()
            .map(|(_, _, focus)| focus.clone())
            .collect()
    }

    /// Whether a control of the window has the keyboard.
    pub fn has_focus(&self, window: &Window) -> bool {
        self.stops
            .borrow()
            .iter()
            .any(|stop| stop.focus.is_focused(window))
    }

    /// Gives the keyboard to the first control in reading order (Ctrl+F6 from a pane). False when there is none.
    pub fn focus_first_control(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some(first) = self.reading_order().into_iter().next() else {
            return false;
        };
        window.focus(&first, cx);
        true
    }

    /// Tab or Shift+Tab among the controls, wrapping at either end. False when no control has the keyboard.
    pub fn focus_step(&self, forward: bool, window: &mut Window, cx: &mut App) -> bool {
        let order = self.reading_order();
        let Some(index) = order.iter().position(|focus| focus.is_focused(window)) else {
            return false;
        };
        let next = if forward {
            (index + 1) % order.len()
        } else {
            (index + order.len() - 1) % order.len()
        };
        window.focus(&order[next], cx);
        true
    }

    /// Gives the keyboard to the first enabled control of a group, as Down or Right does from no focus.
    pub fn focus_first(
        &self,
        screen: &'static str,
        group: Group,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.focus_in_group(screen, group, 0, window, cx);
    }

    /// The control, drawn in its state and wired to the pointer and the keyboard.
    pub fn build(
        &self,
        screen: &'static str,
        control: Control,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // Keyed apart from the body's own element id, whose element state gpui keeps under that id.
        let kept = window.use_keyed_state(
            ElementId::NamedChild(
                Arc::new(ElementId::NamedInteger(
                    screen.into(),
                    u64::from(control.id),
                )),
                "kept".into(),
            ),
            cx,
            |_, cx| Kept {
                focus: cx.focus_handle(),
                hover_since: None,
                pressed: false,
            },
        );
        let (own_focus, hover_since, pressed) = {
            let kept = kept.read(cx);
            (kept.focus.clone(), kept.hover_since, kept.pressed)
        };
        let focus = control.focus.clone().unwrap_or(own_focus);
        let keyboard_focus = focus.is_focused(window) && window.last_input_was_keyboard();
        let pointer = match (hover_since.is_some(), pressed) {
            (false, _) => Pointer::Away,
            (true, false) => Pointer::Over,
            (true, true) => Pointer::PressingOver,
        };
        let state = State::of(control.enabled, pointer, keyboard_focus);
        let hover = match hover_since {
            Some(since) if state == State::Hover => {
                let progress = hover_progress(since.elapsed().as_secs_f32() * 1000.0, self.motion);
                if progress < 1.0 {
                    window.request_animation_frame();
                }
                progress
            }
            _ => 1.0,
        };
        let scale = window.scale_factor();
        let cursor = self.cursor_of(&control);
        let spec = ControlSpec {
            screen,
            id: control.id,
            kind: control.kind.name(),
            label: control.label.to_string(),
            enabled: control.enabled,
            group: control.group.map(|group| group.name),
            axis: control.group.map(|group| group.axis.name()),
            checked: control.checked,
            primary: control.primary,
            focus: Some(focus.clone()),
            field_text: control.field_text.clone(),
            keys: control.keys.as_ref().map(ToString::to_string),
            detail: control.detail.as_ref().map(ToString::to_string),
            slider: control.slider,
            scrolls: control.scrolls,
            cursor: cursor_name(cursor),
            tooltip: control.tooltip.as_ref().map(ToString::to_string),
            saved: control
                .card
                .as_ref()
                .map(|card| card.mark == theme_card::Mark::Saved),
            // The planted `helpwin-square-corners` records the help window's controls at Default's radius.
            radius: if screen == "help-window" && self.record.faults().is("helpwin-square-corners") {
                control.kind.radius()
            } else {
                control.kind.corner(control.own_height(), control.width, scale)
            },
            shrinks: control.shrinks,
        };
        let mut control = control;
        let field_content = Inside {
            content: control.content.take(),
            trailing: control.trailing.take(),
            leading: control.leading.take(),
        };
        // A tab shows its trailing close button while it is active, under the pointer, or holding the keyboard
        // (itself or the button); elsewhere the button's room stays, so no tab moves when another changes state. A
        // tab row shows it only under the pointer or the keyboard, over its right end.
        let attended = matches!(state, State::Hover | State::Pressed | State::Focus)
            || focus.contains_focused(window, cx);
        let show_trailing = if control.tab_row {
            attended
        } else {
            control.kind != Kind::Tab || control.checked == Some(true) || attended
        };
        let body = self.body(
            screen,
            &control,
            field_content,
            (state, hover, scale, show_trailing),
        );
        // A control drawn narrower than the smallest hit size (the block toolbar's 22 x 18 buttons) is drawn at its
        // size, centred in a hit area of at least that size each way, which takes the pointer.
        let hit = control
            .width
            .filter(|width| *width < t::MIN_HIT_SIZE)
            .map(|width| {
                (
                    width,
                    t::MIN_HIT_SIZE,
                    control.own_height(),
                    control.own_height().max(t::MIN_HIT_SIZE),
                )
            });
        let (body, inset) = match hit {
            Some((width, hit_width, height, hit_height)) => (
                div()
                    .id(ElementId::NamedChild(
                        Arc::new(ElementId::NamedInteger(
                            screen.into(),
                            u64::from(control.id),
                        )),
                        "hit".into(),
                    ))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(px(hit_width))
                    .h(px(hit_height))
                    .child(body),
                Some(((hit_width - width) / 2.0, (hit_height - height) / 2.0)),
            ),
            None => (body, None),
        };
        // On the outermost box, so the whole hit area shows it; a control inside this one sets its own on top.
        let body = body.cursor(cursor);
        let body = if control.enabled {
            self.wire(screen, control, body, &kept, &focus)
        } else if self.record.faults().disabled_full_opacity() {
            // The planted fault: a disabled control drawn at full opacity, as an enabled one at rest.
            body.into_any_element()
        } else {
            body.opacity(t::DISABLED_OPACITY).into_any_element()
        };
        self.record.wrap_inset(spec, body, inset)
    }

    /// The control's box, fill, border, focus ring and content, for its state.
    fn body(
        &self,
        screen: &'static str,
        control: &Control,
        field_content: Inside,
        appearance: (State, f32, f32, bool),
    ) -> gpui::Stateful<gpui::Div> {
        let (state, hover, scale, show_trailing) = appearance;
        if let Some(card) = &control.card {
            return self.card_body(screen, control, card, state, scale);
        }
        let colors = &self.colors;
        let kind = control.kind;
        let height = control.own_height();
        let hair = t::hairline(scale);
        let corner = t::painted(kind.corner(height, control.width, scale), kind.radius());
        let mut body = div()
            .id(ElementId::NamedInteger(
                SharedString::from(screen),
                u64::from(control.id),
            ))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(height))
            .rounded(px(corner));
        // A control without a width of its own is at least the smallest hit size wide; one given a narrower width
        // (the block toolbar's 22 px buttons) is drawn at it, in a hit area of the smallest hit size (see `build`).
        if control.width.is_none() {
            body = body.min_w(px(t::MIN_HIT_SIZE));
        }
        body = match (kind, control.width) {
            (_, Some(width)) => body.w(px(width)),
            (Kind::Switch, None) => body.w(px(t::SWITCH_CONTROL_WIDTH)),
            (Kind::Slider, None) => body.w(px(t::SETTINGS_SLIDER_WIDTH)),
            (Kind::IconButton | Kind::IconButtonInline, None) => body.w(px(height)),
            (
                Kind::MenuItem
                | Kind::ListRow
                | Kind::AgentRow
                | Kind::PaletteRow
                | Kind::Field
                | Kind::TextArea,
                None,
            ) => body.w_full(),
            _ => body,
        };
        // The active tab row is the active tab's pill, under the pointer too, so which tab is active never hides.
        let active_tab_row = control.tab_row && control.checked == Some(true);
        let pill = active_tab_row && matches!(state, State::Rest | State::Hover);
        // The planted `segment-flat` fault draws the selected segment without its raised fill.
        let flat = kind == Kind::Segment
            && control.checked == Some(true)
            && self.record.faults().segment_flat();
        let own_fill = if pill {
            Some(with_alpha(colors.foreground, t::ACTIVE_TAB_FILL))
        } else if flat {
            None
        } else {
            fill(kind, state, control.primary, control.checked, colors)
        };
        if let Some(fill) = own_fill {
            let strength = if state == State::Hover && !control.primary && !pill {
                hover
            } else {
                1.0
            };
            body = body.bg(paint(fill, strength));
        }
        // Every control has its one-pixel edge in every state, see-through where the state draws none: an edge
        // adds to a box's size, so a control that gained one on focus or when active would grow.
        let edge = if active_tab_row && state != State::Focus {
            Some(with_alpha(colors.foreground, t::ACTIVE_TAB_RING))
        } else {
            border(kind, state, control.checked, colors)
        }
        .unwrap_or(t::TRANSPARENT);
        let width = if state == State::Focus && self.record.faults().border_two_pixels() {
            2.0 * hair
        } else {
            hair
        };
        body = body.border(px(width)).border_color(paint(edge, 1.0));
        if state == State::Focus {
            body = body.child(focus_ring(corner, scale, width, colors));
        }
        if kind == Kind::Tab {
            body = body.max_w(px(t::TAB_MAX_WIDTH));
        }
        if control.shrinks {
            body = body.max_w_full().min_w_0();
        }
        // Icons are muted at rest and take the label's colour on hover, press, focus or when selected.
        let lit = matches!(state, State::Hover | State::Pressed | State::Focus)
            || control.checked == Some(true);
        body.child(self.content(screen, control, field_content, (scale, show_trailing, lit)))
    }

    /// A theme card's box: no edge, as tall as its name needs, with the plate behind it while it has the keyboard
    /// (a ring would look like the chosen theme's).
    fn card_body(
        &self,
        screen: &'static str,
        control: &Control,
        card: &theme_card::Face,
        state: State,
        scale: f32,
    ) -> gpui::Stateful<gpui::Div> {
        let colors = &self.colors;
        let kind = control.kind;
        let corner = kind.corner(control.own_height(), control.width, scale);
        let mut body = div()
            .id(ElementId::NamedInteger(
                SharedString::from(screen),
                u64::from(control.id),
            ))
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(control.width.unwrap_or(t::THEME_CARD_WIDTH)))
            .p(px(t::THEME_CARD_PADDING))
            // The planted `theme-card-fixed-radius` paints the body at Default's radius at every step.
            .rounded(px(if self.record.faults().is("theme-card-fixed-radius") {
                kind.radius()
            } else {
                t::painted(corner, kind.radius())
            }));
        // The planted fault rings the focused card as any other control, with no plate.
        if state == State::Focus && self.record.faults().is("theme-focus-ring") {
            body = body.child(focus_ring(corner, scale, 0.0, colors));
        } else if let Some(fill) = fill(kind, state, control.primary, control.checked, colors) {
            body = body.bg(paint(fill, 1.0));
        }
        body.child(theme_card::draw(
            card,
            &control.label,
            (screen, control.id),
            state,
            scale,
            colors,
            &self.record,
        ))
    }

    /// The pointer, the keyboard and the action, on an enabled control's body.
    /// The pointer's shape over a control: its kind's while it is enabled, not-allowed while it is disabled.
    fn cursor_of(&self, control: &Control) -> CursorStyle {
        let faults = self.record.faults();
        if !control.enabled && !faults.disabled_keeps_cursor() {
            return CursorStyle::OperationNotAllowed;
        }
        match control.kind.cursor() {
            CursorStyle::IBeam if faults.field_pointer() => CursorStyle::PointingHand,
            CursorStyle::PointingHand if faults.cursor_arrow_on_controls() => CursorStyle::Arrow,
            style => style,
        }
    }

    fn wire(
        &self,
        screen: &'static str,
        control: Control,
        body: gpui::Stateful<gpui::Div>,
        kept: &gpui::Entity<Kept>,
        focus: &FocusHandle,
    ) -> AnyElement {
        let faults = self.record.faults();
        let kind = control.kind;
        let place = self.tab_stops.get();
        self.tab_stops.set(place + 1);
        let reached = control.inside.unwrap_or(true) && control.tab_stop && !faults.tab_skip(place);
        let mut body = body.track_focus(focus).tab_stop(reached);
        if reached {
            let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
            self.stops.borrow_mut().push(Stop {
                screen,
                id: control.id,
                focus: focus.clone(),
                bounds: Rc::clone(&bounds),
            });
            body = body.child(
                canvas(move |drawn, _, _| bounds.set(Some(drawn)), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            );
        }
        if let Some(group) = control.group {
            let key = (screen, group.name);
            self.groups
                .borrow_mut()
                .entry(key)
                .or_default()
                .push(focus.clone());
            let groups = Rc::clone(&self.groups);
            let own = focus.clone();
            body = body.on_key_down(move |event: &KeyDownEvent, window, cx| {
                let Some(step) = group.axis.step(event.keystroke.key.as_str()) else {
                    return;
                };
                let next = groups.borrow().get(&key).and_then(|handles| {
                    let index = handles.iter().position(|handle| *handle == own)?;
                    let target = index.checked_add_signed(step)?;
                    handles.get(target).cloned()
                });
                if let Some(next) = next {
                    window.focus(&next, cx);
                }
                cx.stop_propagation();
            });
        }
        if let Some(text) = control.tooltip.clone() {
            let colors = (
                self.colors.background,
                self.colors.foreground,
                self.colors.border,
            );
            let record = self.record.clone();
            body = body.tooltip(move |_, cx| {
                cx.new(|_| Tip {
                    text: text.clone(),
                    colors,
                    record: record.clone(),
                })
                .into()
            });
        }
        let hovered = kept.clone();
        body = body.on_hover(move |inside: &bool, _, cx| {
            let since = inside.then(Instant::now);
            hovered.update(cx, |kept, cx| {
                kept.hover_since = since;
                cx.notify();
            });
        });
        let (down, up, up_out) = (kept.clone(), kept.clone(), kept.clone());
        let release = move |kept: &gpui::Entity<Kept>, cx: &mut App| {
            kept.update(cx, |kept, cx| {
                if kept.pressed {
                    kept.pressed = false;
                    cx.notify();
                }
            });
        };
        body = body
            .on_mouse_up(MouseButton::Left, move |_, _, cx| release(&up, cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| release(&up_out, cx));
        let Some(action) = control.action else {
            return body
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    press(&down, kind, window, cx);
                })
                .into_any_element();
        };
        let record = self.record.clone();
        let label = control.label.clone();
        let id = control.id;
        let fire = Rc::clone(&action);
        let early = (record.clone(), label.clone());
        let keeps_press = control.inside.is_some();
        body.on_mouse_down(MouseButton::Left, move |_, window, cx| {
            press(&down, kind, window, cx);
            if keeps_press {
                cx.stop_propagation();
            }
            if faults.press_fires() {
                early.0.activate(screen, id, &early.1, Via::Release);
                fire(window, cx);
            }
        })
        .on_click(move |event, window, cx| {
            let via = Via::of(event);
            if faults.press_fires() && via == Via::Release {
                return;
            }
            record.activate(screen, id, &label, via);
            action(window, cx);
        })
        .into_any_element()
    }

    /// A control's label text, with its measuring child.
    fn label(&self, screen: &'static str, control: &Control, ink: Color, scale: f32) -> AnyElement {
        let kind = control.kind;
        // The active tab and the search-and-pick lists' rows (text_title) are set in the medium weight.
        let weight =
            if (kind == Kind::Tab && control.checked == Some(true)) || kind == Kind::PaletteRow {
                t::WEIGHT_MEDIUM
            } else {
                t::WEIGHT_REGULAR
            };
        let text = |weight: u16| {
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_family(interface_font())
                .text_size(px(kind.text_size()))
                .font_weight(FontWeight(f32::from(weight)))
                .text_color(paint(ink, 1.0))
                .child(control.label.clone())
        };
        let label = if kind == Kind::Tab {
            // A tab's room is its label's at the active weight, whatever its own, so a tab is as wide active as
            // not; the label is centred in that room. Its line fills the tab, so the line's top falls on
            // a whole device pixel at every scale and only the baseline's rounding is left: the tab's height inside
            // its two one-device-pixel edges.
            let line = control.own_height() - 2.0 * t::hairline(scale);
            let text = |weight: u16| text(weight).line_height(px(line));
            div()
                .relative()
                .min_w_0()
                .child(text(t::WEIGHT_MEDIUM).invisible())
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .flex()
                        .justify_center()
                        .child(text(weight).relative().child(self.record.part(
                            screen,
                            control.id,
                            Part::Label,
                        ))),
                )
        } else if matches!(
            kind,
            Kind::MenuItem | Kind::PaletteRow | Kind::ButtonBar | Kind::ListRow | Kind::AgentRow
        ) {
            // A menu item's, list or popover row's or bar button's line fills the control, as a tab's does: the
            // control's top is a whole device pixel, and a shorter centred line would put its top, and so the
            // baseline, off by part of a pixel.
            text(weight)
                .line_height(px(control.own_height()))
                .relative()
                .child(self.record.part(screen, control.id, Part::Label))
        } else if matches!(
            kind,
            Kind::Field
                | Kind::Segment
                | Kind::Button
                | Kind::ButtonSmall
                | Kind::ButtonLarge
                | Kind::Chip
        ) {
            // A field's, segment's or outlined button's line fills the control inside its two one-device-pixel edges,
            // as a tab's does, so the line's top, and so the baseline, is not left off centre by the line height it
            // would inherit.
            text(weight)
                .line_height(px(control.own_height() - 2.0 * t::hairline(scale)))
                .relative()
                .child(self.record.part(screen, control.id, Part::Label))
        } else {
            text(weight)
                .relative()
                .child(self.record.part(screen, control.id, Part::Label))
        };
        if self.record.faults().label_low() {
            // The planted fault: the label one device pixel below where it belongs.
            return div()
                .relative()
                .min_w_0()
                .top(px(t::hairline(scale)))
                .child(label)
                .into_any_element();
        }
        label.into_any_element()
    }

    /// The icon, label and trailing keys; a switch's knob; a field's content.
    fn content(
        &self,
        screen: &'static str,
        control: &Control,
        inside: Inside,
        place: (f32, bool, bool),
    ) -> AnyElement {
        let (scale, show_trailing, lit) = place;
        let colors = &self.colors;
        let kind = control.kind;
        let height = control.own_height();
        if kind == Kind::Switch {
            return switch_knob(control.checked == Some(true), scale, colors);
        }
        if kind == Kind::Slider {
            return slider_knob(control.slider, scale, colors);
        }
        let ink = if control.primary {
            colors.primary_foreground
        } else if kind == Kind::Field {
            // A field without content shows its name as a placeholder.
            colors.muted_foreground
        } else if kind == Kind::Segment && control.checked != Some(true) {
            // Only the selected segment's text is at full strength.
            colors.muted_foreground
        } else {
            colors.foreground
        };
        let row_like = kind.is_row() || matches!(kind, Kind::Field | Kind::TextArea);
        let mut inner = div()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(px(if row_like { t::ROW_GAP } else { t::SPACE_6 }))
            // A tab row's own lines carry their padding: folded, its icon is centred in a rail narrower than that.
            .px(px(if kind.is_icon_only() || control.tab_row {
                0.0
            } else if control.narrow {
                t::SPACE_6
            } else {
                t::SPACE_8
            }));
        if !row_like {
            inner = inner.justify_center();
        }
        // A text area's lines start at its top, inside its padding.
        if kind == Kind::TextArea {
            inner = inner.items_start().py(px(t::SPACE_8));
        }
        if let Some((depth, chevron)) = control.tree {
            // The rulebook's list row: 12 px a level of indent (a tree with hierarchy lines gives its own), a 12 px
            // chevron, then the icon.
            let indent = control
                .tree_anchor
                .as_ref()
                .map_or(t::ROW_INDENT, |(indent, _)| *indent);
            inner = inner.pl(px(t::SPACE_8 + depth as f32 * indent));
            let mut room = div().relative().flex_none().size(px(t::ROW_CHEVRON_SIZE));
            if let (Some(_), Some((_, anchor))) = (chevron, &control.tree_anchor) {
                room = room.child(crate::tree_lines::measure(anchor.clone()));
            }
            if let Some(open) = chevron {
                let icon = if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                };
                room = room.child(
                    svg()
                        .data(icon.svg())
                        .size(px(t::ROW_CHEVRON_SIZE))
                        .text_color(paint(colors.muted_foreground, 1.0)),
                );
            }
            inner = inner.child(room);
        }
        if let Some(icon) = control.icon {
            let size = kind.icon_size();
            // In a field whose inside is an odd number of device pixels taller than its icon (32 and 14 at 1.5), the
            // icon can only sit half a pixel off centre, and gpui rounds it up, where the ink's soft lower edge adds
            // to the offset. A one-device-pixel top margin puts it the half pixel low instead.
            let room = (height - 2.0 * t::hairline(scale)) * scale;
            let field_nudge = kind == Kind::Field && (room - size * scale).round() % 2.0 != 0.0;
            // An icon-only control whose spare room is an odd count of device pixels (a 14 px icon in 28 at 1.5) cannot
            // centre its icon on whole pixels. Layout rounds the half pixel toward the top left, where the icon's
            // antialiased edges already lean, which tips it past half a pixel off; one device pixel of margin before
            // the icon puts the spare pixel there instead, half a pixel the other way.
            let spare = ((height - size) * scale).round();
            let button_nudge = kind.is_icon_only() && spare.rem_euclid(2.0) > 0.5;
            let top = if field_nudge || button_nudge {
                t::hairline(scale)
            } else {
                0.0
            };
            let left = if button_nudge {
                t::hairline(scale)
            } else {
                0.0
            };
            inner = inner.child(
                div()
                    .relative()
                    .flex_none()
                    .size(px(size))
                    .mt(px(top))
                    .ml(px(left))
                    .child(svg().data(icon.svg()).size(px(size)).text_color(paint(
                        if lit || control.primary {
                            ink
                        } else {
                            colors.muted_foreground
                        },
                        1.0,
                    )))
                    .child(self.record.part(screen, control.id, Part::Icon)),
            );
        }
        let Inside {
            content,
            trailing,
            leading,
        } = inside;
        if let Some(leading) = leading {
            inner = inner.child(div().flex_none().child(leading));
        }
        if let Some(content) = content {
            // The owner's text and caret (a field's), or a row's own lines; the control only frames them.
            inner = inner.child(div().flex_1().min_w_0().child(content));
        } else if !kind.is_icon_only() && !control.label.is_empty() {
            let label = self.label(screen, control, ink, scale);
            // A file's hierarchy line ends at its name.
            inner = match (control.tree, &control.tree_anchor) {
                (Some((_, None)), Some((_, anchor))) => inner.child(
                    div()
                        .relative()
                        .min_w_0()
                        .child(label)
                        .child(crate::tree_lines::measure(anchor.clone())),
                ),
                _ => inner.child(label),
            };
        }
        if control.tab_row {
            // A tab row's close button lies over its right end, on the card colour, and only while it shows.
            if let Some(trailing) = trailing.filter(|_| show_trailing) {
                inner = inner.child(
                    div()
                        .absolute()
                        .right(px(t::SPACE_4))
                        .top(px((height - t::ICON_BUTTON_INLINE_SIZE) / 2.0))
                        .rounded(px(t::radius(t::RADIUS_SMALL, scale)))
                        .bg(paint(colors.card, 1.0))
                        .child(trailing),
                );
            }
            return inner.into_any_element();
        }
        if let Some(keys) = &control.keys {
            inner = inner.child(
                div()
                    .ml_auto()
                    .flex_none()
                    .font_family(t::TERMINAL_FONT_FAMILY)
                    .text_size(px(kind.text_size()))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(keys.clone()),
            );
        }
        if let Some(detail) = &control.detail {
            inner = inner.child(
                div()
                    .ml_auto()
                    .flex_none()
                    .text_size(px(t::TEXT_DESCRIPTION))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(detail.clone()),
            );
        }
        if let Some(trailing) = trailing {
            // A button inside the control sits as far in from the right edge as from the top and bottom.
            let mut room = div().flex_none().child(trailing);
            if !show_trailing {
                room = room.invisible();
            }
            inner = inner
                .pr(px((height - t::ICON_BUTTON_INLINE_SIZE) / 2.0))
                .child(room);
        }
        inner.into_any_element()
    }
}

/// The left button went down on a control. gpui runs a control's own mouse-down listeners before the one that moves
/// the focus to it, so preventing the default here keeps the keyboard where it was for the kinds that do not take it.
fn press(kept: &gpui::Entity<Kept>, kind: Kind, window: &mut Window, cx: &mut App) {
    if !kind.takes_focus_on_click() {
        window.prevent_default();
    }
    kept.update(cx, |kept, cx| {
        kept.pressed = true;
        cx.notify();
    });
}

/// A segmented switcher's segments: ids and labels in order, the selected one, and what choosing one does (it gets
/// the chosen segment's index).
pub struct Switcher<'a> {
    pub group: Group,
    pub segments: &'a [(u32, &'a str)],
    pub selected: usize,
    pub choose: Choose,
    /// The switcher stands in a narrow column, so its segments are padded less (`Control::narrow`).
    pub narrow: bool,
    /// Segments shown greyed, by their place, with the reason their tooltip gives.
    pub off: &'a [(usize, &'a str)],
}

/// What choosing a segment does, given its index.
pub type Choose = Rc<dyn Fn(usize, &mut Window, &mut App)>;

impl Kit {
    /// A segmented switcher: a tab-high pill holding its segments, inset by `SPACE_2`; the selected segment is
    /// lifted onto the background.
    pub fn segmented(
        &self,
        screen: &'static str,
        switcher: &Switcher<'_>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let radius = t::radius_in(t::RADIUS_MEDIUM, window.scale_factor(), t::TAB_HEIGHT);
        let mut pill = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(t::SPACE_2))
            .h(px(t::TAB_HEIGHT))
            .p(px(t::SPACE_2))
            .rounded(px(radius))
            .bg(paint(self.colors.muted, t::SWITCHER_FILL_OPACITY))
            .child(self.record.surface("switcher", radius));
        for (index, (id, label)) in switcher.segments.iter().enumerate() {
            let choose = Rc::clone(&switcher.choose);
            let mut segment = Control::new(Kind::Segment, *id, (*label).to_owned());
            if switcher.narrow {
                segment = segment.narrow();
            }
            let mut segment = segment
                .checked(index == switcher.selected)
                .group(switcher.group)
                .on_click(move |window, cx| choose(index, window, cx));
            if let Some((_, reason)) = switcher.off.iter().find(|(place, _)| *place == index) {
                segment = segment.enabled(false).tooltip(*reason);
            }
            pill = pill.child(self.build(screen, segment, window, cx));
        }
        pill.into_any_element()
    }
}

/// The keyboard focus ring: `FOCUS_RING_WIDTH` outside the control, rounded to whole device pixels, in the ring
/// colour at `FOCUS_RING_OPACITY`. It is drawn around the box, so the fill inside stays the state's own. An absolute
/// child is placed from inside the control's own edge (`edge` wide), so the ring reaches out past that edge too.
fn focus_ring(corner: f32, scale: f32, edge: f32, colors: &Colors) -> AnyElement {
    let ring = ring_width(scale);
    let out = px(-(ring + edge));
    div()
        .absolute()
        .top(out)
        .left(out)
        .right(out)
        .bottom(out)
        .rounded(px(t::ring_radius(corner, ring)))
        .border(px(ring))
        .border_color(paint(colors.ring, t::FOCUS_RING_OPACITY))
        .into_any_element()
}

/// A switch's knob: `SPACE_2` in from the track's outer edge, at the right when on.
fn switch_knob(on: bool, scale: f32, colors: &Colors) -> AnyElement {
    let knob = t::SWITCH_CONTROL_HEIGHT - 2.0 * t::SPACE_2;
    let ink = if on {
        colors.primary_foreground
    } else {
        colors.muted_foreground
    };
    let mut track = div()
        .flex()
        .size_full()
        .items_center()
        .px(px(t::SPACE_2 - t::hairline(scale)));
    if on {
        track = track.justify_end();
    }
    track
        .child(
            div()
                .flex_none()
                .size(px(knob))
                .rounded(px(t::pill(knob, scale)))
                .bg(paint(ink, 1.0)),
        )
        .into_any_element()
}

/// A slider's knob: a circle `SPACE_2` in from the track's edge, at the value's place along the track, in the
/// foreground.
fn slider_knob(value: Option<[f64; 3]>, scale: f32, colors: &Colors) -> AnyElement {
    let knob = t::SLIDER_HEIGHT - 2.0 * t::SPACE_2;
    let share = value.map_or(0.0, |[value, min, max]| {
        if max > min {
            ((value - min) / (max - min)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    });
    let travel = t::SETTINGS_SLIDER_WIDTH - 2.0 * t::SPACE_2 - knob;
    // The knob's left edge on a whole device pixel, as every edge is.
    let left = ((t::SPACE_2 - t::hairline(scale) + share * travel) * scale).round() / scale;
    div()
        .relative()
        .size_full()
        .child(
            div()
                .absolute()
                .left(px(left))
                .top(px(t::SPACE_2 - t::hairline(scale)))
                .size(px(knob))
                .rounded(px(t::pill(knob, scale)))
                .bg(paint(colors.foreground, 1.0)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_move_along_their_groups_axis_only() {
        assert_eq!(Axis::Vertical.step("down"), Some(1));
        assert_eq!(Axis::Vertical.step("up"), Some(-1));
        assert_eq!(Axis::Vertical.step("right"), None);
        assert_eq!(Axis::Horizontal.step("left"), Some(-1));
        assert_eq!(Axis::Horizontal.step("down"), None);
    }
}
