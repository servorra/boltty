//! The tools panel at the window's left (at its right while the side tabs hold the left): Files (the focused pane's folder as a tree), Recent (what ran lately) and
//! Agents (agent activity, the connected agents, and each pane's agent access), with a switcher between them at its
//! foot. What it shows is read with the window's once-a-second look at the server and drawn only when it changed.

use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
    rc::Rc,
};

use boltty_api::Client;
use boltty_state::config::{AgentTool, LineStyle, Tool};
use boltty_state::files_tree::{self, TreeRow};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Styled,
    Window, div, px,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, SCREEN, line_style_menu::LineList};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, Switcher},
    icons::Icon,
    request_log, tokens as t, tree_lines,
};

/// Control ids: the switcher's segments, the tree's rows, the agents' rows, the access switches.
const SEGMENT_IDS: u32 = 50;
/// The Files tab's line style button.
const FILES_LINE_STYLE_ID: u32 = 49;
const TREE_IDS: u32 = 1000;
const AGENT_IDS: u32 = 3000;
const ACCESS_IDS: u32 = 4000;
/// The tree's rows' control group, and the landmark each of them is recorded as.
const FILES_GROUP: &str = "files";
const FILES_NODE: &str = "files-tree-node";
/// The window's notice after Stop agents and after Resume agents.
const STOPPED_NOTICE: &str = "Agent access revoked; pending waits cancelled";
const RESUMED_NOTICE: &str = "New agents allowed; grant pane permissions separately";

/// What each pane's access switches show now, by pane id: its input's switch, else its tools-panel row.
fn shown_access(status: &super::Status) -> BTreeMap<String, bool> {
    let mut shown: BTreeMap<String, bool> = status
        .chips
        .iter()
        .map(|(id, chips)| (id.clone(), chips.access()))
        .collect();
    for (id, _, allowed) in &status.tools.access {
        shown.entry(id.clone()).or_insert(*allowed);
    }
    shown
}

/// Puts the held switches back over what a look read (the planted fault `stop-stale-switches`; none held without it).
pub(super) fn hold_access(held: Option<&BTreeMap<String, bool>>, status: &mut super::Status) {
    let Some(held) = held else {
        return;
    };
    for (id, chips) in &mut status.chips {
        if let Some(&allowed) = held.get(id) {
            chips.set_access(allowed);
        }
    }
    for row in &mut status.tools.access {
        if let Some(&allowed) = held.get(&row.0) {
            row.2 = allowed;
        }
    }
}
/// How many recent events the Recent tool lists, newest first.
const RECENT_SHOWN: usize = 20;

/// A pane's id and a command typed in it.
type PaneCommand = (String, String);

/// What the panel shows, read from the server; compared without the recent events' ages, which alone never draw.
#[derive(Clone, Debug, Default)]
pub(super) struct ToolsData {
    /// The folder the Files tool lists, and its rows.
    folder: String,
    tree: Vec<TreeRow>,
    /// Each row's git state ("M", "U", "A", "D", "ignored"), in the rows' order.
    git: Vec<Option<&'static str>>,
    /// Each event, its age, and for a typed command its pane and command (the pane's blocks give its exit code).
    recent: Vec<(crate::recent::TimelineItem, String, Option<PaneCommand>)>,
    /// Agent commands in the last 30 minutes.
    activity: u64,
    /// Connected agents: id, label, running, the pane each works in.
    agents: Vec<(u64, String, bool, Option<String>)>,
    /// Each terminal pane's label and whether agents may use it.
    access: Vec<(String, String, bool)>,
}

impl PartialEq for ToolsData {
    fn eq(&self, other: &Self) -> bool {
        let events = |data: &Self| {
            data.recent
                .iter()
                .map(|(item, _, command)| (item.clone(), command.clone()))
                .collect::<Vec<_>>()
        };
        self.folder == other.folder
            && self.tree == other.tree
            && self.git == other.git
            && events(self) == events(other)
            && self.activity == other.activity
            && self.agents == other.agents
            && self.access == other.access
    }
}

/// The panel's own state, kept by the window.
pub(super) struct Tools {
    pub(super) open: bool,
    tool: Tool,
    /// The tools the config lists, in its order.
    listed: Vec<Tool>,
    /// The folders opened in the Files tree, by path.
    tree_open: BTreeSet<String>,
    agent_programs: Vec<AgentTool>,
    /// The hierarchy lines' styles and colours, the settings and theme in use.
    pub(super) lines: tree_lines::Looks,
    /// The file last chosen in the Files tree, by path: its row is marked, and Trace draws its route to it.
    selected: Option<String>,
    /// The list whose line style picker is open, or was open last.
    pub(super) line_menu: Option<LineList>,
    /// The most tree nodes a frame has recorded: the rest are written absent when fewer are drawn.
    most_nodes: Cell<u32>,
}

impl Tools {
    pub(super) fn new(
        open: bool,
        listed: Vec<Tool>,
        agent_programs: Vec<AgentTool>,
        lines: tree_lines::Looks,
    ) -> Self {
        Tools {
            open,
            tool: listed.first().copied().unwrap_or(Tool::Files),
            listed,
            tree_open: BTreeSet::new(),
            agent_programs,
            lines,
            selected: None,
            line_menu: None,
            most_nodes: Cell::new(0),
        }
    }
}

/// What the background look needs to read the panel's data.
pub(super) struct ToolsQuery {
    shown: Option<Tool>,
    focused: Option<String>,
    tree_open: BTreeSet<String>,
    /// Each pane's label ("home · pane 2"), by id, in tab order.
    labels: Vec<(String, String)>,
    agent_programs: Vec<AgentTool>,
    post_ai: bool,
    /// Files lists the focused pane's project from its top folder (grouping per project), else the pane's folder.
    project_root: bool,
    /// The planted `ignored-children-plain`.
    ignored_children_plain: bool,
    /// Whether the look may read this computer's disk (git branches, projects, Files): not in a remote window.
    pub(super) local_disk: bool,
}

impl ToolsQuery {
    /// Whether the Files tool is the one shown.
    pub(super) fn files_shown(&self) -> bool {
        self.shown == Some(Tool::Files)
    }

    /// The panes whose agent access the shown tool lists: every pane's while the Agents tool is shown.
    pub(super) fn access_ids(&self) -> Vec<String> {
        if matches!(self.shown, Some(Tool::Agents)) && !self.post_ai {
            self.labels.iter().map(|(id, _)| id.clone()).collect()
        } else {
            Vec::new()
        }
    }
}

/// The Files tool's rows: the folder it lists, its rows and each row's git state.
pub(super) type FilesRows = (String, Vec<TreeRow>, Vec<Option<&'static str>>);

impl ToolsData {
    /// Takes the Files rows of `shown`, the data on screen, until this look's own are read.
    pub(super) fn keep_files(&mut self, shown: &ToolsData) {
        self.folder.clone_from(&shown.folder);
        self.tree.clone_from(&shown.tree);
        self.git.clone_from(&shown.git);
    }

    /// Puts in the Files rows read for this look (none when the focused pane's folder is unknown); whether they differ
    /// from the ones there before.
    pub(super) fn set_files(&mut self, files: Option<FilesRows>) -> bool {
        let (folder, tree, git) = files.unwrap_or_default();
        let changed = folder != self.folder || tree != self.tree || git != self.git;
        (self.folder, self.tree, self.git) = (folder, tree, git);
        changed
    }
}

/// The Files tool's rows for the focused pane: its project's top folder (grouping per project) or its own folder,
/// with their git states; None when the pane's folder is unknown.
pub(super) fn read_files(client: &Client, query: &ToolsQuery) -> Option<FilesRows> {
    let cwd = query
        .focused
        .as_deref()
        .and_then(|id| {
            request_log::exchange(
                client,
                3,
                "terminal_cwd",
                &serde_json::json!({"tab_id": id}),
            )
            .ok()
        })
        .and_then(|reply| reply["cwd"].as_str().map(str::to_owned))?;
    // Outside any project (Other) the tree is the pane's folder, as with grouping off.
    let root = query
        .project_root
        .then(|| boltty_state::project::worktree_of(Path::new(&cwd)))
        .flatten()
        .and_then(|root| root.to_str().map(str::to_owned))
        .unwrap_or(cwd);
    let tree = files_tree::rows(Path::new(&root), &query.tree_open);
    let git = super::files_git::row_states(Path::new(&root), &tree, query.ignored_children_plain);
    Some((root, tree, git))
}

/// The tools panel's data for the tool shown; `look` is the server's `look_state` reply. `access` says whether a
/// pane's agent access is on (from the status tick's one look, or asked at once). The Files tool's rows are read
/// only with `files`; the window's look reads them in a step of their own (`read_files`).
pub(super) fn read_tools(
    client: &Client,
    look: &Value,
    query: &ToolsQuery,
    access: &dyn Fn(&str) -> bool,
    files: bool,
) -> ToolsData {
    let mut data = ToolsData::default();
    let Some(shown) = query.shown else {
        return data;
    };
    match shown {
        Tool::Changes => {}
        Tool::Files => {
            if files {
                data.set_files(read_files(client, query));
            }
        }
        Tool::Recent => {
            let labels: BTreeMap<String, String> = query.labels.iter().cloned().collect();
            let mut recent = crate::recent::human_recent(
                &look["recent"],
                &labels,
                &look["agents"],
                &query.agent_programs,
            );
            recent.sort_by_key(|(age, _, _)| std::cmp::Reverse(*age));
            data.recent = recent
                .into_iter()
                .rev()
                .take(RECENT_SHOWN)
                .map(|(age, item, command)| (item, age_text(age), command))
                .collect();
        }
        Tool::Agents => {
            data.activity = look["activity"].as_array().map_or(0, |values| {
                values.iter().take(30).filter_map(Value::as_u64).sum()
            });
            data.agents = agents(look);
            if !query.post_ai {
                data.access = query
                    .labels
                    .iter()
                    .map(|(id, label)| (id.clone(), label.clone(), access(id)))
                    .collect();
            }
        }
    }
    data
}

fn agents(look: &Value) -> Vec<(u64, String, bool, Option<String>)> {
    look["agents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|agent| {
            let id = agent["connection_id"].as_u64()?;
            let name = agent["client_name"]
                .as_str()
                .filter(|name| !name.is_empty())
                .unwrap_or("Agent");
            let label = agent["model"]
                .as_str()
                .filter(|model| !model.is_empty())
                .map_or_else(|| name.to_owned(), |model| format!("{name} · {model}"));
            Some((
                id,
                label,
                agent["running"].as_bool().unwrap_or(false),
                agent["tab_id"].as_str().map(str::to_owned),
            ))
        })
        .collect()
}

/// `path` below the tree's root `root`, its parts joined by "/"; the whole path when it is not below it.
fn below_root(path: &str, root: &str) -> String {
    Path::new(path).strip_prefix(root).map_or_else(
        |_| path.to_owned(),
        |below| below.to_string_lossy().into_owned(),
    )
}

/// An event's age as the Recent tool words it: seconds, then minutes, then hours.
fn age_text(age_ms: u64) -> String {
    let seconds = age_ms / 1000;
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3600 {
        format!("{}m", seconds / 60)
    } else {
        format!("{}h", seconds / 3600)
    }
}

impl MainWindow {
    /// The tools this window offers: the config's list, without Agents in a window started with --post-ai.
    pub(super) fn offered_tools(&self) -> Vec<Tool> {
        self.tools
            .listed
            .iter()
            .copied()
            .filter(|tool| !(!self.ai_controls_drawn() && *tool == Tool::Agents))
            .collect()
    }

    pub(super) fn shown_tool(&self) -> Option<Tool> {
        let offered = self.offered_tools();
        offered
            .contains(&self.tools.tool)
            .then_some(self.tools.tool)
            .or_else(|| offered.first().copied())
    }

    /// The question for the next look; the panel shown or not decides whether anything is read for it.
    pub(super) fn tools_query(&self, focused: Option<String>) -> ToolsQuery {
        let mut labels = Vec::new();
        for (index, group) in self.workspace.groups.iter().enumerate() {
            let title = self.tab_title(index);
            for (pane, id) in group.layout.leaves().into_iter().enumerate() {
                labels.push((id, crate::recent::pane_label(&title, pane)));
            }
        }
        let local_disk = self.reads_local_disk();
        ToolsQuery {
            // A remote window's Files and Changes would read this computer's disk: nothing is read for them.
            shown: self
                .shown_tool()
                .filter(|_| self.tools_shown())
                .filter(|tool| local_disk || !matches!(tool, Tool::Files | Tool::Changes)),
            local_disk,
            focused,
            tree_open: self.tools.tree_open.clone(),
            labels,
            agent_programs: self.tools.agent_programs.clone(),
            post_ai: self.post_ai,
            project_root: self.grouped() && !self.kit.record().faults().tree_ignores_project(),
            ignored_children_plain: self.kit.record().faults().ignored_children_plain(),
        }
    }

    /// Whether the tools panel is drawn: open, and not giving way in a narrow window.
    pub(super) fn tools_shown(&self) -> bool {
        self.tools.open && !self.give_way.tools_hidden
    }

    pub(super) fn toggle_tools(&mut self, cx: &mut Context<Self>) {
        self.tools.open = !self.tools.open;
        self.status.tools = ToolsData::default();
        self.read_now(cx);
    }

    pub(super) fn choose_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.tools.tool = tool;
        self.read_now(cx);
    }

    /// The tools the config lists changed: the panel offers these at once, and a tool taken away while it was shown
    /// gives its place to the first one offered.
    pub(super) fn set_listed_tools(&mut self, listed: Vec<Tool>, cx: &mut Context<Self>) {
        self.tools.listed = listed;
        if let Some(shown) = self.shown_tool() {
            self.tools.tool = shown;
        }
        self.status.tools = ToolsData::default();
        self.read_now(cx);
    }

    /// A click on the folder at row `index`: it opens or closes, and the tree takes the keyboard there, so L
    /// steps its lines.
    fn toggle_folder(
        &mut self,
        path: String,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.kit
            .focus_in_group(SCREEN, Group::vertical(FILES_GROUP), index, window, cx);
        if !self.tools.tree_open.remove(&path) {
            self.tools.tree_open.insert(path);
        }
        self.read_now(cx);
    }

    /// L and Shift+L while the Files tree has the keyboard: the next line style, or the one before, saved as
    /// `files_tree_lines`.
    fn files_tree_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = &keystroke.modifiers;
        if keystroke.key != "l" || modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let next = self
            .tools
            .lines
            .files_tree
            .step(modifiers.shift, LineStyle::FILES_TREE);
        self.store_settings(&vec![("files_tree_lines", Some(json!(next.name())))], cx);
        cx.stop_propagation();
    }

    /// Reads the panel's data at once, so a choice shows in the next frame rather than at the next look.
    pub(super) fn read_now(&mut self, cx: &mut Context<Self>) {
        let focused = self
            .workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.focus.clone());
        let query = self.tools_query(focused);
        let look = request_log::exchange(&self.client, 3, "look_state", &serde_json::json!({}))
            .unwrap_or(Value::Null);
        let client = self.client.clone();
        let access = |id: &str| {
            request_log::note("permission_get", Some(id));
            client.agent_permission(id).unwrap_or(false)
        };
        self.status.tools = read_tools(&self.client, &look, &query, &access, true);
        hold_access(self.held_access.as_ref(), &mut self.status);
        cx.notify();
    }

    pub(super) fn set_access(&mut self, id: &str, allowed: bool, cx: &mut Context<Self>) {
        self.notice = self
            .client
            .set_agent_permission(id, allowed)
            .err()
            .map(|e| format!("setting agent access: {}", e.message));
        // The server took it: show it now rather than at the next status read.
        if self.notice.is_none() {
            self.status
                .chips
                .entry(id.to_owned())
                .or_default()
                .set_access(allowed);
            for row in &mut self.status.tools.access {
                if row.0 == id {
                    row.2 = allowed;
                }
            }
            cx.notify();
        }
        self.read_now(cx);
    }

    /// Ctrl+Shift+A and the palette's Pane agent access: flips the focused pane's agent access, the same switch as
    /// the one in its input's chips row. The server's own value is the one flipped, so the two never disagree.
    /// The owner may grant a pane again after Stop agents: only new agents wait for Resume agents.
    pub(super) fn toggle_agent_access(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        if faults.toggle_refused_after_stop() && self.agents_stopped {
            self.notice = Some("setting agent access: agents are stopped".to_owned());
            cx.notify();
            return;
        }
        let pane = if faults.toggle_first_pane() {
            self.status.tools.access.first().map(|row| row.0.clone())
        } else {
            self.focused_pane(window, cx)
        };
        let Some(id) = pane else {
            self.notice = Some("No pane has the keyboard to change its agent access".to_owned());
            cx.notify();
            return;
        };
        match self.client.agent_permission(&id) {
            Ok(allowed) if faults.toggle_all_panes() => {
                let all: Vec<String> = self.panes.keys().cloned().collect();
                for other in all {
                    self.set_access(&other, !allowed, cx);
                }
            }
            Ok(allowed) => self.set_access(&id, !allowed, cx),
            Err(error) => {
                self.notice = Some(format!("reading agent access: {}", error.message));
                cx.notify();
            }
        }
    }

    /// Ctrl+Shift+Escape and the palette's Stop agents: the session server takes agent access from every pane,
    /// cancels pending waits, agent turns and model answers, and lets no new agent start until Resume agents. Every
    /// access switch shows off at once, as the server now has it. Running commands are left alone.
    pub(super) fn stop_agents(&mut self, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        if faults.stop_stale_switches() {
            self.held_access = Some(shown_access(&self.status));
        }
        let stopped = if faults.stop_local_only() {
            Ok(())
        } else {
            self.client
                .exchange(4, "revoke_all", &json!({}))
                .map(|_| ())
        };
        match stopped {
            Ok(()) => {
                self.agents_stopped = true;
                for chips in self.status.chips.values_mut() {
                    chips.set_access(false);
                }
                for row in &mut self.status.tools.access {
                    row.2 = false;
                }
                if faults.stop_kills_commands() {
                    for id in self.panes.keys() {
                        let _ = self.client.input(id, b"\x03");
                    }
                }
                self.notice = (!faults.stop_no_notice()).then(|| STOPPED_NOTICE.to_owned());
            }
            Err(error) => self.notice = Some(format!("stopping agents: {}", error.message)),
        }
        hold_access(self.held_access.as_ref(), &mut self.status);
        cx.notify();
        self.read_now(cx);
    }

    /// The palette's Resume agents: new agents may start again. Pane access stays off until each pane is allowed
    /// again with its switch or Ctrl+Shift+A.
    pub(super) fn resume_agents(&mut self, cx: &mut Context<Self>) {
        if self.kit.record().faults().resume_noop() {
            return;
        }
        self.notice = Some(match self.client.exchange(4, "resume_agents", &json!({})) {
            Ok(_) => {
                self.agents_stopped = false;
                RESUMED_NOTICE.to_owned()
            }
            Err(error) => format!("resuming agents: {}", error.message),
        });
        cx.notify();
    }

    /// The tools panel, or None while it is closed or gives way to the panes (unless `sliding`: it is drawn while it
    /// slides away).
    pub(super) fn tools_panel(
        &self,
        sliding: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.tools_shown() && !sliding {
            self.files_nodes_absent(0);
            return None;
        }
        let offered = self.offered_tools();
        let shown = self.shown_tool()?;
        if shown != Tool::Files {
            self.files_nodes_absent(0);
        }
        let data = &self.status.tools;
        let title = match shown {
            Tool::Files if data.folder.is_empty() => "Files".to_owned(),
            Tool::Files => {
                let home = boltty_core::platform::home_dir()
                    .and_then(|home| home.to_str().map(str::to_owned));
                files_tree::folder_name(&data.folder, home.as_deref())
            }
            Tool::Changes => "Changes".to_owned(),
            Tool::Recent => "Recent".to_owned(),
            Tool::Agents => "Agents".to_owned(),
        };
        // The tree's root as shown, home written as ~, for the record.
        let root = (shown == Tool::Files && !data.folder.is_empty()).then(|| {
            let home =
                boltty_core::platform::home_dir().and_then(|home| home.to_str().map(str::to_owned));
            boltty_state::blocks::home_short(&data.folder, home.as_deref())
        });
        let record = self.kit.record();
        let root_mark = match root {
            Some(text) => Some(record.landmark_with_text("files-root", 0, text)),
            None => {
                record.landmark_absent("files-root", 0);
                None
            }
        };
        let off_here = !self.reads_local_disk() && matches!(shown, Tool::Files | Tool::Changes);
        let title = match self.remote_host() {
            Some(host) if off_here => host.to_owned(),
            _ => title,
        };
        let body = match shown {
            _ if off_here => self.tools_off_note(),
            Tool::Files => self.files_body(window, cx),
            Tool::Changes => self.changes_body(window, cx),
            Tool::Recent => self.recent_body(cx),
            Tool::Agents => self.agents_body(window, cx),
        };
        let this = cx.entity();
        let choices = offered.clone();
        let labels: Vec<(u32, &str)> = offered
            .iter()
            .enumerate()
            .map(|(index, tool)| (SEGMENT_IDS + index as u32, tool.label()))
            .collect();
        // A remote window greys Files and Changes, which read this computer's disk.
        let mut off: Vec<(usize, &str)> = if self.reads_local_disk() {
            Vec::new()
        } else {
            offered
                .iter()
                .enumerate()
                .filter(|(_, tool)| matches!(tool, Tool::Files | Tool::Changes))
                .map(|(index, _)| (index, super::remote_link::NOT_REMOTE))
                .collect()
        };
        // A Light server answers no agent events: the Agents tab is greyed with the reason.
        let light = self.light_reason();
        if let (Some(reason), Some(index)) = (&light, offered.iter().position(|tool| *tool == Tool::Agents)) {
            off.push((index, reason.as_str()));
        }
        let switcher = Switcher {
            // Four labels fit the column only with the narrow padding.
            narrow: !self.kit.record().faults().tool_tabs_wide(),
            off: &off,
            group: Group::horizontal("tools"),
            segments: &labels,
            selected: offered.iter().position(|tool| *tool == shown).unwrap_or(0),
            choose: Rc::new(move |index, _, cx: &mut App| {
                if let Some(tool) = choices.get(index).copied() {
                    this.update(cx, |this, cx| this.choose_tool(tool, cx));
                }
            }),
        };
        // The Files tab's title row ends with its line style picker's button.
        let lines_button = (shown == Tool::Files).then(|| {
            let this = cx.entity();
            let control = Control::new(Kind::IconButton, FILES_LINE_STYLE_ID, "Files line style")
                .icon(Icon::TreeLines)
                .tooltip("Line style (L)")
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| {
                        this.open_line_style(LineList::Files, FILES_LINE_STYLE_ID, window, cx);
                    });
                });
            self.kit.build(SCREEN, control, window, cx)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(t::SIDE_COLUMN_WIDTH))
                .min_h_0()
                .p(px(t::SIDE_COLUMN_PADDING))
                .gap(px(t::SPACE_8))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(t::BUTTON_HEIGHT_DEFAULT))
                        .gap(px(t::SPACE_4))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .px(px(t::SPACE_8))
                                .text_size(px(t::TEXT_TITLE))
                                .font_weight(gpui::FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                                .relative()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(title)
                                .children(root_mark),
                        )
                        .children(lines_button),
                )
                .child(
                    // The body clips what scrolls out of it, one focus ring's width outside its rows, so a focused
                    // row's ring is drawn whole while the rows stay where they were.
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .m(px(-t::FOCUS_RING_WIDTH))
                        .p(px(t::FOCUS_RING_WIDTH))
                        .overflow_hidden()
                        .child(body),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .justify_center()
                        .child(self.kit.segmented(SCREEN, &switcher, window, cx)),
                )
                .into_any_element(),
        )
    }

    /// The body of Files and Changes in a remote window: they read this computer's disk, so they say so.
    fn tools_off_note(&self) -> AnyElement {
        let note = "Files are not shown for a remote host yet";
        div()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_6))
            .px(px(t::SPACE_8))
            .child(
                div()
                    .relative()
                    .text_size(px(t::TEXT_UI))
                    .font_weight(gpui::FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                    .child(note)
                    .child(self.kit.record().landmark_with_text("tools-off-note", 0, note.to_owned())),
            )
            .child(self.quiet_line(
                "This panel reads this computer's files. Changes and the editor wait for the same work.",
            ))
            .into_any_element()
    }

    fn quiet_line(&self, text: &str) -> AnyElement {
        div()
            .px(px(t::SPACE_8))
            .text_size(px(t::TEXT_TREE))
            .text_color(paint(self.colors.muted_foreground, 1.0))
            .child(text.to_owned())
            .into_any_element()
    }

    /// Writes the tree's node landmarks from `from` on absent, as many as any frame has drawn.
    fn files_nodes_absent(&self, from: u32) {
        for index in from..self.tools.most_nodes.get() {
            self.kit.record().landmark_absent(FILES_NODE, index);
        }
    }

    /// The Files tree: a row for each file and folder, under hierarchy lines in `files_tree_lines`' style (the
    /// planted `files-follow-side` takes the side tabs' style).
    fn files_body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let data = &self.status.tools;
        if data.tree.is_empty() {
            self.files_nodes_absent(0);
            return self.quiet_line(if data.folder.is_empty() {
                "No folder to show"
            } else {
                "This folder is empty"
            });
        }
        let record = self.kit.record().clone();
        let faults = record.faults();
        let looks = self.tools.lines;
        let style = if faults.files_follow_side() {
            looks.side_tabs
        } else {
            looks.files_tree
        };
        let indent = if faults.indent_twelve() {
            t::ROW_INDENT
        } else {
            t::TREE_INDENT
        };
        // Each row's path below the tree's root, "/"-joined, and the row of the folder holding it.
        let below: Vec<String> = data
            .tree
            .iter()
            .map(|row| below_root(&row.path, &data.folder))
            .collect();
        let mut holders: Vec<usize> = Vec::new();
        let mut nodes = Vec::new();
        let mut list = div().relative().flex().flex_col();
        let this = cx.entity();
        // An opening folder's rows slide open, clipped, under it: the folder's depth, its fold's key and look, and the
        // rows gathered so far. (A folder's rows are gone once it shuts, so it shuts at once.)
        let mut opening: Option<(usize, String, super::fades::FoldLook, Vec<AnyElement>)> = None;
        for (index, row) in data.tree.iter().enumerate() {
            if let Some((depth, ..)) = &opening
                && row.depth <= *depth
                && let Some((_, key, look, rows)) = opening.take()
            {
                list = list.child(super::fades::fold_rows(key, look, rows, 0.0, false));
            }
            let fold = row.dir.then(|| {
                let key = format!("files:{}", below[index]);
                let look = self.fold_motion(&key, row.open, false, window);
                (key, look)
            });
            let (row_slot, anchor) = (tree_lines::Slot::default(), tree_lines::Slot::default());
            let mut control =
                Control::new(Kind::ListRow, TREE_IDS + index as u32, row.name.clone())
                    .tree(row.depth, row.dir.then_some(row.open))
                    .tree_anchor(indent, anchor.clone())
                    .group(Group::vertical(FILES_GROUP));
            if let Some((_, look)) = fold.as_ref().filter(|(_, look)| look.moving) {
                control = control.chevron_turn(look.turn());
            }
            if self.tools.selected.as_deref() == Some(row.path.as_str()) {
                control = control.checked(true);
            }
            // A folder opens and closes; a file opens in an editor pane beside the focused pane.
            let (this, path) = (this.clone(), row.path.clone());
            control = if row.dir {
                control.on_click(move |window, cx| {
                    let path = path.clone();
                    this.update(cx, |this, cx| this.toggle_folder(path, index, window, cx));
                })
            } else {
                control.on_click(move |window, cx| {
                    this.update(cx, |this, cx| {
                        this.tools.selected = Some(path.clone());
                        this.open_editor_preview(&path, window, cx);
                        cx.notify();
                    });
                })
            };
            let built = self.kit.build(SCREEN, control, window, cx);
            let state = data.git.get(index).copied().flatten();
            let element = div()
                .relative()
                .flex_none()
                .child(self.files_git_row(index, state, &row.name, built))
                .child(tree_lines::measure(row_slot.clone()))
                .into_any_element();
            match &mut opening {
                Some((_, _, _, rows)) => rows.push(element),
                None => list = list.child(element),
            }
            // This folder's rows come next: they gather under it while it opens (measured as they are drawn).
            if let Some((key, look)) = fold.filter(|(_, look)| row.open && look.moving)
                && opening.is_none()
            {
                opening = Some((row.depth, key, look, Vec::new()));
            }
            holders.truncate(row.depth);
            let mut fields = Map::new();
            fields.insert("id".into(), json!(below[index]));
            fields.insert("path".into(), json!(below[index]));
            if row.dir {
                fields.insert("open".into(), json!(row.open));
            }
            nodes.push(tree_lines::Node {
                parent: holders.last().copied(),
                level: row.depth,
                branch: row.dir,
                row: row_slot,
                anchor,
                fields,
            });
            holders.push(index);
        }
        if let Some((_, key, look, rows)) = opening {
            list = list.child(super::fades::fold_rows(key, look, rows, 0.0, false));
        }
        let count = u32::try_from(nodes.len()).unwrap_or(u32::MAX);
        self.files_nodes_absent(count);
        self.tools
            .most_nodes
            .set(self.tools.most_nodes.get().max(count));
        for index in data.tree.len()..data.tree.len() + 64 {
            record.landmark_absent("files-status", index as u32);
        }
        let (current, current_hidden) = self.traced_row(&below, &data.folder);
        let mut drawn = Map::new();
        drawn.insert("style".into(), json!(style.name()));
        list.child(tree_lines::lines(tree_lines::Lines {
            nodes,
            style,
            current,
            current_hidden,
            colours: looks.colours,
            landmark: FILES_NODE,
            index_offset: 0,
            record: record.clone(),
            faults: tree_lines::Faults {
                under_anchor: faults.line_under_name(),
                colour_off_by_level: faults.colour_by_depth_off(),
                route_past_closed: faults.trace_through_closed(),
                full_opacity: faults.files_lines_full_opacity(),
                ..tree_lines::Faults::default()
            },
        }))
        .child(record.landmark_with_fields("files-tree-lines", 0, drawn))
        .on_key_down(
            cx.listener(|this, event: &KeyDownEvent, _, cx| this.files_tree_key(event, cx)),
        )
        .into_any_element()
    }

    /// The row Trace draws its route to: the chosen file's, or the closed folder's that hides it (then the second
    /// value is true).
    fn traced_row(&self, below: &[String], root: &str) -> (Option<usize>, bool) {
        let Some(selected) = self.tools.selected.as_deref() else {
            return (None, false);
        };
        let chosen = below_root(selected, root);
        let mut path = chosen.as_str();
        loop {
            if let Some(row) = below.iter().position(|row| row == path) {
                return (Some(row), path != chosen);
            }
            match path.rsplit_once('/') {
                Some((folder, _)) => path = folder,
                None => return (None, false),
            }
        }
    }

    /// A finished command's exit code, from the newest finished block on its pane's screen with the same command.
    fn exit_of(&self, command: Option<&(String, String)>, cx: &App) -> Option<i32> {
        let (tab, command) = command?;
        self.panes.get(tab)?.0.read(cx).last_exit(command)
    }

    fn recent_body(&self, cx: &App) -> AnyElement {
        let data = &self.status.tools;
        if data.recent.is_empty() {
            return self.quiet_line("No recent events");
        }
        let colors = &self.colors;
        let mut list = div().flex().flex_col().gap(px(t::SPACE_4));
        for (item, age, command) in &data.recent {
            // Exit-code dots are status dots: `ok` for success, `err` for failure. Every row keeps the dot's room, so
            // the labels line up.
            let tone = self
                .exit_of(command.as_ref(), cx)
                .map_or(gpui::transparent_black(), |code| {
                    paint(if code == 0 { colors.ok } else { colors.err }, 1.0)
                });
            let dot = div()
                .flex_none()
                .size(px(t::SPACE_6))
                .rounded_full()
                .bg(tone);
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .px(px(t::SPACE_8))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(t::SPACE_8))
                            .text_size(px(t::TEXT_TREE))
                            .child(dot)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(item.label.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(t::TEXT_STATUS))
                                    .text_color(paint(colors.muted_foreground, 1.0))
                                    .child(age.clone()),
                            ),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(t::TEXT_STATUS))
                            .text_color(paint(colors.muted_foreground, 1.0))
                            .child(item.detail.clone()),
                    ),
            );
        }
        list.into_any_element()
    }

    pub(super) fn section(&self, text: &str) -> AnyElement {
        div()
            .px(px(t::SPACE_8))
            .pt(px(t::SPACE_8))
            .text_size(px(t::TEXT_STATUS))
            .font_weight(gpui::FontWeight(f32::from(t::WEIGHT_MEDIUM)))
            .text_color(paint(self.colors.muted_foreground, 1.0))
            .child(text.to_owned())
            .into_any_element()
    }

    fn agents_body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let data = &self.status.tools;
        let this = cx.entity();
        let count = data.activity;
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_2))
            .child(self.section("Agent activity"))
            .child(self.quiet_line(&format!(
                "{count} {} in 30 min",
                if count == 1 { "command" } else { "commands" }
            )));
        for (index, (_, label, running, tab)) in data.agents.iter().enumerate() {
            let text = format!("{label} · {}", if *running { "running" } else { "idle" });
            let mut control = Control::new(Kind::ListRow, AGENT_IDS + index as u32, text)
                .group(Group::vertical("agents"));
            if let Some(tab) = tab.clone() {
                let this = this.clone();
                control = control.on_click(move |window, cx| {
                    let tab = tab.clone();
                    this.update(cx, |this, cx| {
                        this.act(window, cx, move |this, _, _| this.show_pane(&tab));
                    });
                });
            }
            list = list.child(self.kit.build(SCREEN, control, window, cx));
        }
        list = list.children(self.pane_agent_rows(window, cx));
        if !self.post_ai {
            list = list.child(self.section("Agent access"));
            for (index, (id, label, allowed)) in data.access.iter().enumerate() {
                let (this, id, allowed) = (this.clone(), id.clone(), *allowed);
                let switch = Control::new(
                    Kind::Switch,
                    ACCESS_IDS + index as u32,
                    format!("Agent access to {label}"),
                )
                .checked(allowed)
                .on_click(move |_, cx| {
                    // The planted fault `access-switch-noop`: the click changes nothing.
                    if this.read(cx).kit.record().faults().access_switch_noop() {
                        return;
                    }
                    let id = id.clone();
                    this.update(cx, |this, cx| this.set_access(&id, !allowed, cx));
                });
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(t::SPACE_8))
                        .px(px(t::SPACE_8))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(t::TEXT_TREE))
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(label.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(t::TEXT_STATUS))
                                        .text_color(paint(self.colors.muted_foreground, 1.0))
                                        .child(if allowed { "read + run" } else { "off" }),
                                ),
                        )
                        .child(self.kit.build(SCREEN, switch, window, cx)),
                );
            }
        }
        list.into_any_element()
    }
}
