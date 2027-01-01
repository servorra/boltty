//! Bounded JSON-lines transport for the local agent protocol.
use boltty_core::{
    Engine,
    handover::input_door,
    platform::{self, LocalListener, LocalStream, Seated},
};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const MAX_LINE: usize = 1024 * 1024;
const MAX_IDS: usize = 4096;
static NEXT_CONNECTION: AtomicU64 = AtomicU64::new(1);
const MAX_REPLY: usize = 128 * 1024 * 1024;
/// The most bytes an answer about saved history or a pane's folder may have from a server on another machine. A page of
/// history holds about 1 MiB of text; the far side is not trusted to keep to that.
const MAX_FAR_REPLY: usize = 8 * 1024 * 1024;
/// The most bytes a client id may have (`client` in a v3 `hello`).
const MAX_CLIENT_ID: usize = 64;
struct ConnectionGuard { engine: Engine, connection: u64 }
impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.engine.agent_connection_closed(self.connection);
        self.engine.client_connection_closed(self.connection);
        self.engine.clear_window_focus(self.connection);
    }
}
pub mod agent;
mod client;
pub mod lanes;
pub use client::{Client, SessionView, before_connection_closed};
#[cfg(test)]
mod status_tests;
#[cfg(test)]
mod close_tests;
#[cfg(test)]
mod grace_tests;
#[cfg(test)]
mod parcel_tests;

/// Serve v1 terminal operations and additive v2 actions until `stop` is set.
/// Platform owns socket security/cleanup.
pub fn serve(engine: Engine, path: &Path, stop: Arc<AtomicBool>) -> io::Result<()> {
    serve_inner(engine, path, stop, None, None, None, || {})
}

/// As `serve_owned`, for a server that holds the instance lock `lock` of `path`: a stale socket left there by an ended
/// server is replaced (`LocalListener::bind_locked`), and nothing else at the path is ever removed.
pub fn serve_owned_locked(
    engine: Engine,
    path: &Path,
    stop: Arc<AtomicBool>,
    owner_token: String,
    lock: &platform::ServerLock,
) -> io::Result<()> {
    serve_owned_prepared(engine, path, stop, owner_token, lock, |_| {})
}

/// As `serve_owned_locked`, running `prepare` once the owner token is masked and before the socket opens: the
/// server restores its saved tabs there, since the masking policy takes no new literal once a terminal exists.
pub fn serve_owned_prepared(
    engine: Engine,
    path: &Path,
    stop: Arc<AtomicBool>,
    owner_token: String,
    lock: &platform::ServerLock,
    prepare: impl FnOnce(&Engine),
) -> io::Result<()> {
    engine
        .add_mask_literal("BOLTTY_OWNER_TOKEN", &owner_token)
        .map_err(|_| io::Error::other("Mask policy initialization failed"))?;
    prepare(&engine);
    serve_inner(engine, path, stop, Some(Arc::new(owner_token)), Some(lock), None, || {})
}

/// As `serve_owned_locked`, for a server that took over from an earlier build of itself in the same process: it
/// serves on the listening socket that build kept open, so no client ever finds the socket missing. Nothing is
/// prepared: the panes and the saved layout's tabs came over with the state. `serving` runs once, as the server starts
/// taking connections; work that can wait for it (the restore's first save) is left until then.
pub fn serve_owned_taken(
    engine: Engine,
    listener: LocalListener,
    stop: Arc<AtomicBool>,
    owner_token: String,
    serving: impl FnOnce(),
) -> io::Result<()> {
    // The owner token is already among the masking literals the earlier build handed over with its panes.
    let path = listener.path().to_owned();
    serve_inner(engine, &path, stop, Some(Arc::new(owner_token)), None, Some(listener), serving)
}

pub fn serve_owned(
    engine: Engine,
    path: &Path,
    stop: Arc<AtomicBool>,
    owner_token: String,
) -> io::Result<()> {
    engine
        .add_mask_literal("BOLTTY_OWNER_TOKEN", &owner_token)
        .map_err(|_| io::Error::other("Mask policy initialization failed"))?;
    serve_inner(engine, path, stop, Some(Arc::new(owner_token)), None, None, || {})
}

fn serve_inner(
    engine: Engine,
    path: &Path,
    stop: Arc<AtomicBool>,
    token: Option<Arc<String>>,
    lock: Option<&platform::ServerLock>,
    taken: Option<LocalListener>,
    serving: impl FnOnce(),
) -> io::Result<()> {
    let listener = match (taken, lock) {
        (Some(listener), _) => listener,
        (None, Some(lock)) => LocalListener::bind_locked(path, lock)?,
        (None, None) => LocalListener::bind(path)?,
    };
    // An update hands this socket to the next build, so a client never finds it missing.
    boltty_core::handover::update::keep_listener(listener.raw_fd());
    serving();
    let started = Instant::now();
    let mut empty_since = None;
    // Each client's control stream and its thread. Whether a connection counts against the agents' limit is decided
    // in its own thread, which holds one of `seats` while it does.
    let mut clients: Vec<(LocalStream, thread::JoinHandle<()>)> = Vec::new();
    let seats = Arc::new(Seats::default());
    let result = loop {
        let mut i = 0;
        while i < clients.len() {
            if clients[i].1.is_finished() {
                let (_, handle) = clients.swap_remove(i);
                let _ = handle.join();
            } else {
                i += 1;
            }
        }
        if token.is_some() {
            if engine.idle_exit_ready() {
                let since = empty_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= Duration::from_millis(200) {
                    break Ok(());
                }
            } else {
                empty_since = None;
                if engine.tab_ids().is_empty() && started.elapsed() >= Duration::from_secs(30) {
                    break Ok(());
                }
            }
        }
        if stop.load(Ordering::Acquire) || (token.is_some() && platform::shutdown_requested()) {
            break Ok(());
        }
        match listener.accept() {
            Ok(stream) => {
                // At most this many connections at once in all: owner-eligible connections (a window holds two per
                // pane) count only against this, which grows with `max_terminals`. The agents' own limit is taken in
                // the connection's thread, once it knows what the peer is.
                if clients.len() >= engine.connection_limit() {
                    let _ = stream.shutdown();
                    continue;
                }
                let setup = (|| {
                    stream.set_read_timeout(Some(Duration::from_millis(250)))?;
                    stream.set_write_timeout(Some(Duration::from_secs(1)))?;
                    stream.try_clone()
                })();
                let control = match setup {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                if boltty_core::faults::pane_look_in_accept() && !platform::owner_eligible(&stream).unwrap_or(false) {
                    let _ = stream.peek_line(256, ASKING_FOR);
                }
                let connection_id = NEXT_CONNECTION.fetch_add(1, Ordering::Relaxed);
                let token = token.clone();
                let engine = engine.clone();
                let stop = stop.clone();
                let seats = seats.clone();
                let own = path.to_owned();
                // The owner check walks the peer's processes, a few files each: done here, it would make every
                // connection wait for the ones before it (a window relinking its panes opens two per pane at once).
                match thread::Builder::new()
                    .name("agent-client".into())
                    .spawn(move || admit(stream, engine, stop, token, connection_id, &own, &seats)) {
                    Ok(handle) => clients.push((control, handle)),
                    Err(err) => break Err(err),
                }
            }
            // Nothing waiting: wait for the next connection, looking at the stop and idle checks above at least
            // every 10 ms.
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => listener.wait_for_connection(Duration::from_millis(10)),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            // A peer the server refuses (another user, or a process outside its pid namespace that it cannot see)
            // is dropped; the server goes on serving the others.
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied && !boltty_core::faults::refused_peer_ends_server() => {
                continue
            }
            Err(err) => break Err(err),
        }
    };
    if token.is_some() {
        stop.store(true, Ordering::Release);
        engine.shutdown();
    }
    for (stream, _) in &clients {
        let _ = stream.shutdown();
    }
    // Engine::shutdown above ends every long wait (window_changes, workspace_wait, events, wait_input, wait), so each
    // client thread answers and ends within one look instead of at its wait's deadline.
    for (_, handle) in clients {
        let _ = handle.join();
    }
    result
}

/// How many connections hold an agent's seat now: those that are not owner-eligible, which the agents' limit counts.
#[derive(Default)]
struct Seats {
    agents: std::sync::Mutex<usize>,
    /// Connections without a seat whose first line is awaited, in case it is the question about a pane's program.
    asking: std::sync::atomic::AtomicUsize,
}

/// One agent's seat, given back when the connection ends.
struct Seat<'a>(&'a Seats);

impl Drop for Seat<'_> {
    fn drop(&mut self) {
        let mut agents = self.0.agents.lock().unwrap();
        *agents = agents.saturating_sub(1);
    }
}

impl Seats {
    /// A seat while fewer than `limit` are taken, else None. The check and the count are one step under the lock (the
    /// planted `agent-limit-racy` lets go of it between them, so a burst of connections gets past the limit).
    fn take(&self, limit: usize) -> Option<Seat<'_>> {
        if boltty_core::faults::agent_limit_racy() {
            let free = *self.agents.lock().unwrap() < limit;
            thread::sleep(Duration::from_millis(5));
            if !free {
                return None;
            }
            *self.agents.lock().unwrap() += 1;
            return Some(Seat(self));
        }
        let mut agents = self.agents.lock().unwrap();
        if *agents >= limit {
            return None;
        }
        *agents += 1;
        Some(Seat(self))
    }
}

/// Serialises the admission checks for the planted `accept-checks-serial`, as when the accept loop made them.
static SERIAL_CHECKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A new connection's own thread: decides what the peer is (owner-eligible, its peer record, a driving instance),
/// takes an agent's seat when it counts as one, and serves it. A peer it cannot place, or an agent over the limit, is
/// shut out.
fn admit(
    stream: LocalStream,
    engine: Engine,
    stop: Arc<AtomicBool>,
    token: Option<Arc<String>>,
    connection_id: u64,
    own: &Path,
    seats: &Seats,
) {
    let serial = boltty_core::faults::accept_checks_serial().then(|| SERIAL_CHECKS.lock().unwrap());
    // Failure to prove ancestry is a permanent agent classification.
    let eligible = platform::owner_eligible(&stream).unwrap_or(false);
    // Before anything that may ask another server: two servers that ask each other must both get their answer.
    if !eligible && answered_without_seat(&stream, &engine, seats) {
        return;
    }
    let Ok(peer) = platform::agent_peer(&stream) else {
        let _ = stream.shutdown();
        return;
    };
    let driver = if eligible { None } else { driver_of(&stream, own) };
    drop(serial);
    // The planted fault `owners-count-as-agents` counts every connection against the agents' limit.
    let as_agent = !eligible || boltty_core::faults::owners_count_as_agents();
    let unbounded = boltty_core::faults::pane_unbounded();
    let _seat = if as_agent && !unbounded {
        match seats.take(engine.agent_connection_limit()) {
            Some(seat) => Some(seat),
            None => {
                let _ = stream.shutdown();
                return;
            }
        }
    } else {
        None
    };
    client(stream, engine, stop, token, eligible, peer, connection_id, driver);
}

/// How many connections of programs in panes may wait at once to ask about a pane's program, and how long each.
const ASKING: usize = 16;
const ASKING_FOR: Duration = Duration::from_secs(1);

/// The answer to `pane_program`: whether process `pid` started at `start` is the program one of this server's live
/// panes was started with. Another server asks it about a program that wants to drive it. Any process of the same user
/// may ask, as /proc tells it both numbers anyway. None when `request` is another one.
fn pane_answer(engine: &Engine, request: &Value) -> Option<Value> {
    if request["v"] != 3 || request["op"] != "pane_program" {
        return None;
    }
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let pid = request["pid"].as_i64().and_then(|pid| i32::try_from(pid).ok());
    Some(match pid.zip(request["start"].as_u64()) {
        Some((pid, start)) => json!({"id": id, "ok": true, "result": {"in_pane": engine.pane_program(pid, start)}}),
        None => error(id, "invalid_request", "pane_program takes pid and start"),
    })
}

/// Answers that question for a peer that needs an agent's seat (a server started from a pane asks as one), before it
/// takes the seat, and says whether the connection was for that, and is over. The wait for the first line is bounded
/// in time and in number. Any other connection goes on as if it had not been looked at: the line is only peeked. A
/// peer outside every pane is not looked at; its question is answered as its first request.
fn answered_without_seat(stream: &LocalStream, engine: &Engine, seats: &Seats) -> bool {
    let before = seats.asking.fetch_add(1, Ordering::AcqRel);
    let looked_at = before < ASKING || boltty_core::faults::pane_question_unbounded();
    let line = if looked_at { stream.peek_line(256, ASKING_FOR) } else { None };
    seats.asking.fetch_sub(1, Ordering::AcqRel);
    let answer = line
        .filter(|_| !boltty_core::faults::pane_answer_owner_only())
        .and_then(|line| pane_answer(engine, &serde_json::from_slice(&line).ok()?));
    let Some(answer) = answer else { return false };
    if let Ok(mut stream) = stream.try_clone() {
        let _ = send(&mut stream, &answer);
    }
    let _ = stream.shutdown();
    true
}

/// Whether a request puts bytes into a pane's terminal. Such a request waits while an update of the server is decided.
fn types_into_pane(request: &Value) -> bool {
    matches!(request["op"].as_str(), Some("input" | "send_key" | "paste" | "session_send" | "clipboard_reply"))
}

/// The oldest window this server talks to, in the v3 hello: an older window says it must be updated rather than
/// misread what the server sends. Raised only when the protocol changes in a way older windows cannot follow.
pub const OLDEST_WINDOW: &str = "2.1.0";

fn error(id: Value, code: &str, message: &str) -> Value {
    json!({"id":id,"ok":false,"error":{"code":code,"message":message}})
}

/// How long a connection may take to send a whole request, and how long one that is not the owner's may be idle.
const REQUEST_TIME: Duration = Duration::from_secs(30);
/// The most of [`REQUEST_TIME`] that passes between two looks at it.
const LOOK_AT_MOST: Duration = Duration::from_secs(1);

fn send(stream: &mut LocalStream, value: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(value)?;
    if bytes.len() > MAX_REPLY {
        return Err(io::Error::other("reply exceeds limit"));
    }
    stream.write_all(&bytes)?;
    stream.write_all(b"\n")?;
    stream.flush()
}

#[allow(clippy::too_many_arguments)]
fn client(
    stream: LocalStream,
    engine: Engine,
    stop: Arc<AtomicBool>,
    token: Option<Arc<String>>,
    eligible: bool,
    peer: platform::AgentPeer,
    connection_id: u64,
    mut driver: Option<Driver>,
) {
    let connection = connection_id;
    // Saved history names the agent whose input submitted a command line.
    boltty_core::set_request_connection(Some(connection_id));
    let admission_epoch = engine.post_ai_epoch();
    let _connection_guard = ConnectionGuard { engine: engine.clone(), connection };
    engine.agent_connection_role(connection, &peer, false);
    let mut reader = BufReader::new(stream);
    let mut ids = HashSet::new();
    let mut owner = false;
    let mut eligible = eligible;
    let mut last_id = None;
    // The client this connection named in its hello, if any; its view starts once the connection is the owner.
    let mut named: Option<String> = None;
    // The last request came from a driver (see `driver_of`).
    let mut driving = false;
    // The client hung up while a long wait of its was served (see the watch around `dispatch`).
    let hung = AtomicBool::new(false);
    while !stop.load(Ordering::Acquire) && (owner || ids.len() < MAX_IDS) {
        // The time this request has left, counted between two looks (a read ends at the latest every 250 ms): a look that
        // comes much later means the process was frozen, and its client with it, so that time is not held against it.
        let mut left = REQUEST_TIME;
        let mut looked = Instant::now();
        let mut line = Vec::new();
        loop {
            let now = Instant::now();
            left = left.saturating_sub((now - looked).min(LOOK_AT_MOST));
            looked = now;
            if owner && line.is_empty() {
                left = REQUEST_TIME;
            }
            if stop.load(Ordering::Acquire) || left.is_zero()
                || (!owner && engine.post_ai_epoch() != admission_epoch) {
                return;
            }
            match reader.fill_buf() {
                Ok([]) => return,
                Ok(bytes) => {
                    let n = bytes
                        .iter()
                        .position(|b| *b == b'\n')
                        .map_or(bytes.len(), |i| i + 1);
                    if line.len() + n > MAX_LINE {
                        let _ = send(
                            reader.get_mut(),
                            &error(Value::Null, "invalid_request", "Line exceeds 1 MiB"),
                        );
                        return;
                    }
                    let complete = bytes[n - 1] == b'\n';
                    line.extend_from_slice(&bytes[..n]);
                    reader.consume(n);
                    if complete {
                        break;
                    }
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) =>
                {
                    continue;
                }
                Err(_) => return,
            }
        }
        // An owner's server_stop is answered first; the server stops after the reply is on its way. An update
        // likewise replaces the process only once its answer is sent.
        let mut stopping = false;
        let mut updating = false;
        // Held until the answer to a request that types is sent: an update waits for it.
        let mut inside = None;
        let response = match serde_json::from_slice::<Value>(&line) {
            Ok(request) => {
                // A question that comes here from a program in a pane was not looked at before it took its seat: too
                // many were waiting. It is told so. The refusal below would read as that of a release that does not
                // know the question, which lets the program it is about through.
                if !owner && let Some(answer) = pane_answer(&engine, &request) {
                    let id = answer["id"].clone();
                    let busy = || error(id, "busy", "too many connections wait to ask about a pane; try again");
                    let _ = send(reader.get_mut(), &if eligible { answer } else { busy() });
                    return;
                }
                let was_owner = owner;
                // A program in a pane of an instance this one is driven from: its session commands are served as the
                // owner's, anything else is refused. `driven_from` is read for every request, so taking an instance
                // off it ends what an open connection may do at once.
                driving = !owner && driver.as_ref().is_some_and(|driver| engine.drives(&driver.instance));
                let seated = driver.as_mut().filter(|_| driving).map_or(Seated::No, Driver::in_pane);
                let as_driver = seated == Seated::Yes && (boltty_core::faults::driver_gets_owner() || driver_request(&request));
                // The engine serves this request as the client this connection is (none unless it is the owner).
                boltty_core::set_request_client((owner || as_driver).then(|| named.as_deref().unwrap_or("")));
                boltty_core::set_request_owner(owner);
                if !owner && !matches!(request["op"].as_str(), Some("hello" | "auth")) {
                    engine.settle_secrets(Duration::from_secs(2));
                }
                engine.agent_connection_busy(connection, true);
                let mut acting = true;
                let types = types_into_pane(&request);
                if types {
                    inside = input_door::enter();
                }
                let mut response = if types && inside.is_none() {
                    error(
                        request.get("id").cloned().unwrap_or(Value::Null),
                        "server_updating",
                        "The session server is being updated. The input was not sent.",
                    )
                } else if driving && !as_driver {
                    let instance = driver.as_ref().map_or("", |driver| driver.instance.as_str());
                    let why = match seated {
                        Seated::Yes => format!("a program in a pane of {instance} may use only session commands here"),
                        Seated::No => {
                            format!("the program that opened this connection is no longer in a pane of {instance}")
                        }
                        Seated::Unanswered => format!(
                            "the server of {instance} did not answer whether this program is in one of its panes; try again"
                        ),
                    };
                    error(request.get("id").cloned().unwrap_or(Value::Null), "permission_denied", &why)
                } else {
                    // A named client's long wait (a window's workspace_wait, up to 30 s) is watched for a hangup: a
                    // window that ends during it leaves at once, so its window group's grace starts then, not when
                    // the wait runs out and its answer cannot be sent. The planted fault `wait-hangup-unseen` leaves
                    // it to the end of the wait, as before.
                    let watched = owner
                        && named.is_some()
                        && request["timeout_ms"].as_u64().is_some_and(|ms| ms > 0)
                        && !boltty_core::faults::wait_hangup_unseen();
                    let wake = if watched { platform::HangupWake::new().ok() } else { None };
                    let stream = reader.get_ref();
                    thread::scope(|scope| {
                        if let Some(wake) = &wake {
                            let (engine, hung) = (&engine, &hung);
                            scope.spawn(move || {
                                if stream.wait_hangup(wake) {
                                    hung.store(true, Ordering::Release);
                                    engine.client_connection_closed(connection);
                                }
                            });
                        }
                        let response = dispatch(
                            &engine,
                            &request,
                            connection,
                            &mut ids,
                            if as_driver { &mut acting } else { &mut owner },
                            &mut eligible,
                            &mut last_id,
                            &mut named,
                            token.as_deref().map(String::as_str),
                            stream,
                        );
                        if let Some(wake) = &wake {
                            wake.wake();
                        }
                        response
                    })
                };
                // The client hung up during the wait and has left already: nothing is sent and it is not attached
                // again.
                if hung.load(Ordering::Acquire) {
                    engine.agent_connection_busy(connection, false);
                    return;
                }
                if as_driver && request["v"] == 3 && request["op"] == "hello" && response["ok"] == true {
                    response["result"]["driver"] = json!(true);
                }
                if was_owner != owner {
                    engine.agent_connection_role(connection, &peer, owner);
                }
                updating = owner && response["ok"] == true && request["v"] == 3 && request["op"] == "update_server";
                if owner {
                    engine.client_attach(connection, named.as_deref().unwrap_or(""));
                }
                stopping = (owner || boltty_core::faults::stop_op_for_anyone())
                    && response["ok"] == true
                    && request["v"] == 3
                    && request["op"] == "server_stop";
                engine.agent_connection_busy(connection, false);
                if !was_owner && !owner {
                    // Only successful runs supply a real, generated command ID.
                    let version = request["v"].as_u64().unwrap_or(0);
                    let op = request["op"].as_str().unwrap_or("");
                    if response["ok"]==true && !(version==3 && matches!(op,"hello"|"auth")) {engine.agent_connection_announced(connection);}
                    if response["ok"] == true && ((version == 1 && op == "run") || (version == 2 && op == "rerun")) {
                        let tab = if op == "rerun" { &response["result"]["tab_id"] } else { &request["tab_id"] };
                        if let (Some(tab), Some(command)) = (tab.as_str(), response["result"]["command_id"].as_str()) {
                            engine.agent_run_bound(connection, peer.pid, tab, command);
                        }
                    }
                    if let Some(message) = response["error"]["message"].as_str() {
                        let masked = engine.mask_message(message);
                        response["error"]["message"] = json!(masked);
                    }
                    let version = request["v"].as_u64().unwrap_or(0);
                    let op = request["op"].as_str().unwrap_or("invalid_request");
                    let code = if response["ok"] == true {
                        "ok"
                    } else {
                        response["error"]["code"].as_str().unwrap_or("error")
                    };
                    if op == "open_tab" && response["ok"] == true {
                        let mut args = request.clone();
                        args["tab_id"] = response["result"]["tab_id"].clone();
                        engine.record_agent(&peer, connection_id, version, op, &args, code);
                    } else if op == "parcel_put" {
                        // The text of a parcel is kept nowhere, a refused one's included.
                        let mut args = request.clone();
                        args["data"] = Value::Null;
                        engine.record_agent(&peer, connection_id, version, op, &args, code);
                    } else {
                        engine.record_agent(&peer, connection_id, version, op, &request, code);
                    }
                }
                response
            }
            Err(_) => error(
                Value::Null,
                "invalid_request",
                "Expected a UTF-8 JSON object",
            ),
        };
        // Do not deliver a successful agent result from a pre-revocation request.
        if !owner && engine.post_ai_epoch() != admission_epoch { return; }
        if inside.is_some() && boltty_core::faults::input_answer_cut() {
            thread::sleep(Duration::from_millis(200));
        }
        let sent = send(reader.get_mut(), &response);
        drop(inside);
        // The same stop as SIGTERM's: the accept loop sees it within one look, ends every pane at once
        // (Engine::shutdown) and removes the socket.
        if stopping {
            stop.store(true, Ordering::Release);
        }
        if updating {
            // Returns only when the exec failed; the terminals are then back with their threads.
            boltty_core::handover::update::exec_pending();
        }
        if sent.is_err() {
            return;
        }
        // AI features off ends an agent's connection after its answer; a Light server keeps it, since everything it
        // asks is refused anyway, and a driver's connection carries session commands.
        if !owner && !driving && engine.post_ai() && !engine.light() { return; }
    }
}

/// A peer in a live pane of another instance: which one, and its place there (none only under the planted fault
/// `driver-orphan-allowed`).
struct Driver {
    instance: String,
    /// The socket of that instance's server, asked about the pane's program.
    socket: PathBuf,
    seat: Option<platform::PaneSeat>,
}

impl Driver {
    /// Whether the program that opened the connection is in its pane now.
    fn in_pane(&mut self) -> Seated {
        if boltty_core::faults::driver_orphan_allowed() {
            return Seated::Yes;
        }
        self.seat.as_mut().map_or(Seated::No, |seat| seat.still_there(&self.socket))
    }
}

/// The instance whose live pane a peer runs in, when that is another Boltty server beside this one (in the same
/// folder of sockets), named as `--instance` names it: `main` for `server.sock`, NAME for `instance-NAME.sock`. Such a
/// peer may drive this server if it lists that instance under `driven_from`. A program that left its pane (an orphan
/// after setsid, or one whose pane closed) drives nothing.
fn driver_of(stream: &LocalStream, own: &Path) -> Option<Driver> {
    let (socket, seat) = platform::server_ancestor_pane(stream).ok()??;
    if (seat.is_none() && !boltty_core::faults::driver_orphan_allowed()) || socket == own || socket.parent() != own.parent() {
        return None;
    }
    let name = socket.file_name()?.to_str()?;
    let instance = match name {
        "server.sock" => "main",
        _ => name.strip_prefix("instance-")?.strip_suffix(".sock")?,
    };
    Some(Driver { instance: instance.to_owned(), socket: socket.clone(), seat })
}

/// Whether a driver may make `request`: the session commands (new, ls, has, rename, send, capture, wait, detach,
/// run, kill) and what they read on the way, and nothing about the server, its profile, AI help, windows (a hello
/// that names a client or a window included), the workspace layout or agent access.
fn driver_request(request: &Value) -> bool {
    let op = request["op"].as_str().unwrap_or_default();
    // A driver's hello names no client and claims no window: windows and their views are the owner's. The planted
    // fault `driver-hello-claims` lets such a hello through.
    if op == "hello"
        && (request.get("client").is_some() || request.get("window").is_some())
        && !boltty_core::faults::driver_hello_claims()
    {
        return false;
    }
    match request["v"].as_u64() {
        Some(1) => matches!(op, "hello" | "list_tabs" | "close_tab" | "wait" | "get_exit_code" | "get_output"),
        Some(3) => matches!(
            op,
            "hello"
                | "session_new"
                | "session_get"
                | "session_list"
                | "session_value"
                | "session_handles"
                | "session_detach"
                | "shell_defaults"
                | "tab_rename"
                | "workspace_get"
                | "input"
                | "snapshot"
                | "history"
                | "rows"
                | "run_start"
                | "run_wait"
                | "run_output"
        ),
        Some(4) => matches!(op, "hello" | "wait_input"),
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn dispatch(
    engine: &Engine,
    request: &Value,
    connection: u64,
    ids: &mut HashSet<String>,
    owner: &mut bool,
    eligible: &mut bool,
    last_id: &mut Option<u64>,
    named: &mut Option<String>,
    token: Option<&str>,
    stream: &LocalStream,
) -> Value {
    let id = request
        .get("id")
        .filter(|v| v.is_string())
        .cloned()
        .unwrap_or(Value::Null);
    let Some(obj) = request.as_object() else {
        return error(id, "invalid_request", "Expected an object");
    };
    let Some(id_str) = id.as_str().filter(|s| !s.is_empty() && s.len() <= 256) else {
        return error(
            Value::Null,
            "invalid_request",
            "id must be a nonempty string of at most 256 bytes",
        );
    };
    if *owner {
        let numeric = id_str
            .parse::<u64>()
            .ok()
            .filter(|n| n.to_string() == id_str);
        if numeric.is_none() || last_id.is_some_and(|last| numeric.unwrap() <= last) {
            return error(
                id,
                "invalid_request",
                "Owner ids must increase as decimal u64",
            );
        }
        *last_id = numeric;
    } else if !ids.insert(id_str.to_owned()) {
        return error(id, "invalid_request", "Duplicate connection request id");
    }
    if !obj.get("v").is_some_and(|v| v.is_u64()) {
        return error(id, "invalid_request", "v must be an integer");
    }
    let version = obj["v"].as_u64().unwrap();
    if !matches!(version, 1..=4) {
        return error(
            id,
            "unsupported_version",
            "Supported protocol versions: 1, 2, 3, 4",
        );
    }
    let Some(op) = obj.get("op").and_then(Value::as_str) else {
        return error(id, "invalid_request", "op must be a string");
    };
    // Auth is the only unauthenticated operation allowed in Post-AI mode.
    // Owners authenticate before hello; eligibility alone never grants authority.
    let question = version == 4 && op == "ask";
    // A command typed in a pane (pane_commands) works with AI features off too; the planted fault
    // `verbs-blocked-ai-off` refuses it as every agent request is refused then.
    let pane_op = version == 4 && !*owner && boltty_core::PANE_OPS.contains(&op);
    let pane_door = pane_op && !boltty_core::faults::verbs_blocked_ai_off();
    // A Light server answers a non-owner's hello (with no capabilities) and commands typed in its panes, and refuses
    // everything else with its reason, `ask` included. The planted fault `light-agent-allowed` leaves that to the
    // post-AI refusal below.
    let light = !*owner && engine.light();
    if light
        && op != "hello"
        && !(version == 3 && op == "auth")
        && !pane_door
        && !boltty_core::faults::light_agent_allowed()
    {
        return error(id, "permission_denied", &engine.light_reason());
    }
    if !*owner && !(version == 3 && op == "auth") && engine.post_ai() && !(question && engine.questions_in_post_ai() && !light)
        && !pane_door
        && !(light && op == "hello")
    {
        return error(id, "permission_denied", boltty_core::POST_AI_REASON);
    }
    if op == "hello" {
        if let Some(unknown) =
            obj.keys().find(|k| !matches!(k.as_str(), "v" | "id" | "op" | "client_name" | "model" | "client" | "window"))
        {
            return error(id, "invalid_request", &format!("Unknown hello field: {unknown}"));
        }
        // A window names its window group: "new", or the id of one to take (v3, owner, with `client`).
        let window = match obj.get("window") {
            None => None,
            Some(Value::String(window)) => Some(window.as_str()),
            Some(_) => return error(id, "invalid_request", "window must be \"new\" or a window id"),
        };
        // A window names itself as a client so the server keeps a view of the workspace for it (v3, owner only;
        // anyone else's is checked for form and then ignored).
        if let Some(client) = obj.get("client") {
            let Some(client) = client
                .as_str()
                .filter(|c| (1..=MAX_CLIENT_ID).contains(&c.len()) && c.bytes().all(|b| (0x21..=0x7e).contains(&b)))
            else {
                return error(id, "invalid_request", "client must be 1 to 64 printable ASCII characters");
            };
            if version == 3 && *owner {
                if named.as_deref().is_some_and(|known| known != client) {
                    return error(id, "invalid_request", "the connection already has a client");
                }
                *named = Some(client.to_owned());
            }
        }
        for field in ["client_name", "model"] {
            if let Some(value)=obj.get(field)
                && !value.as_str().is_some_and(|s| !s.trim().is_empty() && s.len()<=128 && !s.chars().any(char::is_control))
            {
                return error(id,"invalid_request","Hello labels must be nonempty strings of at most 128 bytes without controls");
            }
        }
        if !*owner {
            engine.agent_connection_identity(connection,obj.get("client_name").and_then(Value::as_str),obj.get("model").and_then(Value::as_str));
        }
        // Every hello names the profile; a Light server offers agents nothing.
        let profile = if engine.light() { "light" } else { "full" };
        let offered = |capabilities: Value| if engine.light() && !*owner { json!([]) } else { capabilities };
        if version == 4 {
            return json!({"id":id,"ok":true,"result":{"version":4,"profile":profile,
                "capabilities":offered(json!(["agent_control","events","masked_reads","audit","revoke"]))}});
        }
        if version == 3 {
            let groups = engine.window_groups_enabled();
            let claimed = match window {
                Some(window) if groups => {
                    let Some(client) = named.as_deref().filter(|_| *owner) else {
                        return error(id, "invalid_request", "window needs the owner's hello with a client");
                    };
                    match engine.window_hello(client, window) {
                        Ok(claimed) => Some(claimed),
                        Err(err) => return error(id, &err.code, &err.message),
                    }
                }
                _ => None,
            };
            let mut hello = json!({"version":3,"server_pid":std::process::id(),"capabilities":["sessions","owner","handover"],"state_format":boltty_core::handover::written_version(),
                "image":boltty_core::handover::update::image_id(),
                "build":{"version":env!("CARGO_PKG_VERSION"),"executable":boltty_core::platform::executable_identity()},"row_delta":true,"rows_formats":["runs"],"pane_changes":true,
                "pane_finished":true,"status":true,"workspace_wait":true,"agent_started":true,"long_waits":true,
                "logo_first":boltty_core::shell::logo_program().is_some(),"server_stop":true,"client_view":true,
                "oldest_window":OLDEST_WINDOW,"instance":boltty_core::instance::name(),"profile":profile,
                "post_ai":engine.post_ai()});
            if groups {
                hello["window_groups"] = json!(true);
                hello["capabilities"] = json!(["sessions", "owner", "handover", "tabs_move", "tab_place"]);
            }
            if let Some(claimed) = claimed {
                hello["window"] = json!(claimed);
            }
            if boltty_core::handover::update::shells_ended() {
                hello["shells_ended"] = json!(true);
            }
            // The systemd user unit this server is the main process of: stop and restart go through it.
            if let Some(unit) = boltty_core::platform::own_unit() {
                hello["unit"] = json!(unit);
            }
            if let (Some(over), Some(hello)) = (boltty_core::faults::hello_override(), hello.as_object_mut()) {
                hello.extend(over);
            }
            return json!({"id":id,"ok":true,"result":hello});
        }
        if version == 2 {
            return json!({"id":id,"ok":true,"result":{"version":2,"profile":profile,
                "capabilities":offered(json!(["block_actions","tasks","palette"]))}});
        }
        return json!({"id":id,"ok":true,"result":{"version":1,"profile":profile,
            "capabilities":offered(json!(["tabs","commands","blocks"]))}});
    }
    if op.starts_with("v2.") || op.starts_with("v3.") || op.starts_with("v4.") {
        return error(id, "unknown_operation", "Use an explicit protocol version");
    }
    if question {
        // A program in a pane asks the person (boltty-cli hook ask); the request waits for a click or a timeout.
        return match engine.ask_question(connection, request) {
            Ok(result) => json!({"id":id,"ok":true,"result":result}),
            Err(err) => error(id, &err.code, &err.message),
        };
    }
    if pane_op {
        return match engine.pane_request(connection, op, request) {
            Ok(result) => json!({"id":id,"ok":true,"result":result}),
            Err(err) => error(id, &err.code, &err.message),
        };
    }
    if version == 4 {
        return match engine.agent_request(op, request, *owner) {
            Ok(result) => json!({"id":id,"ok":true,"result":result}),
            Err(err) => error(id, &err.code, &err.message),
        };
    }
    if version == 3 {
        if op == "auth" && boltty_core::faults::token_in_log() {
            eprintln!("boltty: request {request}");
        }
        if op == "auth" {
            *eligible &= platform::owner_eligible(stream).unwrap_or(false);
            if !*eligible {
                *owner = false;
            }
            if obj
                .keys()
                .any(|k| !matches!(k.as_str(), "v" | "id" | "op" | "token"))
            {
                return error(id, "invalid_request", "Unknown auth field");
            }
            let supplied = obj.get("token").and_then(Value::as_str).unwrap_or("");
            // Compare the full capability without reporting any credential detail.
            let valid = token.is_some_and(|expected| {
                let mut diff = expected.len() ^ supplied.len();
                for (a, b) in expected.bytes().zip(supplied.bytes()) {
                    diff |= usize::from(a ^ b);
                }
                diff == 0
            });
            if !*eligible || !valid {
                return error(id, "permission_denied", "Owner authentication denied");
            }
            let Some(n) = id_str
                .parse::<u64>()
                .ok()
                .filter(|n| n.to_string() == id_str)
            else {
                return error(id, "invalid_request", "Owner ids must be decimal u64");
            };
            *owner = true;
            *last_id = Some(n);
            ids.clear();
            return json!({"id":id,"ok":true,"result":{"authenticated":true}});
        }
        // The planted fault `stop-op-for-anyone` takes server_stop from any client.
        let anyone = op == "server_stop" && boltty_core::faults::stop_op_for_anyone()
            || boltty_core::faults::non_owner_window_op()
                && matches!(
                    op,
                    "windows_list"
                        | "window_close"
                        | "tab_move"
                        | "tabs_move"
                        | "windows_merge"
                        | "window_reopen"
                        | "window_end"
                )
            || boltty_core::faults::parcel_from_pane() && op == "parcel_get"
            || boltty_core::faults::drag_token_grants_pane() && op == "tab_move" && obj.get("token").is_some_and(Value::is_string);
        if !*owner && !anyone {
            return error(id, "permission_denied", "Owner authentication required");
        }
        if op == "server_stop" {
            if obj.keys().any(|k| !matches!(k.as_str(), "v" | "id" | "op")) {
                return error(id, "invalid_request", "Unknown server_stop field");
            }
            return json!({"id":id,"ok":true,"result":{"stopping":true,"server_pid":std::process::id(),
                "panes":engine.tab_ids().len()}});
        }
        if op == "update_server" {
            return match boltty_core::handover::update::request_update(engine, request) {
                Ok(result) => json!({"id":id,"ok":true,"result":result}),
                Err(err) => error(id, &err.code, &err.message),
            };
        }
        if op == "focus_set" {
            if obj.keys().any(|k| !matches!(k.as_str(), "v" | "id" | "op" | "tab_id")) {
                return error(id, "invalid_request", "Unknown focus field");
            }
            let tab = match obj.get("tab_id") {
                Some(Value::String(tab)) if !tab.is_empty() => Some(tab.as_str()),
                Some(Value::Null) => None,
                _ => return error(id, "invalid_request", "tab_id must be a string or null"),
            };
            return match engine.set_window_focus(connection, tab) {
                Ok(()) => json!({"id":id,"ok":true,"result":{}}),
                Err(err) => error(id, &err.code, &err.message),
            };
        }
        return match engine.owner_request(op, request) {
            Ok(result) => json!({"id":id,"ok":true,"result":result}),
            Err(err) => error(id, &err.code, &err.message),
        };
    }
    // Namespaced core actions are exposed only by the explicit v2 envelope.
    if version == 1 && op.starts_with("v2.") {
        return error(
            id,
            "unknown_operation",
            "Action operations require protocol v2",
        );
    }
    let action;
    let op = if version == 2 {
        action = format!("v2.{op}");
        action.as_str()
    } else {
        op
    };
    match engine.request(op, request, *owner) {
        Ok(result) => json!({"id":id,"ok":true,"result":result}),
        Err(err) => error(id, &err.code, &err.message),
    }
}
