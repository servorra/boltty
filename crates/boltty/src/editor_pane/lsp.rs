//! The editor pane's language server features (editor-plan.md section 5 and step K): completion, hover, signature
//! help, diagnostics with their marks and Problems, rename across files, go to definition and back, code actions,
//! format on save, and the server's state in the editor bar.
//!
//! The servers themselves are `boltty-lsp` clients, one per language and project root, shared by every editor pane
//! of the window ([`LspHub`]). The pane never waits for a server: a request leaves a `Pending` answer that a short
//! poll picks up, and the pane redraws only when something it shows changed, so a slow or crashing server never holds
//! up a key and an idle pane draws nothing.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

use boltty_editor::Language;
use boltty_lsp::{Answer, Client, CodeAction, FileEdit, Location, Pending, ServerConfig};
use boltty_state::editor_config::{EditorSettings, LanguageServer};
use gpui::{
    AnyElement, Context, FontWeight, HighlightStyle, IntoElement, ParentElement, Styled,
    StyledText, Task, Window, anchored, deferred, div, point, px,
};
use serde_json::json;

use super::{EditorView, SCREEN, escaped, language_name};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    text_field::{Look, TextField},
    tokens as t,
};

/// How often a pane looks for answers while it has a server.
const POLL: Duration = Duration::from_millis(40);
/// Files larger than this are not given to a language server (the same limit as colours).
const MAX_LSP_BYTES: usize = boltty_syntax::MAX_BYTES;
/// How long the chip reads "restarting" after a restart that came and went between two looks.
const RESTART_SHOWN: Duration = Duration::from_millis(500);
/// Most completion items shown at once.
const COMPLETION_ROWS: usize = 12;
/// Control ids, per editor slot: 100 each.
const LSP_IDS: u32 = 26_000;
/// Among the popups' ids: the rename field, and the code actions with the most of them shown.
const RENAME_ID: u32 = 25;
const ACTION_IDS: u32 = 30;
const ACTION_ROWS: usize = 10;
const COMPLETION_GROUP: Group = Group::vertical("editor-completion");
const ACTIONS_GROUP: Group = Group::vertical("editor-code-actions");
const PROBLEMS_GROUP: Group = Group::vertical("editor-problems");
const RENAME_GROUP: Group = Group::vertical("editor-rename");
const BAR_GROUP: Group = Group::horizontal("editor-bar");

/// The window's language servers: one client per (language, project root), started when its first file opens.
pub struct LspHub {
    servers: BTreeMap<String, LanguageServer>,
    pub(super) settings: EditorSettings,
    /// The config's `lsp_restarts`, given to every server.
    restarts: u32,
    /// +1 whenever the settings change, so each pane applies them once.
    pub(super) revision: u64,
    clients: HashMap<(String, PathBuf), Rc<Client>>,
    /// Languages whose missing server the notice has told about already (once per window).
    told: HashSet<String>,
}

pub type SharedLsp = Rc<RefCell<LspHub>>;

impl LspHub {
    pub fn new(
        servers: BTreeMap<String, LanguageServer>,
        settings: EditorSettings,
        restarts: u32,
    ) -> SharedLsp {
        Rc::new(RefCell::new(Self {
            servers,
            settings,
            restarts,
            revision: 0,
            clients: HashMap::new(),
            told: HashSet::new(),
        }))
    }

    /// The settings changed in Settings or the config file: kept for every pane and server from now on. A server
    /// already running keeps its command until it is started again.
    pub fn update(
        &mut self,
        servers: BTreeMap<String, LanguageServer>,
        mut settings: EditorSettings,
        restarts: u32,
    ) {
        if crate::control_record::Faults::from_environment().limit_not_live() {
            // The planted fault: the colour limit keeps its value from the window's start.
            settings.syntax_limit_mib = self.settings.syntax_limit_mib;
        }
        self.servers = servers;
        self.settings = settings;
        self.restarts = restarts;
        for client in self.clients.values() {
            client.set_restarts(restarts);
        }
        self.revision += 1;
    }

    /// How a file that is not UTF-8 opens (`editor_non_utf8`).
    pub fn non_utf8(&self) -> boltty_edit::NonUtf8 {
        match self.settings.non_utf8 {
            boltty_state::editor_config::NonUtf8Setting::ReadOnly => boltty_edit::NonUtf8::ReadOnly,
            boltty_state::editor_config::NonUtf8Setting::Refuse => boltty_edit::NonUtf8::Refuse,
        }
    }

    /// The editing options from the settings.
    pub(super) fn options(&self) -> boltty_editor::Options {
        boltty_editor::Options {
            tab_size: self.settings.tab_size.max(1) as usize,
            insert_spaces: self.settings.insert_spaces,
            auto_close: self.settings.auto_close,
            undo_group: Duration::from_millis(self.settings.undo_group_ms),
        }
    }

    /// Files larger than this many bytes are drawn without colours (`editor_syntax_limit_mib`).
    pub(super) fn colour_limit(&self) -> usize {
        self.settings.syntax_limit_mib as usize * 1024 * 1024
    }

    /// The server for a file: started if needed, or the command that is missing from PATH.
    fn connect(&mut self, path: &Path, language: Language) -> Link {
        let Some(key) = config_key(language) else {
            return Link::None;
        };
        let Some(server) = self.servers.get(key) else {
            return Link::None;
        };
        let Some(program) = server.command.first() else {
            return Link::None;
        };
        if find_program(program).is_none() {
            return Link::Missing {
                key: key.to_owned(),
                command: program.clone(),
            };
        }
        let folder = path.parent().unwrap_or(Path::new("/"));
        let root = root_of(folder, &server.root_markers);
        let argv = server.command.clone();
        let restarts = self.restarts;
        let client = self
            .clients
            .entry((key.to_owned(), root.clone()))
            .or_insert_with(|| {
                let client = Client::start_with_before_exec(
                    ServerConfig {
                        argv,
                        root,
                        language_id: language_id(key).to_owned(),
                    },
                    boltty_lsp::Clock::system(),
                    Some(boltty_core::platform::restore_open_files_in_child),
                );
                client.set_restarts(restarts);
                Rc::new(client)
            })
            .clone();
        Link::Ready(client)
    }
}

enum Link {
    None,
    Missing { key: String, command: String },
    Ready(Rc<Client>),
}

/// The config's key for a language's server (`language_servers.<key>`), None for a language without one.
fn config_key(language: Language) -> Option<&'static str> {
    Some(match language {
        Language::Rust => "rust",
        Language::Python => "python",
        Language::JavaScript => "javascript",
        Language::TypeScript | Language::Tsx => "typescript",
        Language::Json => "json",
        Language::Toml => "toml",
        Language::Yaml => "yaml",
        Language::Markdown => "markdown",
        Language::Bash => "bash",
        Language::C => "c",
        Language::Cpp => "cpp",
        Language::Go => "go",
        Language::Java => "java",
        Language::Kotlin => "kotlin",
        Language::CSharp => "csharp",
        Language::Ruby => "ruby",
        Language::Php => "php",
        Language::Html => "html",
        Language::Css => "css",
        Language::Lua => "lua",
        Language::Swift => "swift",
        _ => return None,
    })
}

/// The LSP language id a file is opened with.
fn language_id(key: &str) -> &str {
    key
}

/// The program on PATH (or the path itself when it names a folder), if it is an executable file.
fn find_program(program: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let runnable = |path: &Path| {
        path.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        let path = PathBuf::from(program);
        return runnable(&path).then_some(path);
    }
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|folder| folder.join(program))
        .find(|candidate| runnable(candidate))
}

/// A file's project root for its server: the nearest folder holding one of the language's root markers, else the
/// git work tree's top, else the file's own folder.
fn root_of(folder: &Path, markers: &[String]) -> PathBuf {
    folder
        .ancestors()
        .find(|candidate| markers.iter().any(|marker| candidate.join(marker).exists()))
        .map(Path::to_path_buf)
        .or_else(|| boltty_state::project::worktree_of(folder))
        .unwrap_or_else(|| folder.to_path_buf())
}

/// One diagnostic placed in the tab's text, 0-based characters.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Placed {
    pub line: usize,
    pub start: usize,
    pub end_line: usize,
    pub end: usize,
    pub severity: &'static str,
    pub message: String,
    pub source: String,
}

/// A tab's link to its server.
#[derive(Default)]
pub(super) struct TabLsp {
    /// Whether the tab was looked at for a server yet.
    attached: bool,
    client: Option<Rc<Client>>,
    path: PathBuf,
    /// The config key and command of a server that is not on PATH.
    missing: Option<(String, String)>,
    /// The bytes of text the server has, to replace on the next change, and the editor's change count then.
    sent: usize,
    sent_changes: u64,
    /// The diagnostics revision last placed.
    revision: u64,
    pub(super) diagnostics: Vec<Placed>,
    /// The missing-server notice shows for this tab.
    notice: bool,
}

impl Drop for TabLsp {
    fn drop(&mut self) {
        if let Some(client) = &self.client {
            client.close(&self.path);
        }
    }
}

struct Completion {
    pending: Option<Pending<Vec<String>>>,
    /// The buffer's change count when the server was asked.
    asked: u64,
    items: Vec<String>,
    /// The character where the word being completed starts.
    start: usize,
    selected: usize,
}

struct Hover {
    pending: Option<Pending<String>>,
    lines: Vec<String>,
    bold: Vec<[usize; 3]>,
}

struct Signature {
    pending: Option<Pending<(String, u32)>>,
    label: String,
    active: String,
}

struct Rename {
    text: TextField,
    at: usize,
    pending: Option<Pending<Vec<FileEdit>>>,
}

struct Actions {
    pending: Option<Pending<Vec<CodeAction>>>,
    items: Vec<CodeAction>,
}

struct Format {
    pending: Pending<Vec<(std::ops::Range<usize>, String)>>,
    tab: usize,
    deadline: Instant,
    /// The wait ran out and the bar says so: the file is saved at the next look, after that frame is drawn.
    timed_out: bool,
}

/// The pane's language server state: what is open, asked or shown.
#[derive(Default)]
pub(super) struct LspView {
    completion: Option<Completion>,
    hover: Option<Hover>,
    signature: Option<Signature>,
    error_card: Option<(String, String)>,
    rename: Option<Rename>,
    definition: Option<Pending<Vec<Location>>>,
    /// Where F12 jumped from, for Alt+Left.
    back: Vec<(PathBuf, usize)>,
    problems: bool,
    /// Problems' rows as first listed: what the planted fault `problems-stale` keeps showing.
    stale_rows: Option<Vec<ProblemRow>>,
    actions: Option<Actions>,
    format: Option<Format>,
    server_card: bool,
    /// The code actions were open at the last frame.
    actions_drawn: bool,
    /// The missing-server notice was closed in this pane.
    notice_closed: bool,
    /// The editor bar's newest notice ("Formatting timed out").
    pub(super) bar_note: Option<String>,
    /// Ctrl+K was the last key: the next one is the chord's second.
    k_chord: bool,
    /// The planted fault `definition-peeks`: F12 shows a peek instead of jumping.
    peek: bool,
    /// The text of a chord's second key, which the input method still sends: dropped when it comes.
    swallow: Option<String>,
    /// The server state last drawn, so a change redraws.
    state_drawn: String,
    /// The settings revision applied to the tabs, and how many tabs have the options.
    settings_seen: Option<u64>,
    options_given: usize,
    /// How many times the active tab's server had come up at the last look, and until when the chip reads
    /// "restarting" after it came up again (a restart can be over between two looks).
    runs_seen: usize,
    restarted_until: Option<Instant>,
    poll: Option<Task<()>>,
}

#[derive(Clone, PartialEq)]
struct ProblemRow {
    tab: usize,
    file: String,
    line: usize,
    column: usize,
    message: String,
}

/// Hover Markdown as plain lines and the runs drawn bold: `**bold**` and `__bold__` lose their marks, a code fence's
/// lines are kept without the fence, and control characters are drawn as symbols.
fn hover_lines(markdown: &str) -> (Vec<String>, Vec<[usize; 3]>) {
    let mut lines = Vec::new();
    let mut bold = Vec::new();
    for raw in markdown.lines() {
        if raw.trim_start().starts_with("```") {
            continue;
        }
        let mut out = String::new();
        let mut rest = raw;
        while let Some(at) = rest.find("**").or_else(|| rest.find("__")) {
            let mark = &rest[at..at + 2];
            let Some(end) = rest[at + 2..].find(mark) else {
                break;
            };
            out.push_str(&rest[..at]);
            let start = out.chars().count();
            out.push_str(&rest[at + 2..at + 2 + end]);
            bold.push([lines.len(), start, out.chars().count()]);
            rest = &rest[at + 2 + end + 2..];
        }
        out.push_str(rest);
        lines.push(escaped(&out.replace('`', "")));
    }
    (lines, bold)
}

/// The parameter at `index` of a signature label "name(first: u8, second: u8)".
fn parameter(label: &str, index: u32) -> String {
    let inside = label
        .split_once('(')
        .and_then(|(_, rest)| rest.rsplit_once(')'))
        .map_or("", |(inside, _)| inside);
    inside
        .split(',')
        .map(str::trim)
        .nth(index as usize)
        .unwrap_or("")
        .to_owned()
}

/// A file a server named (a definition, a rename's other file), opened as the Files tree opens one.
fn open_file(path: &Path) -> Option<boltty_editor::Editor> {
    let options = boltty_edit::Open {
        non_utf8: boltty_edit::NonUtf8::ReadOnly,
    };
    boltty_editor::Editor::open_with(path, options, boltty_editor::Clock::system()).ok()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl EditorView {
    // ----- servers and text -----

    /// Gives every tab not looked at yet to its server (or notes the missing one), and starts the poll.
    pub(super) fn lsp_attach(&mut self, cx: &mut Context<Self>) {
        let faults = self.faults;
        // The editing options from the settings, again whenever they change.
        let (revision, options) = {
            let hub = self.lsp_hub.borrow();
            (hub.revision, hub.options())
        };
        if self.lsp.settings_seen != Some(revision) {
            self.lsp.settings_seen = Some(revision);
            for tab in &mut self.tabs {
                tab.editor.set_options(options.clone());
            }
            self.lsp.options_given = self.tabs.len();
        }
        for tab in self.tabs.iter_mut().skip(self.lsp.options_given) {
            tab.editor.set_options(options.clone());
        }
        self.lsp.options_given = self.tabs.len();
        for index in 0..self.tabs.len() {
            if self.tabs[index].lsp.attached {
                continue;
            }
            let path = self.tabs[index].path.clone();
            let language = self.tabs[index].editor.language();
            let too_big = self.tabs[index].editor.document().len_bytes() > MAX_LSP_BYTES;
            let link = if too_big {
                Link::None
            } else {
                self.lsp_hub.borrow_mut().connect(&path, language)
            };
            let tab = &mut self.tabs[index];
            tab.lsp.attached = true;
            tab.lsp.path = path.clone();
            match link {
                Link::None => {}
                Link::Missing { key, command } => {
                    let mut hub = self.lsp_hub.borrow_mut();
                    let first = hub.told.insert(key.clone());
                    tab.lsp.notice =
                        !faults.missing_silent() && (first || faults.notice_every_file());
                    tab.lsp.missing = Some((key, command));
                }
                Link::Ready(client) => {
                    let text = tab.editor.text().to_owned();
                    client.open(&path, &text);
                    tab.lsp.sent = text.len();
                    tab.lsp.sent_changes = tab.editor.changes();
                    tab.lsp.client = Some(client);
                }
            }
        }
        if self.lsp.poll.is_none() && self.tabs.iter().any(|tab| tab.lsp.client.is_some()) {
            self.lsp.poll = Some(cx.spawn(async move |view, cx| {
                loop {
                    cx.background_executor().timer(POLL).await;
                    let alive = view.update(cx, |view, cx| {
                        if view.lsp_poll(cx) {
                            cx.notify();
                        }
                        view.tabs.iter().any(|tab| tab.lsp.client.is_some())
                    });
                    if !matches!(alive, Ok(true)) {
                        break;
                    }
                }
            }));
        }
    }

    /// After an edit: the active tab's server gets the new text, and what the edit closes or asks for follows.
    pub(super) fn lsp_changed(&mut self) {
        let faults = self.faults;
        let tab = &mut self.tabs[self.active];
        let Some(client) = tab.lsp.client.clone() else {
            return;
        };
        if tab.editor.changes() != tab.lsp.sent_changes {
            let text = tab.editor.text();
            let restarted = self
                .lsp
                .restarted_until
                .is_some_and(|until| Instant::now() < until);
            if faults.crash_blocks() && (restarted || client.state() != "running") {
                // The planted fault: after a crash the key path restarts the server itself and waits for it, as a
                // client that restarts on the window's thread would.
                let _ = client.wait_ready(Duration::from_secs(3));
                std::thread::sleep(Duration::from_millis(200));
            }
            client.change(&tab.lsp.path, 0..tab.lsp.sent, text);
            tab.lsp.sent = text.len();
            tab.lsp.sent_changes = tab.editor.changes();
            self.lsp.hover = None;
            self.lsp.error_card = None;
        }
    }

    /// Text typed (a key or the input method): completion and signature help follow it.
    pub(super) fn lsp_typed(&mut self, text: &str) {
        let Some(c) = text.chars().last() else {
            return;
        };
        let tab = &self.tabs[self.active];
        let Some(client) = tab.lsp.client.clone() else {
            return;
        };
        let path = tab.lsp.path.clone();
        let rope = tab.editor.document().rope();
        let at = tab.editor.primary().min(rope.len_chars());
        let byte = rope.char_to_byte(at);
        if is_word(c) {
            let start = word_start(tab, at);
            match &mut self.lsp.completion {
                Some(completion) if completion.start == start => {}
                _ => {
                    let pending = client.completion(&path, byte);
                    if self.faults.slow_blocks() {
                        // The planted fault: the key waits for the answer.
                        let _ = pending.wait(Duration::from_secs(3));
                    }
                    self.lsp.completion = Some(Completion {
                        pending: Some(pending),
                        asked: tab.editor.changes(),
                        items: Vec::new(),
                        start,
                        selected: 0,
                    });
                }
            }
        } else {
            self.lsp.completion = None;
        }
        match c {
            '(' | ',' => {
                self.lsp.signature = Some(Signature {
                    pending: Some(client.signature_help(&path, byte)),
                    label: String::new(),
                    active: String::new(),
                });
            }
            ')' => self.lsp.signature = None,
            _ => {}
        }
    }

    /// Picks up answers and diagnostics; true when something drawn changed.
    fn lsp_poll(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        // Diagnostics, for every tab whose server sent a new report.
        let off_by_one = self.faults.diag_off_by_one();
        for tab in &mut self.tabs {
            let Some(client) = tab.lsp.client.clone() else {
                continue;
            };
            let revision = client.diagnostics_revision();
            if revision == tab.lsp.revision {
                continue;
            }
            tab.lsp.revision = revision;
            let encoding = client.encoding();
            let text = tab.editor.text();
            let rope = tab.editor.document().rope();
            let place = |line: u32, character: u32| {
                let byte =
                    boltty_lsp::position::from_lsp(text, line, character, encoding).min(text.len());
                let at = rope.byte_to_char(byte);
                let line = rope.char_to_line(at);
                (line, at - rope.line_to_char(line))
            };
            let placed: Vec<Placed> = client
                .diagnostics(&tab.lsp.path)
                .into_iter()
                .map(|one| {
                    let (line, start) = place(one.start.0, one.start.1);
                    let (end_line, end) = place(one.end.0, one.end.1);
                    let shift = usize::from(off_by_one);
                    Placed {
                        line,
                        start: start + shift,
                        end_line,
                        end: end + shift,
                        severity: match one.severity.unwrap_or(1) {
                            1 => "error",
                            2 => "warning",
                            3 => "info",
                            _ => "hint",
                        },
                        message: one.message,
                        source: one.source.unwrap_or_default(),
                    }
                })
                .collect();
            if placed != tab.lsp.diagnostics {
                tab.lsp.diagnostics = placed;
                changed = true;
            }
        }
        // A restart since the last look, even one already over: the chip says so for a moment.
        if let Some(client) = &self.tabs[self.active].lsp.client {
            let runs = client
                .states()
                .iter()
                .filter(|state| *state == "running")
                .count();
            if runs > self.lsp.runs_seen && self.lsp.runs_seen > 0 {
                self.lsp.restarted_until = Some(Instant::now() + RESTART_SHOWN);
            }
            self.lsp.runs_seen = runs;
        }
        // The server's state, as the bar's chip shows it.
        let state = self.lsp_state();
        if state != self.lsp.state_drawn {
            self.lsp.state_drawn = state;
            changed = true;
        }
        changed |= self.poll_answers(cx);
        changed
    }

    /// The completion's answer was dropped. When letters typed since made it one for an older text, the server is asked
    /// again for the word as it is now; an answer refused for the text as it is stays refused. The planted fault
    /// `completion-asked-once` leaves the word without its list.
    fn ask_completion_again(&mut self) {
        // The server has the text as it is now before it is asked about it.
        self.lsp_changed();
        let tab = &self.tabs[self.active];
        let changes = tab.editor.changes();
        let rope = tab.editor.document().rope();
        let at = tab.editor.primary().min(rope.len_chars());
        if let Some(client) = &tab.lsp.client
            && let Some(completion) = &mut self.lsp.completion
            && completion.asked != changes
            && completion.start == word_start(tab, at)
            && completion.start < at
            && !self.faults.is("completion-asked-once")
        {
            completion.pending = Some(client.completion(&tab.lsp.path, rope.char_to_byte(at)));
            completion.asked = changes;
        }
    }

    fn poll_answers(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        let mut dropped = false;
        if let Some(completion) = &mut self.lsp.completion
            && let Some(pending) = &completion.pending
        {
            match pending.wait(Duration::ZERO) {
                Answer::Value(items) => {
                    completion.items = items;
                    completion.pending = None;
                    changed = true;
                }
                Answer::NoAnswer => {}
                answer => {
                    completion.pending = None;
                    dropped = matches!(answer, Answer::Dropped);
                }
            }
        }
        if dropped {
            self.ask_completion_again();
        }
        if let Some(hover) = &mut self.lsp.hover
            && let Some(pending) = &hover.pending
        {
            match pending.wait(Duration::ZERO) {
                Answer::Value(markdown) => {
                    if self.faults.hover_raw_markdown() {
                        hover.lines = markdown.lines().map(escaped).collect();
                        hover.bold = Vec::new();
                    } else {
                        (hover.lines, hover.bold) = hover_lines(&markdown);
                    }
                    hover.pending = None;
                    changed = true;
                }
                Answer::NoAnswer => {}
                _ => self.lsp.hover = None,
            }
        }
        if let Some(signature) = &mut self.lsp.signature
            && let Some(pending) = &signature.pending
        {
            match pending.wait(Duration::ZERO) {
                Answer::Value((label, index)) => {
                    signature.active = parameter(&label, index);
                    signature.label = label;
                    signature.pending = None;
                    changed = true;
                }
                Answer::NoAnswer => {}
                _ => self.lsp.signature = None,
            }
        }
        if let Some(actions) = &mut self.lsp.actions
            && let Some(pending) = &actions.pending
        {
            match pending.wait(Duration::ZERO) {
                Answer::Value(items) => {
                    actions.items = items;
                    actions.pending = None;
                    changed = true;
                }
                Answer::NoAnswer => {}
                _ => self.lsp.actions = None,
            }
        }
        if let Some(pending) = &self.lsp.definition {
            match pending.wait(Duration::ZERO) {
                Answer::Value(places) => {
                    self.lsp.definition = None;
                    if let Some(place) = places.into_iter().next() {
                        self.jump_to(place, cx);
                    }
                    changed = true;
                }
                Answer::NoAnswer => {}
                _ => self.lsp.definition = None,
            }
        }
        if let Some(rename) = &self.lsp.rename
            && let Some(pending) = &rename.pending
        {
            match pending.wait(Duration::ZERO) {
                Answer::Value(edits) => {
                    self.lsp.rename = None;
                    self.apply_file_edits(&edits, cx);
                    if self.faults.rename_writes_disk() {
                        // The planted fault: the renamed files are written at once.
                        for tab in &mut self.tabs {
                            if tab.editor.dirty() {
                                let _ = tab.editor.save();
                            }
                        }
                    }
                    changed = true;
                }
                Answer::NoAnswer => {}
                _ => self.lsp.rename = None,
            }
        }
        if let Some(format) = self.lsp.format.as_ref().filter(|format| format.timed_out) {
            let tab = format.tab;
            self.lsp.format = None;
            self.save_tab(tab, cx);
            return true;
        }
        if let Some(format) = &mut self.lsp.format {
            let late = Instant::now() >= format.deadline && !self.faults.format_waits_forever();
            match format.pending.wait(Duration::ZERO) {
                Answer::Value(edits) => {
                    let tab = format.tab;
                    self.lsp.format = None;
                    if !edits.is_empty() {
                        self.tabs[tab].editor.replace_bytes(&edits);
                        self.lsp_sync(tab);
                    }
                    self.save_tab(tab, cx);
                    changed = true;
                }
                Answer::NoAnswer if !late => {}
                Answer::NoAnswer => {
                    format.timed_out = true;
                    self.lsp.bar_note = Some("Formatting timed out".to_owned());
                    changed = true;
                }
                _ => {
                    let tab = format.tab;
                    self.lsp.format = None;
                    self.save_tab(tab, cx);
                    changed = true;
                }
            }
        }
        changed
    }

    /// The tab's server gets its whole text again (after edits made outside a key).
    fn lsp_sync(&mut self, index: usize) {
        let tab = &mut self.tabs[index];
        if let Some(client) = &tab.lsp.client {
            let text = tab.editor.text();
            client.change(&tab.lsp.path, 0..tab.lsp.sent, text);
            tab.lsp.sent = text.len();
            tab.lsp.sent_changes = tab.editor.changes();
        }
    }

    /// The active tab's server state for the bar's chip: starting, ready, restarting, stopped or missing; "" without
    /// a server.
    pub(super) fn lsp_state(&self) -> String {
        let tab = &self.tabs[self.active];
        if tab.lsp.missing.is_some() {
            return "missing".to_owned();
        }
        let Some(client) = &tab.lsp.client else {
            return String::new();
        };
        if self
            .lsp
            .restarted_until
            .is_some_and(|until| Instant::now() < until)
        {
            return "restarting".to_owned();
        }
        let states = client.states();
        match states.last().map(String::as_str) {
            Some("running") => "ready".to_owned(),
            Some("starting") if states.iter().any(|state| state == "running") => {
                "restarting".to_owned()
            }
            Some("starting") | None => "starting".to_owned(),
            Some(_) => "stopped".to_owned(),
        }
    }

    // ----- keys -----

    /// The language server keys and the keys of its popups; true when the key was taken.
    pub(super) fn lsp_key(&mut self, chord: &str, cx: &mut Context<Self>) -> bool {
        let chord_second = std::mem::take(&mut self.lsp.k_chord);
        if chord_second && matches!(chord, "ctrl+i" | "s") {
            // The editor started the same chord at Ctrl+K: this key ends it there (it means nothing to the editor).
            let _ = self.tabs[self.active].editor.key(chord);
        }
        if chord_second {
            match chord {
                "ctrl+i" => {
                    self.start_hover();
                    cx.notify();
                    return true;
                }
                "s" => {
                    for index in 0..self.tabs.len() {
                        if self.tabs[index].editor.dirty() {
                            self.save_tab(index, cx);
                        }
                    }
                    cx.notify();
                    return true;
                }
                _ => {}
            }
        }
        if let Some(rename) = &mut self.lsp.rename {
            match chord {
                "escape" => self.lsp.rename = None,
                "enter" if rename.pending.is_none() => {
                    let tab = &self.tabs[self.active];
                    if let Some(client) = &tab.lsp.client {
                        rename.pending =
                            Some(client.rename(&tab.lsp.path, rename.at, &rename.text.text()));
                    }
                }
                _ => {
                    return chord.starts_with("ctrl+")
                        || chord.starts_with("alt+")
                        || chord == "enter";
                }
            }
            cx.notify();
            return true;
        }
        if let Some(completion) = &mut self.lsp.completion {
            let shown = shown_items(
                completion,
                self.faults.completion_unfiltered(),
                &self.tabs[self.active],
            );
            if !shown.is_empty() {
                match chord {
                    "down" => {
                        completion.selected = (completion.selected + 1) % shown.len();
                        cx.notify();
                        return true;
                    }
                    "up" => {
                        completion.selected = (completion.selected + shown.len() - 1) % shown.len();
                        cx.notify();
                        return true;
                    }
                    "enter" | "tab" => {
                        let label = shown[completion.selected.min(shown.len() - 1)].clone();
                        let start = completion.start;
                        self.lsp.completion = None;
                        let tab = &mut self.tabs[self.active];
                        let at = tab.editor.primary();
                        tab.editor.set_selections(&[(start, at)]);
                        tab.editor.insert_text(&label);
                        self.changed(cx);
                        return true;
                    }
                    _ => {}
                }
            }
        }
        if chord == "escape" {
            let open = self.lsp_escape();
            if open {
                cx.notify();
            }
            return open;
        }
        match chord {
            "ctrl+k" => {
                self.lsp.k_chord = true;
                false
            }
            "ctrl+space" => {
                let tab = &self.tabs[self.active];
                if let Some(client) = &tab.lsp.client {
                    let rope = tab.editor.document().rope();
                    let at = tab.editor.primary().min(rope.len_chars());
                    self.lsp.completion = Some(Completion {
                        pending: Some(client.completion(&tab.lsp.path, rope.char_to_byte(at))),
                        asked: tab.editor.changes(),
                        items: Vec::new(),
                        start: word_start(tab, at),
                        selected: 0,
                    });
                }
                true
            }
            "ctrl+shift+space" => {
                let tab = &self.tabs[self.active];
                if let Some(client) = &tab.lsp.client {
                    let rope = tab.editor.document().rope();
                    let byte = rope.char_to_byte(tab.editor.primary().min(rope.len_chars()));
                    self.lsp.signature = Some(Signature {
                        pending: Some(client.signature_help(&tab.lsp.path, byte)),
                        label: String::new(),
                        active: String::new(),
                    });
                }
                true
            }
            "f8" | "shift+f8" => {
                self.next_problem(chord == "f8", cx);
                true
            }
            "f2" => {
                self.start_rename();
                cx.notify();
                true
            }
            "f12" => {
                let tab = &self.tabs[self.active];
                if let Some(client) = &tab.lsp.client {
                    let rope = tab.editor.document().rope();
                    let byte = rope.char_to_byte(tab.editor.primary().min(rope.len_chars()));
                    if self.faults.definition_peeks() {
                        self.lsp.peek = true;
                    } else {
                        self.lsp.definition = Some(client.definition(&tab.lsp.path, byte));
                    }
                }
                cx.notify();
                true
            }
            "alt+left" => {
                if let Some((path, at)) = self.lsp.back.pop()
                    && let Some(index) = self.tabs.iter().position(|tab| tab.path == path)
                {
                    self.active = index;
                    self.tabs[index].editor.set_selections(&[(at, at)]);
                    self.changed(cx);
                }
                true
            }
            "ctrl+shift+m" => {
                self.lsp.problems = !self.lsp.problems;
                self.lsp.stale_rows = None;
                cx.notify();
                true
            }
            "ctrl+." => {
                self.open_actions();
                cx.notify();
                true
            }
            _ => false,
        }
    }

    /// Called before each frame, since a click gives the keyboard to the rename field and to a code action. The code
    /// gets it back from the field at once, because the field's text comes through the code's input, and from an
    /// action when the menu is gone; else the next keys would go to the terminal.
    pub fn settle_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.lsp.actions.as_ref().is_some_and(|actions| !actions.items.is_empty());
        let gone = std::mem::replace(&mut self.lsp.actions_drawn, open) && !open;
        let ids = LSP_IDS + 100 * self.slot + 60;
        let (field, actions) = (ids + RENAME_ID, ids + ACTION_IDS);
        if (self.kit.has_focus_in(field..field + 1, window)
            || gone && self.kit.has_focus_in(actions..actions + ACTION_ROWS as u32, window))
            && !self.faults.is("editor-popup-keeps-keyboard")
        {
            window.focus(&self.focus, cx);
        }
    }

    /// Closes the rename field, else every popup and card of the language server. False when none was open.
    pub(super) fn lsp_escape(&mut self) -> bool {
        if self.lsp.rename.take().is_some() {
            return true;
        }
        let open = self.lsp.completion.is_some()
            || self.lsp.hover.is_some()
            || self.lsp.signature.is_some()
            || self.lsp.error_card.is_some()
            || self.lsp.actions.is_some()
            || self.lsp.server_card
            || self.lsp.peek;
        self.lsp.completion = None;
        self.lsp.hover = None;
        self.lsp.signature = None;
        self.lsp.error_card = None;
        self.lsp.actions = None;
        self.lsp.server_card = false;
        self.lsp.peek = false;
        open
    }

    /// A key while the rename field is open: the field's own keys and text go into it, though the code has the keyboard.
    /// True when it took the key; Enter, Escape and the rest are [`Self::lsp_key`]'s.
    pub(super) fn rename_typed(&mut self, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let Some(rename) = &self.lsp.rename else {
            return false;
        };
        if matches!(event.keystroke.key.as_str(), "enter" | "escape" | "tab") {
            return false;
        }
        // Nothing is typed into a name that is on its way to the server.
        if rename.pending.is_some() {
            return event.keystroke.key_char.is_some();
        }
        let Some(told) = rename.text.clone().key(event, cx) else {
            return false;
        };
        self.field_told(told, cx);
        true
    }

    /// Text that comes for the code while the rename field is open goes into the field; true when it did.
    pub(super) fn lsp_takes_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if self.lsp.swallow.take().is_some_and(|key| key == text) {
            return true;
        }
        let Some(rename) = &self.lsp.rename else {
            return false;
        };
        if rename.pending.is_some() {
            return true;
        }
        if let Some(told) = rename.text.clone().act(None, Some(text), cx) {
            self.field_told(told, cx);
        }
        true
    }

    fn start_hover(&mut self) {
        let tab = &self.tabs[self.active];
        let Some(client) = &tab.lsp.client else {
            return;
        };
        let rope = tab.editor.document().rope();
        let byte = rope.char_to_byte(tab.editor.primary().min(rope.len_chars()));
        self.lsp.hover = Some(Hover {
            pending: Some(client.hover(&tab.lsp.path, byte)),
            lines: Vec::new(),
            bold: Vec::new(),
        });
    }

    /// Whether the active tab's language server offers `provider` (`definitionProvider`, `renameProvider`,
    /// `codeActionProvider`), for the right-click menu: Ok, or why the item is greyed.
    pub(super) fn lsp_offers(&self, provider: &str) -> Result<(), String> {
        let tab = &self.tabs[self.active];
        let Some(client) = &tab.lsp.client else {
            return Err("No language server runs for this file.".to_owned());
        };
        if client.offers(provider) {
            Ok(())
        } else if client.state() != "running" {
            Err("The language server is not running yet.".to_owned())
        } else {
            Err("This file's language server does not offer it.".to_owned())
        }
    }

    fn start_rename(&mut self) {
        let tab = &self.tabs[self.active];
        if tab.lsp.client.is_none() {
            return;
        }
        let rope = tab.editor.document().rope();
        let at = tab.editor.primary().min(rope.len_chars());
        let (mut start, mut end) = (at, at);
        while start > 0 && rope.get_char(start - 1).is_some_and(is_word) {
            start -= 1;
        }
        while rope.get_char(end).is_some_and(is_word) {
            end += 1;
        }
        let text = TextField::default();
        text.set(&rope.slice(start..end).to_string());
        self.lsp.rename = Some(Rename {
            text,
            at: rope.char_to_byte(at),
            pending: None,
        });
    }

    fn open_actions(&mut self) {
        let tab = &self.tabs[self.active];
        let Some(client) = &tab.lsp.client else {
            return;
        };
        let rope = tab.editor.document().rope();
        let (anchor, head) = tab.editor.selections().last().copied().unwrap_or_default();
        let (from, to) = (anchor.min(head), anchor.max(head));
        let range = rope.char_to_byte(from.min(rope.len_chars()))
            ..rope.char_to_byte(to.min(rope.len_chars()));
        self.lsp.actions = Some(Actions {
            pending: Some(client.code_actions(&tab.lsp.path, range)),
            items: Vec::new(),
        });
        self.lsp.error_card = None;
    }

    /// F8 (forward) or Shift+F8: the cursor to the next problem of the active tab, its card shown.
    fn next_problem(&mut self, forward: bool, cx: &mut Context<Self>) {
        let tab = &self.tabs[self.active];
        let rope = tab.editor.document().rope();
        let at = tab.editor.primary().min(rope.len_chars());
        let mut places: Vec<(usize, &Placed)> = tab
            .lsp
            .diagnostics
            .iter()
            .map(|one| {
                let line = one.line.min(rope.len_lines().saturating_sub(1));
                (rope.line_to_char(line) + one.start, one)
            })
            .collect();
        places.sort_by_key(|(place, _)| *place);
        let found = if forward {
            places
                .iter()
                .find(|(place, _)| *place > at)
                .or(places.first())
        } else {
            places
                .iter()
                .rev()
                .find(|(place, _)| *place < at)
                .or(places.last())
        };
        let Some((place, one)) = found else {
            return;
        };
        let (place, card) = (*place, (one.message.clone(), one.source.clone()));
        self.tabs[self.active]
            .editor
            .set_selections(&[(place, place)]);
        self.changed(cx);
        self.lsp.error_card = Some(card);
    }

    /// Where a definition is: its file made the active tab (opened if it is not yet) and the cursor put there.
    fn jump_to(&mut self, place: Location, cx: &mut Context<Self>) {
        let here = &self.tabs[self.active];
        self.lsp
            .back
            .push((here.path.clone(), here.editor.primary()));
        let index = match self.tabs.iter().position(|tab| tab.path == place.path) {
            Some(index) => index,
            None => {
                let Some(editor) = open_file(&place.path) else {
                    return;
                };
                self.add_tab(place.path.clone(), editor, false, cx);
                self.active
            }
        };
        self.active = index;
        let encoding = self.tabs[index]
            .lsp
            .client
            .as_ref()
            .map_or(boltty_lsp::Encoding::Utf16, |c| c.encoding());
        let tab = &mut self.tabs[index];
        let text = tab.editor.text();
        let byte = boltty_lsp::position::from_lsp(text, place.line, place.column, encoding)
            .min(text.len());
        let at = tab.editor.document().rope().byte_to_char(byte);
        tab.editor.set_selections(&[(at, at)]);
        self.changed(cx);
    }

    /// A server's workspace edit: each file's edits in its tab's buffer as one undo step, a file not open opened as a
    /// new tab first. Nothing is written to disk.
    fn apply_file_edits(&mut self, edits: &[FileEdit], cx: &mut Context<Self>) {
        let faults = self.faults;
        let mut by_file: BTreeMap<PathBuf, Vec<&FileEdit>> = BTreeMap::new();
        for edit in edits {
            by_file.entry(edit.path.clone()).or_default().push(edit);
        }
        let active = self.active;
        for (path, edits) in by_file {
            let index = match self.tabs.iter().position(|tab| tab.path == path) {
                Some(index) => index,
                None => {
                    let Some(editor) = open_file(&path) else {
                        continue;
                    };
                    self.add_tab(path.clone(), editor, false, cx);
                    self.active = active;
                    self.tabs.len() - 1
                }
            };
            let encoding = self.tabs[active]
                .lsp
                .client
                .as_ref()
                .map_or(boltty_lsp::Encoding::Utf16, |c| c.encoding());
            let tab = &mut self.tabs[index];
            let text = tab.editor.text();
            let mut ranges: Vec<(std::ops::Range<usize>, String)> = edits
                .iter()
                .map(|edit| {
                    let from =
                        boltty_lsp::position::from_lsp(text, edit.start.0, edit.start.1, encoding);
                    let to = boltty_lsp::position::from_lsp(text, edit.end.0, edit.end.1, encoding);
                    (
                        from.min(text.len())..to.min(text.len()),
                        edit.new_text.clone(),
                    )
                })
                .collect();
            ranges.sort_by_key(|(range, _)| range.start);
            let cursor = tab.editor.primary();
            tab.editor.replace_bytes(&ranges);
            if index == active {
                tab.editor.set_selections(&[(cursor, cursor)]);
            }
            tab.reparse(faults);
            self.lsp_sync(index);
        }
        self.active = active;
        cx.notify();
    }

    /// Ctrl+S: formatted first when format on save is on and the server can answer within the timeout, else saved
    /// as it is.
    pub(super) fn save_formatted(&mut self, cx: &mut Context<Self>) {
        let (on, timeout) = {
            let hub = self.lsp_hub.borrow();
            (hub.settings.format_on_save, hub.settings.format_timeout_ms)
        };
        let tab = &self.tabs[self.active];
        match (&tab.lsp.client, on) {
            (Some(client), true) if self.lsp.format.is_none() => {
                self.lsp.format = Some(Format {
                    pending: client.formatting(&tab.lsp.path),
                    tab: self.active,
                    deadline: Instant::now() + Duration::from_millis(timeout),
                    timed_out: false,
                });
            }
            _ => self.save_tab(self.active, cx),
        }
    }

    /// Before a save, as the settings ask: trailing spaces and tabs trimmed from every line
    /// (`editor_trim_trailing_spaces`) and a line break added at the end of a file that has none
    /// (`editor_final_newline`), as one undo step.
    pub(super) fn prepare_save(&mut self) {
        let faults = self.faults;
        let (trim, final_newline) = {
            let hub = self.lsp_hub.borrow();
            (
                hub.settings.trim_trailing_spaces,
                hub.settings.final_newline,
            )
        };
        let index = self.active;
        let tab = &mut self.tabs[index];
        if tab.editor.document().read_only() {
            return;
        }
        let newline = tab.editor.text_newline();
        let text = tab.editor.text();
        let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        if trim {
            let mut at = 0;
            for line in text.split_inclusive('\n') {
                let body = line.trim_end_matches(['\n', '\r']);
                let kept = body.trim_end_matches([' ', '\t']);
                if kept.len() < body.len() {
                    edits.push((at + kept.len()..at + body.len(), String::new()));
                }
                at += line.len();
            }
        }
        if final_newline && !text.is_empty() && !text.ends_with('\n') {
            edits.push((text.len()..text.len(), newline.to_owned()));
        }
        if edits.is_empty() {
            return;
        }
        let cursor = tab.editor.primary();
        tab.editor.replace_bytes(&edits);
        let length = tab.editor.document().rope().len_chars();
        tab.editor
            .set_selections(&[(cursor.min(length), cursor.min(length))]);
        tab.reparse(faults);
        self.lsp_sync(index);
    }

    /// Saves tab `index` through the pane's own save (its refusal over a change on disk included).
    fn save_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let active = std::mem::replace(&mut self.active, index);
        self.save(cx);
        self.active = active;
    }

    /// A code action chosen from the Ctrl+. menu: its edits made, its command sent to the server to run.
    fn run_action(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(action) = self
            .lsp
            .actions
            .take()
            .and_then(|actions| actions.items.into_iter().nth(index))
        else {
            return;
        };
        if !action.edits.is_empty() {
            self.apply_file_edits(&action.edits, cx);
        }
        if let Some((command, arguments)) = action.command {
            if self.faults.quickfix_runs_local() {
                // The planted fault: the command is run here as a program.
                let _ = std::process::Command::new("/bin/true")
                    .arg(&command)
                    .spawn();
            } else if let Some(client) = &self.tabs[self.active].lsp.client {
                let _ = client.execute_command(&command, arguments);
            }
        }
        cx.notify();
    }

    fn problem_rows(&self) -> Vec<ProblemRow> {
        let mut rows = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            let file = tab
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            for one in &tab.lsp.diagnostics {
                rows.push(ProblemRow {
                    tab: index,
                    file: file.clone(),
                    line: one.line,
                    column: one.start,
                    message: one.message.clone(),
                });
            }
        }
        rows
    }

    fn go_to_problem(&mut self, row: &ProblemRow, cx: &mut Context<Self>) {
        if row.tab >= self.tabs.len() {
            return;
        }
        self.active = row.tab;
        let tab = &mut self.tabs[row.tab];
        let rope = tab.editor.document().rope();
        let at = rope.line_to_char(row.line.min(rope.len_lines().saturating_sub(1))) + row.column;
        tab.editor.set_selections(&[(at, at)]);
        self.changed(cx);
    }

    // ----- drawing -----

    /// The squiggles on the active tab, for the record: [line, start, end, severity] for each line a problem covers.
    pub(super) fn squiggles(&self) -> Vec<(usize, usize, usize, &'static str)> {
        let tab = &self.tabs[self.active];
        let rope = tab.editor.document().rope();
        let mut out = Vec::new();
        for one in &tab.lsp.diagnostics {
            for line in one.line..=one.end_line.max(one.line) {
                if line >= rope.len_lines() {
                    break;
                }
                let length = super::line_content(&tab.editor, line).chars().count();
                let start = if line == one.line { one.start } else { 0 };
                let end = if line == one.end_line {
                    one.end
                } else {
                    length
                };
                out.push((
                    line,
                    start.min(length),
                    end.min(length).max(start.min(length)),
                    one.severity,
                ));
            }
        }
        out
    }

    /// The marks column's problem marks, as record entries {kind, line from 1, top}.
    pub(super) fn problem_marks(
        &self,
        top: f32,
        height: f32,
        count: usize,
        scale: f32,
    ) -> Vec<serde_json::Value> {
        self.tabs[self.active]
            .lsp
            .diagnostics
            .iter()
            .filter(|one| matches!(one.severity, "error" | "warning"))
            .map(|one| {
                let y = top + height * one.line as f32 / count.max(1) as f32;
                json!({"kind": one.severity, "line": one.line + 1, "top": (y * scale).round() as i64})
            })
            .collect()
    }

    /// The marks column's problem ticks, as the find ticks are drawn: errors in the error colour, warnings in ANSI
    /// yellow.
    pub(super) fn problem_ticks(&self, count: usize) -> Vec<AnyElement> {
        self.tabs[self.active]
            .lsp
            .diagnostics
            .iter()
            .filter(|one| matches!(one.severity, "error" | "warning"))
            .map(|one| {
                let ink = if one.severity == "error" {
                    paint(self.colors.err, 1.0)
                } else {
                    crate::grid_element::colour(self.palette.ansi[3])
                };
                div()
                    .absolute()
                    .left(px(t::EDITOR_MARK_LEFT))
                    .right(px(t::EDITOR_MARK_RIGHT))
                    .top(gpui::relative(one.line as f32 / count.max(1) as f32))
                    .h(px(t::EDITOR_MARK_HEIGHT))
                    .rounded(px(t::EDITOR_MARK_RADIUS))
                    .bg(ink)
                    .into_any_element()
            })
            .collect()
    }

    /// What the `editor-lsp` landmark says: the chip's state, or the server's own words once it stopped for good
    /// ("stopped after 1 crash").
    fn lsp_words(&self, state: &str) -> String {
        match (&self.tabs[self.active].lsp.client, state) {
            (Some(client), "stopped") => client.state(),
            _ => state.to_owned(),
        }
    }

    /// The editor bar's language server fields and items: the problem count and the server chip.
    pub(super) fn lsp_bar(
        &self,
        fields: &mut serde_json::Map<String, serde_json::Value>,
        words: &mut Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let tab = &self.tabs[self.active];
        let errors = tab
            .lsp
            .diagnostics
            .iter()
            .filter(|one| one.severity == "error")
            .count();
        let warnings = tab
            .lsp
            .diagnostics
            .iter()
            .filter(|one| one.severity == "warning")
            .count();
        fields.insert(
            "problems".into(),
            json!({"error": errors, "warning": warnings}),
        );
        let state = self.lsp_state();
        fields.insert("server".into(), json!(state));
        let mut items = Vec::new();
        let ids = LSP_IDS + 100 * self.slot;
        if errors + warnings > 0 {
            let plural =
                |n: usize, word: &str| format!("{n} {word}{}", if n == 1 { "" } else { "s" });
            let mut text = Vec::new();
            if errors > 0 {
                text.push(plural(errors, "error"));
            }
            if warnings > 0 {
                text.push(plural(warnings, "warning"));
            }
            let text = text.join(", ");
            words.insert(0, text.clone());
            let entity = cx.entity();
            let control = Control::new(Kind::EditorBarItem, ids, text).on_click(move |_, cx| {
                entity.update(cx, |view, cx| {
                    view.lsp.problems = !view.lsp.problems;
                    cx.notify();
                });
            });
            items.push(self.kit.build(SCREEN, control, window, cx));
        }
        if state.is_empty() {
            self.kit.record().landmark_absent("editor-lsp", self.slot);
        } else {
            let entity = cx.entity();
            // An item of the editor bar like the others there, 24 high.
            let control = Control::new(Kind::EditorBarItem, ids + 1, "Language server")
                .group(BAR_GROUP)
                .on_click(move |_, cx| {
                    entity.update(cx, |view, cx| {
                        view.lsp.server_card = !view.lsp.server_card;
                        cx.notify();
                    });
                });
            let control = if state == "missing" {
                control
            } else {
                control.tooltip(format!("Language server: {state}"))
            };
            let mut lsp_fields = serde_json::Map::new();
            lsp_fields.insert("state".into(), json!(self.lsp_words(&state)));
            items.push(
                div()
                    .relative()
                    .child(self.kit.build(SCREEN, control, window, cx))
                    .child(self.kit.record().landmark_with_fields(
                        "editor-lsp",
                        self.slot,
                        lsp_fields,
                    ))
                    .into_any_element(),
            );
        }
        items
    }

    /// The once-per-language line under the tabs for a server that is not installed.
    pub(super) fn lsp_notice(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record();
        let tab = &self.tabs[self.active];
        let Some((_, command)) = tab
            .lsp
            .missing
            .as_ref()
            .filter(|_| tab.lsp.notice && !self.lsp.notice_closed)
        else {
            record.landmark_absent("editor-lsp-notice", self.slot);
            return None;
        };
        let language = language_name(tab.editor.language());
        let text = format!(
            "No language server for {language}, so no completions, errors or rename; colours, folding and the \
             outline still work. Install {command} and put it on PATH, or set its command in Settings."
        );
        let ids = LSP_IDS + 100 * self.slot + 10;
        let settings = cx.entity();
        let open =
            Control::new(Kind::ButtonSmall, ids, "Settings > Editor").on_click(move |_, cx| {
                settings.update(cx, |_, cx| cx.emit(super::EditorEvent::OpenSettings))
            });
        let closer = cx.entity();
        let close = Control::new(Kind::IconButtonInline, ids + 1, "Close")
            .icon(Icon::Close)
            .on_click(move |_, cx| {
                closer.update(cx, |view, cx| {
                    view.lsp.notice_closed = true;
                    cx.notify();
                });
            });
        Some(
            div()
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .min_h(px(t::EDITOR_NOTICE_HEIGHT))
                .px(px(t::SPACE_12))
                .py(px(t::SPACE_4))
                .bg(paint(self.colors.card, 1.0))
                .font_family(crate::controls::interface_font())
                .text_size(px(t::EDITOR_BREADCRUMB_TEXT))
                .text_color(paint(self.colors.foreground, 1.0))
                .child(div().flex_1().min_w_0().child(escaped(&text)))
                .child(self.kit.build(SCREEN, open, window, cx))
                .child(self.kit.build(SCREEN, close, window, cx))
                .child(record.landmark_with_text("editor-lsp-notice", self.slot, text))
                .into_any_element(),
        )
    }

    /// The Problems drawer, between the code and the bar, while it is open.
    pub(super) fn problems_drawer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record();
        let drawn = self
            .lsp
            .stale_rows
            .as_ref()
            .map_or(0, Vec::len)
            .max(self.problem_rows().len()) as u32
            + 8;
        for index in 0..drawn {
            record.landmark_absent("editor-problem", self.slot * 1000 + index);
        }
        if !self.lsp.problems {
            record.landmark_absent("editor-problems", self.slot);
            return None;
        }
        let rows = if self.faults.problems_stale() {
            if self.lsp.stale_rows.is_none() {
                self.lsp.stale_rows = Some(self.problem_rows());
            }
            self.lsp.stale_rows.clone().unwrap_or_default()
        } else {
            self.problem_rows()
        };
        let ids = LSP_IDS + 100 * self.slot + 40;
        // The drawer: a 32 high header, then the rows (24 high), 176 high in all as the mockup draws it.
        let mut list = div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .h(px(t::EDITOR_PROBLEMS_HEIGHT))
            .overflow_hidden()
            .px(px(t::SPACE_6))
            .bg(paint(self.colors.card, 1.0))
            .font_family(crate::controls::interface_font())
            .text_size(px(t::TEXT_UI))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(t::EDITOR_PROBLEMS_HEADER))
                    .px(px(t::SPACE_6))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("Problems ({})", rows.len())),
            );
        if rows.is_empty() {
            list = list.child(
                div()
                    .px(px(t::SPACE_6))
                    .text_color(paint(self.colors.muted_foreground, 1.0))
                    .child("No problems"),
            );
        }
        for (index, row) in rows.iter().enumerate() {
            let text = format!(
                "{}  {} {}:{}",
                row.message,
                row.file,
                row.line + 1,
                row.column + 1
            );
            let shown = escaped(&text);
            let entity = cx.entity();
            let target = row.clone();
            let control = Control::new(Kind::ListRow, ids + index as u32 % 50, shown.clone())
                .height(t::EDITOR_LIST_ROW_HEIGHT)
                .group(PROBLEMS_GROUP)
                .on_click(move |_, cx| {
                    entity.update(cx, |view, cx| view.go_to_problem(&target, cx))
                });
            let mut fields = serde_json::Map::new();
            fields.insert("file".into(), json!(row.file));
            fields.insert("line".into(), json!(row.line + 1));
            fields.insert("column".into(), json!(row.column + 1));
            fields.insert("message".into(), json!(row.message));
            let index_id = self.slot * 1000 + index as u32;
            record.set_landmark_fields("editor-problem", index_id, fields);
            list = list.child(
                div()
                    .relative()
                    .child(self.kit.build(SCREEN, control, window, cx))
                    .child(record.landmark_with_text("editor-problem", index_id, shown)),
            );
        }
        Some(
            list.child(record.landmark("editor-problems", self.slot))
                .into_any_element(),
        )
    }

    /// The popups over the code, at the cursor: completion, hover, signature help, the error card, the rename field,
    /// the code actions and the server's card. `caret` is the cursor's place in the window, logical px, and `line`
    /// the line height.
    pub(super) fn lsp_popups(
        &mut self,
        caret: gpui::Point<gpui::Pixels>,
        line: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let record = self.kit.record();
        let slot = self.slot;
        let below = point(caret.x, caret.y + px(line));
        let above = point(caret.x, caret.y - px(line * 1.6));
        let mut out = Vec::new();
        let card = |content: gpui::Div, width: f32, colors: &boltty_state::themes::Colors| {
            crate::popover::keeps_mouse(content)
                .w(px(width))
                .flex()
                .flex_col()
                .gap(px(t::SPACE_2))
                .p(px(t::SPACE_6))
                .rounded_surface(self.kit.record(), "editor-popup", t::RADIUS_MEDIUM)
                .border_1()
                .border_color(paint(colors.border, 1.0))
                .bg(paint(colors.card, 1.0))
                .text_color(paint(colors.foreground, 1.0))
                .font_family(crate::controls::interface_font())
                .text_size(px(t::TEXT_UI))
        };
        let float = |at: gpui::Point<gpui::Pixels>, child: AnyElement| {
            deferred(anchored().position(at).child(child))
                .priority(1)
                .into_any_element()
        };
        let ids = LSP_IDS + 100 * slot + 60;
        // Completion.
        let unfiltered = self.faults.completion_unfiltered();
        let shown = self
            .lsp
            .completion
            .as_ref()
            .map(|completion| shown_items(completion, unfiltered, &self.tabs[self.active]))
            .unwrap_or_default();
        if let Some(completion) = self.lsp.completion.as_ref().filter(|_| !shown.is_empty()) {
            let selected = completion.selected.min(shown.len() - 1);
            let mut fields = serde_json::Map::new();
            fields.insert("items".into(), json!(shown));
            fields.insert("selected".into(), json!(selected));
            record.set_landmark_fields("editor-completion", slot, fields);
            let mut list = div().relative();
            for (index, label) in shown.iter().take(COMPLETION_ROWS).enumerate() {
                let entity = cx.entity();
                let control = Control::new(Kind::ListRow, ids + index as u32, escaped(label))
                    .height(t::EDITOR_LIST_ROW_HEIGHT)
                    .group(COMPLETION_GROUP)
                    .checked(index == selected)
                    .on_click(move |_, cx| {
                        entity.update(cx, |view, cx| {
                            if let Some(completion) = &mut view.lsp.completion {
                                completion.selected = index;
                            }
                            let _ = view.lsp_key_enter(cx);
                        });
                    });
                list = list.child(self.kit.build(SCREEN, control, window, cx));
            }
            let list = card(list, t::EDITOR_COMPLETION_WIDTH, &self.colors)
                .child(record.landmark("editor-completion", slot));
            out.push(float(below, list.into_any_element()));
        } else {
            record.landmark_absent("editor-completion", slot);
        }
        // Hover.
        if let Some(hover) = self
            .lsp
            .hover
            .as_ref()
            .filter(|hover| hover.pending.is_none() && !hover.lines.is_empty())
        {
            let mut fields = serde_json::Map::new();
            fields.insert("lines".into(), json!(hover.lines));
            fields.insert("bold".into(), json!(hover.bold));
            record.set_landmark_fields("editor-hover", slot, fields);
            let mut body = div().relative();
            for (index, text) in hover.lines.iter().enumerate() {
                let bold: Vec<(std::ops::Range<usize>, HighlightStyle)> = hover
                    .bold
                    .iter()
                    .filter(|run| run[0] == index)
                    .map(|run| {
                        let byte = |column: usize| {
                            text.char_indices()
                                .nth(column)
                                .map_or(text.len(), |(at, _)| at)
                        };
                        (
                            byte(run[1])..byte(run[2]),
                            HighlightStyle {
                                font_weight: Some(FontWeight::BOLD),
                                ..HighlightStyle::default()
                            },
                        )
                    })
                    .collect();
                let styled = StyledText::new(if text.is_empty() {
                    " ".to_owned()
                } else {
                    text.clone()
                })
                .with_highlights(bold);
                body = body.child(div().child(styled));
            }
            let body = card(body, t::EDITOR_COMPLETION_WIDTH, &self.colors)
                .child(record.landmark("editor-hover", slot));
            out.push(float(below, body.into_any_element()));
        } else {
            record.landmark_absent("editor-hover", slot);
        }
        // Signature help.
        if let Some(signature) = self
            .lsp
            .signature
            .as_ref()
            .filter(|s| s.pending.is_none() && !s.label.is_empty())
        {
            let mut fields = serde_json::Map::new();
            fields.insert("label".into(), json!(signature.label));
            fields.insert("active".into(), json!(signature.active));
            record.set_landmark_fields("editor-signature", slot, fields);
            let label = escaped(&signature.label);
            let highlights = label
                .find(signature.active.as_str())
                .filter(|_| !signature.active.is_empty())
                .map(|at| {
                    vec![(
                        at..at + signature.active.len(),
                        HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            ..HighlightStyle::default()
                        },
                    )]
                })
                .unwrap_or_default();
            let body = card(
                div()
                    .relative()
                    .child(StyledText::new(label).with_highlights(highlights)),
                t::EDITOR_COMPLETION_WIDTH,
                &self.colors,
            )
            .child(record.landmark("editor-signature", slot));
            out.push(float(above, body.into_any_element()));
        } else {
            record.landmark_absent("editor-signature", slot);
        }
        // The error card.
        if let Some((message, source)) = self.lsp.error_card.clone() {
            let mut fields = serde_json::Map::new();
            fields.insert("message".into(), json!(message));
            fields.insert("source".into(), json!(source));
            record.set_landmark_fields("editor-error-card", slot, fields);
            let fix = cx.entity();
            let quick =
                Control::new(Kind::ButtonSmall, ids + 20, "Quick fix").on_click(move |_, cx| {
                    fix.update(cx, |view, cx| {
                        view.open_actions();
                        cx.notify();
                    });
                });
            let list = cx.entity();
            let problems = Control::new(Kind::ButtonSmall, ids + 21, "Show in Problems").on_click(
                move |_, cx| {
                    list.update(cx, |view, cx| {
                        view.lsp.problems = true;
                        view.lsp.error_card = None;
                        cx.notify();
                    });
                },
            );
            let body = card(
                div()
                    .relative()
                    .child(
                        div()
                            .text_color(paint(self.colors.err, 1.0))
                            .child(escaped(&message)),
                    )
                    .child(
                        div()
                            .text_size(px(t::TEXT_STATUS))
                            .text_color(paint(self.colors.muted_foreground, 1.0))
                            .child(escaped(&source)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(t::SPACE_4))
                            .child(self.kit.build(SCREEN, quick, window, cx))
                            .child(self.kit.build(SCREEN, problems, window, cx)),
                    ),
                t::EDITOR_CARD_WIDTH,
                &self.colors,
            )
            .child(record.landmark("editor-error-card", slot));
            out.push(float(below, body.into_any_element()));
        } else {
            record.landmark_absent("editor-error-card", slot);
        }
        // Rename.
        if let Some(rename) = &self.lsp.rename {
            // Typed in while the code has the keyboard.
            let look = Look::new("ed-rename", SCREEN, Some(ids + RENAME_ID), &self.colors, record).typed_with(Some(self.focus.clone()));
            let field = Control::new(Kind::Field, ids + RENAME_ID, "Rename").group(RENAME_GROUP);
            let field = rename.text.clone().into_control(field, look, Self::field_tell(cx, |_| ()));
            let body = card(
                div()
                    .relative()
                    .child(self.kit.build(SCREEN, field, window, cx)),
                t::EDITOR_MENU_WIDTH,
                &self.colors,
            )
            .child(record.landmark("editor-rename", slot));
            out.push(float(below, body.into_any_element()));
        } else {
            record.landmark_absent("editor-rename", slot);
        }
        // Code actions.
        if let Some(actions) = self
            .lsp
            .actions
            .as_ref()
            .filter(|actions| !actions.items.is_empty())
        {
            let mut menu = div().relative();
            for (index, action) in actions.items.iter().enumerate().take(ACTION_ROWS) {
                let entity = cx.entity();
                let control = Control::new(
                    Kind::MenuItem,
                    ids + ACTION_IDS + index as u32,
                    escaped(&action.title),
                )
                .group(ACTIONS_GROUP)
                .on_click(move |_, cx| entity.update(cx, |view, cx| view.run_action(index, cx)));
                menu = menu.child(self.kit.build(SCREEN, control, window, cx));
            }
            let body = card(menu, t::EDITOR_MENU_WIDTH, &self.colors)
                .child(record.landmark("editor-code-actions", slot));
            out.push(float(below, body.into_any_element()));
        } else {
            record.landmark_absent("editor-code-actions", slot);
        }
        // The server's card, from the bar's chip.
        let tab = &self.tabs[self.active];
        if self.lsp.server_card && !self.lsp_state().is_empty() {
            let language = language_name(tab.editor.language());
            let (title, text) = match &tab.lsp.missing {
                Some((_, command)) => (
                    format!("No language server for {language}"),
                    format!(
                        "Boltty looked for {command} on PATH and did not find it. Install it and put it on PATH, \
                         or set its command in Settings > Editor."
                    ),
                ),
                None => (
                    format!("{language} language server"),
                    format!("The server is {}.", self.lsp_state()),
                ),
            };
            let mut fields = serde_json::Map::new();
            fields.insert("title".into(), json!(title));
            record.set_landmark_fields("editor-server-card", slot, fields);
            let again = cx.entity();
            let look =
                Control::new(Kind::ButtonSmall, ids + 22, "Look again").on_click(move |_, cx| {
                    again.update(cx, |view, cx| {
                        let index = view.active;
                        if view.tabs[index].lsp.missing.is_some() {
                            view.tabs[index].lsp.attached = false;
                            view.tabs[index].lsp.missing = None;
                            view.lsp_attach(cx);
                        }
                        cx.notify();
                    });
                });
            let settings = cx.entity();
            let open = Control::new(Kind::ButtonSmall, ids + 23, "Settings > Editor").on_click(
                move |_, cx| settings.update(cx, |_, cx| cx.emit(super::EditorEvent::OpenSettings)),
            );
            let body = card(
                div()
                    .relative()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(escaped(&title)),
                    )
                    .child(div().child(escaped(&text)))
                    .child(
                        div()
                            .flex()
                            .gap(px(t::SPACE_4))
                            .child(self.kit.build(SCREEN, look, window, cx))
                            .child(self.kit.build(SCREEN, open, window, cx)),
                    ),
                t::EDITOR_CARD_WIDTH,
                &self.colors,
            )
            .child(record.landmark_with_text("editor-server-card", slot, text));
            out.push(float(above, body.into_any_element()));
        } else {
            record.landmark_absent("editor-server-card", slot);
        }
        out
    }

    /// The planted fault `definition-peeks`: a second text area inside the first, as a peek view would be.
    pub(super) fn peek_view(&self) -> Option<AnyElement> {
        if !self.lsp.peek {
            return None;
        }
        Some(
            div()
                .absolute()
                .top(px(t::SPACE_24))
                .left(px(t::SPACE_24))
                .w(px(t::EDITOR_COMPLETION_WIDTH))
                .h(px(t::EDITOR_COMPLETION_WIDTH / 2.0))
                .bg(paint(self.colors.card, 1.0))
                .child(self.kit.record().landmark("editor-text", 900 + self.slot))
                .into_any_element(),
        )
    }

    /// The primary cursor's place in the window (the top left of its cell, logical px) and the line height, from the
    /// last frame's layout; None before the first layout or with the cursor off screen.
    pub(super) fn caret_point(&self) -> Option<(gpui::Point<gpui::Pixels>, f32)> {
        let layout = self.layout.get();
        let bounds = layout.bounds?;
        if layout.line <= 0.0 {
            return None;
        }
        let tab = &self.tabs[self.active];
        let rope = tab.editor.document().rope();
        let at = tab.editor.primary().min(rope.len_chars());
        let line = rope.char_to_line(at);
        if line < tab.top {
            return None;
        }
        // Counted in drawn lines, so folded ones take no room (the planted `fold-popup-counts-lines` counts them).
        let row = if self.faults.is("fold-popup-counts-lines") {
            line - tab.top
        } else {
            tab.folding
                .visible_index(line)
                .checked_sub(tab.folding.visible_index(tab.top))?
        };
        let content = super::line_content(&tab.editor, line);
        let drawn = super::DrawnLine::new(&content);
        let column = drawn.column(at - rope.line_to_char(line));
        let x = f32::from(bounds.origin.x) + t::EDITOR_TEXT_INSET + column as f32 * layout.advance;
        let y =
            f32::from(bounds.origin.y) + t::EDITOR_CODE_TOP + row as f32 * layout.line;
        if y > f32::from(bounds.origin.y + bounds.size.height) {
            return None;
        }
        Some((point(px(x), px(y)), layout.line))
    }

    /// A plain key that is the second of a Ctrl+K chord (Ctrl+K S saves all): taken, and the text it would type
    /// with it. True when it was taken.
    pub(super) fn lsp_plain_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if !self.lsp.k_chord {
            return false;
        }
        let taken = self.lsp_key(key, cx);
        if taken {
            self.lsp.swallow = Some(key.to_owned());
        }
        taken
    }

    fn lsp_key_enter(&mut self, cx: &mut Context<Self>) -> bool {
        let shown = match &self.lsp.completion {
            Some(completion) => shown_items(
                completion,
                self.faults.completion_unfiltered(),
                &self.tabs[self.active],
            ),
            None => return false,
        };
        let Some(completion) = &self.lsp.completion else {
            return false;
        };
        let Some(label) = shown.get(completion.selected).cloned() else {
            return false;
        };
        let start = completion.start;
        self.lsp.completion = None;
        let tab = &mut self.tabs[self.active];
        let at = tab.editor.primary();
        tab.editor.set_selections(&[(start, at)]);
        tab.editor.insert_text(&label);
        self.changed(cx);
        true
    }
}

/// The character where the word that ends at `at` in the tab's text starts, on its line.
fn word_start(tab: &super::Tab, at: usize) -> usize {
    let rope = tab.editor.document().rope();
    let line_start = rope.line_to_char(rope.char_to_line(at));
    let mut start = at;
    while start > line_start && rope.get_char(start - 1).is_some_and(is_word) {
        start -= 1;
    }
    start
}

/// The completion items as shown: those that start with the word typed so far (all of them under the planted fault
/// `completion-unfiltered`).
fn shown_items(completion: &Completion, unfiltered: bool, tab: &super::Tab) -> Vec<String> {
    let rope = tab.editor.document().rope();
    let at = tab.editor.primary().min(rope.len_chars());
    let typed = if completion.start <= at {
        rope.slice(completion.start..at).to_string()
    } else {
        String::new()
    };
    completion
        .items
        .iter()
        .filter(|label| unfiltered || (!typed.is_empty() && label.starts_with(&typed)))
        .cloned()
        .collect()
}
