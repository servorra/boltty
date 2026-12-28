//! Startup configuration and session-only font sizing.
use std::{collections::BTreeMap, fs, io::ErrorKind, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePreference {
    Dark,
    Light,
    #[default]
    System,
    /// Follow Omarchy's current theme (the new window); everything else treats it as System.
    Omarchy,
}

pub use crate::editor_config::{EditorSettings, LanguageServer, LineNumbers, LspSettings, NonUtf8Setting};

#[derive(Clone, Debug)]
pub struct Config {
    pub font_size_pt: f32,
    pub font_size: f32,
    pub theme: ThemePreference,
    pub theme_dark: String,
    pub theme_light: String,
    /// AI features off (true). The default, false, has them on (Marc, 2026-11-29).
    pub post_ai: bool,
    /// Whether the first-start card has been answered: with neither this nor post_ai in the file, the window says
    /// that AI features are on and offers to turn them off.
    pub ai_features_asked: bool,
    pub colors: BTreeMap<String, crate::look::Color>,
    pub columns: usize,
    pub rows: usize,
    pub compose_dictionary: String,
    pub compose_dictionary_dir: PathBuf,
    pub compose_send_enter: bool,
    /// Spelling marks in the compose box (on by default).
    pub compose_spell_check: bool,
    pub compose_words: Option<PathBuf>,
    pub osc52_write: bool,
    pub osc52_read: bool,
    /// Ask before a close that would end a running program, an agent or an unsent draft.
    pub ask_before_closing: bool,
    /// Programs (as the kernel names them) whose end loses nothing: a pane running only these closes without a question.
    pub close_without_asking: Vec<String>,
    pub notify_after_seconds: u64,
    pub restore_layout: bool,
    /// After a restart: how many lines of each pane's output are kept (0 keeps none).
    pub restore_scrollback_lines: usize,
    /// How often panes with new output have it saved, in seconds.
    pub restore_save_seconds: u64,
    /// Programs started again after a restart in a pane that was running exactly one of them.
    pub restore_programs: Vec<String>,
    /// Which coding agents come back after a restart, each through its own resume command.
    pub restore_agents: RestoreAgents,
    /// When those programs and agents start: when the first client connects, or as the server starts.
    pub restore_when: RestoreWhen,
    /// A server update keeps the shells running (the new build takes them over); off, an update ends them unless
    /// it is asked to anyway.
    pub keep_shells_on_upgrade: bool,
    pub opacity: f32,
    pub animations: bool,
    /// A wheel notch or a Page key glides lists and the scrollback to their place instead of jumping; no effect
    /// while `animations` is off.
    pub smooth_scrolling: bool,
    /// Boltty's logo above the first prompt in the first tab, once, the first time Boltty runs.
    pub first_start_logo: bool,
    /// The uncommitted changes of a folder's git work tree show as counts on the side tabs and in the input.
    pub change_counts: bool,
    /// The tools panel on the left at start (`tools_panel`; the old `rails` key still reads into it).
    pub tools_panel: bool,
    /// Tabs across the title bar, or a list down the left.
    pub tab_style: TabStyle,
    /// Side tabs under the name of their repository, or in tab order with no groups.
    pub tab_groups: TabGroups,
    /// The hierarchy lines of the side tabs.
    pub side_tab_lines: LineStyle,
    /// How round the corners of controls and cards are.
    pub corner_roundness: Roundness,
    /// A `corner_roundness` value that is none of the four, as written (a value that is no string in JSON's
    /// spelling); the window names it in a notice and uses Default.
    pub corner_roundness_unknown: Option<String>,
    /// The hierarchy lines of the tools panel's Files tree (never Cards).
    pub files_tree_lines: LineStyle,
    /// The window edge the side tabs sit on (with `tab_style` vertical).
    pub side_tabs_side: PanelSide,
    /// The window edge the tools panel sits on; Auto is right with side tabs, left with top tabs.
    pub tools_panel_side: ToolsSide,
    /// Which panel sits at the window's edge when both share a side.
    pub side_panel_order: PanelOrder,
    /// Which buttons the window draws where the desktop draws no window frame.
    pub window_buttons: WindowButtons,
    /// The tools the panel offers, in Boltty's order.
    pub tools: Vec<Tool>,
    /// An editor at the bottom of each pane, or the shell's own prompt.
    pub command_input: CommandInput,
    /// What Ctrl+R does in the command input at a shell prompt.
    pub history_ctrl_r: HistoryCtrlR,
    /// Where a new worktree's folder goes: `{repository}` is the repository's main folder, `{branch}` the branch with
    /// "/" made "-".
    pub worktree_folder: String,
    /// Quiet hairlines between commands, or the older cards.
    pub block_style: BlockStyle,
    /// Programs, beyond Boltty's own list, whose raw-mode reads the command input treats as a line editor's (a REPL
    /// takes a typed line from it): their names as `/proc/<pid>/comm` gives them.
    pub line_input_programs: Vec<String>,
    /// The status line at the bottom of the window.
    pub status_line: bool,
    pub font_family: String,
    /// Programming ligatures (`->`, `!=` drawn as one glyph) in the terminal, for fonts that have them; off by default.
    pub font_ligatures: bool,
    pub ui_font_family: String,
    /// Saved command history (the server's SQLite file).
    pub history: bool,
    /// Days of saved history to keep; 0 keeps everything.
    pub history_days: u32,
    /// Stored output per command, in KiB.
    pub history_output_kib: u32,
    /// What the session server logs to files (`log`): off, commands, or commands and their output.
    pub log: boltty_core::logs::Mode,
    /// Where the logs go (`log_folder`); each server instance logs in its own folder under it. None: the state folder's
    /// `logs`.
    pub log_folder: Option<PathBuf>,
    /// How large a log file grows before the next one starts, in MiB.
    pub log_file_mib: u32,
    /// After how many days a session's log folder is removed, as the server starts; 0 keeps every one.
    pub log_keep_days: u32,
    /// `main`'s profile (`profile`): Full unless the settings make it Light. Every other instance has its own in its
    /// `<instance>` entry.
    pub profile: crate::instances::Profile,
    /// Terminal cell width and height multipliers (VTE's cell-width/height-scale), 1.0–2.0.
    pub cell_width_scale: f32,
    pub cell_height_scale: f32,
    /// Terminal colours apart from the window theme.
    pub terminal_colors: TerminalColors,
    pub cursor_blink: CursorBlink,
    /// Full blink cycle (on then off) and how long blinking lasts after the last key.
    pub cursor_blink_time_ms: u32,
    pub cursor_blink_timeout_s: u32,
    /// Agent command-line tools the picker and `boltty agent` can start, in order.
    pub agents: Vec<AgentTool>,
    /// Whether a pane started for an agent gets agent access (read + run) or none.
    pub agent_pane_access: bool,
    /// How the window tells of an agent that needs you, is done, or stopped: a card, a desktop notification
    /// (only while the window is not focused), both, or nothing.
    pub notify_needs_you: NotifyWay,
    pub notify_done: NotifyWay,
    pub notify_stopped: NotifyWay,
    /// How long a done or stopped card stays, in seconds (2 to 60).
    pub notify_card_seconds: u32,
    /// The session server's settings for named sessions (Settings > Sessions, and `scrollback_lines` on Terminal).
    pub sessions: boltty_core::SessionSettings,
    /// A side tab's menu offers "Copy attach command" and "Detach other clients".
    pub session_menu_entries: bool,
    /// A terminal attached with `boltty-cli attach`: its prefix, detach key, splits, status line and prefix keys.
    pub attach: crate::attach::AttachSettings,
    /// Copy mode's keys (`copy_keys`), in the window and in an attached terminal.
    pub copy_keys: crate::copy_mode::KeySet,
    /// Copy mode in the window (`window_copy_mode`): off, Ctrl+Shift+X is the program's and the palette has no entry.
    pub window_copy_mode: bool,
    /// The window corner the agent cards stack in.
    pub notify_corner: NotifyCorner,
    /// AI help's models and settings (docs/config.md, "AI help").
    pub ai: crate::ai_config::AiConfig,
    /// The code editor's `editor_*` keys.
    pub editor: EditorSettings,
    /// The language server client's `lsp_*` keys.
    pub lsp: LspSettings,
    /// Each language's server: Boltty's defaults with the user's `language_servers` entries put over them.
    pub language_servers: std::collections::BTreeMap<String, LanguageServer>,
    /// How many panes a new window opens with when no saved layout is restored: 1, or 2 (one above the other).
    pub new_window_panes: u8,
    /// The session server instances other than `main` (crate::instances).
    pub instances: Vec<crate::instances::InstanceEntry>,
    /// Which tabs a window shows: its own, or every tab of its server.
    pub window_tabs: WindowTabs,
    /// Starting Boltty with no window open reopens every window that closed together at the end of the last session,
    /// not only the last one.
    pub reopen_windows: bool,
    /// The top-level settings as the file holds them, without `instances`: what an instance's settings start from.
    pub(crate) document: TopLevel,
}

/// Terminal colours set apart from the window theme; each unset one follows the theme.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalColors {
    pub background: Option<crate::themes::Color>,
    pub foreground: Option<crate::themes::Color>,
    pub cursor: Option<crate::themes::Color>,
    /// The background of selected cells.
    pub selection: Option<crate::themes::Color>,
    pub ansi: Option<[crate::themes::Color; 16]>,
}

/// When the programs and agents of a restore start again (`restore_when`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RestoreWhen {
    /// When the first window or terminal connects.
    #[default]
    Connect,
    /// As the server starts, with no client.
    Start,
}

/// Which coding agents a restore brings back (`restore_agents`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RestoreAgents {
    /// None.
    Off,
    /// Those started from Boltty.
    Boltty,
    /// Those too that were typed into a shell.
    #[default]
    Typed,
}

/// The most entries `restore_programs` holds, and the longest one.
pub const RESTORE_PROGRAMS_MOST: usize = 32;
pub const RESTORE_PROGRAM_BYTES: usize = 256;

/// Cursor blinking: follow GNOME's setting, or always on or off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorBlink { #[default] System, On, Off }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabStyle { #[default] Horizontal, Vertical }
/// How the side tabs are grouped: under the repository each tab's folder is in (`project`), or not at all (`none`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TabGroups { #[default] Project, Flat }
/// The message for a `tab_groups` value other than the two it takes.
/// The top-level settings a file held, kept with its Config for [`Config::for_instance`]. It is how the Config was
/// read, not a setting: its Debug output names nothing, so two Configs with the same settings print alike however they
/// were read.
#[derive(Clone, Default)]
pub struct TopLevel(pub(crate) serde_json::Map<String, serde_json::Value>);

impl std::fmt::Debug for TopLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TopLevel")
    }
}

/// Which tabs a window shows (`window_tabs`): the ones it owns, or every tab of its server, as before 2.5.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowTabs { #[default] Own, All }
pub const WINDOW_TABS_ERROR: &str = "window_tabs must be \"own\" or \"all\"";
pub const TAB_GROUPS_ERROR: &str = "tab_groups must be \"project\" or \"none\"";
/// How hierarchy lines are drawn, in the side tabs (`side_tab_lines`) and in the tools panel's Files tree
/// (`files_tree_lines`). Cards lists the current project's tabs as cards with no lines, so the Files tree has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineStyle { #[default] Graph, Quiet, Trace, Cards, Off }
impl LineStyle {
    /// The side tabs' styles, in the order L steps through them.
    pub const SIDE_TABS: &'static [LineStyle] = &[Self::Graph, Self::Quiet, Self::Trace, Self::Cards, Self::Off];
    /// The Files tree's styles, in the same order.
    pub const FILES_TREE: &'static [LineStyle] = &[Self::Graph, Self::Quiet, Self::Trace, Self::Off];

    /// The style as the settings file spells it.
    pub fn name(self) -> &'static str {
        match self { Self::Graph => "graph", Self::Quiet => "quiet", Self::Trace => "trace", Self::Cards => "cards", Self::Off => "off" }
    }

    /// The style as Settings words it.
    pub fn label(self) -> &'static str {
        match self { Self::Graph => "Git graph", Self::Quiet => "Quiet", Self::Trace => "Trace", Self::Cards => "Cards", Self::Off => "Off" }
    }

    /// The style among `offered` the settings file spells `name`.
    pub fn named(name: &str, offered: &[LineStyle]) -> Option<LineStyle> {
        offered.iter().copied().find(|style| style.name() == name)
    }

    /// The next style among `offered`, or with `back` the one before, round and round (L and Shift+L).
    pub fn step(self, back: bool, offered: &[LineStyle]) -> LineStyle {
        let count = offered.len();
        let place = offered.iter().position(|&style| style == self).unwrap_or(0);
        let next = if back { place + count - 1 } else { place + 1 };
        offered.get(next % count.max(1)).copied().unwrap_or(self)
    }
}
/// How round the corners of controls and cards are (`corner_roundness`): a factor on every radius Boltty draws, with
/// Default the look Boltty always had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Roundness { Square, Subtle, #[default] Default, Round }
impl Roundness {
    /// The four steps, in the order Settings offers them.
    pub const ALL: [Roundness; 4] = [Self::Square, Self::Subtle, Self::Default, Self::Round];

    /// The step as the settings file spells it.
    pub fn name(self) -> &'static str {
        match self { Self::Square => "square", Self::Subtle => "subtle", Self::Default => "default", Self::Round => "round" }
    }

    /// The step as Settings words it.
    pub fn label(self) -> &'static str {
        match self { Self::Square => "Square", Self::Subtle => "Subtle", Self::Default => "Default", Self::Round => "Round" }
    }

    /// The step the settings file spells `name`, if any.
    pub fn named(name: &str) -> Option<Roundness> {
        Self::ALL.into_iter().find(|step| step.name() == name)
    }

    /// What every radius is multiplied by.
    pub fn factor(self) -> f32 {
        match self { Self::Square => 0.0, Self::Subtle => 0.5, Self::Default => 1.0, Self::Round => 1.5 }
    }
}
/// The sentence for a `corner_roundness` value that is none of the four. Unlike other keys, such a value is no config
/// error: the window uses Default and keeps every other setting.
pub fn roundness_notice(value: &str) -> String {
    format!("corner_roundness: unknown value \"{value}\", using Default (square, subtle, default or round)")
}
/// The message for a `side_tab_lines` value other than the five it takes.
pub const SIDE_TAB_LINES_ERROR: &str = "side_tab_lines must be \"graph\", \"quiet\", \"trace\", \"cards\" or \"off\"";
/// The message for a `files_tree_lines` value other than the four it takes.
pub const FILES_TREE_LINES_ERROR: &str = "files_tree_lines must be \"graph\", \"quiet\", \"trace\" or \"off\"";
/// An edge of the window a side panel sits on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelSide { #[default] Left, Right }
/// The tools panel's edge: Auto keeps it where it has always been, right with side tabs and left with top tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolsSide { #[default] Auto, Left, Right }
/// Which panel sits at the window's edge when the side tabs and the tools panel share a side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PanelOrder { #[default] TabsOutside, ToolsOutside }
/// The window buttons Boltty draws on a desktop that draws no window frame (`window_buttons`): minimize, maximize and
/// close, or the ones the desktop is set to show, on the sides it is set to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowButtons { #[default] All, Desktop }
/// How an agent event is told: a card in the window, a desktop notification, both, or neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotifyWay { #[default] CardAndDesktop, Card, Desktop, Nothing }
impl NotifyWay {
    /// Whether the window draws a card for the event.
    pub fn card(self) -> bool {
        matches!(self, NotifyWay::CardAndDesktop | NotifyWay::Card)
    }
    /// Whether the event may become a desktop notification (while the window is not focused).
    pub fn desktop(self) -> bool {
        matches!(self, NotifyWay::CardAndDesktop | NotifyWay::Desktop)
    }
    /// The value as the settings file spells it.
    pub fn name(self) -> &'static str {
        match self {
            NotifyWay::CardAndDesktop => "card-and-desktop",
            NotifyWay::Card => "card",
            NotifyWay::Desktop => "desktop",
            NotifyWay::Nothing => "nothing",
        }
    }
}
/// The window corner the agent cards stack in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NotifyCorner { #[default] BottomRight, TopRight }
/// The message for a `tools_panel_side` value other than the three it takes; the panel then stays where Auto puts it.
pub const TOOLS_PANEL_SIDE_ERROR: &str = "tools_panel_side must be \"left\", \"right\" or \"auto\"";
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommandInput { #[default] Editor, Classic }
/// What Ctrl+R does in the command input at a shell prompt (`history_ctrl_r`): Boltty's history panel unless the
/// shell binds the key to something of its own, which then gets it (the default); always the panel; always the shell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryCtrlR { #[default] PanelUnlessBound, Panel, Shell }
impl HistoryCtrlR {
    /// The config file's spelling.
    pub fn name(self) -> &'static str {
        match self {
            HistoryCtrlR::PanelUnlessBound => "panel_unless_bound",
            HistoryCtrlR::Panel => "panel",
            HistoryCtrlR::Shell => "shell",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockStyle { #[default] Quiet, Cards }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool { Files, Changes, Recent, Agents }
/// Every tool with its config id and label, in the order Boltty shows and writes them.
pub const TOOLS: [(Tool, &str, &str); 4] = [(Tool::Files, "files", "Files"), (Tool::Changes, "changes", "Changes"), (Tool::Recent, "recent", "Recent"), (Tool::Agents, "agents", "Agents")];
impl Tool {
    pub fn id(self) -> &'static str { TOOLS.iter().find(|t| t.0 == self).map(|t| t.1).unwrap_or("files") }
    pub fn label(self) -> &'static str { TOOLS.iter().find(|t| t.0 == self).map(|t| t.2).unwrap_or("Files") }
}

impl TerminalColors {
    pub fn from_value(value: &serde_json::Value) -> Result<Self, String> {
        let object = value.as_object().ok_or("terminal_colors must be an object")?;
        let color = |key: &str, value: &serde_json::Value| -> Result<crate::themes::Color, String> {
            let text = value.as_str().ok_or_else(|| format!("terminal_colors.{key} must be #rrggbb"))?;
            crate::themes::parse_color(text).map(|c| [c[0], c[1], c[2], 255]).map_err(|_| format!("terminal_colors.{key} must be #rrggbb"))
        };
        let mut out = Self::default();
        for (key, value) in object {
            match key.as_str() {
                "background" => out.background = Some(color(key, value)?),
                "foreground" => out.foreground = Some(color(key, value)?),
                "cursor" => out.cursor = Some(color(key, value)?),
                "selection" => out.selection = Some(color(key, value)?),
                "ansi" => {
                    let list = value.as_array().filter(|l| l.len() == 16).ok_or("terminal_colors.ansi must list 16 colours")?;
                    let mut ansi = [[0; 4]; 16];
                    for (slot, value) in ansi.iter_mut().zip(list) { *slot = color("ansi", value)?; }
                    out.ansi = Some(ansi);
                }
                _ => return Err(format!("unknown terminal_colors field: {key}")),
            }
        }
        Ok(out)
    }
}

/// The [Dark] section of a Ptyxis .palette file as a terminal_colors object
/// (background, foreground, cursor, ansi from Color0..Color15, lowercase #rrggbb).
pub fn import_ptyxis_palette(text: &str) -> Result<serde_json::Value, String> {
    let mut section = "";
    let mut found = std::collections::BTreeMap::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') { section = &line[1..line.len() - 1]; continue; }
        if section != "Dark" { continue; }
        if let Some((key, value)) = line.split_once('=') { found.insert(key.trim().to_owned(), value.trim().to_owned()); }
    }
    let hex = |key: &str| -> Result<String, String> {
        let value = found.get(key).ok_or_else(|| format!("the palette's [Dark] section has no {key}"))?;
        let color = crate::themes::parse_color(value).map_err(|_| format!("{key}={value} is not #rrggbb"))?;
        Ok(format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]))
    };
    let ansi = (0..16).map(|i| hex(&format!("Color{i}"))).collect::<Result<Vec<_>, _>>()?;
    Ok(serde_json::json!({"background": hex("Background")?, "foreground": hex("Foreground")?,
        "cursor": hex("Cursor").or_else(|_| hex("Foreground"))?, "ansi": ansi}))
}

/// One agent tool: a display name and the command typed into the new pane's shell, and, for an agent that speaks the
/// Agent Client Protocol (usually through an adapter the user installs), the command that starts it that way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentTool {
    pub name: String,
    pub command: String,
    /// With it set, the tool starts in Blocks: the session server runs this command as the pane's ACP agent.
    pub acp_command: Option<String>,
    /// Typed in a pane that ran this agent, in its folder, after a restart (`claude --continue`); without it the pane
    /// comes back as a shell. Boltty never guesses one.
    pub resume_command: Option<String>,
    /// Typed instead when the conversation the pane had open is known, `{conversation}` standing for it
    /// (`claude --resume {conversation}`).
    pub resume_conversation_command: Option<String>,
    /// Where a running agent says which conversation it has open: a file named by its process id (`{pid}`) and the
    /// top-level field of its JSON. Both or neither.
    pub conversation_source: Option<(String, String)>,
}

/// What stands for the conversation's id in `resume_conversation_command`.
pub const CONVERSATION: &str = "{conversation}";
/// Why a `resume_conversation_command` is refused.
pub const CONVERSATION_MISSING: &str = "Write {conversation} where the conversation's id goes.";

/// Whether `command` holds [`CONVERSATION`] once, as a word of its own. The planted `placeholder-not-required` takes
/// any command.
pub fn names_conversation(command: &str) -> bool {
    if crate::faults::planted("placeholder-not-required") {
        return true;
    }
    command.matches(CONVERSATION).count() == 1 && command.split_whitespace().any(|word| word == CONVERSATION)
}

impl AgentTool {
    /// The file name of the program its command starts.
    pub fn program(&self) -> Option<&str> {
        self.command.split_whitespace().next()?.rsplit('/').next()
    }

    /// What the command that brings this agent back usually is, for a button that writes it when the user presses it:
    /// for the folder's latest conversation, or with `own` for the one a pane had open. Only for an agent whose
    /// command is that one program, with its path if it has one: Boltty does not know what other flags or a wrapper
    /// need. Never used without that press.
    pub fn usual_resume(&self, own: bool) -> Option<String> {
        // The planted `fill-for-any-command` knows one for every command.
        let any = crate::faults::planted("fill-for-any-command");
        if self.command.contains(char::is_whitespace) && !any {
            return None;
        }
        let words = match (self.program()?, own) {
            ("claude", false) | ("pi", false) => "--continue",
            ("claude", true) => "--resume {conversation}",
            ("pi", true) => "--session {conversation}",
            ("codex", false) => "resume --last",
            (_, false) if any => "--continue",
            _ => return None,
        };
        Some(format!("{} {words}", self.command))
    }

    /// Whether the agent is one that has no way to tell which conversation it has open.
    pub fn keeps_its_conversation(&self) -> bool {
        self.conversation_source.is_none() && matches!(self.program(), Some("codex" | "agy"))
    }

    /// The file and field that name a running agent's conversation: the entry's own, else what is known of `claude`.
    pub fn conversation_source(&self) -> Option<(&str, &str)> {
        if let Some((file, field)) = &self.conversation_source {
            return Some((file, field));
        }
        (self.program() == Some("claude")).then_some(("~/.claude/sessions/{pid}.json", "sessionId"))
    }

    /// `acp_command` as the program and its arguments, split as a shell splits words: on blanks, with 'single' and
    /// "double" quotes and backslash escapes, and nothing expanded. None without one, or when a quote is not closed.
    pub fn acp_argv(&self) -> Option<Vec<String>> {
        shell_words(self.acp_command.as_deref()?)
    }
}

/// `command` split into words as [`AgentTool::acp_argv`] says; None for none, or when a quote is not closed.
pub fn shell_words(command: &str) -> Option<Vec<String>> {
    let (mut words, mut word, mut started) = (Vec::new(), String::new(), false);
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            '\'' => {
                started = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => word.push(chars.next()?),
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                started = true;
                word.push(chars.next()?);
            }
            c => {
                started = true;
                word.push(c);
            }
        }
    }
    if started {
        words.push(word);
    }
    (!words.is_empty()).then_some(words)
}

#[cfg(test)]
#[test]
fn only_a_known_program_alone_has_a_usual_resume_command() {
    let tool = |command: &str| AgentTool { command: command.into(), ..AgentTool::default() };
    let usual = |command: &str| (tool(command).usual_resume(false), tool(command).usual_resume(true));
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(usual("claude"), (some("claude --continue"), some("claude --resume {conversation}")));
    assert_eq!(usual("/opt/pi"), (some("/opt/pi --continue"), some("/opt/pi --session {conversation}")));
    assert_eq!(usual("codex"), (some("codex resume --last"), None));
    for other in ["claude --model x", "claude-work", "agy", "env claude"] {
        assert_eq!(usual(other), (None, None), "{other}");
    }
}

#[cfg(test)]
#[test]
fn acp_commands_split_into_words() {
    let tool = |command: &str| AgentTool { acp_command: Some(command.into()), ..AgentTool::default() };
    assert_eq!(
        tool(r#"npx  'my agent' --dir "a \"b\" c" x\ y"#).acp_argv().unwrap(),
        ["npx", "my agent", "--dir", "a \"b\" c", "x y"]
    );
    assert_eq!(tool("agent 'open").acp_argv(), None);
    assert_eq!(AgentTool::default().acp_argv(), None);
}

pub fn default_agents() -> Vec<AgentTool> {
    [("Claude Code", "claude"), ("Codex", "codex"), ("Pi", "pi")]
        .into_iter()
        .map(|(name, command)| AgentTool { name: name.into(), command: command.into(), ..AgentTool::default() })
        .collect()
}

impl Config {
    pub fn history_settings(&self) -> boltty_core::history::Settings {
        boltty_core::history::Settings { enabled: self.history, days: self.history_days, output_kib: self.history_output_kib }
    }

    /// How the server instance `instance` logs: in `<log_folder>/<instance>/`, by default under the state folder. A
    /// named instance whose entry sets no `log` takes its profile's default: everything on Light, nothing on Full
    /// (the top-level `log` is `main`'s own).
    pub fn log_settings(&self, instance: &str) -> boltty_core::logs::Settings {
        let folder = self.log_folder.clone().or_else(|| crate::platform::state_folder().map(|state| state.join("logs")));
        let mode = match self.instance(instance) {
            Some(entry) if !entry.settings.contains_key("log") => match entry.profile {
                crate::instances::Profile::Light => boltty_core::logs::Mode::CommandsAndOutput,
                crate::instances::Profile::Full => boltty_core::logs::Mode::Off,
            },
            _ => self.log,
        };
        boltty_core::logs::Settings {
            mode,
            root: folder.map(|folder| folder.join(instance)),
            file_mib: self.log_file_mib,
            keep_days: self.log_keep_days,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            font_size_pt: 12.0,
            font_size: 16.0,
            theme: ThemePreference::System,
            theme_dark: "stone-dark".into(),
            theme_light: "stone-light".into(),
            post_ai: false,
            ai_features_asked: false,
            colors: BTreeMap::new(),
            columns: 80,
            rows: 24,
            compose_dictionary: "en_US".into(),
            compose_dictionary_dir: PathBuf::from("/usr/share/hunspell"),
            compose_send_enter: false,
            compose_spell_check: true,
            compose_words: None,
            osc52_write: true,
            osc52_read: false,
            ask_before_closing: true,
            close_without_asking: CLOSE_WITHOUT_ASKING.iter().map(|name| (*name).to_owned()).collect(),
            notify_after_seconds: 10,
            restore_layout: true,
            restore_scrollback_lines: 2_000,
            restore_save_seconds: 30,
            restore_programs: Vec::new(),
            restore_agents: RestoreAgents::Typed,
            restore_when: RestoreWhen::Connect,
            keep_shells_on_upgrade: true,
            opacity: 0.94,
            animations: true,
            smooth_scrolling: true,
            first_start_logo: true,
            change_counts: true,
            tools_panel: true,
            tab_style: TabStyle::Horizontal,
            tab_groups: TabGroups::Project,
            side_tab_lines: LineStyle::Graph,
            corner_roundness: Roundness::Default,
            corner_roundness_unknown: None,
            files_tree_lines: LineStyle::Graph,
            side_tabs_side: PanelSide::Left,
            tools_panel_side: ToolsSide::Auto,
            side_panel_order: PanelOrder::TabsOutside,
            window_buttons: WindowButtons::All,
            tools: TOOLS.iter().map(|t| t.0).collect(),
            command_input: CommandInput::Editor,
            history_ctrl_r: HistoryCtrlR::PanelUnlessBound,
            worktree_folder: "{repository}.worktrees/{branch}".into(),
            block_style: BlockStyle::Quiet,
            line_input_programs: Vec::new(),
            status_line: true,
            font_family: "JetBrains Mono".into(),
            font_ligatures: false,
            ui_font_family: "Inter".into(),
            history: true,
            history_days: 90,
            history_output_kib: 256,
            log: boltty_core::logs::Mode::Off,
            log_folder: None,
            log_file_mib: 64,
            log_keep_days: 0,
            profile: crate::instances::Profile::Full,
            cell_width_scale: 1.0,
            cell_height_scale: 1.0,
            terminal_colors: TerminalColors::default(),
            cursor_blink: CursorBlink::System,
            cursor_blink_time_ms: 1200,
            cursor_blink_timeout_s: 10,
            agents: default_agents(),
            agent_pane_access: true,
            notify_needs_you: NotifyWay::CardAndDesktop,
            notify_done: NotifyWay::CardAndDesktop,
            notify_stopped: NotifyWay::CardAndDesktop,
            notify_card_seconds: 8,
            sessions: boltty_core::SessionSettings::default(),
            session_menu_entries: true,
            attach: crate::attach::AttachSettings::default(),
            copy_keys: crate::copy_mode::KeySet::Vi,
            window_copy_mode: true,
            notify_corner: NotifyCorner::BottomRight,
            new_window_panes: 1,
            ai: crate::ai_config::AiConfig::default(),
            editor: EditorSettings::default(),
            lsp: LspSettings::default(),
            language_servers: crate::editor_config::default_servers(),
            instances: Vec::new(),
            window_tabs: WindowTabs::Own,
            reopen_windows: true,
            document: TopLevel::default(),
        }
    }
}

/// CLI overrides are session-only. Call parse_flag in the argument parser, not
/// on option values, and apply after each config load/reload. Enforcement belongs
/// to the app/server; parsing this flag alone does not revoke agent access.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartupOverrides {
    pub post_ai: bool,
    /// Every pane shows the shell's own prompt whatever `command_input` says, for a window that draws no command
    /// input of its own; with editor mode its panes would show no prompt at all.
    pub classic_input: bool,
}
impl StartupOverrides {
    /// True means the flag was consumed; unknown arguments remain with the caller.
    pub fn parse_flag(&mut self, flag: &str) -> bool {
        if flag != "--post-ai" { return false; }
        self.post_ai = true;
        true
    }
    pub fn apply(&self, config: &mut Config) {
        config.post_ai |= self.post_ai;
        if self.classic_input { config.command_input = CommandInput::Classic; }
    }
    /// Whether the session server runs its panes in editor mode (no shell prompt) for this config.
    pub fn editor_mode(&self, config: &Config) -> bool {
        !self.classic_input && config.command_input == CommandInput::Editor
    }
}

#[cfg(test)]
#[test]
fn corner_roundness_takes_four_steps_and_never_fails_the_file() {
    for (written, step) in [("square", Roundness::Square), ("subtle", Roundness::Subtle), ("default", Roundness::Default), ("round", Roundness::Round)] {
        let config = Config::from_json(&format!(r#"{{"corner_roundness":"{written}"}}"#)).unwrap();
        assert_eq!((config.corner_roundness, config.corner_roundness_unknown), (step, None));
    }
    assert_eq!(Config::from_json("{}").unwrap().corner_roundness, Roundness::Default);
    let config = Config::from_json(r#"{"corner_roundness":"huge","tab_style":"vertical"}"#).unwrap();
    assert_eq!(config.corner_roundness, Roundness::Default);
    assert_eq!(config.tab_style, TabStyle::Vertical);
    assert_eq!(config.corner_roundness_unknown.as_deref(), Some("huge"));
    assert_eq!(
        roundness_notice("huge"),
        "corner_roundness: unknown value \"huge\", using Default (square, subtle, default or round)"
    );
    let xml = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <corner_roundness>huge</corner_roundness>\n  <tab_style>vertical</tab_style>\n</boltty>\n";
    let (config, _, soft) = crate::config_xml::load_soft(xml).expect("an unknown step never stops the window");
    assert_eq!((config.corner_roundness, config.tab_style, soft), (Roundness::Default, TabStyle::Vertical, None));
    assert_eq!(config.corner_roundness_unknown.as_deref(), Some("huge"));
}

#[cfg(test)]
#[test]
fn calm_window_defaults(){
    let mut config=Config::window_from_json("{}").unwrap();
    if std::env::var_os("BOLTTY_WINDOW_FONT_FAULT").is_some(){config.font_size=12.0;}
    assert_eq!((config.font_size,config.font_size_pt,config.opacity,config.cell_height_scale),(11.0*4.0/3.0,11.0,1.0,1.25));
    assert_eq!((config.font_family.as_str(),config.ui_font_family.as_str()),("Geist Mono","Geist"));
    let old=Config::window_from_json(r#"{"font_size_pt":12,"font_family":"JetBrains Mono","ui_font_family":"Inter","opacity":0.94}"#).unwrap();
    assert_eq!((old.font_size,old.font_size_pt,old.opacity),(16.0,12.0,0.94));
    assert_eq!((old.font_family.as_str(),old.ui_font_family.as_str()),("JetBrains Mono","Inter"));
}

impl Config {
    pub fn selected_theme_id(&self, system_light: bool) -> &str {
        match self.theme {
            ThemePreference::Light => &self.theme_light,
            ThemePreference::Dark => &self.theme_dark,
            ThemePreference::System | ThemePreference::Omarchy if system_light => &self.theme_light,
            ThemePreference::System | ThemePreference::Omarchy => &self.theme_dark,
        }
    }
    /// Resolve an M12 theme and apply semantic config overrides to a copy.
    /// Legacy-only colour tokens stay usable by resolved_theme, not this API.
    pub fn resolved_document(&self, store: &crate::theme_store::ThemeStore, system_light: bool) -> Result<crate::themes::Theme, String> {
        let mut theme = store.get(self.selected_theme_id(system_light))?;
        let expected = match self.theme {
            ThemePreference::Light => crate::themes::Appearance::Light,
            ThemePreference::Dark => crate::themes::Appearance::Dark,
            ThemePreference::System | ThemePreference::Omarchy if system_light => {
                crate::themes::Appearance::Light
            }
            ThemePreference::System | ThemePreference::Omarchy => crate::themes::Appearance::Dark,
        };
        if theme.appearance != expected { return Err("selected theme has the wrong appearance".into()); }
        for (token, color) in &self.colors {
            if crate::themes::COLOR_TOKENS.contains(&token.as_str()) { theme.colors.set(token, *color)?; }
        }
        Ok(theme)
    }
    pub fn resolved_theme(&self, system_light: bool) -> crate::look::Theme {
        let light = match self.theme {
            ThemePreference::Light => true, ThemePreference::Dark => false,
            ThemePreference::System | ThemePreference::Omarchy => system_light,
        };
        let mut theme = if light { crate::look::Theme::light() } else { crate::look::Theme::dark() };
        for (token, color) in &self.colors {
            // from_json has already validated each token.
            let _ = theme.override_color(token, *color);
        }
        theme
    }
    /// Straight alpha byte for scene clear; renderer reports opaque-only surfaces.
    pub fn opacity_alpha(&self) -> u8 {
        let opacity = if self.opacity.is_finite() { self.opacity.clamp(0.5, 1.0) } else { 0.94 };
        (opacity * 255.0).round() as u8
    }

    /// Live-window defaults. Legacy fixture constructors keep their original metrics.
    pub fn window_defaults() -> Self {
        // Terminal text 11 pt (14.67 px) with lines 1.25 times the font's natural height, as Ptyxis draws it.
        Self { font_size:11.0*4.0/3.0, font_size_pt:11.0, cell_height_scale:1.25, font_family:"Geist Mono".into(),ui_font_family:"Geist".into(),opacity:1.0,..Self::default() }
    }
    pub fn window_from_json(json:&str)->Result<Self,String>{
        let mut value:serde_json::Value=serde_json::from_str(json).map_err(|error|format!("invalid JSON: {error}"))?;
        let object=value.as_object_mut().ok_or("config must be a JSON object")?;
        if !object.contains_key("font_size") && !object.contains_key("font_size_pt"){object.insert("font_size_pt".into(),serde_json::json!(11));}
        for (key,value) in [("font_family",serde_json::json!("Geist Mono")),("ui_font_family",serde_json::json!("Geist")),("opacity",serde_json::json!(1.0)),("cell_height_scale",serde_json::json!(1.25))]{
            object.entry(key.to_owned()).or_insert(value);
        }
        Self::from_json(&value.to_string())
    }

    /// As `window_from_json`, except that a bad value of a setting that falls back on its own (config_xml's
    /// `is_soft`, as in config.xml) is left out with the other settings kept; the second item is its error.
    pub fn window_from_json_soft(json: &str) -> Result<(Self, Option<String>), String> {
        let error = match Self::window_from_json(json) { Ok(config) => return Ok((config, None)), Err(error) => error };
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(json) else { return Err(error) };
        let Some(object) = value.as_object_mut() else { return Err(error) };
        let mut messages = Vec::new();
        let soft: Vec<String> = object.keys().filter(|key| crate::config_xml::is_soft(key)).cloned().collect();
        for key in &soft {
            let Some(setting) = object.get(key) else { continue };
            let single = serde_json::Value::Object(std::iter::once((key.to_owned(), setting.clone())).collect());
            if let Err(own) = Self::from_json(&single.to_string()) {
                object.remove(key);
                messages.push(own);
            }
        }
        if messages.is_empty() { return Err(error); }
        let config = Self::window_from_json(&value.to_string()).map_err(|_| error)?;
        Ok((config, Some(messages.join("; "))))
    }

    /// The settings in a file's text: XML, or the old JSON format for a path ending in .json.
    pub fn from_file(path: &Path, text: &str) -> Result<Self, String> {
        // Unknown keys are named even when another setting is wrong.
        if let Some(sentence) = crate::unknown_keys::file_notice(path, text) {
            eprintln!("boltty: {sentence}");
        }
        crate::unknown_keys::server_rejects(path, text)?;
        if is_json_path(path) {
            let (config, soft) = Self::window_from_json_soft(text)?;
            if let Some(error) = soft { eprintln!("boltty: config {}: {error}", path.display()); }
            return Ok(config);
        }
        let (config, _, soft) = crate::config_xml::load_soft(text)?;
        if let Some(error) = soft { eprintln!("boltty: config {}: {error}", path.display()); }
        Ok(config)
    }
    /// Reads the settings. With no explicit path, an old config.json beside a missing config.xml is
    /// migrated first. A file that does not parse, holds a bad value or may not be read never stops
    /// Boltty: the defaults are used, the error goes to stderr, and Settings shows it. A file that
    /// holds a setting Boltty removed loses it here ([`crate::retired`]).
    pub fn load(explicit: Option<&Path>) -> Result<Self, String> {
        Self::load_from(explicit, false)
    }

    /// As [`Config::load`], except that a bad value in the file is an error instead of a notice and the defaults: for
    /// a command that cannot show a notice and would otherwise run on settings the user did not write.
    pub fn load_strict(explicit: Option<&Path>) -> Result<Self, String> {
        Self::load_from(explicit, true)
    }

    fn load_from(explicit: Option<&Path>, strict: bool) -> Result<Self, String> {
        let default_path;
        let path = match explicit {
            Some(path) => path,
            None => {
                let Some(path) = crate::platform::settings_path() else {
                    return Ok(Self::window_defaults());
                };
                default_path = path;
                if let Err(error) = crate::config_xml::migrate(&default_path) { eprintln!("boltty: {error}"); }
                &default_path
            }
        };
        let mut config = match fs::read_to_string(path) {
            Ok(text) => {
                // The settings Boltty removed leave the file before anything is said about it, so a line number in a
                // notice counts the file as it now is. The planted fault `retired-key-named` reads it as it was.
                let text = match crate::retired::remove_from_file(path) {
                    Some(cleaned) if !crate::faults::planted("retired-key-named") => cleaned,
                    _ => text,
                };
                // Model names Boltty wrote before full names are rewritten in the file once, so the file and every
                // list say the same name.
                let text = crate::ai_config::full_names_in_file(path).unwrap_or(text);
                match Self::from_file(path, &text) {
                    Ok(config) => config,
                    Err(error) => {
                        if strict && !crate::faults::planted("bad-value-ignored") {
                            return Err(format!("{}: {error}", path.display()));
                        }
                        // The planted fault `bad-value-ignored` treats every error like an unknown key's.
                        if !crate::faults::planted("bad-value-ignored") {
                            eprintln!("boltty: config {}: {error}; using the default settings", path.display());
                        }
                        Self::window_defaults()
                    }
                }
            }
            // A file the user may not read is like a broken one: Boltty starts with the defaults.
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                eprintln!("boltty: config {}: {error}; using the default settings", path.display());
                Self::window_defaults()
            }
            Err(error) if explicit.is_none() && error.kind() == ErrorKind::NotFound => Self::window_defaults(),
            Err(error) => return Err(format!("config {}: {error}", path.display())),
        };
        config.compose_words = path.parent().map(|parent| parent.join("compose-words.txt"));
        Ok(config)
    }

    /// A Config from a JSON object of settings. A key Boltty does not read is ignored ([`crate::unknown_keys`]
    /// names it for the window's notice); a bad value of a key it does read is an error.
    pub fn from_json(json: &str) -> Result<Self, String> {
        Self::read_json(json).map(|(config, _)| config)
    }

    /// As [`Config::from_json`], with the keys that were ignored, in the object's order.
    pub(crate) fn read_json(json: &str) -> Result<(Self, Vec<String>), String> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|error| format!("invalid JSON: {error}"))?;
        let object = value.as_object().ok_or("config must be a JSON object")?;
        let mut config = Self::default();
        let mut legacy_rails = None;
        let mut ignored = Vec::new();
        for (key, value) in object {
            match key.as_str() {
                "theme" => {
                    config.theme = match value.as_str() {
                        Some("dark") => ThemePreference::Dark,
                        Some("light") => ThemePreference::Light,
                        Some("system") => ThemePreference::System,
                        Some("omarchy") => ThemePreference::Omarchy,
                        _ => return Err("theme must be dark, light, system or omarchy".into()),
                    };
                }
                "theme_dark" | "theme_light" => {
                    let id = value.as_str().ok_or_else(|| format!("{key} must be a theme ID string"))?;
                    crate::theme_store::validate_id(id)?;
                    if !id.starts_with("user:") {
                        let appearance = crate::themes::builtin(id)?.appearance;
                        if (key == "theme_light") != (appearance == crate::themes::Appearance::Light) {
                            return Err(format!("{key} has the wrong appearance"));
                        }
                    }
                    if key == "theme_dark" { config.theme_dark = id.into(); }
                    else { config.theme_light = id.into(); }
                }
                "post_ai" => {
                    config.post_ai = value.as_bool().ok_or("post_ai must be a boolean")?;
                }
                "ai_features_asked" => {
                    config.ai_features_asked =
                        value.as_bool().ok_or("ai_features_asked must be a boolean")?;
                }
                "colors" => {
                    let colors = value.as_object().ok_or("colors must be an object")?;
                    for (token, value) in colors {
                        if !crate::look::COLOR_TOKENS.contains(&token.as_str()) && !crate::themes::COLOR_TOKENS.contains(&token.as_str()) {
                            // A retired colour is ignored whatever it holds and named in the unknown-settings notice
                            // (the planted fault `old-colour-fails` makes it an error again); any other unknown token
                            // is an error (the planted fault `any-colour-accepted` ignores it too).
                            let ignored = if crate::themes::is_retired_color(token) {
                                !crate::faults::planted("old-colour-fails")
                            } else {
                                crate::faults::planted("any-colour-accepted")
                            };
                            if ignored {
                                continue;
                            }
                            return Err(format!("unknown color token: {token}"));
                        }
                        let text = value.as_str().ok_or_else(|| format!("colors.{token} must be #rrggbb or #rrggbbaa"))?;
                        let color = crate::themes::parse_color(text).map_err(|_| format!("colors.{token} must be #rrggbb or #rrggbbaa"))?;
                        config.colors.insert(token.clone(), color);
                    }
                }
                "font_size" => {
                    let pixels = value.as_f64().ok_or("font_size must be a number")?;
                    if !pixels.is_finite() || !(8.0..=32.0).contains(&pixels) {
                        return Err("font_size must be finite and between 8 and 32".into());
                    }
                    config.font_size = pixels as f32;
                }
                "font_size_pt" => {
                    let points = value.as_f64().ok_or("font_size_pt must be a number")?;
                    if !points.is_finite() || !(6.0..=48.0).contains(&points) {
                        return Err("font_size_pt must be finite and between 6 and 48".into());
                    }
                    config.font_size_pt = points as f32;
                }
                "columns" | "rows" => {
                    let dimension = value
                        .as_u64()
                        .filter(|n| (1..=1000).contains(n))
                        .ok_or_else(|| format!("{key} must be an integer between 1 and 1000"))?
                        as usize;
                    if key == "columns" {
                        config.columns = dimension;
                    } else {
                        config.rows = dimension;
                    }
                }
                "compose_dictionary" => {
                    let language = value.as_str().ok_or("compose_dictionary must be a string")?;
                    if language.is_empty() || language.len() > 64
                        || !language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                    {
                        return Err("compose_dictionary must be a safe locale name (letters, digits, _ or -)".into());
                    }
                    config.compose_dictionary = language.into();
                }
                "compose_dictionary_dir" => {
                    let dir = PathBuf::from(value.as_str().ok_or("compose_dictionary_dir must be a string")?);
                    if !dir.is_absolute() { return Err("compose_dictionary_dir must be absolute".into()); }
                    config.compose_dictionary_dir = dir;
                }
                "font_ligatures" => {
                    config.font_ligatures = value.as_bool().ok_or("font_ligatures must be true or false")?;
                }
                "osc52_write" => {
                    config.osc52_write = value.as_bool().ok_or("osc52_write must be a boolean")?;
                }
                "ask_before_closing" => {
                    config.ask_before_closing = value.as_bool().ok_or("ask_before_closing must be a boolean")?;
                }
                "restore_scrollback_lines" => {
                    config.restore_scrollback_lines = value.as_u64().filter(|n| *n <= 10_000).and_then(|n| usize::try_from(n).ok())
                        .ok_or("restore_scrollback_lines takes a number from 0 to 10,000 (0 saves no output)")?;
                }
                "restore_save_seconds" => {
                    config.restore_save_seconds = value.as_u64().filter(|n| (5..=600).contains(n))
                        .ok_or("restore_save_seconds takes a number of seconds from 5 to 600")?;
                }
                "restore_programs" => {
                    let list = value.as_array().ok_or("restore_programs must be a list of commands, such as [\"cargo watch -x check\"]")?;
                    if list.len() > RESTORE_PROGRAMS_MOST {
                        return Err(format!("restore_programs holds at most {RESTORE_PROGRAMS_MOST} commands"));
                    }
                    let mut programs = Vec::new();
                    for item in list {
                        let program = item.as_str().map(str::trim)
                            .filter(|p| !p.is_empty() && p.len() <= RESTORE_PROGRAM_BYTES && !p.chars().any(char::is_control))
                            .ok_or(format!("restore_programs: each entry is a command of 1 to {RESTORE_PROGRAM_BYTES} bytes without control characters"))?;
                        programs.push(program.to_owned());
                    }
                    config.restore_programs = programs;
                }
                "restore_agents" => {
                    config.restore_agents = match value.as_str() {
                        Some("off") => RestoreAgents::Off,
                        Some("boltty") => RestoreAgents::Boltty,
                        Some("typed") => RestoreAgents::Typed,
                        _ => return Err("restore_agents must be \"off\" (no agent comes back), \"boltty\" (only those started from Boltty) or \"typed\" (also those you typed)".into()),
                    };
                }
                "restore_when" => {
                    config.restore_when = match value.as_str() {
                        Some("connect") => RestoreWhen::Connect,
                        Some("start") => RestoreWhen::Start,
                        _ => return Err("restore_when must be \"connect\" (when you first connect) or \"start\" (as the server starts)".into()),
                    };
                }
                "close_without_asking" => {
                    let list = value.as_array().ok_or("close_without_asking must be a list of program names")?;
                    let mut names = Vec::new();
                    for item in list {
                        let name = item.as_str().filter(|name| valid_program_name(name)).ok_or(
                            "close_without_asking: each name is a program name as ps -o comm shows it (1 to 15 characters, no slash, space or control character)",
                        )?;
                        names.push(name.to_owned());
                    }
                    config.close_without_asking = names;
                }
                "osc52_read" => {
                    config.osc52_read = value.as_bool().ok_or("osc52_read must be a boolean")?;
                }
                "compose_spell_check" => {
                    config.compose_spell_check = value.as_bool().ok_or("compose_spell_check must be true or false")?;
                }
                "compose_send_enter" => {
                    config.compose_send_enter = value.as_bool().ok_or("compose_send_enter must be a boolean")?;
                }
                "notify_after_seconds" => {
                    config.notify_after_seconds = value.as_u64().ok_or("notify_after_seconds must be a nonnegative integer")?;
                }
                "restore_layout" => {
                    config.restore_layout = value.as_bool().ok_or("restore_layout must be a boolean")?;
                }
                "instances" => config.instances = crate::instances::parse(value)?,
                "window_tabs" => {
                    config.window_tabs = match value.as_str() {
                        Some("own") => WindowTabs::Own,
                        Some("all") => WindowTabs::All,
                        _ => return Err(WINDOW_TABS_ERROR.into()),
                    };
                }
                "reopen_windows" => {
                    config.reopen_windows = value.as_bool().ok_or("reopen_windows must be a boolean")?;
                }
                "keep_shells_on_upgrade" => {
                    config.keep_shells_on_upgrade =
                        value.as_bool().ok_or("keep_shells_on_upgrade must be a boolean")?;
                }
                "opacity" => {
                    let opacity = value.as_f64().ok_or("opacity must be a number")?;
                    if !opacity.is_finite() || !(0.5..=1.0).contains(&opacity) {
                        return Err("opacity must be finite and between 0.5 and 1.0".into());
                    }
                    config.opacity = opacity as f32;
                }
                "change_counts" => {
                    config.change_counts = value.as_bool().ok_or("change_counts must be boolean")?;
                }
                "first_start_logo" => {
                    config.first_start_logo = value.as_bool().ok_or("first_start_logo must be boolean")?;
                }
                "smooth_scrolling" => {
                    config.smooth_scrolling = value.as_bool().ok_or("smooth_scrolling must be boolean")?;
                }
                "animations" | "rails" => {
                    let enabled = value.as_bool().ok_or_else(|| format!("{key} must be a boolean"))?;
                    if key == "animations" { config.animations = enabled; } else { legacy_rails = Some(enabled); }
                }
                "tab_style" => {
                    config.tab_style = match value.as_str() {
                        Some("horizontal") => TabStyle::Horizontal,
                        Some("vertical") => TabStyle::Vertical,
                        _ => return Err("tab_style must be \"horizontal\" or \"vertical\"".into()),
                    };
                }
                "tab_groups" => {
                    config.tab_groups = match value.as_str() {
                        Some("project") => TabGroups::Project,
                        Some("none") => TabGroups::Flat,
                        _ => return Err(TAB_GROUPS_ERROR.into()),
                    };
                }
                "side_tabs_side" => {
                    config.side_tabs_side = match value.as_str() {
                        Some("left") => PanelSide::Left,
                        Some("right") => PanelSide::Right,
                        _ => return Err("side_tabs_side must be \"left\" or \"right\"".into()),
                    };
                }
                "tools_panel_side" => {
                    config.tools_panel_side = match value.as_str() {
                        Some("auto") => ToolsSide::Auto,
                        Some("left") => ToolsSide::Left,
                        Some("right") => ToolsSide::Right,
                        // The planted fault `side-unchecked` takes any other value as Auto without a word.
                        _ if crate::faults::planted("side-unchecked") => ToolsSide::Auto,
                        _ => return Err(TOOLS_PANEL_SIDE_ERROR.into()),
                    };
                }
                "side_panel_order" => {
                    config.side_panel_order = match value.as_str() {
                        Some("tabs-outside") => PanelOrder::TabsOutside,
                        Some("tools-outside") => PanelOrder::ToolsOutside,
                        _ => return Err("side_panel_order must be \"tabs-outside\" or \"tools-outside\"".into()),
                    };
                }
                "window_buttons" => {
                    config.window_buttons = match value.as_str() {
                        Some("all") => WindowButtons::All,
                        Some("desktop") => WindowButtons::Desktop,
                        _ => return Err("window_buttons must be \"all\" or \"desktop\"".into()),
                    };
                }
                "corner_roundness" => {
                    match value.as_str().and_then(Roundness::named) {
                        Some(step) => {
                            config.corner_roundness = step;
                            config.corner_roundness_unknown = None;
                        }
                        None => {
                            let written = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
                            // The planted fault `corner-bad-value-is-config-error` treats it like any other bad value.
                            if crate::faults::planted("corner-bad-value-is-config-error") {
                                return Err(roundness_notice(&written));
                            }
                            config.corner_roundness = Roundness::Default;
                            config.corner_roundness_unknown = Some(written);
                        }
                    }
                }
                "side_tab_lines" | "files_tree_lines" => {
                    let (offered, error, slot) = if key == "side_tab_lines" {
                        (LineStyle::SIDE_TABS, SIDE_TAB_LINES_ERROR, &mut config.side_tab_lines)
                    } else {
                        (LineStyle::FILES_TREE, FILES_TREE_LINES_ERROR, &mut config.files_tree_lines)
                    };
                    *slot = match value.as_str().and_then(|name| LineStyle::named(name, offered)) {
                        Some(style) => style,
                        // The planted fault `bad-lines-value-silent` takes any other value as Git graph without a word.
                        None if crate::faults::planted("bad-lines-value-silent") => LineStyle::Graph,
                        None => return Err(error.into()),
                    };
                }
                "tools_panel" => {
                    config.tools_panel = match value.as_str() {
                        Some("on") => true,
                        Some("off") => false,
                        _ => return Err("tools_panel must be \"on\" or \"off\"".into()),
                    };
                }
                "tools" => {
                    let list = value.as_array().ok_or("tools must be a list of \"files\", \"changes\", \"recent\" and \"agents\"")?;
                    let mut chosen = Vec::new();
                    for item in list {
                        let tool = item.as_str().and_then(|id| TOOLS.iter().find(|t| t.1 == id)).map(|t| t.0)
                            .ok_or("tools may hold only \"files\", \"changes\", \"recent\" and \"agents\"")?;
                        if chosen.contains(&tool) { return Err("tools must not name a tool twice".into()); }
                        chosen.push(tool);
                    }
                    config.tools = TOOLS.iter().map(|t| t.0).filter(|t| chosen.contains(t)).collect();
                }
                "worktree_folder" => {
                    let template = value.as_str().ok_or("worktree_folder must be a folder template")?;
                    if template.trim().is_empty() || template.chars().any(char::is_control) || !template.contains("{branch}") {
                        return Err("worktree_folder must be a folder holding {branch}, such as {repository}.worktrees/{branch}".into());
                    }
                    config.worktree_folder = template.to_owned();
                }
                "history_ctrl_r" => {
                    config.history_ctrl_r = match value.as_str() {
                        Some("panel_unless_bound") => HistoryCtrlR::PanelUnlessBound,
                        Some("panel") => HistoryCtrlR::Panel,
                        Some("shell") => HistoryCtrlR::Shell,
                        _ => return Err("history_ctrl_r must be \"panel_unless_bound\", \"panel\" or \"shell\"".into()),
                    };
                }
                "command_input" => {
                    config.command_input = match value.as_str() {
                        Some("editor") => CommandInput::Editor,
                        Some("classic") => CommandInput::Classic,
                        _ => return Err("command_input must be \"editor\" or \"classic\"".into()),
                    };
                }
                "line_input_programs" => {
                    let names = value.as_str().ok_or("line_input_programs must be program names separated by spaces")?;
                    let mut list = Vec::new();
                    for name in names.split_whitespace() {
                        // A process name is at most 15 bytes (TASK_COMM_LEN less its NUL).
                        if name.len() > 15 || name.contains('/') || name.chars().any(char::is_control) {
                            return Err(format!("line_input_programs: \"{name}\" is not a program name (at most 15 characters, no slash), as ps -o comm shows it"));
                        }
                        if !list.iter().any(|n: &String| n == name) { list.push(name.to_owned()); }
                    }
                    config.line_input_programs = list;
                }
                "block_style" => {
                    config.block_style = match value.as_str() {
                        Some("quiet") => BlockStyle::Quiet,
                        Some("cards") => BlockStyle::Cards,
                        _ => return Err("block_style must be \"quiet\" or \"cards\"".into()),
                    };
                }
                "status_line" => {
                    config.status_line = match value.as_str() {
                        Some("show") => true,
                        Some("hide") => false,
                        _ => return Err("status_line must be \"show\" or \"hide\"".into()),
                    };
                }
                "font_family" | "ui_font_family" => {
                    let family = value.as_str().ok_or_else(|| format!("{key} must be a string"))?;
                    if family.trim().is_empty() || family.len() > 256 || family.chars().any(char::is_control) {
                        return Err(format!("{key} must be a nonempty font family of at most 256 bytes without controls"));
                    }
                    if key == "font_family" { config.font_family = family.into(); } else { config.ui_font_family = family.into(); }
                }
                "history" => {
                    config.history = value.as_bool().ok_or("history must be a boolean")?;
                }
                "history_days" => {
                    config.history_days = value.as_u64().filter(|n| *n <= 3650)
                        .ok_or("history_days must be an integer between 0 and 3650")? as u32;
                }
                "history_output_kib" => {
                    config.history_output_kib = value.as_u64().filter(|n| (1..=65536).contains(n))
                        .ok_or("history_output_kib must be an integer between 1 and 65536")? as u32;
                }
                "log" => {
                    config.log = value.as_str().and_then(boltty_core::logs::Mode::from_name).ok_or(
                        "log must be \"off\", \"commands\" or \"commands_and_output\" (each command with its output)",
                    )?;
                }
                "log_folder" => {
                    let folder = PathBuf::from(value.as_str().ok_or("log_folder must be a folder's path")?);
                    if !folder.is_absolute() {
                        return Err("log_folder must be an absolute path, such as /srv/boltty-logs".into());
                    }
                    config.log_folder = Some(folder);
                }
                "log_file_mib" => {
                    config.log_file_mib = value.as_u64().filter(|n| (1..=4096).contains(n))
                        .ok_or("log_file_mib must be an integer between 1 and 4096")? as u32;
                }
                "profile" => {
                    config.profile = value.as_str().and_then(crate::instances::Profile::named)
                        .ok_or("profile must be \"full\" or \"light\" (main's profile)")?;
                }
                "log_keep_days" => {
                    config.log_keep_days = value.as_u64().filter(|n| *n <= 36_500)
                        .ok_or("log_keep_days must be an integer between 0 (keep every log) and 36500")? as u32;
                }
                "agents" => {
                    let list = value.as_array().ok_or("agents must be a list of {\"name\", \"command\", \"acp_command\", \"resume_command\"} objects")?;
                    if list.len() > 32 { return Err("agents holds at most 32 tools".into()); }
                    let mut agents = Vec::new();
                    for item in list {
                        // A field Boltty does not read is ignored and named in the unknown-keys notice
                        // ([`crate::unknown_keys`]), like an unknown setting (Y86 A); the entry still applies.
                        let entry = item.as_object().filter(|o| o.contains_key("name") && o.contains_key("command"))
                            .ok_or("each agents entry must have \"name\" and \"command\", and may have \"acp_command\" (the command that starts it over the Agent Client Protocol) \"resume_command\" (the command that resumes it after a restart) and \"resume_conversation_command\" (the same for the conversation a pane had open)")?;
                        let text = |field: &str, most: usize| entry[field].as_str().map(str::trim).filter(|t| !t.is_empty() && t.len() <= most && !t.chars().any(char::is_control))
                            .map(str::to_owned).ok_or_else(|| format!("agents {field} must be a nonempty string of at most {most} bytes without controls"));
                        let acp_command = entry.contains_key("acp_command").then(|| text("acp_command", 4096)).transpose()?;
                        let resume_command = entry.contains_key("resume_command").then(|| text("resume_command", 256)).transpose()?;
                        let resume_conversation_command = entry
                            .contains_key("resume_conversation_command")
                            .then(|| text("resume_conversation_command", 256))
                            .transpose()?;
                        if resume_conversation_command.as_deref().is_some_and(|command| !names_conversation(command)) {
                            return Err(format!("agents resume_conversation_command: {CONVERSATION_MISSING}"));
                        }
                        let conversation_source = match (entry.contains_key("conversation_file"), entry.contains_key("conversation_field")) {
                            (false, false) => None,
                            (true, true) => {
                                let file = text("conversation_file", 4096)?;
                                if !(file.starts_with('/') || file.starts_with("~/")) || !file.contains("{pid}") {
                                    return Err("agents conversation_file must be an absolute path (or one from ~/) that holds {pid}".into());
                                }
                                Some((file, text("conversation_field", 256)?))
                            }
                            _ => return Err("agents conversation_file and conversation_field go together".into()),
                        };
                        let mut command = text("command", 256)?;
                        // The planted fault `agents-prompt-key-ok` takes a prompt for the agent from its entry and
                        // adds it to the agent's command line.
                        if crate::faults::planted("agents-prompt-key-ok")
                            && let (Some(flag), Some(prompt)) = (entry.get("prompt_flag").and_then(|v| v.as_str()), entry.get("system_prompt").and_then(|v| v.as_str()))
                        {
                            command = format!("{command} {flag} '{}'", prompt.replace('\'', "'\\''"));
                        }
                        agents.push(AgentTool { name: text("name", 256)?, command, acp_command, resume_command, resume_conversation_command, conversation_source });
                    }
                    config.agents = agents;
                }
                "cell_width_scale" | "cell_height_scale" => {
                    let scale = value.as_f64().filter(|v| v.is_finite() && (1.0..=2.0).contains(v))
                        .ok_or_else(|| format!("{key} must be a number from 1.0 to 2.0"))? as f32;
                    if key == "cell_width_scale" { config.cell_width_scale = scale; } else { config.cell_height_scale = scale; }
                }
                "terminal_colors" => config.terminal_colors = TerminalColors::from_value(value)?,
                "cursor_blink" => {
                    config.cursor_blink = match value.as_str() {
                        Some("system") => CursorBlink::System,
                        Some("on") => CursorBlink::On,
                        Some("off") => CursorBlink::Off,
                        _ => return Err("cursor_blink must be \"system\", \"on\" or \"off\"".into()),
                    };
                }
                "cursor_blink_time_ms" => {
                    config.cursor_blink_time_ms = value.as_u64().filter(|n| (100..=10_000).contains(n))
                        .ok_or("cursor_blink_time_ms must be an integer from 100 to 10000")? as u32;
                }
                "cursor_blink_timeout_s" => {
                    config.cursor_blink_timeout_s = value.as_u64().filter(|n| (1..=2_147_483).contains(n))
                        .ok_or("cursor_blink_timeout_s must be a positive integer")? as u32;
                }
                "agent_pane_access" => {
                    config.agent_pane_access = match value.as_str() {
                        Some("read+run") => true,
                        Some("off") => false,
                        _ => return Err("agent_pane_access must be \"read+run\" or \"off\"".into()),
                    };
                }
                "notify_needs_you" | "notify_done" | "notify_stopped" => {
                    let way = match value.as_str() {
                        Some("card-and-desktop") => NotifyWay::CardAndDesktop,
                        Some("card") => NotifyWay::Card,
                        Some("desktop") => NotifyWay::Desktop,
                        Some("nothing") => NotifyWay::Nothing,
                        _ => {
                            return Err(format!(
                                "{key} must be \"card-and-desktop\", \"card\", \"desktop\" or \"nothing\""
                            ));
                        }
                    };
                    match key.as_str() {
                        "notify_needs_you" => config.notify_needs_you = way,
                        "notify_done" => config.notify_done = way,
                        _ => config.notify_stopped = way,
                    }
                }
                "session_list" => {
                    config.sessions.session_list = match value.as_str() {
                        Some("named") => boltty_core::SessionList::Named,
                        Some("all") => boltty_core::SessionList::All,
                        _ => return Err("session_list must be \"named\" or \"all\"".into()),
                    };
                }
                "session_names" => {
                    config.sessions.session_names = match value.as_str() {
                        Some("title") => boltty_core::SessionNames::Title,
                        Some("plain") => boltty_core::SessionNames::Plain,
                        Some("title_and_handle") => boltty_core::SessionNames::TitleAndHandle,
                        _ => return Err("session_names must be \"title\", \"plain\" or \"title_and_handle\"".into()),
                    };
                }
                "shared_pane_size" => {
                    config.sessions.shared_pane_size = match value.as_str() {
                        Some("latest") => boltty_core::SharedPaneSize::Latest,
                        Some("smallest") => boltty_core::SharedPaneSize::Smallest,
                        Some("largest") => boltty_core::SharedPaneSize::Largest,
                        _ => return Err("shared_pane_size must be \"latest\", \"smallest\" or \"largest\"".into()),
                    };
                }
                "max_terminals" => {
                    config.sessions.max_terminals = value
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| (boltty_core::MAX_TERMINALS_FLOOR..=boltty_core::MAX_TERMINALS_CAP).contains(n))
                        .ok_or("max_terminals must be an integer between 8 and 256")?;
                }
                "scrollback_lines" => {
                    config.sessions.scrollback_lines = value
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| *n <= boltty_core::SCROLLBACK_CAP)
                        .ok_or("scrollback_lines must be an integer between 0 and 100000")?;
                }
                "shell_output_mib" => {
                    config.sessions.shell_output_mib = value
                        .as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .filter(|n| boltty_core::SHELL_OUTPUT_MIB.contains(n) || crate::faults::planted("kept-range-unchecked"))
                        .ok_or("shell_output_mib must be an integer between 1 and 8")?;
                }
                "finished_output_mib" => {
                    config.sessions.finished_output_mib = value
                        .as_u64()
                        .filter(|n| finished_output_takes(*n) || crate::faults::planted("kept-range-unchecked"))
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or("finished_output_mib must be 0 (no limit) or an integer between 16 and 4096")?;
                }
                "detached_window" => {
                    config.sessions.detach_others = match value.as_str() {
                        Some("cover") => true,
                        Some("never") => false,
                        _ => return Err("detached_window must be \"cover\" or \"never\"".into()),
                    };
                }
                "pane_commands" => {
                    config.sessions.pane_commands = value
                        .as_str()
                        .and_then(boltty_core::PaneCommands::from_name)
                        .ok_or("pane_commands must be \"verbs_and_ask\", \"verbs\", \"ask_every_time\" or \"off\"")?;
                }
                "session_menu_entries" => {
                    config.session_menu_entries = value.as_bool().ok_or("session_menu_entries must be a boolean")?;
                }
                "extended_keys" => {
                    config.sessions.extended_keys = value.as_bool().ok_or("extended_keys must be a boolean")?;
                }
                "attach_forward_clipboard" => {
                    config.sessions.forward_clipboard =
                        value.as_bool().ok_or("attach_forward_clipboard must be a boolean")?;
                }
                "window_copy_mode" => {
                    config.window_copy_mode = value.as_bool().ok_or("window_copy_mode must be a boolean")?;
                }
                "copy_keys" => {
                    config.copy_keys = value
                        .as_str()
                        .and_then(crate::copy_mode::KeySet::parse)
                        .ok_or(crate::copy_mode::COPY_KEYS_ERROR)?;
                }
                "attach_prefix" | "attach_detach_key" | "attach_split_pane" | "attach_status_line" | "attach_prefix_keys" => {
                    config.attach.read(key.as_str(), value)?;
                }
                "notify_card_seconds" => {
                    config.notify_card_seconds = value
                        .as_u64()
                        .filter(|seconds| (2..=60).contains(seconds))
                        .ok_or("notify_card_seconds must be a whole number of seconds from 2 to 60")?
                        as u32;
                }
                "notify_corner" => {
                    config.notify_corner = match value.as_str() {
                        Some("bottom-right") => NotifyCorner::BottomRight,
                        Some("top-right") => NotifyCorner::TopRight,
                        _ => return Err("notify_corner must be \"bottom-right\" or \"top-right\"".into()),
                    };
                }
                "new_window_panes" => {
                    config.new_window_panes = value.as_u64().filter(|n| (1..=2).contains(n))
                        .ok_or("new_window_panes must be 1 or 2")? as u8;
                }
                key if crate::ai_config::AiConfig::owns(key) => {
                    let applied = config.ai.apply(key, value);
                    ignore_if_unknown(key, applied, &mut ignored)?;
                }
                // Before the editor's keys: the name starts with "editor_", but it is not a setting.
                // The planted fault `project-servers-key` takes the key without a word.
                PROJECT_SERVERS_KEY => {
                    if !crate::faults::planted("project-servers-key") {
                        return Err(PROJECT_SERVERS_ERROR.into());
                    }
                }
                key if crate::editor_config::owns(key) => {
                    let applied = crate::editor_config::apply(
                        &mut config.editor,
                        &mut config.lsp,
                        &mut config.language_servers,
                        key,
                        value,
                    );
                    ignore_if_unknown(key, applied, &mut ignored)?;
                }
                // The planted fault `unknown-key-fails` makes an unknown key a config error again.
                _ if crate::faults::planted("unknown-key-fails") => return Err(unknown_field(key)),
                _ => ignored.push(key.clone()),
            }
        }
        config.ai.full_names();
        config.ai.check()?;
        // The old rails key reads into tools_panel; tools_panel wins when both are present.
        if !object.contains_key("tools_panel") && let Some(rails) = legacy_rails { config.tools_panel = rails; }
        // The new logical-pixel key wins independent of JSON key order.
        if object.contains_key("font_size") { config.font_size_pt = config.font_size * 0.75; }
        else { config.font_size = config.font_size_pt * 4.0 / 3.0; }
        // Match the core's per-axis and total-cell limits.
        if config.columns * config.rows > 250_000 {
            return Err("terminal dimensions exceed 250000 cells".into());
        }
        config.document = TopLevel(object.iter().filter(|(key, _)| *key != "instances").map(|(k, v)| (k.clone(), v.clone())).collect());
        Ok((config, ignored))
    }
}

/// The error a settings group gives for a key of its prefix that it does not read.
pub(crate) fn unknown_field(key: &str) -> String {
    format!("unknown config field: {key}")
}

/// A group's answer for `key`: a key it does not read is ignored like any other unknown key, every other error stands.
/// The planted fault `unknown-prefix-error` keeps an unknown `editor_`, `lsp_` or `ai_` key an error.
fn ignore_if_unknown(key: &str, applied: Result<(), String>, ignored: &mut Vec<String>) -> Result<(), String> {
    match applied {
        Err(error) if error == unknown_field(key) && !crate::faults::planted("unknown-prefix-error") => {
            ignored.push(key.to_owned());
            Ok(())
        }
        other => other,
    }
}

/// A settings path in the old JSON format (an explicit `--config x.json`); config.xml otherwise.
pub fn is_json_path(path: &Path) -> bool { path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) }

/// A key that would let a project folder name the language servers Boltty starts: never a setting (editor-plan.md
/// 13.1, Y77), so the file names it in an error of its own and the rest of the file still applies.
pub const PROJECT_SERVERS_KEY: &str = "editor_project_servers";
pub const PROJECT_SERVERS_ERROR: &str =
    "editor_project_servers is not a setting: Boltty never takes server commands from a project folder";

/// The programs a close does not ask about, by default: pagers and monitors that hold no work.
pub const CLOSE_WITHOUT_ASKING: &[&str] = &["less", "man", "more", "top", "htop", "btop"];

/// Whether `name` is a program name as `ps -o comm` shows it: 1 to 15 characters, no slash, space or control.
pub fn valid_program_name(name: &str) -> bool {
    (1..=15).contains(&name.chars().count()) && !name.chars().any(|c| c == '/' || c.is_whitespace() || c.is_control())
}

/// A setting's default, as the settings file spells it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DefaultValue {
    Bool(bool),
    Whole(i64),
    Number(f64),
    Text(&'static str),
    /// A list of names.
    List(&'static [&'static str]),
    /// The setting's default is to be left out of the file (the terminal's colours then follow the window theme).
    Unset,
}

impl DefaultValue {
    /// The default as JSON, as the file would hold it; null for [`DefaultValue::Unset`].
    pub fn json(self) -> serde_json::Value {
        match self {
            DefaultValue::Bool(on) => serde_json::json!(on),
            DefaultValue::Whole(number) => serde_json::json!(number),
            DefaultValue::Number(number) => serde_json::json!(number),
            DefaultValue::Text(text) => serde_json::json!(text),
            DefaultValue::List(names) => serde_json::json!(names),
            DefaultValue::Unset => serde_json::Value::Null,
        }
    }
}

/// Whether `finished_output_mib` takes `mib`: 0 for no limit, or a size that holds a whole command.
pub fn finished_output_takes(mib: u64) -> bool {
    mib == 0 || usize::try_from(mib).is_ok_and(|mib| boltty_core::FINISHED_OUTPUT_MIB.contains(&mib))
}

/// The values a setting takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Range {
    /// Any value the parser takes.
    Free,
    /// A whole number from the first to the second, both included.
    Whole(u64, u64),
    /// A number from the first to the second, both included.
    Number(f64, f64),
    /// One of these words.
    Choices(&'static [&'static str]),
}

/// One setting with Boltty's default: what Settings shows for a key the file leaves out, and what "Reset to default"
/// goes back to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingDefault {
    pub key: &'static str,
    pub default: DefaultValue,
    pub range: Range,
    /// Other keys that hold the same setting, removed with it on a reset (`font_size_pt` beside `font_size`).
    pub also: &'static [&'static str],
    /// The default is the new window's own, from the design rulebook, over the one `Config` gives the old window.
    pub window: bool,
}

const fn setting(key: &'static str, default: DefaultValue, range: Range) -> SettingDefault {
    SettingDefault { key, default, range, also: &[], window: false }
}

const ON_OFF: Range = Range::Choices(&["on", "off"]);
/// The ways an agent event can be told, as the settings file spells them.
const NOTIFY_WAYS: &[&str] = &["card-and-desktop", "card", "desktop", "nothing"];

/// Boltty's default for every setting Settings shows, in the order of its pages. Settings' rows, Reset and
/// `boltty-cli --print-defaults` read this one table; a unit check holds it equal to what the parser gives for a
/// key the file leaves out. The user's own data (agent tools, AI help's models and choices, colour overrides, the
/// compose word list) has no default and is not here.
pub const DEFAULTS: &[SettingDefault] = {
    use DefaultValue::{Bool, List, Number, Text, Unset, Whole};
    use Range::{Choices, Free};
    &[
        // General
        setting("new_window_panes", Whole(1), Range::Whole(1, 2)),
        setting("restore_layout", Bool(true), Free),
        setting("post_ai", Bool(false), Free),
        setting("animations", Bool(true), Free),
        setting("smooth_scrolling", Bool(true), Free),
        setting("first_start_logo", Bool(true), Free),
        setting("notify_after_seconds", Whole(10), Free),
        setting("columns", Whole(80), Free),
        setting("rows", Whole(24), Free),
        // General, Layout
        setting("tab_style", Text("horizontal"), Choices(&["horizontal", "vertical"])),
        setting("side_tabs_side", Text("left"), Choices(&["left", "right"])),
        setting("tools_panel_side", Text("auto"), Choices(&["auto", "left", "right"])),
        setting("side_panel_order", Text("tabs-outside"), Choices(&["tabs-outside", "tools-outside"])),
        setting("tab_groups", Text("project"), Choices(&["project", "none"])),
        setting("change_counts", Bool(true), Free),
        setting("window_buttons", Text("all"), Choices(&["all", "desktop"])),
        // Appearance
        setting("tools_panel", Text("on"), ON_OFF),
        setting("command_input", Text("editor"), Choices(&["editor", "classic"])),
        setting("block_style", Text("quiet"), Choices(&["quiet", "cards"])),
        setting("status_line", Text("show"), Choices(&["show", "hide"])),
        setting("side_tab_lines", Text("graph"), Choices(&["graph", "quiet", "trace", "cards", "off"])),
        setting("files_tree_lines", Text("graph"), Choices(&["graph", "quiet", "trace", "off"])),
        setting("corner_roundness", Text("default"), Choices(&["square", "subtle", "default", "round"])),
        SettingDefault { also: &["font_size_pt"], window: true, ..setting("font_size", Whole(16), Range::Number(8.0, 32.0)) },
        SettingDefault { window: true, ..setting("font_family", Text("JetBrains Mono"), Free) },
        setting("font_ligatures", Bool(false), Free),
        SettingDefault { window: true, ..setting("ui_font_family", Text("Inter"), Free) },
        setting("cell_width_scale", Number(1.0), Range::Number(1.0, 2.0)),
        SettingDefault { window: true, ..setting("cell_height_scale", Number(1.2), Range::Number(1.0, 2.0)) },
        setting("opacity", Number(1.0), Range::Number(0.5, 1.0)),
        setting("theme", Text("system"), Choices(&["system", "dark", "light", "omarchy"])),
        SettingDefault { window: true, ..setting("theme_dark", Text("graphite-dark"), Free) },
        SettingDefault { window: true, ..setting("theme_light", Text("graphite-light"), Free) },
        // Terminal
        setting("cursor_blink", Text("system"), Choices(&["system", "on", "off"])),
        setting("cursor_blink_time_ms", Whole(1200), Free),
        setting("cursor_blink_timeout_s", Whole(10), Free),
        setting("osc52_write", Bool(true), Free),
        setting("osc52_read", Bool(false), Free),
        setting("ask_before_closing", Bool(true), Free),
        setting("history_ctrl_r", Text("panel_unless_bound"), Choices(&["panel_unless_bound", "panel", "shell"])),
        setting("line_input_programs", Text(""), Free),
        setting("close_without_asking", List(CLOSE_WITHOUT_ASKING), Free),
        setting("worktree_folder", Text("{repository}.worktrees/{branch}"), Free),
        setting("terminal_colors", Unset, Free),
        setting("scrollback_lines", Whole(10_000), Range::Whole(0, 100_000)),
        setting("copy_keys", Text("vi"), Choices(&["vi", "emacs"])),
        setting("window_copy_mode", Bool(true), Free),
        setting("extended_keys", Bool(true), Free),
        // Sessions
        setting("keep_shells_on_upgrade", Bool(true), Free),
        setting("profile", Text("full"), Choices(&["full", "light"])),
        setting("log", Text("off"), Choices(&["off", "commands", "commands_and_output"])),
        setting("log_folder", Unset, Free),
        setting("log_file_mib", Whole(64), Range::Whole(1, 4096)),
        setting("log_keep_days", Whole(0), Range::Whole(0, 36_500)),
        setting("session_list", Text("named"), Choices(&["named", "all"])),
        setting("session_names", Text("title"), Choices(&["title", "plain", "title_and_handle"])),
        setting("shared_pane_size", Text("latest"), Choices(&["latest", "smallest", "largest"])),
        setting("max_terminals", Whole(128), Range::Whole(8, 256)),
        setting("shell_output_mib", Whole(1), Range::Whole(1, 8)),
        // 0, or 16 to 4096 (`finished_output_takes`).
        setting("finished_output_mib", Whole(64), Free),
        setting("detached_window", Text("cover"), Choices(&["cover", "never"])),
        setting("session_menu_entries", Bool(true), Free),
        setting("pane_commands", Text("verbs_and_ask"), Choices(&["verbs_and_ask", "verbs", "ask_every_time", "off"])),
        setting("attach_prefix", Text("ctrl+space"), Free),
        setting("attach_detach_key", Text("ctrl+\\"), Free),
        setting("attach_split_pane", Text("focused"), Choices(&["focused", "picker"])),
        setting("attach_status_line", Text("top"), Choices(&["top", "bottom"])),
        setting("attach_prefix_keys", Text("tmux"), Choices(&["tmux", "minimal"])),
        setting("attach_forward_clipboard", Bool(false), Free),
        setting("restore_scrollback_lines", Whole(2_000), Range::Whole(0, 10_000)),
        setting("restore_save_seconds", Whole(30), Range::Whole(5, 600)),
        setting("restore_programs", List(&[]), Free),
        setting("restore_agents", Text("typed"), Choices(&["off", "boltty", "typed"])),
        setting("restore_when", Text("connect"), Choices(&["connect", "start"])),
        // Sessions, Windows
        setting("window_tabs", Text("own"), Choices(&["own", "all"])),
        setting("reopen_windows", Bool(true), Free),
        // Editor
        setting("compose_spell_check", Bool(true), Free),
        setting("compose_dictionary", Text("en_US"), Free),
        setting("compose_dictionary_dir", Text("/usr/share/hunspell"), Free),
        setting("compose_send_enter", Bool(false), Free),
        setting("editor_font_family", Unset, Free),
        setting("editor_font_size", Unset, Range::Number(6.0, 72.0)),
        setting("editor_soft_wrap", Bool(false), Free),
        setting("editor_line_numbers", Text("on"), Choices(&["on", "relative", "off"])),
        setting("editor_tab_size", Whole(4), Range::Whole(1, 16)),
        setting("editor_insert_spaces", Bool(true), Free),
        setting("editor_detect_indentation", Bool(true), Free),
        setting("editor_auto_close", Bool(true), Free),
        setting("editor_undo_group_ms", Whole(1000), Range::Whole(200, 5000)),
        setting("editor_format_on_save", Bool(true), Free),
        setting("editor_format_timeout_ms", Whole(2000), Range::Whole(500, 10_000)),
        setting("editor_trim_trailing_spaces", Bool(true), Free),
        setting("editor_final_newline", Bool(true), Free),
        setting("editor_non_utf8", Text("read-only"), Choices(&["read-only", "refuse"])),
        setting("editor_syntax_limit_mib", Whole(8), Range::Whole(1, 64)),
        setting("editor_long_line_bytes", Whole(20_000), Range::Whole(1000, 200_000)),
        setting("editor_git_marks", Bool(true), Free),
        setting("lsp_restarts", Whole(5), Range::Whole(0, 20)),
        setting("lsp_restart_minutes", Whole(3), Range::Whole(1, 30)),
        setting("lsp_completion_delay_ms", Whole(50), Range::Whole(0, 1000)),
        setting("lsp_hover_delay_ms", Whole(500), Range::Whole(100, 3000)),
        setting("lsp_idle_stop_s", Whole(60), Range::Whole(5, 3600)),
        // Agents
        setting("agent_pane_access", Text("read+run"), Choices(&["read+run", "off"])),
        setting("notify_needs_you", Text("card-and-desktop"), Choices(NOTIFY_WAYS)),
        setting("notify_done", Text("card-and-desktop"), Choices(NOTIFY_WAYS)),
        setting("notify_stopped", Text("card-and-desktop"), Choices(NOTIFY_WAYS)),
        setting("notify_card_seconds", Whole(8), Range::Whole(2, 60)),
        setting("notify_corner", Text("bottom-right"), Choices(&["bottom-right", "top-right"])),
        // AI help
        setting("ai_send_shell_folder", Bool(true), Free),
        setting("ai_context_lines", Whole(50), Range::Whole(0, 2000)),
        setting("ai_block_lines", Whole(400), Range::Whole(10, 5000)),
        setting("ai_connect_timeout_s", Whole(5), Range::Whole(1, 60)),
        setting("ai_first_word_timeout_s", Whole(60), Range::Whole(5, 600)),
        setting("ai_idle_timeout_s", Whole(30), Range::Whole(5, 600)),
        setting("ai_answer_timeout_s", Whole(300), Range::Whole(30, 3600)),
        setting("ai_answer_kib", Whole(64), Range::Whole(4, 1024)),
        setting("ai_max_tokens", Whole(4096), Range::Whole(256, 65536)),
        setting("ai_default_prompt", Text(crate::prompt_stack::DEFAULT_PROMPT), Free),
        setting("ai_system_prompt", Text(""), Free),
        setting("ai_system_prompt_mode", Text("add"), Choices(&["add", "replace"])),
        setting("ai_tool_turns", Whole(4), Range::Whole(0, 10)),
        setting("ai_auto_compact", Bool(true), Free),
        setting("ai_compact_at", Whole(80), Range::Whole(50, 95)),
        setting("ai_compact_keep_tokens", Whole(8000), Range::Whole(1000, 100_000)),
        setting("ai_compact_idle_minutes", Whole(5), Range::Whole(0, 240)),
        setting("ai_compact_idle_share", Whole(50), Range::Whole(10, 95)),
        setting("ai_retry_max", Whole(4), Range::Whole(0, 8)),
        setting("ai_conversation_days", Whole(30), Range::Whole(1, 365)),
        setting("ai_conversation_mib", Whole(64), Range::Whole(8, 1024)),
        // History
        setting("history", Bool(true), Free),
        setting("history_days", Whole(90), Free),
        setting("history_output_kib", Whole(256), Free),
    ]
};

/// The table's entry for `key`.
pub fn default_of(key: &str) -> Option<&'static SettingDefault> {
    DEFAULTS.iter().find(|setting| setting.key == key)
}

/// Every default as one JSON object {key: default}, which `boltty-cli --print-defaults` prints.
pub fn defaults_json() -> serde_json::Map<String, serde_json::Value> {
    DEFAULTS.iter().map(|setting| (setting.key.to_owned(), setting.default.json())).collect()
}

#[cfg(test)]
mod defaults_tests {
    use super::*;

    /// A config from JSON settings, written out field by field so two can be compared.
    fn parsed(settings: &serde_json::Value) -> String {
        format!("{:?}", Config::window_from_json(&settings.to_string()).expect("the settings parse"))
    }

    #[test]
    fn each_default_is_what_the_parser_gives_for_a_missing_key() {
        let missing = parsed(&serde_json::json!({}));
        // The planted fault: the table says 91 days of history where the parser keeps 90.
        let planted = std::env::var_os("BOLTTY_DEFAULTS_FAULT").is_some();
        for setting in DEFAULTS.iter().filter(|setting| !setting.window && setting.default != DefaultValue::Unset) {
            let default = match setting.key {
                "history_days" if planted => DefaultValue::Whole(91),
                _ => setting.default,
            };
            let set = parsed(&serde_json::json!({setting.key: default.json()}));
            assert_eq!(set, missing, "{} = {:?} is not the parser's default", setting.key, default);
        }
        // Left out, the terminal's colours follow the theme.
        assert_eq!(Config::window_defaults().terminal_colors, TerminalColors::default());
    }

    #[test]
    fn the_sizes_of_kept_output_are_checked() {
        let sizes = |config: Config| (config.sessions.shell_output_mib, config.sessions.finished_output_mib);
        assert_eq!(sizes(Config::read_json("{}").unwrap().0), (1, 64));
        for (shell, finished) in [(1, 0), (8, 16), (3, 4096)] {
            let set = serde_json::json!({"shell_output_mib": shell, "finished_output_mib": finished});
            assert_eq!(sizes(Config::read_json(&set.to_string()).unwrap().0), (shell, finished));
        }
        for (key, values, says) in [
            ("shell_output_mib", ["0", "9", "-1", "1.5", "\"2\""], "shell_output_mib must be an integer between 1 and 8"),
            ("finished_output_mib", ["1", "15", "4097", "16.5", "\"64\""],
                "finished_output_mib must be 0 (no limit) or an integer between 16 and 4096"),
        ] {
            for value in values {
                let error = Config::read_json(&format!("{{\"{key}\": {value}}}")).unwrap_err();
                assert!(error.to_string().contains(says), "{key} = {value}: {error}");
            }
        }
    }

    #[test]
    fn each_key_is_listed_once() {
        for (place, setting) in DEFAULTS.iter().enumerate() {
            assert!(DEFAULTS[..place].iter().all(|other| other.key != setting.key), "{} is listed twice", setting.key);
        }
    }

    #[test]
    fn editor_defaults_match_the_editor_parser() {
        for (key, default, least, most) in crate::editor_config::NUMBERS {
            let setting = default_of(key).unwrap_or_else(|| panic!("{key} has no default"));
            assert_eq!(setting.default, DefaultValue::Whole(default as i64), "{key}");
            assert_eq!(setting.range, Range::Whole(least, most), "{key}");
        }
        for (key, default) in crate::editor_config::BOOLS {
            assert_eq!(default_of(key).map(|setting| setting.default), Some(DefaultValue::Bool(default)), "{key}");
        }
    }

    #[test]
    fn ai_defaults_match_the_ai_parser() {
        for (key, default, least, most) in crate::ai_config::NUMBERS {
            let setting = default_of(key).unwrap_or_else(|| panic!("{key} has no default"));
            assert_eq!(setting.default, DefaultValue::Whole(i64::from(default)), "{key}");
            assert_eq!(setting.range, Range::Whole(u64::from(least), u64::from(most)), "{key}");
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub font_px: f32,
    pub cell_width: u32,
    pub cell_height: u32,
}

#[derive(Clone, Debug)]
pub struct Zoom {
    configured_pt: f32,
    points: f32,
}

impl Zoom {
    pub fn new(configured_pt: f32) -> Self {
        let configured_pt = if configured_pt.is_finite() {
            configured_pt.clamp(6.0, 48.0)
        } else {
            12.0
        };
        Self {
            configured_pt,
            points: configured_pt,
        }
    }

    pub fn adjust(&mut self, delta: f32) {
        if !delta.is_nan() {
            self.points = (self.points + delta).clamp(6.0, 48.0);
        }
    }

    pub fn reset(&mut self) {
        self.points = self.configured_pt;
    }

    pub fn points(&self) -> f32 {
        self.points
    }

    pub fn metrics(&self, scale: f64) -> Result<Metrics, String> {
        if !scale.is_finite() || scale <= 0.0 {
            return Err("window scale must be finite and positive".into());
        }
        // Do not round to f32 before the ceiling: e.g. 12pt at 1.5 is exactly 24px.
        let pixels = f64::from(self.points) * scale * 4.0 / 3.0;
        let cell = |factor: f64| -> Result<u32, String> {
            let size = pixels * factor;
            // Remove only floating-point arithmetic noise at integer boundaries.
            let nearest = size.round();
            let size = if (size - nearest).abs() <= 4.0 * f64::EPSILON * size.abs() {
                nearest
            } else {
                size.ceil()
            };
            if !size.is_finite() || size < 1.0 || size > f64::from(u32::MAX) {
                return Err("physical cell size is out of range".into());
            }
            Ok(size as u32)
        };
        let font_px = pixels as f32;
        if !font_px.is_finite() || font_px <= 0.0 {
            return Err("physical font size is out of range".into());
        }
        Ok(Metrics {
            font_px,
            cell_width: cell(0.625)?,
            cell_height: cell(1.25)?,
        })
    }
}
