//! The pane's connection to the session server. A background thread waits for the server's change notices
//! and fetches the pane's (masked) snapshot itself, so the window thread never waits on the socket.
//!
//! Output floods are batched the way Zed batches its terminal events: the first change after a quiet spell is
//! fetched at once, for the lowest latency; after that, the thread sleeps [`GATHER`], asks once for the newest
//! notice, and one snapshot covers every change of those 4 ms. (Asking again and again instead would be answered at
//! once each time, since a flooding program moves its pane's generation all the time.)
//!
//! A pane on a tab that is not shown fetches its screen at most every [`HIDDEN_REFRESH`] (enough for the tab's
//! unread mark) and at once when its tab is shown again: each screen costs the server a rebuild and a masking pass,
//! and busy programs in hidden tabs would otherwise keep it at work for screens nobody sees. While such a pane holds
//! an older screen than the server, it sleeps up to [`HIDDEN_NAP`] between change notices, for the same reason, and
//! [`Link::set_shown`] wakes it when its tab is shown.
//!
//! While a command runs (no prompt mark waiting) the thread also asks the server who waits for the pane's input,
//! for the command input inside REPLs (`input_state`'s `line_read`): a program can start or stop reading a line
//! without writing anything, so no change notice would tell. It asks every [`LINE_POLL`] for [`LINE_BUSY`] after the
//! pane last changed (a program that starts reading usually prints first) and every [`LINE_IDLE`] after that.
//!
//! The server's change wait also says when the pane's shell has finished, so the thread learns it without asking;
//! a server that does not say it (and the planted fault `exit-poll`) is asked every [`EXIT_CHECK`] instead.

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
/// The most change notices the planted fault `gather-asks` takes in one gathering, as before the thread slept instead.
const GATHER_NOTICES: usize = 100;
/// The longest a hidden pane with an older screen than the server's sleeps between change notices: short enough that
/// the end of its shell is still seen within half a second.
const HIDDEN_NAP: Duration = Duration::from_millis(250);
/// The longest change wait a server takes unless its hello says `long_waits`.
const WAIT_MS: u64 = 1000;
/// The longest change wait a server with `long_waits` takes.
const LONG_WAIT_MS: u64 = 30_000;

/// How long a pane with nothing to fetch or ask waits for a change. A change ends the wait at once, so only the
/// requests of quiet panes are saved: a window links every tab of the workspace, also those another window shows.
const QUIET_WAIT: Duration = Duration::from_secs(30);
/// How long a hidden pane running a command waits: once its tab is shown, the thread asks who reads the pane's
/// input at the latest this long after.
const HIDDEN_RUNNING_WAIT: Duration = Duration::from_secs(3);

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

/// How often the thread asks who waits for input while a command runs and the pane changed lately.
const LINE_POLL: Duration = Duration::from_millis(150);
/// How long after the pane's last change the thread keeps asking every [`LINE_POLL`].
const LINE_BUSY: Duration = Duration::from_secs(3);
/// How often it asks once the pane has been still for [`LINE_BUSY`].
const LINE_IDLE: Duration = Duration::from_secs(2);

/// How often the thread asks whether the pane's shell has exited.
const EXIT_CHECK: Duration = Duration::from_millis(250);

/// How often a pane on a tab that is not shown fetches its screen while it changes: often enough for the tab's
/// unread mark, rarely enough that a busy program in a hidden tab costs the server almost nothing (each screen is
/// rebuilt and masked there).
const HIDDEN_REFRESH: Duration = Duration::from_secs(2);

/// How long the thread waits for a change while a hidden pane holds an older screen than the server, so that
/// showing its tab fetches the current screen within this time. A busy pane's next change ends the wait sooner.
const PENDING_POLL: Duration = Duration::from_millis(400);

pub struct Link {
    stop: Arc<AtomicBool>,
    /// Whether the pane is on the tab shown now; the window sets it every frame.
    shown: Arc<AtomicBool>,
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
        let shown = Arc::new(AtomicBool::new(true));
        let showing = shown.clone();
        let waiter = lane.clone();
        let worker = thread::Builder::new()
            .name("pane-updates".into())
            .spawn(move || {
                watch(
                    &waiter, &fetch, &tab, watch_exit, &sender, &stopping, &showing,
                );
            })
            .map_err(|error| format!("starting the update thread: {error}"))?;
        Ok((
            Self {
                stop,
                shown,
                lane,
                worker: Some(worker),
            },
            receiver,
        ))
    }

    /// Says whether the pane is on the tab shown now. A pane that is not shown fetches its screen at most every
    /// [`HIDDEN_REFRESH`]; once shown again it fetches the current screen at once. The planted fault
    /// `hidden-panes-fetch` keeps every pane fetching as if shown.
    pub fn set_shown(&self, shown: bool) {
        let shown = shown || crate::control_record::Faults::from_environment().hidden_panes_fetch();
        let was = self.shown.swap(shown, Ordering::AcqRel);
        // A hidden pane may be asleep between change notices: wake it to fetch the current screen.
        if shown
            && !was
            && let Some(worker) = &self.worker
        {
            worker.thread().unpark();
        }
    }
}

impl Link {
    /// Whether the pane is on the tab shown now, as the window last said (always true under `hidden-panes-fetch`).
    pub fn is_shown(&self) -> bool {
        self.shown.load(Ordering::Acquire)
    }
}

/// Lets a pane's update thread end by itself, woken if it sleeps: it holds nothing the window still needs, and a window
/// with many panes that waited for each one in turn would stay for seconds after its close. The planted fault
/// `close-waits-for-links` waits for each, as long as such a thread may sleep.
pub(crate) fn end(worker: thread::JoinHandle<()>) {
    if crate::control_record::Faults::from_environment().is("close-waits-for-links") {
        thread::sleep(Duration::from_millis(200));
        let _ = worker.join();
        return;
    }
    worker.thread().unpark();
}

impl Drop for Link {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.lane.disconnect();
        if let Some(worker) = self.worker.take() {
            end(worker);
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
    shown: &AtomicBool,
) {
    // A server that offers per-pane notices wakes this thread only for this pane's own changes; an older server
    // (or the planted fault `session-wide-notice`) wakes every pane for any pane's change.
    let faults = crate::control_record::Faults::from_environment();
    let hello = request_log::exchange(lane, 3, "hello", &json!({})).unwrap_or(Value::Null);
    let own_tab = (!faults.session_wide_notice() && hello["pane_changes"] == true).then_some(tab);
    // The pane's change wait reports the shell's end, so nothing has to ask for it.
    let told_finished = own_tab.is_some() && hello["pane_finished"] == true && !faults.exit_poll();
    let longest_wait = if hello["long_waits"] == true {
        LONG_WAIT_MS
    } else {
        WAIT_MS
    };
    let gather_asks = faults.gather_asks();
    let hidden_asks = faults.hidden_asks();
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
            // Per-pane notices count this pane's generations: start from the one just drawn.
            if own_tab.is_some() {
                revision = fetch.cached_generation(tab).unwrap_or(0);
            }
            if !send(Update::Snapshot(Arc::new(snapshot), Arc::new(blocks))) {
                return;
            }
        }
        Err(error) => {
            send(Update::Lost(format!("reading the pane: {}", error.message)));
            return;
        }
    }
    // The server holds a newer screen than the one sent last (a hidden pane waits for its next refresh).
    let mut pending = false;
    let mut fetched = Instant::now();
    // When the pane last changed: who reads its input is asked often only for a while after.
    let mut changed_at = Instant::now();
    while !stop.load(Ordering::Acquire) {
        let visible = shown.load(Ordering::Acquire);
        let line_every = if changed_at.elapsed() < LINE_BUSY {
            LINE_POLL
        } else {
            LINE_IDLE
        };
        // Who reads the input matters only to the input bar under a shown pane.
        if running && visible && line_asked.elapsed() >= line_every {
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
        if watch_exit && !told_finished && exit_checked.elapsed() >= EXIT_CHECK {
            exit_checked = Instant::now();
            if shell_finished(fetch, tab) {
                send(Update::Finished);
                return;
            }
        }
        // A hidden pane with an older screen than the server's: while its program prints, each change wait is answered
        // at once, so sleep between them (showing the tab wakes the thread).
        if pending && !visible && !hidden_asks {
            thread::park_timeout(HIDDEN_NAP.min(HIDDEN_REFRESH.saturating_sub(fetched.elapsed())));
            if stop.load(Ordering::Acquire) {
                return;
            }
        }
        let visible = shown.load(Ordering::Acquire);
        let wait = if pending {
            PENDING_POLL
                .min(HIDDEN_REFRESH.saturating_sub(fetched.elapsed()))
                .max(Duration::from_millis(1))
        } else if running && visible {
            line_every
                .saturating_sub(line_asked.elapsed())
                .max(Duration::from_millis(1))
        } else if watch_exit && !told_finished {
            EXIT_CHECK
        } else if running {
            HIDDEN_RUNNING_WAIT
        } else {
            QUIET_WAIT
        };
        // The server refuses a wait longer than it holds.
        let wait_ms = u64::try_from(wait.as_millis())
            .unwrap_or(longest_wait)
            .clamp(1, longest_wait);
        let (next, finished) = match wait_change(lane, own_tab, revision, wait_ms) {
            Ok(next) => next,
            Err(message) => {
                if !stop.load(Ordering::Acquire) {
                    send(Update::Lost(message));
                }
                return;
            }
        };
        if watch_exit && told_finished && finished {
            send(Update::Finished);
            return;
        }
        if next != revision {
            revision = next;
            // A change after a quiet spell is drawn at once; inside a flood, gather before fetching.
            if visible && quiet_since.elapsed() < GATHER {
                revision = gather(lane, own_tab, revision, gather_asks);
            }
            quiet_since = Instant::now();
            changed_at = Instant::now();
            pending = true;
        }
        // A shown pane fetches every change; a hidden one at most every HIDDEN_REFRESH, and at once when shown.
        let visible = shown.load(Ordering::Acquire);
        if !pending || !(visible || fetched.elapsed() >= HIDDEN_REFRESH) {
            continue;
        }
        pending = false;
        fetched = Instant::now();
        // With session-wide notices the change may be another pane's: when this pane's screen is the one already
        // held (the server answers "unchanged" for its generation), there is nothing to draw.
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
    request_log::note("snapshot", Some(tab));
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
        request_log::note("image_pixels", Some(tab));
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

/// Waits for the next change notice after `after`: this pane's own (its terminal generation) when `tab` is given,
/// otherwise the whole session's. Returns the revision and whether the server says the pane's shell has finished.
fn wait_change(
    lane: &Client,
    tab: Option<&str>,
    after: u64,
    timeout_ms: u64,
) -> Result<(u64, bool), String> {
    let mut args = json!({"after": after, "timeout_ms": timeout_ms});
    if let Some(tab) = tab {
        args["tab_id"] = json!(tab);
    }
    let result = request_log::exchange(lane, 3, "window_changes", &args)
        .map_err(|error| format!("waiting for pane changes: {}", error.message))?;
    let revision = result["revision"]
        .as_u64()
        .ok_or_else(|| "the server sent an invalid change notice".to_owned())?;
    Ok((revision, result["finished"] == true))
}

/// Lets [`GATHER`] pass, then takes the newest change notice; returns its revision. With `asks` (the planted fault
/// `gather-asks`) it asks again and again for up to 4 ms or 100 notices instead.
fn gather(lane: &Client, tab: Option<&str>, mut revision: u64, asks: bool) -> u64 {
    if !asks {
        thread::sleep(GATHER);
        // The shortest wait the server takes: answered at once when anything changed during the sleep.
        return match wait_change(lane, tab, revision, 1) {
            Ok((next, _)) => next,
            Err(_) => revision,
        };
    }
    let end = Instant::now() + GATHER;
    for _ in 0..GATHER_NOTICES {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        // The server's wait has millisecond resolution; one millisecond is the shortest wait it takes.
        let wait_ms = u64::try_from(left.as_millis()).unwrap_or(1).max(1);
        match wait_change(lane, tab, revision, wait_ms) {
            Ok((next, _)) if next != revision => revision = next,
            _ => break,
        }
    }
    revision
}
