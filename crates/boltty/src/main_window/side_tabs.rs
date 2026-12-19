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
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use boltty_state::config::{AgentTool, LineStyle, TabGroups};
use boltty_state::{blocks::home_short, pane_input};
use gpui::{
    AnyElement, App, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, StatefulInteractiveElement, Styled, Task, Window,
    div, px, svg,
};
use serde_json::{Map, Value, json};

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
    pub(super) filter: String,
    /// Ctrl+A selected all of the filter's text: the next key replaces it, Backspace clears it.
    filter_selected: bool,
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
    pub(super) switch_filter: String,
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
    /// The projects and rows the window read for the frame being drawn, which the side view builds from.
    drawn_data: Option<(Vec<Section>, Vec<Row>)>,
    /// The key of what the rows last showed, for telling whether a frame reuses them (side_view.rs).
    cache_key: Option<u64>,
    /// Frames drawn so far, which the planted `side-tabs-uncached` and the cache check put in the key.
    cache_frames: u64,
    /// Something in the rows moved in their last build (a fold, the list's glide, a badge): they are drawn again in
    /// every frame until it stops, since where it is depends on the frame's time.
    cache_moving: bool,
    /// Where the side column was laid out last, so the pointer over it is part of the cache key.
    column_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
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
    let mut folds: BTreeMap<String, bool> =
        file.iter().filter_map(|(key, value)| value.as_bool().map(|open| (key.clone(), open))).collect();
    if let Some(own) = window.and_then(|id| file.get(id)).and_then(serde_json::Value::as_object) {
        folds.extend(own.iter().filter_map(|(key, value)| value.as_bool().map(|open| (key.clone(), open))));
    }
    folds
}

/// One project's group in the side column, in the order drawn: projects in the order of their first tab, Other last.
#[derive(Debug)]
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

    pub(super) fn new(field: FocusHandle) -> Self {
        SideTabs {
            folded: false,
            filter: String::new(),
            filter_selected: false,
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
            switch_filter: String::new(),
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
            drawn_data: None,
            cache_key: None,
            cache_frames: 0,
            cache_moving: false,
            column_bounds: std::rc::Rc::default(),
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
            .any(|((id, look), (other_id, other))| id != other_id || look.draws_other_than(other, tools))
}

impl PaneLook {
    /// Whether the row draws `other` differently. Every field counts as it is, except the foreground program: the row
    /// shows it only through its mark ([`mark_of`]), so a script whose front program flips between itself and `sleep`
    /// is "working" with the shell mark on every look and draws nothing new.
    fn draws_other_than(&self, other: &PaneLook, tools: &[AgentTool]) -> bool {
        let PaneLook {
            sub,
            branch,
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
        && program
            .as_deref()
            .is_none_or(|program| Some(program) == shell_name.as_deref() || SHELLS.contains(&program));
    let waiting = input.as_ref().is_some_and(|reply| reply["waiting"] == true);
    let alternate = input
        .as_ref()
        .is_some_and(|reply| reply["alternate_screen"] == true);
    // A full-screen program waiting for a key is idle, not asking (Y32); the planted `idle-needs-you` counts it.
    let idle_needs_you = crate::control_record::Faults::from_environment().idle_needs_you();
    PaneLook {
        sub: escape(&sub),
        branch: branch.is_some(),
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    /// The project tab `index` belongs to: its focused pane's, as the last look found it; None outside any project.
    /// The planted fault `group-by-name` keys projects by their folder's name, `tab-stuck-in-group` keeps the first
    /// project the pane was seen in.
    pub(super) fn tab_project(&self, index: usize) -> Option<PathBuf> {
        let focus = &self.workspace.groups.get(index)?.focus;
        let faults = self.kit.record().faults();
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
        let roots: Vec<PathBuf> = sections.iter().filter_map(|(key, _)| key.clone()).collect();
        let mut labels = boltty_state::project::labels(&roots).into_iter();
        let raw = self.kit.record().faults().label_raw();
        sections
            .into_iter()
            .map(|(key, tabs)| {
                let label = match &key {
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
        // Only the active tab's panes are drawn; the others fetch their screens only now and then (link.rs).
        let shown = self
            .workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.layout.leaves())
            .unwrap_or_default();
        for (id, pane) in &self.panes {
            let pane = pane.0.read(cx);
            pane.set_shown(shown.contains(id));
            let finished = pane.last_finished_id();
            if shown.contains(id) {
                self.side.finished_seen.insert(id.clone(), finished);
            } else {
                self.side
                    .finished_seen
                    .entry(id.clone())
                    .or_insert(finished);
            }
        }
        if let Some(group) = self.workspace.groups.get(self.workspace.active) {
            for id in group.layout.leaves() {
                if let Some(pane) = self.panes.get(&id) {
                    self.side.seen.insert(id, pane.0.read(cx).outputs());
                }
            }
            if self.side.active_pane.as_deref() != Some(group.focus.as_str()) {
                self.side.activation += 1;
                self.side
                    .activations
                    .insert(group.focus.clone(), self.side.activation);
                self.side.active_pane = Some(group.focus.clone());
                // The planted `refold-on-switch` folds every project but the shown tab's, as the column once did.
                if self.kit.record().faults().refold_on_switch() && !self.side.known.is_empty() {
                    self.side.open = BTreeSet::from([self.tab_project(self.workspace.active)]);
                }
            }
        }
        for group in &self.workspace.groups {
            if let Some(project) = self
                .status
                .side
                .get(&group.focus)
                .and_then(|look| look.project.clone())
            {
                self.side
                    .first_project
                    .entry(group.focus.clone())
                    .or_insert(project);
            }
        }
        self.agent_tabs_frame();
        self.side.unread_shown = self.unread_tabs(cx);
        self.meet_projects(cx);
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
            && (self.side_has_keyboard(window) || self.kit.record().faults().l_in_terminal())
        {
            let next = self
                .tools
                .lines
                .side_tabs
                .step(modifiers.shift, LineStyle::SIDE_TABS);
            self.store_settings(&vec![("side_tab_lines", Some(json!(next.name())))], cx);
            return true;
        }
        if !self.vertical() || !self.side.field.is_focused(window) {
            return false;
        }
        if modifiers.control
            && !modifiers.alt
            && !modifiers.shift
            && !modifiers.platform
            && keystroke.key == "a"
        {
            self.side.filter_selected = !self.side.filter.is_empty();
            cx.notify();
            return true;
        }
        if modifiers.control || modifiers.alt || modifiers.platform {
            return false;
        }
        let selected = std::mem::take(&mut self.side.filter_selected);
        match keystroke.key.as_str() {
            "escape" if !self.side.filter.is_empty() => self.side.filter.clear(),
            "backspace" => {
                if selected {
                    self.side.filter.clear();
                } else {
                    self.side.filter.pop();
                }
            }
            // Enter goes to the first match, opens its project and clears the field.
            "enter" if !self.side.filter.is_empty() => {
                let sections = self.project_sections(cx);
                let rows = self.side_rows(&sections, cx);
                let filter = self.side.filter.clone();
                let first = self
                    .side_plan(&sections, &rows, &filter)
                    .iter()
                    .find_map(|shown| shown.drawn.first().copied());
                self.side.filter.clear();
                if let Some(tab) = first {
                    let key = self.tab_project(tab);
                    if self.grouped() && self.side.open.insert(key) {
                        self.keep_folds();
                    }
                    // The change gives the keyboard to the tab's pane (after_change).
                    self.act(window, cx, move |this, _, _| this.select_tab(tab));
                }
            }
            "escape" | "tab" | "enter" => return false,
            _ => match keystroke.key_char.as_deref() {
                Some(text) if !text.is_empty() => {
                    if selected {
                        self.side.filter.clear();
                    }
                    self.side.filter.push_str(&escape(text));
                }
                _ => return false,
            },
        }
        cx.notify();
        true
    }

    /// Whether any drawn badge moves, and the window lets it: focused, with motion on.
    fn side_animates(&self, rows: &[&Row], window: &Window) -> bool {
        self.kit.motion() && window.is_window_active() && rows.iter().any(|row| row.state.moves())
    }

    /// After a frame that drew a moving badge: the next spinner step is drawn a step's time later. Nothing is
    /// scheduled while no badge moves, so an idle window draws no frames.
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
        let step = Duration::from_millis(u64::from(1000 / t::SPINNER_STEPS_PER_SECOND));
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
        (0..self.workspace.groups.len())
            .map(|index| {
                let focus = &self.workspace.groups[index].focus;
                let look = self.status.side.get(focus).cloned().unwrap_or_default();
                let (mark, agent) = match self.acp_session(focus) {
                    Some(session) => session_mark(session.name.as_deref(), &self.agent_programs),
                    None => mark_of(look.program.as_deref(), &self.agent_programs),
                };
                // Pane rows only for a tab with two or more panes (every tab under the planted `pane-rows-single`).
                let leaves = self.workspace.groups[index].layout.leaves();
                let least = if self.kit.record().faults().pane_rows_single() {
                    1
                } else {
                    2
                };
                let named = self.tab_named(index);
                let auto_title = self.tab_auto_title(index);
                // A named tab shows its automatic title on the second line while that is all the branch would say
                // (grouping on, and the branch is the project header's); else it keeps the branch and the automatic
                // title goes to the tooltip.
                let auto_sub = named
                    && grouped
                    && !self.kit.record().faults().second_line_branch()
                    && (!look.branch || look.project_branch.as_deref() == Some(look.sub.as_str()));
                let tooltip = if named && !auto_sub {
                    format!("Automatic title: {auto_title}")
                } else {
                    String::new()
                };
                let panes = if leaves.len() >= least {
                    leaves
                        .into_iter()
                        .map(|id| {
                            let title = if named && self.kit.record().faults().rename_names_panes()
                            {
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
                    group: grouped.then(|| {
                        sections
                            .iter()
                            .find(|section| section.tabs.contains(&index))
                            .map_or_else(|| OTHER_GROUP.to_owned(), |section| section.label.clone())
                    }),
                    sub: if auto_sub {
                        auto_title
                    } else {
                        look.sub.clone()
                    },
                    branch: look.branch,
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
        let Some(first) = self.workspace.groups.first().map(|group| group.layout.leaves()) else {
            return 0;
        };
        let reply = crate::request_log::exchange(&self.client, 3, "session_list", &serde_json::json!({}))
            .unwrap_or_default();
        reply["sessions"]
            .as_array()
            .and_then(|sessions| {
                sessions
                    .iter()
                    .position(|session| session["tab_id"].as_str().is_some_and(|id| first.iter().any(|leaf| leaf == id)))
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

    /// The tab whose row has the keyboard, if one does (F2 renames it).
    pub(super) fn side_keyboard_tab(&self, window: &Window) -> Option<usize> {
        let (screen, id, _) = self.kit.focused_control(window)?;
        (screen == SCREEN && (FIRST_ROW_ID..FIRST_CLOSE_ID).contains(&id))
            .then(|| (id - FIRST_ROW_ID) as usize)
    }

    fn side_has_keyboard(&self, window: &Window) -> bool {
        self.kit
            .focused_control(window)
            .is_some_and(|(screen, id, _)| {
                screen == SCREEN
                    && ((FIRST_ROW_ID..FIRST_CLOSE_ID).contains(&id)
                        || (FIRST_PANE_ID..FIRST_PANE_ID + MAX_PANE_ROWS).contains(&id)
                        || (FIRST_HEAD_ID..FIRST_HEAD_ID + MAX_HEADS).contains(&id))
            })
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
            folds = file.iter().filter(|(_, value)| value.is_boolean()).map(|(k, v)| (k.clone(), v.clone())).collect();
        }
        for key in &self.side.known {
            folds.insert(fold_name(key), serde_json::Value::Bool(self.side.open.contains(key)));
        }
        match own {
            Some(id) => {
                // Only windows the server still lists keep their folds.
                if !self.windows.groups.is_empty() {
                    let live: Vec<&str> = self.windows.groups.iter().map(|group| group.id.as_str()).collect();
                    file.retain(|key, value| value.is_boolean() || key == id || live.contains(&key.as_str()));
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
        for section in self.project_sections(cx) {
            if !self.side.known.insert(section.key.clone()) {
                continue;
            }
            met = true;
            let kept = self
                .side
                .kept
                .as_ref()
                .and_then(|kept| kept.get(&fold_name(&section.key)).copied());
            if kept.unwrap_or(section.key == active) {
                self.side.open.insert(section.key);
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
        let mut fields = Map::new();
        fields.insert("project".into(), json!(section.label));
        fields.insert("folded".into(), json!(folded));
        fields.insert("terminals".into(), json!(section.tabs.len()));
        fields.insert(
            "editors".into(),
            json!(self.project_editors(&section.key, cx)),
        );
        fields.insert("needs_you".into(), json!(needs_you));
        fields.insert("count".into(), json!(count));
        let moving = self.side_is_moving(&super::side_drag::Moving::Project(section.key.clone()));
        fields.insert("moving".into(), json!(moving));
        // The main folder's branch (a worktree's tabs show their own).
        let branch = section
            .key
            .as_deref()
            .and_then(pane_input::git_branch)
            .map(|branch| escape(&branch));
        fields.insert("branch".into(), json!(branch));
        let record = self.kit.record();
        record.set_landmark_fields("side-tab-group", index, fields);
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
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                    .child(section.label.clone()),
            )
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
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                let key = press_key.clone();
                let label = press_label.clone();
                presser.update(cx, |this, cx| {
                    this.press_side_head(key, label, press_tabs, event.position, cx)
                });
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

    /// The side tabs in the window's body: their view, drawn from gpui's cache while what they show is unchanged
    /// (side_view.rs). What they show is read here, in the window's render, and hashed into the view's key.
    pub(super) fn side_column_cached(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use std::hash::Hasher as _;
        let data = self.side_data(cx);
        let faults = self.kit.record().faults();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.side_key(&data, window, cx, &mut hasher);
        let key = hasher.finish();
        self.side.drawn_data = Some(data);
        self.side.cache_frames += 1;
        let view = self.side_view.clone();
        let reused = self.side.cache_key == Some(key)
            && !self.side.cache_moving
            && !window.is_refreshing()
            && !window.is_view_dirty(view.entity_id());
        self.side.cache_key = Some(key);
        // The planted `side-tabs-uncached` draws the rows in every frame, as before the cache; the check draws them
        // too, and a frame that would have reused them checks what it drew.
        let mut given = key;
        if self.side.cache_moving {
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

    /// What the side tabs show beyond their rows' data, hashed with it into their view's cache key: everything their
    /// build reads that can change without the window being notified. The planted `side-cache-key-misses-state` leaves
    /// the rows' states out.
    fn side_key(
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
            "|{} {:?} {} {} {:?} {} {} {} {} {:?} {:?}",
            side.folded,
            side.filter,
            side.filter_selected,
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
        // How the rows' controls are drawn and recorded depends on the pointer over them (hover, measured where it
        // is), the keyboard's focus and whether the last input was a key (focus rings): all three are in the key.
        // The pointer counts only over the column, so a pointer resting over a pane leaves the rows cached.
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
        // A rename typed into a row, and the list's scroll (a wheel turn moves it without moving the pointer).
        let _ = write!(
            out,
            "|{} {:?} {:?} {:?}",
            self.rename_cache_key(),
            self.side.scroll.offset(),
            self.side.wheel.get(),
            self.side.scroll_laid.get()
        );
    }

    /// The rows as the side view builds them (side_view.rs): the column, with what its build leaves for later frames
    /// kept by the kit and the record, and the badges' next step scheduled.
    pub(super) fn side_column_drawn(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let record = self.kit.record().clone();
        let slot = super::side_view::SLOT;
        record.slot_begin(slot);
        self.kit.slot_begin(slot);
        self.side_places.clear();
        let moves = crate::motion::moves();
        let (column, animate) = self.side_column(window, cx);
        self.side.cache_moving = crate::motion::moves() != moves;
        self.kit.slot_end();
        record.slot_end(slot);
        self.side_schedule(animate, window, cx);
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
        let (sections, rows) = match self.side.drawn_data.take() {
            Some(data) => data,
            None => self.side_data(cx),
        };
        let filter = self.side.filter.clone();
        let plan = self.side_plan(&sections, &rows, &filter);
        let drawn: Vec<&Row> = plan
            .iter()
            .flat_map(|shown| shown.drawn.iter().map(|&tab| &rows[tab]))
            .collect();
        let animate = self.side_animates(&drawn, window);
        let folded = self.side_folded();
        // Each tab's number for Ctrl+1..9, in the list's order with folded tabs counted; shown while Ctrl is held and
        // the window has the keyboard (a release while it had not never arrives).
        let order = self.list_order(&sections, &plan);
        let numbers_shown = self.side.ctrl_held && window.is_window_active() && !folded;
        let number_of = |tab: usize| {
            order
                .iter()
                .position(|&other| other == tab)
                .map(|place| place + 1)
                .filter(|&number| number <= 9)
        };
        let tree = self.grouped() && !folded;
        let width = self.side_width();
        let pad_x = if folded {
            t::SPACE_6
        } else {
            t::SIDE_COLUMN_PADDING
        };
        let inner = width - 2.0 * pad_x;
        let record = self.kit.record().clone();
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
        // What the list holds, for the drags and keys that move tabs.
        self.side.laid = plan
            .iter()
            .map(|shown| super::side_drag::Laid {
                key: shown
                    .section
                    .map(|place| sections[place].key.clone())
                    .unwrap_or_default(),
                head: shown.head,
                open: shown.open,
                tabs: shown.drawn.clone(),
            })
            .collect();
        let refocus = self.side.refocus.take();
        self.side.head_keys.clear();
        let (mut row_count, mut group_count, mut pane_count) = (0_u32, 0_u32, 0_u32);
        // The drawn tab rows so far: a row's place among the controls of its group.
        let mut drawn_rows = 0_usize;
        let mut nodes: Vec<tree_lines::Node> = Vec::new();
        // The node Trace routes to: the shown tab's focused pane row, else its tab row, else its project's header.
        let mut current: Option<(usize, u8)> = None;
        let shown_tab = self.workspace.active;
        let mut numbered = BTreeSet::new();
        for shown in &plan {
            let mut head_node = None;
            let section = shown.section.map(|place| &sections[place]);
            // A project's header folds its rows open and shut: the rows slide, clipped, the chevron turns.
            let fold_key = section
                .filter(|_| !folded && shown.head)
                .map(|section| format!("side-tab-group:{}", section.label));
            let fold = fold_key
                .as_ref()
                .map(|key| self.fold_motion(key, shown.open, true, window));
            let moving = fold.is_some_and(|fold| fold.moving);
            // While a fold moves its project's rows are all drawn, in their order, those it hides too.
            let drawn_tabs: Vec<usize> = if moving {
                let mut all: Vec<usize> =
                    shown.drawn.iter().chain(&shown.hidden).copied().collect();
                all.sort_unstable();
                all.dedup();
                all
            } else {
                shown.drawn.clone()
            };
            let stretched = moving && self.kit.record().faults().is("fold-stretches");
            ROW_SQUASH.with(|squash| {
                squash.set(if stretched {
                    fold.map_or(1.0, |fold| fold.share)
                } else {
                    1.0
                })
            });
            let mut section_rows: Vec<AnyElement> = Vec::new();
            if let Some(section) = section.filter(|_| !folded && shown.head) {
                let slots = (tree_lines::Slot::default(), tree_lines::Slot::default());
                if refocus == Some(super::side_drag::Refocus::Head(section.key.clone())) {
                    let place = drawn_rows;
                    cx.defer_in(window, move |this, window, cx| {
                        this.kit.focus_in_group(SCREEN, ROWS, place, window, cx);
                    });
                }
                self.side.head_keys.push(section.key.clone());
                let head = self.side_group_head(
                    section,
                    (
                        shown,
                        fold.filter(|fold| fold.moving)
                            .map(super::fades::FoldLook::turn),
                    ),
                    !filter.is_empty(),
                    group_count,
                    slots.clone(),
                    inner,
                    window,
                    cx,
                );
                // The header is a control of the rows' group: the rows after it count it in their places.
                drawn_rows += 1;
                list = list.child(head);
                group_count += 1;
                if tree {
                    let mut fields = Map::new();
                    fields.insert("id".into(), json!(format!("p:{}", section.label)));
                    fields.insert("kind".into(), json!("project"));
                    fields.insert("project".into(), json!(section.label));
                    head_node = Some(nodes.len());
                    if section.tabs.contains(&shown_tab) && current.is_none_or(|(_, rank)| rank < 1)
                    {
                        current = Some((nodes.len(), 1));
                    }
                    nodes.push(tree_lines::Node {
                        parent: None,
                        level: 0,
                        branch: true,
                        row: slots.0,
                        anchor: slots.1,
                        fields,
                    });
                }
            }
            for row in drawn_tabs.iter().map(|&tab| &rows[tab]) {
                let slots = (tree_lines::Slot::default(), tree_lines::Slot::default());
                let number = number_of(row.tab).filter(|_| numbers_shown);
                if let Some(number) = number {
                    numbered.insert(number);
                }
                if refocus == Some(super::side_drag::Refocus::Tab(row.tab)) {
                    let place = drawn_rows;
                    cx.defer_in(window, move |this, window, cx| {
                        this.kit.focus_in_group(SCREEN, ROWS, place, window, cx);
                    });
                }
                section_rows.push(self.side_row(
                    row,
                    row_count,
                    inner,
                    animate,
                    (slots.clone(), number, drawn_rows),
                    window,
                    cx,
                ));
                row_count += 1;
                drawn_rows += 1;
                let tab_node = nodes.len();
                if tree {
                    let mut fields = Map::new();
                    fields.insert("id".into(), json!(format!("t:{}", row.tab)));
                    fields.insert("kind".into(), json!("tab"));
                    fields.insert("project".into(), json!(row.group));
                    fields.insert("tab".into(), json!(row.tab));
                    if row.tab == shown_tab && current.is_none_or(|(_, rank)| rank < 2) {
                        current = Some((tab_node, 2));
                    }
                    nodes.push(tree_lines::Node {
                        parent: head_node,
                        level: 1,
                        branch: !row.panes.is_empty(),
                        row: slots.0,
                        anchor: slots.1,
                        fields,
                    });
                }
                let focus = &self.workspace.groups[row.tab].focus;
                for (pane, title) in &row.panes {
                    let slots = (tree_lines::Slot::default(), tree_lines::Slot::default());
                    let focused = pane == focus;
                    section_rows.push(self.side_pane_row(
                        row.tab,
                        (pane, title),
                        focused,
                        pane_count,
                        inner,
                        slots.clone(),
                        cx,
                        window,
                    ));
                    pane_count += 1;
                    if tree {
                        let mut fields = Map::new();
                        fields.insert("id".into(), json!(format!("pane:{pane}")));
                        fields.insert("kind".into(), json!("pane"));
                        fields.insert("project".into(), json!(row.group));
                        fields.insert("tab".into(), json!(row.tab));
                        fields.insert("pane".into(), json!(pane));
                        if row.tab == shown_tab && focused {
                            current = Some((nodes.len(), 3));
                        }
                        nodes.push(tree_lines::Node {
                            parent: Some(tab_node),
                            level: 2,
                            branch: false,
                            row: slots.0,
                            anchor: slots.1,
                            fields,
                        });
                    }
                }
            }
            // A project's rows under its header lie in a column of their own, clipped while the header folds them.
            match (fold_key, fold) {
                (Some(key), Some(fold)) if !section_rows.is_empty() => {
                    list = list.child(super::fades::fold_rows(
                        key,
                        fold,
                        section_rows,
                        t::SPACE_2,
                        stretched,
                    ));
                }
                _ => list = list.children(section_rows),
            }
            ROW_SQUASH.with(|squash| squash.set(1.0));
            // A folded project's rows are written with an empty box, so the record still says where each tab is.
            for row in shown
                .hidden
                .iter()
                .filter(|tab| !drawn_tabs.contains(tab))
                .map(|&tab| &rows[tab])
            {
                record.landmark_absent("side-tab-row", row_count);
                let mut fields = row_fields(row);
                fields.insert("clients".into(), json!(self.tab_clients(row.tab)));
                fields.insert("started_from".into(), json!(self.tab_started_from(row.tab)));
                fields.insert("grant".into(), json!(self.tab_grant(row.tab)));
                fields.insert("marks".into(), self.session_marks_field(row.tab));
                record.set_landmark_fields("side-tab-row", row_count, fields);
                row_count += 1;
            }
        }
        for index in row_count..self.side.most_rows {
            record.landmark_absent("side-tab-row", index);
        }
        for index in group_count..self.side.most_groups {
            record.landmark_absent("side-tab-group", index);
        }
        for index in pane_count..self.side.most_panes {
            record.landmark_absent("side-pane-row", index);
        }
        let node_count = nodes.len() as u32;
        for index in node_count..self.side.most_nodes {
            record.landmark_absent(NODES, index);
        }
        for number in (1..=9_usize).filter(|number| !numbered.contains(number)) {
            record.landmark_absent("tab-number", number as u32);
        }
        self.side.most_rows = self.side.most_rows.max(row_count);
        self.side.most_groups = self.side.most_groups.max(group_count);
        self.side.most_panes = self.side.most_panes.max(pane_count);
        self.side.most_nodes = self.side.most_nodes.max(node_count);
        // The lines under the rows, and the style drawn now.
        let looks = self.tools.lines;
        let faults = self.kit.record().faults();
        // Cards and Off draw no lines (the planted `cards-draw-lines` and `off-draws-lines` draw Git graph's), and
        // Cards records no tree nodes.
        let style = match looks.side_tabs {
            _ if !tree => LineStyle::Off,
            LineStyle::Cards if faults.cards_draw_lines() => LineStyle::Graph,
            LineStyle::Off if faults.off_draws_lines() => LineStyle::Graph,
            other => other,
        };
        let nodes = if looks.side_tabs == LineStyle::Cards && !faults.cards_draw_lines() {
            for index in 0..self.side.most_nodes {
                record.landmark_absent(NODES, index);
            }
            Vec::new()
        } else {
            nodes
        };
        let mut drawn_style = Map::new();
        drawn_style.insert("style".into(), json!(looks.side_tabs.name()));
        let current_hidden = current.is_some_and(|(_, rank)| rank < 2);
        // The planted `trace-route-missing` gives Trace nothing to route to.
        let current = current.filter(|_| !faults.trace_route_missing());
        list = list
            .child(tree_lines::lines(tree_lines::Lines {
                nodes,
                style,
                current: current.map(|(node, _)| node),
                current_hidden,
                colours: looks.colours,
                landmark: NODES,
                record: record.clone(),
                faults: tree_lines::Faults {
                    colour_off_by_level: faults.lines_wrong_level_colour(),
                    full_opacity: faults.lines_full_opacity(),
                    guide_whole_pixel: faults.guide_off_half_pixel(),
                    turn_radius_4: faults.turn_radius_4(),
                    ..tree_lines::Faults::default()
                },
            }))
            .child(record.landmark_with_fields("side-tab-lines", 0, drawn_style));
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
            .children(self.host_line())
            .child(self.side_head(inner, window, cx))
            // The list's visible box, under the filter: where a drag scrolls it at an edge (side_drag.rs).
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(list)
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
            let filter = self.side.filter.clone();
            let typing = self.side.field.is_focused(window);
            let colors = &self.colors;
            let text = if filter.is_empty() {
                div()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(FILTER_PLACEHOLDER)
            } else {
                div()
                    .text_color(paint(colors.foreground, 1.0))
                    .child(filter.clone())
            }
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis();
            let caret = typing.then(|| {
                div()
                    .flex_none()
                    .w(px(t::hairline(window.scale_factor())))
                    .h(px(t::CARET_HEIGHT))
                    .bg(paint(colors.foreground, 1.0))
            });
            let mut line = div()
                .flex()
                .items_center()
                .w_full()
                .text_size(px(t::TEXT_UI));
            line = if filter.is_empty() {
                line.children(caret).child(text)
            } else {
                line.child(text).children(caret)
            };
            let field = Control::new(Kind::Field, FILTER_ID, FILTER_PLACEHOLDER)
                .icon(Icon::Search)
                .focus(self.side.field.clone())
                .height(t::SIDE_FILTER_HEIGHT)
                // Room for the buttons beside it: new tab, the arrow beside it, and the line style picker when grouped.
                .width(
                    inner
                        - (t::SPACE_4 + t::ICON_BUTTON_HEIGHT_BAR)
                            * if self.grouped() { 3.0 } else { 2.0 },
                )
                .field_text(filter)
                .content(line);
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
        marks: ((tree_lines::Slot, tree_lines::Slot), Option<usize>, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ((row_slot, anchor_slot), number, drawn_place) = marks;
        let index = row.tab;
        let active = index == self.workspace.active;
        let folded = self.side_folded();
        // The Cards style: the shown tab's project's tabs are cards, other projects' tabs one line each.
        let cards = self.grouped() && !folded && self.tools.lines.side_tabs == LineStyle::Cards;
        let card = cards && self.tab_project(index) == self.tab_project(self.workspace.active);
        let one_line = cards && !card;
        let id = FIRST_ROW_ID + index as u32;
        let colors = &self.colors;
        let mut fields = row_fields(row);
        fields.insert("clients".into(), json!(self.tab_clients(row.tab)));
        fields.insert("started_from".into(), json!(self.tab_started_from(row.tab)));
        fields.insert("grant".into(), json!(self.tab_grant(row.tab)));
        fields.insert("marks".into(), self.session_marks_field(row.tab));
        fields.insert("moving".into(), json!(self.side_row_moving(index)));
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
            fields.insert(
                "branch_drawn".into(),
                json!(if row.branch { sub_text.as_str() } else { "" }),
            );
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
                            let pane = self.workspace.groups[index].focus.clone();
                            move |_, window, cx| {
                                // A click on the count opens the Changes tool; it does not also select the tab.
                                cx.stop_propagation();
                                let pane = pane.clone();
                                opener.update(cx, |this, cx| {
                                    this.open_changes_tool(&pane, window, cx)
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
                    this.kit
                        .focus_in_group(SCREEN, ROWS, drawn_place, window, cx);
                });
            });
        if !row.tooltip.is_empty() {
            control = control.tooltip(row.tooltip.clone());
        }
        if !folded {
            let leaves = self.workspace.groups[index].layout.leaves();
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
                let leaves = leaves.clone();
                closer.update(cx, |this, cx| {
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
            .child(
                self.kit
                    .record()
                    .landmark_with_fields("side-tab-row", place, fields),
            )
            .into_any_element()
    }

    /// The number Ctrl+`number` goes to this tab with, over the row's right end while Ctrl is held.
    fn tab_number(&self, number: usize, tab: usize) -> AnyElement {
        let colors = &self.colors;
        let mut fields = Map::new();
        fields.insert("tab".into(), json!(tab));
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
                    .rounded_surface(self.kit.record(), "tab-number", t::TAB_NUMBER_RADIUS)
                    .border(px(t::BORDER_WIDTH))
                    .border_color(paint(colors.border, 1.0))
                    .bg(paint(colors.card, 1.0))
                    .font_family(t::TERMINAL_FONT_FAMILY)
                    .text_size(px(t::TAB_NUMBER_TEXT))
                    .text_color(paint(colors.foreground, 1.0))
                    .child(number.to_string())
                    .child(self.kit.record().landmark_with_fields(
                        "tab-number",
                        number as u32,
                        fields,
                    )),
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
                        .focus_in_group(SCREEN, PANES, place as usize, window, cx);
                });
            });
        let mut fields = Map::new();
        fields.insert("tab".into(), json!(tab));
        fields.insert("pane".into(), json!(pane));
        fields.insert("focused".into(), json!(focused));
        fields.insert("changes".into(), json!(changes));
        fields.insert("moving".into(), json!(self.side_row_moving(tab)));
        let mut holder = div()
            .relative()
            .flex_none()
            .child(self.kit.build(SCREEN, control, window, cx))
            .child(tree_lines::measure(row_slot))
            // A tab's pane rows go with it when it is dragged.
            .child(self.side_places.tab(tab))
            .child(
                self.kit
                    .record()
                    .landmark_with_fields("side-pane-row", place, fields),
            );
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
            self.side.epoch.elapsed().as_secs_f32() * 1000.0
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
            acp_command: None,
            resume_command: None,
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
            let mut info = serde_json::json!({"cwd": "", "exe": "/usr/bin/bash", "program": "bash"});
            if let Some(running) = running {
                info["command_running"] = running.into();
            }
            read_pane_look(Some(&info), None, None, false, &mut DiskLooks::default())
        };
        // A `while` loop between its `sleep`s: bash is in front, but its block is open.
        assert_eq!(state_of(&read(Some(true)), None, &tools, false), RowState::Working);
        // Back at the prompt, and with a server that does not say.
        assert_eq!(state_of(&read(Some(false)), None, &tools, false), RowState::Quiet);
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
