//! The editor's language server client (docs/editor-plan section 5): one server process for a language and a
//! project root, spoken to over its stdin and stdout with the LSP base protocol.
//!
//! The server is started from its configured argv with no shell, in the root, in a process group of its own so that
//! stopping it stops what it started. Std threads only, no async runtime: a reader on stdout, a writer on stdin (so a
//! server that stops reading never blocks the caller), one keeping the last lines of stderr, one waiting for the
//! process, and a timer that stops the server 60 seconds (on the [`Clock`]) after its last file closed.
//!
//! The client holds each open file's text and version. Calls take byte offsets in that text; they are sent as
//! positions in the encoding the server agreed to (UTF-8 when it offers it, else UTF-16). An answer that arrives for
//! an older version of its file is dropped, and a new completion, hover or signature help cancels the one before it.
//! A server that crashes after it started is started again, up to 5 times in 3 minutes. A malformed message or one
//! over 32 MiB ends the session for good. Requests the server sends are answered without ever running a program or
//! touching a file: workspace edits and documents to show are declined here, and the editor asks for them itself.

mod faults;
pub mod position;
mod wire;

use std::{
    collections::{HashMap, VecDeque},
    io::{BufRead, BufReader, Write},
    ops::Range,
    os::unix::process::{CommandExt, ExitStatusExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, Weak,
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use faults::planted;
pub use position::Encoding;

/// The most diagnostics kept for one file; the rest of a larger report is dropped.
pub const MAX_DIAGNOSTICS: usize = 10_000;
/// Crashes within this long count towards the restart limit.
const CRASH_WINDOW: Duration = Duration::from_secs(180);
const MAX_CRASHES: usize = 5;
/// How long after its last file closes a server is asked to shut down, and when it is then signalled.
const IDLE_STOP: Duration = Duration::from_secs(60);
const TERM_AFTER: Duration = Duration::from_secs(2);
const KILL_AFTER: Duration = Duration::from_secs(5);
/// Lines of the server's stderr kept for "Show server log".
const LOG_LINES: usize = 200;
const METHOD_NOT_FOUND: i64 = -32601;

/// The time the client's stop timers read: the system's, or a manual one that moves only when told (the gates).
/// Clones share it.
#[derive(Clone, Debug)]
pub struct Clock(Arc<ClockKind>);

#[derive(Debug)]
enum ClockKind {
    System(Instant),
    Manual(Mutex<Duration>),
}

impl Clock {
    pub fn system() -> Self {
        Self(Arc::new(ClockKind::System(Instant::now())))
    }

    pub fn manual() -> Self {
        Self(Arc::new(ClockKind::Manual(Mutex::new(Duration::ZERO))))
    }

    /// Moves a manual clock on; a system clock ignores it.
    pub fn advance(&self, by: Duration) {
        if let ClockKind::Manual(now) = &*self.0 {
            *now.lock().unwrap() += by;
        }
    }

    /// The time since the clock was made.
    pub fn now(&self) -> Duration {
        match &*self.0 {
            ClockKind::System(start) => start.elapsed(),
            ClockKind::Manual(now) => *now.lock().unwrap(),
        }
    }
}

/// How to start a server: its program and arguments (no shell), the project root it serves, and the language id
/// its files are opened with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    pub argv: Vec<String>,
    pub root: PathBuf,
    pub language_id: String,
}

/// A place in a file, 0-based, as the server sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub line: u32,
    pub column: u32,
}

/// One diagnostic the server published, positions 0-based as it sent them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub start: (u32, u32),
    pub end: (u32, u32),
    /// 1 error, 2 warning, 3 information, 4 hint.
    pub severity: Option<u8>,
    pub message: String,
    pub source: Option<String>,
}

/// One text edit a server asks for, in a file it names, positions 0-based in the server's encoding as it sent them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEdit {
    pub path: PathBuf,
    pub start: (u32, u32),
    pub end: (u32, u32),
    pub new_text: String,
}

/// A code action the server offers: its title, the edits it makes and the command it runs, either or both.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeAction {
    pub title: String,
    pub edits: Vec<FileEdit>,
    /// The command and its arguments, sent back to the server with `workspace/executeCommand` (never run here).
    pub command: Option<(String, Vec<Value>)>,
}

/// The edits of a workspace edit, from its `changes` and its `documentChanges` text edits. File operations (create,
/// rename, delete) are left out: the editor never makes them for a server.
fn workspace_edits(edit: lsp_types::WorkspaceEdit) -> Vec<FileEdit> {
    let mut out = Vec::new();
    let mut push = |uri: &lsp_types::Uri, edit: &lsp_types::TextEdit| {
        if let Some(path) = uri_path(uri.as_str()) {
            out.push(FileEdit {
                path,
                start: (edit.range.start.line, edit.range.start.character),
                end: (edit.range.end.line, edit.range.end.character),
                new_text: edit.new_text.clone(),
            });
        }
    };
    if let Some(changes) = &edit.changes {
        for (uri, edits) in changes {
            for one in edits {
                push(uri, one);
            }
        }
    }
    if let Some(lsp_types::DocumentChanges::Edits(documents)) = &edit.document_changes {
        for document in documents {
            for one in &document.edits {
                if let lsp_types::OneOf::Left(plain) = one {
                    push(&document.text_document.uri, plain);
                }
            }
        }
    }
    out.sort_by(|a, b| (&a.path, a.start).cmp(&(&b.path, b.start)));
    out
}

/// What a request came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer<T> {
    Value(T),
    /// Cancelled by a newer request, refused by the server, or answered for an older version of the file.
    Dropped,
    /// No answer within the wait.
    NoAnswer,
    /// The session ended first, for this reason.
    Ended(String),
}

/// A request's answer to come.
pub struct Pending<T> {
    slot: Arc<Slot>,
    convert: Box<dyn Fn(Value) -> Option<T> + Send>,
}

impl<T> Pending<T> {
    /// Waits up to `timeout` for the answer.
    pub fn wait(&self, timeout: Duration) -> Answer<T> {
        let guard = self.slot.answer.lock().unwrap();
        let (mut guard, _) = self
            .slot
            .ready
            .wait_timeout_while(guard, timeout, |answer| answer.is_none())
            .unwrap();
        match guard.take() {
            None => Answer::NoAnswer,
            Some(Raw::Value(value)) => (self.convert)(value).map_or(Answer::Dropped, Answer::Value),
            Some(Raw::Dropped) => Answer::Dropped,
            Some(Raw::Ended(reason)) => Answer::Ended(reason),
        }
    }
}

#[derive(Default)]
struct Slot {
    answer: Mutex<Option<Raw>>,
    ready: Condvar,
}

impl Slot {
    fn set(&self, raw: Raw) {
        let mut answer = self.answer.lock().unwrap();
        if answer.is_none() {
            *answer = Some(raw);
        }
        self.ready.notify_all();
    }
}

enum Raw {
    Value(Value),
    Dropped,
    Ended(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Initialize,
    Shutdown,
    Completion,
    Hover,
    Definition,
    SignatureHelp,
    Formatting,
    Rename,
    CodeAction,
    ExecuteCommand,
}

impl Kind {
    /// A newer request of these kinds cancels the one before it: only the latest is still wanted.
    fn latest_only(self) -> bool {
        matches!(self, Kind::Completion | Kind::Hover | Kind::SignatureHelp)
    }
}

/// A request sent and not yet answered.
struct Waiting {
    kind: Kind,
    /// The file and its version when asked: an answer for another version is dropped.
    file: Option<(PathBuf, i32)>,
    slot: Arc<Slot>,
}

struct Document {
    text: String,
    version: i32,
}

/// A stop under way after the last file closed: when `shutdown` was sent, and what has been done since.
struct Stopping {
    since: Duration,
    exit_sent: bool,
    termed: bool,
    killed: bool,
}

struct Session {
    generation: u64,
    writer: Option<Sender<Vec<u8>>>,
    pid: Option<u32>,
    /// The waiter has seen the process end, so its pid may belong to another process now.
    exited: bool,
    ready: bool,
}

struct Inner {
    config: ServerConfig,
    clock: Clock,
    session: Session,
    /// Why the client stopped for good; None while it runs or will start again.
    ended: Option<String>,
    states: Vec<String>,
    encoding: Encoding,
    /// What the running server said it offers in its initialize answer (`capabilities`); null before it answered.
    capabilities: Value,
    next_id: i64,
    waiting: HashMap<i64, Waiting>,
    documents: HashMap<PathBuf, Document>,
    diagnostics: HashMap<PathBuf, Vec<Diagnostic>>,
    /// +1 for every diagnostics report, so a view redraws only when there is a new one.
    diagnostics_revision: u64,
    progress: u64,
    crashes: Vec<Duration>,
    /// How many crashes within the crash window stop the server for good (`lsp_restarts`, at least 1).
    most_crashes: usize,
    idle_since: Option<Duration>,
    stopping: Option<Stopping>,
    log: VecDeque<String>,
    before_exec: Option<fn()>,
}

struct Shared {
    inner: Mutex<Inner>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// A language server and the files open in it.
pub struct Client {
    shared: Arc<Shared>,
}

impl Client {
    /// Starts the server and returns at once; [`Client::wait_ready`] waits for it to be initialized.
    pub fn start(config: ServerConfig, clock: Clock) -> Self {
        Self::start_with_before_exec(config, clock, None)
    }

    /// As [`Client::start`], running `before_exec` in the child process before `exec`.
    pub fn start_with_before_exec(
        config: ServerConfig,
        clock: Clock,
        before_exec: Option<fn()>,
    ) -> Self {
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                config,
                clock,
                session: Session {
                    generation: 0,
                    writer: None,
                    pid: None,
                    exited: true,
                    ready: false,
                },
                ended: None,
                states: Vec::new(),
                encoding: Encoding::Utf16,
                capabilities: Value::Null,
                next_id: 0,
                waiting: HashMap::new(),
                documents: HashMap::new(),
                diagnostics: HashMap::new(),
                diagnostics_revision: 0,
                progress: 0,
                crashes: Vec::new(),
                most_crashes: MAX_CRASHES,
                idle_since: None,
                stopping: None,
                log: VecDeque::new(),
                before_exec,
            }),
            changed: Condvar::new(),
        });
        spawn(&shared, &mut shared.lock());
        let weak = Arc::downgrade(&shared);
        thread::Builder::new()
            .name("lsp-timer".into())
            .spawn(move || timer(&weak))
            .expect("starting the language server timer");
        Self { shared }
    }

    /// Waits until the server answered `initialize` and was sent `initialized`, or the session ended (its reason).
    pub fn wait_ready(&self, timeout: Duration) -> Result<(), String> {
        let inner = self.shared.lock();
        let (inner, _) = self
            .shared
            .changed
            .wait_timeout_while(inner, timeout, |inner| {
                !inner.session.ready && inner.ended.is_none()
            })
            .unwrap();
        if inner.session.ready {
            Ok(())
        } else {
            Err(inner
                .ended
                .clone()
                .unwrap_or_else(|| "the server has not started yet".to_owned()))
        }
    }

    /// The state now: "starting", "running", "stopping", "stopped", or why it ended.
    pub fn state(&self) -> String {
        self.shared
            .lock()
            .states
            .last()
            .cloned()
            .unwrap_or_default()
    }

    /// Every state so far, in order.
    pub fn states(&self) -> Vec<String> {
        self.shared.lock().states.clone()
    }

    /// The running server's pid, which is also its process group.
    pub fn server_pid(&self) -> Option<u32> {
        let inner = self.shared.lock();
        inner.session.pid.filter(|_| !inner.session.exited)
    }

    /// The last lines the server wrote to stderr.
    pub fn log(&self) -> Vec<String> {
        self.shared.lock().log.iter().cloned().collect()
    }

    /// Opens a file with its text (version 1). A server stopped after its files closed starts again.
    pub fn open(&self, path: &Path, text: &str) {
        let mut inner = self.shared.lock();
        inner.idle_since = None;
        if inner.ended.as_deref() == Some("stopped") {
            inner.ended = None;
            inner.crashes.clear();
            spawn(&self.shared, &mut inner);
        }
        inner.documents.insert(
            path.to_path_buf(),
            Document {
                text: text.to_owned(),
                version: 1,
            },
        );
        if inner.session.ready {
            let message = did_open(&inner, path);
            send(&inner, &message);
        }
    }

    /// Replaces `range` (bytes) of an open file's text with `new`, sent as one incremental change.
    pub fn change(&self, path: &Path, range: Range<usize>, new: &str) {
        let mut inner = self.shared.lock();
        let encoding = inner.encoding;
        let Some(document) = inner.documents.get_mut(path) else {
            return;
        };
        let end = range.end.min(document.text.len());
        let start = range.start.min(end);
        if !document.text.is_char_boundary(start) || !document.text.is_char_boundary(end) {
            return;
        }
        let from = position::to_lsp(&document.text, start, encoding);
        let to = position::to_lsp(&document.text, end, encoding);
        document.text.replace_range(start..end, new);
        document.version += 1;
        let change = if planted("lsp-full-sync") {
            json!({"text": document.text})
        } else {
            json!({"range": range_json(from, to), "text": new})
        };
        let message = json!({"jsonrpc": "2.0", "method": "textDocument/didChange", "params": {
            "textDocument": {"uri": file_uri(path), "version": document.version},
            "contentChanges": [change],
        }});
        if inner.session.ready {
            send(&inner, &message);
        }
    }

    /// Closes a file; 60 seconds after the last one closes the server is stopped.
    pub fn close(&self, path: &Path) {
        let mut inner = self.shared.lock();
        if inner.documents.remove(path).is_none() {
            return;
        }
        if inner.session.ready {
            let message = json!({"jsonrpc": "2.0", "method": "textDocument/didClose",
                "params": {"textDocument": {"uri": file_uri(path)}}});
            send(&inner, &message);
        }
        if inner.documents.is_empty() {
            inner.idle_since = Some(inner.clock.now());
        }
    }

    /// The completion labels at byte `at`.
    pub fn completion(&self, path: &Path, at: usize) -> Pending<Vec<String>> {
        self.at(
            Kind::Completion,
            "textDocument/completion",
            path,
            at,
            json!({}),
            |value| {
                let response: lsp_types::CompletionResponse = serde_json::from_value(value).ok()?;
                let items = match response {
                    lsp_types::CompletionResponse::Array(items) => items,
                    lsp_types::CompletionResponse::List(list) => list.items,
                };
                let mut labels: Vec<String> = items.into_iter().map(|item| item.label).collect();
                if planted("lsp-drop-last-item") {
                    labels.pop();
                }
                Some(labels)
            },
        )
    }

    /// The hover's text (Markdown) at byte `at`.
    pub fn hover(&self, path: &Path, at: usize) -> Pending<String> {
        self.at(
            Kind::Hover,
            "textDocument/hover",
            path,
            at,
            json!({}),
            |value| {
                if value.is_null() {
                    return Some(String::new());
                }
                let hover: lsp_types::Hover = serde_json::from_value(value).ok()?;
                let marked = |marked: lsp_types::MarkedString| match marked {
                    lsp_types::MarkedString::String(text) => text,
                    lsp_types::MarkedString::LanguageString(code) => {
                        format!("```{}\n{}\n```", code.language, code.value)
                    }
                };
                Some(match hover.contents {
                    lsp_types::HoverContents::Markup(markup) => markup.value,
                    lsp_types::HoverContents::Scalar(one) => marked(one),
                    lsp_types::HoverContents::Array(many) => many
                        .into_iter()
                        .map(marked)
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                })
            },
        )
    }

    /// Where the symbol at byte `at` is defined.
    pub fn definition(&self, path: &Path, at: usize) -> Pending<Vec<Location>> {
        self.at(
            Kind::Definition,
            "textDocument/definition",
            path,
            at,
            json!({}),
            |value| {
                if value.is_null() {
                    return Some(Vec::new());
                }
                let response: lsp_types::GotoDefinitionResponse =
                    serde_json::from_value(value).ok()?;
                let place = |uri: &lsp_types::Uri, position: lsp_types::Position| {
                    uri_path(uri.as_str()).map(|path| Location {
                        path,
                        line: position.line,
                        column: position.character,
                    })
                };
                Some(match response {
                    lsp_types::GotoDefinitionResponse::Scalar(one) => {
                        place(&one.uri, one.range.start).into_iter().collect()
                    }
                    lsp_types::GotoDefinitionResponse::Array(many) => many
                        .iter()
                        .filter_map(|one| place(&one.uri, one.range.start))
                        .collect(),
                    lsp_types::GotoDefinitionResponse::Link(links) => links
                        .iter()
                        .filter_map(|link| {
                            place(&link.target_uri, link.target_selection_range.start)
                        })
                        .collect(),
                })
            },
        )
    }

    /// The active signature's label and its active parameter at byte `at`.
    pub fn signature_help(&self, path: &Path, at: usize) -> Pending<(String, u32)> {
        self.at(
            Kind::SignatureHelp,
            "textDocument/signatureHelp",
            path,
            at,
            json!({}),
            |value| {
                let help: lsp_types::SignatureHelp = serde_json::from_value(value).ok()?;
                let index = help.active_signature.unwrap_or(0) as usize;
                let signature = help.signatures.get(index).or(help.signatures.first())?;
                let active = signature
                    .active_parameter
                    .or(help.active_parameter)
                    .unwrap_or(0);
                Some((signature.label.clone(), active))
            },
        )
    }

    /// The edits that format the whole file, as byte ranges of the text it has now and their new text.
    pub fn formatting(&self, path: &Path) -> Pending<Vec<(Range<usize>, String)>> {
        let inner = self.shared.lock();
        let text = inner
            .documents
            .get(path)
            .map(|document| document.text.clone())
            .unwrap_or_default();
        let encoding = inner.encoding;
        drop(inner);
        let params = json!({"textDocument": {"uri": file_uri(path)},
            "options": {"tabSize": 4, "insertSpaces": true}});
        self.request(
            Kind::Formatting,
            "textDocument/formatting",
            Some(path),
            params,
            move |value| {
                if value.is_null() {
                    return Some(Vec::new());
                }
                let edits: Vec<lsp_types::TextEdit> = serde_json::from_value(value).ok()?;
                let offset = |p: lsp_types::Position| {
                    position::from_lsp(&text, p.line, p.character, encoding)
                };
                Some(
                    edits
                        .into_iter()
                        .map(|edit| {
                            (
                                offset(edit.range.start)..offset(edit.range.end),
                                edit.new_text,
                            )
                        })
                        .collect(),
                )
            },
        )
    }

    /// The diagnostics kept for a file.
    pub fn diagnostics(&self, path: &Path) -> Vec<Diagnostic> {
        self.shared
            .lock()
            .diagnostics
            .get(path)
            .cloned()
            .unwrap_or_default()
    }

    /// The config's `lsp_restarts`: the server is left stopped after this many crashes within the crash window (one
    /// at least: with 0 the first crash stops it). The default is 5.
    pub fn set_restarts(&self, restarts: u32) {
        self.shared.lock().most_crashes = (restarts as usize).max(1);
    }

    /// The position encoding the server agreed to.
    pub fn encoding(&self) -> Encoding {
        self.shared.lock().encoding
    }

    /// Whether the running server offers `provider` (a server capability such as `definitionProvider`): true when its
    /// initialize answer gives it as `true` or as an options object, false before it answered or when it does not.
    pub fn offers(&self, provider: &str) -> bool {
        match self.shared.lock().capabilities.get(provider) {
            Some(Value::Bool(offered)) => *offered,
            Some(Value::Object(_)) => true,
            _ => false,
        }
    }

    /// +1 for every diagnostics report the server sent.
    pub fn diagnostics_revision(&self) -> u64 {
        self.shared.lock().diagnostics_revision
    }

    /// The edits that rename the symbol at byte `at` to `new_name`, in every file the server names.
    pub fn rename(&self, path: &Path, at: usize, new_name: &str) -> Pending<Vec<FileEdit>> {
        self.at(
            Kind::Rename,
            "textDocument/rename",
            path,
            at,
            json!({"newName": new_name}),
            |value| {
                if value.is_null() {
                    return Some(Vec::new());
                }
                let edit: lsp_types::WorkspaceEdit = serde_json::from_value(value).ok()?;
                Some(workspace_edits(edit))
            },
        )
    }

    /// The code actions for bytes `range` of a file.
    pub fn code_actions(&self, path: &Path, range: Range<usize>) -> Pending<Vec<CodeAction>> {
        let inner = self.shared.lock();
        let (from, to) = inner.documents.get(path).map_or(((0, 0), (0, 0)), |document| {
            (
                position::to_lsp(&document.text, range.start, inner.encoding),
                position::to_lsp(&document.text, range.end, inner.encoding),
            )
        });
        drop(inner);
        let params = json!({"textDocument": {"uri": file_uri(path)}, "range": range_json(from, to),
            "context": {"diagnostics": []}});
        self.request(
            Kind::CodeAction,
            "textDocument/codeAction",
            Some(path),
            params,
            |value| {
                if value.is_null() {
                    return Some(Vec::new());
                }
                let response: lsp_types::CodeActionResponse = serde_json::from_value(value).ok()?;
                Some(
                    response
                        .into_iter()
                        .map(|one| match one {
                            lsp_types::CodeActionOrCommand::Command(command) => CodeAction {
                                title: command.title,
                                edits: Vec::new(),
                                command: Some((command.command, command.arguments.unwrap_or_default())),
                            },
                            lsp_types::CodeActionOrCommand::CodeAction(action) => CodeAction {
                                title: action.title,
                                edits: action.edit.map(workspace_edits).unwrap_or_default(),
                                command: action
                                    .command
                                    .map(|command| (command.command, command.arguments.unwrap_or_default())),
                            },
                        })
                        .collect(),
                )
            },
        )
    }

    /// Sends a command back to the server to run (`workspace/executeCommand`); Boltty never runs it itself.
    pub fn execute_command(&self, command: &str, arguments: Vec<Value>) -> Pending<()> {
        let params = json!({"command": command, "arguments": arguments});
        self.request(Kind::ExecuteCommand, "workspace/executeCommand", None, params, |_| Some(()))
    }

    /// How many `$/progress` notifications were handled.
    pub fn progress_handled(&self) -> u64 {
        self.shared.lock().progress
    }

    /// A request about byte `at` of an open file.
    fn at<T: 'static>(
        &self,
        kind: Kind,
        method: &str,
        path: &Path,
        at: usize,
        extra: Value,
        convert: impl Fn(Value) -> Option<T> + Send + 'static,
    ) -> Pending<T> {
        let inner = self.shared.lock();
        let (line, character) = inner.documents.get(path).map_or((0, 0), |document| {
            position::to_lsp(&document.text, at, inner.encoding)
        });
        drop(inner);
        let mut params = json!({"textDocument": {"uri": file_uri(path)},
            "position": {"line": line, "character": character}});
        if let (Value::Object(fields), Value::Object(more)) = (&mut params, extra) {
            fields.extend(more);
        }
        self.request(kind, method, Some(path), params, convert)
    }

    fn request<T: 'static>(
        &self,
        kind: Kind,
        method: &str,
        path: Option<&Path>,
        params: Value,
        convert: impl Fn(Value) -> Option<T> + Send + 'static,
    ) -> Pending<T> {
        let slot = Arc::new(Slot::default());
        let pending = Pending {
            slot: Arc::clone(&slot),
            convert: Box::new(convert),
        };
        let mut inner = self.shared.lock();
        if let Some(reason) = inner.ended.clone() {
            slot.set(Raw::Ended(reason));
            return pending;
        }
        if kind.latest_only() && !planted("lsp-no-cancel") {
            let older: Vec<i64> = inner
                .waiting
                .iter()
                .filter(|(_, waiting)| waiting.kind == kind)
                .map(|(id, _)| *id)
                .collect();
            for id in older {
                if let Some(waiting) = inner.waiting.remove(&id) {
                    waiting.slot.set(Raw::Dropped);
                    send(
                        &inner,
                        &json!({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": id}}),
                    );
                }
            }
        }
        let file = path.map(|path| {
            let version = inner
                .documents
                .get(path)
                .map_or(0, |document| document.version);
            (path.to_path_buf(), version)
        });
        let id = request_id(&mut inner);
        inner.waiting.insert(id, Waiting { kind, file, slot });
        send(
            &inner,
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        );
        pending
    }
}

impl Drop for Client {
    /// Stops the server: its stdin closes and its process group is sent SIGTERM, then SIGKILL 2 seconds on.
    fn drop(&mut self) {
        let mut inner = self.shared.lock();
        inner.ended.get_or_insert_with(|| "closed".to_owned());
        inner.session.writer = None;
        let generation = inner.session.generation;
        if !inner.session.exited
            && let Some(pid) = inner.session.pid
        {
            signal(pid, libc::SIGTERM);
        }
        drop(inner);
        let shared = Arc::clone(&self.shared);
        thread::spawn(move || {
            thread::sleep(TERM_AFTER);
            let inner = shared.lock();
            if inner.session.generation == generation
                && !inner.session.exited
                && let Some(pid) = inner.session.pid
            {
                signal(pid, libc::SIGKILL);
            }
        });
    }
}

fn request_id(inner: &mut Inner) -> i64 {
    inner.next_id += 1;
    inner.next_id
}

/// Queues a message for the server's stdin; nothing when no server runs.
fn send(inner: &Inner, message: &Value) {
    if let Some(writer) = &inner.session.writer {
        let _ = writer.send(wire::frame(message));
    }
}

/// Signals the server's process group (only the server itself under the `lsp-leak` fault).
fn signal(pid: u32, signal: i32) {
    let Ok(pid) = i32::try_from(pid) else { return };
    // SAFETY: plain signal calls on a process group the client started; the waiter has not reaped it yet.
    unsafe {
        if planted("lsp-leak") {
            libc::kill(pid, signal);
        } else {
            libc::killpg(pid, signal);
        }
    }
}

/// Starts a server process and its threads, and sends `initialize`.
fn spawn(shared: &Arc<Shared>, inner: &mut Inner) {
    inner.session.generation += 1;
    let generation = inner.session.generation;
    inner.session.ready = false;
    inner.capabilities = Value::Null;
    inner.session.writer = None;
    inner.session.pid = None;
    inner.session.exited = true;
    inner.stopping = None;
    inner.states.push("starting".to_owned());
    let argv = &inner.config.argv;
    let mut command = if planted("lsp-via-shell") {
        let mut command = Command::new("sh");
        command.arg("-c").arg(argv.join(" "));
        command
    } else {
        let mut command = Command::new(argv.first().map_or("", String::as_str));
        command.args(argv.iter().skip(1));
        command
    };
    command
        .current_dir(&inner.config.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    if let Some(hook) = inner.before_exec {
        // SAFETY: caller supplies an async-signal-safe hook (e.g. restoring RLIMIT_NOFILE).
        unsafe {
            command.pre_exec(move || {
                hook();
                Ok(())
            });
        }
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let program = argv.first().cloned().unwrap_or_default();
            let reason = format!("could not start {program}: {error}");
            inner.states.push(reason.clone());
            inner.ended = Some(reason);
            shared.changed.notify_all();
            return;
        }
    };
    inner.session.pid = Some(child.id());
    inner.session.exited = false;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (writer, queue) = mpsc::channel::<Vec<u8>>();
    inner.session.writer = Some(writer);
    if let Some(mut stdin) = stdin {
        thread::spawn(move || {
            for frame in queue {
                if stdin
                    .write_all(&frame)
                    .and_then(|()| stdin.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
    }
    if let Some(stdout) = stdout {
        let shared = Arc::clone(shared);
        thread::spawn(move || read_messages(&shared, generation, BufReader::new(stdout)));
    }
    if let Some(stderr) = stderr {
        let shared = Arc::clone(shared);
        thread::spawn(move || {
            for line in BufReader::new(stderr).lines() {
                let Ok(line) = line else { break };
                let mut inner = shared.lock();
                if inner.log.len() == LOG_LINES {
                    inner.log.pop_front();
                }
                inner.log.push_back(line);
            }
        });
    }
    {
        let shared = Arc::clone(shared);
        thread::spawn(move || wait_for(&shared, generation, child));
    }
    let root = inner.config.root.clone();
    let name = root.file_name().map_or_else(
        || "root".to_owned(),
        |name| name.to_string_lossy().into_owned(),
    );
    let mut capabilities = json!({
        "textDocument": {
            "synchronization": {"didSave": false},
            "completion": {"completionItem": {"snippetSupport": true}},
            "hover": {"contentFormat": ["markdown", "plaintext"]},
            "signatureHelp": {"signatureInformation": {"parameterInformation": {"labelOffsetSupport": true}}},
            "definition": {"linkSupport": true},
            "formatting": {},
            "publishDiagnostics": {},
        },
        "window": {"workDoneProgress": true},
    });
    if !planted("lsp-no-encoding") {
        capabilities["general"] = json!({"positionEncodings": ["utf-8", "utf-16"]});
    }
    let id = request_id(inner);
    let slot = Arc::new(Slot::default());
    inner.waiting.insert(
        id,
        Waiting {
            kind: Kind::Initialize,
            file: None,
            slot,
        },
    );
    send(
        inner,
        &json!({"jsonrpc": "2.0", "id": id, "method": "initialize", "params": {
            "processId": std::process::id(),
            "clientInfo": {"name": "Boltty"},
            "rootUri": file_uri(&root),
            "workspaceFolders": [{"uri": file_uri(&root), "name": name}],
            "capabilities": capabilities,
        }}),
    );
    shared.changed.notify_all();
}

/// The reader thread: every message from the server, until it closes stdout or sends something malformed.
fn read_messages(shared: &Arc<Shared>, generation: u64, mut input: impl BufRead) {
    loop {
        let read = wire::read(&mut input);
        let mut inner = shared.lock();
        if inner.session.generation != generation {
            return;
        }
        match read {
            Ok(message) => handle(shared, &mut inner, &message),
            Err(wire::End::Closed) => return,
            Err(end) => {
                let reason = if end == wire::End::TooBig {
                    "sent a message over 32 MiB"
                } else {
                    "sent a malformed message"
                };
                inner.states.push(reason.to_owned());
                inner.ended = Some(reason.to_owned());
                fail_waiting(&mut inner, reason);
                inner.session.writer = None;
                if !inner.session.exited
                    && let Some(pid) = inner.session.pid
                {
                    signal(pid, libc::SIGKILL);
                }
                shared.changed.notify_all();
                return;
            }
        }
    }
}

/// Every waiting request ends with `reason`.
fn fail_waiting(inner: &mut Inner, reason: &str) {
    for (_, waiting) in inner.waiting.drain() {
        waiting.slot.set(Raw::Ended(reason.to_owned()));
    }
}

fn handle(shared: &Shared, inner: &mut Inner, message: &Value) {
    let method = message.get("method").and_then(Value::as_str);
    let id = message.get("id");
    match (method, id) {
        (None, Some(id)) => answer(shared, inner, id, message),
        (Some(method), Some(id)) => {
            let reply = server_request(method);
            let message = match reply {
                Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                Err(text) => json!({"jsonrpc": "2.0", "id": id,
                    "error": {"code": METHOD_NOT_FOUND, "message": text}}),
            };
            send(inner, &message);
        }
        (Some(method), None) => notification(inner, method, message.get("params")),
        (None, None) => {}
    }
}

/// The answer to a request the server sent. None of them runs a program or touches a file here.
fn server_request(method: &str) -> Result<Value, String> {
    match method {
        "window/workDoneProgress/create"
        | "client/registerCapability"
        | "client/unregisterCapability" => Ok(Value::Null),
        "workspace/configuration" => Ok(json!([])),
        "workspace/workspaceFolders" => Ok(Value::Null),
        "workspace/applyEdit" => Ok(json!({"applied": false,
            "failureReason": "Boltty applies edits only from requests it made itself"})),
        "window/showDocument" => Ok(json!({"success": false})),
        "window/showMessageRequest" => Ok(Value::Null),
        _ => Err(format!("{method} is not handled")),
    }
}

fn notification(inner: &mut Inner, method: &str, params: Option<&Value>) {
    match method {
        "$/progress" => inner.progress += 1,
        "textDocument/publishDiagnostics" => {
            let Some(params) = params else { return };
            let Some(path) = params.get("uri").and_then(Value::as_str).and_then(uri_path) else {
                return;
            };
            let all = params
                .get("diagnostics")
                .and_then(Value::as_array)
                .map_or(&[][..], Vec::as_slice);
            let keep = if planted("lsp-keep-all") {
                all.len()
            } else {
                all.len().min(MAX_DIAGNOSTICS)
            };
            let kept = all[..keep]
                .iter()
                .filter_map(|one| serde_json::from_value::<lsp_types::Diagnostic>(one.clone()).ok())
                .map(|one| Diagnostic {
                    start: (one.range.start.line, one.range.start.character),
                    end: (one.range.end.line, one.range.end.character),
                    severity: one.severity.and_then(severity_number),
                    message: one.message,
                    source: one.source,
                })
                .collect();
            inner.diagnostics.insert(path, kept);
            inner.diagnostics_revision += 1;
        }
        _ => {}
    }
}

fn severity_number(severity: lsp_types::DiagnosticSeverity) -> Option<u8> {
    [
        lsp_types::DiagnosticSeverity::ERROR,
        lsp_types::DiagnosticSeverity::WARNING,
        lsp_types::DiagnosticSeverity::INFORMATION,
        lsp_types::DiagnosticSeverity::HINT,
    ]
    .iter()
    .position(|known| *known == severity)
    .and_then(|index| u8::try_from(index + 1).ok())
}

/// A response to one of the client's requests.
fn answer(shared: &Shared, inner: &mut Inner, id: &Value, message: &Value) {
    let Some(id) = id.as_i64() else { return };
    let Some(waiting) = inner.waiting.remove(&id) else {
        return;
    };
    match waiting.kind {
        Kind::Initialize => {
            let result = message.get("result").cloned().unwrap_or(Value::Null);
            let offered = result
                .pointer("/capabilities/positionEncoding")
                .and_then(Value::as_str);
            inner.encoding = if offered == Some("utf-8") {
                Encoding::Utf8
            } else {
                Encoding::Utf16
            };
            inner.capabilities = result.get("capabilities").cloned().unwrap_or(Value::Null);
            inner.session.ready = true;
            inner.states.push("running".to_owned());
            send(
                inner,
                &json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
            );
            let paths: Vec<PathBuf> = inner.documents.keys().cloned().collect();
            for path in paths {
                let message = did_open(inner, &path);
                send(inner, &message);
            }
            shared.changed.notify_all();
        }
        Kind::Shutdown => {
            if let Some(stopping) = &mut inner.stopping
                && !stopping.exit_sent
            {
                stopping.exit_sent = true;
                send(inner, &json!({"jsonrpc": "2.0", "method": "exit"}));
            }
        }
        _ => {
            let current = waiting.file.as_ref().is_none_or(|(path, version)| {
                inner
                    .documents
                    .get(path)
                    .is_some_and(|d| d.version == *version)
            });
            match message.get("result") {
                Some(result) if current && message.get("error").is_none() => {
                    waiting.slot.set(Raw::Value(result.clone()));
                }
                // Cancelled (error -32800), refused, or for an older version of the file.
                _ => waiting.slot.set(Raw::Dropped),
            }
        }
    }
}

fn did_open(inner: &Inner, path: &Path) -> Value {
    let document = &inner.documents[path];
    json!({"jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {"textDocument": {
        "uri": file_uri(path), "languageId": inner.config.language_id,
        "version": document.version, "text": document.text,
    }}})
}

/// The waiter thread: the process ended. A server that crashed after starting is started again, up to 5 times in
/// 3 minutes.
fn wait_for(shared: &Arc<Shared>, generation: u64, mut child: Child) {
    let status = child.wait();
    let mut inner = shared.lock();
    if inner.session.generation != generation {
        return;
    }
    inner.session.exited = true;
    inner.session.writer = None;
    let was_ready = inner.session.ready;
    inner.session.ready = false;
    inner.capabilities = Value::Null;
    if let Some(reason) = inner.ended.clone() {
        fail_waiting(&mut inner, &reason);
        shared.changed.notify_all();
        return;
    }
    if inner.stopping.is_some() {
        inner.stopping = None;
        inner.states.push("stopped".to_owned());
        inner.ended = Some("stopped".to_owned());
        fail_waiting(&mut inner, "stopped");
        shared.changed.notify_all();
        return;
    }
    let how = status.map_or_else(
        |error| format!("could not be waited for: {error}"),
        describe,
    );
    inner.states.push(how.clone());
    fail_waiting(&mut inner, &how);
    if !was_ready {
        let reason = format!("stopped while starting ({how})");
        inner.states.push(reason.clone());
        inner.ended = Some(reason);
        shared.changed.notify_all();
        return;
    }
    let now = inner.clock.now();
    inner
        .crashes
        .retain(|at| now.saturating_sub(*at) < CRASH_WINDOW);
    inner.crashes.push(now);
    if inner.crashes.len() >= inner.most_crashes && !planted("lsp-restart-forever") {
        let most = inner.most_crashes;
        let reason = format!("stopped after {most} crash{}", if most == 1 { "" } else { "es" });
        inner.states.push(reason.clone());
        inner.ended = Some(reason);
        shared.changed.notify_all();
        return;
    }
    spawn(shared, &mut inner);
}

fn describe(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exited (status {code})"),
        (None, Some(signal)) => format!("killed by signal {signal}"),
        (None, None) => "exited".to_owned(),
    }
}

/// The timer thread: stops the server 60 seconds after its last file closed: `shutdown` and `exit`, SIGTERM at
/// 2 seconds and SIGKILL at 5 seconds to its process group.
fn timer(shared: &Weak<Shared>) {
    loop {
        thread::sleep(Duration::from_millis(20));
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let mut inner = shared.lock();
        if inner.ended.is_some() || inner.session.exited {
            continue;
        }
        let now = inner.clock.now();
        if inner.stopping.is_none() {
            let idle = inner
                .idle_since
                .is_some_and(|since| now.saturating_sub(since) >= IDLE_STOP);
            if idle && inner.documents.is_empty() && inner.session.ready {
                inner.idle_since = None;
                inner.states.push("stopping".to_owned());
                inner.stopping = Some(Stopping {
                    since: now,
                    exit_sent: false,
                    termed: false,
                    killed: false,
                });
                let id = request_id(&mut inner);
                inner.waiting.insert(
                    id,
                    Waiting {
                        kind: Kind::Shutdown,
                        file: None,
                        slot: Arc::default(),
                    },
                );
                send(
                    &inner,
                    &json!({"jsonrpc": "2.0", "id": id, "method": "shutdown"}),
                );
            }
            continue;
        }
        let pid = inner.session.pid;
        let Some(stopping) = inner.stopping.as_mut() else {
            continue;
        };
        let elapsed = now.saturating_sub(stopping.since);
        let exit = elapsed >= TERM_AFTER && !stopping.exit_sent;
        let term = elapsed >= TERM_AFTER && !stopping.termed;
        let kill = elapsed >= KILL_AFTER && !stopping.killed;
        stopping.exit_sent |= exit;
        stopping.termed |= term;
        stopping.killed |= kill;
        if exit {
            send(&inner, &json!({"jsonrpc": "2.0", "method": "exit"}));
        }
        drop(inner);
        let Some(pid) = pid else { continue };
        if term {
            // Let the writer pass `exit` on before the signal.
            thread::sleep(Duration::from_millis(20));
            signal(pid, libc::SIGTERM);
        }
        if kill {
            signal(pid, libc::SIGKILL);
        }
    }
}

fn range_json(from: (u32, u32), to: (u32, u32)) -> Value {
    json!({"start": {"line": from.0, "character": from.1}, "end": {"line": to.0, "character": to.1}})
}

/// A `file://` URI for a path, every byte but the unreserved ones and `/` percent-encoded.
pub fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The path of a `file://` URI (an empty or `localhost` host), percent-decoded; None for anything else.
pub fn uri_path(uri: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_and_its_uri_round_trip() {
        let path = Path::new("/tmp/a b/ü.rs");
        assert_eq!(file_uri(path), "file:///tmp/a%20b/%C3%BC.rs");
        assert_eq!(uri_path(&file_uri(path)).as_deref(), Some(path));
        assert_eq!(uri_path("file://evil.example/etc/passwd"), None);
    }
}
