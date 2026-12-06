//! `boltty-server --stdio --lanes`: many connections to the session server over one byte stream (one ssh channel).
//!
//! The format is in the design `ssh-lanes.md`; in short: both sides first write the magic `BLTYLNS1`, then frames
//! of an 8-byte header (lane u32, kind u8, reserved u8 = 0, payload length u16, little endian) and a payload of at
//! most 16384 bytes. The near side opens lanes; each lane here is one connection to the server's local socket, so the
//! server judges every lane's peer (this process) exactly as it judges a local client. Each lane may have 262144
//! bytes in flight in each direction; the receiver gives credit back as it hands bytes on, so one slow lane never
//! holds up another. The writer takes the lanes in turn, one frame each, so a large reply cannot hold up typing.
//!
//! A lane's connection is authenticated here as the owner when this process may be the owner (it was not started
//! inside one of the server's panes) and the server's token file can be read: the token never crosses the stream.
//! The near side's requests on the lane then go on from id 1.
//!
//! Every broken frame ends the bridge with an ERROR naming it; the server and its shells go on. End of input ends
//! the bridge the same way, without an ERROR.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::{self, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::Path,
    sync::{Arc, Condvar, Mutex},
    thread,
};

use boltty_client::faults::Faults;
use serde_json::{Value, json};

/// The first bytes each side writes.
pub const MAGIC: &[u8; 8] = b"BLTYLNS1";
pub const OPEN: u8 = 1;
pub const DATA: u8 = 2;
pub const CLOSE: u8 = 3;
pub const CREDIT: u8 = 4;
pub const ERROR: u8 = 5;
/// The largest payload of one frame.
pub const MAX_PAYLOAD: usize = 16384;
/// Bytes a lane may have in flight in each direction before the receiver gives credit back.
pub const WINDOW: u64 = 262_144;
/// Lanes open at once.
pub const MAX_LANES: usize = 256;
/// The largest window credit may build up to.
const MAX_WINDOW: u64 = 1 << 31;
/// The longest reason a CLOSE or ERROR carries.
const MAX_REASON: usize = 1024;

/// One lane's state, shared by the stream's reader and writer and the lane's own two threads.
struct Lane {
    /// Bytes from the server not yet sent on the stream.
    out: VecDeque<u8>,
    /// Bytes the near side will still accept on this lane.
    window_out: u64,
    /// Bytes the near side may still send before it needs credit.
    window_in: u64,
    /// Bytes from the near side not yet written to the server.
    to_server: VecDeque<u8>,
    /// Credit earned by writing to the server, not yet sent.
    credit: u64,
    /// The server closed the connection: a CLOSE follows the last of `out`.
    server_done: bool,
    /// The near side closed the lane: the connection ends once `to_server` is written.
    near_done: bool,
    socket: UnixStream,
}

/// Everything the threads share.
#[derive(Default)]
struct State {
    lanes: BTreeMap<u32, Lane>,
    /// Lanes that ended; frames for them that cross a CLOSE are ignored.
    closed: BTreeSet<u32>,
    /// The highest lane id opened so far.
    last: u32,
    /// Frames to send before any lane's data: CLOSE, CREDIT, ERROR.
    control: VecDeque<(u32, u8, Vec<u8>)>,
    /// The lane the writer served last, so it goes on with the next one.
    turn: u32,
    /// The bridge is ending: the writer sends what is queued and stops.
    ending: bool,
    /// The planted fault `bridge-serial`: the lane whose request went to the server and whose reply line has not
    /// come back; no other lane's bytes go to the server meanwhile (one request at a time, as plain --stdio).
    busy: Option<u32>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    faults: Faults,
}

/// A frame's header, written before its payload.
pub fn header(lane: u32, kind: u8, len: usize) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[..4].copy_from_slice(&lane.to_le_bytes());
    out[4] = kind;
    out[6..8].copy_from_slice(&(len as u16).to_le_bytes());
    out
}

/// Runs the bridge on standard input and output until input ends or a broken frame arrives. `socket` is the
/// session server's socket; the server is started first if none runs, as plain `--stdio` does.
pub fn bridge(socket: &Path, config_path: Option<&Path>, flags: boltty_state::config::StartupOverrides) -> Result<(), String> {
    // Start the server if none runs, as plain --stdio does; the lanes then connect on their own.
    let mut config = boltty_state::config::Config::load(config_path)?;
    flags.apply(&mut config);
    if let Ok((client, _)) = boltty_client::session::connect_start_configured(socket, true, config_path, flags.post_ai) {
        client.disconnect();
    }
    let mut stdout = io::stdout().lock();
    stdout.write_all(MAGIC).and_then(|()| stdout.flush()).map_err(|e| format!("cannot write: {e}"))?;
    drop(stdout);
    let mut input = BufReader::new(io::stdin().lock());
    let mut magic = [0u8; 8];
    if input.read_exact(&mut magic).is_err() || &magic != MAGIC {
        eprintln!("boltty-server: not a lane stream");
        std::process::exit(2);
    }
    let shared = Arc::new(Shared {
        state: Mutex::new(State::default()),
        changed: Condvar::new(),
        faults: Faults::from_environment(),
    });
    let writer = {
        let shared = shared.clone();
        thread::spawn(move || write_frames(&shared))
    };
    let outcome = read_frames(&mut input, &shared, socket);
    if let Err(reason) = &outcome {
        shared.state.lock().unwrap().control.push_back((0, ERROR, reason.as_bytes().to_vec()));
    }
    {
        let mut state = shared.state.lock().unwrap();
        state.ending = true;
        for lane in state.lanes.values() {
            let _ = lane.socket.shutdown(std::net::Shutdown::Both);
        }
    }
    shared.changed.notify_all();
    let _ = writer.join();
    if shared.faults.is("bridge-ends-server") {
        // The planted fault: the bridge takes the server down with it.
        if let Ok(server) = boltty_client::lifecycle::running(socket)
            && let Some(server) = server
        {
            let _ = boltty_client::lifecycle::stop(server, socket);
        }
    }
    outcome
}

/// Reads the near side's frames until input ends (Ok) or a frame is broken (Err with the ERROR's text).
fn read_frames(input: &mut impl Read, shared: &Arc<Shared>, socket: &Path) -> Result<(), String> {
    let unchecked = shared.faults.is("no-size-check");
    loop {
        let mut head = [0u8; 8];
        if input.read_exact(&mut head).is_err() {
            return Ok(());
        }
        let lane = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let kind = head[4];
        let len = usize::from(u16::from_le_bytes([head[6], head[7]]));
        if head[5] != 0 {
            return Err("bad frame: reserved byte set".into());
        }
        if len > MAX_PAYLOAD && !unchecked {
            return Err(format!("bad frame: payload over {MAX_PAYLOAD}"));
        }
        let mut payload = vec![0u8; len];
        if input.read_exact(&mut payload).is_err() {
            return Ok(());
        }
        match kind {
            OPEN => open(shared, socket, lane)?,
            DATA => {
                let mut state = shared.state.lock().unwrap();
                let never = lane == 0 || lane > state.last;
                let Some(open) = state.lanes.get_mut(&lane) else {
                    if never {
                        return Err(format!("bad frame: lane {lane}"));
                    }
                    continue;
                };
                if payload.is_empty() {
                    return Err(format!("bad frame: lane {lane}"));
                }
                if payload.len() as u64 > open.window_in && !unchecked {
                    return Err(format!("bad frame: lane {lane} over its window"));
                }
                open.window_in = open.window_in.saturating_sub(payload.len() as u64);
                open.to_server.extend(payload);
                drop(state);
                shared.changed.notify_all();
            },
            CLOSE => {
                let mut state = shared.state.lock().unwrap();
                if let Some(open) = state.lanes.get_mut(&lane) {
                    open.near_done = true;
                }
                drop(state);
                shared.changed.notify_all();
            },
            CREDIT => {
                if payload.len() != 4 {
                    return Err(format!("bad frame: lane {lane} credit"));
                }
                let amount = u64::from(u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]));
                let mut state = shared.state.lock().unwrap();
                let never = lane == 0 || lane > state.last;
                match state.lanes.get_mut(&lane) {
                    Some(open) => {
                        open.window_out += amount;
                        if open.window_out > MAX_WINDOW {
                            return Err(format!("bad frame: lane {lane} credit"));
                        }
                    },
                    None if never => return Err(format!("bad frame: lane {lane}")),
                    None => {},
                }
                drop(state);
                shared.changed.notify_all();
            },
            other => return Err(format!("bad frame: unknown kind {other}")),
        }
    }
}

/// Opens lane `lane`: one connection to the server, authenticated as the owner when this process may be.
fn open(shared: &Arc<Shared>, socket: &Path, lane: u32) -> Result<(), String> {
    {
        let mut state = shared.state.lock().unwrap();
        if lane == 0 || lane <= state.last || lane > i32::MAX as u32 {
            return Err(format!("bad frame: lane {lane}"));
        }
        state.last = lane;
        if state.lanes.len() >= MAX_LANES {
            state.closed.insert(lane);
            state.control.push_back((lane, CLOSE, b"too many lanes".to_vec()));
            drop(state);
            shared.changed.notify_all();
            return Ok(());
        }
    }
    let connection = match connect(socket) {
        Ok(connection) => connection,
        Err(reason) => {
            let mut state = shared.state.lock().unwrap();
            state.closed.insert(lane);
            let mut reason = reason.into_bytes();
            reason.truncate(MAX_REASON);
            state.control.push_back((lane, CLOSE, reason));
            drop(state);
            shared.changed.notify_all();
            return Ok(());
        },
    };
    let (reader, writer) = match (connection.try_clone(), connection.try_clone()) {
        (Ok(reader), Ok(writer)) => (reader, writer),
        _ => return Err("cannot keep a lane's connection".into()),
    };
    shared.state.lock().unwrap().lanes.insert(
        lane,
        Lane {
            out: VecDeque::new(),
            window_out: WINDOW,
            window_in: WINDOW,
            to_server: VecDeque::new(),
            credit: 0,
            server_done: false,
            near_done: false,
            socket: connection,
        },
    );
    {
        let shared = shared.clone();
        thread::spawn(move || from_server(&shared, lane, reader));
    }
    {
        let shared = shared.clone();
        thread::spawn(move || to_server(&shared, lane, writer));
    }
    Ok(())
}

/// Connects to the server and, when this process may be the owner, authenticates with id 0, so the near side's
/// requests go on from id 1 as on a fresh owner connection.
fn connect(socket: &Path) -> Result<UnixStream, String> {
    let mut stream = UnixStream::connect(socket).map_err(|e| format!("cannot reach the session server: {e}"))?;
    let Ok(token) = boltty_core::platform::owner_token(socket, false) else { return Ok(stream) };
    let request = json!({"v": 3, "id": "0", "op": "auth", "token": token});
    let mut line = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
    line.push(b'\n');
    stream.write_all(&line).map_err(|e| format!("cannot reach the session server: {e}"))?;
    // Read the reply a byte at a time, so nothing after it is taken from the lane.
    let mut reply = Vec::new();
    let mut byte = [0u8; 1];
    while reply.len() < 4096 {
        match stream.read(&mut byte) {
            Ok(1) if byte[0] == b'\n' => break,
            Ok(1) => reply.push(byte[0]),
            _ => return Err("the session server closed the lane".into()),
        }
    }
    // A refused auth leaves an agent's connection, as for any other client.
    let _owner = serde_json::from_slice::<Value>(&reply).is_ok_and(|reply| reply["ok"] == true);
    Ok(stream)
}

/// A lane's server-to-near thread: reads the server's bytes into the lane's queue, at most a window ahead.
fn from_server(shared: &Arc<Shared>, lane: u32, mut socket: UnixStream) {
    let mut buffer = vec![0u8; MAX_PAYLOAD];
    loop {
        {
            let mut state = shared.state.lock().unwrap();
            loop {
                match state.lanes.get(&lane) {
                    None => return,
                    Some(open) if (open.out.len() as u64) < WINDOW || state.ending => break,
                    Some(_) => state = shared.changed.wait(state).unwrap(),
                }
            }
        }
        let read = socket.read(&mut buffer);
        let mut state = shared.state.lock().unwrap();
        let Some(open) = state.lanes.get_mut(&lane) else { return };
        match read {
            Ok(0) | Err(_) => {
                open.server_done = true;
                if state.busy == Some(lane) {
                    state.busy = None;
                }
                drop(state);
                shared.changed.notify_all();
                return;
            },
            Ok(n) => {
                open.out.extend(&buffer[..n]);
                if state.busy == Some(lane) && buffer[..n].contains(&b'\n') {
                    state.busy = None;
                }
            },
        }
        drop(state);
        shared.changed.notify_all();
    }
}

/// A lane's near-to-server thread: writes the near side's bytes to the server and earns credit for them.
fn to_server(shared: &Arc<Shared>, lane: u32, mut socket: UnixStream) {
    let serial = shared.faults.is("bridge-serial");
    loop {
        let chunk: Vec<u8> = {
            let mut state = shared.state.lock().unwrap();
            loop {
                let ending = state.ending;
                let held = serial && state.busy.is_some_and(|busy| busy != lane);
                match state.lanes.get_mut(&lane) {
                    None => return,
                    Some(_) if held && !ending => state = shared.changed.wait(state).unwrap(),
                    Some(open) if !open.to_server.is_empty() => {
                        let n = open.to_server.len().min(MAX_PAYLOAD);
                        break open.to_server.drain(..n).collect();
                    },
                    Some(open) if open.near_done || ending => {
                        let _ = open.socket.shutdown(std::net::Shutdown::Both);
                        state.lanes.remove(&lane);
                        state.closed.insert(lane);
                        drop(state);
                        shared.changed.notify_all();
                        return;
                    },
                    Some(_) => state = shared.changed.wait(state).unwrap(),
                }
            }
        };
        let written = socket.write_all(&chunk);
        let mut state = shared.state.lock().unwrap();
        if serial && chunk.contains(&b'\n') {
            state.busy = Some(lane);
        }
        let Some(open) = state.lanes.get_mut(&lane) else { return };
        if written.is_err() {
            open.server_done = true;
        } else {
            // Credit is given back as bytes reach the server, so the near side never has more in flight here.
            open.credit += chunk.len() as u64;
            open.window_in += chunk.len() as u64;
        }
        drop(state);
        shared.changed.notify_all();
    }
}

/// The stream's writer: control frames first, then one frame of data per lane in turn, and a lane's CLOSE once its
/// data is out.
fn write_frames(shared: &Arc<Shared>) {
    let mut stdout = io::stdout().lock();
    loop {
        let frames: Vec<(u32, u8, Vec<u8>)> = {
            let mut state = shared.state.lock().unwrap();
            loop {
                let mut frames: Vec<(u32, u8, Vec<u8>)> = state.control.drain(..).collect();
                // Credit earned, in one frame per lane.
                for (id, lane) in state.lanes.iter_mut() {
                    if lane.credit > 0 {
                        let amount = lane.credit.min(u64::from(u32::MAX)) as u32;
                        lane.credit -= u64::from(amount);
                        frames.push((*id, CREDIT, amount.to_le_bytes().to_vec()));
                    }
                }
                // Data, from the lane after the one served last.
                let ids: Vec<u32> = state.lanes.keys().copied().collect();
                let start = ids.iter().position(|id| *id > state.turn).unwrap_or(0);
                for id in ids[start..].iter().chain(&ids[..start]) {
                    let lane = state.lanes.get_mut(id).unwrap();
                    let n = (lane.out.len() as u64).min(lane.window_out).min(MAX_PAYLOAD as u64) as usize;
                    if n > 0 {
                        lane.window_out -= n as u64;
                        frames.push((*id, DATA, lane.out.drain(..n).collect()));
                    }
                }
                if let Some((last, _, _)) = frames.iter().rev().find(|frame| frame.1 == DATA) {
                    state.turn = *last;
                }
                // A lane the server closed sends its CLOSE once its data is out.
                let done: Vec<u32> =
                    state.lanes.iter().filter(|(_, lane)| lane.server_done && lane.out.is_empty()).map(|(id, _)| *id).collect();
                for id in done {
                    if let Some(lane) = state.lanes.remove(&id) {
                        let _ = lane.socket.shutdown(std::net::Shutdown::Both);
                    }
                    state.closed.insert(id);
                    frames.push((id, CLOSE, Vec::new()));
                }
                if !frames.is_empty() {
                    break frames;
                }
                if state.ending {
                    return;
                }
                state = shared.changed.wait(state).unwrap();
            }
        };
        shared.changed.notify_all();
        let mut failed = false;
        for (lane, kind, payload) in &frames {
            if stdout.write_all(&header(*lane, *kind, payload.len())).and_then(|()| stdout.write_all(payload)).is_err() {
                failed = true;
                break;
            }
        }
        if failed || stdout.flush().is_err() {
            // The near side is gone; the reader sees its input end.
            return;
        }
        if frames.iter().any(|frame| frame.1 == ERROR) {
            return;
        }
    }
}
