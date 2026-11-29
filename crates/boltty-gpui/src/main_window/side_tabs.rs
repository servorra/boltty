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
//! What a row shows comes from the window's once-a-second look at the server ([`read_pane_look`]: one
//! `terminal_info` and one `input_state` per tab's focused pane) and from the pane's own command blocks. Titles,
//! branches, folders, project labels and program names come from the file system and from programs, so every piece
//! of them is escaped ([`escape`]) before it is drawn or recorded.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use boltty::config::{AgentTool, TabGroups};
use boltty_api::Client;
use boltty_state::{blocks::home_short, pane_input};
use gpui::{
    AnyElement, App, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, StatefulInteractiveElement, Styled, Task, Window, div, px, svg,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, NEW_TAB_ID, SCREEN};
use crate::{
    control_look::{paint, with_alpha},
    controls::{Control, Group, Kind, interface_font},
    icons::Icon,
    request_log, tokens as t,
};

/// Control ids: the filter field, then a row per tab and a close button per tab, by the tab's index.
const FILTER_ID: u32 = 6990;
const FIRST_ROW_ID: u32 = 7000;
const FIRST_CLOSE_ID: u32 = 8000;
const ROWS: Group = Group::vertical("side-tabs");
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

/// What the window keeps for the side column between frames.
pub(super) struct SideTabs {
    /// Folded into the rail of icons.
    pub(super) folded: bool,
    filter: String,
    field: FocusHandle,
    /// Each pane's count of output screens when its tab was last the active one.
    seen: HashMap<String, u64>,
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
    activations: HashMap<String, u64>,
    activation: u64,
    /// The first project each pane was seen in (for the planted fault `tab-stuck-in-group`).
    first_project: HashMap<String, PathBuf>,
    /// What is typed in the open project switcher's filter.
    pub(super) switch_filter: String,
}

/// One project's group in the side column, in the order drawn: projects in the order of their first tab, Other last.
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
    pub(super) fn new(field: FocusHandle) -> Self {
        SideTabs {
            folded: false,
            filter: String::new(),
            field,
            seen: HashMap::new(),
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
        }
    }
}

/// What the look at the server found for one tab's focused pane.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PaneLook {
    /// The git branch of the pane's folder, or the folder shortened with `~`; escaped.
    sub: String,
    /// Whether `sub` is a branch.
    branch: bool,
    /// The project the folder is in (its work tree's canonical top folder); None outside any.
    project: Option<PathBuf>,
    /// The foreground program, when the server could tell.
    program: Option<String>,
    /// The foreground program is the pane's shell (or unknown).
    at_shell: bool,
    /// The server's input state (`running`, `waiting`, `exited`), when it answered.
    input: Option<String>,
    waiting: bool,
    /// The program rang the bell since the last key typed into the pane.
    bell: bool,
    /// The program draws on the alternate screen (an editor, a pager, htop).
    alternate: bool,
    /// Bells rung and notifications sent by the program so far (the server's count).
    attention: u64,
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

/// The pane's look for the side column, from its `terminal_info` reply (asked once for the chips and the column)
/// and one `input_state` request.
pub(super) fn read_pane_look(
    client: &Client,
    id: &str,
    info: Option<&Value>,
    home: Option<&str>,
) -> PaneLook {
    let info = info.cloned().unwrap_or_default();
    let cwd = info["cwd"].as_str().unwrap_or_default();
    let branch = (!cwd.is_empty())
        .then(|| pane_input::git_branch(Path::new(cwd)))
        .flatten();
    let sub = match &branch {
        Some(branch) => branch.clone(),
        None if cwd.is_empty() => String::new(),
        None => home_short(cwd, home),
    };
    let project = (!cwd.is_empty())
        .then(|| boltty_state::project::project_of(Path::new(cwd)))
        .flatten();
    let program = info["program"].as_str().map(str::to_owned);
    let shell_name = info["exe"]
        .as_str()
        .and_then(|exe| Path::new(exe).file_name())
        .map(|name| name.to_string_lossy().into_owned());
    let at_shell = program
        .as_deref()
        .is_none_or(|program| Some(program) == shell_name.as_deref() || SHELLS.contains(&program));
    let input = request_log::exchange(client, 4, "input_state", &json!({"tab_id": id})).ok();
    PaneLook {
        sub: escape(&sub),
        branch: branch.is_some(),
        project,
        program,
        at_shell,
        input: input
            .as_ref()
            .and_then(|reply| reply["state"].as_str().map(str::to_owned)),
        waiting: input.as_ref().is_some_and(|reply| reply["waiting"] == true),
        bell: input.as_ref().is_some_and(|reply| reply["bell"] == true),
        alternate: input
            .as_ref()
            .is_some_and(|reply| reply["alternate_screen"] == true),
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
fn program_of(command: &str) -> Option<&str> {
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
    idle_needs_you: bool,
    called: bool,
) -> RowState {
    if look.input.as_deref() == Some("exited") {
        return RowState::Quiet;
    }
    if called {
        return RowState::Waiting;
    }
    if !look.at_shell {
        let asks = look.waiting && (!look.alternate || idle_needs_you);
        return if asks {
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
struct Row {
    tab: usize,
    title: String,
    sub: String,
    branch: bool,
    /// The label of the row's project group, `Other` outside any project; None with tab_groups none.
    group: Option<String>,
    mark: String,
    agent: bool,
    state: RowState,
    unread: bool,
}

impl Row {
    fn matches(&self, filter: &str) -> bool {
        if filter.is_empty() {
            return true;
        }
        let filter = filter.to_lowercase();
        [Some(&self.title), Some(&self.sub), self.group.as_ref()]
            .into_iter()
            .flatten()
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
    fields.insert("mark".into(), json!(row.mark));
    fields.insert("agent".into(), json!(row.agent));
    fields.insert("state".into(), json!(row.state.name()));
    fields.insert("state_label".into(), json!(row.state.label()));
    fields.insert("unread".into(), json!(row.unread));
    fields.insert("group".into(), json!(row.group));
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
        let sections = sections_of(&projects);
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
                    .filter(|&&tab| self.tab_state(tab, cx) == RowState::Waiting)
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

    /// The active project's top folder while grouping per project; None with grouping off or in Other.
    pub(super) fn active_project_root(&self) -> Option<PathBuf> {
        self.grouped()
            .then(|| self.tab_project(self.workspace.active))
            .flatten()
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
        self.tab_style == boltty::config::TabStyle::Vertical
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
        use boltty::config::TabStyle;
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
        state_of(
            look,
            last.as_ref(),
            &self.agent_programs,
            faults.idle_needs_you(),
            called,
        )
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
    }

    /// Keys while the filter field has the keyboard: typed text, Backspace, and Escape, which clears the field (and
    /// once it is empty gives the keyboard back to the pane, as Escape does from any control). True when taken.
    pub(super) fn side_filter_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.vertical() || !self.side.field.is_focused(window) {
            return false;
        }
        let keystroke = &event.keystroke;
        let modifiers = &keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return false;
        }
        match keystroke.key.as_str() {
            "escape" if !self.side.filter.is_empty() => self.side.filter.clear(),
            "backspace" => {
                self.side.filter.pop();
            }
            "escape" | "tab" | "enter" => return false,
            _ => match keystroke.key_char.as_deref() {
                Some(text) if !text.is_empty() => {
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
                Row {
                    tab: index,
                    title: self.tab_title(index),
                    group: grouped.then(|| {
                        sections
                            .iter()
                            .find(|section| section.tabs.contains(&index))
                            .map_or_else(|| OTHER_GROUP.to_owned(), |section| section.label.clone())
                    }),
                    sub: look.sub.clone(),
                    branch: look.branch,
                    mark,
                    agent,
                    state: self.tab_state(index, cx),
                    unread: self.side.unread_shown.contains(&index),
                }
            })
            .collect()
    }

    /// What the column shows, in order: each project section (its index in `sections`, None with grouping off) with
    /// the tabs drawn under it and the tabs folded away. Grouped, only the active tab's project shows its rows; with
    /// grouping off every tab is drawn (only the active project's under the planted fault `off-still-filters`).
    fn side_plan(&self, sections: &[Section]) -> Vec<(Option<usize>, Vec<usize>, Vec<usize>)> {
        let active = self.tab_project(self.workspace.active);
        if self.grouped() {
            return sections
                .iter()
                .enumerate()
                .map(|(place, section)| {
                    let open = section.key == active;
                    let (drawn, folded): (Vec<usize>, Vec<usize>) =
                        section.tabs.iter().copied().partition(|_| open);
                    (Some(place), drawn, folded)
                })
                .collect();
        }
        let filters = self.kit.record().faults().off_still_filters();
        let (drawn, folded): (Vec<usize>, Vec<usize>) = (0..self.workspace.groups.len())
            .partition(|&tab| !filters || self.tab_project(tab) == active);
        vec![(None, drawn, folded)]
    }

    /// How many open editor tabs show a file of project `key` (None: Other).
    fn project_editors(&self, key: &Option<PathBuf>, cx: &App) -> usize {
        self.editor_files(cx)
            .iter()
            .filter(|file| file.parent().and_then(boltty_state::project::project_of) == *key)
            .count()
    }

    /// A project's header: its label, and at the right how many of its tabs need you (folded, how many tabs it has
    /// when none does). Its landmark carries the label and the project's counts.
    fn side_group_head(&self, section: &Section, folded: bool, index: u32, cx: &App) -> AnyElement {
        let colors = &self.colors;
        let needs_you = if folded && self.kit.record().faults().folded_hides_needs() {
            0
        } else {
            section.needs_you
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
        let record = self.kit.record();
        record.set_landmark_fields("side-tab-group", index, fields);
        let count = if needs_you > 0 {
            Some((format!("{needs_you} needs you"), colors.agent))
        } else {
            folded.then(|| (section.tabs.len().to_string(), colors.muted_foreground))
        };
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(t::SPACE_4))
            .px(px(t::SPACE_8))
            .pt(px(t::SPACE_8))
            .pb(px(t::SPACE_4))
            .text_size(px(t::SIDE_GROUP_TEXT))
            .text_color(paint(colors.muted_foreground, 1.0))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(section.label.clone()),
            )
            .children(count.map(|(text, ink)| {
                div()
                    .ml_auto()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(paint(ink, 1.0))
                    .child(text)
            }))
            .child(record.landmark_with_text("side-tab-group", index, section.label.clone()))
            .into_any_element()
    }

    /// The side column, and whether one of its badges moves (so the window draws its next step).
    pub(super) fn side_column(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, bool) {
        let sections = if self.grouped() {
            self.project_sections(cx)
        } else {
            Vec::new()
        };
        let rows = self.side_rows(&sections, cx);
        let plan = self.side_plan(&sections);
        let filter = self.side.filter.clone();
        let drawn: Vec<&Row> = plan
            .iter()
            .flat_map(|(_, drawn, _)| drawn.iter().map(|&tab| &rows[tab]))
            .filter(|row| row.matches(&filter))
            .collect();
        let animate = self.side_animates(&drawn, window);
        let active = self.tab_project(self.workspace.active);
        let folded = self.side_folded();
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
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(t::SPACE_2))
            // One focus ring's width of room inside the clip, so a focused row's ring is drawn whole.
            .m(px(-t::FOCUS_RING_WIDTH))
            .p(px(t::FOCUS_RING_WIDTH))
            .overflow_y_scroll();
        let (mut row_count, mut group_count) = (0_u32, 0_u32);
        for (section, shown, folded_away) in &plan {
            if let Some(section) = section.map(|place| &sections[place]).filter(|_| !folded) {
                let head = self.side_group_head(section, section.key != active, group_count, cx);
                list = list.child(head);
                group_count += 1;
            }
            for row in shown.iter().map(|&tab| &rows[tab]) {
                if !row.matches(&filter) {
                    continue;
                }
                list = list.child(self.side_row(row, row_count, inner, animate, window, cx));
                row_count += 1;
            }
            // A folded project's rows are written with an empty box, so the record still says where each tab is.
            for row in folded_away.iter().map(|&tab| &rows[tab]) {
                record.landmark_absent("side-tab-row", row_count);
                record.set_landmark_fields("side-tab-row", row_count, row_fields(row));
                row_count += 1;
            }
        }
        for index in row_count..self.side.most_rows {
            record.landmark_absent("side-tab-row", index);
        }
        for index in group_count..self.side.most_groups {
            record.landmark_absent("side-tab-group", index);
        }
        self.side.most_rows = self.side.most_rows.max(row_count);
        self.side.most_groups = self.side.most_groups.max(group_count);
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
            .child(self.side_head(inner, window, cx))
            .child(list)
            .child(record.landmark("side-tabs", 0));
        (column.into_any_element(), animate)
    }

    /// The filter field and the new-tab button; folded, the button alone.
    fn side_head(&self, inner: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let new_tab = Control::new(Kind::IconButton, NEW_TAB_ID, "New tab")
            .icon(Icon::Plus)
            .on_click(move |window, cx| {
                this.update(cx, |this, cx| this.act(window, cx, Self::new_tab));
            });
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
                .width(inner - t::SPACE_4 - t::ICON_BUTTON_HEIGHT_BAR)
                .field_text(filter)
                .content(line);
            head = head.child(self.kit.build(SCREEN, field, window, cx));
        }
        head.child(self.kit.build(SCREEN, new_tab, window, cx))
            .into_any_element()
    }

    /// One tab's row, `place`-th on screen, `width` wide.
    fn side_row(
        &self,
        row: &Row,
        place: u32,
        width: f32,
        animate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let index = row.tab;
        let active = index == self.workspace.active;
        let folded = self.side_folded();
        let id = FIRST_ROW_ID + index as u32;
        let colors = &self.colors;
        let icon = self.session_icon(row, active, animate);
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
                );
            let sub_icon = if row.branch {
                Icon::Branch
            } else {
                Icon::Folder
            };
            let mut sub = div()
                .flex()
                .items_center()
                .gap(px(t::SPACE_4))
                .min_w_0()
                .font_family(t::TERMINAL_FONT_FAMILY)
                .text_size(px(t::SIDE_SUB_TEXT))
                .text_color(paint(colors.muted_foreground, 1.0));
            if !row.sub.is_empty() {
                sub = sub
                    .child(
                        svg()
                            .flex_none()
                            .data(sub_icon.svg())
                            .size(px(t::SIDE_SUB_ICON_SIZE))
                            .text_color(paint(colors.muted_foreground, 1.0)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(row.sub.clone()),
                    );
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
            content = content.px(px(t::SPACE_8)).child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(t::SPACE_2))
                    .child(title)
                    .child(sub),
            );
        }
        let this = cx.entity();
        let mut control = Control::new(Kind::ListRow, id, row.title.clone())
            .tab_row()
            .group(ROWS)
            .checked(active)
            .height(t::SIDE_TAB_ROW_HEIGHT)
            .width(width)
            .content(content)
            .on_click(move |window, cx| {
                this.update(cx, |this, cx| {
                    this.act(window, cx, move |this, _, _| this.select_tab(index));
                });
            });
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
                    this.act(window, cx, move |this, _, _| this.close_terminals(&leaves));
                });
            });
            control = control.trailing(self.kit.build(SCREEN, close, window, cx));
        }
        let fields = row_fields(row);
        div()
            .relative()
            .flex_none()
            .child(self.kit.build(SCREEN, control, window, cx))
            .child(
                self.kit
                    .record()
                    .landmark_with_fields("side-tab-row", place, fields),
            )
            .into_any_element()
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
            .rounded(px(t::RADIUS_MEDIUM))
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
        Some(
            div()
                .relative()
                .flex_none()
                .size(px(t::TAB_DOT_SIZE))
                .rounded_full()
                .bg(paint(colour, 1.0))
                .child(record.landmark_with_fields("tab-dot", index as u32, fields))
                .into_any_element(),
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
        }
    }

    fn look(program: Option<&str>, at_shell: bool, input: &str, waiting: bool) -> PaneLook {
        PaneLook {
            program: program.map(str::to_owned),
            at_shell,
            input: Some(input.into()),
            waiting,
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
    fn states_follow_the_program_and_the_last_block() {
        let tools = [tool("pi", "/tmp/fake/pi")];
        let at_prompt = look(Some("bash"), true, "waiting", true);
        assert_eq!(
            state_of(&at_prompt, None, &tools, false, false),
            RowState::Quiet
        );
        assert_eq!(
            state_of(&at_prompt, Some(&("false".into(), 1)), &tools, false, false),
            RowState::Failed(1)
        );
        assert_eq!(RowState::Failed(1).label(), "exit 1");
        assert_eq!(
            state_of(&at_prompt, Some(&("true".into(), 0)), &tools, false, false),
            RowState::Quiet
        );
        assert_eq!(
            state_of(
                &at_prompt,
                Some(&("pi --run x".into(), 0)),
                &tools,
                false,
                false
            ),
            RowState::Done
        );
        let cat = look(Some("cat"), false, "waiting", true);
        assert_eq!(
            state_of(&cat, None, &tools, false, false),
            RowState::Waiting
        );
        assert_eq!(RowState::Waiting.label(), "needs you");
        // A full-screen program waiting for keys is idle, not asking; its bell asks.
        let vim = PaneLook {
            alternate: true,
            ..look(Some("nvim"), false, "waiting", true)
        };
        assert_eq!(
            state_of(&vim, None, &tools, false, false),
            RowState::Working
        );
        assert_eq!(state_of(&vim, None, &tools, true, false), RowState::Waiting);
        let rang = look(Some("sleep"), false, "running", false);
        assert_eq!(
            state_of(&rang, None, &tools, false, true),
            RowState::Waiting
        );
        let busy = look(Some("sleep"), false, "running", false);
        assert_eq!(
            state_of(&busy, None, &tools, false, false),
            RowState::Working
        );
        let gone = look(Some("sleep"), false, "exited", false);
        assert_eq!(state_of(&gone, None, &tools, false, false), RowState::Quiet);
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
            sub: String::new(),
            branch: false,
            group: Some(group.into()),
            mark: SHELL_MARK.into(),
            agent: false,
            state: RowState::Quiet,
            unread: false,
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
