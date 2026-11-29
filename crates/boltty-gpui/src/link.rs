//! The pane's connection to the session server. A background thread waits for the server's change notices
//! and fetches the pane's (masked) snapshot itself, so the window thread never waits on the socket.
//!
//! Output floods are batched the way Zed batches its terminal events: the first change after a quiet spell is
//! fetched at once, for the lowest latency; after that, changes are gathered for 4 ms (or 100 notices) and one
//! snapshot covers them all.
//!
//! While a command runs (no prompt mark waiting) the thread also asks the server who waits for the pane's input,
//! every [`LINE_POLL`], for the command input inside REPLs (`input_state`'s `line_read`): a program can start or
//! stop reading a line without writing anything, so no change notice would tell.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use boltty_api::Client;
use boltty_core::TerminalSnapshot;
use serde_json::{Value, json};

use crate::request_log;

const GATHER: Duration = Duration::from_millis(4);
const GATHER_NOTICES: usize = 100;
/// How long the server holds a change request open before answering "nothing new".
const WAIT_MS: u64 = 1000;

pub enum Update {
    /// The screen, and the server's command blocks placed on it (from the same generation).
    Snapshot(Arc<TerminalSnapshot>, Arc<Value>),
    /// The server went away or refused us; the window shows the reason and stops updating.
    Lost(String),
    /// The shell the window started in the pane has exited.
    Finished,
    /// Who waits for the pane's input while a command runs (`input_state.line_read`, null for nobody, also once the
    /// shell prompts again), and when the thread asked.
    Line(Value, Instant),
}

/// How often the thread asks who waits for input while a command runs.
const LINE_POLL: Duration = Duration::from_millis(150);

/// How often the thread asks whether the pane's shell has exited.
const EXIT_CHECK: Duration = Duration::from_millis(250);

pub struct Link {
    stop: Arc<AtomicBool>,
    lane: Client,
    worker: Option<thread::JoinHandle<()>>,
}

impl Link {
    /// Starts watching `tab`; updates arrive on the returned channel.
    /// With `watch_exit`, an `Update::Finished` is sent once the pane's shell exits.
    pub fn start(
        client: &Client,
        tab: String,
        watch_exit: bool,
    ) -> Result<(Self, async_channel::Receiver<Update>), String> {
        let lane = client
            .fork_owner()
            .map_err(|error| format!("opening a second server connection: {error}"))?;
        let fetch = client
            .fork_owner()
            .map_err(|error| format!("opening a third server connection: {error}"))?;
        let (sender, receiver) = async_channel::unbounded();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let waiter = lane.clone();
        let worker = thread::Builder::new()
            .name("pane-updates".into())
            .spawn(move || watch(&waiter, &fetch, &tab, watch_exit, &sender, &stopping))
            .map_err(|error| format!("starting the update thread: {error}"))?;
        Ok((
            Self {
                stop,
                lane,
                worker: Some(worker),
            },
            receiver,
        ))
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.lane.disconnect();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn watch(
    lane: &Client,
    fetch: &Client,
    tab: &str,
    watch_exit: bool,
    sender: &async_channel::Sender<Update>,
    stop: &AtomicBool,
) {
    let mut revision = 0;
    let mut exit_checked = Instant::now();
    let mut quiet_since = Instant::now();
    let send = |update: Update| sender.send_blocking(update).is_ok();
    // A command runs (the last blocks showed no prompt waiting): ask who reads, and say so once it stops.
    let mut running;
    let mut line_asked = Instant::now();
    let mut line_said = false;
    let runs = |blocks: &Value| {
        blocks["prompt"]["integrated"] == true && blocks["prompt"]["at_prompt"] != true
    };
    // The first screen, before any change.
    match fetch_snapshot(fetch, tab) {
        Ok((snapshot, blocks)) => {
            running = runs(&blocks);
            if !send(Update::Snapshot(Arc::new(snapshot), Arc::new(blocks))) {
                return;
            }
        }
        Err(error) => {
            send(Update::Lost(format!("reading the pane: {}", error.message)));
            return;
        }
    }
    while !stop.load(Ordering::Acquire) {
        if running && line_asked.elapsed() >= LINE_POLL {
            line_asked = Instant::now();
            let line = request_log::exchange(fetch, 4, "input_state", &json!({"tab_id": tab}))
                .map(|reply| reply["line_read"].clone())
                .unwrap_or(Value::Null);
            line_said = true;
            if !send(Update::Line(line, line_asked)) {
                return;
            }
        } else if !running && line_said {
            line_said = false;
            if !send(Update::Line(Value::Null, Instant::now())) {
                return;
            }
        }
        if watch_exit && exit_checked.elapsed() >= EXIT_CHECK {
            exit_checked = Instant::now();
            if shell_finished(fetch, tab) {
                send(Update::Finished);
                return;
            }
        }
        let wait_ms = if running {
            u64::try_from(LINE_POLL.as_millis()).unwrap_or(WAIT_MS)
        } else if watch_exit {
            u64::try_from(EXIT_CHECK.as_millis()).unwrap_or(WAIT_MS)
        } else {
            WAIT_MS
        };
        let next = match wait_change(lane, revision, wait_ms) {
            Ok(next) => next,
            Err(message) => {
                if !stop.load(Ordering::Acquire) {
                    send(Update::Lost(message));
                }
                return;
            }
        };
        if next == revision {
            continue;
        }
        revision = next;
        // A change after a quiet spell is drawn at once; inside a flood, gather before fetching.
        if quiet_since.elapsed() < GATHER {
            revision = gather(lane, revision);
        }
        quiet_since = Instant::now();
        // The change notice is the whole session's: when this pane's screen is the one already held (the server
        // answers "unchanged" for its generation), there is nothing to draw.
        let held = fetch.cached_generation(tab);
        match fetch_snapshot(fetch, tab) {
            Ok(_) if held.is_some() && fetch.cached_generation(tab) == held => {}
            Ok((snapshot, blocks)) => {
                running = runs(&blocks);
                if !send(Update::Snapshot(Arc::new(snapshot), Arc::new(blocks))) {
                    return;
                }
            }
            Err(error) => {
                send(Update::Lost(format!("reading the pane: {}", error.message)));
                return;
            }
        }
    }
}

/// The pane's snapshot and blocks, the request noted in the request log, and one `image_pixels` line for each image
/// whose pixels came with it (an image's pixels come once, however often it is placed). The planted fault
/// `image-pixels-per-placement` fetches them again for every further placement of an image.
fn fetch_snapshot(
    fetch: &Client,
    tab: &str,
) -> Result<(TerminalSnapshot, Value), boltty_core::CoreError> {
    request_log::note("snapshot");
    let before = fetch.pixels_received();
    let mut result = fetch.snapshot_with_blocks(tab);
    if crate::control_record::Faults::from_environment().image_pixels_per_placement()
        && let Ok((snapshot, _)) = &result
    {
        let images: std::collections::HashSet<u64> = snapshot
            .images
            .iter()
            .map(|image| image.image_key)
            .collect();
        for _ in images.len()..snapshot.images.len() {
            fetch.forget_pixels();
            result = fetch.snapshot_with_blocks(tab);
        }
    }
    for _ in before..fetch.pixels_received() {
        request_log::note("image_pixels");
    }
    result
}

fn shell_finished(client: &Client, tab: &str) -> bool {
    // A failed check is not an exit: the next change notice reports a lost server.
    request_log::exchange(client, 3, "finished_shells", &json!({})).is_ok_and(|finished| {
        finished["tab_ids"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(tab)))
    })
}

fn wait_change(lane: &Client, after: u64, timeout_ms: u64) -> Result<u64, String> {
    let result = request_log::exchange(
        lane,
        3,
        "window_changes",
        &json!({"after": after, "timeout_ms": timeout_ms}),
    )
    .map_err(|error| format!("waiting for pane changes: {}", error.message))?;
    result["revision"]
        .as_u64()
        .ok_or_else(|| "the server sent an invalid change notice".to_owned())
}

/// Takes further change notices for up to 4 ms or 100 notices; returns the newest revision seen.
fn gather(lane: &Client, mut revision: u64) -> u64 {
    let end = Instant::now() + GATHER;
    for _ in 0..GATHER_NOTICES {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        // The server's wait has millisecond resolution; one millisecond is the shortest wait it takes.
        let wait_ms = u64::try_from(left.as_millis()).unwrap_or(1).max(1);
        match wait_change(lane, revision, wait_ms) {
            Ok(next) if next != revision => revision = next,
            _ => break,
        }
    }
    revision
}
