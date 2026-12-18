//! The near side of lanes: many connections to a remote session server over one child process's standard input
//! and output (one `ssh` channel to `boltty-server --stdio --lanes`). The format is the far side's
//! (`boltty_server::lanes`, design `ssh-lanes.md`); its constants are repeated here so this crate does not depend on
//! the server's. [`crate::Client::connect_lanes`] runs the client over one lane, as over a local socket.
//!
//! [`Lanes::open`] gives a [`Lane`]: a byte stream that reads and writes like a connection to a local socket, already
//! authenticated as the owner when the far side may be. Each lane has a window of 262144 bytes in each direction;
//! reading a lane gives credit back, and the writer takes lanes in turn, one frame each, so a large reply never
//! holds up another lane's typing.

use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Read, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

const MAGIC: &[u8; 8] = b"BLTYLNS1";
const OPEN: u8 = 1;
const DATA: u8 = 2;
const CLOSE: u8 = 3;
const CREDIT: u8 = 4;
const ERROR: u8 = 5;
const MAX_PAYLOAD: usize = 16384;
const WINDOW: u64 = 262_144;
/// The longest remote text kept from a CLOSE or ERROR, as received; the caller shows it as plain text.
const MAX_REASON: usize = 1024;

#[derive(Default)]
struct LaneState {
    /// Bytes from the server not yet read.
    inbox: VecDeque<u8>,
    /// Bytes written, not yet sent.
    outbox: VecDeque<u8>,
    /// Bytes the far side will still accept.
    window_out: u64,
    /// Credit earned by reading, not yet sent.
    credit: u64,
    /// The far side closed the lane, with its reason if it gave one.
    closed: Option<String>,
    /// This side closed the lane: a CLOSE goes out once the outbox is sent.
    closing: bool,
    /// Closed here at once ([`Lane::shutdown`]): reads end and writes fail, whatever the far side does.
    shut: bool,
}

#[derive(Default)]
struct State {
    lanes: BTreeMap<u32, LaneState>,
    /// Lanes to announce with OPEN.
    opening: VecDeque<u32>,
    next: u32,
    turn: u32,
    /// The bridge ended: its ERROR text, or that its stream ended.
    ended: Option<String>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

/// The most of ssh's error output kept for a failure's text.
const SAID_LIMIT: usize = 64 * 1024;

/// Why lanes could not start: Boltty's reason, what ssh wrote to its error output (a refusal, a host-key warning; raw,
/// for the caller to show as plain text) and ssh's exit status.
#[derive(Debug)]
pub struct StartFailure {
    pub reason: String,
    pub said: String,
    pub status: Option<i32>,
}

impl std::fmt::Display for StartFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.said.lines().rev().find(|line| !line.trim().is_empty()) {
            Some(line) => write!(f, "{}", plain(line.as_bytes())),
            None => f.write_str(&self.reason),
        }
    }
}

/// One child process carrying lanes.
pub struct Lanes {
    shared: Arc<Shared>,
    child: Mutex<Child>,
}

/// Remote text, shown as plain text: control characters removed and the length bounded.
pub fn plain(text: &[u8]) -> String {
    String::from_utf8_lossy(&text[..text.len().min(MAX_REASON)]).chars().filter(|c| !c.is_control()).collect()
}

fn header(lane: u32, kind: u8, len: usize) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&lane.to_le_bytes());
    out[4] = kind;
    out[6..8].copy_from_slice(&(len as u16).to_le_bytes());
    out
}

impl Lanes {
    /// Starts `command` (an `ssh` running `boltty-server --stdio --lanes`) and exchanges the magic. Its standard
    /// error is left to the caller's setup of `command`.
    pub fn start(command: Command) -> Result<Lanes, StartFailure> {
        Self::start_with(command, |_| {})
    }

    /// As [`Lanes::start`], telling `spawned` the child's pid as soon as it runs, before the handshake: ssh may ask
    /// its questions (through askpass) while it signs in, and only that process and its children may ask.
    pub fn start_with(mut command: Command, spawned: impl FnOnce(u32)) -> Result<Lanes, StartFailure> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let failed = |reason: String| StartFailure { reason, said: String::new(), status: None };
        let mut child = command.spawn().map_err(|e| failed(format!("cannot start ssh: {e}")))?;
        spawned(child.id());
        // What ssh writes to its error output (a refusal, a host key warning), kept for the failure's text.
        let said = Arc::new(Mutex::new(Vec::new()));
        let collector = child.stderr.take().map(|mut stderr| {
            let said = said.clone();
            thread::spawn(move || {
                let mut buffer = [0u8; 4096];
                while let Ok(n) = stderr.read(&mut buffer) {
                    if n == 0 {
                        break;
                    }
                    let mut kept = said.lock().unwrap();
                    let room = SAID_LIMIT.saturating_sub(kept.len());
                    kept.extend_from_slice(&buffer[..n.min(room)]);
                }
            })
        });
        let mut stdin = child.stdin.take().ok_or_else(|| failed("no input to the bridge".into()))?;
        let mut stdout = child.stdout.take().ok_or_else(|| failed("no output from the bridge".into()))?;
        let _ = stdin.write_all(MAGIC).and_then(|()| stdin.flush());
        let mut magic = [0u8; 8];
        if stdout.read_exact(&mut magic).is_err() || &magic != MAGIC {
            // ssh ends by itself after a refusal; anything else that does not answer is ended here.
            drop(stdin);
            let status = match child.try_wait() {
                Ok(Some(status)) => Some(status),
                _ => {
                    thread::sleep(Duration::from_millis(200));
                    let _ = child.kill();
                    child.wait().ok()
                },
            };
            if let Some(collector) = collector {
                let _ = collector.join();
            }
            let said = String::from_utf8_lossy(&said.lock().unwrap()).into_owned();
            return Err(StartFailure {
                reason: "the remote side is not a Boltty session server bridge".into(),
                said,
                status: status.and_then(|status| status.code()),
            });
        }
        let shared = Arc::new(Shared { state: Mutex::new(State { next: 1, ..State::default() }), changed: Condvar::new() });
        {
            let shared = shared.clone();
            thread::spawn(move || read_frames(&shared, stdout));
        }
        {
            let shared = shared.clone();
            thread::spawn(move || write_frames(&shared, stdin));
        }
        Ok(Lanes { shared, child: Mutex::new(child) })
    }

    /// Opens a new lane: a new connection to the remote server.
    pub fn open(&self) -> io::Result<Lane> {
        let mut state = self.shared.state.lock().unwrap();
        if let Some(reason) = &state.ended {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, reason.clone()));
        }
        let id = state.next;
        state.next += 1;
        state.lanes.insert(id, LaneState { window_out: WINDOW, ..LaneState::default() });
        state.opening.push_back(id);
        drop(state);
        self.shared.changed.notify_all();
        Ok(Lane(Arc::new(Handle { shared: self.shared.clone(), id, timeout: Mutex::new(None) })))
    }

    /// Why the bridge ended, once it has.
    pub fn ended(&self) -> Option<String> {
        self.shared.state.lock().unwrap().ended.clone()
    }
}

impl Drop for Lanes {
    fn drop(&mut self) {
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// One connection to the remote server. Clones share the lane: a client reads through one and writes through
/// another. The lane closes when the last clone goes.
#[derive(Clone)]
pub struct Lane(Arc<Handle>);

struct Handle {
    shared: Arc<Shared>,
    id: u32,
    /// How long a read waits for bytes before it fails with `TimedOut`, as a socket's read timeout does.
    timeout: Mutex<Option<Duration>>,
}

impl Read for Lane {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let Handle { shared, id, timeout } = &*self.0;
        let deadline = timeout.lock().unwrap().map(|wait| Instant::now() + wait);
        let mut state = shared.state.lock().unwrap();
        loop {
            let ended = state.ended.clone();
            let lane = state.lanes.get_mut(id).ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
            if !lane.inbox.is_empty() {
                let n = buf.len().min(lane.inbox.len());
                for (slot, byte) in buf.iter_mut().zip(lane.inbox.drain(..n)) {
                    *slot = byte;
                }
                lane.credit += n as u64;
                drop(state);
                shared.changed.notify_all();
                return Ok(n);
            }
            if lane.closed.is_some() || lane.shut || ended.is_some() {
                return Ok(0);
            }
            state = match deadline {
                None => shared.changed.wait(state).unwrap(),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(io::Error::from(io::ErrorKind::TimedOut));
                    }
                    shared.changed.wait_timeout(state, left).unwrap().0
                },
            };
        }
    }
}

impl Write for Lane {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let Handle { shared, id, .. } = &*self.0;
        let mut state = shared.state.lock().unwrap();
        if let Some(reason) = &state.ended {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, reason.clone()));
        }
        let lane = state.lanes.get_mut(id).ok_or_else(|| io::Error::from(io::ErrorKind::NotConnected))?;
        if let Some(reason) = &lane.closed {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, reason.clone()));
        }
        if lane.shut {
            return Err(io::Error::from(io::ErrorKind::BrokenPipe));
        }
        lane.outbox.extend(buf);
        drop(state);
        shared.changed.notify_all();
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Lane {
    /// Why the far side closed this lane, if it gave a reason (plain text).
    pub fn closed_reason(&self) -> Option<String> {
        let Handle { shared, id, .. } = &*self.0;
        shared.state.lock().unwrap().lanes.get(id).and_then(|lane| lane.closed.clone())
    }

    /// How long a read waits for bytes; None waits for ever.
    pub fn set_read_timeout(&self, wait: Option<Duration>) {
        *self.0.timeout.lock().unwrap() = wait;
    }

    /// Closes the lane now for every clone: reads end, writes fail, and the far side is told.
    pub fn shutdown(&self) {
        self.0.close();
    }

    /// Blocks until the lane is gone: the far side closed it, it was shut here, or the connection carrying it ended.
    /// It reads nothing, so the lane's bytes stay for its reader.
    pub(crate) fn wait_gone(&self) {
        let Handle { shared, id, .. } = &*self.0;
        let mut state = shared.state.lock().unwrap();
        loop {
            let gone = state.ended.is_some()
                || state.lanes.get(id).is_none_or(|lane| lane.closed.is_some() || lane.shut);
            if gone {
                return;
            }
            state = shared.changed.wait(state).unwrap();
        }
    }
}

impl Handle {
    fn close(&self) {
        let mut state = self.shared.state.lock().unwrap();
        if let Some(lane) = state.lanes.get_mut(&self.id) {
            if lane.closed.is_some() {
                state.lanes.remove(&self.id);
            } else {
                lane.closing = true;
                lane.shut = true;
            }
        }
        drop(state);
        self.shared.changed.notify_all();
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.close();
    }
}

fn read_frames(shared: &Arc<Shared>, mut stdout: ChildStdout) {
    let reason = loop {
        let mut head = [0u8; 8];
        if stdout.read_exact(&mut head).is_err() {
            break "the connection to the remote server ended".to_owned();
        }
        let lane = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let kind = head[4];
        let len = usize::from(u16::from_le_bytes([head[6], head[7]]));
        if head[5] != 0 || len > MAX_PAYLOAD {
            break "the remote server sent a broken frame".to_owned();
        }
        let mut payload = vec![0u8; len];
        if stdout.read_exact(&mut payload).is_err() {
            break "the connection to the remote server ended".to_owned();
        }
        let mut state = shared.state.lock().unwrap();
        match kind {
            DATA => {
                let Some(open) = state.lanes.get_mut(&lane) else { continue };
                open.inbox.extend(payload);
            },
            CLOSE => {
                if let Some(open) = state.lanes.get_mut(&lane) {
                    open.closed = Some(plain(&payload));
                    if open.closing {
                        state.lanes.remove(&lane);
                    }
                }
            },
            CREDIT if payload.len() == 4 => {
                if let Some(open) = state.lanes.get_mut(&lane) {
                    let amount = u64::from(u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]));
                    open.window_out = open.window_out.saturating_add(amount);
                }
            },
            ERROR => break plain(&payload),
            _ => break "the remote server sent a broken frame".to_owned(),
        }
        drop(state);
        shared.changed.notify_all();
    };
    shared.state.lock().unwrap().ended = Some(reason);
    shared.changed.notify_all();
}

fn write_frames(shared: &Arc<Shared>, mut stdin: ChildStdin) {
    loop {
        let frames: Vec<(u32, u8, Vec<u8>)> = {
            let mut state = shared.state.lock().unwrap();
            loop {
                if state.ended.is_some() {
                    return;
                }
                let mut frames: Vec<(u32, u8, Vec<u8>)> = state.opening.drain(..).map(|id| (id, OPEN, Vec::new())).collect();
                for (id, lane) in state.lanes.iter_mut() {
                    if lane.credit > 0 {
                        let amount = lane.credit.min(u64::from(u32::MAX)) as u32;
                        lane.credit -= u64::from(amount);
                        frames.push((*id, CREDIT, amount.to_le_bytes().to_vec()));
                    }
                }
                let ids: Vec<u32> = state.lanes.keys().copied().collect();
                let start = ids.iter().position(|id| *id > state.turn).unwrap_or(0);
                let mut served = None;
                for id in ids[start..].iter().chain(&ids[..start]) {
                    let lane = state.lanes.get_mut(id).unwrap();
                    let n = (lane.outbox.len() as u64).min(lane.window_out).min(MAX_PAYLOAD as u64) as usize;
                    if n > 0 && lane.closed.is_none() {
                        lane.window_out -= n as u64;
                        frames.push((*id, DATA, lane.outbox.drain(..n).collect()));
                        served = Some(*id);
                    }
                }
                if let Some(id) = served {
                    state.turn = id;
                }
                let done: Vec<u32> = state
                    .lanes
                    .iter()
                    .filter(|(_, lane)| lane.closing && (lane.outbox.is_empty() || lane.closed.is_some()))
                    .map(|(id, _)| *id)
                    .collect();
                for id in done {
                    let lane = state.lanes.remove(&id);
                    if lane.is_some_and(|lane| lane.closed.is_none()) {
                        frames.push((id, CLOSE, Vec::new()));
                    }
                }
                if !frames.is_empty() {
                    break frames;
                }
                state = shared.changed.wait(state).unwrap();
            }
        };
        for (lane, kind, payload) in &frames {
            if stdin.write_all(&header(*lane, *kind, payload.len())).and_then(|()| stdin.write_all(payload)).is_err() {
                return;
            }
        }
        if stdin.flush().is_err() {
            return;
        }
    }
}
