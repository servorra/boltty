//! Boltty's client for the Agent Client Protocol (ACP): it starts a coding agent as a child process, speaks JSON-RPC
//! with it over the child's stdin and stdout, and keeps what the agent reports as a transcript of
//! [`boltty_transcript::Entry`] values.
//!
//! The client offers the agent nothing of the machine: the capabilities it announces (`fs.readTextFile`,
//! `fs.writeTextFile`, `terminal`) are all false, and a request for any of them is refused with JSON-RPC error
//! -32601. The agent uses its own tools; the client draws what it reports and passes on the user's answers to its
//! permission requests. A permission request is never answered by the client itself, except with `cancelled` when
//! the turn is cancelled, as the protocol asks.
//!
//! No async runtime is involved. Each agent has three threads: one reads the child's stdout into a channel (and ends
//! the session on a line that is not JSON), one writes to its stdin, and one drives the protocol connection with
//! `futures::executor::block_on`.
use std::any::Any;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command as Process, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema::{
    CancelNotification, ClientCapabilities, ContentBlock, FileSystemCapabilities,
    InitializeRequest, NewSessionRequest, PromptRequest, ReadTextFileRequest, ReadTextFileResponse,
    RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionId, SessionNotification, StopReason as AcpStopReason,
    TextContent,
};
use agent_client_protocol::v1::{ConnectionTo, Responder};
use agent_client_protocol::{Agent, Lines};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::future::Either;
use futures::{StreamExt, pin_mut};

pub use boltty_transcript as transcript;
use boltty_transcript::{Entry, PermissionState};

mod diff;
mod update;

/// How long an agent may keep running after it closed its stdout before it is killed.
const EXIT_GRACE: Duration = Duration::from_secs(2);

/// A running agent session: the child process, its protocol connection and its transcript.
pub struct Client {
    shared: Arc<Shared>,
    commands: UnboundedSender<Command>,
    child: Arc<Mutex<Child>>,
    pid: u32,
    threads: Vec<JoinHandle<()>>,
}

enum Command {
    Prompt(String),
    Cancel,
}

/// Called with the index and new value of every entry added or changed, in the order the changes happen, while
/// the transcript is locked: it must not call back into the client.
pub type Observer = Box<dyn Fn(usize, &Entry) + Send + Sync>;

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    faults: Faults,
    observer: Option<Observer>,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    /// Permission requests waiting for an answer, by the tool call they ask about.
    pending: Vec<(String, Responder<RequestPermissionResponse>)>,
    error: Option<String>,
    stopped: bool,
    turn: bool,
    /// Counts every change, so a caller can wait for the next one.
    generation: u64,
    /// Entries changed since the observer last heard of them.
    touched: Vec<usize>,
}

impl State {
    fn push(&mut self, entry: Entry) {
        self.entries.push(entry);
        self.touched.push(self.entries.len() - 1);
    }

    /// Moves the waiting permission request for tool call `id` to `new`.
    fn set_permission(&mut self, id: &str, new: PermissionState) {
        let found = self.entries.iter().rposition(|entry| {
            matches!(entry, Entry::Permission { id: tool, state: PermissionState::Waiting, .. } if tool == id)
        });
        if let Some(index) = found {
            if let Entry::Permission { state, .. } = &mut self.entries[index] {
                *state = new;
            }
            self.touched.push(index);
        }
    }
}

impl Client {
    /// Starts `command` (the program and its arguments) in `cwd` and opens a session there: `initialize` with no
    /// capabilities, then `session/new` with `cwd`. The child inherits this process's environment; its stderr is
    /// discarded.
    pub fn spawn(command: &[String], cwd: &Path) -> io::Result<Client> {
        Client::start(command, cwd, None, None)
    }

    /// As [`Client::spawn`], with `observer` told of every entry added or changed.
    pub fn spawn_observed(
        command: &[String],
        cwd: &Path,
        observer: impl Fn(usize, &Entry) + Send + Sync + 'static,
    ) -> io::Result<Client> {
        Client::start(command, cwd, Some(Box::new(observer)), None)
    }

    /// As [`Client::spawn_observed`], running `before_exec` in the child before `exec` on Unix.
    pub fn spawn_observed_with_before_exec(
        command: &[String],
        cwd: &Path,
        observer: impl Fn(usize, &Entry) + Send + Sync + 'static,
        before_exec: Option<fn()>,
    ) -> io::Result<Client> {
        Client::start(command, cwd, Some(Box::new(observer)), before_exec)
    }

    fn start(
        command: &[String],
        cwd: &Path,
        observer: Option<Observer>,
        before_exec: Option<fn()>,
    ) -> io::Result<Client> {
        let (program, args) = command.split_first().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "the agent command is empty")
        })?;
        let mut process = Process::new(program);
        process
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        if let Some(hook) = before_exec {
            use std::os::unix::process::CommandExt;
            // SAFETY: caller supplies an async-signal-safe hook (e.g. restoring RLIMIT_NOFILE).
            unsafe {
                process.pre_exec(move || {
                    hook();
                    Ok(())
                });
            }
        }
        #[cfg(not(unix))]
        let _ = before_exec;
        let mut child = process.spawn()?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            unreachable!("both pipes were asked for");
        };
        let pid = child.id();
        let child = Arc::new(Mutex::new(child));
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
            faults: Faults::from_env(),
            observer,
        });
        let (line_tx, line_rx) = unbounded();
        let (out_tx, out_rx) = mpsc::channel();
        let (commands, command_rx) = unbounded();
        let threads = vec![
            spawn_thread("acp-read", {
                let (shared, child) = (shared.clone(), child.clone());
                move || read_lines(stdout, line_tx, &shared, &child)
            })?,
            spawn_thread("acp-write", {
                let shared = shared.clone();
                move || write_lines(stdin, out_rx, &shared)
            })?,
            spawn_thread("acp-session", {
                let (shared, child) = (shared.clone(), child.clone());
                let cwd = cwd.to_path_buf();
                move || run_connection(shared, child, line_rx, out_tx, command_rx, cwd)
            })?,
        ];
        Ok(Client {
            shared,
            commands,
            child,
            pid,
            threads,
        })
    }

    /// The agent's process id.
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Sends a prompt: a `User` entry now, and the agent's reply as it streams in. The session is opened first if
    /// it is not yet. Fails while a turn runs or after the agent stopped.
    pub fn prompt(&self, text: &str) -> Result<(), String> {
        let mut state = self.shared.lock();
        if state.stopped {
            return Err("the agent has stopped".into());
        }
        if state.turn {
            return Err("a turn is already running".into());
        }
        state.push(Entry::User {
            text: text.to_owned(),
        });
        state.turn = true;
        self.shared.notify(&mut state);
        self.commands
            .unbounded_send(Command::Prompt(text.to_owned()))
            .map_err(|_| "the agent has stopped".to_owned())
    }

    /// Cancels the running turn: `session/cancel` goes to the agent, and every waiting permission request is
    /// answered `cancelled`. The turn ends when the agent replies to the prompt.
    pub fn cancel(&self) {
        if self.shared.faults.cancel_noop {
            return;
        }
        let _ = self.commands.unbounded_send(Command::Cancel);
    }

    /// Answers the permission request for tool call `id` with `option`, one of the options it offered.
    pub fn answer(&self, id: &str, option: &str) -> Result<(), String> {
        let mut state = self.shared.lock();
        let Some(index) = state.pending.iter().position(|(tool, _)| tool == id) else {
            return Err(if state.stopped {
                "the agent has stopped".to_owned()
            } else {
                format!("no permission request is waiting for {id}")
            });
        };
        let offered = state.entries.iter().any(|entry| {
            matches!(entry, Entry::Permission { id: tool, options, state: PermissionState::Waiting, .. }
                if tool == id && options.iter().any(|o| o.id == option))
        });
        if !offered {
            return Err(format!("{option} is not an option of the request for {id}"));
        }
        let (_, responder) = state.pending.remove(index);
        state.set_permission(
            id,
            PermissionState::Answered {
                option: option.to_owned(),
            },
        );
        self.shared.notify(&mut state);
        drop(state);
        let sent = responder.respond(RequestPermissionResponse::new(
            RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(option.to_owned())),
        ));
        if self.shared.faults.keep_pending_after_exit {
            return Ok(());
        }
        sent.map_err(|error| error.to_string())
    }

    /// Entry `index` of the transcript as it is now.
    pub fn entry(&self, index: usize) -> Option<Entry> {
        self.shared.lock().entries.get(index).cloned()
    }

    /// The transcript so far.
    pub fn transcript(&self) -> Vec<Entry> {
        self.shared.lock().entries.clone()
    }

    /// Why the session broke, when it did for a reason other than the agent exiting.
    pub fn error(&self) -> Option<String> {
        self.shared.lock().error.clone()
    }

    /// How many permission requests wait for an answer.
    pub fn pending(&self) -> usize {
        self.shared.lock().pending.len()
    }

    /// True once the agent's process has ended and the session with it.
    pub fn stopped(&self) -> bool {
        self.shared.lock().stopped
    }

    /// True while a prompt's turn runs.
    pub fn turn_running(&self) -> bool {
        self.shared.lock().turn
    }

    /// A number that grows with every change to the session; see [`Client::wait_change`].
    pub fn generation(&self) -> u64 {
        self.shared.lock().generation
    }

    /// Waits until the session has changed since `seen` (a [`Client::generation`] value) or `timeout` passes, and
    /// returns the generation then.
    pub fn wait_change(&self, seen: u64, timeout: Duration) -> u64 {
        let deadline = Instant::now() + timeout;
        let mut state = self.shared.lock();
        while state.generation == seen {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        state.generation
    }

    /// Ends the session: the agent is killed if it still runs, and every thread is joined. A panic in one of the
    /// client's threads is raised again here.
    pub fn close(mut self) {
        if let Some(panic) = self.shutdown() {
            std::panic::resume_unwind(panic);
        }
    }

    fn shutdown(&mut self) -> Option<Box<dyn Any + Send>> {
        self.commands.close_channel();
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
        let mut panic = None;
        for thread in self.threads.drain(..) {
            if let Err(payload) = thread.join() {
                panic.get_or_insert(payload);
            }
        }
        panic
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn notify(&self, state: &mut State) {
        let mut touched = std::mem::take(&mut state.touched);
        touched.dedup();
        if let Some(observer) = &self.observer {
            for index in touched {
                observer(index, &state.entries[index]);
            }
        }
        state.generation += 1;
        self.changed.notify_all();
    }

    fn on_update(&self, notification: SessionNotification) {
        let mut state = self.lock();
        if let Some(index) = update::apply(
            &mut state.entries,
            notification.update,
            self.faults.drop_tool_update,
        ) {
            state.touched.push(index);
            self.notify(&mut state);
        }
    }

    fn on_permission(
        &self,
        request: RequestPermissionRequest,
        responder: Responder<RequestPermissionResponse>,
    ) {
        let mut state = self.lock();
        if state.stopped {
            return;
        }
        let id = request.tool_call.tool_call_id.0.to_string();
        let title = update::tool_title(&state.entries, &id);
        state.push(update::permission_entry(&request, title));
        state.pending.push((id, responder));
        self.notify(&mut state);
    }

    /// Answers every waiting permission request `cancelled`, after the turn was cancelled.
    fn cancel_pending(&self) {
        let mut state = self.lock();
        for (id, responder) in std::mem::take(&mut state.pending) {
            state.set_permission(&id, PermissionState::Cancelled);
            let _ = responder.respond(RequestPermissionResponse::new(
                RequestPermissionOutcome::Cancelled,
            ));
        }
        self.notify(&mut state);
    }

    fn turn_ended(&self, reason: AcpStopReason) {
        let mut state = self.lock();
        if state.stopped {
            return;
        }
        state.push(Entry::TurnEnd {
            stop_reason: update::stop_reason(reason),
        });
        state.turn = false;
        self.notify(&mut state);
    }

    /// Records why the session broke. The first reason wins: it is the cause, later ones follow from it.
    fn fail(&self, error: String) {
        let mut state = self.lock();
        if state.error.is_none() && !state.stopped {
            state.error = Some(error);
            self.notify(&mut state);
        }
    }

    /// The agent's process has ended: withdraw what waits for it and add the `Stopped` entry.
    fn finish(&self, exit: Option<i32>) {
        let mut state = self.lock();
        if !self.faults.keep_pending_after_exit {
            // The connection is gone, so dropping a responder sends nothing.
            for (id, _responder) in std::mem::take(&mut state.pending) {
                state.set_permission(&id, PermissionState::Withdrawn);
            }
        }
        let error = state.error.clone();
        state.push(Entry::Stopped { exit, error });
        state.stopped = true;
        state.turn = false;
        self.notify(&mut state);
    }
}

fn spawn_thread(name: &str, body: impl FnOnce() + Send + 'static) -> io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(body)
}

/// Reads the agent's stdout line by line into the connection. A line that is not JSON ends the session: the agent is
/// killed and the error names the line (counted from 1 over everything the agent wrote).
fn read_lines(
    stdout: ChildStdout,
    lines: UnboundedSender<io::Result<String>>,
    shared: &Shared,
    child: &Mutex<Child>,
) {
    let mut reader = BufReader::new(stdout);
    let mut buffer = Vec::new();
    let mut number = 0u64;
    loop {
        buffer.clear();
        match reader.read_until(b'\n', &mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(_) => number += 1,
        }
        let text = String::from_utf8_lossy(&buffer);
        let line = text.trim_end_matches(['\n', '\r']);
        if line.trim().is_empty() {
            continue;
        }
        if serde_json::from_str::<serde_json::Value>(line).is_err() {
            let error = format!("agent sent a line that is not JSON (line {number})");
            if shared.faults.panic_on_bad_line {
                panic!("{error}");
            }
            shared.fail(error);
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
            }
            break;
        }
        if lines.unbounded_send(Ok(line.to_owned())).is_err() {
            break;
        }
    }
}

/// Writes the connection's lines to the agent's stdin until the connection ends or the agent stops.
fn write_lines(mut stdin: ChildStdin, lines: mpsc::Receiver<String>, shared: &Shared) {
    for line in lines {
        if shared.lock().stopped {
            break;
        }
        if writeln!(stdin, "{line}")
            .and_then(|()| stdin.flush())
            .is_err()
        {
            break;
        }
    }
}

/// Drives the protocol connection until the agent's stdout ends or the client closes, then waits for the process
/// and records how it ended.
fn run_connection(
    shared: Arc<Shared>,
    child: Arc<Mutex<Child>>,
    incoming: UnboundedReceiver<io::Result<String>>,
    outgoing: mpsc::Sender<String>,
    commands: UnboundedReceiver<Command>,
    cwd: PathBuf,
) {
    let outgoing = Box::pin(futures::sink::unfold(
        outgoing,
        async |sender, line: String| {
            sender.send(line).map_err(|_| {
                io::Error::new(io::ErrorKind::BrokenPipe, "the agent's input is closed")
            })?;
            Ok::<_, io::Error>(sender)
        },
    ));
    let transport = Lines::new(outgoing, incoming);
    let serve_fs = shared.faults.serve_fs;
    let result = futures::executor::block_on(
        agent_client_protocol::Client
            .v1()
            .on_receive_notification(
                {
                    let shared = shared.clone();
                    async move |notification: SessionNotification, _connection| {
                        shared.on_update(notification);
                        Ok(())
                    }
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                {
                    let shared = shared.clone();
                    async move |request: RequestPermissionRequest, responder, _connection| {
                        shared.on_permission(request, responder);
                        Ok(())
                    }
                },
                agent_client_protocol::on_receive_request!(),
            )
            .on_receive_request(
                async move |request: ReadTextFileRequest,
                            responder: Responder<ReadTextFileResponse>,
                            _connection| {
                    if !serve_fs {
                        return responder
                            .respond_with_error(agent_client_protocol::Error::method_not_found());
                    }
                    match std::fs::read_to_string(&request.path) {
                        Ok(text) => responder.respond(ReadTextFileResponse::new(text)),
                        Err(_) => responder
                            .respond_with_error(agent_client_protocol::Error::method_not_found()),
                    }
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(transport, {
                let shared = shared.clone();
                async move |connection| session(connection, &shared, commands, cwd).await
            }),
    );
    if let Err(error) = result {
        shared.fail(error.to_string());
    }
    let exit = wait_for_exit(&child);
    shared.finish(exit);
}

/// Opens the session, then sends prompts and cancels as the client asks until the agent's output ends or the
/// client closes.
async fn session(
    connection: ConnectionTo<Agent>,
    shared: &Arc<Shared>,
    mut commands: UnboundedReceiver<Command>,
    cwd: PathBuf,
) -> Result<(), agent_client_protocol::Error> {
    let offer = shared.faults.offer_fs;
    let capabilities = ClientCapabilities::new()
        .fs(FileSystemCapabilities::new()
            .read_text_file(offer)
            .write_text_file(offer))
        .terminal(false);
    connection
        .send_request(InitializeRequest::new(ProtocolVersion::V1).client_capabilities(capabilities))
        .block_task()
        .await?;
    let session: SessionId = connection
        .send_request(NewSessionRequest::new(cwd))
        .block_task()
        .await?
        .session_id;
    let closed = connection.incoming_closed();
    pin_mut!(closed);
    loop {
        match futures::future::select(commands.next(), closed.as_mut()).await {
            Either::Left((Some(Command::Prompt(text)), _)) => {
                let (connection, shared, session) =
                    (connection.clone(), shared.clone(), session.clone());
                let request =
                    PromptRequest::new(session, vec![ContentBlock::Text(TextContent::new(text))]);
                connection.clone().spawn(async move {
                    match connection.send_request(request).block_task().await {
                        Ok(response) => shared.turn_ended(response.stop_reason),
                        // A prompt cut off by the agent exiting shows as the agent's exit, not as an error.
                        Err(_) if connection.is_incoming_closed() => {}
                        Err(error) => shared.fail(format!("the prompt failed: {error}")),
                    }
                    Ok(())
                })?;
            }
            Either::Left((Some(Command::Cancel), _)) => {
                connection.send_notification(CancelNotification::new(session.clone()))?;
                shared.cancel_pending();
            }
            Either::Left((None, _)) | Either::Right(_) => return Ok(()),
        }
    }
}

/// Waits for the agent's process to end, killing it if it outlives its stdout by more than [`EXIT_GRACE`]. Returns
/// its exit code, or None when a signal ended it.
fn wait_for_exit(child: &Mutex<Child>) -> Option<i32> {
    let deadline = Instant::now() + EXIT_GRACE;
    loop {
        let mut child = child.lock().unwrap_or_else(|e| e.into_inner());
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) if Instant::now() < deadline => {}
            Ok(None) => {
                let _ = child.kill();
                return child.wait().ok().and_then(|status| status.code());
            }
            Err(_) => return None,
        }
        drop(child);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Faults planted for the gates (`BOLTTY_ACP_FAULT`), compiled in only with the `faults` feature.
#[derive(Clone, Copy, Default)]
struct Faults {
    drop_tool_update: bool,
    offer_fs: bool,
    serve_fs: bool,
    panic_on_bad_line: bool,
    keep_pending_after_exit: bool,
    cancel_noop: bool,
}

impl Faults {
    #[cfg(feature = "faults")]
    fn from_env() -> Faults {
        let name = std::env::var("BOLTTY_ACP_FAULT").unwrap_or_default();
        Faults {
            drop_tool_update: name == "acp-drop-tool-update",
            offer_fs: name == "acp-offer-fs",
            serve_fs: name == "acp-serve-fs",
            panic_on_bad_line: name == "acp-panic-on-bad-line",
            keep_pending_after_exit: name == "acp-keep-pending-after-exit",
            cancel_noop: name == "acp-cancel-noop",
        }
    }

    #[cfg(not(feature = "faults"))]
    fn from_env() -> Faults {
        Faults::default()
    }
}
