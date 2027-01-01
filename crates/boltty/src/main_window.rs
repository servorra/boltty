//! The main window: the title bar with the tabs, the active tab's panes in their split tree, and the status line.
//!
//! The session server owns the workspace (its tabs, each a split tree of panes with a focused pane, and the active
//! tab); this window shows it and changes it through the server, then reads it back. Every pane the workspace names
//! has a `TerminalPane` here, whether its tab is showing or not, so switching tabs shows the pane as it already is.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use boltty_api::Client;
use boltty_core::{
    Workspace,
    layout::{Axis, Layout, Rect},
};
use boltty_state::config::{
    AgentTool, Config, PanelOrder, PanelSide, StartupOverrides, TabGroups, TabStyle, ToolsSide,
};
use boltty_state::{
    cursor_blink::Blink,
    keys::{Action, Chord, Key, Mods, action_for},
    notifications::{Notification, NotificationTracker},
    theme_store::ThemeStore,
    themes::Colors,
};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, KeyDownEvent,
    Keystroke, ModifiersChangedEvent, ParentElement, Render, Styled, Subscription, Task, Window,
    WindowBackgroundAppearance, canvas, div, px,
};
use serde_json::{Value, json};

mod about;
mod catch_up;
mod accounts;
mod agent_blocks;
mod agent_cards;
mod agent_fallback;
mod agent_picker;
mod agent_tabs;
mod app_menu;
mod ask;
mod changes_tool;
mod chip_row;
mod classic_pane;
mod close_guard;
mod close_key;
mod closed_windows;
mod close_question;
mod command_bar;
mod command_palette;
mod completion_list;
mod compose_box;
mod context_menu;
mod copy_mode;
mod drag;
mod editor_menu;
mod editors;
mod fades;
mod files_git;
mod find_bar;
pub(crate) mod first_start;
mod floating;
mod font_menu;
mod give_way;
mod help_panel;
mod help_window;
mod instance;
mod history_panel;
mod host_picker;
mod line_style_menu;
mod model_menu;
mod open_file;
mod outside_change;
mod own_places;
mod pane_changes;
mod pane_focus;
mod path_open;
mod project_switcher;
mod remote_link;
mod reset_confirm;
mod review;
mod server_control;
pub(crate) mod sessions;
mod servers_page;
mod settings_window;
mod saved_recall;
mod side_drag;
mod side_panels;
mod side_shell;
mod side_tabs;
mod side_view;
mod tab_rename;
mod tab_switcher;
#[cfg(feature = "test-popover")]
mod test_popover;
mod tools;
mod top_tabs;
mod project_move;
mod window_drag;
mod windows;
mod worktree_tabs;

pub use remote_link::Remote;

use crate::{
    clipboard_bridge::{self, ClipboardBridge},
    control_look::paint,
    controls::{Control, Kind, Kit, interface_font},
    grid_element::{PANE_PADDING, TextSettings},
    icons::Icon,
    lane::Lane,
    link::Link,
    palette::Palette,
    pane::{PaneEvent, PaneSetup, SharedCompose, SharedInput, SharedTrace, TerminalPane},
    popover::Popover,
    request_log,
    settings::{self, SettingsWindow},
    tokens as t,
};
use agent_picker::AgentTools;
use command_bar::{Chips, read_chips};
use drag::{Drag, Places};
use editors::Editors;
use side_tabs::{DiskLooks, PaneLook, SideTabs, escape, looks_draw_other, read_pane_look};
pub(crate) use windows::{claim_window, close_on_signal};
use tools::{Tools, ToolsData, ToolsQuery, read_tools};

/// The main window's name in the control record.
const SCREEN: &str = "main-window";
/// How often the window asks the server for what the title bar and status line show.
const STATUS_INTERVAL: Duration = Duration::from_secs(1);
/// A cell's size before any pane has been laid out, for the first guess at a new pane's grid.
const FALLBACK_CELL: (f32, f32) = (9.6, 19.2);
/// Control ids: the new-tab button, then two per tab (the tab, its close button).
const NEW_TAB_ID: u32 = 1;
const TOOLS_TOGGLE_ID: u32 = 2;
const FIRST_TAB_ID: u32 = 100;

/// The width of the rename field that takes a title-bar tab's place.
fn tab_field_width() -> f32 {
    t::TAB_FIELD_WIDTH
}

/// What the window shows of the server beyond the workspace, read once a second; a change draws a frame.
#[derive(Clone, Debug, Default, PartialEq)]
struct Status {
    /// The workspace revision the server reported; a new one means another window changed the workspace.
    revision: u64,
    /// Each tab's folder name: the folder of its focused pane, by pane id.
    folders: BTreeMap<String, String>,
    /// The same folders in full, which nothing draws.
    paths: BTreeMap<String, String>,
    /// Each tab's automatic title: its focused pane's own title (OSC 0 or 2), else its folder's name, escaped, by pane id.
    titles: BTreeMap<String, String>,
    /// Each pane of a tab with two or more panes: its title, by pane id (the side tabs' pane rows).
    pane_titles: BTreeMap<String, String>,
    /// The git work tree each pane's folder is in, by its top folder, by pane id; a pane outside git has none.
    trees: BTreeMap<String, PathBuf>,
    /// The server's uptime as the status line words it, which changes once a minute.
    uptime: String,
    masking_ready: bool,
    /// Why the server holds masked text back: the system keyring is locked or does not answer.
    masking_held: Option<String>,
    /// Why the server does not save tabs and output for a restart.
    saving_problem: Option<String>,
    agents: usize,
    /// What the tools panel shows.
    tools: ToolsData,
    /// Each pane's command input chips.
    chips: BTreeMap<String, Chips>,
    /// What the side tabs and the top tabs' dots show of each tab's focused pane, by pane id.
    side: BTreeMap<String, PaneLook>,
    /// The panes whose agent tool runs now and the questions their hooks ask (agent_fallback.rs).
    agent: agent_fallback::AgentLook,
    /// The server's `agent_look` reply that came with the tick's `status` request, for the agents' summary while no
    /// pane has an agent (agent_tabs.rs).
    agent_look: Option<Value>,
    /// Whether the server is a Light instance now, as its `status` reply says; None from a server that does not say.
    light: Option<bool>,
}

impl Status {
    /// Whether `other` shows anything this one does not. Every field counts but `paths`, which nothing draws, and
    /// `trees`: a work tree only says which count a pane shows, and a newly learned one draws nothing until its count is
    /// read (`trees_change_counts`).
    /// The side tabs' looks count as their rows draw them (`looks_draw_other`), with `agent_programs` giving each
    /// program its mark.
    fn shows_other_than(&self, other: &Status, agent_programs: &[AgentTool]) -> bool {
        let Status {
            revision,
            folders,
            paths: _,
            titles,
            pane_titles,
            trees: _,
            uptime,
            masking_ready,
            masking_held,
            saving_problem,
            agents,
            tools,
            chips,
            side,
            agent,
            agent_look,
            light,
        } = self;
        *revision != other.revision
            || *folders != other.folders
            || *titles != other.titles
            || *pane_titles != other.pane_titles
            || *uptime != other.uptime
            || *masking_ready != other.masking_ready
            || *masking_held != other.masking_held
            || *saving_problem != other.saving_problem
            || *agents != other.agents
            || *tools != other.tools
            || *chips != other.chips
            || looks_draw_other(side, &other.side, agent_programs)
            || *agent != other.agent
            || *agent_look != other.agent_look
            || *light != other.light
    }
}

pub struct WindowSetup {
    pub client: Client,
    pub palette: Palette,
    pub text: TextSettings,
    pub trace: SharedTrace,
    /// The cursor's blink, for every pane.
    pub blink: Blink,
    pub kit: Kit,
    pub colors: Colors,
    pub post_ai: bool,
    /// The first-start card says AI features are on and offers to turn them off (first_start.rs).
    pub ask_ai: bool,
    /// Whether the settings file turns AI features off (a file without post_ai counts as off).
    pub file_ai_off: bool,
    /// The command line's overrides (--post-ai holds the server in Post-AI mode until it restarts), applied over
    /// every config the window reads.
    pub overrides: StartupOverrides,
    /// GNOME's cursor blink, read once at start, for a config whose `cursor_blink` follows the system.
    pub gnome_blink: Option<(bool, u32, u32)>,
    /// The window brought a closed window back (`--reopened`): its banner says so.
    pub reopened: bool,
    /// The settings the window applies at start and again whenever the file changes.
    pub live: LiveSettings,
    /// The user's own themes, in the themes folder beside the settings file, with the built-ins.
    pub themes: ThemeStore,
    /// Omarchy's current theme, as the window last looked at it.
    pub omarchy: crate::omarchy_follow::Follow,
    /// The tab started with --exec: it stays open after its command ends.
    pub exec_tab: Option<String>,
    /// The tools panel open at start, the tools the config lists, and its agent tools (for Recent's labels).
    pub tools_open: bool,
    pub tools: Vec<boltty_state::config::Tool>,
    pub agent_programs: Vec<boltty_state::config::AgentTool>,
    /// Whether a pane started for an agent gets agent access (read + run in that pane only).
    pub agent_pane_access: bool,
    /// Each terminal pane shows a command input (the config's editor mode); off, panes show the shell's prompt.
    pub command_input: bool,
    /// The config's `line_input_programs`: programs the command input also serves as line editors.
    pub line_input_programs: Vec<String>,
    /// The config's `history_ctrl_r`: what Ctrl+R does in the command input at a shell prompt.
    pub history_ctrl_r: boltty_state::config::HistoryCtrlR,
    /// The config's compose keys and agent list, for the panes' compose boxes.
    pub compose: crate::pane::ComposeSettings,
    /// The config's `close_without_asking`: programs whose end loses nothing.
    pub close_without_asking: Vec<String>,
    /// The config's `worktree_folder`: where a new worktree's folder goes.
    pub worktree_folder: String,
    /// What the status line says at start: a replaced terminal font, ignored config keys.
    pub start_notice: Option<String>,
    /// The part of it that says the session server runs another build.
    pub build_notice: Option<String>,
    /// Whether the session server takes the appearance (and the first-start logo) with `run`: its hello says
    /// `logo_first`. An older server refuses arguments it does not know.
    pub run_extras: bool,
    /// The window's appearance at start, which new panes are told while the server takes it.
    pub appearance: boltty_state::themes::Appearance,
    /// Panes the window's first tab opens with: 2 splits it down once the window has drawn (a new window, the
    /// config's `new_window_panes`); 1 leaves the tab as it is.
    pub opens_with: u8,
    /// The editor panes' token colours, from the interface theme.
    pub syntax: crate::editor_pane::SyntaxColors,
    /// The side tabs' and the Files tree's hierarchy lines: their styles and the theme's colours.
    pub tree_lines: crate::tree_lines::Looks,
    /// The editor's `editor_*` settings and each language's server, for the editor panes' language servers.
    pub editor_settings: boltty_state::editor_config::EditorSettings,
    pub language_servers:
        std::collections::BTreeMap<String, boltty_state::editor_config::LanguageServer>,
    /// The config's `lsp_restarts`.
    pub lsp_restarts: u32,
    /// Tabs across the title bar or down the side column, and how the side column groups them.
    pub tab_style: TabStyle,
    pub tab_groups: TabGroups,
    /// The edges the side tabs and the tools panel sit on, and which is at the edge when they share one.
    pub side_tabs_side: PanelSide,
    pub tools_panel_side: ToolsSide,
    pub side_panel_order: PanelOrder,
    /// The settings file the window was started with, where the palette's tab switch saves `tab_style`.
    pub config_file: Option<PathBuf>,
    /// The session server's socket, where the window finds the next server when this one goes away.
    pub socket: PathBuf,
    /// A window for a host's server over ssh: the host and the link (remote_link.rs); None for this computer's.
    pub remote: Option<Remote>,
}

/// The config's settings the window follows live beyond its layout and theme: the status line, command blocks as
/// cards or quiet lines, the window's opacity, programs' clipboard access (OSC 52) and the long-command notice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LiveSettings {
    pub status_line: bool,
    /// Command blocks drawn as cards (`block_style` cards).
    pub cards: bool,
    /// From 0.5 to 1; below 1 the desktop shows through the window and its panes.
    pub opacity: f32,
    pub osc52_write: bool,
    pub osc52_read: bool,
    /// A command that runs at least this long sends a desktop notice when it ends; 0 sends none.
    pub notify_after_seconds: u64,
    /// Whether a close that would end something asks first (unsaved editor files stop a close either way).
    pub ask_before_closing: bool,
    /// Counts of a folder's uncommitted changes show on the side tabs and in the input.
    pub change_counts: bool,
    /// A side tab's menu offers Copy attach command and Detach other clients (`session_menu_entries`).
    pub session_menu_entries: bool,
    /// Detach other clients may detach anyone (`detached_window` cover); false for never.
    pub detach_others: bool,
    /// Which client sets a shared pane's size (`shared_pane_size`), for the note under a pane at another size.
    pub shared_pane_size: boltty_core::SharedPaneSize,
}

impl LiveSettings {
    pub fn from_config(config: &Config) -> Self {
        LiveSettings {
            status_line: config.status_line,
            cards: config.block_style == boltty_state::config::BlockStyle::Cards,
            opacity: config.opacity.clamp(0.5, 1.0),
            osc52_write: config.osc52_write,
            osc52_read: config.osc52_read,
            notify_after_seconds: config.notify_after_seconds,
            ask_before_closing: config.ask_before_closing,
            change_counts: config.change_counts,
            session_menu_entries: config.session_menu_entries,
            detach_others: config.sessions.detach_others,
            shared_pane_size: config.sessions.shared_pane_size,
        }
    }
}

pub struct MainWindow {
    client: Client,
    /// The help panel beside the panes (AI help).
    help: help_panel::HelpPanel,
    /// Each agent pane's side shell, by pane (side_shell.rs), and what the frame recorded of them.
    side_shells: HashMap<String, side_shell::SideShell>,
    side_frame: RefCell<side_shell::SideFrame>,
    /// The history panel's state (Ctrl+R), kept while the window is open: its scope and switches survive closing it.
    history: history_panel::HistoryPanel,
    /// The worktree menu, dialog, list and Remove question.
    worktrees: worktree_tabs::WorktreeTabs,
    /// The config's `worktree_folder` template.
    worktree_template: String,
    palette: Palette,
    text: TextSettings,
    trace: SharedTrace,
    blink: Blink,
    kit: Kit,
    colors: Colors,
    post_ai: bool,
    overrides: StartupOverrides,
    gnome_blink: Option<(bool, u32, u32)>,
    live: LiveSettings,
    /// The themes Settings offers and the window draws with, read again with the settings file.
    themes: ThemeStore,
    /// A theme Settings shows while its row is highlighted with the arrows, not yet saved.
    theme_preview: Option<String>,
    /// Omarchy's current theme, looked at on every settings poll (omarchy_follow.rs).
    omarchy: crate::omarchy_follow::Follow,
    /// What the notice says about Omarchy's theme now, so it can be taken back when the file is fixed.
    omarchy_notice: Option<String>,
    /// The notice naming an unknown `corner_roundness` value, while the file holds one.
    corners_notice: Option<String>,
    /// The window background last asked of the platform: transparent while the opacity is below 1.
    background: WindowBackgroundAppearance,
    /// Carries programs' OSC 52 clipboard writes and reads between the panes and the desktop, as the config
    /// allows.
    clipboard: ClipboardBridge,
    /// Carries out the clipboard bridge's requests on the window's thread, where gpui's clipboard lives.
    _clipboard_requests: Task<()>,
    exec_tab: Option<String>,
    workspace: Workspace,
    panes: HashMap<String, (Entity<TerminalPane>, Subscription)>,
    status: Status,
    /// Bumped whenever `status` fields shown in side tabs change.
    status_rev: u64,
    /// Bumped whenever `colors`, the corner step or how text is smoothed change: what the cached side tabs are drawn
    /// with.
    colors_rev: u64,
    /// Bumped whenever side-tab-visible settings (`agent_programs`, etc.) change.
    settings_rev: u64,
    /// The last action's failure, shown in the status line until the next action succeeds.
    notice: Option<String>,
    /// The notice that said why masked text is held back: shown once in a window.
    masking_told: Option<String>,
    /// What the notice says about tabs and output not being saved, while they are not.
    saving_told: Option<String>,
    /// The session server takes the appearance with `run` (see [`WindowSetup::run_extras`]).
    run_extras: bool,
    /// The window's appearance now: dark or light, told to each new pane as BOLTTY_APPEARANCE.
    appearance: boltty_state::themes::Appearance,
    /// Stop agents ran and Resume agents has not since, as this window last told the server.
    agents_stopped: bool,
    /// The access switches as they were at Stop agents, kept over later looks (the fault `stop-stale-switches`).
    held_access: Option<BTreeMap<String, bool>>,
    /// The last long command to finish, shown in the status line (where no failure is) until the next action.
    finished: Option<String>,
    /// When the frame now being drawn started, while a frame trace is on.
    draw_started: Option<Instant>,
    drag: Option<Drag>,
    /// The pane the keyboard came from with Ctrl+F6; Escape in the controls returns it there.
    controls_from: Option<String>,
    places: Places,
    /// Where the side tabs' rows and headers were drawn, for their drags (side_drag.rs).
    side_places: side_drag::SidePlaces,
    /// The side tabs' view, drawn from gpui's cache (side_view.rs).
    side_view: Entity<side_view::SideView>,
    /// The title bar's tabs, drawn from the same cache (top_tabs.rs).
    top_tabs: top_tabs::TopTabs,
    /// Dragging tabs between windows (window_drag.rs).
    window_drag: window_drag::WindowDrag,
    /// The last read of the workspace brought a pane this window did not have.
    tabs_came: bool,
    /// Moving whole projects to other windows.
    moves: project_move::ProjectMoves,
    /// Compose-mark landmarks drawn this frame and the last one.
    compose_marks: std::cell::Cell<(u32, u32)>,
    tools: Tools,
    /// What the panes' command inputs share; a Classic pane has no input.
    inputs: SharedInput,
    /// The reads of the saved commands the inputs offer (saved_recall.rs).
    saved_recall: saved_recall::SavedRecall,
    /// Which panes are Classic, and whether new ones start Classic (classic_pane.rs).
    classic: classic_pane::ClassicPanes,
    /// The compose settings and spelling every pane's box shares.
    compose: SharedCompose,
    /// The floating screen open above the panes, if any.
    popover: Popover,
    /// The pane's find bar while it is open.
    find: Option<find_bar::FindBar>,
    palette_state: command_palette::PaletteState,
    pane_menu: context_menu::PaneMenu,
    editor_menu: editor_menu::EditorMenu,
    /// The agent tools the picker offers, and the one being started.
    agent_tools: AgentTools,
    /// The config's agent tools, which name a pane's program as an agent in the side tabs.
    agent_programs: Vec<boltty_state::config::AgentTool>,
    editors: Editors,
    tab_style: TabStyle,
    tab_groups: TabGroups,
    /// Where the side panels sit (side_panels.rs).
    sides: side_panels::Sides,
    /// The agent cards in the window's corner (agent_cards.rs).
    agent_cards: agent_cards::AgentCards,
    /// Open file (Ctrl+Shift+O) while its prompt is open.
    open_file: Option<open_file::OpenFilePrompt>,
    /// About Boltty while its dialog is open (about.rs).
    about: Option<about::AboutDialog>,
    /// The first-start card, while it waits for an answer.
    first_start: Option<first_start::FirstStart>,
    /// Whether the settings file turned AI features off when the window last read it.
    file_ai_off: bool,
    config_file: Option<PathBuf>,
    side: SideTabs,
    /// Renaming a tab: its field, its menu and the clicks that start it (tab_rename.rs).
    rename: tab_rename::State,
    /// Tabs the user put in a project or group of their choice.
    own_places: own_places::OwnPlaces,
    /// The window groups: this window's own, the others, and the entries that move tabs between them (windows.rs).
    windows: windows::Windows,
    /// The server's instance and whether it is Light (instance.rs).
    instance: instance::InstanceLook,
    /// Reopen closed window… and its End its shells… question, while open (closed_windows.rs).
    closed_dialog: Option<closed_windows::ClosedDialog>,
    /// The other open windows' projects the project switcher lists, read when it opens (project_switcher.rs).
    other_projects: Vec<project_switcher::OtherProject>,
    /// Settings > Servers: its reads of the servers, its card menu and its questions (servers_page.rs).
    servers_page: servers_page::ServersPage,
    /// When the window first drew each pane question, by its id, for the card's countdown.
    question_seen: std::cell::RefCell<HashMap<u64, Instant>>,
    /// The pane question whose card the last frame drew.
    question_drawn: Option<u64>,
    /// What the last reads of the work trees found (pane_changes.rs).
    changes: pane_changes::Counts,
    /// The open font menu's families, in its order, the setting it writes and the family it shows checked.
    font_families: Vec<String>,
    font_menu_key: &'static str,
    font_menu_current: String,
    /// The open model menu of an AI help model choice: the setting it writes and its choices.
    model_menu: Option<model_menu::ModelMenu>,
    /// Reset page to defaults, asking first: the lines it lists and the settings it writes.
    reset_confirm: Option<reset_confirm::ResetConfirm>,
    /// What gives way to the panes in a narrow window, worked out for each frame.
    give_way: give_way::GiveWay,
    /// The Settings window over this one, open or closed, with the settings file's store.
    settings: SettingsWindow,
    /// The settings file's problem the notice last said, and one seen once that is said if it stays.
    settings_problem: Option<String>,
    settings_problem_seen: Option<String>,
    /// What the notice says about others who can change the settings, while they can.
    settings_open: Option<String>,
    /// The line that says the session server runs another build, while it does.
    build_notice: Option<String>,
    _status: Task<()>,
    /// The window's session server: whether it still answers, and the next one once it has gone.
    server: server_control::ServerLink,
    /// The question before Restart session server or Stop session server.
    server_ask: Option<server_control::ServerAsk>,
    /// Checks that the server answers and moves the window onto a new one (server_control.rs).
    _server_watch: Task<()>,
    /// Waits for the server's workspace to change (a tab switched or opened by another owner) and applies it at once.
    _workspace_follow: Task<()>,
    /// The lane a key reads the server's workspace on before it acts (catch_up.rs).
    catch_up_lane: catch_up::CatchUpLane,
    /// Reads the changes of the work trees on screen, one at a time, off the window's thread.
    _changes_poll: Task<()>,
    /// Looks at the settings file for changes made outside the window.
    _settings_poll: Task<()>,
    /// Under a test clock (a build with control-faults), draws a frame when the clock steps while something moves.
    _motion_clock: Option<Task<()>>,
    /// Draws a frame when the window gains or loses focus, which starts or stops the badges' animation.
    _activation: Subscription,
    _appearance: Subscription,
    /// The focus claim the session server last took from this window: the tab that has the keyboard, or none.
    published_focus: Option<Option<String>>,
    /// Agent sessions' states for the side tabs, status line and tools panel (agent_tabs.rs).
    agent_tabs: agent_tabs::AgentTabs,
    /// The server's `agent_look` reply that came with the last status tick, kept out of `status` so it never draws
    /// a frame by itself (agent_tabs.rs reads it), with the window's `post_ai` as that tick's request left.
    ticked_agent_look: Option<(bool, Value)>,
    /// Whether the status ticks bring that summary (a server that offers `status`); otherwise agent_tabs.rs asks.
    ticks_agent_look: bool,
    /// A close that waits for unsaved editor files to be answered (close_guard.rs).
    closing: Option<close_guard::Hold>,
    /// The window's last tab is gone and unsaved editor files keep the window (close_guard.rs).
    stranded: bool,
    /// The folder the shown tab was last seen in, for the shell that takes a lost one's place.
    last_folder: Option<String>,
    /// The close question, from the moment of a close that may lose something until it is answered.
    ask: Option<close_question::Ask>,
    ask_gen: u64,
    /// A close was confirmed in this window (a planted fault remembers it).
    answered_yes: bool,
    /// Whether each pane's last prompt mark showed it at its prompt (read only by two planted faults).
    prompt_seen: HashMap<String, bool>,
    /// The programs a close does not ask about.
    close_quiet: Vec<String>,
    /// Whether the close key is held: a press while it is counts as a repeat (close_key.rs).
    close_key: close_key::CloseKey,
    /// The host's link in a window for a host's server (remote_link.rs).
    remote: Option<remote_link::RemoteLink>,
    /// Connect to host…'s picker while it is open (host_picker.rs).
    host_picker: host_picker::HostPicker,
}

impl MainWindow {
    pub fn new(setup: WindowSetup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let remote = setup
            .remote
            .map(|remote| remote_link::RemoteLink::new(remote, &setup.client));
        let status = cx.spawn_in(window, async move |this, cx| {
            // Which commands in each pane have finished, so one that ran long sends its notice once; it lives as
            // long as the window, which is attached to one server.
            let mut notifications = NotificationTracker::new();
            // A server that offers `status` answers the whole look in one request (read_status).
            let mut one_request: Option<bool> = None;
            // The Files tool's git states have a thread of their own, started when they are first shown.
            let mut files_lane: Option<Lane> = None;
            // The first look runs at once, so the status line, chips and tools are filled in with the window's
            // startup frames rather than a second later, when the window would otherwise be idle.
            loop {
                let Ok((
                    (client, asked_with),
                    (ids, splits),
                    (query, files_apart),
                    inputs,
                    (panes, notify_after, program_notices),
                )) = this.update_in(cx, |this, window, cx| {
                    let focused = this.focused_pane(window, cx);
                    // Every pane has its chip row, a Classic pane too.
                    let inputs: Vec<String> = this.panes.keys().cloned().collect();
                    if one_request.is_none() && this.kit.record().faults().status_per_pane() {
                        one_request = Some(false);
                    }
                    (
                        (this.client.clone(), this.post_ai),
                        (this.tab_focuses(), this.split_leaves()),
                        (
                            this.tools_query(focused),
                            !this.kit.record().faults().files_hold_the_look(),
                        ),
                        inputs,
                        (
                            this.panes.keys().cloned().collect::<Vec<_>>(),
                            this.live.notify_after_seconds,
                            !this.kit.record().faults().program_notice_ignored(),
                        ),
                    )
                })
                else {
                    break;
                };
                let known = one_request;
                let (mut status, tracker, finished, one, query, client) = cx
                    .background_executor()
                    .spawn(async move {
                        let one = known.unwrap_or_else(|| {
                            request_log::exchange(&client, 3, "hello", &json!({}))
                                .is_ok_and(|hello| hello["status"] == true)
                        });
                        let status =
                            read_status(&client, &ids, &splits, &inputs, &query, one, !files_apart);
                        // Finished commands are read in every pane, shown or not, as today's window does; each
                        // that ran long enough has sent its desktop notice by the time this returns.
                        let finished =
                            notifications.poll_client(&client, &panes, notify_after, false, None);
                        // Programs' own notifications (OSC 9 and 777) go to the desktop unless Notify after is 0;
                        // the planted fault drops them.
                        if program_notices {
                            let _ = notifications.poll_program_notices(&client, notify_after > 0);
                        }
                        (status, notifications, finished, one, query, client)
                    })
                    .await;
                notifications = tracker;
                one_request = Some(one);
                let applied = this.update_in(cx, |this, window, cx| {
                    // Without a server there is nothing to look at; the notice says why (server_control.rs).
                    if this.server.lost() || this.client.is_closed() {
                        this.close_tick(window, cx);
                        return;
                    }
                    match finished {
                        Ok(finished) => {
                            if let Some(last) = finished.last() {
                                this.finished = Some(this.finished_notice(last));
                                cx.notify();
                            }
                        }
                        Err(why) => {
                            this.notice = Some(format!("reading finished commands: {why}"));
                            cx.notify();
                        }
                    }
                    if let Some(failure) = this.clipboard.take_error() {
                        this.notice = Some(failure);
                        cx.notify();
                    }
                    this.ticks_agent_look = status.agent_look.is_some();
                    this.ticked_agent_look =
                        status.agent_look.take().map(|look| (asked_with, look));
                    let moved = status.revision != this.workspace.revision;
                    // A tab's "needs you" holds across one look that finds its program not waiting (side_tabs.rs).
                    this.side.steady_needs(&mut status.side);
                    tools::hold_access(this.held_access.as_ref(), &mut status);
                    // The Files rows shown stay until the step below reads this look's.
                    if files_apart {
                        status.tools.keep_files(&this.status.tools);
                    }
                    this.remember_folder(&status.paths);
                    if status != this.status {
                        // The planted fault `tick-raw-look` counts any change of a raw look, the program's name too.
                        let raw = this.kit.record().faults().is("tick-raw-look") && this.status.side != status.side;
                        let seen = raw
                            || this.status.shows_other_than(&status, &this.agent_programs)
                            || this.trees_change_counts(&status.trees)
                            || this.kit.record().faults().redraw_unseen_change();
                        this.tell_masking_held(status.masking_held.as_deref());
                        this.tell_saving_problem(status.saving_problem.as_deref());
                        this.status = status;
                        this.status_rev = this.status_rev.wrapping_add(1);
                        this.follow_profile();
                        if seen {
                            cx.notify();
                        }
                    }
                    // New output in a tab not on screen draws the frame that marks it unread.
                    // A hidden pane's output asks for no frame of its own (pane.rs), so this is where its tab's
                    // unread mark gets drawn. The planted fault `hidden-unread-lost` leaves the check out.
                    if !this.kit.record().faults().is("hidden-unread-lost")
                        && this.unread_tabs(cx) != this.side.unread_shown
                    {
                        cx.notify();
                    }
                    if moved {
                        let before = this.panes.len();
                        let held = this.keyboard_holder(window, cx);
                        this.after_outside_change(held, window, cx);
                        this.ask_after_outside_close(before, window, cx);
                        // A change of the window's tabs may change its title (its projects).
                        this.windows.refresh(&this.client);
                        this.record_session_window();
                    }
                    this.close_tick(window, cx);
                    this.ask_tick(window, cx);
                    this.note_prompts(cx);
                });
                if applied.is_err() {
                    break;
                }
                // The Files tool's rows come in a step of their own: in a big repository their git states are the
                // slow part of the look, and what the rest of it found shows without waiting for them.
                if files_apart && query.files_shown() {
                    let files = files_lane
                        .get_or_insert_with(|| Lane::start("files-states"))
                        .run(move || tools::read_files(&client, &query))
                        .await
                        .flatten();
                    let applied = this.update(cx, |this, cx| {
                        if this.status.tools.set_files(files) {
                            cx.notify();
                        }
                    });
                    if applied.is_err() {
                        break;
                    }
                }
                cx.background_executor().timer(STATUS_INTERVAL).await;
            }
        });
        let workspace_follow = Self::follow_workspace(window, cx);
        let catch_up_lane = catch_up::CatchUpLane::default();
        catch_up_lane.prepare(&setup.client);
        let server_watch = Self::watch_server(window, cx);
        let on_workers = setup.kit.record().faults().is("reads-on-workers");
        let changes_poll = cx.spawn_in(window, async move |this, cx| {
            let lane = Lane::start("change-counts");
            let mut caches: HashMap<PathBuf, boltty_git::changes::Cache> = HashMap::new();
            loop {
                let Ok(due) = this.update_in(cx, |this, window, cx| this.changes_due(window, cx))
                else {
                    break;
                };
                let Some(top) = due else {
                    cx.background_executor().timer(pane_changes::TICK).await;
                    continue;
                };
                let reading = top.clone();
                let mut cache = caches.remove(&top).unwrap_or_default();
                let read = move || {
                        let started = Instant::now();
                        let result = boltty_git::changes::read_with_cache(&reading, &mut cache)
                            .map_err(|error| error.to_string());
                        let took = started.elapsed();
                        pane_changes::log_read_end(&reading, took);
                        let keep = match &result {
                            Ok(None) => None,
                            _ => Some(cache),
                        };
                        (result, keep, took)
                };
                // The planted `reads-on-workers` reads on whichever background thread is free.
                let done = if on_workers {
                    Some(cx.background_executor().spawn(async move { read() }).await)
                } else {
                    lane.run(read).await
                };
                let Some((result, cache, took)) = done else {
                    break;
                };
                if let Some(cache) = cache {
                    caches.insert(top.clone(), cache);
                }
                let Ok(old) = this.update(cx, |this, cx| this.changes_arrived(top, result, took, cx))
                else {
                    break;
                };
                if let Some(old) = old {
                    lane.send(move || drop(old));
                }
            }
        });
        let settings_poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(t::SETTINGS_POLL_MS))
                    .await;
                if this
                    .update_in(cx, |this, _, cx| this.settings_poll(cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        // Whether the server keeps window groups decides how the window entries show (windows.rs); its instance and
        // profile, how a Light server's window greys its AI and agent controls (instance.rs).
        let hello = request_log::exchange(&setup.client, 3, "hello", &json!({})).unwrap_or_default();
        setup.kit.record().declare_screen(settings::SCREEN);
        setup.kit.record().declare_screen(closed_windows::SCREEN);
        setup.kit.record().declare_screen(windows::MOVE_SCREEN);
        setup.kit.record().declare_screen(project_move::MENU_SCREEN);
        setup.kit.record().declare_screen(own_places::SCREEN);
        let moves_tabs = hello["capabilities"].as_array().is_some_and(|all| all.iter().any(|name| name == "tabs_move"));
        let mut settings = SettingsWindow::new(setup.config_file.clone(), cx);
        settings.set_post_ai(setup.post_ai, setup.overrides.post_ai);
        settings.set_themes(
            crate::window_theme::ThemeLists::of(&setup.themes),
            setup.colors.clone(),
            None,
            None,
        );
        settings.set_faults(setup.kit.record().faults());
        let instance = instance::InstanceLook::from_hello(&hello);
        settings.set_light(instance.light.then(|| instance.name.clone()));
        let live = setup.live;
        let (clipboard, requests) =
            ClipboardBridge::start(setup.client.clone(), live.osc52_write, live.osc52_read);
        let clipboard_requests = Self::serve_clipboard(requests, cx);
        let every_tab = settings
            .config()
            .is_some_and(|config| config.window_tabs == boltty_state::config::WindowTabs::All);
        let mut windows = windows::Windows::new(&hello, every_tab);
        windows.own = setup.client.window();
        let mut this = Self {
            client: setup.client,
            windows,
            instance,
            history: history_panel::HistoryPanel::default(),
            worktrees: worktree_tabs::WorktreeTabs::default(),
            worktree_template: setup.worktree_folder.clone(),
            palette: setup.palette,
            text: setup.text,
            trace: setup.trace,
            blink: setup.blink,
            kit: setup.kit,
            colors: setup.colors,
            post_ai: setup.post_ai,
            overrides: setup.overrides,
            gnome_blink: setup.gnome_blink,
            live,
            themes: setup.themes,
            omarchy: setup.omarchy,
            omarchy_notice: None,
            corners_notice: None,
            theme_preview: None,
            // Every window opens opaque; the first frame asks for a transparent one when the opacity wants it.
            background: WindowBackgroundAppearance::Opaque,
            clipboard,
            _clipboard_requests: clipboard_requests,
            exec_tab: setup.exec_tab,
            workspace: Workspace {
                revision: 0,
                groups: Vec::new(),
                active: 0,
            },
            panes: HashMap::new(),
            status: Status::default(),
            status_rev: 0,
            colors_rev: 0,
            settings_rev: 0,
            notice: setup.start_notice.clone(),
            settings_problem: settings.problem_notice(),
            settings_problem_seen: None,
            settings_open: None,
            build_notice: setup.build_notice.clone(),
            masking_told: None,
            saving_told: None,
            run_extras: setup.run_extras,
            appearance: setup.appearance,
            agents_stopped: false,
            held_access: None,
            finished: None,
            draw_started: None,
            drag: None,
            controls_from: None,
            places: Places::default(),
            side_places: side_drag::SidePlaces::default(),
            side_view: {
                let main = cx.weak_entity();
                cx.new(|_| side_view::SideView { main })
            },
            top_tabs: top_tabs::TopTabs::new(cx),
            window_drag: window_drag::WindowDrag::default(),
            tabs_came: false,
            moves: project_move::ProjectMoves::new(moves_tabs),
            compose_marks: std::cell::Cell::default(),
            help: help_panel::HelpPanel::default(),
            side_shells: HashMap::new(),
            side_frame: RefCell::new(side_shell::SideFrame::default()),
            agent_tools: AgentTools::new(setup.agent_programs.clone(), setup.agent_pane_access),
            agent_programs: setup.agent_programs.clone(),
            tools: Tools::new(
                setup.tools_open,
                setup.tools,
                setup.agent_programs,
                setup.tree_lines,
            ),
            compose: SharedCompose::new(setup.compose.clone()),
            inputs: SharedInput::new(&setup.line_input_programs, setup.history_ctrl_r),
            saved_recall: saved_recall::SavedRecall::default(),
            classic: classic_pane::ClassicPanes::new(!setup.command_input),
            popover: Popover::default(),
            find: None,
            palette_state: command_palette::PaletteState::default(),
            pane_menu: context_menu::PaneMenu::default(),
            editor_menu: editor_menu::EditorMenu::default(),
            editors: Editors::new(
                setup.syntax,
                crate::editor_pane::LspHub::new(
                    setup.language_servers,
                    setup.editor_settings,
                    setup.lsp_restarts,
                ),
            ),
            tab_style: setup.tab_style,
            tab_groups: setup.tab_groups,
            agent_cards: agent_cards::AgentCards::default(),
            open_file: None,
            about: None,
            closed_dialog: None,
            other_projects: Vec::new(),
            servers_page: servers_page::ServersPage::default(),
            first_start: None,
            file_ai_off: setup.file_ai_off,
            sides: side_panels::Sides {
                tabs: setup.side_tabs_side,
                tools: setup.tools_panel_side,
                order: setup.side_panel_order,
            },
            config_file: setup.config_file,
            side: SideTabs::new(cx.focus_handle()),
            rename: tab_rename::State::new(cx.focus_handle()),
            own_places: own_places::OwnPlaces::new(&hello, cx.focus_handle()),
            question_seen: std::cell::RefCell::new(HashMap::new()),
            question_drawn: None,
            changes: pane_changes::Counts::default(),
            font_families: Vec::new(),
            font_menu_key: "font_family",
            font_menu_current: String::new(),
            model_menu: None,
            reset_confirm: None,
            give_way: give_way::GiveWay::default(),
            settings,
            _status: status,
            server: server_control::ServerLink::new(setup.socket.clone()),
            server_ask: None,
            _server_watch: server_watch,
            _workspace_follow: workspace_follow,
            catch_up_lane,
            _settings_poll: settings_poll,
            _motion_clock: crate::motion::watch_clock(window, cx),
            _changes_poll: changes_poll,
            _activation: cx.observe_window_activation(window, |this, window, cx| {
                let tab = this.focused_pane(window, cx);
                this.publish_focus(window, tab);
                if window.is_window_active() {
                    this.read_saved_recall(saved_recall::Why::Focus, cx);
                }
                cx.notify();
            }),
            // The desktop switched between dark and light: a window on "system" follows at once.
            _appearance: cx.observe_window_appearance(window, |this, window, cx| {
                let faults = this.kit.record().faults();
                if crate::window_theme::set_desktop_appearance(window.appearance(), faults) {
                    this.apply_theme(cx);
                    cx.notify();
                }
            }),
            published_focus: None,
            agent_tabs: agent_tabs::AgentTabs::start(window, cx),
            ticked_agent_look: None,
            ticks_agent_look: false,
            closing: None,
            stranded: false,
            last_folder: None,
            ask: None,
            ask_gen: 0,
            answered_yes: false,
            prompt_seen: HashMap::new(),
            close_quiet: setup.close_without_asking.clone(),
            close_key: close_key::CloseKey::default(),
            remote,
            host_picker: host_picker::HostPicker::default(),
        };
        if !this.kit.record().faults().is("fake-release-counts") {
            close_key::real_releases(window);
        }
        // The window manager's close stops while an editor holds unsaved files (close_guard.rs).
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| {
                this.window_closes(window, cx)
            })
            .unwrap_or(true)
        });
        crate::window_frame::watch(window);
        // A Light server cannot have AI features on, so its window never asks about them (the planted fault
        // `light-shows-ai-card` asks anyway).
        if setup.ask_ai && (!this.instance.light || this.kit.record().faults().is("light-shows-ai-card")) {
            let faults = this.kit.record().faults();
            this.first_start = Some(first_start::FirstStart::open(faults, window, cx));
        }
        this.after_change(window, cx);
        this.read_saved_recall(saved_recall::Why::Changed, cx);
        // The window's group as the server lists it: its title for the record, and the banner of a reopened window.
        this.windows.refresh(&this.client);
        this.record_session_window();
        if setup.reopened {
            this.reopened_banner();
        }
        if let Some(host) = this.remote_host().map(str::to_owned) {
            host_picker::remember(&host);
            // Accounts & models shows the host's notice and greyed cards however Settings reaches it.
            this.settings.accounts().remote = Some(host);
            this.watch_remote(window, cx);
        }
        let start_config = this.settings.config().cloned().unwrap_or_default();
        this.apply_corners(&start_config);
        // The colours once more with everything in place: the record's theme line and Omarchy's notice from the start.
        this.apply_theme(cx);
        if setup.opens_with >= 2 {
            // After the first frame, so the new pane is sized from the measured one.
            cx.on_next_frame(window, |this, window, cx| {
                // The opening split is not the user's action: the start's notice stays unless the split fails.
                let start = this.notice.take();
                this.act(window, cx, |this, window, cx| {
                    this.split(Axis::Rows, window, cx)
                });
                if this.notice.is_none() {
                    this.notice = start;
                }
            });
        }
        this
    }

    /// Each tab's focused pane, in tab order.
    fn tab_focuses(&self) -> Vec<String> {
        self.workspace
            .groups
            .iter()
            .map(|group| group.focus.clone())
            .collect()
    }

    /// Reads the workspace back from the server, starts a pane for each new id and drops the panes that are gone.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let workspace = self
            .client
            .workspace_get()
            .map_err(|e| format!("reading the workspace: {}", e.message))?;
        if workspace.groups.is_empty() && self.keeps_unsaved(cx) {
            self.strand(workspace.revision, window, cx);
            return Ok(());
        }
        self.stranded = false;
        let leaves: Vec<String> = workspace
            .groups
            .iter()
            .flat_map(|group| group.layout.leaves())
            .collect();
        let before_panes = self.panes.len();
        self.panes.retain(|id, _| leaves.contains(id));
        let mut panes_changed = self.panes.len() != before_panes;
        self.classic.keep_only(&leaves);
        // Programs in every pane, shown or not, may use the clipboard.
        self.clipboard.set_panes(leaves.clone());
        let mut came = false;
        for id in leaves {
            if !self.panes.contains_key(&id) {
                came = true;
                let pane = self.start_pane(id.clone(), window, cx)?;
                self.panes.insert(id, pane);
                panes_changed = true;
            }
        }
        if panes_changed {
            self.side.bump_pane_rev();
        }
        self.workspace = workspace;
        self.remember_startup_names();
        self.tabs_came |= came;
        Ok(())
    }

    /// Carries out the clipboard bridge's requests on the window's thread, where gpui's clipboard lives.
    fn serve_clipboard(
        requests: async_channel::Receiver<clipboard_bridge::ClipboardRequest>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while let Ok(request) = requests.recv().await {
                if this
                    .update(cx, |_, cx| clipboard_bridge::serve(request, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
    }

    /// A new clipboard bridge on the window's current client (after it moved to another server), with the rules the
    /// old one had; the next sync gives it the panes.
    fn restart_clipboard(&mut self, cx: &mut Context<Self>) {
        let (clipboard, requests) = ClipboardBridge::start(
            self.client.clone(),
            self.live.osc52_write,
            self.live.osc52_read,
        );
        self.clipboard = clipboard;
        self._clipboard_requests = Self::serve_clipboard(requests, cx);
    }

    /// Applies the live settings: the clipboard bridge takes the new OSC 52 rules, every pane draws its blocks as
    /// cards or quiet lines, and the rest is read where it is drawn or used. Under the `status-line-not-live` and
    /// `block-style-not-live` faults the status line and the blocks keep what they show, though the file changed.
    fn apply_live(&mut self, live: LiveSettings, cx: &mut Context<Self>) {
        let mut live = live;
        let faults = self.kit.record().faults();
        if faults.status_line_not_live() {
            live.status_line = self.live.status_line;
        }
        if faults.block_style_not_live() {
            live.cards = self.live.cards;
        }
        self.clipboard.set_rules(live.osc52_write, live.osc52_read);
        if live.cards != self.live.cards {
            for (pane, _) in self.panes.values() {
                pane.update(cx, |pane, cx| pane.set_cards(live.cards, cx));
            }
        }
        // The side tabs' rows are kept between frames and show the counts: a switch of the setting redraws them (the
        // planted `counts-switch-unseen` does not tell them).
        if live.change_counts != self.live.change_counts
            && !self.kit.record().faults().is("counts-switch-unseen")
        {
            self.changes.touch();
        }
        self.live = live;
    }

    /// Writes the applied settings that no pixel of a test window shows on the main window's screen line of the
    /// control record, each frame: the opacity (a test display has no compositor), the long-command notice's
    /// threshold, the cursor's blink, and the two fonts.
    fn record_settings(&self) {
        if !self.kit.record().enabled() {
            return;
        }
        let blink_ms = u64::try_from(self.blink.half.as_millis() * 2).unwrap_or(u64::MAX);
        let fields = json!({
            "opacity": (f64::from(self.live.opacity) * 100.0).round() / 100.0,
            "notify_after_seconds": self.live.notify_after_seconds,
            "cursor_blink": self.blink.enabled,
            "cursor_blink_time_ms": blink_ms,
            "cursor_blink_timeout_s": self.blink.timeout.as_secs(),
            "ui_font": interface_font().as_ref(),
            "terminal_font": self.text.family.as_ref(),
        });
        if let Value::Object(fields) = fields {
            self.kit.record().set_screen_fields(SCREEN, fields);
        }
    }

    fn start_pane(
        &mut self,
        tab: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(Entity<TerminalPane>, Subscription), String> {
        let watch_exit = self.exec_tab.as_deref() != Some(tab.as_str());
        let (link, updates) = Link::start(&self.client, tab.clone(), watch_exit)?;
        self.start_classic(&tab);
        let setup = PaneSetup {
            client: self.client.clone(),
            tab: tab.clone(),
            palette: self.palette.clone(),
            colors: self.colors.clone(),
            record: self.kit.record().clone(),
            home: self.home_folder(),
            host: self.remote_host().map(str::to_owned),
            input: self.pane_input(&tab).cloned(),
            text: self.text.clone(),
            size_sent: (0, 0),
            link,
            updates,
            trace: Rc::clone(&self.trace),
            blink: self.blink,
            cards: self.live.cards,
            kit: self.kit.clone(),
            post_ai: self.post_ai,
            compose: self.compose.clone(),
            side_rev: std::sync::Arc::clone(&self.side.pane_rev),
        };
        let pane = cx.new(|cx| TerminalPane::new(setup, window, cx));
        // A click, a key or the window giving the pane the keyboard makes it its tab's focused pane on the server too.
        let focused = tab.clone();
        let focus = pane.read(cx).focus_handle().clone();
        let focus_in = cx.on_focus_in(&focus, window, move |this, window, cx| {
            this.mark_primary(&focused, cx);
            this.pane_focused(&focused);
            this.publish_focus(window, Some(focused.clone()));
        });
        let events = cx.subscribe_in(
            &pane,
            window,
            move |this, pane, event, window, cx| match event {
                PaneEvent::Finished => this.pane_finished(&tab, window, cx),
                PaneEvent::Menu(at) => this.open_pane_menu(&tab, *at, window, cx),
                // A key answered the pane's bell or notification: the side tab's "needs you" goes.
                PaneEvent::Answered => cx.notify(),
                PaneEvent::StartAgent { text, split } => {
                    this.start_agent_from_input(&tab, text.clone(), *split, window, cx)
                }
                PaneEvent::Ask { question, anyway } => {
                    this.ask_question(&tab, question.clone(), *anyway, window, cx)
                }
                PaneEvent::AskCancel => this.ask_cancel(&tab, cx),
                PaneEvent::OpenHelp => this.open_help(cx),
                PaneEvent::AskAbout {
                    block,
                    command,
                    exit,
                } => this.ask_about(&tab, block.clone(), command.clone(), *exit, window, cx),
                PaneEvent::Review => this.open_review(pane, window, cx),
                PaneEvent::OpenPath(link) => this.open_path_link(&tab, link.clone(), window, cx),
                PaneEvent::HistoryPanel { query } => {
                    this.open_history_panel(&tab, query.clone(), window, cx)
                }
            },
        );
        Ok((pane, Subscription::join(events, focus_in)))
    }

    /// Follows the server's workspace: one long `workspace_wait` on a connection of its own, renewed as each ends, so
    /// a tab switched by another owner is shown (and the tab left stops fetching its screen) within a frame or two
    /// instead of at the next status tick. It waits a status tick before asking again only while the server is ahead
    /// of what the window could take; a window whose own read is newer than the wait's answer asks again at once. A
    /// wait that fails is given a new connection at once, and a status tick later when the new one fails too before
    /// it answers. A server without the wait, and the planted faults `workspace-poll` and `split-target-stale`, leave
    /// it to the status tick.
    fn follow_workspace(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let Ok(faults) = this.update(cx, |this, _| this.kit.record().faults()) else {
                return;
            };
            if faults.workspace_poll() || faults.split_target_stale() {
                return;
            }
            // A gate's planted lane failure (control_record::lane_fail_once), spent on the first wait.
            let mut fail_once = crate::control_record::lane_fail_once();
            // Failures since the last answer: the first reconnects at once, the next ones a status tick apart.
            let mut failures = 0_u32;
            loop {
                if failures > 1 {
                    cx.background_executor().timer(STATUS_INTERVAL).await;
                    if this.update(cx, |_, _| ()).is_err() {
                        return;
                    }
                }
                // Each new lane comes from the window's connection of now, which a reconnect replaces. While that is
                // closed the lane waits for the reconnect: a lane forked from the closed connection would name itself
                // as the window before the reconnect has.
                let Ok(opening) = this.update(cx, |this, _| this.client.clone()) else {
                    return;
                };
                if opening.is_closed() {
                    cx.background_executor().timer(STATUS_INTERVAL / 10).await;
                    continue;
                }
                let lane = cx
                    .background_executor()
                    .spawn(async move {
                        let lane = opening.fork_owner().map_err(drop)?;
                        let hello =
                            request_log::exchange(&lane, 3, "hello", &json!({})).map_err(drop)?;
                        Ok::<_, ()>((hello["workspace_wait"] == true).then_some(lane))
                    })
                    .await;
                let lane = match lane {
                    Ok(Some(lane)) => lane,
                    // A server without the wait: the status tick follows the workspace.
                    Ok(None) => return,
                    // No connection now: try again, a status tick later, while the window lasts.
                    Err(()) => {
                        failures = failures.max(1) + 1;
                        continue;
                    }
                };
                loop {
                    let Ok(after) = this.update(cx, |this, _| this.workspace.revision) else {
                        lane.disconnect();
                        return;
                    };
                    let reply = if std::mem::take(&mut fail_once) {
                        // Refused at once, as a server that turned the wait down would.
                        eprintln!("workspace lane: injected failure");
                        Err(())
                    } else {
                        let waiting = lane.clone();
                        cx.background_executor()
                            .spawn(async move {
                                request_log::exchange(
                                    &waiting,
                                    3,
                                    "workspace_wait",
                                    &json!({"after": after, "timeout_ms": 30_000}),
                                )
                            })
                            .await
                            .map_err(drop)
                    };
                    let Ok(reply) = reply else {
                        // The planted `lane-ends-on-error` gives the lane up, as the window did before.
                        if faults.lane_ends_on_error() {
                            lane.disconnect();
                            return;
                        }
                        // The server went away or refused: a new connection.
                        failures += 1;
                        break;
                    };
                    failures = 0;
                    let revision = reply["revision"].as_u64();
                    let sleeps_when_ahead = faults.follow_sleeps_when_ahead();
                    let behind = this.update_in(cx, |this, window, cx| {
                        if revision.is_some_and(|revision| revision != this.workspace.revision) {
                            let before = this.panes.len();
                            let held = this.keyboard_holder(window, cx);
                            this.after_outside_change(held, window, cx);
                            this.ask_after_outside_close(before, window, cx);
                        }
                        // Still behind (the window could not take the change): wait before asking again. A window
                        // whose own read went past the answer is ahead, not behind, and asks again at once.
                        revision.is_some_and(|revision| {
                            if sleeps_when_ahead {
                                revision != this.workspace.revision
                            } else {
                                revision > this.workspace.revision
                            }
                        })
                    });
                    match behind {
                        Ok(true) => cx.background_executor().timer(STATUS_INTERVAL).await,
                        Ok(false) => {}
                        Err(_) => {
                            lane.disconnect();
                            return;
                        }
                    }
                }
                lane.disconnect();
            }
        })
    }

    /// After anything the person did that changed the workspace: it is read back and the active tab's focused pane
    /// gets the keyboard. A change made elsewhere goes through [`Self::after_outside_change`] instead.
    fn after_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.take_change(window, cx) {
            return;
        }
        let tab = self.focused_pane(window, cx);
        self.publish_focus(window, tab);
        cx.notify();
        // While Settings is open it keeps the keyboard; it gives it back to the pane when it closes. A close
        // question keeps it until it is answered.
        if self.settings.is_open() || self.asking() {
            return;
        }
        self.focus_active_pane(window, cx);
    }

    /// Reads the workspace back and keeps what follows from it. False when no tab is left and the window is quitting.
    fn take_change(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Err(message) = self.sync(window, cx)
            && !self.reconnect_due()
        {
            self.notice = Some(message);
        }
        self.rehome_editors();
        // A window that holds its own group and finds it empty quits even with a notice up: its last tab was moved
        // away (the server answers `window_gone` with an empty view), and its lanes' failures to reclaim the gone group
        // are no reason to stay. The planted fault `emptied-window-stays` keeps it open.
        let own = self.windows.own.is_some();
        let stays = own && self.kit.record().faults().is("emptied-window-stays");
        // A window whose last project was sent away waits until the other window has all of it.
        let stays = stays || self.project_leaving();
        if self.workspace.groups.is_empty() && !stays && (self.notice.is_none() || own) {
            cx.quit();
            return false;
        }
        // Tabs that came in may be a project sent here, whose files wait on the server.
        if std::mem::take(&mut self.tabs_came) {
            self.take_sent_project(window, cx);
        }
        // A tab whose focused pane is new is titled now, not at the next look, so its title does not jump.
        for id in self.tab_focuses() {
            if !self.status.folders.contains_key(&id)
                && let Some(folder) = folder_of(&self.client, &id)
            {
                self.status.folders.insert(id, folder);
                self.status_rev = self.status_rev.wrapping_add(1);
            }
        }
        true
    }

    /// Runs an action, keeping its failure for the status line.
    fn act(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> Result<(), String>,
    ) {
        self.notice = action(self, window, cx).err();
        self.finished = None;
        // A close question that waits for the server changed nothing yet; reading the workspace now would hold
        // the window up as long as the server does not answer.
        if self.ask.as_ref().is_some_and(|ask| ask.pending()) {
            cx.notify();
            return;
        }
        self.after_change(window, cx);
    }

    /// The status line's words for a long command that finished: its pane, as the tools panel names panes, and
    /// its exit code. The command's own text never reaches the notice.
    fn finished_notice(&self, finished: &Notification) -> String {
        let place = self
            .workspace
            .groups
            .iter()
            .enumerate()
            .find_map(|(index, group)| {
                let pane = group
                    .layout
                    .leaves()
                    .iter()
                    .position(|id| *id == finished.tab_id)?;
                Some(crate::recent::pane_label(&self.tab_title(index), pane))
            })
            .unwrap_or_else(|| "a closed pane".to_owned());
        match finished.exit_code {
            Some(code) => format!("Finished in {place}, exit {code}"),
            None => format!("Finished in {place}"),
        }
    }

    /// Tells the session server which tab has the keyboard: `tab` while this window is the active one, nothing while
    /// it is not. The server uses it to notify only for what the person is not looking at. Sent when it changes; the
    /// server drops the claim when this window disconnects.
    fn publish_focus(&mut self, window: &Window, tab: Option<String>) {
        if self.kit.record().faults().no_focus_report() {
            return;
        }
        let claim = tab.filter(|_| window.is_window_active());
        if self.published_focus.as_ref() == Some(&claim) {
            return;
        }
        if self
            .client
            .exchange(3, "focus_set", &json!({"tab_id": claim}))
            .is_ok()
        {
            self.published_focus = Some(claim);
        }
    }

    /// The pane that has the keyboard, else the active tab's focused pane.
    fn focused_pane(&self, window: &Window, cx: &App) -> Option<String> {
        let group = self.workspace.groups.get(self.workspace.active)?;
        group
            .layout
            .leaves()
            .into_iter()
            .find(|id| {
                self.panes
                    .get(id)
                    .is_some_and(|pane| pane.0.read(cx).focus_handle().is_focused(window))
            })
            .or_else(|| Some(group.focus.clone()))
    }

    /// Keys while a control has the keyboard: Tab and Shift+Tab walk the controls in reading order and wrap;
    /// Escape gives the keyboard back to the pane it came from. True when the key was one of these.
    fn controls_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if chord.mods.ctrl || chord.mods.alt || !self.kit.has_focus(window) {
            return false;
        }
        match chord.key {
            Key::Tab => self.kit.focus_step(!chord.mods.shift, window, cx),
            // An editor's find widget closes itself and gives the keyboard back to its text.
            Key::Escape if self.editor_find_focused(window, cx) => false,
            // So does whatever else is open in an editor that holds the keyboard: its outline, a field, a card.
            Key::Escape if self.editor_popup_escape(window, cx) => true,
            Key::Escape => {
                let pane = self
                    .controls_from
                    .take()
                    .or_else(|| self.focused_pane(window, cx))
                    .and_then(|id| self.panes.get(&id))
                    .map(|pane| pane.0.read(cx).focus_handle().clone());
                if let Some(handle) = pane {
                    window.focus(&handle, cx);
                }
                true
            }
            _ => false,
        }
    }

    fn pane_size(&self, id: Option<&str>, cx: &App) -> (usize, usize) {
        id.and_then(|id| self.panes.get(id))
            .map(|pane| pane.0.read(cx).size_sent())
            .filter(|&(rows, cols)| rows > 0 && cols > 0)
            .unwrap_or((24, 80))
    }

    /// Writes the workspace to the server, which answers with its new revision.
    fn save(&mut self) -> Result<(), String> {
        self.workspace = self
            .client
            .workspace_set(&self.workspace)
            .map_err(|e| format!("saving the workspace: {}", e.message))?;
        Ok(())
    }

    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let source = self.focused_pane(window, cx);
        let (rows, cols) = self.pane_size(source.as_deref(), cx);
        let id = self.spawn_terminal(source.as_deref(), rows, cols)?;
        self.sync(window, cx)?;
        self.workspace.active = self
            .workspace
            .groups
            .iter()
            .position(|group| group.layout.contains(&id))
            .ok_or("the new tab is missing from the workspace")?;
        self.save()
    }

    /// Splits the focused pane, the new pane to the right (`Axis::Columns`) or below (`Axis::Rows`), starting in
    /// the focused pane's folder. The server opens every new terminal as a tab of its own, so the new pane is then
    /// moved into the split; if the workspace changed meanwhile, it stays a tab, as in today's window.
    fn split(
        &mut self,
        axis: Axis,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let target = self
            .focused_pane(window, cx)
            .ok_or("there is no pane to split")?;
        let area = self.grid_area(&target, window, cx);
        let group = self
            .workspace
            .groups
            .iter()
            .find(|group| group.layout.contains(&target))
            .ok_or("the pane to split has closed")?;
        // Refuse a split that cannot leave both panes their minimum before starting a terminal for it.
        group
            .layout
            .clone()
            .split(&target, "\u{0}new".into(), axis, area.clone())?;
        let (rows, cols) = self.pane_size(Some(&target), cx);
        let (rows, cols) = match axis {
            Axis::Columns => (rows, (cols / 2).max(1)),
            Axis::Rows => ((rows / 2).max(1), cols),
        };
        let id = self.spawn_terminal(Some(&target), rows, cols)?;
        self.sync(window, cx)?;
        self.workspace
            .groups
            .retain(|group| group.layout.leaves() != [id.clone()]);
        let index = self
            .workspace
            .groups
            .iter()
            .position(|group| group.layout.contains(&target))
            .ok_or("the pane to split has closed; the new terminal is a tab of its own")?;
        let group = &mut self.workspace.groups[index];
        group.layout.split(&target, id.clone(), axis, area)?;
        group.focus = id;
        self.workspace.active = index;
        self.save()
    }

    /// The panes' area in cells, for the split rules' minimum sizes.
    fn grid_area(&self, sample: &str, window: &Window, cx: &App) -> Rect {
        let (cell_width, line_height) = self
            .panes
            .get(sample)
            .and_then(|pane| pane.0.read(cx).cell_size())
            .unwrap_or(FALLBACK_CELL);
        let viewport = window.viewport_size();
        // The hairlines under the title bar and beside the tools panel and the side tabs take their own device pixel.
        let hairline = t::hairline(window.scale_factor());
        let mut beside = 0.0;
        if self.tools_shown() {
            beside += t::SIDE_COLUMN_WIDTH + hairline;
        }
        if self.vertical() {
            beside += self.side_width() + hairline;
        }
        let help = self.help_width();
        if help > 0.0 {
            beside += help + hairline;
        }
        let width = f32::from(viewport.width) - beside - 2.0 * PANE_PADDING;
        let status = if self.live.status_line {
            t::STATUS_HEIGHT
        } else {
            0.0
        };
        let height = f32::from(viewport.height)
            - t::TITLE_BAR_HEIGHT
            - hairline
            - status
            - 2.0 * PANE_PADDING;
        Rect {
            col: 0,
            row: 0,
            cols: (width / cell_width).max(0.0) as usize,
            rows: (height / line_height).max(0.0) as usize,
        }
    }

    fn close_pane(
        &mut self,
        route: close_guard::Route,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let target = self
            .focused_pane(window, cx)
            .ok_or("there is no pane to close")?;
        self.request_close(vec![target], route, window, cx)
    }

    /// Closes terminals on the server, which takes them out of the workspace.
    fn close_terminals(&mut self, ids: &[String]) -> Result<(), String> {
        // Closing never touches a worktree's folder (Y126 A); the planted fault removes it.
        if self.kit.record().faults().close_removes_worktree() {
            for id in ids {
                self.remove_worktree_of_pane(id);
            }
        }
        for id in ids {
            self.client
                .request("close_tab", &json!({"tab_id": id}), true)
                .map_err(|e| format!("closing the pane: {}", e.message))?;
        }
        Ok(())
    }

    fn select_tab(&mut self, index: usize) -> Result<(), String> {
        if index >= self.workspace.groups.len() || index == self.workspace.active {
            return Ok(());
        }
        self.workspace.active = index;
        self.save()
    }

    fn pane_finished(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        // A program that ended is not something the person did here: a field that has the keyboard keeps it.
        let held = self.holder_when_finished(window, cx);
        // Closing the last terminal is what lets the session server exit after it, as it does behind today's window.
        self.notice = self
            .request_close(
                vec![tab.to_owned()],
                close_guard::Route::Finished,
                window,
                cx,
            )
            .err();
        self.finished = None;
        if self.ask.as_ref().is_some_and(|ask| ask.pending()) {
            cx.notify();
            return;
        }
        self.after_outside_change(held, window, cx);
    }

    /// Whether a planted fault lets an open overlay take Ctrl+Shift+Escape before the stop sees it.
    fn stop_held_back(&self, window: &Window) -> bool {
        let faults = self.kit.record().faults();
        let screen = self.popover.screen();
        (faults.stop_after_side_filter() && self.side.filter_focused(window))
            || (faults.stop_after_settings() && self.settings.is_open())
            || (faults.stop_after_popover() && screen == Some(context_menu::SCREEN))
            || (faults.stop_after_palette() && screen == Some(command_palette::SCREEN))
            || (faults.stop_after_about() && self.about.is_some())
            || (faults.stop_after_open_file() && self.open_file.is_some())
            || (faults.stop_after_first_start() && self.first_start.is_some())
    }

    /// A window-wide shortcut from boltty-state's table, if this window handles it; the rest go to the pane.
    fn shortcut(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The planted fault `field-drops-space`: no field of the window gets a typed space.
        if event.keystroke.key == "space" && self.kit.record().faults().is("field-drops-space") {
            cx.stop_propagation();
            return;
        }
        // Stop agents comes before everything else, so that no card, dialog, prompt, Settings or field can hold it
        // back: it must work whatever is open (docs/shortcuts.md).
        if chord_of(&event.keystroke).and_then(action_for) == Some(Action::StopAgents)
            && !self.kit.record().faults().stop_key_unbound()
            && !self.stop_held_back(window)
            && !(self.asking() && self.kit.record().faults().stop_held_by_question())
        {
            self.stop_agents(cx);
            cx.stop_propagation();
            return;
        }
        // The reconnect dialog over a remote window takes the keys (connect_view.rs).
        if self.reconnecting() {
            return;
        }
        if self.keep_key_while_down(event) {
            cx.stop_propagation();
            return;
        }
        // What a remote window does not offer yet, or a Light server turns off, says why instead of acting.
        if let Some(reason) = chord_of(&event.keystroke).and_then(action_for).and_then(|action| {
            self.light_refusal(&boltty_state::command_palette::Command::Action(action))
                .or_else(|| self.remote_refuses_action(action).map(str::to_owned))
        }) {
            self.notice = Some(reason);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // Ask, the agent picker and agent access are not offered in a Classic pane: the key says why instead.
        if let Some(action) = chord_of(&event.keystroke).and_then(action_for)
            && let Some(reason) =
                self.classic_refuses(action, self.focused_pane(window, cx).as_deref())
        {
            self.notice = Some(reason.to_owned());
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // Esc while a tab or a project is dragged in the side tabs, or a tab out to another window, cancels the drag,
        // whatever has the keyboard.
        if chord_of(&event.keystroke)
            .is_some_and(|chord| chord.key == Key::Escape && chord.mods == Mods::NONE)
            && (self.side_drag_escape(cx) || self.platform_drag_escape(window))
        {
            cx.stop_propagation();
            return;
        }
        // The close key while it is held down and repeats is not a new press.
        let close_chord =
            chord_of(&event.keystroke).and_then(action_for) == Some(Action::ClosePane);
        let repeating = close_chord && self.close_key_down(event, cx);
        // A close question, and the question before a server restart or stop, take every key: only their own reach
        // anything.
        if self.server_ask_key(event, window, cx) || self.ask_key(event, repeating, window, cx) {
            cx.stop_propagation();
            return;
        }
        // The first-start card, the About dialog, then the Open file prompt, take every key while open.
        if self.first_start_key(event, window, cx)
            || self.about_key(event, window, cx)
            || self.closed_windows_key(event, window, cx)
            || self.server_dialog_key(event, window, cx)
            || self.open_file_key(event, window, cx)
        {
            cx.stop_propagation();
            return;
        }
        // Settings' keys first while it is open: it is a window of its own over this one.
        if self.settings_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        // Typing in a tab's rename field, and F2 on a side row, before the keys the table names.
        if self.rename_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        // Typing in the side tabs' filter, before the keys the table names (Space among them).
        if self.side_filter_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        // Copy mode takes every key while it shows, and Ctrl+Shift+X opens it (main_window/copy_mode.rs).
        if self.copy_mode_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        let Some(chord) = chord_of(&event.keystroke) else {
            return;
        };
        if self.floating_key(chord, window, cx) || self.controls_key(chord, window, cx) {
            cx.stop_propagation();
            return;
        }
        let Some(action) = action_for(chord) else {
            return;
        };
        // The window's own commands wait while Settings is open over it, but Ctrl+F6 still reaches its controls;
        // its other keys go to its controls.
        if self.settings.is_open() && !self.popover.is_open() && action != Action::EnterControls {
            return;
        }
        // A key that picks a tab or a pane from the workspace first takes a change made elsewhere that the window has
        // not heard of yet, so it never acts on an older copy than the server's.
        if matches!(
            action,
            Action::NewTab
                | Action::RenameTab
                | Action::NextTab
                | Action::SplitRight
                | Action::SplitDown
                | Action::ClosePane
                | Action::CycleCardFocus
                | Action::FocusLeft
                | Action::FocusRight
                | Action::FocusUp
                | Action::FocusDown
        ) && !(action == Action::ClosePane && repeating)
        {
            self.catch_up(window, cx);
        }
        match action {
            Action::EnterControls => {
                let from = self.focused_pane(window, cx);
                // Agent cards first while they show (agent_cards.rs), then the window's first control.
                if self.focus_agent_card(window, cx) || self.kit.focus_first_control(window, cx) {
                    self.controls_from = from;
                }
            }
            Action::NewTab => self.act(window, cx, Self::new_tab),
            Action::NewWindow => self.open_new_window(cx),
            Action::RenameTab => {
                let tab = self.workspace.active;
                self.start_rename(tab, window, cx);
            }
            Action::NextTab => {
                let next = (self.workspace.active + 1) % self.workspace.groups.len().max(1);
                self.act(window, cx, move |this, _, _| this.select_tab(next));
            }
            // The planted `side-shell-steals-split` folds an open side shell's drawer instead of splitting.
            Action::SplitRight
                if self.kit.record().faults().is("side-shell-steals-split")
                    && self.fold_side_shells(cx) => {}
            Action::SplitRight => self.act(window, cx, |this, window, cx| {
                this.split(Axis::Columns, window, cx)
            }),
            Action::SplitDown => self.act(window, cx, |this, window, cx| {
                this.split(Axis::Rows, window, cx)
            }),
            // A held key repeating is one press: it must not close pane after pane.
            Action::ClosePane if repeating && !self.kit.record().faults().repeat_closes() => {}
            Action::ClosePane => {
                if !self.hide_focused_editor(window, cx) {
                    self.act(window, cx, |this, window, cx| {
                        this.close_pane(close_guard::Route::Key, window, cx)
                    });
                }
            }
            Action::ToggleToolsPanel => self.toggle_tools(cx),
            Action::ToggleAsk => self.toggle_ask(window, cx),
            Action::ToggleHelp => self.toggle_help(window, cx),
            Action::ToggleSideShell => self.toggle_side_shell(window, cx),
            // With AI features off the pane has no access switch, and the key goes to the pane.
            Action::ToggleAgentAccess if !self.post_ai => self.toggle_agent_access(window, cx),
            Action::ToggleSettings => self.toggle_settings(window, cx),
            Action::OpenFile => self.open_file_prompt(window, cx),
            // Ctrl+Shift+F6: the keyboard goes to the actions of the focused pane's newest block.
            Action::CycleCardFocus => {
                // A question from a pane's own command takes the keyboard first, on Don't allow.
                if self
                    .shown_question()
                    .is_some_and(|question| question.card.is_some())
                {
                    self.kit.focus_first(SCREEN, sessions::QUESTION, window, cx);
                } else if let Some(pane) = self
                    .focused_pane(window, cx)
                    .and_then(|id| self.panes.get(&id))
                    .map(|pane| pane.0.clone())
                {
                    pane.update(cx, |pane, cx| pane.show_block_actions(cx));
                }
            }
            Action::FocusLeft => self.move_focus(pane_focus::Direction::Left, window, cx),
            Action::FocusRight => self.move_focus(pane_focus::Direction::Right, window, cx),
            Action::FocusUp => self.move_focus(pane_focus::Direction::Up, window, cx),
            Action::FocusDown => self.move_focus(pane_focus::Direction::Down, window, cx),
            // The compose box. Never passed on: the pane's key encoding drops the modifiers, so the chord would reach a
            // running program as a plain Enter and could send a half-typed prompt.
            Action::OpenCompose => self.compose_chord(window, cx),
            // With side tabs only: with top tabs the two keys go to the program.
            Action::MoveTabUp | Action::MoveTabDown => {
                let faults = self.kit.record().faults();
                let from_pane = self.focused_pane(window, cx).is_some();
                // The planted `top-tabs-key-eaten` takes the keys with top tabs too; `pane-key-to-program` leaves them
                // to a pane's program.
                if !self.vertical() {
                    if !faults.is("top-tabs-key-eaten") {
                        return;
                    }
                } else if from_pane && faults.is("pane-key-to-program") {
                    return;
                } else {
                    self.move_side_by_key(action == Action::MoveTabUp, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// After a paste into one of the window's fields: a refused one says why in the notice. True when the field changed.
    fn paste_outcome(&mut self, outcome: Result<bool, String>, cx: &mut Context<Self>) -> bool {
        cx.notify();
        outcome.unwrap_or_else(|why| {
            self.notice = Some(why);
            false
        })
    }

    /// For a field of the window: what the mouse or an input method did to it, `changed` when that was its text.
    fn field_tell(
        cx: &Context<Self>,
        changed: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> crate::text_field::Tell {
        Self::field_tell_of(cx.entity().downgrade(), changed)
    }

    /// As [`Self::field_tell`], for a field drawn outside the main window's own frame.
    fn field_tell_of(
        main: gpui::WeakEntity<Self>,
        changed: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> crate::text_field::Tell {
        Rc::new(move |told, window, cx| {
            let _ = main.update(cx, |this, cx| {
                if this.field_told(told, cx) {
                    changed(this, window, cx);
                }
            });
        })
    }

    /// What a field of the window did: a refused paste is said in the notice. True when its text changed.
    fn field_told(&mut self, told: crate::text_field::Told, cx: &mut Context<Self>) -> bool {
        cx.notify();
        match told {
            crate::text_field::Told::Changed => true,
            crate::text_field::Told::Moved => false,
            crate::text_field::Told::Refused(why) => {
                self.notice = Some(why);
                false
            }
        }
    }

    /// A tab's title: its name when the user gave it one, else its automatic title.
    fn tab_title(&self, index: usize) -> String {
        match self
            .workspace
            .groups
            .get(index)
            .and_then(|group| group.name.as_ref())
        {
            Some(name) if self.tab_named(index) => escape(name),
            _ => self.tab_auto_title(index),
        }
    }

    /// A tab's automatic title: its focused pane's title (OSC 0 or 2), else its folder's name, else its place. Both
    /// may hold anything, so they are escaped before they are drawn or recorded.
    fn tab_auto_title(&self, index: usize) -> String {
        self.workspace
            .groups
            .get(index)
            .and_then(|group| {
                self.status.titles.get(&group.focus).cloned().or_else(|| {
                    self.status
                        .folders
                        .get(&group.focus)
                        .map(|folder| escape(folder))
                })
            })
            .unwrap_or_else(|| format!("Session {}", index + 1))
    }

    /// Shows a pane: its tab becomes the active one and the pane its focused pane.
    pub(super) fn show_pane(&mut self, id: &str) -> Result<(), String> {
        let index = self
            .workspace
            .groups
            .iter()
            .position(|group| group.layout.contains(id))
            .ok_or("that pane has closed")?;
        id.clone_into(&mut self.workspace.groups[index].focus);
        self.workspace.active = index;
        self.save()
    }

    /// The window is asked to close: whether it does. The help panel's own window goes with it, and its tabs stay in
    /// the server as a closed window.
    fn window_closes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let close = self.window_close_requested(window, cx);
        if close {
            self.close_help_window(cx);
            self.close_window_group();
        }
        close
    }

    /// The title bar's empty middle, which moves the window where the desktop draws no frame.
    fn bare_bar(&self, window: &Window) -> gpui::Div {
        let bare = div().flex_1();
        match window.window_decorations() {
            gpui::Decorations::Client { .. } => crate::window_frame::grab(bare.h_full()),
            gpui::Decorations::Server => bare,
        }
    }

    /// The window's own buttons, edges and hairline, over everything it draws; None where the desktop frames it.
    fn frame_layer(
        &self,
        frame: Option<&crate::window_frame::Frame>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let this = cx.entity();
        let close = move |window: &mut Window, cx: &mut App| {
            if this.update(cx, |this, cx| this.window_closes(window, cx)) {
                window.remove_window();
            }
        };
        Some(frame?.over(&self.kit, SCREEN, &self.colors, self.dialog_covers(), close, window, cx))
    }

    /// Whether a dialog covers the window and its title bar.
    fn dialog_covers(&self) -> bool {
        self.settings.is_open()
            || self.about.is_some()
            || self.first_start.is_some()
            || self.closed_dialog.is_some()
            || self.servers_page.dialog.is_some()
            || self.server_ask.is_some()
            || self.asks_about_window()
            || self.remote.as_ref().is_some_and(|link| link.reconnect.is_some())
    }

    fn title_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let mut bar = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(t::SPACE_6))
            .h(px(t::TITLE_BAR_HEIGHT))
            .px(px(t::SPACE_8))
            .overflow_hidden();
        let this = cx.entity();
        // Each side panel's toggle sits on that panel's side of the bar (side_panels.rs).
        let right_toggles = self.panel_toggles(PanelSide::Right, window, cx);
        // The Boltty icon, the app menu's button, comes first with top tabs and with side tabs (about.rs).
        bar = bar.child(self.title_icon(window, cx));
        bar = bar.children(self.panel_toggles(PanelSide::Left, window, cx));
        bar = bar.children(self.project_button(window, cx));
        if self.vertical() || !self.kit.record().faults().is("top-tabs-no-host") {
            bar = bar.children(self.host_chip());
            bar = bar.children(self.instance_chip());
        } else {
            self.kit.record().landmark_absent("host-chip", 0);
        }
        if self.vertical() {
            self.forget_top_tabs_from(0);
            let record = self.kit.record();
            if record.enabled() {
                for index in 0..self.workspace.groups.len() {
                    record.landmark_absent("tab-dot", index as u32);
                    let mut fields = serde_json::Map::new();
                    fields.insert("state".into(), json!(""));
                    record.set_landmark_fields("tab-dot", index as u32, fields);
                }
            }
            return bar
                .child(self.bare_bar(window))
                .child(self.search_box(window, cx))
                .children(self.show_editor_button(window, cx))
                .children(self.help_button(window, cx))
                .child(self.settings_button(window, cx))
                .children(right_toggles)
                .child(self.kit.record().landmark("title-bar", 0))
                .into_any_element();
        }
        bar = bar.children(self.top_tabs(window, cx));
        let adder = this.clone();
        let new_tab = Control::new(Kind::IconButton, NEW_TAB_ID, "New tab")
            .icon(Icon::Plus)
            .on_click(move |window, cx| {
                adder.update(cx, |this, cx| this.new_tab_clicked(window, cx));
            });
        bar.child(self.kit.build(SCREEN, new_tab, window, cx))
            .child(self.plus_arrow(worktree_tabs::ARROW_ID, window, cx))
            .child(self.bare_bar(window))
            .child(self.search_box(window, cx))
            .children(self.show_editor_button(window, cx))
            .children(self.help_button(window, cx))
            .child(self.settings_button(window, cx))
            .children(right_toggles)
            .child(self.kit.record().landmark("title-bar", 0))
            .into_any_element()
    }

    /// The active tab's split tree: panes and nested splits sharing their parent's room by the split's ratio, a
    /// hairline divider between them.
    fn panes_area(&self, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let area = div().flex().flex_1().min_w_0().min_h_0();
        // Editor panes not drawn this frame (closed, beside a pane of another tab, of another project) say so.
        self.forget_hidden_editors(cx);
        let Some(group) = self.workspace.groups.get(self.workspace.active) else {
            return area.into_any_element();
        };
        // The question bar is drawn on its pane below; with none to show, its landmark is written absent.
        if self.shown_question().is_none() {
            self.kit.record().landmark_absent("agent-question", 0);
        }
        let area = area
            .relative()
            .flex_col()
            .child(self.session_client_record())
            .children(self.started_from_line());
        // A session another client detached from this window is covered; its panes are not drawn here.
        if let Some(cover) = self.detached_cover(window, cx) {
            return area.child(cover).into_any_element();
        }
        let mut index = 0;
        area.child(self.layout_element(
            &group.layout,
            1.0,
            (Vec::new(), &mut index),
            scale,
            window,
            cx,
        ))
        .into_any_element()
    }

    fn layout_element(
        &self,
        layout: &Layout,
        share: f32,
        place: (Vec<bool>, &mut u32),
        scale: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (path, index) = place;
        let room = div()
            .flex()
            .flex_basis(px(0.0))
            .flex_grow(share)
            .min_w_0()
            .min_h_0();
        match layout {
            Layout::Leaf(id) => {
                // The landmark measures the pane's box; flush panes have no border of their own, the dividers do.
                let dimmed = self.panes_dimmed();
                if self.remote.is_some() {
                    let mut fields = serde_json::Map::new();
                    fields.insert("dimmed".into(), json!(dimmed));
                    self.kit
                        .record()
                        .set_landmark_fields("pane-area", *index, fields);
                }
                // The pane's size, and `focused`: its terminal has the keyboard.
                let mut pane_fields = self.pane_size_fields(id, cx);
                let focused = self
                    .panes
                    .get(id)
                    .is_some_and(|pane| pane.0.read(cx).focus_handle().is_focused(window));
                pane_fields.insert("focused".into(), json!(focused));
                let pane = room
                    .relative()
                    .children(
                        self.remote
                            .is_some()
                            .then(|| self.kit.record().landmark("pane-area", *index)),
                    )
                    .child(
                        div()
                            .flex()
                            .size_full()
                            .overflow_hidden()
                            .opacity(if dimmed {
                                remote_link::DIMMED_OPACITY
                            } else {
                                1.0
                            })
                            .bg(crate::grid_element::colour_alpha(
                                self.palette.background,
                                self.live.opacity,
                            ))
                            .flex_col()
                            .children(self.agent_strip(id, *index, window, cx))
                            .children(self.agent_question(id, window, cx))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_h_0()
                                    .children(self.panes.get(id).map(|pane| pane.0.clone())),
                            )
                            // The compose box takes the input's place while it is open (the planted fault
                            // `compose-covers-terminal` lays it over the pane instead). A pane showing an ACP agent's
                            // view has its own prompt box instead of the input.
                            // The side shell's drawer and bar at the agent pane's foot (side_shell.rs).
                            .children(self.side_shell(id, window, cx))
                            .children(self.compose_box(id, *index, window, cx))
                            .children(if self.shows_agent(id, cx) {
                                None
                            } else if self.compose_is_open(id, cx)
                                && !self.kit.record().faults().compose_covers_terminal()
                            {
                                // The box takes the input's place; the input stays built (and recorded) but takes
                                // no room, so what it says about the program is still there for the gates.
                                self.command_bar(id, *index, window, cx).map(|bar| {
                                    div().h_0().overflow_hidden().child(bar).into_any_element()
                                })
                            } else {
                                self.command_bar(id, *index, window, cx)
                            }),
                    )
                    .children(self.compose_measure(id, cx))
                    // Over the pane's foot, taking no room: a note that took room would change the grid it reports.
                    .children(self.pane_size_note(id, *index, window, cx))
                    .children(self.grant_chip(id, *index, window, cx))
                    .children(self.close_question_over_pane(id, window, cx))
                    .child(
                        self.kit
                            .record()
                            .landmark_with_fields("pane", *index, pane_fields),
                    );
                *index += 1;
                self.editors_beside(id, share, pane.into_any_element(), scale)
            }
            Layout::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let room = match axis {
                    Axis::Columns => room.flex_row(),
                    Axis::Rows => room.flex_col(),
                };
                let ratio = *ratio as f32;
                let mut first_path = path.clone();
                first_path.push(false);
                let mut second_path = path.clone();
                second_path.push(true);
                let first =
                    self.layout_element(first, ratio, (first_path, index), scale, window, cx);
                let second = self.layout_element(
                    second,
                    1.0 - ratio,
                    (second_path, index),
                    scale,
                    window,
                    cx,
                );
                room.relative()
                    .child(first)
                    .child(self.divider(path.clone(), *axis, scale, cx))
                    .child(second)
                    .child(self.places.split(path))
                    .into_any_element()
            }
        }
    }

    /// The status line at the window's foot; none while the config's `status_line` hides it, and then its
    /// landmarks are written absent.
    fn status_line(&self, scale: f32, window: &mut Window) -> Option<AnyElement> {
        if !self.live.status_line {
            let record = self.kit.record();
            for landmark in ["status-line", "status-count", "notice"] {
                record.landmark_absent(landmark, 0);
            }
            return None;
        }
        let colors = &self.colors;
        let tabs = self.workspace.groups.len();
        let word = |text: String| div().flex_none().child(text);
        let count = div()
            .relative()
            .flex_none()
            .child(tabs.to_string())
            .child(self.kit.record().landmark("status-count", 0));
        let host = self.host_status();
        let (host_first, host_last) = match host {
            Some((first, last)) => (Some(first), Some(last)),
            None => (None, None),
        };
        let mut left = div()
            .flex()
            .flex_1()
            .min_w_0()
            .gap(px(t::SPACE_16))
            .children(host_first)
            .child(word("Session 1".into()))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(t::SPACE_4))
                    .child(count)
                    .child(if tabs == 1 { "tab" } else { "tabs" }),
            )
            .child(word(self.status.uptime.clone()));
        // Every item's words, left to right, for the `status-line` landmark's `items`.
        let mut items: Vec<String> = Vec::new();
        if let Some((host, _)) = self.host_words() {
            items.push(host);
        }
        items.push("Session 1".into());
        items.push(format!(
            "{tabs} {}",
            if tabs == 1 { "tab" } else { "tabs" }
        ));
        items.push(self.status.uptime.clone());
        // The focused pane's change count while it shows no input (a full-screen program), as the chip would say it.
        if !self.changes.status_text.is_empty() {
            items.push(self.changes.status_text.clone());
            left = left.child(
                div()
                    .relative()
                    .flex_none()
                    .child(self.changes.status_text.clone())
                    .child(self.kit.record().landmark_with_text(
                        "status-changes",
                        0,
                        self.changes.status_text.clone(),
                    )),
            );
        }
        // The record's `notice` landmark carries the words, so a gate can read what the line says. A failure is
        // drawn in the error colour and wins over a finished command, which reads as plain status text.
        if self.editors.refused.is_none() || self.notice != self.editors.refused {
            self.kit
                .record()
                .landmark_absent("editor-notice", editors::REFUSED_NOTICE);
        }
        let shown = self
            .notice
            .as_ref()
            .map(|notice| (notice, colors.err))
            .or_else(|| {
                self.finished
                    .as_ref()
                    .map(|finished| (finished, colors.foreground))
            });
        if let Some((notice, ink)) = shown {
            items.push(notice.clone());
            // A notice slides up into the line as it fades in.
            let look = self.card_motion("window-notice", true, window);
            let (opacity, offset) = look.map_or((1.0, 0.0), |look| (look.opacity, look.offset));
            left = left.child(
                div()
                    .relative()
                    .top(px((offset * scale).round() / scale))
                    .opacity(opacity)
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(paint(ink, 1.0))
                    .child(notice.clone())
                    .children(
                        // A file that was not opened: its notice stands in the place of an editor pane.
                        (self.editors.refused.as_ref() == Some(notice)).then(|| {
                            self.kit.record().landmark_with_text(
                                "editor-notice",
                                editors::REFUSED_NOTICE,
                                notice.clone(),
                            )
                        }),
                    )
                    .child(
                        self.kit
                            .record()
                            .landmark_with_text("notice", 0, notice.clone()),
                    )
                    .child(self.kit.record().landmark_with_text(
                        "window-notice",
                        0,
                        notice.clone(),
                    )),
            );
        } else {
            self.kit.record().landmark_absent("notice", 0);
            self.kit.record().landmark_absent("window-notice", 0);
            // Gone with its words: the next notice slides in afresh.
            crate::motion::forget("card", "window-notice");
        }
        let masking = if self.status.masking_ready {
            "masking on"
        } else {
            "checking masking"
        };
        items.push(masking.into());
        let mut right = div()
            .flex()
            .flex_none()
            .gap(px(t::SPACE_16))
            .child(word(masking.into()));
        // The planted fault `status-agents-two-items`: 2.3.0's separate "N agents" item beside the agent item.
        if !self.post_ai && self.kit.record().faults().status_agents_two_items() {
            let agents = self.status.agents;
            let text = format!(
                "{agents} {}",
                if agents == 1 { "agent" } else { "agents" }
            );
            items.push(text.clone());
            right = right.child(word(text));
        }
        if let Some((agents, text)) = self.status_agents(self.status.agents) {
            items.push(text);
            right = right.child(agents);
        }
        if let Some((_, state)) = self.host_words() {
            items.push(state.into());
        }
        right = right.children(host_last);
        // An item with no words yet (the uptime before the first status tick) draws nothing.
        items.retain(|item| !item.is_empty());
        let fields = json!({ "items": items })
            .as_object()
            .cloned()
            .unwrap_or_default();
        // The landmark measures the whole line, its top line included, so the line is the inner element's border.
        div()
            .relative()
            .flex_none()
            .h(px(t::STATUS_HEIGHT))
            .child(
                div()
                    .flex()
                    .size_full()
                    .items_center()
                    .gap(px(t::SPACE_16))
                    .px(px(t::SPACE_12))
                    .border_t(px(t::hairline(scale)))
                    .border_color(paint(colors.border, 1.0))
                    .text_size(px(t::TEXT_STATUS))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(left)
                    .child(right),
            )
            .child(
                self.kit
                    .record()
                    .landmark_with_fields("status-line", 0, fields),
            )
            .into_any_element()
            .into()
    }

    /// Placed after everything else: logs the frame, and with a trace how long it took from the start of render to
    /// the end of this paint.
    fn frame_end(&mut self) -> AnyElement {
        let started = self.draw_started.take();
        let trace = Rc::clone(&self.trace);
        // The planted fault `slow-paint`: the paint takes this much longer, before its end is logged.
        let slow = self.kit.record().faults().slow_paint();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if slow {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                }
                let mut trace = trace.borrow_mut();
                if let Some(started) = started {
                    trace.drawn(started.elapsed().as_micros(), window.layout_node_count());
                }
                trace.presented();
            },
        )
        .into_any_element()
    }
}

impl Render for MainWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.trace.borrow().enabled() {
            self.draw_started = Some(Instant::now());
        }
        self.settle_notice();
        self.settle_question(window, cx);
        self.settle_editor_popups(window, cx);
        self.kit.begin_frame();
        t::set_scale(window.scale_factor());
        self.side_shells_follow_agents(cx);
        self.side_shell_frame_start();
        compose_box::find_unrecorded(self.kit.record());
        let leaked = crate::text_field::leaked();
        if !leaked.is_empty()
            && let Some(group) = self.workspace.groups.get(self.workspace.active)
        {
            let _ = self.client.input(&group.focus, leaked.as_bytes());
        }
        self.settle_rename(window, cx);
        self.write_changes_absent(cx);
        self.keep_keyboard(window, cx);
        self.update_window_title(window);
        self.share_session_state();
        self.rename_field_absent();
        self.record_settings();
        self.ask_frame(window, cx);
        self.server_ask_frame(window, cx);
        self.closed_windows_frame(window, cx);
        self.server_dialog_frame(window, cx);
        self.remote_frame();
        let background = background_for(self.live.opacity);
        if background != self.background {
            window.set_background_appearance(background);
            self.background = background;
        }
        self.places.clear();
        self.side_drag_frame(window);
        let scale = window.scale_factor();
        self.update_give_way(f32::from(window.viewport_size().width), scale, cx);
        self.side_tabs_frame(cx);
        let title_bar = self.title_bar(window, cx);
        let frame = crate::window_frame::Frame::of(window, cx);
        let title_bar = match &frame {
            Some(frame) => frame.around(title_bar),
            None => title_bar,
        };
        let layer = self.frame_layer(frame.as_ref(), window, cx);
        // The planted fault `frame-under-dialogs` lays the window's buttons below its dialogs.
        let (under, layer) = if self.kit.record().faults().is("frame-under-dialogs") {
            (layer, None)
        } else {
            (None, layer)
        };
        // The side tabs and the tools panel on their sides around the panes and the help column (side_panels.rs).
        let body = self.side_panels_body(scale, window, cx);
        self.side_shell_frame_end();
        self.compose_marks_frame_end();
        // The badges' next step is scheduled where the side tabs are built (side_view.rs).
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(paint(t::frame(&self.colors), self.live.opacity))
            .font_family(interface_font())
            .text_color(paint(self.colors.foreground, 1.0))
            .capture_key_down(cx.listener(Self::shortcut))
            .on_key_down(|event, _, _| crate::whole_text::key_untaken(event))
            // Any press takes an open compose box's keyboard ring; a press inside the box gives it back.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| this.compose_press_anywhere(cx)))
            // The close key's release ends a hold, so a press after it is a new one.
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, cx| this.close_key_up(event, cx)))
            // The side tabs' numbers show while Ctrl is held.
            .on_modifiers_changed(
                cx.listener(|this, event: &ModifiersChangedEvent, window, cx| {
                    this.side_modifiers(event.modifiers.control, window, cx);
                }),
            )
            .child(crate::whole_text::handler())
            .child(title_bar)
            .child(self.hairline(Axis::Rows, scale))
            .children(self.window_banner(window, cx))
            .children(self.loosen_banner(window, cx))
            .children(self.clipboard_banner(window, cx))
            .children(self.close_notice(window, cx))
            .children(self.link_banner(window, cx))
            .child(body)
            .children(self.input_refused())
            .children(self.status_line(scale, window))
            .children(self.agent_cards_layer(window, cx))
            .children(self.open_file_layer(window, cx))
            .children(under)
            .children(self.settings_layer(window, cx))
            .children(self.server_dialog_layer(window, cx))
            .children(self.close_question_over_window(window, cx))
            .children(self.about_layer(window, cx))
            .children(self.closed_windows_layer(window, cx))
            .children(self.first_start_layer(window, cx))
            .children(self.floating_layer(window, cx))
            .children(self.reconnect_layer())
            .child(crate::popover::shadow_warmup())
            .children(self.side_drag_layer())
            .children(self.window_drop_layer())
            .children(layer)
            .child(Self::drag_listener(cx))
            .child(Self::window_drag_listener(cx))
            .child(self.frame_end())
            .child(self.kit.record().flush())
    }
}

/// The window background to ask the platform for: transparent while the config's opacity lets the desktop show
/// through, opaque otherwise, so a window at full opacity costs the compositor nothing.
fn background_for(opacity: f32) -> WindowBackgroundAppearance {
    if opacity < 1.0 {
        WindowBackgroundAppearance::Transparent
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// The chord a gpui keystroke stands for, in boltty-state's terms; None for a key the table never names.
pub fn chord_of(keystroke: &Keystroke) -> Option<Chord> {
    let modifiers = &keystroke.modifiers;
    if modifiers.platform || modifiers.function {
        return None;
    }
    let key = match keystroke.key.as_str() {
        "enter" => Key::Enter,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "insert" => Key::Insert,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" => Key::PageUp,
        "pagedown" => Key::PageDown,
        // Named, unlike the other characters. The planted fault `space-not-a-chord` leaves it out, so a field that
        // reads chords drops the space and a button that waits for one does nothing.
        "space" if !crate::control_record::Faults::from_environment().space_not_a_chord() => Key::Char(' '),
        name => {
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(only), None) => Key::Char(only.to_ascii_lowercase()),
                (Some('f'), Some(_)) => Key::F(name[1..].parse().ok()?),
                _ => return None,
            }
        }
    };
    Some(Chord::new(
        Mods {
            ctrl: modifiers.control,
            shift: modifiers.shift,
            alt: modifiers.alt,
        },
        key,
    ))
}

/// One look at the server for the status line and the tab titles. A failed request leaves its part empty: the
/// window keeps working, and the status line says only what it knows.
///
/// With `one_request` (a server that offers `status`) the whole look is one request: the server's look_state, the
/// workspace's revision and each pane's terminal_info, input_state and agent access. Otherwise (an older server, or
/// the planted fault `status-per-pane`) each of them is asked for on its own, per pane.
fn read_status(
    client: &Client,
    focuses: &[String],
    splits: &[String],
    inputs: &[String],
    query: &ToolsQuery,
    one_request: bool,
    files: bool,
) -> Status {
    let mut ids: Vec<String> = Vec::new();
    for id in focuses
        .iter()
        .chain(splits)
        .chain(inputs)
        .chain(&query.access_ids())
    {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    let status = one_request
        .then(|| request_log::exchange(client, 3, "status", &json!({"tab_ids": ids})).ok())
        .flatten();
    let (look, panes) = match &status {
        Some(status) => (status["look"].clone(), status["panes"].clone()),
        None => {
            let look =
                request_log::exchange(client, 3, "look_state", &json!({})).unwrap_or(Value::Null);
            (look, Value::Null)
        }
    };
    let pane = |id: &str| panes.get(id).filter(|pane| pane.get("error").is_none());
    // One terminal_info per pane, shared by the tab titles, the chips and the side tabs.
    let mut infos: BTreeMap<String, Value> = BTreeMap::new();
    for id in focuses.iter().chain(splits).chain(inputs) {
        if infos.contains_key(id) {
            continue;
        }
        let info = match &status {
            Some(_) => pane(id)
                .map(|pane| pane["info"].clone())
                .filter(|info| info.get("error").is_none()),
            None => request_log::exchange(client, 3, "terminal_info", &json!({"tab_id": id})).ok(),
        };
        if let Some(info) = info {
            infos.insert(id.clone(), info);
        }
    }
    let input_of = |id: &str| match &status {
        Some(_) => pane(id).map(|pane| pane["input"].clone()),
        None => request_log::exchange(client, 4, "input_state", &json!({"tab_id": id})).ok(),
    };
    let access = |id: &str| match &status {
        Some(_) => pane(id).is_some_and(|pane| pane["allow_agent"] == true),
        None => {
            request_log::note("permission_get", Some(id));
            client.agent_permission(id).unwrap_or(false)
        }
    };
    // The panes a tab's row and title are read from: every tab's focused pane, and every other pane of a split tab, so
    // that a focus moved between splits finds its pane's project, branch and title in the last look instead of
    // showing the tab under Other until the next one. The planted `split-look-focus-only` reads focused panes alone.
    let mut looked: Vec<&String> = focuses.iter().collect();
    if !crate::control_record::Faults::from_environment().split_look_focus_only() {
        looked.extend(splits.iter().filter(|id| !focuses.contains(id)));
    }
    let folders = looked
        .iter()
        .copied()
        .filter_map(|id| {
            let folder = match infos.get(id) {
                Some(info) => folder_name(info["cwd"].as_str()?),
                None => folder_of(client, id),
            };
            Some((id.clone(), folder?))
        })
        .collect();
    let paths = looked
        .iter()
        .filter_map(|id| Some(((*id).clone(), infos.get(*id)?["cwd"].as_str()?.to_owned())))
        .collect();
    let home = query.home.as_deref();
    let mut disk = DiskLooks::new();
    let side = looked
        .iter()
        .copied()
        .map(|id| {
            let look = read_pane_look(
                infos.get(id),
                input_of(id),
                home,
                query.local_disk,
                &mut disk,
            );
            (id.clone(), look)
        })
        .collect();
    // The work tree each pane is in, for the change counts: a linked worktree's own, not its project's main folder.
    let trees = focuses
        .iter()
        .chain(splits)
        .chain(inputs)
        .filter_map(|id| {
            let cwd = infos.get(id)?["cwd"]
                .as_str()
                .filter(|_| query.local_disk)?;
            Some((
                id.clone(),
                boltty_state::project::worktree_of(std::path::Path::new(cwd))?,
            ))
        })
        .collect();
    // Each tab's automatic title: its focused pane's own title (OSC 0 or 2), or else its folder's name.
    let titles = looked
        .iter()
        .copied()
        .filter_map(|id| {
            let info = infos.get(id)?;
            let title = info["title"]
                .as_str()
                .filter(|title| !title.is_empty())
                .map(str::to_owned)
                .or_else(|| folder_name(info["cwd"].as_str()?))?;
            Some((id.clone(), escape(&title)))
        })
        .collect();
    // Each pane of a split tab by its own title (OSC 0 or 2), or else its folder's name, for the side tabs' pane rows.
    let pane_titles = splits
        .iter()
        .filter_map(|id| {
            let info = infos.get(id)?;
            let title = info["title"]
                .as_str()
                .filter(|title| !title.is_empty())
                .map(str::to_owned)
                .or_else(|| folder_name(info["cwd"].as_str()?))?;
            Some((id.clone(), escape(&title)))
        })
        .collect();
    // The workspace's revision is read last (the `status` op does so too): a title this look found was set after any
    // rename the revision stands for, so a row never shows a new title without the name given before it.
    let revision = match &status {
        Some(status) => status["workspace_revision"].as_u64().unwrap_or(0),
        None => {
            request_log::note("workspace_get", None);
            client
                .workspace_get()
                .map_or(0, |workspace| workspace.revision)
        }
    };
    Status {
        revision,
        folders,
        paths,
        titles,
        pane_titles,
        trees,
        uptime: crate::recent::uptime_label(look["uptime_ms"].as_u64().unwrap_or(0) / 1000),
        masking_ready: look["masking_ready"].as_bool().unwrap_or(false),
        masking_held: look["masking_held"].as_str().map(str::to_owned),
        saving_problem: look["saving_problem"].as_str().map(str::to_owned),
        agents: look["agents"].as_array().map_or(0, Vec::len),
        tools: read_tools(client, &look, query, &access, files),
        chips: read_chips(inputs, &infos, &access, home, query.local_disk),
        side,
        agent: agent_fallback::read_agent_look(&look),
        agent_look: status.as_ref().map(|status| status["agent_look"].clone()),
        light: look["profile"].as_str().map(|profile| profile == "light"),
    }
}

impl MainWindow {
    /// Says once why the server holds masked text back (the system keyring is locked or does not answer) and what
    /// helps; the words go when the hold ends.
    fn tell_masking_held(&mut self, held: Option<&str>) {
        match held {
            Some(why) if self.masking_told.is_none() => {
                let words = format!("{why} Until then agents, search and history wait.");
                // Tabs that are not saved stay named beside it.
                let unsaved = self.saving_told.clone().filter(|told| self.notice.as_ref().is_some_and(|n| n.contains(told)));
                self.notice = Some(unsaved.map_or(words.clone(), |unsaved| format!("{unsaved}. {words}")));
                self.masking_told = Some(words);
            }
            None => {
                if let Some(told) = self.masking_told.clone() {
                    self.take_from_notice(&told);
                }
            }
            _ => {}
        }
    }

    /// Says why the server does not save tabs and output for a restart, and stops saying it once it does.
    fn tell_saving_problem(&mut self, problem: Option<&str>) {
        if problem == self.saving_told.as_deref() {
            return;
        }
        if let Some(told) = self.saving_told.take() {
            self.take_from_notice(&told);
        }
        if let Some(problem) = problem {
            self.add_to_notice(problem);
            self.saving_told = Some(problem.to_owned());
        }
    }
}

/// The last name of a folder's path.
fn folder_name(cwd: &str) -> Option<String> {
    let name = std::path::Path::new(cwd)
        .file_name()?
        .to_string_lossy()
        .into_owned();
    Some(name)
}

/// The name of the folder a pane's shell is in, or None when the server cannot say.
fn folder_of(client: &Client, id: &str) -> Option<String> {
    let reply = request_log::exchange(client, 3, "terminal_cwd", &json!({"tab_id": id})).ok()?;
    folder_name(reply["cwd"].as_str()?)
}

/// The window's frame trace, shared with its panes.
pub fn shared_trace(trace: crate::frame_trace::FrameTrace) -> SharedTrace {
    Rc::new(RefCell::new(trace))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(text: &str) -> Keystroke {
        Keystroke::parse(text).expect("a valid keystroke")
    }

    #[test]
    fn keystrokes_become_the_tables_chords() {
        let chord = |text| chord_of(&stroke(text)).map(|chord| chord.label());
        assert_eq!(chord("ctrl-shift-t").as_deref(), Some("Ctrl+Shift+T"));
        assert_eq!(chord("ctrl-tab").as_deref(), Some("Ctrl+Tab"));
        assert_eq!(chord("ctrl-shift-f6").as_deref(), Some("Ctrl+Shift+F6"));
        assert_eq!(chord("ctrl-=").as_deref(), Some("Ctrl+="));
        assert_eq!(chord("a").as_deref(), Some("A"));
        assert_eq!(chord("space").as_deref(), Some("Space"));
        // The Super key is the desktop's: no chord of the table uses it.
        assert_eq!(chord("super-t"), None);
        assert_eq!(
            chord_of(&stroke("ctrl-shift-d")).and_then(action_for),
            Some(Action::SplitRight)
        );
        assert_eq!(chord_of(&stroke("ctrl-d")).and_then(action_for), None);
    }
}
