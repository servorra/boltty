//! Moving tabs and projects in the side tabs (mockups/tab-reorder.html and its Rules).
//!
//! A press on a tab row or a project header that moves more than [`DRAG_THRESHOLD`] is a drag; less is a click, which
//! does what it does today. While a drag lasts the row stays where it is, dimmed, a card with its name follows the
//! pointer, and a 2 px line in the theme's blue shows where it will land: above the middle of a tab (with its pane
//! rows) before it, below the middle after it. A tab stays in its project; over another project, the filter, the empty
//! list or anything outside the side tabs there is no line, the pointer shows "not allowed" and a release changes
//! nothing. A project's line is only between whole projects; Other stays last and cannot be dragged. Esc, or the
//! window losing the keyboard, cancels at once with the button still held. A long list scrolls while the pointer is
//! within [`EDGE`] of its top or bottom edge. Nothing moves while the filter has text, nor for the few tabs a folded
//! project still shows; with grouping off a tab goes anywhere in the one list.
//!
//! Ctrl+Shift+Page Up and Page Down do the same moves one place at a time: the tab of a focused side row, the project
//! whose header has the keyboard, or from a pane the shown tab. They stop at the ends.
//!
//! The order is the session server's tab order (the workspace's groups), one order every window and agent sees: a
//! move rewrites it with a workspace_set, projects in the order of their first tab and each project's tabs together.

use std::{cell::RefCell, collections::HashMap, path::{Path, PathBuf}, rc::Rc, time::Duration};

use gpui::{
    AnyElement, Bounds, Context, CursorStyle, IntoElement, ParentElement, Pixels, Point, Styled,
    Window, deferred, div, point, px, svg,
};
use serde_json::json;

use super::{MainWindow, side_tabs::escape};
use super::own_places::{self, Landing};
use crate::{control_look::paint, controls::interface_font, icons::Icon, tokens as t};

/// How far the pointer moves with the button held before a press is a drag, as with the title bar's tabs.
const DRAG_THRESHOLD: f32 = 4.0;
/// The list scrolls while the pointer is this close to its top or bottom edge.
const EDGE: f32 = 24.0;
/// How far the list scrolls per step at an edge, and how often it steps.
const EDGE_STEP: f32 = 14.0;
const EDGE_EVERY: Duration = Duration::from_millis(30);
/// The drop line's thickness, and the gap between the list's rows it lies in.
const LINE: f32 = 2.0;
const ROW_GAP: f32 = t::SPACE_2;
/// The card that follows the pointer: its size and where it sits from the pointer (the mockup's).
const CARD_WIDTH: f32 = 212.0;
const CARD_HEIGHT: f32 = 32.0;
const CARD_LEFT: f32 = -24.0;
const CARD_TOP: f32 = 8.0;
/// The dragged row's opacity while it waits in its place.
pub(super) const MOVING_OPACITY: f32 = 0.38;
/// The drop line's landmark, and the card's.
const DROP_LINE: &str = "side-drop-line";
const DRAG_CARD: &str = "side-drag";
/// The place for a new group, and the header a tab is about to join.
const NEW_GROUP: &str = "side-new-group";
const HEAD_DROP: &str = "side-head-drop";

/// What a drag moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Moving {
    /// A tab, by its first pane (stable while the tab's place in the list changes).
    Tab(String),
    /// A project, by its key (its top folder; None is Other, which only the planted `other-draggable` drags).
    Project(Option<PathBuf>),
}

/// What takes the keyboard at the next frame after a key moved it: a tab's row, or a project's header.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Refocus {
    Tab(usize),
    Head(Option<PathBuf>),
}

/// Where a release would land: a slot among the moved thing's siblings, counted with it still in place (0 before the
/// first, the count after the last), and the drop line's box. `flat` is set only by the planted faults that drop into
/// another project's rows: the place in the server's order the moved tabs go before.
#[derive(Clone, Debug)]
struct Slot {
    place: usize,
    line: Bounds<Pixels>,
    flat: Option<usize>,
    /// Another project or group the tab goes to, or a new one; `line` is then the whole box that lights up when it is a
    /// header's or the new group's.
    into: Option<Landing>,
}

/// A press on a side row or header, until its release.
pub(super) struct SideDrag {
    pub(super) moving: Moving,
    start: Point<Pixels>,
    pointer: Point<Pixels>,
    pub(super) moved: bool,
    /// Esc or the window losing the keyboard ended it; the release only ends the press.
    cancelled: bool,
    /// The window had the keyboard at some frame of the press. Only a window that had it can lose it: one that never
    /// had it (a seat with no keyboard, a pointer-only setup) keeps its drag.
    had_keyboard: bool,
    slot: Option<Slot>,
    /// Over a place a release changes nothing at (another project, outside the side tabs): "not allowed".
    pub(super) refused: bool,
    /// The card's text, and its second line for a project ("3 tabs").
    label: String,
    detail: String,
    /// The list is scrolling at one of its edges (-1 up, 1 down).
    edge: f32,
}

/// One project of the side list as the last frame drew it (or, with grouping off, the whole list).
#[derive(Clone, Debug, Default)]
pub(super) struct Laid {
    pub(super) key: Option<PathBuf>,
    pub(super) head: bool,
    pub(super) open: bool,
    /// Its tabs drawn under the header, in order.
    pub(super) tabs: Vec<usize>,
}

/// Where the side list's headers and rows were drawn, for the drag that starts on them.
#[derive(Clone, Default)]
pub(super) struct SidePlaces {
    /// Each tab's box with its pane rows, by tab index.
    tabs: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    heads: Rc<RefCell<HashMap<Option<PathBuf>, Bounds<Pixels>>>>,
}

/// The smallest box holding both.
fn union(a: Bounds<Pixels>, b: Bounds<Pixels>) -> Bounds<Pixels> {
    let left = a.origin.x.min(b.origin.x);
    let top = a.origin.y.min(b.origin.y);
    let right = (a.origin.x + a.size.width).max(b.origin.x + b.size.width);
    let bottom = (a.origin.y + a.size.height).max(b.origin.y + b.size.height);
    Bounds::new(point(left, top), gpui::size(right - left, bottom - top))
}

fn top(bounds: Bounds<Pixels>) -> f32 {
    f32::from(bounds.origin.y)
}

fn bottom(bounds: Bounds<Pixels>) -> f32 {
    f32::from(bounds.origin.y + bounds.size.height)
}

impl SidePlaces {
    pub(super) fn clear(&self) {
        self.tabs.borrow_mut().clear();
        self.heads.borrow_mut().clear();
    }

    /// A measuring child for tab `tab`'s row or one of its pane rows: the tab's box grows to hold each.
    pub(super) fn tab(&self, tab: usize) -> AnyElement {
        let tabs = Rc::clone(&self.tabs);
        super::drag::measure(move |bounds| {
            let mut tabs = tabs.borrow_mut();
            let grown = tabs.get(&tab).map_or(bounds, |old| union(*old, bounds));
            tabs.insert(tab, grown);
        })
    }

    /// A measuring child for project `key`'s header.
    pub(super) fn head(&self, key: Option<PathBuf>) -> AnyElement {
        let heads = Rc::clone(&self.heads);
        super::drag::measure(move |bounds| {
            heads.borrow_mut().insert(key.clone(), bounds);
        })
    }

    pub(super) fn tab_box(&self, tab: usize) -> Option<Bounds<Pixels>> {
        self.tabs.borrow().get(&tab).copied()
    }

    fn head_box(&self, key: &Option<PathBuf>) -> Option<Bounds<Pixels>> {
        self.heads.borrow().get(key).copied()
    }
}

/// Moves the item at `from` to `slot`, a place counted with the item still in it (0 before the first, `len` after the
/// last). A slot right before or right after the item leaves the list as it was.
pub(super) fn move_to<T>(list: &mut Vec<T>, from: usize, slot: usize) {
    if from >= list.len() || slot > list.len() {
        return;
    }
    let item = list.remove(from);
    let to = if slot > from { slot - 1 } else { slot };
    list.insert(to, item);
}

/// The slot among `spans` (top to bottom, the siblings' boxes) that `y` points at: before a box when above its middle,
/// after it when below; None outside them all (the space between two of them counts as the lower one's top).
fn slot_at(spans: &[Bounds<Pixels>], y: f32) -> Option<(usize, bool)> {
    let first = spans.first()?;
    let last = spans.last()?;
    if y < top(*first) || y >= bottom(*last) + ROW_GAP {
        return None;
    }
    let index = spans
        .iter()
        .rposition(|span| y >= top(*span) - ROW_GAP)
        .unwrap_or(0);
    let span = spans[index];
    let middle = (top(span) + bottom(span)) / 2.0;
    Some((index, y >= middle))
}

/// The drop line for a place before (`after` false) or after the box `span`, centred on that edge of it.
fn edge_line(span: Bounds<Pixels>, after: bool, off_by_one: bool) -> Bounds<Pixels> {
    let mut y = if after { bottom(span) } else { top(span) } - LINE / 2.0;
    // The planted `drop-line-off-by-one` draws the line one row lower than the drop lands.
    if off_by_one {
        y += bottom(span) - top(span) + ROW_GAP;
    }
    Bounds::new(
        point(span.origin.x, px(y)),
        gpui::size(span.size.width, px(LINE)),
    )
}

impl MainWindow {
    /// Whether a drag may start here now: side tabs open (not the rail), no filter text (but under the planted
    /// `filter-ignored`), no rename going on.
    fn side_drag_allowed(&self) -> bool {
        let filtered =
            !self.side.filter.is_empty() && !self.kit.record().faults().is("filter-ignored");
        self.vertical() && !self.side_folded() && !filtered && self.renaming().is_none()
    }

    /// The tab or project currently being dragged in the side tabs, so its section stays drawn while scrolling.
    pub(super) fn side_drag_pinned(&self) -> (Option<usize>, Option<Option<PathBuf>>) {
        let Some(super::drag::Drag::Side(drag)) = &self.drag else {
            return (None, None);
        };
        if drag.cancelled {
            return (None, None);
        }
        match &drag.moving {
            Moving::Tab(id) => (self.tab_by_first_pane(id), None),
            Moving::Project(key) => (None, Some(key.clone())),
        }
    }

    /// The tab whose first pane is `id`, by its place in the workspace.
    pub(super) fn tab_by_first_pane(&self, id: &str) -> Option<usize> {
        self.workspace
            .groups
            .iter()
            .position(|group| group.layout.leaves().first().map(String::as_str) == Some(id))
    }

    /// The project of the side list that holds tab `tab`, as the last frame drew it.
    fn laid_of(&self, tab: usize) -> Option<&super::side_drag::Laid> {
        self.side.laid.iter().find(|laid| laid.tabs.contains(&tab))
    }

    /// A press on tab `tab`'s row: it may become a drag. A tab of a folded project (one it still shows because it needs
    /// you) does not move.
    pub(super) fn press_side_tab(
        &mut self,
        tab: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.side_drag_allowed() {
            return;
        }
        if self.grouped() && !self.laid_of(tab).is_some_and(|laid| laid.open) {
            return;
        }
        let Some(id) = self
            .workspace
            .groups
            .get(tab)
            .and_then(|group| group.layout.leaves().first().cloned())
        else {
            return;
        };
        self.places_ready();
        let label = self.side_row_title(tab);
        self.begin_side_drag(Moving::Tab(id), position, label, String::new(), cx);
    }

    /// A press on project `key`'s header: it may become a drag. Other never moves.
    pub(super) fn press_side_head(
        &mut self,
        key: Option<PathBuf>,
        label: String,
        tabs: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if key.is_none() && !self.kit.record().faults().is("other-draggable") {
            return;
        }
        if !self.side_drag_allowed() {
            return;
        }
        let detail = format!("{tabs} tab{}", if tabs == 1 { "" } else { "s" });
        self.begin_side_drag(Moving::Project(key), position, label, detail, cx);
    }

    fn begin_side_drag(
        &mut self,
        moving: Moving,
        position: Point<Pixels>,
        label: String,
        detail: String,
        cx: &mut Context<Self>,
    ) {
        self.drag = Some(super::drag::Drag::Side(SideDrag {
            moving,
            start: position,
            pointer: position,
            moved: false,
            cancelled: false,
            had_keyboard: false,
            slot: None,
            refused: false,
            label,
            detail,
            edge: 0.0,
        }));
        cx.notify();
    }

    /// The title a tab's row shows, escaped, for the card that follows the pointer.
    fn side_row_title(&self, tab: usize) -> String {
        match self
            .workspace
            .groups
            .get(tab)
            .and_then(|group| group.name.as_ref())
        {
            Some(name) if self.tab_named(tab) => escape(name),
            _ => self.tab_auto_title(tab),
        }
    }

    /// The pointer moved while a side press lasts: past the threshold it is a drag, and the line follows it.
    pub(super) fn side_drag_to(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(super::drag::Drag::Side(drag)) = &mut self.drag else {
            return;
        };
        if drag.cancelled {
            return;
        }
        drag.pointer = position;
        if !drag.moved {
            let dx = f32::from(position.x - drag.start.x);
            let dy = f32::from(position.y - drag.start.y);
            if dx.hypot(dy) <= DRAG_THRESHOLD {
                return;
            }
            drag.moved = true;
            // The planted `drag-shows-tab` shows the dragged tab, which a drag never does.
            if let Moving::Tab(id) = drag.moving.clone()
                && self.kit.record().faults().is("drag-shows-tab")
                && let Some(tab) = self.tab_by_first_pane(&id)
            {
                self.act(window, cx, move |this, _, _| this.select_tab(tab));
            }
        }
        self.aim_side(cx);
        self.side_edge_scroll(window, cx);
        cx.notify();
    }

    /// Works out where a release at the pointer would land, and whether it is refused.
    fn aim_side(&mut self, _cx: &mut Context<Self>) {
        let Some(super::drag::Drag::Side(drag)) = &self.drag else {
            return;
        };
        let (moving, pointer) = (drag.moving.clone(), drag.pointer);
        let (slot, refused) = self.side_aim(&moving, pointer);
        if let Some(super::drag::Drag::Side(drag)) = &mut self.drag {
            drag.slot = slot;
            drag.refused = refused;
        }
    }

    /// Where `moving` would land with the pointer at `pointer`: the slot (None for no line), and whether the place is
    /// refused (no line, the "not allowed" pointer).
    fn side_aim(&self, moving: &Moving, pointer: Point<Pixels>) -> (Option<Slot>, bool) {
        let faults = self.kit.record().faults();
        let list = self.side.scroll.bounds();
        let (x, y) = (f32::from(pointer.x), f32::from(pointer.y));
        let inside = x >= f32::from(list.origin.x)
            && x < f32::from(list.origin.x + list.size.width)
            && y >= f32::from(list.origin.y)
            && y < f32::from(list.origin.y + list.size.height);
        if !inside {
            return (None, true);
        }
        let off_by_one = faults.is("drop-line-off-by-one");
        // Only the rows on screen have boxes (a long list paints what it shows): the siblings are matched to them.
        let measured = |tabs: &[usize]| -> Vec<(usize, Bounds<Pixels>)> {
            tabs.iter()
                .enumerate()
                .filter_map(|(at, &tab)| self.side_places.tab_box(tab).map(|span| (at, span)))
                .collect()
        };
        match moving {
            Moving::Tab(id) => {
                let Some(tab) = self.tab_by_first_pane(id) else {
                    return (None, true);
                };
                let siblings: Vec<usize> = if self.grouped() {
                    match self.laid_of(tab) {
                        Some(laid) => laid.tabs.clone(),
                        None => return (None, true),
                    }
                } else {
                    self.side
                        .laid
                        .iter()
                        .flat_map(|laid| laid.tabs.clone())
                        .collect()
                };
                let shown = measured(&siblings);
                let spans: Vec<Bounds<Pixels>> = shown.iter().map(|(_, span)| *span).collect();
                if let Some((index, after)) = slot_at(&spans, y) {
                    let at = shown[index].0;
                    // Over its own row: no line, and a release changes nothing.
                    if siblings[at] == tab {
                        return (None, false);
                    }
                    let line = edge_line(spans[index], after, off_by_one);
                    return (
                        Some(Slot {
                            place: at + usize::from(after),
                            line,
                            flat: None,
                            into: None,
                        }),
                        false,
                    );
                }
                // The planted `drag-crosses-projects` takes a drop on another project's tab: before or after it in the
                // server's order.
                if faults.is("drag-crosses-projects") {
                    for laid in self
                        .side
                        .laid
                        .iter()
                        .filter(|laid| !laid.tabs.contains(&tab))
                    {
                        let shown = measured(&laid.tabs);
                        let spans: Vec<Bounds<Pixels>> =
                            shown.iter().map(|(_, span)| *span).collect();
                        if let Some((index, after)) = slot_at(&spans, y) {
                            let at = shown[index].0;
                            let flat = laid.tabs[at] + usize::from(after);
                            let line = edge_line(spans[index], after, off_by_one);
                            return (
                                Some(Slot {
                                    place: at + usize::from(after),
                                    line,
                                    flat: Some(flat),
                                    into: None,
                                }),
                                false,
                            );
                        }
                    }
                }
                match self.elsewhere_at(tab, pointer) {
                    Some(slot) => (Some(slot), false),
                    None => (None, true),
                }
            }
            Moving::Project(None) => (None, true),
            Moving::Project(Some(key)) => {
                let movable: Vec<&Laid> = self
                    .side
                    .laid
                    .iter()
                    .filter(|laid| laid.key.is_some() && laid.head)
                    .collect();
                // Each project's box: its header and its rows, as much of them as is on screen.
                let shown: Vec<(usize, Bounds<Pixels>)> = movable
                    .iter()
                    .enumerate()
                    .filter_map(|(at, laid)| {
                        let parts = self.side_places.head_box(&laid.key).into_iter().chain(
                            laid.tabs
                                .iter()
                                .filter_map(|&tab| self.side_places.tab_box(tab)),
                        );
                        parts.reduce(union).map(|span| (at, span))
                    })
                    .collect();
                if shown.is_empty() {
                    return (None, true);
                }
                let spans: Vec<Bounds<Pixels>> = shown.iter().map(|(_, span)| *span).collect();
                // The planted `header-drops-inside` lets a header land between two rows of another project.
                if faults.is("header-drops-inside") {
                    for laid in movable.iter().filter(|laid| laid.key.as_ref() != Some(key)) {
                        let rows = measured(&laid.tabs);
                        let row_spans: Vec<Bounds<Pixels>> =
                            rows.iter().map(|(_, span)| *span).collect();
                        if let Some((index, after)) = slot_at(&row_spans, y) {
                            let at = rows[index].0 + usize::from(after);
                            if at > 0 && at < laid.tabs.len() {
                                let line = edge_line(row_spans[index], after, off_by_one);
                                return (
                                    Some(Slot {
                                        place: at,
                                        line,
                                        flat: Some(laid.tabs[at]),
                                        into: None,
                                    }),
                                    false,
                                );
                            }
                        }
                    }
                }
                // Nothing goes below Other: over it or under it there is no line.
                let other = self
                    .side
                    .laid
                    .iter()
                    .find(|laid| laid.key.is_none() && laid.head);
                if let Some(other) = other
                    && let Some(head) = self.side_places.head_box(&other.key)
                    && y >= top(head)
                {
                    return (None, true);
                }
                let last = spans.len() - 1;
                let (index, after) = if y >= bottom(spans[last]) {
                    (last, true)
                } else if y < top(spans[0]) {
                    (0, false)
                } else {
                    match slot_at(&spans, y) {
                        Some(found) => found,
                        None => return (None, true),
                    }
                };
                let at = shown[index].0;
                if movable[at].key.as_ref() == Some(key) {
                    return (None, false);
                }
                let line = edge_line(spans[index], after, off_by_one);
                (
                    Some(Slot {
                        place: at + usize::from(after),
                        line,
                        flat: None,
                        into: None,
                    }),
                    false,
                )
            }
        }
    }

    /// Where project `key` of another window would land with the pointer at `pointer` over the side list: the drop line,
    /// and the pane before whose tab it goes (None after every project). None outside the list.
    pub(super) fn arriving_project_at(
        &self,
        key: &Path,
        pointer: Point<Pixels>,
    ) -> Option<(Bounds<Pixels>, Option<String>)> {
        if !self.side.scroll.bounds().contains(&pointer) {
            return None;
        }
        let projects: Vec<&Laid> = self.side.laid.iter().filter(|laid| laid.key.is_some() && laid.head).collect();
        if let (Some(slot), _) = self.side_aim(&Moving::Project(Some(key.to_path_buf())), pointer) {
            let before = projects.get(slot.place).and_then(|laid| {
                (0..self.workspace.groups.len()).find(|&tab| self.tab_project(tab) == laid.key).and_then(|tab| self.tab_key(tab))
            });
            return Some((slot.line, before));
        }
        // Over Other, or in a list without a project: after the last project, which is above Other.
        let last = projects.iter().rev().find_map(|laid| self.laid_box(laid));
        let line = match last {
            Some(span) => edge_line(span, true, false),
            None => edge_line(self.side_places.head_box(&None)?, false, false),
        };
        Some((line, None))
    }

    /// The box of a project's header and the rows drawn under it.
    pub(super) fn laid_box(&self, laid: &Laid) -> Option<Bounds<Pixels>> {
        let rows = laid.tabs.iter().filter_map(|&tab| self.side_places.tab_box(tab));
        self.side_places.head_box(&laid.key).into_iter().chain(rows).reduce(union)
    }

    /// The box of project `key` in the side list, when it is drawn there.
    pub(super) fn project_box(&self, key: &Path) -> Option<Bounds<Pixels>> {
        let laid = self.side.laid.iter().find(|laid| laid.head && laid.key.as_deref() == Some(key))?;
        self.laid_box(laid)
    }

    /// Scrolls the list while the pointer is held within [`EDGE`] of its top or bottom edge.
    fn side_edge_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.side.scroll.bounds();
        let Some(super::drag::Drag::Side(drag)) = &mut self.drag else {
            return;
        };
        let y = f32::from(drag.pointer.y);
        let x = f32::from(drag.pointer.x);
        let within =
            x >= f32::from(list.origin.x) && x < f32::from(list.origin.x + list.size.width);
        let edge = if !within || !drag.moved || drag.cancelled {
            0.0
        } else if y < top(list) + EDGE {
            -1.0
        } else if y >= bottom(list) - EDGE {
            1.0
        } else {
            0.0
        };
        // The planted `no-edge-scroll` never scrolls.
        let edge = if self.kit.record().faults().is("no-edge-scroll") {
            0.0
        } else {
            edge
        };
        let starting = drag.edge == 0.0 && edge != 0.0;
        drag.edge = edge;
        if !starting {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(EDGE_EVERY).await;
                let going = this.update(cx, |this, cx| {
                    let Some(super::drag::Drag::Side(drag)) = &this.drag else {
                        return false;
                    };
                    if drag.edge == 0.0 || drag.cancelled {
                        return false;
                    }
                    let scroll = &this.side.scroll;
                    let max = f32::from(scroll.max_offset().y);
                    let now = f32::from(scroll.offset().y);
                    let next = (now - drag.edge * EDGE_STEP).clamp(-max, 0.0);
                    if next != now {
                        scroll.set_offset(point(scroll.offset().x, px(next)));
                    }
                    this.aim_side(cx);
                    cx.notify();
                    true
                });
                if !matches!(going, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Esc while a side press lasts: the drag ends at once, the button still held, and its release does nothing. The
    /// planted `drag-esc-ignored` lets the drag go on. True when the key was taken.
    pub(super) fn side_drag_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let ignore = self.kit.record().faults().is("drag-esc-ignored");
        let Some(super::drag::Drag::Side(drag)) = &mut self.drag else {
            return false;
        };
        if drag.cancelled {
            return true;
        }
        if !ignore {
            drag.cancelled = true;
            // The planted `drag-cancel-still-moves` keeps the slot, so the release still drops the tab there.
            if !self.kit.record().faults().is("drag-cancel-still-moves") {
                drag.slot = None;
            }
            drag.edge = 0.0;
            cx.notify();
        }
        true
    }

    /// Before a frame: a drag ends when the window loses the keyboard (but under the planted `focus-loss-ignored`).
    /// Hashes the active side drag without allocating, for cheap side-tab cache checks.
    pub(super) fn hash_side_drag(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash as _;
        match &self.drag {
            Some(super::drag::Drag::Side(drag)) => {
                1u8.hash(hasher);
                match &drag.moving {
                    Moving::Tab(pane) => {
                        0u8.hash(hasher);
                        pane.hash(hasher);
                    }
                    Moving::Project(key) => {
                        1u8.hash(hasher);
                        key.hash(hasher);
                    }
                }
                drag.moved.hash(hasher);
                drag.cancelled.hash(hasher);
                drag.refused.hash(hasher);
                if let Some(slot) = &drag.slot {
                    1u8.hash(hasher);
                    slot.place.hash(hasher);
                    slot.flat.hash(hasher);
                    f32::from(slot.line.origin.x).to_bits().hash(hasher);
                    f32::from(slot.line.origin.y).to_bits().hash(hasher);
                    f32::from(slot.line.size.width).to_bits().hash(hasher);
                    f32::from(slot.line.size.height).to_bits().hash(hasher);
                } else {
                    0u8.hash(hasher);
                }
                drag.edge.to_bits().hash(hasher);
                f32::from(drag.pointer.x).to_bits().hash(hasher);
                f32::from(drag.pointer.y).to_bits().hash(hasher);
                drag.label.hash(hasher);
            }
            _ => 0u8.hash(hasher),
        }
    }

    /// A side drag as the rows draw it, for the side view's cache key: empty without one.
    pub(super) fn side_drag_key(&self) -> String {
        match &self.drag {
            Some(super::drag::Drag::Side(drag)) => format!(
                "{:?} {} {} {} {:?} {} {:?} {:?}",
                drag.moving,
                drag.moved,
                drag.cancelled,
                drag.refused,
                drag.slot,
                drag.edge,
                drag.pointer,
                drag.label
            ),
            _ => String::new(),
        }
    }

    pub(super) fn side_drag_frame(&mut self, window: &Window) {
        if self.kit.record().faults().is("focus-loss-ignored") {
            return;
        }
        let Some(super::drag::Drag::Side(drag)) = &mut self.drag else {
            return;
        };
        if window.is_window_active() {
            drag.had_keyboard = true;
        } else if drag.had_keyboard && drag.moved && !drag.cancelled {
            drag.cancelled = true;
            drag.slot = None;
            drag.edge = 0.0;
        }
    }

    /// The release of a side press: a drag lands where its line shows. True when the release is the drag's (it must
    /// not also click the row under it).
    pub(super) fn end_side_drag(
        &mut self,
        drag: SideDrag,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if drag.cancelled {
            if let Some(slot) = drag.slot.as_ref().filter(|_| self.kit.record().faults().is("drag-cancel-still-moves")) {
                self.drop_side(&drag.moving, slot, window, cx);
            }
            cx.notify();
            return true;
        }
        if !drag.moved {
            return false;
        }
        if let Some(slot) = drag.slot {
            self.drop_side(&drag.moving, &slot, window, cx);
        }
        cx.notify();
        true
    }

    /// The pointer's shape while a side drag lasts: a closed hand, or "not allowed" where a release does nothing.
    pub(super) fn side_drag_cursor(&self) -> Option<CursorStyle> {
        match &self.drag {
            Some(super::drag::Drag::Side(drag)) if drag.moved && !drag.cancelled => {
                Some(if drag.refused {
                    CursorStyle::OperationNotAllowed
                } else {
                    CursorStyle::ClosedHand
                })
            }
            _ => None,
        }
    }

    /// Whether the side drag going on was cancelled (Esc, or the window lost the keyboard).
    pub(super) fn side_drag_cancelled(&self) -> bool {
        matches!(&self.drag, Some(super::drag::Drag::Side(drag)) if drag.cancelled)
    }

    /// Whether `moving` is being dragged now (its row draws dimmed).
    pub(super) fn side_is_moving(&self, moving: &Moving) -> bool {
        matches!(&self.drag, Some(super::drag::Drag::Side(drag)) if drag.moved && !drag.cancelled && drag.moving == *moving)
    }

    /// Whether tab `tab`'s rows draw dimmed: the tab is dragged, or the project it is in.
    pub(super) fn side_row_moving(&self, tab: usize) -> bool {
        let Some(super::drag::Drag::Side(drag)) = &self.drag else {
            return false;
        };
        if !drag.moved || drag.cancelled {
            return false;
        }
        match &drag.moving {
            Moving::Tab(id) => self.tab_key(tab).as_ref() == Some(id),
            Moving::Project(key) => self.tab_project(tab) == *key,
        }
    }

    /// The first pane of tab `tab`, which names it while it is dragged.
    pub(super) fn tab_key(&self, tab: usize) -> Option<String> {
        self.workspace
            .groups
            .get(tab)
            .and_then(|group| group.layout.leaves().first().cloned())
    }

    /// Where a release puts tab `tab` in another project or group: on a header at its end, between two of its tabs there,
    /// or in a new group. None over nothing of the kind; Other takes no tab, as it is no project.
    fn elsewhere_at(&self, tab: usize, pointer: Point<Pixels>) -> Option<Slot> {
        let slot = |place, line, into| Some(Slot { place, line, flat: None, into: Some(into) });
        let zone = self.new_group_zone()?;
        if zone.contains(&pointer) {
            return slot(0, zone, Landing::NewGroup);
        }
        let y = f32::from(pointer.y);
        for laid in self.side.laid.iter().filter(|laid| laid.head && !laid.tabs.contains(&tab)) {
            let Some(key) = laid.key.clone() else {
                continue;
            };
            if let Some(head) = self.side_places.head_box(&laid.key).filter(|head| head.contains(&pointer)) {
                return slot(laid.tabs.len(), head, Landing::In { key, on_head: true });
            }
            let rows: Vec<(usize, Bounds<Pixels>)> =
                laid.tabs.iter().enumerate().filter_map(|(at, &tab)| Some((at, self.side_places.tab_box(tab)?))).collect();
            let spans: Vec<Bounds<Pixels>> = rows.iter().map(|(_, span)| *span).collect();
            if laid.open && let Some((index, after)) = slot_at(&spans, y) {
                let place = rows[index].0 + usize::from(after);
                return slot(place, edge_line(spans[index], after, false), Landing::In { key, on_head: false });
            }
        }
        None
    }

    /// Carries out a drop: the new order goes to the server.
    fn drop_side(
        &mut self,
        moving: &Moving,
        slot: &Slot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let order = match moving {
            Moving::Tab(id) => {
                let Some(tab) = self.tab_by_first_pane(id) else {
                    return;
                };
                match &slot.into {
                    Some(Landing::NewGroup) => return self.new_group_for(tab, window, cx),
                    Some(Landing::In { key, on_head }) => {
                        return self.put_tab(tab, key, (!on_head).then_some(slot.place), window, cx);
                    }
                    None => {}
                }
                if let Some(flat) = slot.flat {
                    flat_insert(self.workspace.groups.len(), &[tab], flat)
                } else if self.grouped() {
                    let mut sections = self.section_tabs(cx);
                    let Some(section) = sections.iter_mut().find(|(_, tabs)| tabs.contains(&tab))
                    else {
                        return;
                    };
                    let from = section
                        .1
                        .iter()
                        .position(|&other| other == tab)
                        .unwrap_or(0);
                    // The slot counts the drawn tabs, which are all of an open project's tabs.
                    move_to(&mut section.1, from, slot.place);
                    sections.into_iter().flat_map(|(_, tabs)| tabs).collect()
                } else {
                    let mut order: Vec<usize> = (0..self.workspace.groups.len()).collect();
                    let drawn: Vec<usize> = self
                        .side
                        .laid
                        .iter()
                        .flat_map(|laid| laid.tabs.clone())
                        .collect();
                    let from = order.iter().position(|&other| other == tab).unwrap_or(0);
                    let to = drawn.get(slot.place).copied().map_or(order.len(), |at| {
                        order
                            .iter()
                            .position(|&other| other == at)
                            .unwrap_or(order.len())
                    });
                    move_to(&mut order, from, to);
                    order
                }
            }
            Moving::Project(None) => return,
            Moving::Project(Some(key)) => {
                let sections = self.section_tabs(cx);
                if let Some(flat) = slot.flat {
                    let tabs: Vec<usize> = sections
                        .iter()
                        .filter(|(other, _)| other.as_ref() == Some(key))
                        .flat_map(|(_, tabs)| tabs.clone())
                        .collect();
                    flat_insert(self.workspace.groups.len(), &tabs, flat)
                } else {
                    let mut sections = sections;
                    let movable: Vec<Option<PathBuf>> = self
                        .side
                        .laid
                        .iter()
                        .filter(|laid| laid.key.is_some() && laid.head)
                        .map(|laid| laid.key.clone())
                        .collect();
                    let Some(from) = sections
                        .iter()
                        .position(|(other, _)| other.as_ref() == Some(key))
                    else {
                        return;
                    };
                    // The slot counts the projects the list showed; the section at that place takes the move.
                    let to = movable
                        .get(slot.place)
                        .and_then(|at| sections.iter().position(|(other, _)| other == at))
                        .unwrap_or_else(|| {
                            sections
                                .iter()
                                .position(|(other, _)| other.is_none())
                                .unwrap_or(sections.len())
                        });
                    move_to(&mut sections, from, to);
                    if self.kit.record().faults().is("folds-lost-on-move") {
                        self.side.open.insert(Some(key.clone()));
                    }
                    sections.into_iter().flat_map(|(_, tabs)| tabs).collect()
                }
            }
        };
        self.apply_side_order(&order, window, cx);
    }

    /// The window's projects with their tabs (Other last), as the side list groups them.
    fn section_tabs(&self, cx: &gpui::App) -> Vec<(Option<PathBuf>, Vec<usize>)> {
        self.project_sections(cx)
            .into_iter()
            .map(|section| (section.key, section.tabs))
            .collect()
    }

    /// Puts the workspace's tabs in `order` (old places, new order) and writes it to the server. The shown tab stays
    /// shown. The planted `order-not-kept` changes only the window's copy.
    pub(super) fn apply_side_order(&mut self, order: &[usize], window: &mut Window, cx: &mut Context<Self>) {
        let count = self.workspace.groups.len();
        let mut seen = vec![false; count];
        if order.len() != count
            || order
                .iter()
                .any(|&at| at >= count || std::mem::replace(&mut seen[at], true))
        {
            return;
        }
        if order.iter().enumerate().all(|(at, &old)| at == old) {
            return;
        }
        let old = std::mem::take(&mut self.workspace.groups);
        let active = self.workspace.active;
        self.workspace.groups = order.iter().map(|&at| old[at].clone()).collect();
        self.workspace.active = order.iter().position(|&at| at == active).unwrap_or(0);
        if self.kit.record().faults().is("order-not-kept") {
            cx.notify();
            return;
        }
        self.act(window, cx, |this, _, _| this.save());
    }

    /// Ctrl+Shift+Page Up (`up`) or Page Down: the project whose header has the keyboard, else the tab of the focused
    /// side row, else the shown tab, moves one place. Nothing moves while the filter has text, for a tab of a folded
    /// project, or past an end.
    pub(super) fn move_side_by_key(
        &mut self,
        up: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filtered =
            !self.side.filter.is_empty() && !self.kit.record().faults().is("filter-ignored");
        if filtered || self.renaming().is_some() {
            return;
        }
        if let Some(key) = self.side_head_with_keyboard(window, cx) {
            if let Some(key) = key.clone() {
                self.move_project(&key, up, window, cx);
            }
            // The header keeps the keyboard at its new place.
            self.side.refocus = Some(Refocus::Head(key));
            return;
        }
        let from_row = self.side_keyboard_tab(window, cx);
        let tab = from_row.unwrap_or(self.workspace.active);
        self.move_tab(tab, up, from_row.is_some(), window, cx);
    }

    /// The palette's Move project up and down: the shown tab's project.
    pub(super) fn move_shown_project(
        &mut self,
        up: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let filtered =
            !self.side.filter.is_empty() && !self.kit.record().faults().is("filter-ignored");
        if !self.vertical() || !self.grouped() || filtered {
            self.notice =
                Some("Projects move in the side tabs, with grouping per project on.".to_owned());
            cx.notify();
            return;
        }
        if let Some(key) = self.tab_project(self.workspace.active) {
            self.move_project(&key, up, window, cx);
        }
    }

    fn move_project(
        &mut self,
        key: &PathBuf,
        up: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.grouped() {
            return;
        }
        let mut sections = self.section_tabs(cx);
        let movable = sections.iter().filter(|(other, _)| other.is_some()).count();
        let Some(from) = sections
            .iter()
            .position(|(other, _)| other.as_ref() == Some(key))
        else {
            return;
        };
        let slot = if up {
            if from == 0 {
                return;
            }
            from - 1
        } else {
            if from + 1 >= movable {
                return;
            }
            from + 2
        };
        move_to(&mut sections, from, slot);
        let order: Vec<usize> = sections.into_iter().flat_map(|(_, tabs)| tabs).collect();
        self.apply_side_order(&order, window, cx);
    }

    fn move_tab(
        &mut self,
        tab: usize,
        up: bool,
        from_row: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.workspace.groups.len();
        let order: Vec<usize> = if !self.grouped()
            || self.kit.record().faults().is("key-crosses-projects")
        {
            // One list (or the planted `key-crosses-projects`): the next place in the server's order, whatever
            // project it holds.
            let mut order: Vec<usize> = (0..count).collect();
            if (up && tab == 0) || (!up && tab + 1 >= count) {
                return;
            }
            move_to(&mut order, tab, if up { tab - 1 } else { tab + 2 });
            order
        } else {
            if !self.side.open.contains(&self.tab_project(tab)) {
                return;
            }
            let mut sections = self.section_tabs(cx);
            let Some(section) = sections.iter_mut().find(|(_, tabs)| tabs.contains(&tab)) else {
                return;
            };
            let from = section
                .1
                .iter()
                .position(|&other| other == tab)
                .unwrap_or(0);
            if (up && from == 0) || (!up && from + 1 >= section.1.len()) {
                return;
            }
            move_to(&mut section.1, from, if up { from - 1 } else { from + 2 });
            sections.into_iter().flat_map(|(_, tabs)| tabs).collect()
        };
        let moved_to = order.iter().position(|&at| at == tab);
        self.apply_side_order(&order, window, cx);
        // The row that had the keyboard keeps it at its new place.
        if from_row {
            self.side.refocus = moved_to.map(Refocus::Tab);
        }
    }

    /// The project whose header has the keyboard, if one has (Some(None) for Other's).
    pub(super) fn side_head_with_keyboard(
        &self,
        window: &Window,
        cx: &gpui::App,
    ) -> Option<Option<PathBuf>> {
        let (screen, id) = self.kit.focused_control_id(window, cx)?;
        let first = super::side_tabs::FIRST_HEAD_ID;
        if screen != super::SCREEN || !(first..first + super::side_tabs::MAX_HEADS).contains(&id) {
            return None;
        }
        self.side.head_keys.get((id - first) as usize).cloned()
    }

    /// The drop line and the card that follow a side drag, over the whole window.
    pub(super) fn side_drag_layer(&self) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(super::drag::Drag::Side(drag)) = &self.drag else {
            record.landmark_absent(DROP_LINE, 0);
            record.landmark_absent(DRAG_CARD, 0);
            record.landmark_absent(NEW_GROUP, 0);
            record.landmark_absent(HEAD_DROP, 0);
            return None;
        };
        if !drag.moved || drag.cancelled {
            record.landmark_absent(DROP_LINE, 0);
            record.landmark_absent(DRAG_CARD, 0);
            record.landmark_absent(NEW_GROUP, 0);
            record.landmark_absent(HEAD_DROP, 0);
            return None;
        }
        let colors = &self.colors;
        let icon = if matches!(drag.moving, Moving::Project(_)) {
            Icon::Folder
        } else {
            Icon::Terminal
        };
        let mut card = div()
            .absolute()
            .left(drag.pointer.x + px(CARD_LEFT))
            .top(drag.pointer.y + px(CARD_TOP))
            .w(px(CARD_WIDTH))
            .h(px(CARD_HEIGHT))
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .px(px(t::DRAG_CARD_PADDING_X))
            .rounded(px(t::RADIUS_LARGE))
            .bg(paint(colors.card, 1.0))
            .border_1()
            .border_color(paint(colors.border, 1.0))
            .shadow_lg()
            .font_family(interface_font())
            .text_size(px(t::DRAG_CARD_TEXT))
            .text_color(paint(colors.foreground, 1.0))
            .whitespace_nowrap()
            .child(
                svg()
                    .flex_none()
                    .data(icon.svg())
                    .size(px(t::DRAG_CARD_ICON_SIZE))
                    .text_color(paint(colors.muted_foreground, 1.0)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(drag.label.clone()),
            );
        let kind = if matches!(drag.moving, Moving::Project(_)) {
            "project"
        } else {
            "tab"
        };
        card = card.child(
            record.landmark_with_fields(
                DRAG_CARD,
                0,
                json!({"kind": kind, "text": drag.label, "allowed": drag.slot.is_some()})
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            ),
        );
        if !drag.detail.is_empty() {
            card = card.child(
                div()
                    .flex_none()
                    .text_size(px(t::DRAG_CARD_DETAIL_TEXT))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(drag.detail.clone()),
            );
        }
        let mut layer = div().absolute().top_0().left_0().size_full();
        let route = self.tools.lines.colours.route();
        let into = drag.slot.as_ref().and_then(|slot| slot.into.as_ref());
        // The place for a new group shows as long as a tab is dragged, and lights up under the pointer.
        if let Some(zone) = self.new_group_zone().filter(|_| matches!(drag.moving, Moving::Tab(_))) {
            let over = into == Some(&Landing::NewGroup);
            let ink = if over { colors.foreground } else { colors.muted_foreground };
            layer = layer.child(
                div()
                    .absolute()
                    .left(zone.origin.x)
                    .top(zone.origin.y)
                    .w(zone.size.width)
                    .h(zone.size.height)
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(t::SPACE_6))
                    .rounded(px(t::RADIUS_LARGE))
                    .border_1()
                    .border_dashed()
                    .border_color(if over { paint(route, 1.0) } else { paint(colors.ring, 1.0) })
                    .bg(paint(colors.card, 1.0))
                    .font_family(interface_font())
                    .text_size(px(t::TEXT_UI))
                    .text_color(paint(ink, 1.0))
                    .child(svg().flex_none().data(Icon::Plus.svg()).size(px(t::SIDE_SUB_ICON_SIZE)).text_color(paint(ink, 1.0)))
                    .child("New group")
                    .child(record.landmark_with_fields(
                        NEW_GROUP,
                        0,
                        json!({"over": over}).as_object().cloned().unwrap_or_default(),
                    )),
            );
        } else {
            record.landmark_absent(NEW_GROUP, 0);
        }
        // The line draws over the card, which may lie across it.
        layer = layer.child(card);
        match &drag.slot {
            Some(slot) if matches!(slot.into, Some(Landing::NewGroup)) => record.landmark_absent(DROP_LINE, 0),
            // A header takes the tab at its project's end: it lights up whole.
            Some(Slot { line: head, into: Some(Landing::In { key, on_head: true }), .. }) => {
                record.landmark_absent(DROP_LINE, 0);
                let name = own_places::place_name(key);
                layer = layer.child(
                    div()
                        .absolute()
                        .left(head.origin.x)
                        .top(head.origin.y)
                        .w(head.size.width)
                        .h(head.size.height)
                        .rounded(px(t::RADIUS_MEDIUM))
                        .border(px(LINE))
                        .border_color(paint(route, 1.0))
                        .child(record.landmark_with_fields(
                            HEAD_DROP,
                            0,
                            json!({"project": name}).as_object().cloned().unwrap_or_default(),
                        )),
                );
                return Some(deferred(layer).priority(2).into_any_element());
            }
            Some(slot) => {
                let line = slot.line;
                layer = layer.child(
                    div()
                        .absolute()
                        .left(line.origin.x)
                        .top(line.origin.y)
                        .w(line.size.width)
                        .h(line.size.height)
                        .rounded(px(t::DROP_LINE_RADIUS))
                        .bg(paint(self.tools.lines.colours.route(), 1.0))
                        .child(
                            record.landmark_with_fields(
                                DROP_LINE,
                                0,
                                json!({"place": slot.place})
                                    .as_object()
                                    .cloned()
                                    .unwrap_or_default(),
                            ),
                        ),
                );
            }
            None => record.landmark_absent(DROP_LINE, 0),
        }
        record.landmark_absent(HEAD_DROP, 0);
        Some(deferred(layer).priority(2).into_any_element())
    }
}

/// The server's order with `tabs` taken out and put back, together, before the tab that was at `before` (the planted
/// faults that drop inside another project).
fn flat_insert(count: usize, tabs: &[usize], before: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).filter(|at| !tabs.contains(at)).collect();
    let at = order
        .iter()
        .position(|&other| other == before)
        .unwrap_or(order.len());
    for (offset, &tab) in tabs.iter().enumerate() {
        order.insert(at + offset, tab);
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_takes_the_slot_counted_with_the_item_in_place() {
        let mut list = vec!['a', 'b', 'c', 'd'];
        move_to(&mut list, 0, 3);
        assert_eq!(list, ['b', 'c', 'a', 'd']);
        let mut list = vec!['a', 'b', 'c', 'd'];
        move_to(&mut list, 3, 1);
        assert_eq!(list, ['a', 'd', 'b', 'c']);
        // Right before or right after itself: nothing moves.
        let mut list = vec!['a', 'b', 'c'];
        move_to(&mut list, 1, 1);
        move_to(&mut list, 1, 2);
        assert_eq!(list, ['a', 'b', 'c']);
        move_to(&mut list, 0, 3);
        assert_eq!(list, ['b', 'c', 'a']);
    }

    #[test]
    fn the_slot_is_before_above_a_middle_and_after_below_it() {
        let span = |y: f32| Bounds::new(point(px(0.0), px(y)), gpui::size(px(200.0), px(40.0)));
        // Rows at 0-40, 42-82, 84-124 with 2 px gaps between them.
        let spans = [span(0.0), span(42.0), span(84.0)];
        assert_eq!(slot_at(&spans, 10.0), Some((0, false)));
        assert_eq!(slot_at(&spans, 30.0), Some((0, true)));
        assert_eq!(slot_at(&spans, 41.0), Some((1, false)));
        assert_eq!(slot_at(&spans, 120.0), Some((2, true)));
        assert_eq!(slot_at(&spans, -1.0), None);
        assert_eq!(slot_at(&spans, 127.0), None);
        // The line is centred on the edge it marks: row 2's bottom at 124, row 1's top at 42; one row lower under
        // the planted fault.
        assert_eq!(top(edge_line(spans[2], true, false)), 123.0);
        assert_eq!(top(edge_line(spans[1], false, false)), 41.0);
        assert_eq!(top(edge_line(spans[1], false, true)), 83.0);
    }

    #[test]
    fn tabs_put_back_together_land_before_the_tab_named() {
        assert_eq!(flat_insert(5, &[0], 3), [1, 2, 0, 3, 4]);
        assert_eq!(flat_insert(5, &[3, 4], 1), [0, 3, 4, 1, 2]);
    }
}
