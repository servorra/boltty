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
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::Arc,
};

use boltty_state::{
    cursor_blink::Blink,
    themes::{Color, Colors},
};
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
            .child(
                self.record
                    .late_landmark("tooltip", 0, self.text.to_string()),
            )
    }
}

/// A tooltip for words that are not a control (for `.tooltip()` on a stateful element): the same card, and the same
/// `tooltip` surface line, a control's tooltip draws.
pub(crate) fn tip_for(
    text: SharedString,
    colors: &Colors,
    record: ControlRecord,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let colors = (colors.background, colors.foreground, colors.border);
    move |_, cx| {
        cx.new(|_| Tip {
            text: text.clone(),
            colors,
            record: record.clone(),
        })
        .into()
    }
}

pub use crate::control_look::Kind;
use crate::{
    control_look::{Pointer, State, border, fill, hover_progress, paint, ring_width, with_alpha},
    control_record::{ControlRecord, ControlSpec, Part, Via, cursor_name},
    icons::Icon,
    motion::{self, Curve, Move, Tween},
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
    /// A button whose action ends something: filled with the theme's error colour (`--err`).
    danger: bool,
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
    /// A switch's knob as drawn in this frame: how far it is from off (0) to on (1), and its `motion` line's key.
    knob: Option<(f32, String)>,
    /// What this frame's other motions give the control to draw.
    drawn: Drawn,
    /// A theme card's name as drawn, worked out while the control is built.
    card_name: Option<SharedString>,
    /// Further fields the record writes in the control's line.
    extra: serde_json::Map<String, serde_json::Value>,
    /// Further fields of the control's line in the record, with the boxes of the parts its owner measures.
    fields: Option<serde_json::Map<String, serde_json::Value>>,
    /// An active tab marked by its plate alone, with no ring round it (the editor's tabs).
    plate_only: bool,
    /// Identifies a switcher instance when more than one switcher with the same group name is visible at once.
    plate_group: Option<u32>,
}

/// What a frame's motions give a control to draw besides a switch's knob.
#[derive(Default)]
struct Drawn {
    /// A field's focus ring and border: how far they have faded in, 0 to 1.
    ring: Option<f32>,
    /// A theme card's check: its strength now.
    check: Option<f32>,
    /// A segment's part in its switcher's sliding plate.
    plate: Option<PlatePart>,
    /// A tree folder's chevron turned this far (degrees) from shut while its rows fold.
    turn: Option<f32>,
}

/// A segment's part in the plate that slides behind its switcher's selected segment.
struct PlatePart {
    /// The segment, whose box is measured for the next frame's plate.
    segment: (&'static str, u32),
    /// Set on the switcher's first segment, which paints the plate, so it lies under every segment's label.
    paints: Option<Rc<RefCell<Option<Plate>>>>,
    /// The plate stands for this segment's selection: the segment does not draw its own raised fill.
    lifted: bool,
}

/// The selected segment's plate as drawn in a frame: from the first segment's box, its left edge and width (logical
/// px, inside the segments' edges), its corner and colour, and its `motion` line's key.
#[derive(Clone)]
struct Plate {
    left: f32,
    width: f32,
    corner: f32,
    color: Color,
    edge: Option<Color>,
    key: String,
}

thread_local! {
    /// Each segment's box as last drawn (inside its edge), by screen and id: where the next frame's plate goes.
    static SEGMENT_BOXES: RefCell<std::collections::HashMap<(&'static str, u32), Bounds<Pixels>>> =
        RefCell::new(std::collections::HashMap::new());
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
            danger: false,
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
            knob: None,
            drawn: Drawn::default(),
            card_name: None,
            extra: serde_json::Map::new(),
            fields: None,
            plate_only: false,
            plate_group: None,
        }
    }

    /// A tree folder's chevron turned `degrees` from shut (90 is open) while its rows fold.
    #[must_use]
    pub fn chevron_turn(mut self, degrees: f32) -> Self {
        self.drawn.turn = Some(degrees);
        self
    }

    /// A further field of the control's record line (a text area's `placeholder`).
    #[must_use]
    pub fn record_field(mut self, key: &str, value: serde_json::Value) -> Self {
        self.extra.insert(key.to_owned(), value);
        self
    }

    /// A tab whose active state is its plate alone: no ring round the plate.
    #[must_use]
    pub fn plate_only(mut self) -> Self {
        self.plate_only = true;
        self
    }

    /// Further fields for the control's line in the record; parts measured with [`Part::Named`] are written beside
    /// them.
    #[must_use]
    pub fn fields(mut self, fields: serde_json::Map<String, serde_json::Value>) -> Self {
        self.fields = Some(fields);
        self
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

    /// A button that ends something (End N shells): the theme's error colour as its fill, its text in the primary
    /// button's ink.
    #[must_use]
    pub fn danger(mut self) -> Self {
        self.danger = true;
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
    /// When the pointer came over it, in motion time (ms); `None` while it is elsewhere.
    hover_since: Option<f64>,
    /// A switch's knob: 0 off, 1 on, easing between the two.
    knob: Option<Tween>,
    /// The planted `state-waits-for-motion` fault: a switch's action, held back until its knob arrives.
    held: Option<Action>,
    /// The left button went down on it and has not come up yet.
    pressed: bool,
}

/// Controls by screen and group, as [`GroupStore`] holds them.
type GroupMap = BTreeMap<(&'static str, &'static str), Vec<FocusHandle>>;

/// A cached slot's name in [`Kit`].
pub type SlotKey = Cow<'static, str>;

/// Direct groups plus cached-slot groups, resolved in active slot order.
#[derive(Default)]
struct GroupStore {
    direct: GroupMap,
    slots: BTreeMap<SlotKey, GroupMap>,
    children: BTreeMap<SlotKey, Vec<SlotKey>>,
    present: BTreeSet<&'static str>,
}

impl GroupStore {
    fn walk_slots(&self, slot: &str, f: &mut impl FnMut(&str)) {
        f(slot);
        if let Some(children) = self.children.get(slot) {
            for child in children {
                self.walk_slots(child.as_ref(), f);
            }
        }
    }

    fn handles(&self, key: (&'static str, &'static str)) -> Vec<FocusHandle> {
        let mut out = self.direct.get(&key).cloned().unwrap_or_default();
        for &top in &self.present {
            self.walk_slots(top, &mut |slot| {
                if let Some(map) = self.slots.get(slot)
                    && let Some(handles) = map.get(&key)
                {
                    out.extend(handles.iter().cloned());
                }
            });
        }
        out
    }
}

type Groups = Rc<RefCell<GroupStore>>;

/// Callback notified when a control inside a cached slot changes hover or pressed state.
type SlotNotify = Rc<dyn Fn(&mut App)>;

/// The cached slot whose controls are being built, with its callback.
type Building = Rc<RefCell<Option<(SlotKey, Option<SlotNotify>)>>>;

/// Kept control state by screen and id.
type KeptControls = Rc<RefCell<std::collections::HashMap<(&'static str, u32), gpui::Entity<Kept>>>>;

/// An enabled control Tab reaches: its screen and id, and its box as last drawn.
#[derive(Clone)]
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
    /// Each switcher's plate in the frame being built, by screen and group: its first segment's id, and the plate
    /// that segment paints once the selected one has set it.
    plates: Plates,
    /// The cached view whose controls are being built, if any: its stops and groups are kept apart, since a frame
    /// that reuses the view builds none of them and keeps those of the last frame that drew it.
    building: Building,
    /// Each cached view's stops as last built.
    slot_stops: Rc<RefCell<BTreeMap<SlotKey, Vec<Stop>>>>,
    /// Per-control state kept for controls built inside cached views, outside gpui's element-state cache so
    /// probe-rendered views keep their hover and press state across cached reuse frames.
    slot_kept: KeptControls,
}

/// See [`Kit::plates`].
type Plates = Rc<
    RefCell<BTreeMap<(&'static str, &'static str, Option<u32>), (u32, Rc<RefCell<Option<Plate>>>)>>,
>;

impl Kit {
    pub fn new(record: ControlRecord, colors: Colors, motion: bool) -> Self {
        motion::ignore_test_clock(record.faults().is("motion-clock-ignored"));
        Kit {
            record,
            colors,
            motion,
            groups: Rc::default(),
            tab_stops: Rc::default(),
            stops: Rc::default(),
            trap: Rc::default(),
            build_order: Rc::default(),
            plates: Rc::default(),
            building: Rc::default(),
            slot_stops: Rc::default(),
            slot_kept: Rc::default(),
        }
    }

    pub fn record(&self) -> &ControlRecord {
        &self.record
    }

    /// Whether animations are on (the config's `animations`); off is reduced motion.
    pub fn motion(&self) -> bool {
        self.motion
    }

    /// How a change of the window moves: over `duration_ms` on `curve` while animations are on and the window has
    /// the focus, or drawn final at once otherwise (the planted `motion-while-off` and `motion-while-unfocused`
    /// faults animate anyway). The planted `reverse-from-end` fault starts a new motion from the last one's target.
    pub fn moves(&self, duration_ms: f32, curve: Curve, window: &Window) -> Move {
        let faults = self.record.faults();
        // A window that has not had the focus yet (one just opened, its first card coming in) moves as one that has;
        // a window that lost the focus does not.
        let focused = window.is_window_active();
        if focused {
            motion::was_focused();
        }
        let active = focused || !motion::ever_focused() || faults.is("motion-while-unfocused");
        Move {
            duration_ms,
            curve,
            animate: (self.motion || faults.is("motion-while-off")) && active,
            from_target: faults.is("reverse-from-end"),
        }
    }

    pub fn set_colors(&mut self, colors: Colors) {
        self.colors = colors;
    }

    /// Animations on or off, as the config's `animations` changes while the window is open.
    pub fn set_motion(&mut self, motion: bool) {
        self.motion = motion;
    }

    /// Called at the start of every frame the window draws, before any control is built: the frame's motion time is
    /// read here.
    pub fn begin_frame(&self) {
        motion::begin_frame();
        self.record.begin_frame();
        self.begin_own_frame();
    }

    /// As [`Kit::begin_frame`] for a kit of a view drawn inside another's frame, which has begun the record's: only
    /// this kit's own groups and stops start again.
    pub fn begin_own_frame(&self) {
        {
            let mut groups = self.groups.borrow_mut();
            groups.direct.clear();
            groups.present.clear();
        }
        self.tab_stops.set(0);
        self.stops.borrow_mut().clear();
        self.trap.set(None);
        self.build_order.set(false);
        self.plates.borrow_mut().clear();
    }

    /// Cached view `name` is in the frame being built: its controls as last built count, whether the frame draws the
    /// view or reuses it. A view not marked present (the side tabs with top tabs) keeps its controls out of Tab's walk.
    pub fn slot_present(&self, name: &'static str) {
        self.groups.borrow_mut().present.insert(name);
    }

    /// Sets the ordered list of cached child slots inside enclosing cached view `parent`.
    pub fn set_slot_children(&self, parent: impl Into<SlotKey>, children: Vec<SlotKey>) {
        self.groups
            .borrow_mut()
            .children
            .insert(parent.into(), children);
    }

    /// Cached view `name` builds its controls from here to [`Kit::slot_end`]: they replace the ones it built last.
    pub fn slot_begin(&self, name: impl Into<SlotKey>) {
        self.slot_begin_inner(name.into(), None);
    }

    /// As [`Kit::slot_begin`], calling `on_change` whenever a control built inside this slot changes hover or pressed
    /// state so only this cached slot invalidates.
    pub fn slot_begin_with_notify(
        &self,
        name: impl Into<SlotKey>,
        on_change: Rc<dyn Fn(&mut App)>,
    ) {
        self.slot_begin_inner(name.into(), Some(on_change));
    }

    fn slot_begin_inner(&self, name: SlotKey, on_change: Option<SlotNotify>) {
        self.slot_stops
            .borrow_mut()
            .entry(name.clone())
            .or_default()
            .clear();
        self.groups
            .borrow_mut()
            .slots
            .entry(name.clone())
            .or_default()
            .clear();
        *self.building.borrow_mut() = Some((name, on_change));
    }

    /// The cached view begun with [`Kit::slot_begin`] has built its controls.
    pub fn slot_end(&self) {
        *self.building.borrow_mut() = None;
    }

    /// The deepest descendant slot inside `parent` that owns `focus`, if any.
    pub fn child_slot_of_focus(
        &self,
        parent: &'static str,
        focus: &FocusHandle,
    ) -> Option<SlotKey> {
        let groups = self.groups.borrow();
        let stops = self.slot_stops.borrow();
        let mut found: Option<SlotKey> = None;
        groups.walk_slots(parent, &mut |slot| {
            if found.is_none()
                && slot != parent
                && stops
                    .get(slot)
                    .is_some_and(|list| list.iter().any(|stop| stop.focus == *focus))
            {
                found = Some(Cow::Owned(slot.to_owned()));
            }
        });
        found
    }

    /// Every stop of the window as last built: this frame's and the cached views'.
    fn all_stops(&self) -> Vec<Stop> {
        let mut stops = self.stops.borrow().clone();
        let groups = self.groups.borrow();
        let slot_stops = self.slot_stops.borrow();
        for &top in &groups.present {
            groups.walk_slots(top, &mut |slot| {
                if let Some(kept) = slot_stops.get(slot) {
                    stops.extend(kept.iter().cloned());
                }
            });
        }
        stops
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
        self.all_stops()
            .iter()
            .find(|stop| stop.screen == screen && stop.id == id)
            .and_then(|stop| stop.bounds.get())
    }

    /// The control that has the keyboard: its screen, id and last drawn box.
    pub fn focused_control(&self, window: &Window) -> Option<(&'static str, u32, Bounds<Pixels>)> {
        let stops = self.all_stops();
        let stop = stops.iter().find(|stop| stop.focus.is_focused(window))?;
        Some((stop.screen, stop.id, stop.bounds.get()?))
    }

    /// The screen and id of the control that has the keyboard, even before its drawn box has painted.
    pub fn focused_control_id(&self, window: &Window, cx: &App) -> Option<(&'static str, u32)> {
        if let Some(stop) = self
            .all_stops()
            .into_iter()
            .find(|stop| stop.focus.is_focused(window))
        {
            return Some((stop.screen, stop.id));
        }
        self.slot_kept
            .borrow()
            .iter()
            .find(|(_, kept)| kept.read(cx).focus.is_focused(window))
            .map(|(&(screen, id), _)| (screen, id))
    }

    /// Gives the keyboard to cached-slot control `(screen, id)` immediately, creating its kept focus handle
    /// if the control has not been drawn yet (for example, while its section is scrolled off-screen).
    pub fn focus_slot_control(
        &self,
        screen: &'static str,
        id: u32,
        window: &mut Window,
        cx: &mut App,
    ) -> FocusHandle {
        let handle = {
            let mut map = self.slot_kept.borrow_mut();
            let kept = map.entry((screen, id)).or_insert_with(|| {
                cx.new(|cx| Kept {
                    focus: cx.focus_handle(),
                    hover_since: None,
                    knob: None,
                    held: None,
                    pressed: false,
                })
            });
            kept.read(cx).focus.clone()
        };
        window.focus(&handle, cx);
        handle
    }

    /// Which of the cached-slot controls `ids` has the keyboard, itself or in something it holds; the last of them when
    /// one control sits inside another.
    pub fn slot_focus(
        &self,
        screen: &'static str,
        ids: std::ops::Range<u32>,
        window: &Window,
        cx: &App,
    ) -> Option<u32> {
        window.focused(cx)?;
        ids.rev()
            .find(|id| self.slot_control_contains_focused(screen, *id, window, cx))
    }

    /// Forgets what the cached-slot controls `ids` kept (hover, press, focus): they are no longer in the window.
    pub fn forget_slot_controls(&self, screen: &'static str, ids: std::ops::Range<u32>) {
        let mut kept = self.slot_kept.borrow_mut();
        for id in ids {
            kept.remove(&(screen, id));
        }
    }

    /// Whether a cached-slot control's focus handle currently contains the focused handle (e.g. an inline rename field).
    pub fn slot_control_contains_focused(
        &self,
        screen: &'static str,
        id: u32,
        window: &Window,
        cx: &App,
    ) -> bool {
        self.slot_kept
            .borrow()
            .get(&(screen, id))
            .is_some_and(|kept| kept.read(cx).focus.contains_focused(window, cx))
    }

    /// Whether `focus` is one of the window's controls (as last drawn), not a pane or a field of its own.
    pub fn is_control(&self, focus: &FocusHandle) -> bool {
        self.all_stops().iter().any(|stop| stop.focus == *focus)
    }

    /// The focus of control `id` as last drawn where `drawn` says (its box): the one of that id in that place when ids
    /// repeat across screens, else the first of that id.
    pub fn control_focus(
        &self,
        id: u32,
        drawn: impl Fn(Bounds<Pixels>) -> bool,
    ) -> Option<FocusHandle> {
        let stops = self.all_stops();
        let mut same_id = stops.iter().filter(|stop| stop.id == id);
        let first = same_id.clone().next().map(|stop| stop.focus.clone());
        same_id
            .find(|stop| stop.bounds.get().is_some_and(&drawn))
            .map(|stop| stop.focus.clone())
            .or(first)
    }

    /// Whether the keyboard is on one of a group's controls built so far in this frame. Unlike `focused_control`, it
    /// answers during the frame that builds them, before any is drawn.
    pub fn group_has_focus(&self, screen: &'static str, group: Group, window: &Window) -> bool {
        self.groups
            .borrow()
            .handles((screen, group.name))
            .iter()
            .any(|handle| handle.is_focused(window))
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
            .handles((screen, group.name))
            .get(index)
            .cloned();
        if let Some(handle) = handle {
            window.focus(&handle, cx);
        }
    }

    /// The controls Tab reaches, in reading order: by the centre line of their drawn box, then its left, as a reader
    /// scans the window. The centre, not the top, so controls of different heights side by side (a title bar's field,
    /// its buttons and a tab's inline close) read as one line. A control not drawn yet goes last.
    fn reading_order(&self) -> Vec<FocusHandle> {
        let stops = self.all_stops();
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
        self.all_stops()
            .iter()
            .any(|stop| stop.focus.is_focused(window))
    }

    /// Whether one of the controls `ids` that the last frame drew has the keyboard.
    pub fn has_focus_in(&self, ids: std::ops::Range<u32>, window: &Window) -> bool {
        self.all_stops().iter().any(|stop| ids.contains(&stop.id) && stop.focus.is_focused(window))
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

    /// The planted fault `disabled-label-full-ink`: a disabled button, segment or chip drawn as usual (the whole of it at
    /// the disabled opacity), with its label drawn again on top at full ink, centred as theirs is.
    fn label_at_full_ink(&self, control: &Control, body: AnyElement) -> AnyElement {
        let kind = control.kind;
        let ink = label_ink(control, &self.colors);
        let label = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .whitespace_nowrap()
                    .font_family(interface_font())
                    .text_size(px(kind.text_size()))
                    .text_color(paint(ink, 1.0))
                    .child(control.label.clone()),
            );
        div()
            .relative()
            .flex_none()
            .child(body)
            .child(label)
            .into_any_element()
    }

    /// The control, drawn in its state and wired to the pointer and the keyboard.
    pub fn build(
        &self,
        screen: &'static str,
        control: Control,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let in_slot = self.building.borrow().is_some();
        let kept = if in_slot {
            let mut map = self.slot_kept.borrow_mut();
            map.entry((screen, control.id))
                .or_insert_with(|| {
                    cx.new(|cx| Kept {
                        focus: cx.focus_handle(),
                        hover_since: None,
                        knob: None,
                        held: None,
                        pressed: false,
                    })
                })
                .clone()
        } else {
            // Keyed apart from the body's own element id, whose element state gpui keeps under that id.
            window.use_keyed_state(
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
                    knob: None,
                    held: None,
                    pressed: false,
                },
            )
        };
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
        let hover = self.hover_motion(&control, state, hover_since, window);
        // The planted `motion-never-stops` fault: once anything has moved, every frame asks for another.
        if motion::ever_moved() && self.record.faults().is("motion-never-stops") {
            motion::keep_moving(window);
        }
        let mut control = control;
        match control.kind {
            Kind::Switch => control.knob = Some(self.switch_motion(&control, &kept, window, cx)),
            Kind::Field | Kind::TextArea => {
                control.drawn.ring = Some(self.ring_motion(screen, &control, &focus, window));
            }
            Kind::ThemeCard => control.drawn.check = self.check_motion(screen, &control, window),
            Kind::Segment => {
                control.drawn.plate = self.plate_motion(screen, &control, state, window)
            }
            _ => {}
        }
        let scale = window.scale_factor();
        let cursor = self.cursor_of(&control);
        let mut control = control;
        let mut extra = std::mem::take(&mut control.extra);
        // A button that ends something says so in the record, which then expects its err fill in every state.
        if control.danger {
            extra.insert("danger".into(), serde_json::json!(true));
        }
        if control.card.is_some() {
            let (shown, lines) = theme_card::fit_name(window, &control.label, &self.record);
            extra.insert("name_shown".into(), serde_json::json!(shown.to_string()));
            extra.insert("name_lines".into(), serde_json::json!(lines));
            control.card_name = Some(shown);
        }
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
            radius: if screen == "help-window" && self.record.faults().is("helpwin-square-corners")
            {
                control.kind.radius()
            } else {
                control
                    .kind
                    .corner(control.own_height(), control.width, scale)
            },
            shrinks: control.shrinks,
            extra,
            fields: control.fields.clone(),
        };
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
        } else if self.record.faults().is("disabled-label-full-ink")
            && matches!(
                control.kind,
                Kind::Segment
                    | Kind::Button
                    | Kind::ButtonSmall
                    | Kind::ButtonBar
                    | Kind::ButtonLarge
                    | Kind::Chip
            )
        {
            self.label_at_full_ink(
                &control,
                body.opacity(t::DISABLED_OPACITY).into_any_element(),
            )
        } else {
            body.opacity(t::DISABLED_OPACITY).into_any_element()
        };
        self.record.wrap_inset(spec, body, inset)
    }

    /// A text caret's motion: it glides over `CARET_GLIDE_MS` on the rulebook's curve to `target` (logical px in its
    /// text) after a click or a jump, at once with animations off; and with `blink` (the config's blink, when it last
    /// restarted in motion time, whether the window has the focus) it blinks, fading softly with animations on and
    /// cutting at half the blink time with them off (and with the planted `caret-blink-cuts`). Writes the caret's
    /// `motion` line under `key` but for its place, which the caret's measuring child writes as it is painted
    /// ([`ControlRecord::motion_place`]). Returns where to draw it and its blink.
    pub fn caret(
        &self,
        key: &str,
        (target, step): ((f32, f32), f32),
        blink: Option<(Blink, f64, bool)>,
        window: &mut Window,
    ) -> ((f32, f32), motion::BlinkNow) {
        let faults = self.record.faults();
        let mut how = self.moves(motion::CARET_GLIDE_MS, Curve::Ease, window);
        let soft = how.animate && !faults.is("caret-blink-cuts");
        // A move to the next or the previous place on its line (a typed character, an arrow) keeps up with the keys;
        // only a jump glides. The planted `caret-glide-snaps` fault moves the caret at once.
        let stepped = motion::target("caret-x", key)
            .zip(motion::target("caret-y", key))
            .is_some_and(|(x, y)| {
                y == target.1 && x != target.0 && (x - target.0).abs() <= step + 0.01
            });
        if stepped || faults.is("caret-glide-snaps") {
            how.animate = false;
        }
        let x = motion::drive("caret-x", key, None, target.0, how);
        let y = motion::drive("caret-y", key, None, target.1, how);
        let blinking = match blink {
            Some((blink, start, true)) => motion::caret_blink(&blink, motion::now() - start, soft),
            _ => motion::BlinkNow::REST,
        };
        let gliding = !x.done || !y.done;
        let progress = if x.done { y.progress } else { x.progress };
        // The planted `caret-glide-stalls` fault asks for no frame after the glide's first half, so its last frame
        // is never drawn: the caret rests short of its target until something else draws.
        let stalls = faults.is("caret-glide-stalls") && progress >= 0.5;
        if (gliding && !stalls) || blinking.fading || (!blinking.resting && motion::test_clock()) {
            motion::keep_moving(window);
        }
        let sample = motion::Sample {
            value: x.value,
            progress,
            done: !gliding && blinking.resting,
            animated: x.animated || y.animated || !blinking.resting,
        };
        let mut fields = serde_json::Map::new();
        fields.insert("opacity".into(), serde_json::json!(blinking.opacity));
        self.record.motion("caret", key, sample, fields);
        ((x.value, y.value), blinking)
    }

    /// How far a control's hover fill has come in: the rulebook's curve over `MOTION_FAST_MS` from when the pointer
    /// came over it, at once with animations off or in an unfocused window. Writes the control's `hover` line (its
    /// fill's share, 0 away from the pointer) for every kind with a hover fill, and returns the share to draw the
    /// hover fill at (1 in every other state, whose fill is drawn whole).
    fn hover_motion(
        &self,
        control: &Control,
        state: State,
        since: Option<f64>,
        window: &mut Window,
    ) -> f32 {
        let kind = control.kind;
        // The planted `hover-rows-snap` fault shows list rows' and tabs' hover fill at once.
        let snaps =
            self.record.faults().is("hover-rows-snap") && matches!(kind, Kind::ListRow | Kind::Tab);
        let animate = self.moves(t::MOTION_FAST_MS, Curve::Ease, window).animate && !snaps;
        let (share, progress) = match since {
            Some(since) if state == State::Hover && animate => {
                let progress =
                    (((motion::now() - since) as f32) / t::MOTION_FAST_MS).clamp(0.0, 1.0);
                (hover_progress(progress * t::MOTION_FAST_MS, true), progress)
            }
            Some(_) if state == State::Hover => (1.0, 1.0),
            _ => (0.0, 1.0),
        };
        if progress < 1.0 {
            motion::keep_moving(window);
        }
        let has_fill = !matches!(
            kind,
            Kind::Switch | Kind::Slider | Kind::Field | Kind::TextArea | Kind::ThemeCard
        ) && !control.primary
            && fill(kind, State::Hover, false, control.checked, &self.colors).is_some();
        if has_fill {
            let sample = motion::Sample {
                value: share,
                progress,
                done: progress >= 1.0,
                animated: animate,
            };
            let mut fields = serde_json::Map::new();
            fields.insert("fill".into(), serde_json::json!(share));
            self.record.motion_strongest(
                "hover",
                &format!("id:{}", control.id),
                "fill",
                sample,
                fields,
            );
        }
        if state == State::Hover { share } else { 1.0 }
    }

    /// A field's focus ring and border fade in over `MOTION_FAST_MS` when it takes the keyboard (by a click or a
    /// key) and out when it loses it. Writes the field's `field-ring` line; returns the share to draw them at.
    fn ring_motion(
        &self,
        screen: &'static str,
        control: &Control,
        focus: &FocusHandle,
        window: &mut Window,
    ) -> f32 {
        let target = if focus.is_focused(window) { 1.0 } else { 0.0 };
        let mut how = self.moves(t::MOTION_FAST_MS, Curve::Ease, window);
        // The planted `field-ring-snaps` fault shows and hides the ring at once.
        if self.record.faults().is("field-ring-snaps") {
            how.animate = false;
        }
        let sample = motion::drive(
            "field-ring",
            &format!("{screen}:{}", control.id),
            None,
            target,
            how,
        );
        if !sample.done {
            motion::keep_moving(window);
        }
        let mut fields = serde_json::Map::new();
        fields.insert("ring_opacity".into(), serde_json::json!(sample.value));
        self.record.motion_strongest(
            "field-ring",
            &format!("id:{}", control.id),
            "ring_opacity",
            sample,
            fields,
        );
        sample.value
    }

    /// A theme card's check fades in over `MOTION_FAST_MS` when its theme is chosen, and out when another is. Writes
    /// the card's `check-mark` line; returns the check's strength to draw.
    fn check_motion(
        &self,
        screen: &'static str,
        control: &Control,
        window: &mut Window,
    ) -> Option<f32> {
        let card = control.card.as_ref()?;
        let target = match card.mark {
            theme_card::Mark::None => 0.0,
            theme_card::Mark::Chosen => 1.0,
            theme_card::Mark::Saved => t::THEME_SAVED_CHECK_STRENGTH,
        };
        let mut how = self.moves(t::MOTION_FAST_MS, Curve::Ease, window);
        // The planted `check-mark-snaps` fault shows and hides the check at once.
        if self.record.faults().is("check-mark-snaps") {
            how.animate = false;
        }
        // Keyed by the card's set and the theme's name: a card's place in its list may change as its theme is chosen,
        // and the same theme has a card in the dark set and one in the light set, each with its own check.
        let set = control.group.map_or("", |group| group.name);
        let tween = format!("{screen}:{set}:{}", control.label);
        let sample = motion::drive("check-mark", &tween, None, target, how);
        if !sample.done {
            motion::keep_moving(window);
        }
        let started = motion::began("check-mark", &tween).unwrap_or(0.0);
        let mut fields = serde_json::Map::new();
        fields.insert("opacity".into(), serde_json::json!(sample.value));
        self.record.motion_latest(
            "check-mark",
            &format!("theme:{}", control.label),
            started,
            sample,
            fields,
        );
        Some(sample.value)
    }

    /// A segment's part in its switcher's plate: the first segment of a group paints it; the selected one sends it
    /// over `MOTION_FAST_MS` from where it is drawn to its own box (as last drawn) and writes the `segment` line,
    /// keyed by the group. None for a segment outside a group.
    fn plate_motion(
        &self,
        screen: &'static str,
        control: &Control,
        state: State,
        window: &mut Window,
    ) -> Option<PlatePart> {
        let group = control.group?;
        let faults = self.record.faults();
        // The planted `plates-shared` fault drops the per-switcher key so two visible switchers with the same
        // group name (command bars or agent strips in a split tab) fight over one plate animation.
        let instance = (!faults.is("plates-shared"))
            .then_some(control.plate_group)
            .flatten();
        let (first, plate, paints) = {
            let mut plates = self.plates.borrow_mut();
            match plates.get(&(screen, group.name, instance)) {
                Some((first, plate)) => (*first, Rc::clone(plate), false),
                None => {
                    let plate: Rc<RefCell<Option<Plate>>> = Rc::default();
                    plates.insert(
                        (screen, group.name, instance),
                        (control.id, Rc::clone(&plate)),
                    );
                    (control.id, plate, true)
                }
            }
        };
        let mut part = PlatePart {
            segment: (screen, control.id),
            paints: paints.then(|| Rc::clone(&plate)),
            lifted: false,
        };
        // The planted `segment-flat` fault draws the selected segment without its raised fill: no plate either.
        if control.checked != Some(true) || faults.segment_flat() {
            return Some(part);
        }
        let boxes = SEGMENT_BOXES.with(|boxes| {
            let boxes = boxes.borrow();
            Some((
                *boxes.get(&(screen, first))?,
                *boxes.get(&(screen, control.id))?,
            ))
        });
        // Until the segments have been drawn once, the selected one draws its own fill.
        let Some((first_box, own)) = boxes else {
            return Some(part);
        };
        let mut how = self.moves(t::MOTION_FAST_MS, Curve::Ease, window);
        // The planted `segment-plate-snaps` fault moves the plate at once.
        if faults.is("segment-plate-snaps") {
            how.animate = false;
        }
        let key = format!("{screen}:{}:{first}", group.name);
        let left = motion::drive(
            "segment-left",
            &key,
            None,
            f32::from(own.origin.x - first_box.origin.x),
            how,
        );
        let width = motion::drive("segment-width", &key, None, f32::from(own.size.width), how);
        if !left.done || !width.done {
            motion::keep_moving(window);
        }
        let mut fields = serde_json::Map::new();
        let scale = window.scale_factor();
        let hair = t::hairline(scale);
        fields.insert(
            "plate_w".into(),
            serde_json::json!((width.value + 2.0 * hair) * scale),
        );
        self.record.motion("segment", group.name, left, fields);
        // Pressed, the selected segment draws its own pressed fill, as every pressed control does; the plate, which
        // the first segment paints over its own fill, is not drawn meanwhile (its slide goes on underneath).
        if state == State::Pressed {
            *plate.borrow_mut() = None;
            return Some(part);
        }
        let kind = control.kind;
        let corner = t::painted(
            kind.corner(control.own_height(), control.width, scale),
            kind.radius(),
        );
        *plate.borrow_mut() = Some(Plate {
            left: left.value,
            width: width.value,
            corner,
            color: crate::control_look::selected_segment(&self.colors),
            edge: crate::control_look::selected_segment_edge(&self.colors),
            key: group.name.to_owned(),
        });
        part.lifted = true;
        Some(part)
    }

    /// Moves a switch's knob toward its state: a slide of `MOTION_FAST_MS` on the rulebook's curve from where the
    /// knob is drawn, or straight to its place with animations off or while the window does not have the focus.
    /// Writes the knob's `motion` line (its place is measured as it is painted) and returns how far it is from off
    /// to on, with the line's key.
    fn switch_motion(
        &self,
        control: &Control,
        kept: &gpui::Entity<Kept>,
        window: &mut Window,
        cx: &mut App,
    ) -> (f32, String) {
        let faults = self.record.faults();
        let now = motion::now();
        let curve = if faults.is("switch-knob-linear") {
            Curve::Linear
        } else {
            Curve::Ease
        };
        let how = self.moves(t::MOTION_FAST_MS, curve, window);
        let active = how.animate;
        let checked = control.checked == Some(true);
        let (sample, released) = kept.update(cx, |kept, _| {
            // A held action has flipped nothing yet: the knob heads for the state it will bring.
            let on = checked != kept.held.is_some();
            let target = if on { 1.0 } else { 0.0 };
            let knob = kept.knob.get_or_insert_with(|| Tween::rest(target));
            if !active {
                knob.finish();
            }
            knob.go(target, now, how);
            let sample = knob.sample(now);
            let released = if sample.done { kept.held.take() } else { None };
            (sample, released)
        });
        if let Some(action) = released {
            window.defer(cx, move |window, cx| action(window, cx));
        }
        if !sample.done {
            motion::keep_moving(window);
        }
        let key = match control.group {
            Some(group) if group.name.starts_with("row:") => group.name.to_owned(),
            _ => format!("id:{}", control.id),
        };
        let track = motion::blend(self.colors.accent, self.colors.primary, sample.value);
        let mut fields = serde_json::Map::new();
        fields.insert("track".into(), serde_json::json!(track));
        self.record.motion("switch", &key, sample, fields);
        (sample.value, key)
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
            (Kind::IconButton | Kind::IconButtonInline | Kind::CardButton, None) => {
                body.w(px(height))
            }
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
        // A selected segment under its switcher's sliding plate draws no raised fill of its own (pressed, it does).
        let lifted =
            control.drawn.plate.as_ref().is_some_and(|part| part.lifted) && state != State::Pressed;
        let own_fill = if pill {
            Some(with_alpha(colors.foreground, t::ACTIVE_TAB_FILL))
        } else if flat || lifted {
            None
        } else if let Some((share, _)) = &control.knob {
            // A switch's track blends from off's colour to on's as its knob slides.
            Some(motion::blend(colors.accent, colors.primary, *share))
        } else if control.danger && kind == Kind::Button && state != State::Disabled {
            Some(colors.err)
        } else {
            fill(kind, state, control.primary, control.checked, colors)
        };
        if let Some(fill) = own_fill {
            // A switch's track is not a hover fill: it keeps one look in every state.
            let strength = if state == State::Hover
                && !control.primary
                && !control.danger
                && !pill
                && kind != Kind::Switch
            {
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
        } else if let Some(ring) = control.drawn.ring {
            // A field's border turns to the ring's colour as its ring fades in.
            let rest = border(kind, State::Rest, control.checked, colors).unwrap_or(t::TRANSPARENT);
            Some(motion::blend(rest, colors.ring, ring))
        } else if kind == Kind::AgentRow
            && state != State::Focus
            && self.record.faults().is("tool-rows-boxed")
        {
            // The planted fault: the tool row's bordered box, in the border role.
            Some(colors.border)
        } else if (control.plate_only || flat || lifted) && state != State::Focus {
            // The sliding plate has the selected segment's edge.
            None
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
        match control.drawn.ring {
            // A field's ring shows while it has the keyboard, however it got it, fading in and out.
            Some(ring) if ring > 0.0 => {
                body = body.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .opacity(ring)
                        .child(focus_ring(corner, scale, width, colors)),
                );
            }
            Some(_) => {}
            None if state == State::Focus => {
                body = body.child(focus_ring(corner, scale, width, colors));
            }
            None => {}
        }
        if let Some(part) = &control.drawn.plate {
            body = body.child(plate_canvas(part, hair, self.record.clone()));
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
            control.card_name.as_ref().unwrap_or(&control.label),
            (screen, control.id),
            (state, control.drawn.check),
            scale,
            colors,
            &self.record,
        ))
    }

    /// The pointer, the keyboard and the action, on an enabled control's body.
    /// The pointer's shape over a control: its kind's while it is enabled, not-allowed while it is disabled.
    fn cursor_of(&self, control: &Control) -> CursorStyle {
        let faults = self.record.faults();
        // The planted fault `light-cursor-pointer` shows the pointing hand over a disabled control.
        if !control.enabled && !faults.disabled_keeps_cursor() && !faults.is("light-cursor-pointer")
        {
            return CursorStyle::OperationNotAllowed;
        }
        match control.kind.cursor() {
            CursorStyle::IBeam if faults.field_pointer() => CursorStyle::PointingHand,
            CursorStyle::IBeam if faults.is("field-cursor-arrow") => CursorStyle::Arrow,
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
        let building_slot = self.building.borrow().clone();
        if reached {
            let bounds: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
            let stop = Stop {
                screen,
                id: control.id,
                focus: focus.clone(),
                bounds: Rc::clone(&bounds),
            };
            match &building_slot {
                Some((name, _)) => self
                    .slot_stops
                    .borrow_mut()
                    .entry(name.clone())
                    .or_default()
                    .push(stop),
                None => self.stops.borrow_mut().push(stop),
            }
            body = body.child(
                canvas(move |drawn, _, _| bounds.set(Some(drawn)), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            );
        }
        if let Some(group) = control.group {
            let key = (screen, group.name);
            {
                let mut store = self.groups.borrow_mut();
                match &building_slot {
                    Some((name, _)) => store
                        .slots
                        .entry(name.clone())
                        .or_default()
                        .entry(key)
                        .or_default()
                        .push(focus.clone()),
                    None => store.direct.entry(key).or_default().push(focus.clone()),
                }
            }
            let groups = Rc::clone(&self.groups);
            let own = focus.clone();
            body = body.on_key_down(move |event: &KeyDownEvent, window, cx| {
                let Some(step) = group.axis.step(event.keystroke.key.as_str()) else {
                    return;
                };
                let handles = groups.borrow().handles(key);
                let next = handles
                    .iter()
                    .position(|handle| *handle == own)
                    .and_then(|index| index.checked_add_signed(step))
                    .and_then(|target| handles.get(target).cloned());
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
        let on_change = building_slot.and_then(|(_, notify)| notify);
        let hovered = kept.clone();
        let hover_notify = on_change.clone();
        body = body.on_hover(move |inside: &bool, _, cx| {
            let since = inside.then(motion::current);
            let mut changed = false;
            let notify_slot = hover_notify.is_some();
            hovered.update(cx, |kept, cx| {
                if kept.hover_since.is_some() != since.is_some() {
                    changed = true;
                }
                kept.hover_since = since;
                if !notify_slot {
                    cx.notify();
                }
            });
            if changed && let Some(notify) = &hover_notify {
                notify(cx);
            }
        });
        let (down, up, up_out) = (kept.clone(), kept.clone(), kept.clone());
        let release_notify = on_change.clone();
        let release = move |kept: &gpui::Entity<Kept>, cx: &mut App| {
            let mut changed = false;
            let notify_slot = release_notify.is_some();
            kept.update(cx, |kept, cx| {
                if kept.pressed {
                    kept.pressed = false;
                    changed = true;
                    if !notify_slot {
                        cx.notify();
                    }
                }
            });
            if changed && let Some(notify) = &release_notify {
                notify(cx);
            }
        };
        let release_out = release.clone();
        body = body
            .on_mouse_up(MouseButton::Left, move |_, _, cx| release(&up, cx))
            .on_mouse_up_out(MouseButton::Left, move |_, _, cx| release_out(&up_out, cx));
        let Some(action) = control.action else {
            let press_notify = on_change;
            return body
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    press(&down, kind, press_notify.is_none(), window, cx);
                    if let Some(notify) = &press_notify {
                        notify(cx);
                    }
                })
                .into_any_element();
        };
        let record = self.record.clone();
        let label = control.label.clone();
        let id = control.id;
        let fire = Rc::clone(&action);
        let early = (record.clone(), label.clone());
        let keeps_press = control.inside.is_some();
        // The planted `state-waits-for-motion` fault holds a switch's action until its knob has arrived.
        let held =
            (kind == Kind::Switch && faults.is("state-waits-for-motion")).then(|| kept.clone());
        let press_notify = on_change;
        body.on_mouse_down(MouseButton::Left, move |_, window, cx| {
            press(&down, kind, press_notify.is_none(), window, cx);
            if let Some(notify) = &press_notify {
                notify(cx);
            }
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
            if let Some(kept) = &held {
                let action = Rc::clone(&action);
                kept.update(cx, |kept, cx| {
                    if kept.held.is_none() {
                        kept.held = Some(action);
                        cx.notify();
                    }
                });
                return;
            }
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
            let (share, key) = control.knob.clone().unwrap_or_else(|| {
                let on = control.checked == Some(true);
                (if on { 1.0 } else { 0.0 }, format!("id:{}", control.id))
            });
            let measure = self.record.motion_left("switch", key, "knob_x");
            return switch_knob(share, scale, colors, measure);
        }
        if kind == Kind::Slider {
            return slider_knob(control.slider, scale, colors);
        }
        let ink = label_ink(control, colors);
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
                // While the folder's rows fold its chevron turns from right (shut) to down (open).
                let icon = match control.drawn.turn {
                    Some(degrees) => svg().data(Icon::ChevronRight.svg()).with_transformation(
                        gpui::Transformation::rotate(gpui::radians(degrees.to_radians())),
                    ),
                    None if open => svg().data(Icon::ChevronDown.svg()),
                    None => svg().data(Icon::ChevronRight.svg()),
                };
                room = room.child(
                    icon.size(px(t::ROW_CHEVRON_SIZE))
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
fn press(
    kept: &gpui::Entity<Kept>,
    kind: Kind,
    notify_kept: bool,
    window: &mut Window,
    cx: &mut App,
) {
    if !kind.takes_focus_on_click() {
        window.prevent_default();
    }
    kept.update(cx, |kept, cx| {
        kept.pressed = true;
        if notify_kept {
            cx.notify();
        }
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
        let plate_group = switcher.segments.first().map(|(id, _)| *id);
        for (index, (id, label)) in switcher.segments.iter().enumerate() {
            let choose = Rc::clone(&switcher.choose);
            let mut segment = Control::new(Kind::Segment, *id, (*label).to_owned());
            segment.plate_group = plate_group;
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

/// A segment's measuring child, which keeps its box for the next frame's plate; on a switcher's first segment it
/// also paints the plate behind the selected segment (its box grown by the segments' edge, `hair`) and writes the
/// plate's left edge into the `segment` line, in device px as painted.
fn plate_canvas(part: &PlatePart, hair: f32, record: ControlRecord) -> AnyElement {
    let segment = part.segment;
    let paints = part.paints.clone();
    canvas(
        move |bounds, _, _| {
            SEGMENT_BOXES.with(|boxes| boxes.borrow_mut().insert(segment, bounds));
        },
        move |bounds, (), window, _| {
            let Some(plate) = paints.as_ref().and_then(|plate| plate.borrow().clone()) else {
                return;
            };
            let place = Bounds::new(
                gpui::point(
                    bounds.origin.x + px(plate.left - hair),
                    bounds.origin.y - px(hair),
                ),
                gpui::size(
                    px(plate.width + 2.0 * hair),
                    bounds.size.height + px(2.0 * hair),
                ),
            );
            let mut quad = gpui::PaintQuad::new(place)
                .background(paint(plate.color, 1.0))
                .corner_radii(gpui::Corners::all(px(plate.corner)));
            if let Some(edge) = plate.edge {
                quad = quad.border_widths(px(hair)).border_color(paint(edge, 1.0));
            }
            window.paint_quad(quad);
            let left = f32::from(place.origin.x) * window.scale_factor();
            record.motion_field("segment", &plate.key, "plate_x", serde_json::json!(left));
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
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

/// A switch's knob: `SPACE_2` in from the track's outer edge, at the left when off (`share` 0) and at the right when
/// on (`share` 1), and `share` of the way between while it slides; its colour blends from off's to on's with it.
/// `measure` is placed inside the knob, to write where it is drawn.
fn switch_knob(share: f32, scale: f32, colors: &Colors, measure: AnyElement) -> AnyElement {
    let knob = t::SWITCH_CONTROL_HEIGHT - 2.0 * t::SPACE_2;
    let ink = motion::blend(colors.muted_foreground, colors.primary_foreground, share);
    // From the inside of the track's edge: off sits `SPACE_2` in from the outer edge, on as far from the other side.
    let travel = t::SWITCH_CONTROL_WIDTH - 2.0 * t::SPACE_2 - knob;
    let mut left = t::SPACE_2 - t::hairline(scale) + share * travel;
    if share <= 0.0 || share >= 1.0 {
        // At rest the knob's edge is on a whole device pixel, as every edge is.
        left = (left * scale).round() / scale;
    }
    div()
        .flex()
        .size_full()
        .items_center()
        .child(
            div()
                .relative()
                .flex_none()
                .ml(px(left))
                .size(px(knob))
                .rounded(px(t::pill(knob, scale)))
                .bg(paint(ink, 1.0))
                .child(measure),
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

/// A control's label colour: the primary button's ink, a muted one for a field's placeholder and an unselected segment,
/// else the foreground.
fn label_ink(control: &Control, colors: &Colors) -> Color {
    let kind = control.kind;
    if control.primary || (control.danger && kind == Kind::Button) {
        colors.primary_foreground
    } else if kind == Kind::Field {
        // A field without content shows its name as a placeholder.
        colors.muted_foreground
    } else if kind == Kind::Segment && control.checked != Some(true) {
        // Only the selected segment's text is at full strength.
        colors.muted_foreground
    } else {
        colors.foreground
    }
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
