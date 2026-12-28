//! Role-neutral, bounded RPC client. Dropping a client never closes a session.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use boltty_core::{
    CoreError, TerminalSnapshot, Workspace,
    platform::{self, HangupWake, LocalStream},
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    io::{self, BufRead, BufReader, Read, Write},
    path::Path,
    process::Child,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

const DEADLINE: Duration = Duration::from_secs(10);
/// A pane door request: the 60 s the window has to answer its question, and room for the reply.
const PANE_QUESTION_DEADLINE: Duration = Duration::from_secs(65);
/// How much later than its deadline a wait must end to show that the process was frozen meanwhile (the computer slept).
const FROZEN_LATE: Duration = Duration::from_millis(100);
/// What a server that was frozen along with its client gets to answer once both run again.
const THAW_GRACE: Duration = Duration::from_secs(3);
const PIXEL_BUDGET: usize = 64 * 1024 * 1024;
/// Whether the gates planted the fault `name` (BOLTTY_CONTROL_FAULT, read once, in builds with the `faults`
/// feature). The client's faults are `always-runs` (ask for compact rows even from a server that does not offer
/// them), `skip-row-checks` (take a compact row that does not cover the whole row) and `client-no-close-watch` (no
/// watch for a closed connection: it shows only when a request fails), and `client-read-gives-up` (a read the
/// computer's sleep interrupted ends the connection; the window's `pane-link-stays-lost` includes it); every program
/// that reads panes through this client (the window, attach, connect) has them.
#[cfg(feature = "faults")]
fn planted(name: &str) -> bool {
    static FAULT: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FAULT.get_or_init(|| std::env::var("BOLTTY_CONTROL_FAULT").ok()).as_deref() == Some(name)
}

/// Whether the fault `name` is planted: never, in a build without the `faults` feature.
#[cfg(not(feature = "faults"))]
fn planted(_name: &str) -> bool {
    false
}

fn fail(code: &str, message: &str) -> CoreError {
    CoreError {
        code: code.into(),
        message: message.into(),
    }
}
fn io_error(e: CoreError) -> io::Error {
    io::Error::new(
        if e.code == "permission_denied" {
            io::ErrorKind::PermissionDenied
        } else {
            io::ErrorKind::Other
        },
        "Client connection failed",
    )
}
struct Call {
    version: u64,
    op: String,
    args: Value,
    deadline: Duration,
    reply: SyncSender<Result<Value, CoreError>>,
}
struct Control {
    socket: Option<LocalStream>,
    /// The lane to a remote server the client runs over, when it runs over one.
    lane: Option<crate::lanes::Lane>,
    child: Mutex<Option<Child>>,
    closed: AtomicBool,
    /// Signalled once when the connection closes, for [`Client::wait_closed`].
    closed_lock: Mutex<()>,
    closed_signal: Condvar,
    /// Wakes the close watch of a socket client so it ends with the client.
    wake: Option<HangupWake>,
}
impl Control {
    fn new(socket: Option<LocalStream>, lane: Option<crate::lanes::Lane>, child: Option<Child>) -> io::Result<Self> {
        let wake = if socket.is_some() { Some(HangupWake::new()?) } else { None };
        Ok(Self {
            socket,
            lane,
            child: Mutex::new(child),
            closed: AtomicBool::new(false),
            closed_lock: Mutex::new(()),
            closed_signal: Condvar::new(),
            wake,
        })
    }
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        // Taken and let go before the signal, so a waiter that saw `closed` false is already waiting.
        drop(self.closed_lock.lock().unwrap());
        self.closed_signal.notify_all();
        if let Some(wake) = &self.wake {
            wake.wake();
        }
        if let Some(s) = &self.socket {
            let _ = s.shutdown();
        }
        if let Some(lane) = &self.lane {
            lane.shutdown();
        }
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
#[derive(Default)]
struct Cache {
    /// Whether the server answers known_rows with row deltas; asked once with hello.
    row_delta: Option<bool>,
    /// Whether the server sends rows in the compact form (`rows_formats` in its hello holds `runs`); asked with
    /// `row_delta`.
    runs: bool,
    snapshots: HashMap<String, (u64, TerminalSnapshot)>,
    block_anchors: HashMap<String, Value>,
    pixels: HashMap<u64, Arc<Vec<u8>>>,
    /// Images whose pixels the server has sent this client so far (each image once, while it stays cached).
    pixels_received: u64,
}
#[derive(Clone)]
enum OwnerEndpoint { Local(std::path::PathBuf), Ssh(String), Lanes(Arc<crate::lanes::Lanes>) }

/// What the server says of this client's own view beside the shared workspace (a server with client views only).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionView {
    /// The sessions detached from this client, by their id.
    pub detached: Vec<String>,
    /// For each tab of the workspace, in order, how many other clients show it.
    pub clients: Vec<u64>,
}

/// Takes a workspace reply apart: the shared workspace, and the client's own view when the reply carries one.
fn split_workspace(mut value: Value) -> Result<(Workspace, Option<SessionView>), CoreError> {
    let detached = value.as_object_mut().and_then(|o| o.remove("detached"));
    // A window whose group the server removed gets an empty view marked `window_gone`; the empty view is what counts.
    let _ = value.as_object_mut().and_then(|o| o.remove("window_gone"));
    let mut clients = Vec::new();
    if let Some(groups) = value["groups"].as_array_mut() {
        for group in groups {
            if let Some(count) = group.as_object_mut().and_then(|g| g.remove("clients")) {
                clients.push(count.as_u64().unwrap_or(0));
            }
        }
    }
    let workspace = serde_json::from_value(value).map_err(|_| fail("transport_error", "Invalid workspace"))?;
    let view = detached.map(|detached| SessionView {
        detached: detached
            .as_array()
            .map(|ids| ids.iter().filter_map(|id| id.as_str().map(str::to_owned)).collect())
            .unwrap_or_default(),
        clients,
    });
    Ok((workspace, view))
}

struct Inner {
    endpoint: Mutex<Option<OwnerEndpoint>>,
    /// Whether the server keeps a view per client (its v3 hello says `client_view`).
    client_view: AtomicBool,
    /// The client id this connection named itself with; lanes forked from it name themselves the same.
    client_id: Mutex<Option<String>>,
    /// The window group this client claimed; lanes forked from it claim the same one.
    window: Mutex<Option<String>>,
    /// This client's own view, as the last workspace reply gave it.
    view: Mutex<Option<SessionView>>,
    /// Bumped whenever `view` changes, for cheap cache checks.
    view_rev: AtomicU64,
    sender: Option<SyncSender<Call>>,
    control: Arc<Control>,
    worker: Option<thread::JoinHandle<()>>,
    /// The thread that closes the client as soon as its connection hangs up.
    watcher: Option<thread::JoinHandle<()>>,
    cache: Mutex<Cache>,
}
impl Drop for Inner {
    fn drop(&mut self) {
        self.sender.take();
        self.control.close();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}
#[derive(Clone)]
pub struct Client(Arc<Inner>);
const CONNECTION_CLOSED: &str = "Connection closed";
const WRITE_FAILED: &str = "Request write failed";
const READ_FAILED: &str = "Reply read failed";

/// `said` without its last words when they are one of this client's for a connection that closed under a request, as a
/// message ends that puts its own words before the error's.
pub fn before_connection_closed(said: &str) -> Option<&str> {
    [CONNECTION_CLOSED, WRITE_FAILED, READ_FAILED].iter().find_map(|end| said.strip_suffix(end))
}

impl Client {
    pub fn connect_agent(path: &Path) -> io::Result<Self> {
        let stream = LocalStream::connect(path)?;
        stream.set_read_timeout(Some(DEADLINE))?;
        stream.set_write_timeout(Some(DEADLINE))?;
        let writer = stream.try_clone()?;
        let control = Arc::new(Control::new(Some(stream.try_clone()?), None, None)?);
        Self::start(Box::new(stream), Box::new(writer), control)
    }
    /// A client of a remote session server, over a new lane of `lanes` (one ssh connection carrying them all). The
    /// far side authenticated the lane as the owner when it could, so the client starts as one; hello must answer
    /// as a version 3 server. Forks of it open further lanes of the same connection.
    pub fn connect_lanes(lanes: &Arc<crate::lanes::Lanes>) -> io::Result<Self> {
        let lane = lanes.open()?;
        let control = Arc::new(Control::new(None, Some(lane.clone()), None)?);
        let client = Self::start(Box::new(lane.clone()), Box::new(lane), control)?;
        let hello = client.exchange(3, "hello", &json!({})).map_err(io_error)?;
        if hello["version"] != 3 {
            return Err(io::Error::other("Incompatible server"));
        }
        *client.0.endpoint.lock().unwrap() = Some(OwnerEndpoint::Lanes(lanes.clone()));
        Ok(client)
    }
    pub fn connect_owner(path: &Path) -> io::Result<Self> {
        let client = Self::connect_agent(path)?;
        let token = platform::owner_token(path, false)?;
        // Authenticate first: Post-AI refuses every unauthenticated hello.
        let result = client
            .exchange(3, "auth", &json!({"token":token}))
            .map_err(io_error)?;
        if result["authenticated"] != true {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Owner authentication denied",
            ));
        }
        let hello = client.exchange(3, "hello", &json!({})).map_err(io_error)?;
        if hello["version"] != 3 { return Err(io::Error::other("Incompatible server")); }
        client.0.client_view.store(hello["client_view"] == true, Ordering::Release);
        *client.0.endpoint.lock().unwrap()=Some(OwnerEndpoint::Local(path.to_owned()));
        Ok(client)
    }
    pub fn from_child(mut child: Child) -> io::Result<Self> {
        let pipes = child.stdout.take().zip(child.stdin.take());
        let Some((reader, writer)) = pipes else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("Child pipes unavailable"));
        };
        let control = Arc::new(Control::new(None, None, Some(child))?);
        let client = Self::start(Box::new(reader), Box::new(writer), control)?;
        let hello = client.exchange(3, "hello", &json!({})).map_err(io_error)?;
        if hello["version"] != 3 {
            return Err(io::Error::other("Incompatible pipe server"));
        }
        Ok(client)
    }
    pub fn connect_ssh(host: &str) -> io::Result<Self> {
        let client=Self::from_child(platform::spawn_ssh(host)?)?;
        *client.0.endpoint.lock().unwrap()=Some(OwnerEndpoint::Ssh(host.into()));
        Ok(client)
    }
    /// A separate authenticated lane so long waits cannot delay input RPCs. It names itself as the same client.
    pub fn fork_owner(&self)->io::Result<Self>{
        let endpoint=self.0.endpoint.lock().unwrap().clone();
        let lane = match endpoint {
            Some(OwnerEndpoint::Local(path))=>Self::connect_owner(&path),
            Some(OwnerEndpoint::Ssh(host))=>Self::connect_ssh(&host),
            Some(OwnerEndpoint::Lanes(lanes))=>Self::connect_lanes(&lanes),
            None=>Err(io::Error::new(io::ErrorKind::PermissionDenied,"No owner endpoint")),
        }?;
        let id = self.0.client_id.lock().unwrap().clone();
        let window = self.0.window.lock().unwrap().clone();
        match (id, window) {
            (Some(id), Some(window)) => {
                lane.name_client_window(&id, &window).map_err(io_error)?;
            }
            (Some(id), None) => {
                lane.name_client(&id).map_err(io_error)?;
            }
            _ => {}
        }
        Ok(lane)
    }
    /// Names this connection as client `id` holding window group `window` (`"new"` for a new group, else its id), and
    /// gives the group's id. The client keeps the id: its forked lanes claim that group, never a new one, and a window
    /// that reconnects after losing its link passes it again to take its own group back within the server's grace.
    /// A group open in another window is refused with code `conflict`; a server without window groups answers
    /// `unsupported_operation`.
    pub fn name_client_window(&self, id: &str, window: &str) -> Result<String, CoreError> {
        let hello = self.exchange(3, "hello", &json!({"client": id, "window": window}))?;
        let claimed = hello["window"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| fail("unsupported_operation", "The session server has no window groups"))?;
        *self.0.client_id.lock().unwrap() = Some(id.to_owned());
        *self.0.window.lock().unwrap() = Some(claimed.clone());
        Ok(claimed)
    }
    /// Claims window group `window` for the window this client is already named as: after its own group went away.
    pub fn claim_window_again(&self, window: &str) -> Result<String, CoreError> {
        let id = self.0.client_id.lock().unwrap().clone();
        let id = id.ok_or_else(|| fail("invalid_request", "this connection is not named as a window"))?;
        self.name_client_window(&id, window)
    }
    /// The window group this client claimed, if it claimed one.
    pub fn window(&self) -> Option<String> {
        self.0.window.lock().unwrap().clone()
    }
    /// Names this connection as client `id`, so the server keeps this window's own current tab, focus and detached
    /// sessions. Only a server whose hello offered client views is told (an older one refuses the field); false then.
    pub fn name_client(&self, id: &str) -> Result<bool, CoreError> {
        if !self.0.client_view.load(Ordering::Acquire) {
            return Ok(false);
        }
        self.exchange(3, "hello", &json!({"client": id}))?;
        *self.0.client_id.lock().unwrap() = Some(id.to_owned());
        Ok(true)
    }
    /// The client id this connection named itself with, if any.
    pub fn client_id(&self) -> Option<String> {
        self.0.client_id.lock().unwrap().clone()
    }
    /// This client's own view as the last workspace reply gave it; None from a server without client views.
    pub fn session_view(&self) -> Option<SessionView> {
        self.0.view.lock().unwrap().clone()
    }
    /// Monotonic counter bumped whenever [`Self::session_view`] changes.
    pub fn session_view_rev(&self) -> u64 {
        self.0.view_rev.load(Ordering::Acquire)
    }
    /// Takes a workspace reply apart and keeps this client's view from it.
    pub fn workspace_from(&self, value: Value) -> Result<Workspace, CoreError> {
        let (workspace, view) = split_workspace(value)?;
        if view.is_some() {
            let mut slot = self.0.view.lock().unwrap();
            if *slot != view {
                *slot = view;
                self.0.view_rev.fetch_add(1, Ordering::Release);
            }
        }
        Ok(workspace)
    }
    pub fn disconnect(&self){self.0.control.close();}
    /// Blocks until the connection is closed (true) or `timeout` passes (false). A connection to a local server or
    /// over a lane closes as soon as its far end hangs up, without a request; one over a child's pipes (`connect_ssh`)
    /// closes when a request finds it gone. Any thread may wait.
    pub fn wait_closed(&self, timeout: Duration) -> bool {
        let control = &self.0.control;
        let deadline = Instant::now() + timeout;
        let mut guard = control.closed_lock.lock().unwrap();
        loop {
            if control.closed.load(Ordering::Acquire) {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            guard = control.closed_signal.wait_timeout(guard, left).unwrap().0;
        }
    }
    pub fn cached_generation(&self,tab:&str)->Option<u64>{self.0.cache.lock().unwrap().snapshots.get(tab).map(|(generation,_)|*generation)}
    pub fn cached_snapshot_with_blocks(&self,tab:&str)->Option<(TerminalSnapshot,Value)>{
        let cache=self.0.cache.lock().unwrap();
        cache.snapshots.get(tab).map(|(_,snapshot)|(snapshot.clone(),cache.block_anchors.get(tab).cloned().unwrap_or(Value::Null)))
    }
    fn start(
        reader: Box<dyn Read + Send>,
        writer: Box<dyn Write + Send>,
        control: Arc<Control>,
    ) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Call>(8);
        let worker_control = control.clone();
        let worker = match thread::Builder::new()
            .name("session-io".into())
            .spawn(move || {
                let mut reader = BufReader::new(reader);
                let mut writer = writer;
                let mut sequence = 0u64;
                let gives_up = planted("client-read-gives-up") || planted("pane-link-stays-lost");
                while let Ok(call) = rx.recv() {
                    if worker_control.closed.load(Ordering::Acquire) {
                        break;
                    }
                    let mut remote_error = false;
                    let result = (|| {
                        if let Some(socket) = &worker_control.socket {
                            socket.set_read_timeout(Some(call.deadline)).map_err(|_| {
                                fail("transport_error", "Cannot set reply deadline")
                            })?;
                        }
                        if let Some(lane) = &worker_control.lane {
                            lane.set_read_timeout(Some(call.deadline));
                        }
                        sequence = sequence
                            .checked_add(1)
                            .ok_or_else(|| fail("transport_error", "Request ids exhausted"))?;
                        let id = sequence.to_string();
                        let mut request = call.args.as_object().cloned().ok_or_else(|| {
                            fail("invalid_request", "Arguments must be an object")
                        })?;
                        request.insert("v".into(), json!(call.version));
                        request.insert("op".into(), json!(call.op));
                        request.insert("id".into(), json!(id));
                        let mut bytes = serde_json::to_vec(&request)
                            .map_err(|_| fail("invalid_request", "Invalid arguments"))?;
                        bytes.push(b'\n');
                        if bytes.len() > super::MAX_LINE {
                            return Err(fail("invalid_request", "Request exceeds 1 MiB"));
                        }
                        writer
                            .write_all(&bytes)
                            .and_then(|_| writer.flush())
                            .map_err(|_| fail("transport_error", WRITE_FAILED))?;
                        let far = worker_control.socket.is_none();
                        let small = call.op.starts_with("history_") || call.op == "terminal_cwd";
                        let most = if far && small { super::MAX_FAR_REPLY } else { super::MAX_REPLY };
                        let mut line = Vec::new();
                        loop {
                            let available = match reader.fill_buf() {
                                Ok(available) => available,
                                // A process that was frozen and runs again (the computer slept, or it was stopped)
                                // finds its read interrupted, or its time up although the server never got to
                                // answer. The connection is still good, so read on: `exchange` keeps the deadline
                                // and closes the connection when it passes, which ends this read.
                                Err(error)
                                    if matches!(
                                        error.kind(),
                                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                                    ) && !gives_up
                                        && !worker_control.closed.load(Ordering::Acquire) =>
                                {
                                    continue;
                                }
                                Err(_) => return Err(fail("transport_error", READ_FAILED)),
                            };
                            if available.is_empty() {
                                return Err(fail("transport_error", CONNECTION_CLOSED));
                            }
                            let n = available
                                .iter()
                                .position(|b| *b == b'\n')
                                .map_or(available.len(), |n| n + 1);
                            if line.len() + n > most {
                                return Err(fail("transport_error", "Reply exceeds limit"));
                            }
                            let complete = available[n - 1] == b'\n';
                            line.extend_from_slice(&available[..n]);
                            reader.consume(n);
                            if complete {
                                break;
                            }
                        }
                        let mut reply: Value = serde_json::from_slice(&line)
                            .map_err(|_| fail("transport_error", "Invalid reply"))?;
                        if reply["id"] != id {
                            return Err(fail("transport_error", "Reply id mismatch"));
                        }
                        match reply["ok"].as_bool() {
                            Some(true) => reply
                                .get_mut("result")
                                .map(Value::take)
                                .ok_or_else(|| fail("transport_error", "Missing result")),
                            Some(false) => {
                                remote_error = true;
                                Err(fail(
                                    reply["error"]["code"].as_str().unwrap_or("remote_error"),
                                    reply["error"]["message"]
                                        .as_str()
                                        .unwrap_or("Request denied"),
                                ))
                            }
                            None => Err(fail("transport_error", "Invalid reply status")),
                        }
                    })();
                    let broken = !remote_error
                        && result
                            .as_ref()
                            .err()
                            .is_some_and(|e| e.code == "transport_error");
                    // Closed before the caller hears of it, so that it finds the client closed and not just an error.
                    if broken {
                        worker_control.close();
                    }
                    let _ = call.reply.send(result);
                    if broken {
                        break;
                    }
                }
                worker_control.close();
            }) {
            Ok(worker) => worker,
            Err(e) => {
                control.close();
                return Err(e);
            }
        };
        // The planted fault `client-no-close-watch` starts no watch: a closed connection shows only when a request
        // fails.
        let watcher = if planted("client-no-close-watch") { None } else { Self::watch_close(&control) };
        Ok(Self(Arc::new(Inner {
            endpoint: Mutex::new(None),
            client_view: AtomicBool::new(false),
            client_id: Mutex::new(None),
            window: Mutex::new(None),
            view: Mutex::new(None),
            view_rev: AtomicU64::new(0),
            sender: Some(tx),
            control,
            worker: Some(worker),
            watcher,
            cache: Mutex::new(Cache::default()),
        })))
    }
    /// The close watch: the client closes as soon as its connection ends, so `is_closed` and `wait_closed` say so
    /// without a request having to fail first, and a request waiting for its reply fails at once. A local socket is
    /// watched for a hangup only (it is never read here, so no reply is taken from the worker); a lane is watched
    /// until the far side closes it or the ssh connection carrying it ends, which the lanes' reader notices. A client
    /// over a child's pipes (`connect_ssh`) has no watch: its end shows when a request finds the pipe closed. The
    /// watch ends with the client, which wakes it as it closes.
    fn watch_close(control: &Arc<Control>) -> Option<thread::JoinHandle<()>> {
        let watched = control.clone();
        let watch: Box<dyn FnOnce() + Send> = if control.socket.is_some() {
            Box::new(move || {
                if let (Some(socket), Some(wake)) = (&watched.socket, &watched.wake)
                    && socket.wait_hangup(wake)
                {
                    watched.close();
                }
            })
        } else if control.lane.is_some() {
            Box::new(move || {
                if let Some(lane) = &watched.lane {
                    lane.wait_gone();
                    watched.close();
                }
            })
        } else {
            return None;
        };
        thread::Builder::new().name("session-close-watch".into()).spawn(watch).ok()
    }
    pub fn exchange(&self, version: u64, op: &str, args: &Value) -> Result<Value, CoreError> {
        if self.is_closed() {
            return Err(fail("transport_error", CONNECTION_CLOSED));
        }
        let encoded_size = serde_json::to_vec(args)
            .map_err(|_| fail("invalid_request", "Invalid arguments"))?
            .len();
        if encoded_size.saturating_add(op.len()).saturating_add(128) > super::MAX_LINE {
            return Err(fail("invalid_request", "Request exceeds 1 MiB"));
        }
        // A question (v4 ask) waits for a person's click, up to ten minutes; the other waits up to 30 s.
        let longest = if version == 4 && op == "ask" { 600_000 } else { 30_000 };
        let deadline = if (version == 1 && op == "wait")
            || (version == 4 && matches!(op, "wait_input" | "events" | "ask"))
            || (version == 3 && matches!(op, "workspace_wait" | "window_changes"))
        {
            args["timeout_ms"]
                .as_u64()
                .filter(|n| *n <= longest)
                .map(|n| DEADLINE.max(Duration::from_millis(n + 2_000)))
                .unwrap_or(DEADLINE)
        } else if version == 4 && op.starts_with("session_") {
            // A pane door request may wait for the window's answer to its question, which runs out after 60 s.
            PANE_QUESTION_DEADLINE
        } else {
            DEADLINE
        };
        let (tx, rx) = mpsc::sync_channel(1);
        self.0
            .sender
            .as_ref()
            .unwrap()
            .try_send(Call {
                version,
                op: op.into(),
                args: args.clone(),
                deadline,
                reply: tx,
            })
            .map_err(|_| fail("transport_error", "Request queue unavailable"))?;
        let asked = Instant::now();
        let mut answer = rx.recv_timeout(deadline);
        // The deadline passed while the process was frozen: the server had no time to answer either, so it gets some.
        if matches!(answer, Err(RecvTimeoutError::Timeout)) && asked.elapsed() > deadline + FROZEN_LATE {
            answer = rx.recv_timeout(THAW_GRACE);
        }
        match answer {
            Ok(result) => result,
            // The connection closed while the call waited its turn: its worker ended without taking it.
            Err(RecvTimeoutError::Disconnected) => Err(fail("transport_error", CONNECTION_CLOSED)),
            Err(RecvTimeoutError::Timeout) => {
                self.0.control.close();
                Err(fail(
                    "transport_error",
                    "Request timed out; connection closed without replay",
                ))
            }
        }
    }
    pub fn request(&self, op: &str, args: &Value, _trusted: bool) -> Result<Value, CoreError> {
        let (v, op) = if let Some(op) = op.strip_prefix("v2.") {
            (2, op)
        } else if let Some(op) = op.strip_prefix("v3.") {
            (3, op)
        } else if let Some(op) = op.strip_prefix("v4.") {
            (4, op)
        } else {
            (1, op)
        };
        let value = self.exchange(v, op, args)?;
        if v == 1 && op == "close_tab"
            && let Some(tab) = args["tab_id"].as_str()
        {
            let mut cache = self.0.cache.lock().unwrap();
            cache.snapshots.remove(tab);
            let retained: HashSet<u64> = cache
                .snapshots
                .values()
                .flat_map(|(_, s)| s.images.iter().map(|i| i.image_key))
                .collect();
            cache.pixels.retain(|key, _| retained.contains(key));
        }
        Ok(value)
    }
    /// Hands `text` to the server as a finished parcel, in pieces that each fit a request, and gives the parcel's id
    /// for `tabs_move` or `tabs_drag_token`. Only a server whose hello lists `tabs_move` takes parcels.
    pub fn parcel_put(&self, text: &str) -> Result<String, CoreError> {
        let mut rest = text;
        let mut parcel: Option<String> = None;
        loop {
            let (piece, after) = rest.split_at(boltty_core::parcel_piece(rest));
            let mut args = json!({"data": piece, "last": after.is_empty()});
            if let Some(parcel) = &parcel {
                args["parcel"] = json!(parcel);
            }
            match self.exchange(3, "parcel_put", &args) {
                Ok(answer) => {
                    let id = answer["id"].as_str().ok_or_else(|| fail("transport_error", "Invalid parcel"))?;
                    parcel = Some(id.to_owned());
                }
                Err(why) => {
                    // What is there already is let go now, not when it runs out.
                    if let Some(parcel) = parcel {
                        let _ = self.exchange(3, "parcel_done", &json!({"parcel": parcel}));
                    }
                    return Err(why);
                }
            }
            if after.is_empty() {
                return parcel.ok_or_else(|| fail("transport_error", "Invalid parcel"));
            }
            rest = after;
        }
    }
    /// Reads a whole parcel, named by `key` (`token`, `window` or `parcel`) and its value: its id, for `parcel_done`,
    /// and its text. The pieces after the first are asked for by the id, so another parcel cannot come in between.
    pub fn parcel_get(&self, key: &str, value: &str) -> Result<(String, String), CoreError> {
        let mut answer = self.exchange(3, "parcel_get", &json!({key: value, "at": 0}))?;
        let bad = || fail("transport_error", "Invalid parcel");
        let id = answer["id"].as_str().ok_or_else(bad)?.to_owned();
        let mut text = String::new();
        loop {
            text.push_str(answer["data"].as_str().ok_or_else(bad)?);
            if text.len() > boltty_core::PARCEL_MOST {
                return Err(bad());
            }
            let next = &answer["next"];
            if next.is_null() {
                return Ok((id, text));
            }
            // A piece that adds nothing would ask for the same one for ever.
            if answer["data"] == "" || next.as_u64() != Some(text.len() as u64) {
                return Err(bad());
            }
            answer = self.exchange(3, "parcel_get", &json!({"parcel": id, "at": text.len()}))?;
        }
    }
    pub fn palette_action(
        &self,
        action: &str,
        args: &Value,
        _trusted: bool,
    ) -> Result<Value, CoreError> {
        self.exchange(2, action, args)
    }
    pub fn is_closed(&self) -> bool {
        self.0.control.closed.load(Ordering::Acquire)
    }
    pub fn input(&self, tab: &str, bytes: &[u8]) -> Result<(), CoreError> {
        if bytes.len() > 64 * 1024 {
            return Err(fail("invalid_request", "Input exceeds 64 KiB"));
        }
        self.exchange(
            3,
            "input",
            &json!({"tab_id":tab,"data":STANDARD.encode(bytes)}),
        )
        .map(|_| ())
    }
    pub fn resize(&self, tab: &str, rows: usize, cols: usize) -> Result<(), CoreError> {
        self.exchange(3, "resize", &json!({"tab_id":tab,"rows":rows,"cols":cols}))
            .map(|_| ())
    }
    /// Resizes the tab's grid and tells the server the window's cell size in logical pixels.
    pub fn resize_cells(&self, tab: &str, rows: usize, cols: usize, cell: (f32, f32)) -> Result<(), CoreError> {
        self.exchange(
            3,
            "resize",
            &json!({"tab_id":tab,"rows":rows,"cols":cols,"cell_width":cell.0,"cell_height":cell.1}),
        )
        .map(|_| ())
    }
    pub fn scroll(&self, tab: &str, delta: i32) -> Result<(), CoreError> {
        self.exchange(3, "scroll", &json!({"tab_id":tab,"delta":delta}))
            .map(|_| ())
    }
    pub fn agent_permission(&self, tab: &str) -> Result<bool, CoreError> {
        self.exchange(3, "permission_get", &json!({"tab_id":tab}))?["allow_agent"]
            .as_bool()
            .ok_or_else(|| fail("transport_error", "Invalid permission"))
    }
    pub fn set_agent_permission(&self, tab: &str, allow: bool) -> Result<(), CoreError> {
        self.exchange(
            3,
            "permission_set",
            &json!({"tab_id":tab,"allow_agent":allow}),
        )
        .map(|_| ())
    }
    pub fn tab_ids(&self) -> Result<Vec<String>, CoreError> {
        let workspace = self.workspace_get()?;
        Ok(workspace
            .groups
            .iter()
            .flat_map(|g| g.layout.leaves())
            .collect())
    }
    pub fn workspace_get(&self) -> Result<Workspace, CoreError> {
        let value = self.exchange(3, "workspace_get", &json!({}))?;
        self.workspace_from(value)
    }
    pub fn workspace_set(&self, workspace: &Workspace) -> Result<Workspace, CoreError> {
        let value = self.exchange(
            3,
            "workspace_set",
            &serde_json::to_value(workspace).map_err(|_| fail("invalid_request", "Invalid workspace"))?,
        )?;
        self.workspace_from(value)
    }
    pub fn snapshot(&self, tab: &str) -> Result<TerminalSnapshot, CoreError> {
        self.snapshot_with_blocks(tab).map(|(snapshot, _)| snapshot)
    }
    /// How many images' pixels the server has sent this client: each image once, however often it is placed.
    pub fn pixels_received(&self) -> u64 {
        self.0.cache.lock().unwrap().pixels_received
    }
    /// Forgets the cached pixels (and the snapshots that hold them), so the next snapshot fetches them again.
    pub fn forget_pixels(&self) {
        let mut cache = self.0.cache.lock().unwrap();
        cache.pixels.clear();
        cache.snapshots.clear();
    }
    /// Cards and pixels always come from one server generation.
    pub fn snapshot_with_blocks(&self, tab: &str) -> Result<(TerminalSnapshot, Value), CoreError> {
        let mut cache = self.0.cache.lock().unwrap();
        let generation = cache.snapshots.get(tab).map(|(g, _)| *g);
        let known: Vec<u64> = cache.pixels.keys().copied().take(4096).collect();
        let mut args = json!({"tab_id":tab,"known_images":known});
        if let Some(generation) = generation {
            args["known_generation"] = json!(generation);
        }
        // Older servers reject unknown arguments: ask once whether row deltas are understood.
        if cache.row_delta.is_none() {
            let hello = self.exchange(3, "hello", &json!({})).unwrap_or(Value::Null);
            cache.row_delta = Some(hello["row_delta"] == true);
            cache.runs = hello["rows_formats"].as_array().is_some_and(|formats| formats.iter().any(|f| f == "runs"));
        }
        if cache.runs || planted("always-runs") {
            args["rows_format"] = json!("runs");
        }
        // Name the rows already held, so the server sends only rows that changed.
        let held = cache.snapshots.get(tab).map(|(_, s)| (s.rows, s.cols));
        if let Some((_, s)) = cache.snapshots.get(tab).filter(|(_, s)| s.cols > 0 && cache.row_delta == Some(true)) {
            let hashes: Vec<u64> = s.cells.chunks(s.cols).map(boltty_core::row_hash).collect();
            args["known_rows"] = json!(hashes);
            args["known_cols"] = json!(s.cols);
        }
        let mut result = self.exchange(3, "snapshot", &args)?;
        let generation = result["generation"]
            .as_u64()
            .ok_or_else(|| fail("transport_error", "Invalid snapshot generation"))?;
        if result["unchanged"] == true {
            return cache
                .snapshots
                .get(tab)
                .filter(|(g, _)| *g == generation)
                .map(|(_, s)| (s.clone(), cache.block_anchors.get(tab).cloned().unwrap_or(Value::Null)))
                .ok_or_else(|| fail("transport_error", "Missing cached snapshot"));
        }
        if result["unchanged"] != false {
            return Err(fail("transport_error", "Invalid snapshot status"));
        }
        let mut snapshot: TerminalSnapshot = serde_json::from_value(result["snapshot"].take())
            .map_err(|_| fail("transport_error", "Invalid snapshot"))?;
        if result.get("rows").is_some() {
            // Compact rows: onto the rows held (a delta) or onto blank cells (every row is sent).
            let (rows, cols) = (snapshot.rows, snapshot.cols);
            if rows == 0 || cols == 0 || rows > 1000 || cols > 1000 || rows * cols > 250000 {
                return Err(fail("transport_error", "Invalid snapshot dimensions"));
            }
            let delta = result["delta"] == true;
            let base = cache
                .snapshots
                .get(tab)
                .map(|(_, s)| s)
                .filter(|s| held == Some((rows, cols)) && s.cells.len() == rows * cols);
            snapshot.cells = match (delta, base) {
                (true, Some(base)) => base.cells.clone(),
                // A delta for other dimensions cannot be applied: forget this pane and fetch it whole.
                (true, None) => {
                    cache.snapshots.remove(tab);
                    drop(cache);
                    return self.snapshot_with_blocks(tab);
                }
                (false, _) => vec![boltty_core::Cell { ch: ' ', fg: [0; 3], bg: [0; 3], color_source: None, style: 0 }; rows * cols],
            };
            let checked = !planted("skip-row-checks");
            boltty_core::rows::decode(&result["styles"], &result["rows"], rows, cols, &mut snapshot.cells, !delta, checked)
                .ok_or_else(|| fail("transport_error", "Invalid snapshot"))?;
        } else if result["delta"] == true {
            // Rebuild from the held rows; a reply for other dimensions is a transport error.
            let (rows, cols) = (snapshot.rows, snapshot.cols);
            let base = cache
                .snapshots
                .get(tab)
                .map(|(_, s)| s)
                .filter(|s| held == Some((rows, cols)) && s.cells.len() == rows * cols);
            // A delta for other dimensions cannot be applied: forget this pane and fetch it whole.
            let Some(base) = base else {
                cache.snapshots.remove(tab);
                drop(cache);
                return self.snapshot_with_blocks(tab);
            };
            snapshot.cells = base.cells.clone();
            let changed = result["changed_rows"]
                .as_array_mut()
                .ok_or_else(|| fail("transport_error", "Invalid changed rows"))?;
            for entry in changed {
                let (row, cells): (usize, Vec<boltty_core::Cell>) = serde_json::from_value(entry.take())
                    .map_err(|_| fail("transport_error", "Invalid changed row"))?;
                if row >= rows || cells.len() != cols {
                    return Err(fail("transport_error", "Invalid changed row"));
                }
                snapshot.cells[row * cols..(row + 1) * cols].clone_from_slice(&cells);
            }
        }
        if snapshot.rows == 0
            || snapshot.cols == 0
            || snapshot.rows > 1000
            || snapshot.cols > 1000
            || snapshot
                .rows
                .checked_mul(snapshot.cols)
                .filter(|n| *n <= 250000)
                != Some(snapshot.cells.len())
            || snapshot
                .cursor
                .is_some_and(|(r, c)| r >= snapshot.rows || c >= snapshot.cols)
        {
            return Err(fail("transport_error", "Invalid snapshot dimensions"));
        }
        let pixels = result["pixels"]
            .as_array()
            .ok_or_else(|| fail("transport_error", "Invalid pixels"))?;
        let mut received = HashSet::new();
        let mut incoming = HashMap::new();
        let mut size = 0usize;
        for pixel in pixels {
            let key = pixel["image_key"]
                .as_u64()
                .filter(|k| *k > 0)
                .ok_or_else(|| fail("transport_error", "Invalid image key"))?;
            if !received.insert(key) {
                return Err(fail("transport_error", "Duplicate immutable image key"));
            }
            let bytes = STANDARD
                .decode(
                    pixel["data"]
                        .as_str()
                        .ok_or_else(|| fail("transport_error", "Invalid pixels"))?,
                )
                .map_err(|_| fail("transport_error", "Invalid pixel encoding"))?;
            size = size
                .checked_add(bytes.len())
                .filter(|n| *n <= PIXEL_BUDGET)
                .ok_or_else(|| fail("transport_error", "Image budget exceeded"))?;
            if cache
                .pixels
                .get(&key)
                .is_some_and(|cached| cached.as_slice() != bytes.as_slice())
            {
                return Err(fail("transport_error", "Immutable image key changed"));
            }
            incoming.insert(key, Arc::new(bytes));
        }
        cache.pixels_received += incoming.len() as u64;
        let mut used = HashMap::new();
        for image in &mut snapshot.images {
            let expected = (image.width as usize)
                .checked_mul(image.height as usize)
                .and_then(|n| n.checked_mul(4))
                .filter(|n| *n > 0 && *n <= PIXEL_BUDGET)
                .ok_or_else(|| fail("transport_error", "Invalid image dimensions"))?;
            let bytes = incoming
                .get(&image.image_key)
                .or_else(|| cache.pixels.get(&image.image_key))
                .ok_or_else(|| fail("transport_error", "Missing image pixels"))?;
            if bytes.len() != expected {
                return Err(fail("transport_error", "Invalid RGBA length"));
            }
            image.rgba = bytes.clone();
            used.insert(image.image_key, bytes.clone());
        }
        // Bound both retained headers and unique decoded image buffers. Eviction
        // removes cached generations too, so unchanged replies never need lost pixels.
        if used.values().map(|bytes| bytes.len()).sum::<usize>() > PIXEL_BUDGET {
            return Err(fail("transport_error", "Image budget exceeded"));
        }
        let mut keys = HashMap::new();
        for (_, s) in cache.snapshots.values() {
            for image in &s.images {
                keys.insert(image.image_key, image.rgba.len());
            }
        }
        for (key, bytes) in &used {
            keys.insert(*key, bytes.len());
        }
        if keys.values().sum::<usize>() > PIXEL_BUDGET || cache.snapshots.len() >= 64 {
            cache.snapshots.clear();
            cache.block_anchors.clear();
            cache.pixels.clear();
        }
        cache
            .snapshots
            .insert(tab.into(), (generation, snapshot.clone()));
        let retained: HashSet<u64> = cache
            .snapshots
            .values()
            .flat_map(|(_, s)| s.images.iter().map(|i| i.image_key))
            .collect();
        cache.pixels.retain(|key, _| retained.contains(key));
        cache.pixels.extend(used);
        let anchors = result["block_anchors"].clone();
        cache.block_anchors.insert(tab.into(), anchors.clone());
        Ok((snapshot, anchors))
    }
}
