//! The side tabs (config `tab_style` vertical): a column on the window's left, under the title bar, listing every tab
//! as a row with its program's mark, a badge for its state, its title and its git branch or folder.
//!
//! Grouped per project (`tab_groups` project), a tab belongs to the project of its focused pane's folder now (the git
//! work tree, keyed by its top folder's path, see `boltty_state::project`), and follows the pane when it changes
//! folder. Every project has a header with its label and counts; only the active tab's project shows its rows, the
//! others are folded to their header, which counts the tabs that need you. Tabs in no project are grouped as Other,
//! last. With grouping off every tab is one list. A filter field and a new-tab button head the column; the title
//! bar's first button folds it into a rail of icons. In the horizontal style the same states show as a dot before
//! each top tab's title.
//!
//! What a row shows comes from the window's once-a-second look at the server ([`read_pane_look`]: the
//! `terminal_info` and `input_state` of each tab's focused pane, all in the tick's one `status` request) and from the pane's own command blocks. Titles,
//! branches, folders, project labels and program names come from the file system and from programs, so every piece
//! of them is escaped ([`escape`]) before it is drawn or recorded.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet, HashMap},
    hash::{Hash as _, Hasher as _},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use boltty_state::config::{AgentTool, LineStyle, TabGroups};
use boltty_state::{
    blocks::home_short,
    pane_input,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, StatefulInteractiveElement, Styled,
    Task, Window, div, px, svg,
};
use serde_json::{Map, Value, json};

use super::side_view::{ItemId, SectionId, SideItemView, SideLinesView, SideSectionView};
use super::own_places;
use super::{MainWindow, NEW_TAB_ID, SCREEN};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::{paint, with_alpha},
    controls::{Control, Group, Kind, interface_font},
    icons::Icon,
    tokens as t, tree_lines,
};

/// Control ids: the filter field, then a row per tab and a close button per tab, by the tab's index.
const FILTER_ID: u32 = 6990;
/// The side head's line style button.
const LINE_STYLE_ID: u32 = 6995;
const FIRST_ROW_ID: u32 = 7000;
const FIRST_CLOSE_ID: u32 = 8000;
/// A pane row per pane of a split tab, by its place in the list, up to this many.
const FIRST_PANE_ID: u32 = 8300;
const MAX_PANE_ROWS: u32 = 200;
/// A project header per drawn header, by its place among them, up to this many.
pub(super) const FIRST_HEAD_ID: u32 = 8600;
pub(super) const MAX_HEADS: u32 = 300;
const ROWS: Group = Group::vertical("side-tabs");
const PANES: Group = Group::vertical("side-panes");
/// The landmark of each node of the list as a tree (tree_lines.rs).
const NODES: &str = "side-tree-node";
const FILTER_PLACEHOLDER: &str = "Filter tabs";
/// The group of tabs whose folder is in no project; it always comes last.
pub(super) const OTHER_GROUP: &str = "Other";
/// The mark of the tool named pi.
const PI_MARK: &str = "\u{03c0}";
/// A row's mark when its pane runs no agent.
const SHELL_MARK: &str = "shell";
/// Shells a foreground program may be named by when it is not the pane's own executable's name (`sh` for bash).
const SHELLS: [&str; 10] = [
    "bash", "sh", "zsh", "fish", "dash", "ksh", "mksh", "tcsh", "csh", "nu",
];

thread_local! {
    /// The share of their height the tab rows being built are drawn at: 1, but for the planted `fold-stretches`,
    /// which squashes a folding project's rows instead of clipping them.
    static ROW_SQUASH: Cell<f32> = const { Cell::new(1.0) };
}

/// What the window keeps for the side column between frames.
pub(super) struct SideTabs {
    /// Folded into the rail of icons.
    pub(super) folded: bool,
    pub(super) filter: crate::text_field::TextField,
    field: FocusHandle,
    /// Each pane's count of output screens when its tab was last the active one.
    seen: HashMap<String, u64>,
    /// Each pane's newest finished block when its tab was last the active one (or when the window first saw the
    /// pane): a command that finished after that, in a tab not shown, needs you once its shell is back at the prompt.
    finished_seen: HashMap<String, Option<String>>,
    /// The tabs drawn with the unread mark, to tell when the next look changes them.
    pub(super) unread_shown: BTreeSet<usize>,
    /// The most row and group landmarks a frame has drawn: the rest are written empty when fewer are drawn.
    most_rows: u32,
    most_groups: u32,
    /// When the badges' animation started, and the timer that draws its next step.
    epoch: Instant,
    step: Option<Task<()>>,
    /// The pane last seen focused in the active tab, and for each pane when it last became that (a running count),
    /// so the project switcher can bring back a project's last-focused tab.
    active_pane: Option<String>,
    pub(super) activations: HashMap<String, u64>,
    activation: u64,
    /// The first project each pane was seen in (for the planted fault `tab-stuck-in-group`).
    first_project: HashMap<String, PathBuf>,
    /// What is typed in the open project switcher's filter.
    pub(super) switch_filter: crate::text_field::TextField,
    /// The projects open in the list, by key; the others are folded to their header. Kept in the state folder, so
    /// a restart opens the same ones (Marc, R6 A).
    pub(super) open: BTreeSet<Option<PathBuf>>,
    /// The projects the list has met, open or folded: a project met for the first time takes its kept state, or
    /// opens when it holds the shown tab.
    known: BTreeSet<Option<PathBuf>>,
    /// The projects the folds file named when the window started (read only by the planted `empty-project-shown`).
    folds_at_start: Vec<String>,
    /// The open and folded projects kept from the last run, by project folder ("" for Other).
    kept: Option<BTreeMap<String, bool>>,
    /// Ctrl is held: the tabs' numbers show.
    ctrl_held: bool,
    /// Panes whose program asked for input, by pane id: the program, and how many looks since found it not waiting.
    asked: HashMap<String, (Option<String>, u8)>,
    /// The Ctrl+Tab switcher while it shows (tab_switcher.rs).
    pub(super) switcher: Option<super::tab_switcher::TabSwitcher>,
    /// The most pane rows, tree nodes and numbers a frame has drawn: the rest are written absent.
    most_panes: u32,
    most_nodes: u32,
    /// The list as the last frame drew it, project by project, for the drags and keys that move tabs (side_drag.rs).
    pub(super) laid: Vec<super::side_drag::Laid>,
    /// The list's scrolling, which a drag held at an edge moves.
    pub(super) scroll: gpui::ScrollHandle,
    /// The list's scroll as drawn, in device px: it glides to where a wheel notch took it.
    glide: crate::smooth_scroll::Glide,
    /// The kind of the last wheel event over the list since the last frame: a notch (true) or a touchpad's pixels.
    wheel: std::rc::Rc<std::cell::Cell<Option<bool>>>,
    /// The list's scroll after the last frame's layout, in logical px down.
    scroll_laid: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    /// The projects whose headers the last frame drew, by their control's place (FIRST_HEAD_ID + place).
    pub(super) head_keys: Vec<Option<PathBuf>>,
    /// The row or header that takes the keyboard at the next frame, after a key moved it.
    pub(super) refocus: Option<super::side_drag::Refocus>,
    /// The key of what the rows last showed, for telling whether a frame reuses them (side_view.rs).
    cache_key: Option<u64>,
    /// Frames drawn so far, which the planted `side-tabs-uncached` and the cache check put in the key.
    cache_frames: u64,
    /// Something in the rows moved in their last build (a fold, the list's glide, a badge): they are drawn again in
    /// every frame until it stops, since where it is depends on the frame's time.
    cache_moving: bool,
    /// Where the side column was laid out last, so the pointer over it is part of the cache key.
    column_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Where the scrolling list viewport was laid out last, for culling off-screen project sections.
    list_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Shared counter bumped by any pane when its side-tab-visible state changes.
    pub(super) pane_rev: Arc<AtomicU64>,
    /// Fast-path signature of the last full `side_tabs_frame` scan.
    frame_sig: Option<(u64, u64, u64, u64)>,
    /// Workspace hash computed once per frame in `side_tabs_frame` and reused in `side_data_sig`.
    workspace_hash: u64,
    /// Cached sections, rows, plan, and tab order; recomputed only when a data source changed.
    cached_data: Option<CachedSideData>,
    /// Per-section cached views, tree-lines views, and per-section invalidation counters.
    sections: HashMap<SectionId, SectionCache>,
    /// Per-item cached views, persistent tree-line slots, and per-item invalidation counters.
    items: HashMap<ItemId, ItemCache>,
    /// Active item ids in visual order from the last column build, for fast pointer hit-testing.
    active_items: Vec<ItemId>,
    /// Bumped whenever any side-tab control changes hover or pressed state.
    interaction_rev: Rc<Cell<u64>>,
    /// True while any item view is running a hover fade or other per-item animation.
    any_item_moving: Rc<Cell<bool>>,
    /// Structure/scroll signature; bumping `layout_gen` forces rows to re-measure when positions change.
    layout_sig: Option<u64>,
    layout_gen: u64,
    /// Discrete 4 Hz step for moving badges in the frame being built.
    badge_step: u64,
    /// Whether moving badges are currently animating (active window, animations on, at least one drawn).
    badge_animate: bool,
    /// Last focused handle seen, and which side-tab item (if any) owns it.
    last_focused: Option<FocusHandle>,
    focused_slot: Option<ItemId>,
    /// The side-tab item currently under the pointer, if any.
    hovered_slot: Option<ItemId>,
    /// Raw pointer position inside the side column (only set under `side-pointer-in-key`).
    pointer_in_key: Option<gpui::Point<gpui::Pixels>>,
    /// Light list of all headers and drawn tab rows (`ROWS` group) in visual order, including culled sections.
    nav_rows: Vec<NavEntry>,
    /// Light list of all split pane rows (`PANES` group) in visual order, including culled sections.
    nav_panes: Vec<NavEntry>,
    /// Combined visual-order list of all headers, drawn tabs, and split pane rows (for Tab / Shift+Tab).
    nav_all: Vec<NavEntry>,
    /// Total scrollable content height of the side list in logical px.
    nav_content_height: f32,
    /// True when at least one non-empty section was culled on the last build.
    has_culled_sections: bool,
    /// Scrolls the active tab (or its folded project header) into view on the next build.
    scroll_to_active: bool,
}

/// Which kind of navigable row a [`NavEntry`] represents.
#[derive(Clone, Debug, PartialEq, Eq)]
enum NavTarget {
    Head { key: Option<PathBuf> },
    Tab { tab: usize },
    Pane { tab: usize, pane_index: usize },
}

/// Lightweight geometry entry for a header, tab row, or split pane row in the side list (drawn or culled).
#[derive(Clone, Debug)]
struct NavEntry {
    target: NavTarget,
    control_id: u32,
    item_id: ItemId,
    /// Top Y offset inside the scrolling list content (0.0 at top of first section), logical px.
    y: f32,
    /// Height in logical px.
    height: f32,
}

/// Recorded control and landmark payload for a culled off-screen section when `BOLTTY_CONTROL_RECORD` is on.
struct CulledItemRecord {
    rel_y: f32,
    height: f32,
    control: crate::control_record::ControlSpec,
    landmark_name: &'static str,
    landmark_index: u32,
    landmark_text: Option<String>,
    landmark_fields: Map<String, Value>,
    tree_node: Option<(u32, Map<String, Value>)>,
    tab_number: Option<(u32, usize)>,
}

/// Cached side-tab data snapshot, rebuilt only when a contributing source changes.
struct CachedSideData {
    sections: Vec<Section>,
    rows: Vec<Row>,
    plan: Vec<Shown>,
    order: Vec<usize>,
    /// Per-tab base hash (row fields + clients/started_from/grant), computed once per data refresh.
    row_base_hashes: Vec<u64>,
    /// Per-plan-section base hash (header + drawn tabs' base hashes + pane counts + moving-badge flag).
    plan_hashes: Vec<(u64, bool)>,
    data_sig: u64,
    content_key: u64,
    shared_rows_hash: u64,
    has_moving_drawn_badge: bool,
}

/// Parameters captured when an item misses its cache, consumed by [`MainWindow::side_item_drawn`].
#[derive(Clone)]
enum PendingItem {
    Head {
        inner: f32,
    },
    Group {
        section_index: usize,
        shown_index: usize,
        turn: Option<f32>,
        filtering: bool,
        group_index: u32,
        inner: f32,
    },
    Tab {
        tab: usize,
        place: u32,
        inner: f32,
        animate: bool,
        number: Option<usize>,
        squash: f32,
    },
    Pane {
        tab: usize,
        pane_index: usize,
        focused: bool,
        place: u32,
        inner: f32,
    },
}

/// One node of a section's cached tree-lines layer.
#[derive(Clone)]
struct PendingLineNode {
    parent: Option<usize>,
    level: usize,
    branch: bool,
    row: tree_lines::Slot,
    anchor: tree_lines::Slot,
    fields: Map<String, Value>,
}

/// Parameters captured for a section's cached [`SideLinesView`].
#[derive(Clone)]
struct PendingLines {
    nodes: Vec<PendingLineNode>,
    style: LineStyle,
    current: Option<usize>,
    current_hidden: bool,
    index_offset: u32,
    colours: tree_lines::Colours,
    faults: tree_lines::Faults,
}

/// Parameters captured for a visible [`SideSectionView`].
#[derive(Clone)]
struct PendingSection {
    fold_key: Option<String>,
    fold: Option<super::fades::FoldLook>,
    stretched: bool,
    head: Option<(ItemId, u64, (f32, f32), PendingItem)>,
    rows: Vec<(ItemId, u64, (f32, f32), PendingItem)>,
    lines: Option<(u64, PendingLines)>,
    inner: f32,
    height: f32,
}

/// Per-section cached view state inside the side list.
struct SectionCache {
    view: gpui::Entity<SideSectionView>,
    lines_view: gpui::Entity<SideLinesView>,
    section_rev: Rc<Cell<u64>>,
    any_item_moving: Rc<Cell<bool>>,
    last_key: Option<u64>,
    lines_last_key: Option<u64>,
    /// Fast-path signature for skipping per-item hashing when nothing in this section changed.
    fast_sig: Option<u64>,
    /// Item ids, counts `(groups, rows, panes, nodes)` and head key from the last full build.
    fast_items: Vec<ItemId>,
    fast_counts: (u32, u32, u32, u32),
    fast_head_key: Option<Option<PathBuf>>,
    pending: Option<PendingSection>,
    pending_lines: Option<PendingLines>,
}

/// A section's revision and whether any of its items is moving, shared with those items.
type SectionState = (Rc<Cell<u64>>, Rc<Cell<bool>>);

/// Per-item cached view state inside the side column.
struct ItemCache {
    view: gpui::Entity<SideItemView>,
    row_slot: tree_lines::Slot,
    anchor_slot: tree_lines::Slot,
    item_rev: Rc<Cell<u64>>,
    moving: Rc<Cell<bool>>,
    parent_slot: crate::controls::SlotKey,
    section_rev: Option<Rc<Cell<u64>>>,
    section_moving: Option<Rc<Cell<bool>>>,
    last_key: Option<u64>,
    pending: Option<PendingItem>,
}

fn for_each_leaf<'a>(layout: &'a boltty_core::layout::Layout, f: &mut impl FnMut(&'a str)) {
    match layout {
        boltty_core::layout::Layout::Leaf(id) => f(id.as_str()),
        boltty_core::layout::Layout::Split { first, second, .. } => {
            for_each_leaf(first, f);
            for_each_leaf(second, f);
        }
    }
}

fn hash_layout(layout: &boltty_core::layout::Layout, hasher: &mut impl std::hash::Hasher) {
    match layout {
        boltty_core::layout::Layout::Leaf(id) => {
            0u8.hash(hasher);
            id.hash(hasher);
        }
        boltty_core::layout::Layout::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            1u8.hash(hasher);
            (*axis as u8).hash(hasher);
            ratio.to_bits().hash(hasher);
            hash_layout(first, hasher);
            hash_layout(second, hasher);
        }
    }
}

fn hash_workspace(workspace: &boltty_core::Workspace) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    workspace.revision.hash(&mut hasher);
    workspace.active.hash(&mut hasher);
    workspace.groups.len().hash(&mut hasher);
    for group in &workspace.groups {
        group.focus.hash(&mut hasher);
        group.name.hash(&mut hasher);
        hash_layout(&group.layout, &mut hasher);
    }
    hasher.finish()
}

fn current_badge_step(epoch: &Instant) -> u64 {
    (epoch.elapsed().as_millis() as u64 * u64::from(t::SPINNER_STEPS_PER_SECOND)) / 1000
}

fn hash_row(row: &Row, misses_state: bool, hasher: &mut impl std::hash::Hasher) {
    row.tab.hash(hasher);
    row.title.hash(hasher);
    row.sub.hash(hasher);
    row.mark.hash(hasher);
    row.panes.hash(hasher);
    row.changes.hash(hasher);
    if !misses_state {
        row.named.hash(hasher);
        row.auto_title.hash(hasher);
        row.tooltip.hash(hasher);
        row.auto_sub.hash(hasher);
        row.branch.hash(hasher);
        row.worktree.hash(hasher);
        row.group.hash(hasher);
        row.agent.hash(hasher);
        row.state.hash(hasher);
        row.needs_you.hash(hasher);
        row.unread.hash(hasher);
    }
}

fn step_nav_index(entries: &[NavEntry], cur: usize, key: &str, page_h: f32) -> usize {
    if entries.is_empty() {
        return 0;
    }
    let last = entries.len() - 1;
    match key {
        "up" => cur.saturating_sub(1),
        "down" => (cur + 1).min(last),
        "home" => 0,
        "end" => last,
        "pageup" => {
            let target_y = (entries[cur].y - page_h).max(0.0);
            let mut next = cur.saturating_sub(1);
            while next > 0 && entries[next].y > target_y {
                next -= 1;
            }
            next
        }
        "pagedown" => {
            let target_y = entries[cur].y + page_h;
            let mut next = (cur + 1).min(last);
            while next < last && entries[next].y < target_y {
                next += 1;
            }
            next
        }
        _ => cur,
    }
}

fn item_style(width: f32, height: f32) -> gpui::StyleRefinement {
    let mut style = gpui::StyleRefinement::default();
    style.size.width = Some(px(width).into());
    style.size.height = Some(px(height).into());
    style.flex_shrink = Some(0.0);
    style.flex_grow = Some(0.0);
    style
}

/// The file the open and folded projects are kept in, in the state folder.
fn folds_file() -> Option<PathBuf> {
    // The planted fault `folds-moved` keeps them in another file.
    let name = if crate::control_record::Faults::from_environment().folds_moved() {
        "folds.json"
    } else {
        "side-folds.json"
    };
    boltty_state::platform::state_folder().map(|folder| folder.join(name))
}

/// A project's key as the folds file names it: its folder, or "" for Other.
fn fold_name(key: &Option<PathBuf>) -> String {
    key.as_ref()
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The folds file as it reads: an object, or an empty one when there is no file or it does not read.
fn read_folds_file() -> serde_json::Map<String, serde_json::Value> {
    folds_file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The kept open and folded projects of window group `window`: the file keeps each window's under its id
/// (`{"w3": {"/src/alpha": true}}`), beside the projects a window of 2.4, or a window with no group, kept at
/// the top (`{"/src/alpha": true}`), which every window starts from. None when there is no file or it does not
/// read.
fn read_folds(window: Option<&str>) -> BTreeMap<String, bool> {
    let file = read_folds_file();
    let mut folds: BTreeMap<String, bool> = file
        .iter()
        .filter_map(|(key, value)| value.as_bool().map(|open| (key.clone(), open)))
        .collect();
    if let Some(own) = window
        .and_then(|id| file.get(id))
        .and_then(serde_json::Value::as_object)
    {
        folds.extend(
            own.iter()
                .filter_map(|(key, value)| value.as_bool().map(|open| (key.clone(), open))),
        );
    }
    folds
}

/// One project's group in the side column, in the order drawn: projects in the order of their first tab, Other last.
#[derive(Debug, Hash)]
pub(super) struct Section {
    /// The project's top folder; None for Other.
    pub(super) key: Option<PathBuf>,
    /// The label as drawn and recorded: the project's label escaped, or "Other".
    pub(super) label: String,
    /// The project's tabs, in tab order.
    pub(super) tabs: Vec<usize>,
    /// How many of its tabs need you.
    pub(super) needs_you: usize,
}

impl SideTabs {
    /// Whether the filter field has the keyboard.
    pub(super) fn filter_focused(&self, window: &Window) -> bool {
        self.field.is_focused(window)
    }

    pub(super) fn bump_pane_rev(&self) {
        self.pane_rev.fetch_add(1, Ordering::Release);
    }

    /// The side-tab item whose last measured bounds contain `pointer`, if any.
    fn hit_slot(&self, pointer: gpui::Point<gpui::Pixels>) -> Option<ItemId> {
        for &id in &self.active_items {
            if let Some(item) = self.items.get(&id)
                && item
                    .row_slot
                    .get()
                    .is_some_and(|bounds| bounds.contains(&pointer))
            {
                return Some(id);
            }
        }
        None
    }

    pub(super) fn new(field: FocusHandle) -> Self {
        SideTabs {
            folded: false,
            filter: crate::text_field::TextField::default(),
            field,
            seen: HashMap::new(),
            finished_seen: HashMap::new(),
            unread_shown: BTreeSet::new(),
            most_rows: 0,
            most_groups: 0,
            epoch: Instant::now(),
            step: None,
            active_pane: None,
            activations: HashMap::new(),
            activation: 0,
            first_project: HashMap::new(),
            switch_filter: crate::text_field::TextField::default(),
            open: BTreeSet::new(),
            known: BTreeSet::new(),
            folds_at_start: read_folds(None).into_keys().collect(),
            kept: None,
            ctrl_held: false,
            asked: HashMap::new(),
            switcher: None,
            most_panes: 0,
            most_nodes: 0,
            laid: Vec::new(),
            scroll: gpui::ScrollHandle::new(),
            glide: crate::smooth_scroll::Glide::default(),
            wheel: std::rc::Rc::default(),
            scroll_laid: std::rc::Rc::default(),
            head_keys: Vec::new(),
            refocus: None,
            cache_key: None,
            cache_frames: 0,
            cache_moving: false,
            column_bounds: std::rc::Rc::default(),
            list_bounds: std::rc::Rc::default(),
            pane_rev: Arc::new(AtomicU64::new(0)),
            frame_sig: None,
            workspace_hash: 0,
            cached_data: None,
            sections: HashMap::new(),
            items: HashMap::new(),
            active_items: Vec::new(),
            interaction_rev: Rc::new(Cell::new(0)),
            any_item_moving: Rc::new(Cell::new(false)),
            layout_sig: None,
            layout_gen: 0,
            badge_step: 0,
            badge_animate: false,
            last_focused: None,
            focused_slot: None,
            hovered_slot: None,
            pointer_in_key: None,
            nav_rows: Vec::new(),
            nav_panes: Vec::new(),
            nav_all: Vec::new(),
            nav_content_height: 0.0,
            has_culled_sections: false,
            scroll_to_active: false,
        }
    }
}

/// What the list shows of one project (or, with grouping off, of every tab): whether it is open, the tabs drawn
/// under its header and those folded away, and how many tabs match the filter.
struct Shown {
    section: Option<usize>,
    /// Its header is drawn; false for a project the filter finds nothing in, whose tabs are all hidden.
    head: bool,
    open: bool,
    drawn: Vec<usize>,
    hidden: Vec<usize>,
    matched: usize,
}

/// What the look at the server found for one tab's focused pane.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PaneLook {
    /// The git branch of the pane's folder, or the folder shortened with `~`; escaped.
    sub: String,
    /// Whether `sub` is a branch.
    branch: bool,
    /// The folder, shortened with `~`; escaped.
    folder: String,
    /// The project the folder is in (its repository's main folder, also for a worktree's folder); None outside any.
    project: Option<PathBuf>,
    /// The project's own branch (its top folder's), escaped: what the project's header stands for.
    project_branch: Option<String>,
    /// The folder is in a linked worktree of its project's repository, not in the main folder.
    worktree: bool,
    /// The foreground program, when the server could tell.
    program: Option<String>,
    /// The foreground program is the pane's shell (or unknown).
    at_shell: bool,
    /// The program has exited.
    exited: bool,
    /// The program asks for input: it waits to read (a full-screen one only under the planted `idle-needs-you`),
    /// and keeps asking until two looks in a row find it not waiting ([`MainWindow::steady_needs`]). The look keeps
    /// only what the column draws, so a look that changes nothing drawn draws no frame.
    asks: bool,
    /// The program rang the bell since the last key typed into the pane.
    bell: bool,
    /// Bells rung and notifications sent by the program so far (the server's count).
    attention: u64,
}

/// Whether a waiting program asks for input: a full-screen one (on the alternate screen) waiting for a key is idle,
/// unless the planted `idle-needs-you` says otherwise.
fn asks(waiting: bool, alternate: bool, idle_needs_you: bool) -> bool {
    waiting && (!alternate || idle_needs_you)
}

/// How many need you, in words: "1 needs you", "2 need you". With `singular_always` (a planted fault) the verb
/// stays singular for any count.
pub(super) fn needs_you_words(count: usize, singular_always: bool) -> String {
    let verb = if count == 1 || singular_always {
        "needs"
    } else {
        "need"
    };
    format!("{count} {verb} you")
}

/// How many looks in a row must find a program not waiting before its tab stops showing "needs you": a program that
/// reads again after each key would otherwise flip to working and back.
const NEEDS_YOU_HOLD: u8 = 2;

impl SideTabs {
    /// Holds "needs you" steady: a pane whose program asked keeps asking until [`NEEDS_YOU_HOLD`] looks in a row find
    /// it not waiting, and stops at once when it exits, another program comes to the front or the shell is back.
    /// Called on every look before it is compared with the last one, so the memory advances even when nothing else
    /// changed, and the look keeps the steady value.
    pub(super) fn steady_needs(&mut self, looks: &mut BTreeMap<String, PaneLook>) {
        self.asked
            .retain(|id, (program, _)| looks.get(id).is_some_and(|look| look.program == *program));
        for (id, look) in looks.iter_mut() {
            if look.asks {
                self.asked.insert(id.clone(), (look.program.clone(), 0));
            } else if look.exited || look.at_shell {
                self.asked.remove(id);
            } else if let Some((_, misses)) = self.asked.get_mut(id) {
                *misses += 1;
                if *misses >= NEEDS_YOU_HOLD {
                    self.asked.remove(id);
                } else {
                    look.asks = true;
                }
            }
        }
    }
}

/// Whether the column draws `after` other than `before`: a pane looked at or no longer, or a look its row draws
/// differently. A hidden tab's looks change while nothing on screen does, and a frame for them draws the same rows.
pub(super) fn looks_draw_other(
    before: &BTreeMap<String, PaneLook>,
    after: &BTreeMap<String, PaneLook>,
    tools: &[AgentTool],
) -> bool {
    before.len() != after.len()
        || before
            .iter()
            .zip(after)
            .any(|((id, look), (other_id, other))| {
                id != other_id || look.draws_other_than(other, tools)
            })
}

impl PaneLook {
    /// Whether the row draws `other` differently. Every field counts as it is, except the foreground program: the row
    /// shows it only through its mark ([`mark_of`]), so a script whose front program flips between itself and `sleep`
    /// is "working" with the shell mark on every look and draws nothing new.
    fn draws_other_than(&self, other: &PaneLook, tools: &[AgentTool]) -> bool {
        let PaneLook {
            sub,
            branch,
            folder,
            project,
            project_branch,
            worktree,
            program,
            at_shell,
            exited,
            asks,
            bell,
            attention,
        } = self;
        *sub != other.sub
            || *branch != other.branch
            || *folder != other.folder
            || *project != other.project
            || *project_branch != other.project_branch
            || *worktree != other.worktree
            || mark_of(program.as_deref(), tools) != mark_of(other.program.as_deref(), tools)
            || *at_shell != other.at_shell
            || *exited != other.exited
            || *asks != other.asks
            || *bell != other.bell
            || *attention != other.attention
    }
}

/// Replaces every control character, and every bidirectional embedding, override or isolate, by U+FFFD: text from a
/// folder name or a program must not move the cursor, ring the bell or reorder what is drawn around it.
pub(super) fn escape(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c,
                '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}

/// The width of `text` in logical pixels, set in `family` at `size`.
fn text_width(window: &Window, family: &str, size: f32, text: &str) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let runs = [gpui::TextRun {
        len: text.len(),
        font: gpui::font(family.to_owned()),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
        letter_spacing: None,
    }];
    f32::from(
        window
            .text_system()
            .shape_line(gpui::SharedString::from(text.to_owned()), px(size), &runs)
            .width,
    )
}

/// `text` as drawn in `room` logical pixels: whole when it fits, else its start and an ellipsis.
fn fit_text(window: &Window, family: &str, size: f32, text: &str, room: f32) -> String {
    if text_width(window, family, size, text) <= room {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for keep in (0..chars.len()).rev() {
        let cut: String = chars[..keep].iter().collect::<String>() + "\u{2026}";
        if text_width(window, family, size, &cut) <= room {
            return cut;
        }
    }
    "\u{2026}".to_owned()
}

/// What a pane's folder says on this computer's disk: its branch, its project, the project's branch and whether it is
/// a linked worktree of that project.
#[derive(Clone, Default)]
pub(super) struct DiskLook {
    branch: Option<String>,
    project: Option<PathBuf>,
    project_branch: Option<String>,
    worktree: bool,
}

/// The disk reads of one look, by folder: panes in the same folder (the panes of a split tab, mostly) cost one read.
pub(super) type DiskLooks = HashMap<String, DiskLook>;

/// Reads what folder `cwd` says on the disk.
fn read_disk_look(cwd: &str) -> DiskLook {
    let folder = Path::new(cwd);
    let project = boltty_state::project::project_of(folder);
    DiskLook {
        branch: pane_input::git_branch(folder),
        project_branch: project
            .as_deref()
            .and_then(pane_input::git_branch)
            .map(|branch| escape(&branch)),
        worktree: project.is_some()
            && boltty_state::project::worktree_of(folder)
                .is_some_and(|top| Some(&top) != project.as_ref()),
        project,
    }
}

/// The pane's look for the side column, from its `terminal_info` reply (asked once for the chips and the column)
/// and its `input_state` reply. `disk` holds this look's disk reads by folder.
pub(super) fn read_pane_look(
    info: Option<&Value>,
    input: Option<Value>,
    home: Option<&str>,
    local_disk: bool,
    disk: &mut DiskLooks,
) -> PaneLook {
    let info = info.cloned().unwrap_or_default();
    let cwd = info["cwd"].as_str().unwrap_or_default();
    // A host's folder is not on this computer's disk: no branch, project or worktree is read for it here.
    let DiskLook {
        branch,
        project,
        project_branch,
        worktree,
    } = if local_disk && !cwd.is_empty() {
        disk.entry(cwd.to_owned())
            .or_insert_with(|| read_disk_look(cwd))
            .clone()
    } else {
        DiskLook::default()
    };
    let sub = match &branch {
        Some(branch) => branch.clone(),
        None if cwd.is_empty() => String::new(),
        None => home_short(cwd, home),
    };
    let program = info["program"].as_str().map(str::to_owned);
    let shell_name = info["exe"]
        .as_str()
        .and_then(|exe| Path::new(exe).file_name())
        .map(|name| name.to_string_lossy().into_owned());
    // A typed command that is still running keeps the row working while the shell is the foreground program between
    // its children (a `while` loop between its `sleep`s), which would otherwise flip the row each time (the planted
    // `running-command-at-shell` reads the foreground program alone, as before). An older server does not say.
    let running = info["command_running"] == true
        && !crate::control_record::Faults::from_environment().is("running-command-at-shell");
    let at_shell = !running
        && program.as_deref().is_none_or(|program| {
            Some(program) == shell_name.as_deref() || SHELLS.contains(&program)
        });
    let waiting = input.as_ref().is_some_and(|reply| reply["waiting"] == true);
    let alternate = input
        .as_ref()
        .is_some_and(|reply| reply["alternate_screen"] == true);
    // A full-screen program waiting for a key is idle, not asking (Y32); the planted `idle-needs-you` counts it.
    let idle_needs_you = crate::control_record::Faults::from_environment().idle_needs_you();
    PaneLook {
        sub: escape(&sub),
        branch: branch.is_some(),
        folder: if cwd.is_empty() { String::new() } else { escape(&home_short(cwd, home)) },
        project,
        project_branch,
        worktree,
        program,
        at_shell,
        exited: input
            .as_ref()
            .is_some_and(|reply| reply["state"] == "exited"),
        asks: asks(waiting, alternate, idle_needs_you),
        bell: input.as_ref().is_some_and(|reply| reply["bell"] == true),
        attention: input
            .as_ref()
            .and_then(|reply| reply["attention"].as_u64())
            .unwrap_or(0),
    }
}

/// A tab's state, as its badge and its words show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum RowState {
    Quiet,
    Working,
    Waiting,
    Done,
    Failed(i64),
}

impl RowState {
    /// The state's name in the record.
    pub(super) fn name(self) -> &'static str {
        match self {
            RowState::Quiet => "",
            RowState::Working => "working",
            RowState::Waiting => "waiting",
            RowState::Done => "done",
            RowState::Failed(_) => "failed",
        }
    }

    /// The words at the row's right end, and in an agent pane's strip.
    pub(super) fn label(self) -> String {
        match self {
            RowState::Quiet => String::new(),
            RowState::Working => "working".into(),
            RowState::Waiting => "needs you".into(),
            RowState::Done => "done".into(),
            RowState::Failed(code) => format!("exit {code}"),
        }
    }

    /// Working and waiting are the agent colour, done is `ok`, failed `err`.
    pub(super) fn colour(self, colors: &boltty_state::themes::Colors) -> Option<[u8; 4]> {
        match self {
            RowState::Quiet => None,
            RowState::Working | RowState::Waiting => Some(colors.agent),
            RowState::Done => Some(colors.ok),
            RowState::Failed(_) => Some(colors.err),
        }
    }

    /// Whether the badge moves: working steps round, waiting pulses.
    fn moves(self) -> bool {
        matches!(self, RowState::Working | RowState::Waiting)
    }
}

/// The file name of a command line's program.
pub(super) fn program_of(command: &str) -> Option<&str> {
    let first = command.split_whitespace().next()?;
    Path::new(first).file_name()?.to_str()
}

/// The agent tool a program name stands for: the tool of that name, or whose command runs a program of that name.
fn agent_tool<'a>(program: &str, tools: &'a [AgentTool]) -> Option<&'a AgentTool> {
    tools.iter().find(|tool| {
        tool.name.eq_ignore_ascii_case(program) || program_of(&tool.command) == Some(program)
    })
}

/// A tab's state from its pane's look and its newest finished command block. "Needs you" (waiting) is a bell the
/// program rang or a notification it sent (OSC 9 or 777) that no key has answered yet (`called`), or a program on the normal screen that waits for input (`cat`, a
/// question, an agent's prompt). A full-screen program sits waiting for keys whenever it is idle (vim in normal
/// mode, less, htop), so it needs you only when it rings the bell; the planted fault `idle-needs-you` counts its
/// idle wait as before.
pub(super) fn state_of(
    look: &PaneLook,
    last: Option<&(String, i64)>,
    tools: &[AgentTool],
    called: bool,
) -> RowState {
    if look.exited {
        return RowState::Quiet;
    }
    if called {
        return RowState::Waiting;
    }
    if !look.at_shell {
        return if look.asks {
            RowState::Waiting
        } else {
            RowState::Working
        };
    }
    match last {
        Some((_, code)) if *code != 0 => RowState::Failed(*code),
        Some((command, _))
            if program_of(command).is_some_and(|program| agent_tool(program, tools).is_some()) =>
        {
            RowState::Done
        }
        _ => RowState::Quiet,
    }
}

/// The mark of an agent the session server runs: its tool's, or the name's first letter in capitals.
fn session_mark(name: Option<&str>, tools: &[AgentTool]) -> (String, bool) {
    match mark_of(name, tools) {
        (mark, true) => (mark, true),
        _ => (
            name.and_then(|name| name.chars().next())
                .map_or_else(|| "A".to_owned(), |first| first.to_uppercase().collect()),
            true,
        ),
    }
}

/// The program's mark and whether it is an agent: π for the tool named pi, else the tool name's first letter in
/// capitals; `shell` for anything that is not an agent tool.
fn mark_of(program: Option<&str>, tools: &[AgentTool]) -> (String, bool) {
    let Some(tool) = program.and_then(|program| agent_tool(program, tools)) else {
        return (SHELL_MARK.into(), false);
    };
    if tool.name.eq_ignore_ascii_case("pi") {
        return (PI_MARK.into(), true);
    }
    let first: String = tool
        .name
        .chars()
        .take(1)
        .flat_map(char::to_uppercase)
        .collect();
    (escape(&first), true)
}

/// One row as the column draws it.
#[derive(Debug)]
struct Row {
    tab: usize,
    title: String,
    /// The tab has a saved name (`title` is then the name).
    named: bool,
    /// The automatic title, whatever the row shows.
    auto_title: String,
    /// The row's tooltip: a named tab whose second line is its branch keeps its automatic title here.
    tooltip: String,
    /// The second line is the automatic title (a named tab), drawn without the branch or folder icon.
    auto_sub: bool,
    /// The tab's change count as drawn ("+11 \u{2212}8"), empty when it shows none.
    changes: String,
    sub: String,
    branch: bool,
    /// The tab is in a linked worktree of its project's repository.
    worktree: bool,
    /// The label of the row's project group, `Other` outside any project; None with tab_groups none.
    group: Option<String>,
    mark: String,
    agent: bool,
    state: RowState,
    /// The tab needs you: its state says so, or a failed or done row's shell is back at its prompt unseen.
    needs_you: bool,
    unread: bool,
    /// A tab with two or more panes: each pane's id and title, in the tab's order.
    panes: Vec<(String, String)>,
}

impl Row {
    /// Whether the filter finds the row: in its title, its panes' titles, its branch or folder, or its project's name.
    fn matches(&self, filter: &str) -> bool {
        if filter.is_empty() {
            return true;
        }
        let filter = filter.to_lowercase();
        [
            Some(&self.title),
            Some(&self.auto_title),
            Some(&self.sub),
            self.group.as_ref(),
        ]
        .into_iter()
        .flatten()
        .chain(self.panes.iter().map(|(_, title)| title))
        .any(|text| text.to_lowercase().contains(&filter))
    }
}

/// The tabs grouped per project, in the order drawn: projects in the order of their first tab and Other (key None)
/// last, tabs in tab order inside each. `projects` holds each tab's project, by tab index.
fn sections_of(projects: &[Option<PathBuf>]) -> Vec<(Option<PathBuf>, Vec<usize>)> {
    let mut sections: Vec<(Option<PathBuf>, Vec<usize>)> = Vec::new();
    for (tab, key) in projects.iter().enumerate() {
        match sections.iter_mut().find(|(other, _)| other == key) {
            Some((_, tabs)) => tabs.push(tab),
            None => sections.push((key.clone(), vec![tab])),
        }
    }
    if let Some(place) = sections.iter().position(|(key, _)| key.is_none()) {
        let other = sections.remove(place);
        sections.push(other);
    }
    sections
}

/// A row's fields in its `side-tab-row` landmark line, written alike for a row drawn and for one folded away.
fn row_fields(row: &Row) -> Map<String, Value> {
    let mut fields = Map::new();
    fields.insert("tab".into(), json!(row.tab));
    fields.insert("text".into(), json!(row.title));
    fields.insert("sub".into(), json!(row.sub));
    fields.insert("named".into(), json!(row.named));
    fields.insert("auto_title".into(), json!(row.auto_title));
    fields.insert("tooltip".into(), json!(row.tooltip));
    fields.insert("changes".into(), json!(row.changes));
    fields.insert("changes_box".into(), json!([0, 0, 0, 0]));
    fields.insert(
        "branch_drawn".into(),
        json!(if row.branch { row.sub.as_str() } else { "" }),
    );
    fields.insert("branch_box".into(), json!([0, 0, 0, 0]));
    fields.insert("mark".into(), json!(row.mark));
    fields.insert("agent".into(), json!(row.agent));
    fields.insert("state".into(), json!(row.state.name()));
    fields.insert("state_label".into(), json!(row.state.label()));
    fields.insert("unread".into(), json!(row.unread));
    fields.insert("group".into(), json!(row.group));
    fields.insert("worktree".into(), json!(row.worktree));
    fields.insert(
        "branch_drawn".into(),
        json!(row.branch.then(|| row.sub.clone())),
    );
    fields
}

impl MainWindow {
    /// Whether tabs are grouped per project (`tab_groups` project).
    pub(super) fn grouped(&self) -> bool {
        self.tab_groups == TabGroups::Project
    }

    /// The project of the folder tab `index` works in, wherever the user put the tab.
    pub(super) fn tab_home(&self, index: usize) -> Option<PathBuf> {
        let focus = &self.workspace.groups.get(index)?.focus;
        self.status.side.get(focus).and_then(|look| look.project.clone())
    }

    /// The project or group tab `index` belongs to: where the user put it (the planted `place-ignored` does not ask),
    /// else its focused pane's project, as the last look found it; None outside any project.
    /// The planted fault `group-by-name` keys projects by their folder's name, `tab-stuck-in-group` keeps the first
    /// project the pane was seen in.
    pub(super) fn tab_project(&self, index: usize) -> Option<PathBuf> {
        let group = self.workspace.groups.get(index)?;
        let focus = &group.focus;
        let faults = self.kit.record().faults();
        if let Some(place) = group.place.as_ref().filter(|_| !faults.is("place-ignored")) {
            return Some(PathBuf::from(place));
        }
        let mut project = self
            .status
            .side
            .get(focus)
            .and_then(|look| look.project.clone());
        if faults.tab_stuck_in_group()
            && let Some(first) = self.side.first_project.get(focus)
        {
            project = Some(first.clone());
        }
        if faults.group_by_name() {
            return project.and_then(|root| root.file_name().map(PathBuf::from));
        }
        project
    }

    /// The window's projects as the side column groups them, with their labels and how many tabs need you.
    pub(super) fn project_sections(&self, cx: &App) -> Vec<Section> {
        let projects: Vec<Option<PathBuf>> = (0..self.workspace.groups.len())
            .map(|index| self.tab_project(index))
            .collect();
        let mut sections = sections_of(&projects);
        // The planted `empty-project-shown` keeps a header for every project the list has known (met in this window or
        // kept in the folds file) after all its tabs have left it, before Other.
        if self.kit.record().faults().is("empty-project-shown") {
            let kept = self.side.folds_at_start.iter().cloned();
            let known = self
                .side
                .known
                .iter()
                .flatten()
                .map(|key| key.to_string_lossy().into_owned());
            let mut gone: Vec<PathBuf> = kept
                .chain(known)
                .filter(|name| !name.is_empty())
                .map(PathBuf::from)
                .filter(|key| {
                    !sections
                        .iter()
                        .any(|(other, _)| other.as_ref() == Some(key))
                })
                .collect();
            gone.sort();
            gone.dedup();
            let other = sections
                .iter()
                .position(|(key, _)| key.is_none())
                .unwrap_or(sections.len());
            for (offset, key) in gone.into_iter().enumerate() {
                sections.insert(other + offset, (Some(key), Vec::new()));
            }
        }
        let roots: Vec<PathBuf> =
            sections.iter().filter_map(|(key, _)| key.clone()).filter(|key| own_places::group_name(key).is_none()).collect();
        let mut labels = boltty_state::project::labels(&roots).into_iter();
        let raw = self.kit.record().faults().label_raw();
        sections
            .into_iter()
            .map(|(key, tabs)| {
                let label = match &key {
                    Some(key) if let Some(name) = own_places::group_name(key) => escape(name),
                    Some(_) => {
                        let label = labels.next().unwrap_or_default();
                        if raw { label } else { escape(&label) }
                    }
                    None => OTHER_GROUP.to_owned(),
                };
                let needs_you = tabs
                    .iter()
                    .filter(|&&tab| self.tab_needs_you(tab, cx))
                    .count();
                Section {
                    key,
                    label,
                    tabs,
                    needs_you,
                }
            })
            .collect()
    }

    /// The tab that choosing project `key` brings forward: the one whose focused pane was focused last (its first
    /// tab under the planted fault `switch-first-tab`); None when no tab is in that project.
    pub(super) fn project_tab(&self, key: &Option<PathBuf>) -> Option<usize> {
        let tabs =
            (0..self.workspace.groups.len()).filter(|&index| self.tab_project(index) == *key);
        if self.kit.record().faults().switch_first_tab() {
            return tabs.min();
        }
        tabs.max_by_key(|&index| {
            let focus = &self.workspace.groups[index].focus;
            (
                self.side.activations.get(focus).copied().unwrap_or(0),
                std::cmp::Reverse(index),
            )
        })
    }

    /// Whether the window shows side tabs (`tab_style` vertical).
    pub(super) fn vertical(&self) -> bool {
        self.tab_style == boltty_state::config::TabStyle::Vertical
    }

    /// Whether the side column is drawn folded: by its button, or giving way in a narrow window.
    pub(super) fn side_folded(&self) -> bool {
        self.side.folded || self.give_way.side_folded
    }

    /// The side column's width as drawn: folded or not, and wider under the `side-width` planted fault.
    pub(super) fn side_width(&self) -> f32 {
        if self.side_folded() {
            t::SIDE_COLUMN_FOLDED_WIDTH
        } else {
            self.side_width_unfolded()
        }
    }

    /// The side column's width unfolded, wider under the `side-width` planted fault.
    pub(super) fn side_width_unfolded(&self) -> f32 {
        if self.kit.record().faults().side_width() {
            t::SIDE_COLUMN_WIDTH + t::SIDE_COLUMN_FAULT_EXTRA
        } else {
            t::SIDE_COLUMN_WIDTH
        }
    }

    /// The palette's tab switch: top tabs become side tabs or the other way round at once, and `tab_style` is saved
    /// to the settings file. A file that cannot take it (the old JSON format, one that does not parse, a link) is left
    /// as it is, and the status line says the choice was not saved.
    pub(super) fn toggle_side_tabs(&mut self, cx: &mut Context<Self>) {
        use boltty_state::config::TabStyle;
        let (style, value) = if self.vertical() {
            (TabStyle::Horizontal, "horizontal")
        } else {
            (TabStyle::Vertical, "vertical")
        };
        self.tab_style = style;
        self.side.folded = false;
        self.notice = match self.config_file.as_deref() {
            Some(path) if boltty_state::config::is_json_path(path) => Some(format!(
                "Tabs switched, not saved: {} is the old JSON settings file",
                path.display()
            )),
            Some(_) if self.kit.record().faults().tab_switch_unsaved() => None,
            Some(path) => boltty_state::config_xml::set_scalar(path, "tab_style", value)
                .err()
                .map(|error| format!("Tabs switched, not saved: {error}")),
            None => Some("Tabs switched, not saved: there is no settings file".to_owned()),
        };
        cx.notify();
    }

    pub(super) fn toggle_side_fold(&mut self, cx: &mut Context<Self>) {
        self.side.folded = !self.side.folded;
        cx.notify();
    }

    /// The state of tab `index`, from the last look and its focused pane's blocks.
    pub(super) fn tab_state(&self, index: usize, cx: &App) -> RowState {
        match self.workspace.groups.get(index) {
            Some(group) => self.pane_state(&group.focus, cx),
            None => RowState::Quiet,
        }
    }

    /// The branch or folder the side tabs show for a pane, when the window has looked at it (each tab's focused pane).
    pub(super) fn pane_place(&self, id: &str) -> Option<&str> {
        self.status.side.get(id).map(|look| look.sub.as_str())
    }

    /// A pane's state as its tab's row shows it; quiet for a pane the window has not looked at.
    pub(super) fn pane_state(&self, id: &str, cx: &App) -> RowState {
        // An agent the session server runs for the pane (Agent Client Protocol) has a state of its own.
        if let Some(session) = self.acp_session(id) {
            return self.acp_state(session);
        }
        let Some(look) = self.status.side.get(id) else {
            return RowState::Quiet;
        };
        let pane = self.panes.get(id).map(|pane| pane.0.read(cx));
        let last = pane.and_then(|pane| pane.last_finished());
        let faults = self.kit.record().faults();
        // A bell or notification no key typed into the pane has answered. The planted fault ignores notifications:
        // only the server's own bell flag counts then.
        let called = match pane {
            Some(pane) if !faults.program_notice_ignored() => {
                pane.attention_unanswered(look.attention)
            }
            _ => look.bell,
        };
        let state = state_of(look, last.as_ref(), &self.agent_programs, called);
        // A quiet shell after an unseen finished command shows as needing you; a failed one keeps its own mark and
        // still counts ([`Self::tab_needs_you`]).
        if state == RowState::Quiet && self.finished_unseen(id, cx) {
            return RowState::Waiting;
        }
        state
    }

    /// Whether a shell is back at its prompt after a command that finished while its tab was not shown, failed or not
    /// (Y32), until the tab is shown. The planted fault `finished-not-needs` never counts it.
    fn finished_unseen(&self, id: &str, cx: &App) -> bool {
        if self.kit.record().faults().is("finished-not-needs") || self.acp_session(id).is_some() {
            return false;
        }
        let Some(look) = self.status.side.get(id) else {
            return false;
        };
        let shown = self
            .workspace
            .groups
            .get(self.workspace.active)
            .is_some_and(|group| group.layout.contains(id));
        let finished = self
            .panes
            .get(id)
            .and_then(|pane| pane.0.read(cx).last_finished_id());
        look.at_shell
            && !look.exited
            && !shown
            && finished.is_some()
            && self
                .side
                .finished_seen
                .get(id)
                .is_some_and(|seen| *seen != finished)
    }

    /// Whether tab `index` needs you: its row shows so, or its focused pane's shell is back at its prompt after an
    /// unseen finished command whose row keeps the failed or done mark.
    pub(super) fn tab_needs_you(&self, index: usize, cx: &App) -> bool {
        self.tab_state(index, cx) == RowState::Waiting
            || self
                .workspace
                .groups
                .get(index)
                .is_some_and(|group| self.finished_unseen(&group.focus, cx))
    }

    /// The tabs with output the user has not seen: not the active one, and a pane of it has shown new screens since
    /// its tab was last active.
    pub(super) fn unread_tabs(&self, cx: &App) -> BTreeSet<usize> {
        self.workspace
            .groups
            .iter()
            .enumerate()
            .filter(|(index, group)| {
                group.layout.leaves().iter().any(|id| {
                    self.acp_unread(id, *index)
                        || (*index != self.workspace.active
                            && self.panes.get(id).is_some_and(|pane| {
                                pane.0.read(cx).outputs()
                                    > self.side.seen.get(id).copied().unwrap_or(0)
                            }))
                })
            })
            .map(|(index, _)| index)
            .collect()
    }

    /// Called at the start of every frame: the active tab's output counts as seen.
    pub(super) fn side_tabs_frame(&mut self, cx: &App) {
        // Fast update for the active tab's panes (usually 1-2 panes) without allocating when unchanged.
        let mut active_changed = false;
        if let Some(group) = self.workspace.groups.get(self.workspace.active) {
            let panes = &self.panes;
            let seen = &mut self.side.seen;
            let finished_seen = &mut self.side.finished_seen;
            for_each_leaf(&group.layout, &mut |id| {
                if let Some(pane) = panes.get(id) {
                    let pane = pane.0.read(cx);
                    let outputs = pane.outputs();
                    if let Some(slot) = seen.get_mut(id) {
                        *slot = outputs;
                    } else {
                        seen.insert(id.to_owned(), outputs);
                    }
                    let finished = pane.last_finished_id_ref();
                    if let Some(slot) = finished_seen.get_mut(id) {
                        if slot.as_deref() != finished {
                            *slot = finished.map(str::to_owned);
                            active_changed = true;
                        }
                    } else {
                        finished_seen.insert(id.to_owned(), finished.map(str::to_owned));
                        active_changed = true;
                    }
                }
            });
        }
        let workspace_hash = hash_workspace(&self.workspace);
        self.side.workspace_hash = workspace_hash;
        let pane_rev = self.side.pane_rev.load(Ordering::Acquire);
        let sig = (
            workspace_hash,
            pane_rev,
            self.status_rev,
            self.agent_tabs.rev,
        );
        if !active_changed
            && self.side.frame_sig == Some(sig)
            && (!self.grouped() || !self.side.known.is_empty())
        {
            self.agent_tabs_frame();
            return;
        }
        self.side.frame_sig = Some(sig);
        // Only the active tab's panes are drawn; the others fetch their screens only now and then (link.rs).
        let shown = self
            .workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.layout.leaves())
            .unwrap_or_default();
        for (id, pane) in &self.panes {
            let pane = pane.0.read(cx);
            let is_shown = shown.contains(id);
            pane.set_shown(is_shown);
            let finished = pane.last_finished_id_ref();
            if is_shown {
                if let Some(slot) = self.side.finished_seen.get_mut(id) {
                    if slot.as_deref() != finished {
                        *slot = finished.map(str::to_owned);
                    }
                } else {
                    self.side
                        .finished_seen
                        .insert(id.clone(), finished.map(str::to_owned));
                }
            } else if !self.side.finished_seen.contains_key(id) {
                self.side
                    .finished_seen
                    .insert(id.clone(), finished.map(str::to_owned));
            }
        }
        if let Some(group) = self.workspace.groups.get(self.workspace.active)
            && self.side.active_pane.as_deref() != Some(group.focus.as_str())
        {
            let had_active = self.side.active_pane.is_some();
            self.side.activation += 1;
            self.side
                .activations
                .insert(group.focus.clone(), self.side.activation);
            self.side.active_pane = Some(group.focus.clone());
            if had_active {
                self.side.scroll_to_active = true;
            }
            // The planted `refold-on-switch` folds every project but the shown tab's, as the column once did.
            if self.kit.record().faults().refold_on_switch() && !self.side.known.is_empty() {
                self.side.open = BTreeSet::from([self.tab_project(self.workspace.active)]);
            }
        }
        for group in &self.workspace.groups {
            if !self.side.first_project.contains_key(&group.focus)
                && let Some(project) = self
                    .status
                    .side
                    .get(&group.focus)
                    .and_then(|look| look.project.clone())
            {
                self.side.first_project.insert(group.focus.clone(), project);
            }
        }
        self.agent_tabs_frame();
        self.side.unread_shown = self.unread_tabs(cx);
        self.meet_projects(cx);
    }

    /// The label of project `key` for the title bar's project button, read from `cached_data` without rebuilding
    /// all sections on every frame.
    pub(super) fn cached_project_label(&self, key: &Option<PathBuf>, cx: &App) -> String {
        if let Some(cached) = &self.side.cached_data
            && cached.data_sig == self.side_data_sig(cx)
            && !cached.sections.is_empty()
        {
            return cached
                .sections
                .iter()
                .find(|section| section.key == *key)
                .map_or_else(|| OTHER_GROUP.to_owned(), |section| section.label.clone());
        }
        self.project_sections(cx)
            .into_iter()
            .find(|section| section.key == *key)
            .map_or_else(|| OTHER_GROUP.to_owned(), |section| section.label)
    }

    /// Keys while the filter field has the keyboard: typed text, Backspace, and Escape, which clears the field (and
    /// once it is empty gives the keyboard back to the pane, as Escape does from any control). True when taken.
    pub(super) fn side_filter_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let keystroke = &event.keystroke;
        let modifiers = &keystroke.modifiers;
        // Ctrl+Tab and Ctrl+Shift+Tab open and step the switcher with side tabs; Escape closes it.
        if self.vertical() && modifiers.control && !modifiers.alt && keystroke.key == "tab" {
            self.step_tab_switcher(modifiers.shift, window, cx);
            return true;
        }
        if keystroke.key == "escape" && self.cancel_tab_switcher(window, cx) {
            return true;
        }
        // Ctrl+1..9 go to the tab of that number in the list's order, folded ones counted.
        if self.vertical()
            && modifiers.control
            && !modifiers.shift
            && !modifiers.alt
            && let Some(number) = keystroke
                .key
                .parse::<usize>()
                .ok()
                .filter(|number| (1..=9).contains(number))
        {
            // The planted fault `numbers-global` counts the server's whole list, every window's tabs, as 2.4 did.
            let number = if self.kit.record().faults().is("numbers-global") {
                number.checked_sub(self.tabs_before_this_window())
            } else {
                Some(number)
            };
            if let Some(tab) = number.and_then(|number| self.numbered_tab(number, cx)) {
                self.side.scroll_to_active = true;
                self.act(window, cx, move |this, _, _| this.select_tab(tab));
            }
            return true;
        }
        // L steps to the next line style and Shift+L back, while a row of the side tabs has the keyboard; in a
        // terminal, an editor or the filter field it is an ordinary letter (the planted `l-in-terminal` takes it
        // everywhere but the filter).
        if self.vertical()
            && keystroke.key == "l"
            && !modifiers.control
            && !modifiers.alt
            && !modifiers.platform
            && !self.side.field.is_focused(window)
            && (self.side_has_keyboard(window, cx) || self.kit.record().faults().l_in_terminal())
        {
            let next = self
                .tools
                .lines
                .side_tabs
                .step(modifiers.shift, LineStyle::SIDE_TABS);
            self.store_settings(&vec![("side_tab_lines", Some(json!(next.name())))], cx);
            return true;
        }
        // Navigate the full side-tab row/pane list (including culled off-screen sections) with arrows, Home, End,
        // PageUp, PageDown, and Tab/Shift+Tab.
        if self.side_nav_key(event, window, cx) {
            return true;
        }
        if !self.vertical() || !self.side.field.is_focused(window) {
            return false;
        }
        let filter = self.side.filter.clone();
        let plain = !modifiers.control && !modifiers.alt && !modifiers.platform;
        match keystroke.key.as_str() {
            "escape" if plain && !filter.is_empty() => filter.set(""),
            // Enter goes to the first match, opens its project and clears the field.
            "enter" if plain && !filter.is_empty() => {
                let sections = self.project_sections(cx);
                let rows = self.side_rows(&sections, cx);
                let first = self
                    .side_plan(&sections, &rows, &filter.text())
                    .iter()
                    .find_map(|shown| shown.drawn.first().copied());
                filter.set("");
                if let Some(tab) = first {
                    let key = self.tab_project(tab);
                    if self.grouped() && self.side.open.insert(key) {
                        self.keep_folds();
                    }
                    self.side.scroll_to_active = true;
                    // The change gives the keyboard to the tab's pane (after_change).
                    self.act(window, cx, move |this, _, _| this.select_tab(tab));
                }
            }
            "escape" | "tab" | "enter" => return false,
            _ => {
                let Some(told) = filter.key(event, cx) else {
                    return false;
                };
                self.field_told(told, cx);
            }
        }
        cx.notify();
        true
    }

    /// After a frame that drew a moving badge: the next spinner step is drawn at the next 4 Hz boundary. Nothing is
    /// scheduled while no badge moves, when Animations is off, or when the window is not focused.
    pub(super) fn side_schedule(
        &mut self,
        animate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !animate {
            self.side.step = None;
            return;
        }
        if self.side.step.is_some() {
            return;
        }
        let period_ms = u64::from(1000 / t::SPINNER_STEPS_PER_SECOND);
        let elapsed_ms = self.side.epoch.elapsed().as_millis() as u64;
        let wait_ms = (period_ms - (elapsed_ms % period_ms)).max(1);
        let step = Duration::from_millis(wait_ms);
        self.side.step = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(step).await;
            let _ = this.update(cx, |this, cx| {
                this.side.step = None;
                cx.notify();
            });
        }));
    }

    /// A row for every tab, in tab order; `sections` (empty with grouping off) give each row its group's label.
    fn side_rows(&self, sections: &[Section], cx: &App) -> Vec<Row> {
        let grouped = self.grouped();
        let faults = self.kit.record().faults();
        let least = if faults.pane_rows_single() { 1 } else { 2 };
        let second_line_branch = faults.second_line_branch();
        let rename_names_panes = faults.rename_names_panes();
        let default_look = PaneLook::default();
        let mut tab_group: Vec<Option<&str>> = if grouped {
            vec![None; self.workspace.groups.len()]
        } else {
            Vec::new()
        };
        if grouped {
            for section in sections {
                for &tab in &section.tabs {
                    if let Some(slot) = tab_group.get_mut(tab) {
                        *slot = Some(section.label.as_str());
                    }
                }
            }
        }
        (0..self.workspace.groups.len())
            .map(|index| {
                let group = &self.workspace.groups[index];
                let focus = &group.focus;
                let look = self.status.side.get(focus).unwrap_or(&default_look);
                let (mark, agent) = match self.acp_session(focus) {
                    Some(session) => session_mark(session.name.as_deref(), &self.agent_programs),
                    None => mark_of(look.program.as_deref(), &self.agent_programs),
                };
                // Pane rows only for a tab with two or more panes (every tab under the planted `pane-rows-single`).
                let has_pane_rows = match &group.layout {
                    boltty_core::layout::Layout::Leaf(_) => least <= 1,
                    boltty_core::layout::Layout::Split { .. } => true,
                };
                let named = self.tab_named(index);
                let auto_title = self.tab_auto_title(index);
                // A named tab shows its automatic title on the second line while that is all the branch would say
                // (grouping on, and the branch is the project header's); else it keeps the branch and the automatic
                // title goes to the tooltip.
                // A tab the user put here says where it really works.
                let placed = grouped && group.place.is_some() && !faults.is("placed-folder-hidden");
                let auto_sub = named
                    && !placed
                    && grouped
                    && !second_line_branch
                    && (!look.branch || look.project_branch.as_deref() == Some(look.sub.as_str()));
                let tooltip = if placed {
                    let branch = if look.branch { format!(", branch {}", look.sub) } else { String::new() };
                    format!("Works in {}{branch}", look.folder)
                } else if named && !auto_sub {
                    format!("Automatic title: {auto_title}")
                } else {
                    String::new()
                };
                let panes = if has_pane_rows {
                    group
                        .layout
                        .leaves()
                        .into_iter()
                        .map(|id| {
                            let title = if named && rename_names_panes {
                                self.tab_title(index)
                            } else {
                                self.status
                                    .pane_titles
                                    .get(&id)
                                    .cloned()
                                    .unwrap_or_else(|| auto_title.clone())
                            };
                            (id, title)
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                Row {
                    tab: index,
                    panes,
                    title: self.tab_title(index),
                    named,
                    tooltip,
                    auto_sub,
                    changes: self.tab_count_text(index),
                    auto_title: auto_title.clone(),
                    group: grouped.then(|| tab_group[index].unwrap_or(OTHER_GROUP).to_owned()),
                    sub: if auto_sub {
                        auto_title
                    } else if placed {
                        own_places::short_folder(&look.folder)
                    } else {
                        look.sub.clone()
                    },
                    branch: look.branch && !placed,
                    worktree: look.worktree,
                    mark,
                    agent,
                    state: self.tab_state(index, cx),
                    needs_you: self.tab_needs_you(index, cx),
                    unread: self.side.unread_shown.contains(&index),
                }
            })
            .collect()
    }

    /// What the column shows, in order. Grouped, every project has a header: an open project shows its tabs, a
    /// folded one only those that need you; while the filter has text, the projects with a match open for them and
    /// the others are left out. With grouping off every tab is one list (only the active project's under the planted
    /// fault `off-still-filters`). The row of the tab being renamed is always drawn, as the name field is in it: a
    /// folded project or the filter would otherwise leave typing in a field nobody sees. Folds stay as they are.
    fn side_plan(&self, sections: &[Section], rows: &[Row], filter: &str) -> Vec<Shown> {
        let faults = self.kit.record().faults();
        let active = self.tab_project(self.workspace.active);
        let filtering = !filter.is_empty();
        // The planted `rename-row-not-drawn` leaves the renamed row folded or filtered away like any other.
        let renaming = self
            .renaming()
            .filter(|_| !faults.is("rename-row-not-drawn"));
        if self.grouped() {
            return sections
                .iter()
                .enumerate()
                .filter_map(|(place, section)| {
                    // The planted `filter-current-project` searches the shown tab's project only.
                    let searched = !faults.filter_current_project() || section.key == active;
                    let matches: Vec<usize> = section
                        .tabs
                        .iter()
                        .copied()
                        .filter(|&tab| searched && rows[tab].matches(filter))
                        .collect();
                    // A project with no match is left out while the filter has text; its tabs stay in the record
                    // as hidden rows.
                    let renamed = renaming.filter(|tab| section.tabs.contains(tab));
                    if filtering && matches.is_empty() && renamed.is_none() {
                        return Some(Shown {
                            section: Some(place),
                            head: false,
                            open: false,
                            drawn: Vec::new(),
                            hidden: section.tabs.clone(),
                            matched: 0,
                        });
                    }
                    let open = filtering || self.side.open.contains(&section.key);
                    // The planted `folded-project-hidden` leaves a folded project out, as the column did before.
                    if !open && renamed.is_none() && faults.folded_project_hidden() {
                        return None;
                    }
                    let drawn: Vec<usize> = section
                        .tabs
                        .iter()
                        .copied()
                        .filter(|&tab| {
                            renamed == Some(tab)
                                || if filtering {
                                    matches.contains(&tab)
                                } else {
                                    open || (rows[tab].needs_you && !faults.folded_hides_waiting())
                                }
                        })
                        .collect();
                    let hidden = section
                        .tabs
                        .iter()
                        .copied()
                        .filter(|tab| !drawn.contains(tab))
                        .collect();
                    Some(Shown {
                        section: Some(place),
                        head: true,
                        open,
                        drawn,
                        hidden,
                        matched: matches.len(),
                    })
                })
                .collect();
        }
        let filters = faults.off_still_filters();
        let (drawn, hidden): (Vec<usize>, Vec<usize>) =
            (0..self.workspace.groups.len()).partition(|&tab| {
                renaming == Some(tab)
                    || (!filters || self.tab_project(tab) == active) && rows[tab].matches(filter)
            });
        let matched = drawn.len();
        vec![Shown {
            section: None,
            head: false,
            open: true,
            drawn,
            hidden,
            matched,
        }]
    }

    /// How many tabs of other windows come before this window's first in the server's whole list (for the planted
    /// fault `numbers-global`).
    fn tabs_before_this_window(&self) -> usize {
        let Some(first) = self
            .workspace
            .groups
            .first()
            .map(|group| group.layout.leaves())
        else {
            return 0;
        };
        let reply =
            crate::request_log::exchange(&self.client, 3, "session_list", &serde_json::json!({}))
                .unwrap_or_default();
        reply["sessions"]
            .as_array()
            .and_then(|sessions| {
                sessions.iter().position(|session| {
                    session["tab_id"]
                        .as_str()
                        .is_some_and(|id| first.iter().any(|leaf| leaf == id))
                })
            })
            .unwrap_or(0)
    }

    /// The tabs in the list's order from the top, folded ones included, as Ctrl+1..9 count them: by project with
    /// grouping on, in tab order with it off. The planted `numbers-skip-folded` counts the drawn tabs only.
    fn list_order(&self, sections: &[Section], plan: &[Shown]) -> Vec<usize> {
        if self.kit.record().faults().numbers_skip_folded() {
            return plan.iter().flat_map(|shown| shown.drawn.clone()).collect();
        }
        if self.grouped() {
            sections
                .iter()
                .flat_map(|section| section.tabs.clone())
                .collect()
        } else {
            (0..self.workspace.groups.len()).collect()
        }
    }

    /// The tab Ctrl+`number` goes to with side tabs: the `number`th in the list's order.
    fn numbered_tab(&self, number: usize, cx: &App) -> Option<usize> {
        let sections = if self.grouped() {
            self.project_sections(cx)
        } else {
            Vec::new()
        };
        let rows = self.side_rows(&sections, cx);
        let plan = self.side_plan(&sections, &rows, "");
        self.list_order(&sections, &plan)
            .get(number.checked_sub(1)?)
            .copied()
    }

    /// Whether a tab row or a pane row of the side tabs has the keyboard (a click or Ctrl+F6 gives it to them).
    /// The tabs whose rows the side column draws now, in plan order.
    pub(super) fn drawn_tabs(&self, cx: &App) -> Vec<usize> {
        let sections = self.project_sections(cx);
        let rows = self.side_rows(&sections, cx);
        self.side_plan(&sections, &rows, "")
            .into_iter()
            .flat_map(|shown| shown.drawn)
            .collect()
    }

    /// Handles Up/Down/Home/End/PageUp/PageDown and Tab/Shift+Tab across all side-tab rows and panes,
    /// including sections culled off-screen.
    fn side_nav_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let keystroke = &event.keystroke;
        let modifiers = &keystroke.modifiers;
        if !self.vertical()
            || self.side.field.is_focused(window)
            || modifiers.control
            || modifiers.alt
            || modifiers.platform
        {
            return false;
        }
        let Some(focused_id) = self.side_focused_control_id(window, cx) else {
            return false;
        };
        if !modifiers.shift
            && matches!(
                keystroke.key.as_str(),
                "up" | "down" | "home" | "end" | "pageup" | "pagedown"
            )
        {
            let page_h = self
                .side
                .list_bounds
                .get()
                .map_or(300.0, |b| f32::from(b.size.height))
                .max(t::SIDE_TAB_ROW_HEIGHT);
            let target = if let Some(cur) = self
                .side
                .nav_rows
                .iter()
                .position(|entry| entry.control_id == focused_id)
            {
                let next = step_nav_index(&self.side.nav_rows, cur, keystroke.key.as_str(), page_h);
                self.side.nav_rows.get(next).cloned()
            } else if let Some(cur) = self
                .side
                .nav_panes
                .iter()
                .position(|entry| entry.control_id == focused_id)
            {
                let next =
                    step_nav_index(&self.side.nav_panes, cur, keystroke.key.as_str(), page_h);
                self.side.nav_panes.get(next).cloned()
            } else {
                None
            };
            if let Some(entry) = target {
                self.focus_side_nav_entry(&entry, window, cx);
                return true;
            }
        } else if keystroke.key == "tab"
            && self.side.has_culled_sections
            && let Some(cur) = self
                .side
                .nav_all
                .iter()
                .position(|entry| entry.control_id == focused_id)
        {
            let next = if modifiers.shift {
                cur.checked_sub(1)
            } else {
                (cur + 1 < self.side.nav_all.len()).then_some(cur + 1)
            };
            if let Some(next_idx) = next
                && let Some(entry) = self.side.nav_all.get(next_idx).cloned()
            {
                self.focus_side_nav_entry(&entry, window, cx);
                return true;
            }
        }
        false
    }

    /// The control id of whichever side-tab header, tab row, or pane row holds keyboard focus.
    fn side_focused_control_id(&self, window: &Window, cx: &App) -> Option<u32> {
        let (screen, id) = self.kit.focused_control_id(window, cx)?;
        (screen == SCREEN
            && ((FIRST_ROW_ID..FIRST_CLOSE_ID).contains(&id)
                || (FIRST_PANE_ID..FIRST_PANE_ID + MAX_PANE_ROWS).contains(&id)
                || (FIRST_HEAD_ID..FIRST_HEAD_ID + MAX_HEADS).contains(&id)))
        .then_some(id)
    }

    /// Scrolls the side list so `[y, y + height]` (in list content coordinates) is inside the viewport.
    fn scroll_side_to_show(&mut self, y: f32, height: f32, window: &Window) {
        let Some(vh) = self
            .side
            .list_bounds
            .get()
            .map(|bounds| f32::from(bounds.size.height))
            .filter(|vh| *vh > 1.0)
        else {
            return;
        };
        let handle = &self.side.scroll;
        let max =
            f32::from(handle.max_offset().y).max((self.side.nav_content_height - vh).max(0.0));
        let now = (-f32::from(handle.offset().y)).max(0.0);
        let next = if y < now {
            y
        } else if y + height > now + vh {
            (y + height - vh).max(0.0)
        } else {
            return;
        }
        .clamp(0.0, max);
        if (next - now).abs() > 0.01 {
            let scale = window.scale_factor();
            handle.set_offset(gpui::point(handle.offset().x, px(-next)));
            self.side.glide.jump((next * scale).round());
            self.side.scroll_laid.set(Some(next));
        }
    }

    /// Scrolls the side list so tab `tab` (or its folded project header) is in view.
    pub(super) fn scroll_side_to_tab(&mut self, tab: usize, window: &Window) {
        if let Some(entry) = self
            .side
            .nav_rows
            .iter()
            .find(|entry| entry.target == NavTarget::Tab { tab })
            .cloned()
        {
            self.scroll_side_to_show(entry.y, entry.height, window);
            return;
        }
        let project = self.tab_project(tab);
        if let Some(entry) = self
            .side
            .nav_rows
            .iter()
            .find(|entry| {
                entry.target
                    == NavTarget::Head {
                        key: project.clone(),
                    }
            })
            .cloned()
        {
            self.scroll_side_to_show(entry.y, entry.height, window);
        }
    }

    /// Scrolls `entry` into view and moves keyboard focus to it immediately so back-to-back key presses
    /// step from the new control even before the next frame draws its section.
    fn focus_side_nav_entry(
        &mut self,
        entry: &NavEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_side_to_show(entry.y, entry.height, window);
        let handle = self
            .kit
            .focus_slot_control(SCREEN, entry.control_id, window, cx);
        self.side.last_focused = Some(handle);
        self.side.focused_slot = Some(entry.item_id);
        cx.notify();
    }

    /// The tab whose row has the keyboard, if one does (F2 renames it).
    pub(super) fn side_keyboard_tab(&self, window: &Window, cx: &App) -> Option<usize> {
        let id = self.side_focused_control_id(window, cx)?;
        (FIRST_ROW_ID..FIRST_CLOSE_ID)
            .contains(&id)
            .then(|| (id - FIRST_ROW_ID) as usize)
    }

    fn side_has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.side_focused_control_id(window, cx).is_some()
    }

    /// Every pane of a tab with two or more panes, for the look to read their titles.
    pub(super) fn split_leaves(&self) -> Vec<String> {
        self.workspace
            .groups
            .iter()
            .map(|group| group.layout.leaves())
            .filter(|leaves| leaves.len() >= 2)
            .flatten()
            .collect()
    }

    /// Ctrl went down or up: the tabs' numbers show while it is held, and its release takes the Ctrl+Tab switcher to
    /// its selected tab.
    pub(super) fn side_modifiers(
        &mut self,
        ctrl: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.side.ctrl_held != ctrl {
            self.side.ctrl_held = ctrl;
            if self.vertical() {
                cx.notify();
            }
        }
        if !ctrl {
            self.release_tab_switcher(window, cx);
        }
    }

    /// A click on a project's header: it folds or opens in place, and the choice is kept. The planted
    /// `header-switches-project` also shows that project's tab.
    fn toggle_project(&mut self, key: Option<PathBuf>, cx: &mut Context<Self>) -> Option<usize> {
        if !self.side.open.remove(&key) {
            self.side.open.insert(key.clone());
        }
        self.keep_folds();
        cx.notify();
        self.kit
            .record()
            .faults()
            .header_switches_project()
            .then(|| self.project_tab(&key))
            .flatten()
    }

    /// The project switcher's choice unfolds that project's header: the others keep their fold state, and the choice
    /// is kept like a click on the header. The planted `switcher-keeps-fold` leaves the header as it was.
    pub(super) fn unfold_project(&mut self, key: Option<PathBuf>) {
        if !self.kit.record().faults().switcher_keeps_fold() && self.side.open.insert(key) {
            self.keep_folds();
        }
    }

    /// Shows project `key` folded, also one this window has not seen yet.
    pub(super) fn fold_project(&mut self, key: PathBuf) {
        let key = Some(key);
        self.side.known.insert(key.clone());
        self.side.open.remove(&key);
        self.keep_folds();
    }

    /// Writes the open and folded projects to the folds file. A failure leaves the file as it was: the folds then
    /// last until the window closes.
    /// A window with a group keeps its own under its id, so folding in one window folds nothing in another, and the
    /// ids of windows that have ended are dropped as it writes; a window without one keeps them at the top, as 2.4
    /// did. The planted fault `folds-shared-across-windows` keeps every window's at the top.
    fn keep_folds(&self) {
        let Some(path) = folds_file() else {
            return;
        };
        let mut file = read_folds_file();
        let own = self.folds_window();
        let mut folds = serde_json::Map::new();
        if let Some(id) = own
            && let Some(kept) = file.get(id).and_then(serde_json::Value::as_object)
        {
            folds.clone_from(kept);
        } else if own.is_none() {
            folds = file
                .iter()
                .filter(|(_, value)| value.is_boolean())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
        }
        for key in &self.side.known {
            folds.insert(
                fold_name(key),
                serde_json::Value::Bool(self.side.open.contains(key)),
            );
        }
        match own {
            Some(id) => {
                // Only windows the server still lists keep their folds.
                if !self.windows.groups.is_empty() {
                    let live: Vec<&str> = self
                        .windows
                        .groups
                        .iter()
                        .map(|group| group.id.as_str())
                        .collect();
                    file.retain(|key, value| {
                        value.is_boolean() || key == id || live.contains(&key.as_str())
                    });
                }
                file.insert(id.to_owned(), serde_json::Value::Object(folds));
            }
            None => file.extend(folds),
        }
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Ok(text) = serde_json::to_string(&file) {
            let _ = std::fs::write(path, text);
        }
    }

    /// The window group whose folds this window keeps: its own, or none (the file's top) while it has none.
    fn folds_window(&self) -> Option<&str> {
        if self.kit.record().faults().is("folds-shared-across-windows") {
            return None;
        }
        self.windows.own.as_deref()
    }

    /// Projects the list meets for the first time take their kept state; one without any opens when it holds the
    /// shown tab, and is folded otherwise. Waits for the first look, which says where each tab is. The planted
    /// `folds-forgotten-on-restart` keeps nothing from the last run.
    fn meet_projects(&mut self, cx: &App) {
        let looked = self
            .workspace
            .groups
            .iter()
            .any(|group| self.status.side.contains_key(&group.focus));
        if !looked || !self.grouped() {
            return;
        }
        let faults = self.kit.record().faults();
        if self.side.kept.is_none() {
            self.side.kept = Some(if faults.folds_forgotten_on_restart() {
                BTreeMap::new()
            } else {
                read_folds(self.folds_window())
            });
        }
        let active = self.tab_project(self.workspace.active);
        let mut met = false;
        let mut keys: Vec<Option<PathBuf>> = (0..self.workspace.groups.len())
            .map(|index| self.tab_project(index))
            .collect();
        if faults.is("empty-project-shown") {
            for name in &self.side.folds_at_start {
                if !name.is_empty() {
                    keys.push(Some(PathBuf::from(name)));
                }
            }
        }
        let _ = cx;
        for key in keys {
            if !self.side.known.insert(key.clone()) {
                continue;
            }
            met = true;
            let kept = self
                .side
                .kept
                .as_ref()
                .and_then(|kept| kept.get(&fold_name(&key)).copied());
            if kept.unwrap_or(key == active) {
                self.side.open.insert(key);
            }
        }
        if met {
            self.keep_folds();
        }
    }

    /// How many open editor tabs show a file of project `key` (None: Other).
    fn project_editors(&self, key: &Option<PathBuf>, cx: &App) -> usize {
        self.editor_files(cx)
            .iter()
            .filter(|file| file.parent().and_then(boltty_state::project::project_of) == *key)
            .count()
    }

    /// A project's header: a chevron, its label and at the right end its count: the tab count, "N need you" while
    /// it is folded with tabs that need you, "M of N" while the filter has text. A click folds or opens it in place.
    /// Its landmark carries the label, the fold state and the counts; `slots` measure the row and the chevron.
    // The header needs its section, what is shown of it, the filter, its place, its line slots and the keyboard.
    #[allow(clippy::too_many_arguments)]
    fn side_group_head(
        &self,
        section: &Section,
        (shown, turn): (&Shown, Option<f32>),
        filtering: bool,
        index: u32,
        slots: (tree_lines::Slot, tree_lines::Slot),
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = &self.colors;
        let folded = !shown.open;
        let needs_you = if folded && self.kit.record().faults().folded_hides_needs() {
            0
        } else {
            section.needs_you
        };
        let (count, ink) = if folded && needs_you > 0 {
            let singular = self.kit.record().faults().count_needs_singular();
            (needs_you_words(needs_you, singular), colors.agent)
        } else if filtering {
            (
                format!("{} of {}", shown.matched, section.tabs.len()),
                colors.muted_foreground,
            )
        } else {
            (section.tabs.len().to_string(), colors.muted_foreground)
        };
        let moving = self.side_is_moving(&super::side_drag::Moving::Project(section.key.clone()));
        let record = self.kit.record();
        if record.enabled() {
            let mut fields = Map::new();
            fields.insert("project".into(), json!(section.label));
            fields.insert("folded".into(), json!(folded));
            fields.insert("own".into(), json!(section.key.as_deref().is_some_and(|key| own_places::group_name(key).is_some())));
            fields.insert("terminals".into(), json!(section.tabs.len()));
            fields.insert(
                "editors".into(),
                json!(self.project_editors(&section.key, cx)),
            );
            fields.insert("needs_you".into(), json!(needs_you));
            fields.insert("count".into(), json!(count));
            fields.insert("moving".into(), json!(moving));
            // The main folder's branch (a worktree's tabs show their own).
            let branch = section
                .key
                .as_deref()
                .filter(|key| key.is_absolute())
                .and_then(pane_input::git_branch)
                .map(|branch| escape(&branch));
            fields.insert("branch".into(), json!(branch));
            record.set_landmark_fields("side-tab-group", index, fields);
        }
        // While the rows fold the chevron turns from right (shut) to down (open).
        let icon = match turn {
            Some(degrees) => svg().data(Icon::ChevronRight.svg()).with_transformation(
                gpui::Transformation::rotate(gpui::radians(degrees.to_radians())),
            ),
            None if folded => svg().data(Icon::ChevronRight.svg()),
            None => svg().data(Icon::ChevronDown.svg()),
        };
        let chevron = div()
            .relative()
            .flex_none()
            .size(px(t::SIDE_TREE_CHEVRON))
            .child(
                icon.size(px(t::SIDE_TREE_CHEVRON))
                    .text_color(paint(colors.muted_foreground, 1.0)),
            )
            .child(tree_lines::measure(slots.1));
        let key = section.key.clone();
        let this = cx.entity();
        let presser = cx.entity();
        let (menu, menu_key) = (cx.entity(), section.key.clone());
        let (press_key, press_label, press_tabs) = (
            section.key.clone(),
            section.label.clone(),
            section.tabs.len(),
        );
        // A list-row control in the rows' group, in their arrow order: Up from a project's first row reaches it, and
        // Enter or Space folds it as a click does; with the keyboard on it the move keys move its project.
        let content = div()
            .flex()
            .w_full()
            .h_full()
            .items_center()
            .gap(px(t::SPACE_6))
            .pl(px(t::SIDE_TREE_HEAD_PAD_LEFT))
            .pr(px(t::SPACE_8))
            .text_size(px(t::SIDE_GROUP_TEXT))
            .text_color(paint(colors.muted_foreground, 1.0))
            .child(chevron)
            .child(match self.group_name_field(section.key.as_deref(), (width - 84.0).max(60.0), window, cx) {
                Some(field) => field,
                None => div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                    .child(section.label.clone())
                    .into_any_element(),
            })
            .children(section.key.as_deref().and_then(own_places::group_name).map(|_| {
                svg()
                    .flex_none()
                    .data(Icon::OwnGroup.svg())
                    .size(px(t::SIDE_SUB_ICON_SIZE))
                    .text_color(paint(colors.muted_foreground, 1.0))
            }))
            .child(
                div()
                    .ml_auto()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(paint(ink, 1.0))
                    .child(count),
            );
        let control = Control::new(Kind::ListRow, FIRST_HEAD_ID + index, section.label.clone())
            .group(ROWS)
            .height(t::SIDE_TREE_HEAD_HEIGHT)
            .width(width)
            .content(content)
            .on_click(move |window, cx| {
                let key = key.clone();
                this.update(cx, |this, cx| {
                    if let Some(tab) = this.toggle_project(key, cx) {
                        this.act(window, cx, move |this, _, _| this.select_tab(tab));
                    }
                });
            });
        let mut head = div()
            .id(("side-tab-group", index as usize))
            .relative()
            .flex_none()
            .rounded_surface(self.kit.record(), "side-tree-head", t::RADIUS_MEDIUM)
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let key = press_key.clone();
                let label = press_label.clone();
                presser.update(cx, |this, cx| {
                    this.ask_to_be_followed(window, cx);
                    this.press_side_head(key, label, press_tabs, event.position, cx)
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                let key = menu_key.clone();
                menu.update(cx, |this, cx| this.open_project_menu(key, event.position, window, cx));
            })
            .child(self.kit.build(SCREEN, control, window, cx))
            .child(tree_lines::measure(slots.0))
            .child(self.side_places.head(section.key.clone()))
            .child(record.landmark_with_text("side-tab-group", index, section.label.clone()));
        if moving {
            head = head.opacity(super::side_drag::MOVING_OPACITY);
        }
        head.into_any_element()
    }

    /// The side column, and whether one of its badges moves (so the window draws its next step).
    /// The projects and rows the side tabs show, read from the workspace, the last look and the panes.
    fn side_data(&mut self, cx: &App) -> (Vec<Section>, Vec<Row>) {
        let sections = if self.grouped() {
            self.project_sections(cx)
        } else {
            Vec::new()
        };
        self.tab_switcher_closed();
        let rows = self.side_rows(&sections, cx);
        (sections, rows)
    }

    /// Computes the cheap O(1) signature of all data sources feeding `side_data` and `side_plan`.
    fn side_data_sig(&self, cx: &App) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.side.workspace_hash.hash(&mut hasher);
        self.status_rev.hash(&mut hasher);
        self.changes.revision().hash(&mut hasher);
        self.side.pane_rev.load(Ordering::Acquire).hash(&mut hasher);
        self.agent_tabs.rev.hash(&mut hasher);
        self.client.session_view_rev().hash(&mut hasher);
        self.settings_rev.hash(&mut hasher);
        self.post_ai.hash(&mut hasher);
        self.tab_groups.hash(&mut hasher);
        self.side_folded().hash(&mut hasher);
        self.side.filter.text().hash(&mut hasher);
        self.side.open.hash(&mut hasher);
        self.side.known.len().hash(&mut hasher);
        self.side.unread_shown.hash(&mut hasher);
        self.renaming().hash(&mut hasher);
        if !self.has_editors() {
            0usize.hash(&mut hasher);
        } else {
            self.editor_files(cx).hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Rebuilds the cached sections, rows, plan, tab order, and content keys when a data source changed.
    fn refresh_side_data(&mut self, data_sig: u64, cx: &App) {
        let (sections, rows) = self.side_data(cx);
        let filter = self.side.filter.text();
        let plan = self.side_plan(&sections, &rows, &filter);
        let order = self.list_order(&sections, &plan);
        let has_moving_drawn_badge = plan
            .iter()
            .flat_map(|shown| shown.drawn.iter())
            .any(|&tab| rows[tab].state.moves());
        let faults = self.kit.record().faults();
        let misses_state = faults.is("side-cache-key-misses-state");

        let session_view = self.client.session_view();
        let has_editors = self.has_editors();
        let mut content = std::collections::hash_map::DefaultHasher::new();
        sections.len().hash(&mut content);
        let mut section_hashes: Vec<u64> = Vec::with_capacity(sections.len());
        for section in &sections {
            let mut sh = std::collections::hash_map::DefaultHasher::new();
            section.key.hash(&mut sh);
            section.label.hash(&mut sh);
            section.tabs.hash(&mut sh);
            if !misses_state {
                section.needs_you.hash(&mut sh);
            }
            if self.grouped() && has_editors {
                self.project_editors(&section.key, cx).hash(&mut sh);
            }
            let h = sh.finish();
            h.hash(&mut content);
            section_hashes.push(h);
        }
        let mut row_base_hashes: Vec<u64> = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut rh = std::collections::hash_map::DefaultHasher::new();
            hash_row(row, misses_state, &mut rh);
            // The row's buttons act on this tab, not on another that looks the same and took its place.
            if !faults.is("side-close-remembers")
                && let Some(group) = self.workspace.groups.get(row.tab)
            {
                for_each_leaf(&group.layout, &mut |pane| pane.hash(&mut rh));
            }
            let clients = session_view
                .as_ref()
                .and_then(|view| view.clients.get(row.tab).copied())
                .unwrap_or(0);
            clients.hash(&mut rh);
            let started_from = self.tab_started_from(row.tab);
            started_from.hash(&mut rh);
            self.tab_grant(row.tab).hash(&mut rh);
            if let Some(pane) = started_from {
                self.started_from_title_hash(&pane, &mut rh);
            }
            let h = rh.finish();
            h.hash(&mut content);
            row_base_hashes.push(h);
        }
        let shared_rows_hash = content.finish();
        // Precompute a per-plan-section hash so unchanged sections skip per-item hashing on misses.
        let plan_hashes: Vec<(u64, bool)> = plan
            .iter()
            .map(|shown| {
                let mut ph = std::collections::hash_map::DefaultHasher::new();
                shown.section.map(|idx| section_hashes[idx]).hash(&mut ph);
                shown.head.hash(&mut ph);
                shown.open.hash(&mut ph);
                shown.matched.hash(&mut ph);
                shown.drawn.hash(&mut ph);
                let mut has_moving = false;
                for &tab in &shown.drawn {
                    row_base_hashes[tab].hash(&mut ph);
                    if rows[tab].state.moves() {
                        has_moving = true;
                    }
                    if let Some(group) = self.workspace.groups.get(tab) {
                        group.focus.hash(&mut ph);
                    }
                    for (pane_name, _) in &rows[tab].panes {
                        self.pane_row_count_text(tab, pane_name).hash(&mut ph);
                    }
                }
                (ph.finish(), has_moving)
            })
            .collect();
        // Also fold structural/view inputs that affect the plan or workspace layout.
        self.side.workspace_hash.hash(&mut content);
        self.side_folded().hash(&mut content);
        self.side.filter.text().hash(&mut content);
        self.side.open.hash(&mut content);
        self.tab_groups.hash(&mut content);
        self.renaming().hash(&mut content);
        let content_key = content.finish();

        self.side.cached_data = Some(CachedSideData {
            sections,
            rows,
            plan,
            order,
            row_base_hashes,
            plan_hashes,
            data_sig,
            content_key,
            shared_rows_hash,
            has_moving_drawn_badge,
        });
    }

    /// Maps a child slot name from [`Kit::child_slot_of_focus`] back to its [`ItemId`].
    fn parse_item_slot(name: &str) -> Option<ItemId> {
        if name == "side-head" {
            return Some(ItemId::Head);
        }
        if let Some(rest) = name.strip_prefix("side-group:") {
            return rest.parse().ok().map(ItemId::Group);
        }
        if let Some(rest) = name.strip_prefix("side-row:") {
            return rest.parse().ok().map(ItemId::Tab);
        }
        if let Some(rest) = name.strip_prefix("side-pane:") {
            return rest.parse().ok().map(ItemId::Pane);
        }
        None
    }

    /// The side tabs in the window's body: an outer cached view holding per-item cached views (side_view.rs).
    /// On an idle frame, verifying nothing changed costs O(1) with no allocations or `{:?}` formatting.
    pub(super) fn side_column_cached(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let faults = self.kit.record().faults();
        let legacy_every_frame = faults.is("side-key-every-frame");
        let pointer_fault = faults.is("side-pointer-in-key");
        let badge_frozen = faults.is("badge-frozen");

        // The planted `side-key-every-frame` fault rebuilds side_data() and hashes every row and the whole
        // workspace with `{:?}` on every frame, reproducing the idle key-frame overhead.
        let legacy_key = if legacy_every_frame {
            let data = self.side_data(cx);
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            self.side_key_legacy(&data, window, cx, &mut hasher);
            Some(hasher.finish())
        } else {
            None
        };

        let data_sig = self.side_data_sig(cx);
        if self
            .side
            .cached_data
            .as_ref()
            .is_none_or(|cached| cached.data_sig != data_sig)
        {
            self.refresh_side_data(data_sig, cx);
        }

        // F5: working and waiting badges animate at 4 steps/s while visible, active, and Animations is on;
        // scheduling runs here so cache hits never freeze the spinner (unless `badge-frozen` is planted).
        let has_moving = self
            .side
            .cached_data
            .as_ref()
            .is_some_and(|cached| cached.has_moving_drawn_badge);
        let animate = self.kit.motion() && window.is_window_active() && has_moving;
        self.side.badge_animate = animate;
        if badge_frozen {
            self.side.badge_step = 0;
        } else {
            self.side.badge_step = if animate {
                current_badge_step(&self.side.epoch)
            } else {
                0
            };
            self.side_schedule(animate, window, cx);
        }

        // F3: track which specific item the pointer is over instead of raw (x, y), unless `side-pointer-in-key`.
        let pointer = window.mouse_position();
        let over = self
            .side
            .column_bounds
            .get()
            .is_some_and(|bounds| bounds.contains(&pointer));
        self.side.hovered_slot = if over {
            self.side.hit_slot(pointer)
        } else {
            None
        };
        self.side.pointer_in_key = (pointer_fault && over).then_some(pointer);

        // Track focus only when it enters or leaves a side-tab control, so pane focus changes do not rebuild rows.
        let focused = window.focused(cx);
        if focused != self.side.last_focused {
            self.side.last_focused = focused.clone();
            self.side.focused_slot = match focused.as_ref() {
                Some(handle) if *handle == self.side.field => Some(ItemId::Head),
                Some(handle) => self
                    .kit
                    .child_slot_of_focus(super::side_view::SLOT, handle)
                    .and_then(|slot| Self::parse_item_slot(slot.as_ref()))
                    .or_else(|| {
                        let (screen, id) = self.kit.focused_control_id(window, cx)?;
                        if screen != SCREEN {
                            return None;
                        }
                        if (FIRST_HEAD_ID..FIRST_HEAD_ID + MAX_HEADS).contains(&id) {
                            Some(ItemId::Group(id - FIRST_HEAD_ID))
                        } else if (FIRST_ROW_ID..FIRST_CLOSE_ID).contains(&id) {
                            Some(ItemId::Tab((id - FIRST_ROW_ID) as usize))
                        } else if (FIRST_PANE_ID..FIRST_PANE_ID + MAX_PANE_ROWS).contains(&id) {
                            Some(ItemId::Pane(id - FIRST_PANE_ID))
                        } else {
                            None
                        }
                    })
                    .or_else(|| self.renaming().map(ItemId::Tab)),
                None => None,
            };
        }
        let focused_kbd = self.side.focused_slot.is_some() && window.last_input_was_keyboard();
        let focused_contains = match self.side.focused_slot {
            Some(ItemId::Tab(tab)) => self.kit.slot_control_contains_focused(
                SCREEN,
                FIRST_ROW_ID + tab as u32,
                window,
                cx,
            ),
            _ => false,
        };

        let key = if let Some(key) = legacy_key {
            key
        } else {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            let content_key = self
                .side
                .cached_data
                .as_ref()
                .map_or(0, |cached| cached.content_key);
            content_key.hash(&mut hasher);
            self.side.filter.seen().hash(&mut hasher);
            self.side.ctrl_held.hash(&mut hasher);
            self.side.switcher.is_some().hash(&mut hasher);
            self.side.most_rows.hash(&mut hasher);
            self.side.most_groups.hash(&mut hasher);
            self.side.most_panes.hash(&mut hasher);
            self.side.most_nodes.hash(&mut hasher);
            self.side.refocus.hash(&mut hasher);
            self.side.scroll_to_active.hash(&mut hasher);
            self.menu_tab().hash(&mut hasher);
            self.side_width().to_bits().hash(&mut hasher);
            window.is_window_active().hash(&mut hasher);
            window.scale_factor().to_bits().hash(&mut hasher);
            self.kit.motion().hash(&mut hasher);
            self.colors_rev.hash(&mut hasher);
            self.tools.lines.hash(&mut hasher);
            self.hash_side_drag(&mut hasher);
            self.hash_rename_key(&mut hasher);
            Self::fold_heights_rev().hash(&mut hasher);
            match self.remote_host() {
                Some(host) => {
                    1u8.hash(&mut hasher);
                    host.hash(&mut hasher);
                    self.link_down().hash(&mut hasher);
                }
                None => 0u8.hash(&mut hasher),
            }
            let scroll = self.side.scroll.offset();
            f32::from(scroll.x).to_bits().hash(&mut hasher);
            f32::from(scroll.y).to_bits().hash(&mut hasher);
            self.side.wheel.get().hash(&mut hasher);
            self.side
                .scroll_laid
                .get()
                .map(f32::to_bits)
                .hash(&mut hasher);
            self.side
                .list_bounds
                .get()
                .map(|bounds| f32::from(bounds.size.height).to_bits())
                .hash(&mut hasher);
            self.side.focused_slot.hash(&mut hasher);
            focused_kbd.hash(&mut hasher);
            focused_contains.hash(&mut hasher);
            self.side.hovered_slot.hash(&mut hasher);
            self.side.interaction_rev.get().hash(&mut hasher);
            if let Some(pos) = self.side.pointer_in_key {
                1u8.hash(&mut hasher);
                f32::from(pos.x).to_bits().hash(&mut hasher);
                f32::from(pos.y).to_bits().hash(&mut hasher);
            } else {
                0u8.hash(&mut hasher);
            }
            if !badge_frozen && animate {
                self.side.badge_step.hash(&mut hasher);
            }
            hasher.finish()
        };

        self.side.cache_frames += 1;
        let view = self.side_view.clone();
        let moving = self.side.cache_moving || self.side.any_item_moving.get();
        let reused = self.side.cache_key == Some(key)
            && !moving
            && !window.is_refreshing()
            && !window.is_view_dirty(view.entity_id());
        self.side.cache_key = Some(key);
        // The planted `side-tabs-uncached` draws the rows in every frame, as before the cache; the check draws them
        // too, and a frame that would have reused them checks what it drew.
        let mut given = key;
        if moving {
            given ^= self.side.cache_frames.rotate_left(32);
        }
        if faults.is("side-tabs-uncached") || super::side_view::cache_check() {
            given ^= self.side.cache_frames.rotate_left(32);
            if reused && super::side_view::cache_check() {
                self.kit.record().slot_expect_same(super::side_view::SLOT);
            }
        }
        self.kit.slot_present(super::side_view::SLOT);
        let width = self.side_width();
        let mut style = gpui::StyleRefinement::default();
        style.size.width = Some(px(width).into());
        style.size.height = Some(gpui::relative(1.0).into());
        style.flex_shrink = Some(0.0);
        style.flex_grow = Some(0.0);
        div()
            .relative()
            .flex()
            .flex_none()
            .h_full()
            .child(self.kit.record().slot_marker(super::side_view::SLOT))
            .child({
                let bounds = std::rc::Rc::clone(&self.side.column_bounds);
                gpui::canvas(move |drawn, _, _| bounds.set(Some(drawn)), |_, (), _, _| {})
                    .absolute()
                    .size_full()
            })
            .child(gpui::AnyView::from(view).cached(style).cache_key(given))
            .into_any_element()
    }

    /// Legacy full `{:?}` cache key, retained only for the planted `side-key-every-frame` fault.
    fn side_key_legacy(
        &self,
        (sections, rows): &(Vec<Section>, Vec<Row>),
        window: &Window,
        cx: &App,
        hasher: &mut impl std::hash::Hasher,
    ) {
        use std::fmt::Write as _;
        let mut out = super::side_view::HashWriter(hasher);
        let misses_state = self.kit.record().faults().is("side-cache-key-misses-state");
        let _ = write!(out, "{sections:?}");
        for row in rows {
            if misses_state {
                let _ = write!(
                    out,
                    "{} {} {} {} {:?} {}",
                    row.tab, row.title, row.sub, row.mark, row.panes, row.changes
                );
            } else {
                let _ = write!(out, "{row:?}");
            }
            let _ = write!(
                out,
                "{} {:?} {:?} {:?}",
                self.tab_clients(row.tab),
                self.tab_started_from(row.tab),
                self.tab_grant(row.tab),
                self.session_marks_field(row.tab)
            );
        }
        let side = &self.side;
        let _ = write!(
            out,
            "|{} {:?} {} {:?} {} {} {} {} {:?} {:?}",
            side.folded,
            side.filter.seen(),
            side.ctrl_held,
            side.open,
            side.switcher.is_some(),
            side.most_rows,
            side.most_groups,
            side.most_panes,
            side.most_nodes,
            side.refocus,
        );
        let _ = write!(
            out,
            "|{:?} {:?} {} {} {} {} {:?}",
            self.workspace,
            self.renaming(),
            self.side_width(),
            window.is_window_active(),
            window.scale_factor(),
            self.kit.motion(),
            self.colors,
        );
        let _ = write!(
            out,
            "|{:?} {} {}",
            self.tools.lines,
            self.side_drag_key(),
            Self::fold_heights_key()
        );
        let pointer = window.mouse_position();
        let over = self
            .side
            .column_bounds
            .get()
            .is_some_and(|bounds| bounds.contains(&pointer));
        let _ = write!(
            out,
            "|{:?} {:?} {}",
            over.then_some(pointer),
            window.focused(cx),
            window.last_input_was_keyboard()
        );
        let _ = write!(
            out,
            "|{} {:?} {:?} {:?}",
            self.rename_cache_key(),
            self.side.scroll.offset(),
            self.side.wheel.get(),
            self.side.scroll_laid.get()
        );
    }

    /// Returns the persistent [`SectionCache`] entry for `id`, creating its views once.
    fn ensure_side_section(&mut self, id: SectionId, cx: &mut Context<Self>) -> SectionState {
        let entry = self.side.sections.entry(id).or_insert_with(|| {
            let main = cx.weak_entity();
            let view = cx.new(|_| SideSectionView {
                main: main.clone(),
                id,
            });
            let lines_view = cx.new(|_| SideLinesView { main, id });
            SectionCache {
                view,
                lines_view,
                section_rev: Rc::new(Cell::new(0)),
                any_item_moving: Rc::new(Cell::new(false)),
                last_key: None,
                lines_last_key: None,
                fast_sig: None,
                fast_items: Vec::new(),
                fast_counts: (0, 0, 0, 0),
                fast_head_key: None,
                pending: None,
                pending_lines: None,
            }
        });
        (
            Rc::clone(&entry.section_rev),
            Rc::clone(&entry.any_item_moving),
        )
    }

    /// Returns the persistent [`ItemCache`] entry for `id`, creating its [`SideItemView`] once.
    fn ensure_side_item(
        &mut self,
        id: ItemId,
        parent_slot: crate::controls::SlotKey,
        section_state: Option<SectionState>,
        cx: &mut Context<Self>,
    ) -> (tree_lines::Slot, tree_lines::Slot, u64) {
        let (section_rev, section_moving) = match section_state {
            Some((rev, moving)) => (Some(rev), Some(moving)),
            None => (None, None),
        };
        let entry = self.side.items.entry(id).or_insert_with(|| {
            let main = cx.weak_entity();
            let view = cx.new(|_| SideItemView { main, id });
            ItemCache {
                view,
                row_slot: tree_lines::Slot::default(),
                anchor_slot: tree_lines::Slot::default(),
                item_rev: Rc::new(Cell::new(0)),
                moving: Rc::new(Cell::new(false)),
                parent_slot: parent_slot.clone(),
                section_rev: section_rev.clone(),
                section_moving: section_moving.clone(),
                last_key: None,
                pending: None,
            }
        });
        entry.parent_slot = parent_slot;
        entry.section_rev = section_rev;
        entry.section_moving = section_moving;
        (
            entry.row_slot.clone(),
            entry.anchor_slot.clone(),
            entry.item_rev.get(),
        )
    }

    /// Wraps one cached section (`id`) as a gpui cached view with its own cache key and control-record child marker.
    fn cached_side_section(
        &mut self,
        id: SectionId,
        section_key: u64,
        (width, height): (f32, f32),
        pending: PendingSection,
        window: &Window,
    ) -> AnyElement {
        let faults = self.kit.record().faults();
        let cache_frames = self.side.cache_frames;
        let check = super::side_view::cache_check();
        let slot_name = id.slot_name();
        let sec = self
            .side
            .sections
            .get_mut(&id)
            .expect("ensure_side_section called first");
        let sec_moving = sec.any_item_moving.get();
        let reused = sec.last_key == Some(section_key)
            && !sec_moving
            && !window.is_refreshing()
            && !window.is_view_dirty(sec.view.entity_id());
        sec.last_key = Some(section_key);
        sec.pending = Some(pending);
        let view = sec.view.clone();
        let mut given = section_key;
        if sec_moving || faults.is("side-tabs-uncached") || check {
            given ^= cache_frames.rotate_left(32);
        }
        if reused && check {
            self.kit.record().slot_expect_same(slot_name.clone());
        }
        let style = item_style(width, height);
        let cached = gpui::AnyView::from(view).cached(style).cache_key(given);
        if self.kit.record().enabled() {
            let marker = self
                .kit
                .record()
                .child_slot_marker(super::side_view::SLOT, slot_name);
            div()
                .relative()
                .flex_none()
                .w(px(width))
                .h(px(height))
                .child(marker)
                .child(cached)
                .into_any_element()
        } else {
            cached.into_any_element()
        }
    }

    /// Wraps one cached tree-lines layer (`id`) inside section `parent_slot`.
    fn cached_side_lines(
        &mut self,
        parent_slot: crate::controls::SlotKey,
        id: SectionId,
        lines_key: u64,
        (width, height): (f32, f32),
        pending: PendingLines,
        window: &Window,
    ) -> AnyElement {
        let faults = self.kit.record().faults();
        let cache_frames = self.side.cache_frames;
        let check = super::side_view::cache_check();
        let slot_name = id.lines_slot_name();
        let sec = self
            .side
            .sections
            .get_mut(&id)
            .expect("ensure_side_section called first");
        let reused = sec.lines_last_key == Some(lines_key)
            && !window.is_refreshing()
            && !window.is_view_dirty(sec.lines_view.entity_id());
        sec.lines_last_key = Some(lines_key);
        sec.pending_lines = Some(pending);
        let view = sec.lines_view.clone();
        let mut given = lines_key;
        if faults.is("side-tabs-uncached") || check {
            given ^= cache_frames.rotate_left(32);
        }
        if reused && check {
            self.kit.record().slot_expect_same(slot_name.clone());
        }
        let mut style = gpui::StyleRefinement::default();
        style.size.width = Some(px(width).into());
        style.size.height = Some(px(height).into());
        let cached = gpui::AnyView::from(view).cached(style).cache_key(given);
        if self.kit.record().enabled() {
            let marker = self.kit.record().child_slot_marker(parent_slot, slot_name);
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(marker)
                .child(cached)
                .into_any_element()
        } else {
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(cached)
                .into_any_element()
        }
    }

    /// Wraps one cached item (`id`) as a gpui cached view with its own cache key and control-record child marker.
    fn cached_side_item(
        &mut self,
        parent_slot: crate::controls::SlotKey,
        id: ItemId,
        item_key: u64,
        (width, height): (f32, f32),
        pending: PendingItem,
        window: &Window,
    ) -> AnyElement {
        let faults = self.kit.record().faults();
        let cache_frames = self.side.cache_frames;
        let check = super::side_view::cache_check();
        let slot_name = id.slot_name();
        let item = self
            .side
            .items
            .get_mut(&id)
            .expect("ensure_side_item called first");
        let item_moving = item.moving.get();
        let reused = item.last_key == Some(item_key)
            && !item_moving
            && !window.is_refreshing()
            && !window.is_view_dirty(item.view.entity_id());
        item.last_key = Some(item_key);
        item.pending = Some(pending);
        let view = item.view.clone();
        let mut given = item_key;
        if item_moving || faults.is("side-tabs-uncached") || check {
            given ^= cache_frames.rotate_left(32);
        }
        if reused && check {
            self.kit.record().slot_expect_same(slot_name.clone());
        }
        let style = item_style(width, height);
        let cached = gpui::AnyView::from(view).cached(style).cache_key(given);
        if self.kit.record().enabled() {
            let marker = self.kit.record().child_slot_marker(parent_slot, slot_name);
            div()
                .relative()
                .flex_none()
                .w(px(width))
                .h(px(height))
                .child(marker)
                .child(cached)
                .into_any_element()
        } else {
            cached.into_any_element()
        }
    }

    /// Renders one cached project section (`id`) when its section view misses cache (side_view.rs).
    pub(super) fn side_section_drawn(
        &mut self,
        id: SectionId,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((pending, section_moving)) = self
            .side
            .sections
            .get(&id)
            .and_then(|sec| Some((sec.pending.clone()?, Rc::clone(&sec.any_item_moving))))
        else {
            return gpui::Empty.into_any_element();
        };
        section_moving.set(false);
        let sec_slot = id.slot_name();
        let record = self.kit.record().clone();
        record.child_slot_begin(super::side_view::SLOT, sec_slot.clone());

        let mut sec_child_slots: Vec<crate::controls::SlotKey> =
            Vec::with_capacity(pending.rows.len() + usize::from(pending.head.is_some()));
        let mut col = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_2));

        if let Some((head_id, head_key, head_size, head_pending)) = pending.head {
            sec_child_slots.push(head_id.slot_name());
            col = col.child(self.cached_side_item(
                sec_slot.clone(),
                head_id,
                head_key,
                head_size,
                head_pending,
                window,
            ));
        }

        if !pending.rows.is_empty() {
            let mut section_rows = Vec::with_capacity(pending.rows.len());
            for (item_id, item_key, item_size, item_pending) in pending.rows {
                sec_child_slots.push(item_id.slot_name());
                section_rows.push(self.cached_side_item(
                    sec_slot.clone(),
                    item_id,
                    item_key,
                    item_size,
                    item_pending,
                    window,
                ));
            }
            match (pending.fold_key, pending.fold) {
                (Some(key), Some(fold)) => {
                    col = col.child(super::fades::fold_rows(
                        key,
                        fold,
                        section_rows,
                        t::SPACE_2,
                        pending.stretched,
                    ));
                }
                _ => col = col.children(section_rows),
            }
        }

        if let Some((lines_key, pending_lines)) = pending.lines {
            col = col.child(self.cached_side_lines(
                sec_slot.clone(),
                id,
                lines_key,
                (pending.inner, pending.height),
                pending_lines,
                window,
            ));
        }

        self.kit
            .set_slot_children(sec_slot.clone(), sec_child_slots);
        record.child_slot_build_end(super::side_view::SLOT, sec_slot.clone());
        // The wrapper gives the build its view's size, recorded or not: without it the content sets the height.
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(record.child_slot_paint_edge(super::side_view::SLOT, sec_slot.clone(), true))
            .child(col)
            .child(record.child_slot_paint_edge(super::side_view::SLOT, sec_slot, false))
            .into_any_element()
    }

    /// Renders one cached tree-lines layer (`id`) when its lines view misses cache (side_view.rs).
    pub(super) fn side_lines_drawn(
        &mut self,
        id: SectionId,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(pending) = self
            .side
            .sections
            .get(&id)
            .and_then(|sec| sec.pending_lines.clone())
        else {
            return gpui::Empty.into_any_element();
        };
        let sec_slot = id.slot_name();
        let lines_slot = id.lines_slot_name();
        let record = self.kit.record().clone();
        record.child_slot_begin(sec_slot.clone(), lines_slot.clone());
        let nodes: Vec<tree_lines::Node> = pending
            .nodes
            .into_iter()
            .map(|node| tree_lines::Node {
                parent: node.parent,
                level: node.level,
                branch: node.branch,
                row: node.row,
                anchor: node.anchor,
                fields: node.fields,
            })
            .collect();
        let el = tree_lines::lines(tree_lines::Lines {
            nodes,
            style: pending.style,
            current: pending.current,
            current_hidden: pending.current_hidden,
            colours: pending.colours,
            landmark: NODES,
            index_offset: pending.index_offset,
            record: record.clone(),
            faults: pending.faults,
        });
        record.child_slot_build_end(sec_slot.clone(), lines_slot.clone());
        // The wrapper gives the build its view's size, recorded or not: without it the content sets the height.
        div()
            .size_full()
            .child(record.child_slot_paint_edge(sec_slot.clone(), lines_slot.clone(), true))
            .child(el)
            .child(record.child_slot_paint_edge(sec_slot, lines_slot, false))
            .into_any_element()
    }

    /// Renders one cached item (`id`) when its per-item view misses cache (side_view.rs).
    pub(super) fn side_item_drawn(
        &mut self,
        id: ItemId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((
            pending,
            row_slot,
            anchor_slot,
            item_rev,
            moving,
            parent_slot,
            section_rev,
            section_moving,
        )) = self.side.items.get(&id).and_then(|item| {
            Some((
                item.pending.clone()?,
                item.row_slot.clone(),
                item.anchor_slot.clone(),
                Rc::clone(&item.item_rev),
                Rc::clone(&item.moving),
                item.parent_slot.clone(),
                item.section_rev.clone(),
                item.section_moving.clone(),
            ))
        })
        else {
            return gpui::Empty.into_any_element();
        };
        let slot_name = id.slot_name();
        let record = self.kit.record().clone();
        record.child_slot_begin(parent_slot.clone(), slot_name.clone());
        let parent_rev = Rc::clone(&self.side.interaction_rev);
        let main_weak = cx.weak_entity();
        let on_change: Rc<dyn Fn(&mut App)> = Rc::new(move |cx: &mut App| {
            item_rev.set(item_rev.get().wrapping_add(1));
            if let Some(sec_rev) = &section_rev {
                sec_rev.set(sec_rev.get().wrapping_add(1));
            }
            parent_rev.set(parent_rev.get().wrapping_add(1));
            let _ = main_weak.update(cx, |_, cx| cx.notify());
        });
        self.kit
            .slot_begin_with_notify(slot_name.clone(), on_change);
        let moves = crate::motion::moves();
        let element = match pending {
            PendingItem::Head { inner } => div()
                .relative()
                .w_full()
                .h_full()
                .child(self.side_head(inner, window, cx))
                .child(tree_lines::measure(row_slot))
                .into_any_element(),
            PendingItem::Group {
                section_index,
                shown_index,
                turn,
                filtering,
                group_index,
                inner,
            } => {
                let data = self.side.cached_data.as_ref().expect("cached_data present");
                let section = &data.sections[section_index];
                let shown = &data.plan[shown_index];
                self.side_group_head(
                    section,
                    (shown, turn),
                    filtering,
                    group_index,
                    (row_slot, anchor_slot),
                    inner,
                    window,
                    cx,
                )
            }
            PendingItem::Tab {
                tab,
                place,
                inner,
                animate,
                number,
                squash,
            } => {
                ROW_SQUASH.with(|s| s.set(squash));
                let data = self.side.cached_data.as_ref().expect("cached_data present");
                let row = &data.rows[tab];
                let el = self.side_row(
                    row,
                    place,
                    inner,
                    animate,
                    ((row_slot, anchor_slot), number),
                    window,
                    cx,
                );
                ROW_SQUASH.with(|s| s.set(1.0));
                el
            }
            PendingItem::Pane {
                tab,
                pane_index,
                focused,
                place,
                inner,
            } => {
                let data = self.side.cached_data.as_ref().expect("cached_data present");
                let (pane, title) = &data.rows[tab].panes[pane_index];
                self.side_pane_row(
                    tab,
                    (pane, title),
                    focused,
                    place,
                    inner,
                    (row_slot, anchor_slot),
                    cx,
                    window,
                )
            }
        };
        let moved = crate::motion::moves() != moves;
        moving.set(moved);
        if moved {
            if let Some(sec_moving) = &section_moving {
                sec_moving.set(true);
            }
            self.side.any_item_moving.set(true);
            // `motion::keep_moving` notifies the current view (`SideItemView`), not `MainWindow`.
            // Schedule a next-frame notify on `MainWindow` so hover fades advance through `SideView`.
            if !crate::motion::test_clock() {
                let main_next = cx.weak_entity();
                window.on_next_frame(move |_, cx| {
                    let _ = main_next.update(cx, |_, cx| cx.notify());
                });
            }
        }
        self.kit.slot_end();
        record.child_slot_build_end(parent_slot.clone(), slot_name.clone());
        // The wrapper gives the build its view's size, recorded or not: without it the content sets the height.
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(record.child_slot_paint_edge(parent_slot.clone(), slot_name.clone(), true))
            .child(element)
            .child(record.child_slot_paint_edge(parent_slot, slot_name, false))
            .into_any_element()
    }

    /// The side column shell as the outer side view builds it (side_view.rs): builds lightweight cached section views
    /// for visible project sections (and exact-height spacers for off-screen sections) so only changed sections and
    /// items rebuild.
    pub(super) fn side_column_drawn(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let record = self.kit.record().clone();
        let slot = super::side_view::SLOT;
        record.slot_begin(slot);
        self.side.any_item_moving.set(false);
        let moves = crate::motion::moves();
        let (column, animate) = self.side_column(window, cx);
        self.side.cache_moving = crate::motion::moves() != moves;
        record.slot_end(slot);
        // Under the planted `badge-frozen` fault, scheduling runs only on outer cache miss (reproducing the freeze).
        if record.faults().is("badge-frozen") {
            self.side_schedule(animate, window, cx);
        }
        // The wrapper gives the build its view's size, recorded or not: without it the content sets the height.
        div()
            .size_full()
            .flex()
            .child(record.slot_paint_edge(slot, true))
            .child(column)
            .child(record.slot_paint_edge(slot, false))
            .into_any_element()
    }

    pub(super) fn side_column(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, bool) {
        if self.side.cached_data.is_none() {
            let sig = self.side_data_sig(cx);
            self.refresh_side_data(sig, cx);
        }
        let faults = self.kit.record().faults();
        let misses_state = faults.is("side-cache-key-misses-state");
        let shared_row_key = faults.is("side-row-key-shared");
        let badge_frozen = faults.is("badge-frozen");
        let filtering = !self.side.filter.is_empty();
        let folded = self.side_folded();
        let grouped = self.grouped();
        let tree = grouped && !folded;
        let width = self.side_width();
        let pad_x = if folded {
            t::SPACE_6
        } else {
            t::SIDE_COLUMN_PADDING
        };
        let inner = width - 2.0 * pad_x;
        let scale = window.scale_factor();
        let animate = self.side.badge_animate;
        let badge_step = self.side.badge_step;
        let numbers_shown = self.side.ctrl_held && window.is_window_active() && !folded;
        let shown_tab = self.workspace.active;
        let cards = grouped && !folded && self.tools.lines.side_tabs == LineStyle::Cards;
        let active_project = if cards {
            self.tab_project(shown_tab)
        } else {
            None
        };
        let hovered_slot = self.side.hovered_slot;
        let focused_slot = self.side.focused_slot;
        let focused_kbd = focused_slot.is_some() && window.last_input_was_keyboard();
        let pointer_in_key = self.side.pointer_in_key;
        let host_line = self.host_line();
        let has_host_line = host_line.is_some();
        let renaming_tab = self.renaming();
        let menu_tab = self.menu_tab();
        let (dragged_tab, dragged_project) = self.side_drag_pinned();

        let record = self.kit.record().clone();
        let recording = record.enabled();
        let plan_len = self.side.cached_data.as_ref().unwrap().plan.len();
        let fold_looks: Vec<(Option<String>, Option<super::fades::FoldLook>)> = (0..plan_len)
            .map(|shown_index| {
                let data = self.side.cached_data.as_ref().unwrap();
                let shown = &data.plan[shown_index];
                let fold_key = shown
                    .section
                    .filter(|_| !folded && shown.head)
                    .map(|place| format!("side-tab-group:{}", data.sections[place].label));
                let fold = fold_key
                    .as_ref()
                    .map(|key| self.fold_motion(key, shown.open, true, window));
                (fold_key, fold)
            })
            .collect();

        // Precompute exact per-section geometry and the light all-rows navigation index (including culled sections).
        struct SectionGeom {
            section_index: Option<usize>,
            shown_open: bool,
            shown_matched: usize,
            drawn_tabs: Vec<usize>,
            hidden_tabs: Vec<usize>,
            moving: bool,
            stretched: bool,
            squash: f32,
            has_head: bool,
            total_rows: usize,
            sec_pane_total: u32,
            tab_heights: Vec<(f32, usize)>,
            section_h: f32,
            y_start: f32,
            y_end: f32,
        }
        let mut section_geoms: Vec<SectionGeom> = Vec::with_capacity(plan_len);
        let mut nav_rows: Vec<NavEntry> = Vec::with_capacity(plan_len * 2);
        let mut nav_panes: Vec<NavEntry> = Vec::new();
        let mut nav_all: Vec<NavEntry> = Vec::with_capacity(plan_len * 2);
        let mut y_cursor = 0.0_f32;
        let mut nav_group_idx = 0_u32;
        let mut nav_pane_idx = 0_u32;
        for shown_index in 0..plan_len {
            let (fold_key, fold) = &fold_looks[shown_index];
            let fold = *fold;
            let moving = fold.is_some_and(|fold| fold.moving);
            let (section_index, shown_head, shown_open, shown_matched, drawn_tabs, hidden_tabs) = {
                let data = self.side.cached_data.as_ref().unwrap();
                let shown = &data.plan[shown_index];
                let drawn_tabs: Vec<usize> = if moving {
                    let mut all: Vec<usize> =
                        shown.drawn.iter().chain(&shown.hidden).copied().collect();
                    all.sort_unstable();
                    all.dedup();
                    all
                } else {
                    shown.drawn.clone()
                };
                (
                    shown.section,
                    shown.head,
                    shown.open,
                    shown.matched,
                    drawn_tabs,
                    shown.hidden.clone(),
                )
            };
            let stretched = moving && faults.is("fold-stretches");
            let squash = if stretched {
                fold.map_or(1.0, |fold| fold.share)
            } else {
                1.0
            };
            let has_head = section_index.is_some() && !folded && shown_head;
            let mut total_rows = 0usize;
            let mut rows_sum_h = 0.0f32;
            let mut sec_pane_total = 0u32;
            let mut tab_heights: Vec<(f32, usize)> = Vec::with_capacity(drawn_tabs.len());
            for &tab in &drawn_tabs {
                let card = cards && self.tab_project(tab) == active_project;
                let one_line = cards && !card;
                let row_h = squash
                    * if card {
                        t::SIDE_CARD_HEIGHT
                    } else if one_line {
                        t::SIDE_LINE_ROW_HEIGHT
                    } else {
                        t::SIDE_TAB_ROW_HEIGHT
                    };
                let box_h = if card {
                    row_h + 2.0 * t::BORDER_WIDTH
                } else {
                    row_h
                };
                let panes_len = self.side.cached_data.as_ref().unwrap().rows[tab]
                    .panes
                    .len();
                total_rows += 1 + panes_len;
                rows_sum_h += box_h + panes_len as f32 * t::SIDE_PANE_ROW_HEIGHT;
                sec_pane_total += panes_len as u32;
                tab_heights.push((box_h, panes_len));
            }
            let rows_full_h = if total_rows > 0 {
                rows_sum_h + t::SPACE_2 * (total_rows - 1) as f32
            } else {
                0.0
            };
            let rows_h = if total_rows > 0 && moving && !stretched && fold_key.is_some() {
                fold.map_or(rows_full_h, |fold| fold.share * fold.full)
            } else {
                rows_full_h
            };
            let section_h = match (has_head, total_rows > 0) {
                (true, true) => t::SIDE_TREE_HEAD_HEIGHT + t::SPACE_2 + rows_h,
                (true, false) => t::SIDE_TREE_HEAD_HEIGHT,
                (false, true) => rows_h,
                (false, false) => 0.0,
            };
            let (y_start, y_end) = if section_h > 0.0 {
                let ys = y_cursor;
                let ye = ys + section_h;
                y_cursor = ye + t::SPACE_2;
                let mut row_y = ys;
                if has_head {
                    let key = section_index.and_then(|idx| {
                        self.side.cached_data.as_ref().unwrap().sections[idx]
                            .key
                            .clone()
                    });
                    let entry = NavEntry {
                        target: NavTarget::Head { key },
                        control_id: FIRST_HEAD_ID + nav_group_idx,
                        item_id: ItemId::Group(nav_group_idx),
                        y: row_y,
                        height: t::SIDE_TREE_HEAD_HEIGHT,
                    };
                    nav_rows.push(entry.clone());
                    nav_all.push(entry);
                    nav_group_idx += 1;
                    row_y += t::SIDE_TREE_HEAD_HEIGHT + t::SPACE_2;
                }
                for (tab_idx, &tab) in drawn_tabs.iter().enumerate() {
                    let (box_h, panes_len) = tab_heights[tab_idx];
                    let entry = NavEntry {
                        target: NavTarget::Tab { tab },
                        control_id: FIRST_ROW_ID + tab as u32,
                        item_id: ItemId::Tab(tab),
                        y: row_y,
                        height: box_h,
                    };
                    nav_rows.push(entry.clone());
                    nav_all.push(entry);
                    row_y += box_h + t::SPACE_2;
                    for pane_index in 0..panes_len {
                        let p_entry = NavEntry {
                            target: NavTarget::Pane { tab, pane_index },
                            control_id: FIRST_PANE_ID + nav_pane_idx,
                            item_id: ItemId::Pane(nav_pane_idx),
                            y: row_y,
                            height: t::SIDE_PANE_ROW_HEIGHT,
                        };
                        nav_panes.push(p_entry.clone());
                        nav_all.push(p_entry);
                        nav_pane_idx += 1;
                        row_y += t::SIDE_PANE_ROW_HEIGHT + t::SPACE_2;
                    }
                }
                (ys, ye)
            } else {
                (y_cursor, y_cursor)
            };
            section_geoms.push(SectionGeom {
                section_index,
                shown_open,
                shown_matched,
                drawn_tabs,
                hidden_tabs,
                moving,
                stretched,
                squash,
                has_head,
                total_rows,
                sec_pane_total,
                tab_heights,
                section_h,
                y_start,
                y_end,
            });
        }
        self.side.nav_rows = nav_rows;
        self.side.nav_panes = nav_panes;
        self.side.nav_all = nav_all;
        self.side.nav_content_height = (y_cursor - t::SPACE_2).max(0.0);

        let refocus = self.side.refocus.take();
        if self.side.list_bounds.get().is_some() {
            if self.side.scroll_to_active {
                self.side.scroll_to_active = false;
                self.scroll_side_to_tab(shown_tab, window);
            }
            if let Some(refocus_target) = &refocus {
                let target_entry = match refocus_target {
                    super::side_drag::Refocus::Tab(t) => self
                        .side
                        .nav_rows
                        .iter()
                        .find(|entry| entry.target == NavTarget::Tab { tab: *t })
                        .cloned(),
                    super::side_drag::Refocus::Head(k) => self
                        .side
                        .nav_rows
                        .iter()
                        .find(|entry| entry.target == NavTarget::Head { key: k.clone() })
                        .cloned(),
                };
                if let Some(entry) = target_entry {
                    self.scroll_side_to_show(entry.y, entry.height, window);
                }
            }
        }

        let mut list = div()
            .id("side-tabs-list")
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(t::SPACE_2))
            // One focus ring's width of room inside the clip, so a focused row's ring is drawn whole.
            .m(px(-t::FOCUS_RING_WIDTH))
            .p(px(t::FOCUS_RING_WIDTH))
            .overflow_y_scroll()
            .track_scroll(&self.side.scroll);
        list = self.side_list_glide(list, window);

        // Compute layout_sig after side_list_glide updated scroll.offset(); bump layout_gen only when positions move.
        let layout_sig = {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            let scroll = self.side.scroll.offset();
            f32::from(scroll.x).to_bits().hash(&mut hasher);
            f32::from(scroll.y).to_bits().hash(&mut hasher);
            width.to_bits().hash(&mut hasher);
            scale.to_bits().hash(&mut hasher);
            folded.hash(&mut hasher);
            grouped.hash(&mut hasher);
            cards.hash(&mut hasher);
            active_project.hash(&mut hasher);
            has_host_line.hash(&mut hasher);
            Self::fold_heights_rev().hash(&mut hasher);
            let data = self.side.cached_data.as_ref().unwrap();
            for (shown_index, shown) in data.plan.iter().enumerate() {
                shown
                    .section
                    .map(|p| &data.sections[p].key)
                    .hash(&mut hasher);
                shown.head.hash(&mut hasher);
                shown.open.hash(&mut hasher);
                let moving = fold_looks[shown_index].1.is_some_and(|f| f.moving);
                moving.hash(&mut hasher);
                if moving {
                    fold_looks[shown_index]
                        .1
                        .map(|f| (f.share.to_bits(), f.full.to_bits()))
                        .hash(&mut hasher);
                }
                shown.drawn.hash(&mut hasher);
                for &tab in &shown.drawn {
                    data.rows[tab].panes.len().hash(&mut hasher);
                }
            }
            hasher.finish()
        };
        if self.side.layout_sig != Some(layout_sig) {
            self.side.layout_sig = Some(layout_sig);
            self.side.layout_gen = self.side.layout_gen.wrapping_add(1);
            self.side_places.clear();
        }
        let layout_gen = self.side.layout_gen;
        let shared_rows_hash = self.side.cached_data.as_ref().unwrap().shared_rows_hash;
        let has_editors = self.has_editors();

        // The lines style drawn for every visible section.
        let looks = self.tools.lines;
        let lines_style = match looks.side_tabs {
            _ if !tree => LineStyle::Off,
            LineStyle::Cards if faults.cards_draw_lines() => LineStyle::Graph,
            LineStyle::Off if faults.off_draws_lines() => LineStyle::Graph,
            other => other,
        };
        let draw_tree_nodes =
            tree && (looks.side_tabs != LineStyle::Cards || faults.cards_draw_lines());
        let line_faults = tree_lines::Faults {
            colour_off_by_level: faults.lines_wrong_level_colour(),
            full_opacity: faults.lines_full_opacity(),
            guide_whole_pixel: faults.guide_off_half_pixel(),
            turn_radius_4: faults.turn_radius_4(),
            ..tree_lines::Faults::default()
        };
        let line_faults_bits: u8 = u8::from(line_faults.colour_off_by_level)
            | (u8::from(line_faults.full_opacity) << 1)
            | (u8::from(line_faults.guide_whole_pixel) << 2)
            | (u8::from(line_faults.turn_radius_4) << 3)
            | (u8::from(faults.trace_route_missing()) << 4);

        // What the list holds, for the drags and keys that move tabs.
        self.side.laid = {
            let data = self.side.cached_data.as_ref().unwrap();
            data.plan
                .iter()
                .map(|shown| super::side_drag::Laid {
                    key: shown
                        .section
                        .map(|place| data.sections[place].key.clone())
                        .unwrap_or_default(),
                    head: shown.head,
                    open: shown.open,
                    tabs: shown.drawn.clone(),
                })
                .collect()
        };
        self.side.head_keys.clear();

        let mut active_items: Vec<ItemId> = Vec::with_capacity(64);
        let mut top_child_slots: Vec<crate::controls::SlotKey> = Vec::with_capacity(plan_len + 1);

        // Cached side_head (ItemId::Head).
        let (_, _, head_rev) = self.ensure_side_item(
            ItemId::Head,
            std::borrow::Cow::Borrowed(super::side_view::SLOT),
            None,
            cx,
        );
        let head_key = {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            folded.hash(&mut hasher);
            grouped.hash(&mut hasher);
            self.side.filter.seen().hash(&mut hasher);
            self.side.field.is_focused(window).hash(&mut hasher);
            inner.to_bits().hash(&mut hasher);
            scale.to_bits().hash(&mut hasher);
            self.colors_rev.hash(&mut hasher);
            layout_gen.hash(&mut hasher);
            (hovered_slot == Some(ItemId::Head)).hash(&mut hasher);
            let is_focused = focused_slot == Some(ItemId::Head);
            is_focused.hash(&mut hasher);
            (is_focused && focused_kbd).hash(&mut hasher);
            head_rev.hash(&mut hasher);
            if shared_row_key {
                shared_rows_hash.hash(&mut hasher);
            }
            if let Some(pos) = pointer_in_key {
                f32::from(pos.x).to_bits().hash(&mut hasher);
                f32::from(pos.y).to_bits().hash(&mut hasher);
            }
            hasher.finish()
        };
        let head_el = self.cached_side_item(
            std::borrow::Cow::Borrowed(super::side_view::SLOT),
            ItemId::Head,
            head_key,
            (inner, t::SIDE_FILTER_HEIGHT),
            PendingItem::Head { inner },
            window,
        );
        active_items.push(ItemId::Head);
        top_child_slots.push(ItemId::Head.slot_name());

        const CULL_OVERSCAN: f32 = 4.0;
        let scroll_y = (-f32::from(self.side.scroll.offset().y)).max(0.0);
        let viewport_h = self
            .side
            .list_bounds
            .get()
            .map(|bounds| f32::from(bounds.size.height));
        let disable_cull = faults.is("side-tabs-uncached")
            || faults.is("side-row-key-shared")
            || faults.is("side-pointer-in-key");

        let (mut row_count, mut group_count, mut pane_count, mut node_count) =
            (0_u32, 0_u32, 0_u32, 0_u32);
        let mut numbered = BTreeSet::new();
        let mut has_culled = false;

        for (shown_index, geom) in section_geoms.into_iter().enumerate() {
            let (fold_key, fold) = &fold_looks[shown_index];
            let fold = *fold;
            let SectionGeom {
                section_index,
                shown_open,
                shown_matched,
                drawn_tabs,
                hidden_tabs,
                moving,
                stretched,
                squash,
                has_head,
                total_rows,
                sec_pane_total,
                tab_heights,
                section_h,
                y_start,
                y_end,
            } = geom;

            let sec_id = SectionId(shown_index);
            if section_h == 0.0 {
                if let Some(sec) = self.side.sections.get_mut(&sec_id) {
                    sec.last_key = None;
                    sec.lines_last_key = None;
                }
                for tab in hidden_tabs
                    .into_iter()
                    .filter(|tab| !drawn_tabs.contains(tab))
                {
                    if recording {
                        record.landmark_absent("side-tab-row", row_count);
                        let mut fields = {
                            let data = self.side.cached_data.as_ref().unwrap();
                            row_fields(&data.rows[tab])
                        };
                        fields.insert("clients".into(), json!(self.tab_clients(tab)));
                        fields.insert("started_from".into(), json!(self.tab_started_from(tab)));
                        fields.insert("grant".into(), json!(self.tab_grant(tab)));
                        fields.insert("marks".into(), self.session_marks_field(tab));
                        record.set_landmark_fields("side-tab-row", row_count, fields);
                    }
                    row_count += 1;
                }
                continue;
            }

            let sec_key_opt = section_index.map(|idx| {
                self.side.cached_data.as_ref().unwrap().sections[idx]
                    .key
                    .clone()
            });
            let slot_in_section = |slot: Option<ItemId>| match slot {
                Some(ItemId::Group(g)) => has_head && g == group_count,
                Some(ItemId::Tab(t)) => drawn_tabs.contains(&t),
                Some(ItemId::Pane(p)) => p >= pane_count && p < pane_count + sec_pane_total,
                _ => false,
            };
            let has_refocus = match &refocus {
                Some(super::side_drag::Refocus::Head(k)) => {
                    has_head && sec_key_opt.as_ref() == Some(k)
                }
                Some(super::side_drag::Refocus::Tab(t)) => drawn_tabs.contains(t),
                None => false,
            };
            let has_renaming = renaming_tab.is_some_and(|t| drawn_tabs.contains(&t));
            let has_menu = menu_tab.is_some_and(|t| drawn_tabs.contains(&t));
            let has_dragged = dragged_tab.is_some_and(|t| drawn_tabs.contains(&t))
                || (has_head
                    && dragged_project
                        .as_ref()
                        .is_some_and(|k| sec_key_opt.as_ref() == Some(k)));
            let in_viewport = viewport_h.is_none_or(|vh| {
                y_end > scroll_y - CULL_OVERSCAN && y_start < scroll_y + vh + CULL_OVERSCAN
            });
            let visible = disable_cull
                || moving
                || in_viewport
                || slot_in_section(hovered_slot)
                || slot_in_section(focused_slot)
                || has_refocus
                || has_renaming
                || has_menu
                || has_dragged;

            if !visible {
                has_culled = true;
                if let Some(sec) = self.side.sections.get_mut(&sec_id) {
                    sec.last_key = None;
                    sec.lines_last_key = None;
                }
                let mut culled_records: Vec<CulledItemRecord> = if recording {
                    Vec::with_capacity(total_rows + usize::from(has_head))
                } else {
                    Vec::new()
                };
                let mut rel_y = 0.0_f32;
                if has_head {
                    if let Some(key) = &sec_key_opt {
                        self.side.head_keys.push(key.clone());
                    }
                    if let Some(item) = self.side.items.get_mut(&ItemId::Group(group_count)) {
                        item.last_key = None;
                    }
                    if recording && let Some(sec_idx) = section_index {
                        let (sec_key, sec_label, sec_tabs_len, sec_needs_you) = {
                            let data = self.side.cached_data.as_ref().unwrap();
                            let section = &data.sections[sec_idx];
                            (
                                section.key.clone(),
                                section.label.clone(),
                                section.tabs.len(),
                                section.needs_you,
                            )
                        };
                        let sec_folded = !shown_open;
                        let needs_you = if sec_folded && faults.folded_hides_needs() {
                            0
                        } else {
                            sec_needs_you
                        };
                        let count = if sec_folded && needs_you > 0 {
                            needs_you_words(needs_you, faults.count_needs_singular())
                        } else if filtering {
                            format!("{shown_matched} of {sec_tabs_len}")
                        } else {
                            sec_tabs_len.to_string()
                        };
                        let mut fields = Map::new();
                        fields.insert("project".into(), json!(sec_label));
                        fields.insert("folded".into(), json!(sec_folded));
                        fields.insert(
                            "own".into(),
                            json!(sec_key.as_deref().is_some_and(|key| own_places::group_name(key).is_some())),
                        );
                        fields.insert("terminals".into(), json!(sec_tabs_len));
                        fields.insert("editors".into(), json!(self.project_editors(&sec_key, cx)));
                        fields.insert("needs_you".into(), json!(needs_you));
                        fields.insert("count".into(), json!(count));
                        fields.insert(
                            "moving".into(),
                            json!(self.side_is_moving(&super::side_drag::Moving::Project(
                                sec_key.clone()
                            ))),
                        );
                        let branch = sec_key
                            .as_deref()
                            .filter(|key| key.is_absolute())
                            .and_then(pane_input::git_branch)
                            .map(|branch| escape(&branch));
                        fields.insert("branch".into(), json!(branch));
                        let tree_node = draw_tree_nodes.then(|| {
                            let mut nf = Map::new();
                            nf.insert("id".into(), json!(format!("p:{sec_label}")));
                            nf.insert("kind".into(), json!("project"));
                            nf.insert("project".into(), json!(sec_label));
                            (node_count, nf)
                        });
                        culled_records.push(CulledItemRecord {
                            rel_y,
                            height: t::SIDE_TREE_HEAD_HEIGHT,
                            control: crate::control_record::ControlSpec {
                                screen: SCREEN,
                                id: FIRST_HEAD_ID + group_count,
                                kind: Kind::ListRow.name(),
                                label: sec_label.clone(),
                                enabled: true,
                                group: Some(ROWS.name),
                                axis: Some("vertical"),
                                checked: None,
                                primary: false,
                                focus: None,
                                field_text: None,
                                keys: None,
                                detail: None,
                                slider: None,
                                scrolls: false,
                                cursor: "pointer",
                                tooltip: None,
                                saved: None,
                                radius: Kind::ListRow.corner(
                                    t::SIDE_TREE_HEAD_HEIGHT,
                                    Some(inner),
                                    scale,
                                ),
                                shrinks: false,
                                extra: Map::new(),
                                fields: None,
                            },
                            landmark_name: "side-tab-group",
                            landmark_index: group_count,
                            landmark_text: Some(sec_label),
                            landmark_fields: fields,
                            tree_node,
                            tab_number: None,
                        });
                        rel_y += t::SIDE_TREE_HEAD_HEIGHT + t::SPACE_2;
                    }
                    group_count += 1;
                    if draw_tree_nodes {
                        node_count += 1;
                    }
                }
                for (tab_idx, &tab) in drawn_tabs.iter().enumerate() {
                    if let Some(item) = self.side.items.get_mut(&ItemId::Tab(tab)) {
                        item.last_key = None;
                    }
                    let (box_h, panes_len) = tab_heights[tab_idx];
                    let number = if numbers_shown {
                        self.side
                            .cached_data
                            .as_ref()
                            .unwrap()
                            .order
                            .iter()
                            .position(|&other| other == tab)
                            .map(|place| place + 1)
                            .filter(|&number| number <= 9)
                    } else {
                        None
                    };
                    if let Some(number) = number {
                        numbered.insert(number);
                    }
                    if recording {
                        let (title, tooltip, row_group, branch_drawn, mut fields) = {
                            let data = self.side.cached_data.as_ref().unwrap();
                            let row = &data.rows[tab];
                            (
                                row.title.clone(),
                                row.tooltip.clone(),
                                row.group.clone(),
                                if row.branch {
                                    row.sub.clone()
                                } else {
                                    String::new()
                                },
                                row_fields(row),
                            )
                        };
                        fields.insert("branch_drawn".into(), json!(branch_drawn));
                        fields.insert("clients".into(), json!(self.tab_clients(tab)));
                        fields.insert("started_from".into(), json!(self.tab_started_from(tab)));
                        fields.insert("grant".into(), json!(self.tab_grant(tab)));
                        fields.insert("marks".into(), self.session_marks_field(tab));
                        fields.insert("moving".into(), json!(self.side_row_moving(tab)));
                        let tree_node = draw_tree_nodes.then(|| {
                            let mut nf = Map::new();
                            nf.insert("id".into(), json!(format!("t:{tab}")));
                            nf.insert("kind".into(), json!("tab"));
                            nf.insert("project".into(), json!(row_group));
                            nf.insert("tab".into(), json!(tab));
                            (node_count, nf)
                        });
                        culled_records.push(CulledItemRecord {
                            rel_y,
                            height: box_h,
                            control: crate::control_record::ControlSpec {
                                screen: SCREEN,
                                id: FIRST_ROW_ID + tab as u32,
                                kind: Kind::ListRow.name(),
                                label: title,
                                enabled: true,
                                group: Some(ROWS.name),
                                axis: Some("vertical"),
                                checked: Some(tab == shown_tab),
                                primary: false,
                                focus: None,
                                field_text: None,
                                keys: None,
                                detail: None,
                                slider: None,
                                scrolls: false,
                                cursor: "pointer",
                                tooltip: (!tooltip.is_empty()).then_some(tooltip),
                                saved: None,
                                radius: Kind::ListRow.corner(box_h, Some(inner), scale),
                                shrinks: false,
                                extra: Map::new(),
                                fields: None,
                            },
                            landmark_name: "side-tab-row",
                            landmark_index: row_count,
                            landmark_text: None,
                            landmark_fields: fields,
                            tree_node,
                            tab_number: number.map(|n| (n as u32, tab)),
                        });
                        rel_y += box_h + t::SPACE_2;
                    }
                    row_count += 1;
                    if draw_tree_nodes {
                        node_count += 1;
                    }
                    let focus = if recording && panes_len > 0 {
                        Some(self.workspace.groups[tab].focus.clone())
                    } else {
                        None
                    };
                    for pane_index in 0..panes_len {
                        if let Some(item) = self.side.items.get_mut(&ItemId::Pane(pane_count)) {
                            item.last_key = None;
                        }
                        if recording {
                            let (pane_name, pane_title, row_group) = {
                                let data = self.side.cached_data.as_ref().unwrap();
                                let row = &data.rows[tab];
                                let (p, pt) = &row.panes[pane_index];
                                (p.clone(), pt.clone(), row.group.clone())
                            };
                            let focused = focus.as_deref() == Some(pane_name.as_str());
                            let shown_pane = focused && tab == shown_tab;
                            let changes = self.pane_row_count_text(tab, &pane_name);
                            let mut fields = Map::new();
                            fields.insert("tab".into(), json!(tab));
                            fields.insert("pane".into(), json!(pane_name));
                            fields.insert("focused".into(), json!(focused));
                            fields.insert("changes".into(), json!(changes));
                            fields.insert("moving".into(), json!(self.side_row_moving(tab)));
                            let tree_node = draw_tree_nodes.then(|| {
                                let mut nf = Map::new();
                                nf.insert("id".into(), json!(format!("pane:{pane_name}")));
                                nf.insert("kind".into(), json!("pane"));
                                nf.insert("project".into(), json!(row_group));
                                nf.insert("tab".into(), json!(tab));
                                nf.insert("pane".into(), json!(pane_name));
                                (node_count, nf)
                            });
                            culled_records.push(CulledItemRecord {
                                rel_y,
                                height: t::SIDE_PANE_ROW_HEIGHT,
                                control: crate::control_record::ControlSpec {
                                    screen: SCREEN,
                                    id: FIRST_PANE_ID + pane_count,
                                    kind: Kind::ListRow.name(),
                                    label: pane_title,
                                    enabled: true,
                                    group: Some(PANES.name),
                                    axis: Some("vertical"),
                                    checked: Some(shown_pane),
                                    primary: false,
                                    focus: None,
                                    field_text: None,
                                    keys: None,
                                    detail: None,
                                    slider: None,
                                    scrolls: false,
                                    cursor: "pointer",
                                    tooltip: None,
                                    saved: None,
                                    radius: Kind::ListRow.corner(
                                        t::SIDE_PANE_ROW_HEIGHT,
                                        Some(inner),
                                        scale,
                                    ),
                                    shrinks: false,
                                    extra: Map::new(),
                                    fields: None,
                                },
                                landmark_name: "side-pane-row",
                                landmark_index: pane_count,
                                landmark_text: None,
                                landmark_fields: fields,
                                tree_node,
                                tab_number: None,
                            });
                            rel_y += t::SIDE_PANE_ROW_HEIGHT + t::SPACE_2;
                        }
                        pane_count += 1;
                        if draw_tree_nodes {
                            node_count += 1;
                        }
                    }
                }
                if recording && !culled_records.is_empty() {
                    let rec = record.clone();
                    list = list.child(
                        div()
                            .relative()
                            .flex_none()
                            .w(px(inner))
                            .h(px(section_h))
                            .child(
                                gpui::canvas(
                                    |_, _, _| (),
                                    move |bounds, (), window, _| {
                                        let scale = window.scale_factor();
                                        for item in &culled_records {
                                            let item_bounds = gpui::Bounds::new(
                                                gpui::point(
                                                    bounds.origin.x,
                                                    bounds.origin.y + px(item.rel_y),
                                                ),
                                                gpui::size(bounds.size.width, px(item.height)),
                                            );
                                            rec.measured_control(
                                                item.control.clone(),
                                                item_bounds,
                                                scale,
                                            );
                                            if let Some(text) = &item.landmark_text {
                                                rec.measured_landmark_with_text_and_fields(
                                                    item.landmark_name,
                                                    item.landmark_index,
                                                    item_bounds,
                                                    scale,
                                                    text.clone(),
                                                    item.landmark_fields.clone(),
                                                );
                                            } else {
                                                rec.measured_landmark(
                                                    item.landmark_name,
                                                    item.landmark_index,
                                                    item_bounds,
                                                    scale,
                                                    item.landmark_fields.clone(),
                                                );
                                            }
                                            if let Some((node_idx, node_fields)) = &item.tree_node {
                                                rec.measured_landmark(
                                                    NODES,
                                                    *node_idx,
                                                    item_bounds,
                                                    scale,
                                                    node_fields.clone(),
                                                );
                                            }
                                            if let Some((num, tab)) = item.tab_number {
                                                let num_x = bounds.origin.x + bounds.size.width
                                                    - px(t::TAB_NUMBER_INSET + t::TAB_NUMBER_SIZE);
                                                let num_y = bounds.origin.y
                                                    + px(item.rel_y
                                                        + (item.height - t::TAB_NUMBER_SIZE) / 2.0);
                                                let num_bounds = gpui::Bounds::new(
                                                    gpui::point(num_x, num_y),
                                                    gpui::size(
                                                        px(t::TAB_NUMBER_SIZE),
                                                        px(t::TAB_NUMBER_SIZE),
                                                    ),
                                                );
                                                let mut nf = Map::new();
                                                nf.insert("tab".into(), json!(tab));
                                                rec.measured_landmark(
                                                    "tab-number",
                                                    num,
                                                    num_bounds,
                                                    scale,
                                                    nf,
                                                );
                                            }
                                        }
                                    },
                                )
                                .absolute()
                                .size_full(),
                            ),
                    );
                } else {
                    // Off-screen section (control record off): 1-node exact-height spacer.
                    list = list.child(div().flex_none().w(px(inner)).h(px(section_h)));
                }
                for tab in hidden_tabs
                    .into_iter()
                    .filter(|tab| !drawn_tabs.contains(tab))
                {
                    if recording {
                        record.landmark_absent("side-tab-row", row_count);
                        let mut fields = {
                            let data = self.side.cached_data.as_ref().unwrap();
                            row_fields(&data.rows[tab])
                        };
                        fields.insert("clients".into(), json!(self.tab_clients(tab)));
                        fields.insert("started_from".into(), json!(self.tab_started_from(tab)));
                        fields.insert("grant".into(), json!(self.tab_grant(tab)));
                        fields.insert("marks".into(), self.session_marks_field(tab));
                        record.set_landmark_fields("side-tab-row", row_count, fields);
                    }
                    row_count += 1;
                }
                continue;
            }

            // Visible section: fast-path skip hashing all items if nothing in this section changed.
            let sec_slot = sec_id.slot_name();
            let (sec_rev_cell, sec_moving_cell) = self.ensure_side_section(sec_id, cx);
            let sec_rev = sec_rev_cell.get();
            let (plan_hash, sec_has_moving_badge) =
                self.side.cached_data.as_ref().unwrap().plan_hashes[shown_index];
            let sec_interacted = slot_in_section(hovered_slot) || slot_in_section(focused_slot);
            let sec_has_drag = self.drag.is_some();
            let sec_fast_sig = {
                let mut fh = std::collections::hash_map::DefaultHasher::new();
                plan_hash.hash(&mut fh);
                section_h.to_bits().hash(&mut fh);
                inner.to_bits().hash(&mut fh);
                scale.to_bits().hash(&mut fh);
                layout_gen.hash(&mut fh);
                self.colors_rev.hash(&mut fh);
                sec_rev.hash(&mut fh);
                drawn_tabs
                    .iter()
                    .position(|&t| t == shown_tab)
                    .hash(&mut fh);
                section_index
                    .is_some_and(|idx| {
                        self.side.cached_data.as_ref().unwrap().sections[idx]
                            .tabs
                            .contains(&shown_tab)
                    })
                    .hash(&mut fh);
                (cards && sec_key_opt.as_ref() == Some(&active_project)).hash(&mut fh);
                filtering.hash(&mut fh);
                folded.hash(&mut fh);
                grouped.hash(&mut fh);
                cards.hash(&mut fh);
                numbers_shown.hash(&mut fh);
                lines_style.hash(&mut fh);
                line_faults_bits.hash(&mut fh);
                draw_tree_nodes.hash(&mut fh);
                group_count.hash(&mut fh);
                row_count.hash(&mut fh);
                pane_count.hash(&mut fh);
                node_count.hash(&mut fh);
                sec_interacted.hash(&mut fh);
                has_renaming.hash(&mut fh);
                sec_has_drag.hash(&mut fh);
                if sec_has_moving_badge && !badge_frozen {
                    animate.hash(&mut fh);
                    badge_step.hash(&mut fh);
                }
                fh.finish()
            };
            let can_fast_reuse = !sec_interacted
                && !sec_moving_cell.get()
                && !moving
                && !has_refocus
                && !has_renaming
                && !sec_has_drag
                && !numbers_shown
                && !shared_row_key
                && pointer_in_key.is_none()
                && !super::side_view::cache_check()
                && !faults.is("side-tabs-uncached")
                && self.side.sections.get(&sec_id).is_some_and(|sec| {
                    sec.fast_sig == Some(sec_fast_sig) && sec.last_key.is_some()
                });
            if can_fast_reuse {
                let (section_key, fast_items, fast_counts, fast_head_key, view) = {
                    let sec = self.side.sections.get(&sec_id).unwrap();
                    (
                        sec.last_key.unwrap(),
                        sec.fast_items.clone(),
                        sec.fast_counts,
                        sec.fast_head_key.clone(),
                        sec.view.clone(),
                    )
                };
                if let Some(key) = fast_head_key {
                    self.side.head_keys.push(key);
                }
                active_items.extend(fast_items);
                top_child_slots.push(sec_slot.clone());
                let style = item_style(inner, section_h);
                let cached = gpui::AnyView::from(view)
                    .cached(style)
                    .cache_key(section_key);
                let el = if recording {
                    let marker = self
                        .kit
                        .record()
                        .child_slot_marker(super::side_view::SLOT, sec_slot);
                    div()
                        .relative()
                        .flex_none()
                        .w(px(inner))
                        .h(px(section_h))
                        .child(marker)
                        .child(cached)
                        .into_any_element()
                } else {
                    cached.into_any_element()
                };
                list = list.child(el);
                group_count += fast_counts.0;
                row_count += fast_counts.1;
                pane_count += fast_counts.2;
                node_count += fast_counts.3;
                for tab in hidden_tabs
                    .into_iter()
                    .filter(|tab| !drawn_tabs.contains(tab))
                {
                    if recording {
                        record.landmark_absent("side-tab-row", row_count);
                        let mut fields = {
                            let data = self.side.cached_data.as_ref().unwrap();
                            row_fields(&data.rows[tab])
                        };
                        fields.insert("clients".into(), json!(self.tab_clients(tab)));
                        fields.insert("started_from".into(), json!(self.tab_started_from(tab)));
                        fields.insert("grant".into(), json!(self.tab_grant(tab)));
                        fields.insert("marks".into(), self.session_marks_field(tab));
                        record.set_landmark_fields("side-tab-row", row_count, fields);
                    }
                    row_count += 1;
                }
                continue;
            }
            let start_counts = (group_count, row_count, pane_count, node_count);
            let start_active_len = active_items.len();
            let mut built_head_key: Option<Option<PathBuf>> = None;
            let sec_node_start = node_count;
            let mut sec_nodes: Vec<PendingLineNode> = Vec::new();
            let mut sec_current: Option<(usize, u8)> = None;
            let mut sec_node_fields_hasher = std::collections::hash_map::DefaultHasher::new();
            let mut sec_key_hasher = std::collections::hash_map::DefaultHasher::new();
            shown_index.hash(&mut sec_key_hasher);
            section_h.to_bits().hash(&mut sec_key_hasher);
            inner.to_bits().hash(&mut sec_key_hasher);
            scale.to_bits().hash(&mut sec_key_hasher);
            layout_gen.hash(&mut sec_key_hasher);
            self.colors_rev.hash(&mut sec_key_hasher);
            fold_key.hash(&mut sec_key_hasher);
            moving.hash(&mut sec_key_hasher);
            if moving {
                fold.map(|f| (f.share.to_bits(), f.full.to_bits()))
                    .hash(&mut sec_key_hasher);
            }
            stretched.hash(&mut sec_key_hasher);
            sec_rev.hash(&mut sec_key_hasher);
            if shared_row_key {
                shared_rows_hash.hash(&mut sec_key_hasher);
            }
            if let Some(pos) = pointer_in_key {
                f32::from(pos.x).to_bits().hash(&mut sec_key_hasher);
                f32::from(pos.y).to_bits().hash(&mut sec_key_hasher);
            }

            let mut head_node = None;
            let mut pending_head = None;
            if let Some(sec_idx) = section_index.filter(|_| has_head) {
                let id = ItemId::Group(group_count);
                let (row_slot, anchor_slot, item_rev) = self.ensure_side_item(
                    id,
                    sec_slot.clone(),
                    Some((Rc::clone(&sec_rev_cell), Rc::clone(&sec_moving_cell))),
                    cx,
                );
                let (
                    sec_key,
                    sec_label,
                    sec_tabs_len,
                    sec_needs_you,
                    sec_contains_shown,
                    sec_branch,
                ) = {
                    let data = self.side.cached_data.as_ref().unwrap();
                    let section = &data.sections[sec_idx];
                    let branch = section
                        .tabs
                        .first()
                        .and_then(|&tab| self.workspace.groups.get(tab))
                        .and_then(|g| self.status.side.get(&g.focus))
                        .and_then(|look| look.project_branch.clone());
                    (
                        section.key.clone(),
                        section.label.clone(),
                        section.tabs.len(),
                        section.needs_you,
                        section.tabs.contains(&shown_tab),
                        branch,
                    )
                };
                if refocus == Some(super::side_drag::Refocus::Head(sec_key.clone())) {
                    let cid = FIRST_HEAD_ID + group_count;
                    cx.defer_in(window, move |this, window, cx| {
                        this.kit.focus_slot_control(SCREEN, cid, window, cx);
                    });
                }
                self.side.head_keys.push(sec_key.clone());
                built_head_key = Some(sec_key.clone());
                let turn = fold
                    .filter(|fold| fold.moving)
                    .map(super::fades::FoldLook::turn);
                let group_moving =
                    self.side_is_moving(&super::side_drag::Moving::Project(sec_key.clone()));
                let editors = if has_editors {
                    self.project_editors(&sec_key, cx)
                } else {
                    0
                };
                let group_key = {
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    sec_key.hash(&mut hasher);
                    sec_label.hash(&mut hasher);
                    sec_tabs_len.hash(&mut hasher);
                    if !misses_state {
                        sec_needs_you.hash(&mut hasher);
                    }
                    shown_open.hash(&mut hasher);
                    shown_matched.hash(&mut hasher);
                    filtering.hash(&mut hasher);
                    turn.map(f32::to_bits).hash(&mut hasher);
                    group_moving.hash(&mut hasher);
                    editors.hash(&mut hasher);
                    sec_branch.hash(&mut hasher);
                    self.hash_group_name(&mut hasher);
                    group_count.hash(&mut hasher);
                    inner.to_bits().hash(&mut hasher);
                    scale.to_bits().hash(&mut hasher);
                    self.colors_rev.hash(&mut hasher);
                    layout_gen.hash(&mut hasher);
                    (hovered_slot == Some(id)).hash(&mut hasher);
                    let is_focused = focused_slot == Some(id);
                    is_focused.hash(&mut hasher);
                    (is_focused && focused_kbd).hash(&mut hasher);
                    item_rev.hash(&mut hasher);
                    if shared_row_key {
                        shared_rows_hash.hash(&mut hasher);
                    }
                    if let Some(pos) = pointer_in_key {
                        f32::from(pos.x).to_bits().hash(&mut hasher);
                        f32::from(pos.y).to_bits().hash(&mut hasher);
                    }
                    hasher.finish()
                };
                group_key.hash(&mut sec_key_hasher);
                pending_head = Some((
                    id,
                    group_key,
                    (inner, t::SIDE_TREE_HEAD_HEIGHT),
                    PendingItem::Group {
                        section_index: sec_idx,
                        shown_index,
                        turn,
                        filtering,
                        group_index: group_count,
                        inner,
                    },
                ));
                active_items.push(id);
                group_count += 1;
                if draw_tree_nodes {
                    let mut fields = Map::new();
                    if recording {
                        fields.insert("id".into(), json!(format!("p:{sec_label}")));
                        fields.insert("kind".into(), json!("project"));
                        fields.insert("project".into(), json!(sec_label));
                        sec_label.hash(&mut sec_node_fields_hasher);
                    }
                    head_node = Some(sec_nodes.len());
                    if sec_contains_shown && sec_current.is_none_or(|(_, rank)| rank < 1) {
                        sec_current = Some((sec_nodes.len(), 1));
                    }
                    sec_nodes.push(PendingLineNode {
                        parent: None,
                        level: 0,
                        branch: true,
                        row: row_slot,
                        anchor: anchor_slot,
                        fields,
                    });
                    node_count += 1;
                }
            }

            let mut pending_rows: Vec<(ItemId, u64, (f32, f32), PendingItem)> =
                Vec::with_capacity(total_rows);
            for (tab_idx, &tab) in drawn_tabs.iter().enumerate() {
                let id = ItemId::Tab(tab);
                let (row_slot, anchor_slot, item_rev) = self.ensure_side_item(
                    id,
                    sec_slot.clone(),
                    Some((Rc::clone(&sec_rev_cell), Rc::clone(&sec_moving_cell))),
                    cx,
                );
                let number = if numbers_shown {
                    self.side
                        .cached_data
                        .as_ref()
                        .unwrap()
                        .order
                        .iter()
                        .position(|&other| other == tab)
                        .map(|place| place + 1)
                        .filter(|&number| number <= 9)
                } else {
                    None
                };
                if let Some(number) = number {
                    numbered.insert(number);
                }
                if refocus == Some(super::side_drag::Refocus::Tab(tab)) {
                    let cid = FIRST_ROW_ID + tab as u32;
                    cx.defer_in(window, move |this, window, cx| {
                        this.kit.focus_slot_control(SCREEN, cid, window, cx);
                    });
                }
                let active = tab == shown_tab;
                let card = cards && self.tab_project(tab) == active_project;
                let one_line = cards && !card;
                let (box_h, panes_len) = tab_heights[tab_idx];
                let (row_group, tab_key) = {
                    let data = self.side.cached_data.as_ref().unwrap();
                    let row = &data.rows[tab];
                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                    data.row_base_hashes[tab].hash(&mut hasher);
                    row_count.hash(&mut hasher);
                    active.hash(&mut hasher);
                    folded.hash(&mut hasher);
                    grouped.hash(&mut hasher);
                    cards.hash(&mut hasher);
                    card.hash(&mut hasher);
                    one_line.hash(&mut hasher);
                    inner.to_bits().hash(&mut hasher);
                    scale.to_bits().hash(&mut hasher);
                    self.colors_rev.hash(&mut hasher);
                    self.side_row_moving(tab).hash(&mut hasher);
                    number.hash(&mut hasher);
                    squash.to_bits().hash(&mut hasher);
                    self.hash_rename_for_tab(tab, &mut hasher);
                    layout_gen.hash(&mut hasher);
                    (hovered_slot == Some(id)).hash(&mut hasher);
                    let is_focused = focused_slot == Some(id);
                    is_focused.hash(&mut hasher);
                    (is_focused && focused_kbd).hash(&mut hasher);
                    (is_focused
                        && self.kit.slot_control_contains_focused(
                            SCREEN,
                            FIRST_ROW_ID + tab as u32,
                            window,
                            cx,
                        ))
                    .hash(&mut hasher);
                    item_rev.hash(&mut hasher);
                    if row.state.moves() && !badge_frozen {
                        animate.hash(&mut hasher);
                        badge_step.hash(&mut hasher);
                    }
                    if shared_row_key {
                        shared_rows_hash.hash(&mut hasher);
                    }
                    if let Some(pos) = pointer_in_key {
                        f32::from(pos.x).to_bits().hash(&mut hasher);
                        f32::from(pos.y).to_bits().hash(&mut hasher);
                    }
                    (row.group.clone(), hasher.finish())
                };
                tab_key.hash(&mut sec_key_hasher);
                pending_rows.push((
                    id,
                    tab_key,
                    (inner, box_h),
                    PendingItem::Tab {
                        tab,
                        place: row_count,
                        inner,
                        animate,
                        number,
                        squash,
                    },
                ));
                active_items.push(id);
                row_count += 1;
                let tab_node = sec_nodes.len();
                if draw_tree_nodes {
                    let mut fields = Map::new();
                    if recording {
                        fields.insert("id".into(), json!(format!("t:{tab}")));
                        fields.insert("kind".into(), json!("tab"));
                        fields.insert("project".into(), json!(row_group));
                        fields.insert("tab".into(), json!(tab));
                        tab.hash(&mut sec_node_fields_hasher);
                        row_group.hash(&mut sec_node_fields_hasher);
                    }
                    if tab == shown_tab && sec_current.is_none_or(|(_, rank)| rank < 2) {
                        sec_current = Some((tab_node, 2));
                    }
                    sec_nodes.push(PendingLineNode {
                        parent: head_node,
                        level: 1,
                        branch: panes_len > 0,
                        row: row_slot,
                        anchor: anchor_slot,
                        fields,
                    });
                    node_count += 1;
                }
                let focus = self.workspace.groups[tab].focus.clone();
                for pane_index in 0..panes_len {
                    let pane_id = ItemId::Pane(pane_count);
                    let (p_row_slot, p_anchor_slot, p_rev) = self.ensure_side_item(
                        pane_id,
                        sec_slot.clone(),
                        Some((Rc::clone(&sec_rev_cell), Rc::clone(&sec_moving_cell))),
                        cx,
                    );
                    let (pane_name, pane_title) = {
                        let data = self.side.cached_data.as_ref().unwrap();
                        data.rows[tab].panes[pane_index].clone()
                    };
                    let focused = pane_name == focus;
                    let shown_pane = focused && tab == shown_tab;
                    let pane_changes = self.pane_row_count_text(tab, &pane_name);
                    let pane_key = {
                        let mut hasher = std::collections::hash_map::DefaultHasher::new();
                        tab.hash(&mut hasher);
                        pane_name.hash(&mut hasher);
                        pane_title.hash(&mut hasher);
                        focused.hash(&mut hasher);
                        shown_pane.hash(&mut hasher);
                        pane_changes.hash(&mut hasher);
                        self.side_row_moving(tab).hash(&mut hasher);
                        pane_count.hash(&mut hasher);
                        inner.to_bits().hash(&mut hasher);
                        scale.to_bits().hash(&mut hasher);
                        self.colors_rev.hash(&mut hasher);
                        layout_gen.hash(&mut hasher);
                        (hovered_slot == Some(pane_id)).hash(&mut hasher);
                        let is_focused = focused_slot == Some(pane_id);
                        is_focused.hash(&mut hasher);
                        (is_focused && focused_kbd).hash(&mut hasher);
                        p_rev.hash(&mut hasher);
                        if shared_row_key {
                            shared_rows_hash.hash(&mut hasher);
                        }
                        if let Some(pos) = pointer_in_key {
                            f32::from(pos.x).to_bits().hash(&mut hasher);
                            f32::from(pos.y).to_bits().hash(&mut hasher);
                        }
                        hasher.finish()
                    };
                    pane_key.hash(&mut sec_key_hasher);
                    pending_rows.push((
                        pane_id,
                        pane_key,
                        (inner, t::SIDE_PANE_ROW_HEIGHT),
                        PendingItem::Pane {
                            tab,
                            pane_index,
                            focused,
                            place: pane_count,
                            inner,
                        },
                    ));
                    active_items.push(pane_id);
                    pane_count += 1;
                    if draw_tree_nodes {
                        let mut fields = Map::new();
                        if recording {
                            fields.insert("id".into(), json!(format!("pane:{pane_name}")));
                            fields.insert("kind".into(), json!("pane"));
                            fields.insert("project".into(), json!(row_group));
                            fields.insert("tab".into(), json!(tab));
                            fields.insert("pane".into(), json!(pane_name));
                            pane_name.hash(&mut sec_node_fields_hasher);
                        }
                        if tab == shown_tab && focused {
                            sec_current = Some((sec_nodes.len(), 3));
                        }
                        sec_nodes.push(PendingLineNode {
                            parent: Some(tab_node),
                            level: 2,
                            branch: false,
                            row: p_row_slot,
                            anchor: p_anchor_slot,
                            fields,
                        });
                        node_count += 1;
                    }
                }
            }

            let pending_lines = if draw_tree_nodes && !sec_nodes.is_empty() {
                let sec_current_hidden = sec_current.is_some_and(|(_, rank)| rank < 2);
                let sec_current_idx = sec_current
                    .filter(|_| !faults.trace_route_missing())
                    .map(|(node, _)| node);
                let mut lhash = std::collections::hash_map::DefaultHasher::new();
                layout_gen.hash(&mut lhash);
                lines_style.hash(&mut lhash);
                self.colors_rev.hash(&mut lhash);
                sec_current_idx.hash(&mut lhash);
                sec_current_hidden.hash(&mut lhash);
                sec_node_start.hash(&mut lhash);
                sec_nodes.len().hash(&mut lhash);
                line_faults_bits.hash(&mut lhash);
                if recording {
                    sec_node_fields_hasher.finish().hash(&mut lhash);
                }
                let lines_key = lhash.finish();
                lines_key.hash(&mut sec_key_hasher);
                Some((
                    lines_key,
                    PendingLines {
                        nodes: sec_nodes,
                        style: lines_style,
                        current: sec_current_idx,
                        current_hidden: sec_current_hidden,
                        index_offset: sec_node_start,
                        colours: looks.colours,
                        faults: line_faults,
                    },
                ))
            } else {
                None
            };

            let section_key = sec_key_hasher.finish();
            if let Some(sec) = self.side.sections.get_mut(&sec_id) {
                sec.fast_sig =
                    (!sec_interacted && !moving && !has_refocus && !has_renaming && !sec_has_drag)
                        .then_some(sec_fast_sig);
                sec.fast_items.clear();
                sec.fast_items
                    .extend_from_slice(&active_items[start_active_len..]);
                sec.fast_counts = (
                    group_count - start_counts.0,
                    row_count - start_counts.1,
                    pane_count - start_counts.2,
                    node_count - start_counts.3,
                );
                sec.fast_head_key = built_head_key;
            }
            top_child_slots.push(sec_slot);
            list = list.child(self.cached_side_section(
                sec_id,
                section_key,
                (inner, section_h),
                PendingSection {
                    fold_key: fold_key.clone(),
                    fold,
                    stretched,
                    head: pending_head,
                    rows: pending_rows,
                    lines: pending_lines,
                    inner,
                    height: section_h,
                },
                window,
            ));

            // A folded project's rows are written with an empty box, so the record still says where each tab is.
            for tab in hidden_tabs
                .into_iter()
                .filter(|tab| !drawn_tabs.contains(tab))
            {
                if recording {
                    record.landmark_absent("side-tab-row", row_count);
                    let mut fields = {
                        let data = self.side.cached_data.as_ref().unwrap();
                        row_fields(&data.rows[tab])
                    };
                    fields.insert("clients".into(), json!(self.tab_clients(tab)));
                    fields.insert("started_from".into(), json!(self.tab_started_from(tab)));
                    fields.insert("grant".into(), json!(self.tab_grant(tab)));
                    fields.insert("marks".into(), self.session_marks_field(tab));
                    record.set_landmark_fields("side-tab-row", row_count, fields);
                }
                row_count += 1;
            }
        }

        self.side.has_culled_sections = has_culled;
        // Prune stale cached sections/items if the workspace shrank significantly.
        if self.side.sections.len() > plan_len + 16 {
            self.side.sections.retain(|id, _| id.0 < plan_len);
        }
        if self.side.items.len() > active_items.len() + 64 {
            let live: BTreeSet<ItemId> = active_items.iter().copied().collect();
            self.side.items.retain(|id, _| live.contains(id));
        }
        self.side.active_items = active_items;
        self.kit
            .set_slot_children(super::side_view::SLOT, top_child_slots);

        if recording {
            for index in row_count..self.side.most_rows {
                record.landmark_absent("side-tab-row", index);
            }
            for index in group_count..self.side.most_groups {
                record.landmark_absent("side-tab-group", index);
            }
            for index in pane_count..self.side.most_panes {
                record.landmark_absent("side-pane-row", index);
            }
            if looks.side_tabs == LineStyle::Cards && !faults.cards_draw_lines() {
                for index in 0..self.side.most_nodes {
                    record.landmark_absent(NODES, index);
                }
            } else {
                for index in node_count..self.side.most_nodes {
                    record.landmark_absent(NODES, index);
                }
            }
            for number in (1..=9_usize).filter(|number| !numbered.contains(number)) {
                record.landmark_absent("tab-number", number as u32);
            }
        }
        self.side.most_rows = self.side.most_rows.max(row_count);
        self.side.most_groups = self.side.most_groups.max(group_count);
        self.side.most_panes = self.side.most_panes.max(pane_count);
        self.side.most_nodes = self.side.most_nodes.max(node_count);

        if recording {
            let mut drawn_style = Map::new();
            drawn_style.insert("style".into(), json!(looks.side_tabs.name()));
            list = list.child(record.landmark_with_fields("side-tab-lines", 0, drawn_style));
        }

        let list_bounds = Rc::clone(&self.side.list_bounds);
        let column = div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(width))
            .min_h_0()
            .px(px(pad_x))
            .py(px(t::SIDE_COLUMN_PADDING))
            .gap(px(t::SPACE_8))
            .overflow_hidden()
            .children(host_line)
            .child(head_el)
            // The list's visible box, under the filter: where a drag scrolls it at an edge (side_drag.rs).
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .child(
                        gpui::canvas(
                            move |drawn, _, _| list_bounds.set(Some(drawn)),
                            |_, (), _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(record.landmark("side-tabs-list", 0)),
            )
            .child(record.landmark("side-tabs", 0));
        (column.into_any_element(), animate)
    }

    /// The filter field and the new-tab button; folded, the button alone.
    fn side_head(&self, inner: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let new_tab = Control::new(Kind::IconButton, NEW_TAB_ID, "New tab")
            .icon(Icon::Plus)
            .on_click(move |window, cx| {
                this.update(cx, |this, cx| this.new_tab_clicked(window, cx));
            });
        let arrow = self.plus_arrow(super::worktree_tabs::SIDE_ARROW_ID, window, cx);
        let mut head = div().flex().flex_none().items_center().gap(px(t::SPACE_4));
        if self.side_folded() {
            head = head.justify_center();
        } else {
            let look = crate::text_field::Look {
                caret: (t::hairline(window.scale_factor()), t::CARET_HEIGHT),
                placeholder: Some((FILTER_PLACEHOLDER.into(), self.colors.muted_foreground)),
                ..crate::text_field::Look::new("filter", SCREEN, Some(FILTER_ID), &self.colors, self.kit.record())
            }
            .typed_with(Some(self.side.field.clone()));
            let tell = Self::field_tell(cx, |_, _, _| ());
            let field = Control::new(Kind::Field, FILTER_ID, FILTER_PLACEHOLDER)
                .icon(Icon::Search)
                .focus(self.side.field.clone())
                .height(t::SIDE_FILTER_HEIGHT)
                // Room for the buttons beside it: new tab, the arrow beside it, and the line style picker when grouped.
                .width(
                    inner
                        - (t::SPACE_4 + t::ICON_BUTTON_HEIGHT_BAR)
                            * if self.grouped() { 3.0 } else { 2.0 },
                );
            let field = self.side.filter.clone().into_control(field, look, tell);
            head = head.child(self.kit.build(SCREEN, field, window, cx));
            // The line style picker (line_style_menu.rs), grouped per project only, where the list is a tree.
            if self.grouped() {
                let picker = cx.entity();
                let lines = Control::new(Kind::IconButton, LINE_STYLE_ID, "Line style")
                    .icon(Icon::TreeLines)
                    .tooltip("Line style (L)")
                    .on_click(move |window, cx| {
                        picker.update(cx, |this, cx| {
                            this.open_line_style(
                                super::line_style_menu::LineList::SideTabs,
                                LINE_STYLE_ID,
                                window,
                                cx,
                            );
                        });
                    });
                head = head.child(self.kit.build(SCREEN, lines, window, cx));
            }
        }
        head.child(self.kit.build(SCREEN, new_tab, window, cx))
            .child(arrow)
            .into_any_element()
    }

    /// One tab's row, `place`-th on screen, `width` wide; `marks` are the slots that measure the row and its icon for
    /// the lines, and the number Ctrl+1..9 show on it while Ctrl is held.
    #[allow(clippy::too_many_arguments)]
    fn side_row(
        &self,
        row: &Row,
        place: u32,
        width: f32,
        animate: bool,
        marks: ((tree_lines::Slot, tree_lines::Slot), Option<usize>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (row_slot, anchor_slot) = (marks.0.0, marks.0.1);
        let number = marks.1;
        let index = row.tab;
        let active = index == self.workspace.active;
        let folded = self.side_folded();
        // The Cards style: the shown tab's project's tabs are cards, other projects' tabs one line each.
        let cards = self.grouped() && !folded && self.tools.lines.side_tabs == LineStyle::Cards;
        let card = cards && self.tab_project(index) == self.tab_project(self.workspace.active);
        let one_line = cards && !card;
        let id = FIRST_ROW_ID + index as u32;
        let colors = &self.colors;
        let recording = self.kit.record().enabled();
        let mut fields = if recording {
            let mut fields = row_fields(row);
            fields.insert("clients".into(), json!(self.tab_clients(row.tab)));
            fields.insert("started_from".into(), json!(self.tab_started_from(row.tab)));
            fields.insert("grant".into(), json!(self.tab_grant(row.tab)));
            fields.insert("marks".into(), self.session_marks_field(row.tab));
            fields.insert("moving".into(), json!(self.side_row_moving(index)));
            Some(fields)
        } else {
            None
        };
        let icon = div()
            .relative()
            .flex_none()
            .child(self.session_icon(row, active, animate))
            .child(tree_lines::measure(anchor_slot));
        let mut content = div()
            .flex()
            .items_center()
            .w_full()
            .h_full()
            .gap(px(t::ROW_GAP))
            .child(icon);
        if folded {
            content = content.justify_center();
        } else {
            let title = div()
                .relative()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_family(interface_font())
                .text_size(px(t::TEXT_TITLE))
                .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                .text_color(paint(colors.foreground, 1.0))
                .child(row.title.clone())
                .child(
                    self.kit
                        .record()
                        .part(SCREEN, id, crate::control_record::Part::Label),
                )
                .child(
                    self.kit
                        .record()
                        .landmark_box_field("side-tab-row", place, "title_box"),
                );
            // Two quick clicks on a title rename the tab; the second does not also select it.
            let renamer = cx.entity();
            let title = title.on_mouse_up(MouseButton::Left, move |event, window, cx| {
                let started = renamer.update(cx, |this, cx| {
                    this.title_released(index, event.click_count, event.position, window, cx)
                });
                if started {
                    cx.stop_propagation();
                }
            });
            let sub_icon = if row.auto_sub {
                None
            } else if row.branch {
                Some(Icon::Branch)
            } else {
                Some(Icon::Folder)
            };
            // The branch is cut first when the row is narrow: it is fitted to what the count and the state word leave,
            // so the count is never cut. The cut text is what the record says was drawn.
            let indent_px = if self.grouped() && !cards {
                t::SIDE_TREE_TAB_INDENT
            } else {
                t::SPACE_8
            };
            let sub_text = if row.branch && !self.kit.record().faults().count_cut() {
                let icon_room = if row.auto_sub {
                    0.0
                } else {
                    t::SIDE_SUB_ICON_SIZE + t::SPACE_4
                };
                let count_room = if row.changes.is_empty() {
                    0.0
                } else {
                    text_width(window, &interface_font(), t::SIDE_STATE_TEXT, &row.changes)
                        + t::SPACE_4
                };
                let state_room = if row.state.colour(colors).is_some() {
                    text_width(
                        window,
                        &interface_font(),
                        t::SIDE_STATE_TEXT,
                        &row.state.label(),
                    ) + t::SPACE_4
                } else {
                    0.0
                };
                let room = width
                    - indent_px
                    - t::SPACE_8
                    - t::SESSION_ICON_SIZE
                    - t::ROW_GAP
                    - icon_room
                    - count_room
                    - state_room
                    - 12.0;
                fit_text(
                    window,
                    t::TERMINAL_FONT_FAMILY,
                    t::SIDE_SUB_TEXT,
                    &row.sub,
                    room,
                )
            } else {
                row.sub.clone()
            };
            if let Some(fields) = &mut fields {
                fields.insert(
                    "branch_drawn".into(),
                    json!(if row.branch { sub_text.as_str() } else { "" }),
                );
            }
            let mut sub = div()
                .flex()
                .items_center()
                .gap(px(t::SPACE_4))
                .min_w_0()
                .font_family(t::TERMINAL_FONT_FAMILY)
                .text_size(px(t::SIDE_SUB_TEXT))
                .text_color(paint(colors.muted_foreground, 1.0));
            if !row.sub.is_empty() && !one_line {
                sub = sub
                    .children(sub_icon.map(|icon| {
                        svg()
                            .flex_none()
                            .data(icon.svg())
                            .size(px(t::SIDE_SUB_ICON_SIZE))
                            .text_color(paint(colors.muted_foreground, 1.0))
                    }))
                    .child(
                        div()
                            .relative()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(sub_text.clone())
                            .child(self.kit.record().landmark_box_field(
                                "side-tab-row",
                                place,
                                "branch_box",
                            )),
                    );
            }
            if !row.changes.is_empty() && !one_line {
                sub = sub.child(
                    div()
                        .relative()
                        .flex_none()
                        .whitespace_nowrap()
                        .font_family(interface_font())
                        .text_size(px(t::SIDE_STATE_TEXT))
                        .text_color(paint(colors.muted_foreground, 1.0))
                        .child(row.changes.clone())
                        .child(self.kit.record().landmark_box_field(
                            "side-tab-row",
                            place,
                            "changes_box",
                        ))
                        .on_mouse_up(MouseButton::Left, {
                            let opener = cx.entity();
                            let held = self.tab_ref(index);
                            move |_, window, cx| {
                                // A click on the count opens the Changes tool; it does not also select the tab.
                                cx.stop_propagation();
                                opener.update(cx, |this, cx| {
                                    let tab = held.as_ref().and_then(|held| this.held_tab(held));
                                    if let Some(pane) = tab.map(|tab| tab.focus.clone()) {
                                        this.open_changes_tool(&pane, window, cx);
                                    }
                                });
                            }
                        }),
                );
            }
            if !one_line {
                sub = sub.children(self.session_marks(index));
            }
            if let Some(ink) = row.state.colour(colors) {
                sub = sub.child(
                    div()
                        .ml_auto()
                        .flex_none()
                        .whitespace_nowrap()
                        .font_family(interface_font())
                        .text_size(px(t::SIDE_STATE_TEXT))
                        .text_color(paint(ink, 1.0))
                        .child(row.state.label()),
                );
            }
            // Grouped, the row leaves room on its left for the line from its project's header.
            let indent = if self.grouped() && !cards {
                t::SIDE_TREE_TAB_INDENT
            } else {
                t::SPACE_8
            };
            let renaming = self.renaming() == Some(index);
            let field = if renaming {
                self.rename_field((width - indent - t::SPACE_8 - 28.0).max(40.0), window, cx)
            } else {
                None
            };
            content = content
                .pl(px(indent))
                .pr(px(t::SPACE_8))
                .child(match field {
                    Some(field) => div().flex_1().min_w_0().child(field),
                    None => div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(t::SPACE_2))
                        .child(title)
                        .child(sub),
                });
        }
        let this = cx.entity();
        let mut control = Control::new(Kind::ListRow, id, row.title.clone())
            .tab_row()
            .group(ROWS)
            .checked(active)
            .height(
                ROW_SQUASH.with(Cell::get)
                    * if card {
                        t::SIDE_CARD_HEIGHT
                    } else if one_line {
                        t::SIDE_LINE_ROW_HEIGHT
                    } else {
                        t::SIDE_TAB_ROW_HEIGHT
                    },
            )
            .width(width)
            .content(content)
            .on_click(move |window, cx| {
                // A click gives the side tabs the keyboard (L steps the lines): the tab shows, the row keeps it.
                this.update(cx, |this, cx| {
                    this.act(window, cx, move |this, _, _| this.select_tab(index));
                    this.kit.focus_slot_control(SCREEN, id, window, cx);
                });
            });
        if !row.tooltip.is_empty() {
            control = control.tooltip(row.tooltip.clone());
        }
        let show_close = !folded
            && (self.side.hovered_slot == Some(ItemId::Tab(index))
                || self.side.focused_slot == Some(ItemId::Tab(index))
                || self.side.pointer_in_key.is_some());
        if show_close {
            // The row may be older than the tab's panes: the click closes the ones the tab has then, and none when it
            // is gone. The planted `side-close-remembers` closes the panes it had when the row was drawn.
            let held = self.tab_ref(index);
            let remembered = self
                .kit
                .record()
                .faults()
                .is("side-close-remembers")
                .then(|| self.workspace.groups[index].layout.leaves());
            let closer = cx.entity();
            let close = Control::new(
                Kind::IconButtonInline,
                FIRST_CLOSE_ID + index as u32,
                format!("Close {}", row.title),
            )
            .icon(Icon::Close)
            .inside(false)
            .on_click(move |window, cx| {
                // The row under the button must not take this click as its own.
                cx.stop_propagation();
                closer.update(cx, |this, cx| {
                    let now = || Some(this.held_tab(held.as_ref()?)?.layout.leaves());
                    let Some(leaves) = remembered.clone().or_else(now) else {
                        return;
                    };
                    this.act(window, cx, move |this, window, cx| {
                        this.request_close(leaves, super::close_guard::Route::SideRow, window, cx)
                    });
                });
            });
            control = control.trailing(self.kit.build(SCREEN, close, window, cx));
        }
        let menu = cx.entity();
        let presser = cx.entity();
        let mut holder = div()
            .relative()
            .flex_none()
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                menu.update(cx, |this, cx| {
                    this.open_tab_menu(index, event.position, window, cx)
                });
            })
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                presser.update(cx, |this, cx| {
                    this.press_side_tab(index, event.position, cx)
                });
            });
        if self.side_row_moving(index) {
            holder = holder.opacity(super::side_drag::MOVING_OPACITY);
        }
        if card {
            holder = holder
                .rounded_surface(self.kit.record(), "side-card", t::RADIUS_LARGE)
                .border(px(t::BORDER_WIDTH))
                .border_color(paint(colors.border, 1.0))
                .bg(paint(colors.card, 1.0));
        }
        holder
            .child(self.kit.build(SCREEN, control, window, cx))
            .children(number.map(|number| self.tab_number(number, index)))
            .child(tree_lines::measure(row_slot))
            .child(self.side_places.tab(index))
            .children(fields.map(|fields| {
                self.kit
                    .record()
                    .landmark_with_fields("side-tab-row", place, fields)
            }))
            .into_any_element()
    }

    /// The number Ctrl+`number` goes to this tab with, over the row's right end while Ctrl is held.
    fn tab_number(&self, number: usize, tab: usize) -> AnyElement {
        let colors = &self.colors;
        let record = self.kit.record();
        let landmark = record.enabled().then(|| {
            let mut fields = Map::new();
            fields.insert("tab".into(), json!(tab));
            record.landmark_with_fields("tab-number", number as u32, fields)
        });
        div()
            .absolute()
            .top_0()
            .right(px(t::TAB_NUMBER_INSET))
            .h_full()
            .flex()
            .items_center()
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .min_w(px(t::TAB_NUMBER_SIZE))
                    .h(px(t::TAB_NUMBER_SIZE))
                    .rounded_surface(record, "tab-number", t::TAB_NUMBER_RADIUS)
                    .border(px(t::BORDER_WIDTH))
                    .border_color(paint(colors.border, 1.0))
                    .bg(paint(colors.card, 1.0))
                    .font_family(t::TERMINAL_FONT_FAMILY)
                    .text_size(px(t::TAB_NUMBER_TEXT))
                    .text_color(paint(colors.foreground, 1.0))
                    .child(number.to_string())
                    .children(landmark),
            )
            .into_any_element()
    }

    /// A pane of a tab with two or more panes, under its tab's row: a small icon and the pane's title, marked while
    /// it is the shown tab's focused pane. A click shows its tab with it focused (the planted `pane-row-click-dead`
    /// does nothing).
    #[allow(clippy::too_many_arguments)]
    fn side_pane_row(
        &self,
        tab: usize,
        (pane, title): (&String, &String),
        focused: bool,
        place: u32,
        width: f32,
        (row_slot, anchor_slot): (tree_lines::Slot, tree_lines::Slot),
        cx: &mut Context<Self>,
        window: &mut Window,
    ) -> AnyElement {
        let colors = &self.colors;
        let shown = focused && tab == self.workspace.active;
        let icon = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(t::SIDE_PANE_ICON))
            .rounded_surface(self.kit.record(), "pane-icon", t::SIDE_PANE_ICON_RADIUS)
            .bg(paint(colors.muted, 1.0))
            .child(
                svg()
                    .data(Icon::Terminal.svg())
                    .size(px(t::SIDE_SUB_ICON_SIZE))
                    .text_color(paint(colors.muted_foreground, 1.0)),
            )
            .child(tree_lines::measure(anchor_slot));
        let changes = self.pane_row_count_text(tab, pane);
        let ink = if shown {
            colors.foreground
        } else {
            colors.muted_foreground
        };
        let content = div()
            .flex()
            .items_center()
            .w_full()
            .h_full()
            .gap(px(t::SPACE_6))
            .pl(px(t::SIDE_PANE_INDENT))
            .pr(px(t::SPACE_8))
            .child(icon)
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_family(interface_font())
                    .text_size(px(t::SIDE_SUB_TEXT))
                    .text_color(paint(ink, 1.0))
                    .child(title.clone()),
            )
            .children((!changes.is_empty()).then(|| {
                div()
                    .ml_auto()
                    .flex_none()
                    .whitespace_nowrap()
                    .font_family(interface_font())
                    .text_size(px(t::SIDE_STATE_TEXT))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(changes.clone())
            }));
        let dead = self.kit.record().faults().pane_row_click_dead();
        let this = cx.entity();
        let target = pane.clone();
        let control = Control::new(Kind::ListRow, FIRST_PANE_ID + place, title.clone())
            .group(PANES)
            .checked(shown)
            .height(t::SIDE_PANE_ROW_HEIGHT)
            .width(width)
            .content(content)
            .on_click(move |window, cx| {
                if dead {
                    return;
                }
                let target = target.clone();
                this.update(cx, |this, cx| {
                    this.act(window, cx, move |this, _, _| this.show_pane(&target));
                    this.kit
                        .focus_slot_control(SCREEN, FIRST_PANE_ID + place, window, cx);
                });
            });
        let record = self.kit.record();
        let landmark = record.enabled().then(|| {
            let mut fields = Map::new();
            fields.insert("tab".into(), json!(tab));
            fields.insert("pane".into(), json!(pane));
            fields.insert("focused".into(), json!(focused));
            fields.insert("changes".into(), json!(changes));
            fields.insert("moving".into(), json!(self.side_row_moving(tab)));
            record.landmark_with_fields("side-pane-row", place, fields)
        });
        let mut holder = div()
            .relative()
            .flex_none()
            .child(self.kit.build(SCREEN, control, window, cx))
            .child(tree_lines::measure(row_slot))
            // A tab's pane rows go with it when it is dragged.
            .child(self.side_places.tab(tab))
            .children(landmark);
        if self.side_row_moving(tab) {
            holder = holder.opacity(super::side_drag::MOVING_OPACITY);
        }
        holder.into_any_element()
    }

    /// The session icon: the program's mark in a rounded square, with the state badge on its bottom-right corner.
    fn session_icon(&self, row: &Row, active: bool, animate: bool) -> AnyElement {
        let colors = &self.colors;
        let (fill, ink) = if row.agent {
            (
                with_alpha(colors.agent, t::SESSION_AGENT_FILL),
                colors.agent,
            )
        } else {
            (colors.muted, colors.muted_foreground)
        };
        let mut icon = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(t::SESSION_ICON_SIZE))
            .rounded_surface(self.kit.record(), "session-icon", t::RADIUS_MEDIUM)
            .bg(paint(fill, 1.0));
        icon = if row.agent {
            icon.child(
                div()
                    .font_family(t::TERMINAL_FONT_FAMILY)
                    .text_size(px(t::SESSION_MARK_TEXT))
                    .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                    .text_color(paint(ink, 1.0))
                    .child(row.mark.clone()),
            )
        } else {
            icon.child(
                svg()
                    .data(Icon::Terminal.svg())
                    .size(px(t::ICON_SIZE_BAR))
                    .text_color(paint(ink, 1.0)),
            )
        };
        icon.children(self.badge(row, active, animate))
            .into_any_element()
    }

    /// The state badge: a circle edged in the frame colour (in the foreground while the tab has unread output), its
    /// dot in the state's colour. A working badge has a notch of the edge's colour stepping round it; a waiting one's
    /// dot pulses in size, so its centre always shows its colour.
    fn badge(&self, row: &Row, active: bool, animate: bool) -> Option<AnyElement> {
        let colors = &self.colors;
        let dot_colour = match row.state.colour(colors) {
            Some(colour) => colour,
            None if row.unread => colors.muted,
            None => return None,
        };
        let frame = t::frame(colors);
        let edge = if row.unread { colors.foreground } else { frame };
        let elapsed = if animate {
            self.side.badge_step as f32 * (1000.0 / t::SPINNER_STEPS_PER_SECOND as f32)
        } else {
            0.0
        };
        let mut badge = div()
            .absolute()
            .right(px(-t::BADGE_OUTSET))
            .bottom(px(-t::BADGE_OUTSET))
            .size(px(t::BADGE_SIZE))
            .rounded_full()
            .bg(paint(edge, 1.0));
        if active && !row.unread {
            // On the active row the edge takes the row's pill colour, as the row's fill lies over the frame.
            badge = badge.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded_full()
                    .bg(paint(
                        with_alpha(colors.foreground, t::ACTIVE_TAB_FILL),
                        1.0,
                    )),
            );
        }
        let dot = t::BADGE_SIZE - 2.0 * t::BADGE_EDGE;
        let shrink = if row.state == RowState::Waiting {
            // Half a cosine from full size to the smallest and back, once a period.
            let phase = (elapsed % t::PULSE_PERIOD_MS) / t::PULSE_PERIOD_MS;
            t::PULSE_SHRINK * (1.0 - (phase * std::f32::consts::TAU).cos()) / 2.0
        } else {
            0.0
        };
        badge = badge.child(
            div()
                .absolute()
                .top(px(t::BADGE_EDGE + shrink))
                .left(px(t::BADGE_EDGE + shrink))
                .size(px(dot - 2.0 * shrink))
                .rounded_full()
                .bg(paint(dot_colour, 1.0)),
        );
        if row.state == RowState::Working {
            let steps = t::SPINNER_STEPS_PER_TURN as f32;
            let step = (elapsed / 1000.0 * t::SPINNER_STEPS_PER_SECOND as f32).floor() % steps;
            let angle = step / steps * std::f32::consts::TAU;
            // The notch runs round inside the dot's edge, clear of its centre.
            let radius = (dot - t::SPINNER_NOTCH_SIZE) / 2.0;
            let centre = t::BADGE_SIZE / 2.0;
            badge = badge.child(
                div()
                    .absolute()
                    .left(px(
                        centre + radius * angle.sin() - t::SPINNER_NOTCH_SIZE / 2.0
                    ))
                    .top(px(centre
                        - radius * angle.cos()
                        - t::SPINNER_NOTCH_SIZE / 2.0))
                    .size(px(t::SPINNER_NOTCH_SIZE))
                    .bg(paint(frame, 1.0)),
            );
        }
        Some(badge.into_any_element())
    }

    /// A top tab's state dot (horizontal tabs), and its landmark; None for a tab with no state.
    pub(super) fn tab_dot(&self, index: usize, cx: &App) -> Option<AnyElement> {
        let state = self.tab_state(index, cx);
        let record = self.kit.record();
        let mut fields = Map::new();
        fields.insert("state".into(), json!(state.name()));
        let Some(colour) = state.colour(&self.colors) else {
            record.landmark_absent("tab-dot", index as u32);
            record.set_landmark_fields("tab-dot", index as u32, fields);
            return None;
        };
        // A round mark at every corner step; the planted fault `corner-scales-dots` scales it like a corner.
        let dot_radius = if record.faults().is("corner-scales-dots") {
            t::radius_now(t::TAB_DOT_SIZE / 2.0)
        } else {
            t::TAB_DOT_SIZE / 2.0
        };
        Some(
            div()
                .relative()
                .flex_none()
                .size(px(t::TAB_DOT_SIZE))
                .rounded(px(dot_radius))
                .bg(paint(colour, 1.0))
                .child(record.landmark_with_fields("tab-dot", index as u32, fields))
                .into_any_element(),
        )
    }
}

impl MainWindow {
    /// The list's scroll for this frame. gpui moves the list's offset for each wheel event; a wheel notch's move
    /// becomes a glide from where the list is drawn to where the notch took it, a touchpad's pixels and every other
    /// move (a drag held at an edge, a list that got shorter) are drawn at once. The offset the frame draws is put
    /// back into the list's handle, and the `scroll` line `side-tabs` is written.
    fn side_list_glide(
        &mut self,
        list: gpui::Stateful<gpui::Div>,
        window: &mut Window,
    ) -> gpui::Stateful<gpui::Div> {
        let scale = window.scale_factor();
        let record = self.kit.record().clone();
        let faults = record.faults();
        let handle = self.side.scroll.clone();
        let max = f32::from(handle.max_offset().y).max(0.0);
        let now = -f32::from(handle.offset().y);
        let laid = self.side.scroll_laid.get().unwrap_or(now);
        let wheel = self.side.wheel.take();
        let glide = &mut self.side.glide;
        if glide.target().is_none() {
            glide.jump(laid * scale);
        }
        let moved = now - laid;
        if moved.abs() > 0.01 {
            let notch = wheel == Some(true);
            // The planted `list-step-differs` makes a notch go twice as far.
            let step = if notch && faults.is("list-step-differs") {
                2.0 * moved
            } else {
                moved
            };
            let from = if glide.moving() {
                glide.target().unwrap_or(laid * scale) / scale
            } else {
                laid
            };
            let target = ((from + step).clamp(0.0, max) * scale).round();
            glide.to(
                target,
                notch && crate::smooth_scroll::list_glides(faults, window),
            );
        } else if glide
            .target()
            .is_some_and(|target| target > (max * scale).round() + 0.5)
        {
            glide.jump((max * scale).round());
        }
        let drawn = glide.frame(&record, "side-tabs", faults, window, Map::new());
        handle.set_offset(gpui::point(handle.offset().x, px(-(drawn.round() / scale))));
        let kind = self.side.wheel.clone();
        let laid_after = self.side.scroll_laid.clone();
        list.on_scroll_wheel(move |event, _, _| {
            kind.set(Some(matches!(event.delta, gpui::ScrollDelta::Lines(_))));
        })
        .child(
            gpui::canvas(
                move |_, _, _| laid_after.set(Some(-f32::from(handle.offset().y))),
                |_, (), _, _| {},
            )
            .absolute()
            .size(px(0.0)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, command: &str) -> AgentTool {
        AgentTool {
            name: name.into(),
            command: command.into(),
            ..AgentTool::default()
        }
    }

    fn look(program: Option<&str>, at_shell: bool, input: &str, waiting: bool) -> PaneLook {
        PaneLook {
            program: program.map(str::to_owned),
            at_shell,
            exited: input == "exited",
            asks: waiting,
            ..PaneLook::default()
        }
    }

    #[test]
    fn escaping_replaces_controls_and_bidirectional_marks() {
        let text = "a\u{1b}b\u{7}c\u{202e}d\u{2066}e\u{9f}f\u{7f}g";
        assert_eq!(
            escape(text),
            "a\u{fffd}b\u{fffd}c\u{fffd}d\u{fffd}e\u{fffd}f\u{fffd}g"
        );
        assert_eq!(escape("plain ~/git/boltty"), "plain ~/git/boltty");
    }

    #[test]
    fn a_running_command_stays_working_while_its_shell_is_in_front() {
        let tools = [tool("pi", "/tmp/fake/pi")];
        let read = |running: Option<bool>| {
            let mut info =
                serde_json::json!({"cwd": "", "exe": "/usr/bin/bash", "program": "bash"});
            if let Some(running) = running {
                info["command_running"] = running.into();
            }
            read_pane_look(Some(&info), None, None, false, &mut DiskLooks::default())
        };
        // A `while` loop between its `sleep`s: bash is in front, but its block is open.
        assert_eq!(
            state_of(&read(Some(true)), None, &tools, false),
            RowState::Working
        );
        // Back at the prompt, and with a server that does not say.
        assert_eq!(
            state_of(&read(Some(false)), None, &tools, false),
            RowState::Quiet
        );
        assert_eq!(state_of(&read(None), None, &tools, false), RowState::Quiet);
    }

    #[test]
    fn states_follow_the_program_and_the_last_block() {
        let tools = [tool("pi", "/tmp/fake/pi")];
        let at_prompt = look(Some("bash"), true, "waiting", true);
        assert_eq!(state_of(&at_prompt, None, &tools, false), RowState::Quiet);
        assert_eq!(
            state_of(&at_prompt, Some(&("false".into(), 1)), &tools, false),
            RowState::Failed(1)
        );
        assert_eq!(RowState::Failed(1).label(), "exit 1");
        assert_eq!(
            state_of(&at_prompt, Some(&("true".into(), 0)), &tools, false),
            RowState::Quiet
        );
        assert_eq!(
            state_of(&at_prompt, Some(&("pi --run x".into(), 0)), &tools, false),
            RowState::Done
        );
        let cat = look(Some("cat"), false, "waiting", true);
        assert_eq!(state_of(&cat, None, &tools, false), RowState::Waiting);
        assert_eq!(RowState::Waiting.label(), "needs you");
        // A full-screen program waiting for keys is idle, not asking; its bell asks.
        let vim = PaneLook {
            asks: asks(true, true, false),
            ..look(Some("nvim"), false, "waiting", true)
        };
        assert_eq!(state_of(&vim, None, &tools, false), RowState::Working);
        let vim_fault = PaneLook {
            asks: asks(true, true, true),
            ..vim.clone()
        };
        assert_eq!(state_of(&vim_fault, None, &tools, false), RowState::Waiting);
        let rang = look(Some("sleep"), false, "running", false);
        assert_eq!(state_of(&rang, None, &tools, true), RowState::Waiting);
        let busy = look(Some("sleep"), false, "running", false);
        assert_eq!(state_of(&busy, None, &tools, false), RowState::Working);
        let gone = look(Some("sleep"), false, "exited", false);
        assert_eq!(state_of(&gone, None, &tools, false), RowState::Quiet);
    }

    #[test]
    fn marks_name_agent_tools_and_nothing_else() {
        let tools = [
            tool("pi", "/tmp/fake/pi"),
            tool("Claude Code", "claude --x"),
        ];
        assert_eq!(mark_of(Some("pi"), &tools), ("\u{03c0}".into(), true));
        assert_eq!(mark_of(Some("claude"), &tools), ("C".into(), true));
        assert_eq!(mark_of(Some("bash"), &tools), ("shell".into(), false));
        assert_eq!(mark_of(None, &tools), ("shell".into(), false));
    }

    fn row(tab: usize, group: &str) -> Row {
        Row {
            tab,
            title: format!("t{tab}"),
            named: false,
            auto_title: format!("t{tab}"),
            tooltip: String::new(),
            auto_sub: false,
            changes: String::new(),
            sub: String::new(),
            branch: false,
            worktree: false,
            group: Some(group.into()),
            mark: SHELL_MARK.into(),
            agent: false,
            state: RowState::Quiet,
            needs_you: false,
            unread: false,
            panes: Vec::new(),
        }
    }

    #[test]
    fn sections_come_in_order_of_their_first_tab_with_other_last() {
        let (alpha, beta) = (
            Some(PathBuf::from("/s/alpha")),
            Some(PathBuf::from("/s/beta")),
        );
        let sections = sections_of(&[None, alpha.clone(), beta.clone(), alpha.clone()]);
        assert_eq!(
            sections,
            [(alpha, vec![1, 3]), (beta, vec![2]), (None, vec![0])]
        );
        assert!(sections_of(&[]).is_empty());
    }

    #[test]
    fn the_filter_matches_title_sub_and_group_ignoring_case() {
        let mut beta = row(0, "Beta");
        beta.sub = "main".into();
        assert!(beta.matches("bEtA"));
        assert!(beta.matches("mai"));
        assert!(!beta.matches("alpha"));
        assert!(beta.matches(""));
    }
}
