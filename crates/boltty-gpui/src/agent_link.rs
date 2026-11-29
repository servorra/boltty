//! A pane's connection to the agent the session server runs for it over the Agent Client Protocol. A background
//! thread asks whether the pane has an agent, reads its transcript once, then follows the server's `agent_update`
//! events and sends what changed, so the window thread never waits on the socket.
//!
//! Updates are gathered the way the pane's screen link gathers output: everything the server has queued is read
//! before anything is sent, and only the newest version of each entry goes on (an agent streaming text sends the
//! growing message again with every chunk). A gap in the events (the server's ring moved past us) reads the whole
//! transcript again.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use boltty_api::{Client, agent::Entry};
use serde_json::{Value, json};

use crate::request_log;

/// How often the thread asks whether the pane has an agent while it has none.
const LOOK_FOR_AGENT: Duration = Duration::from_millis(200);
/// How long one events request waits for something new.
const WAIT_MS: u64 = 500;
/// How often an idle thread checks that the agent is still there (Post-AI mode ends every agent).
const STILL_THERE: Duration = Duration::from_secs(1);
/// The most time spent reading queued events before sending them.
const GATHER: Duration = Duration::from_millis(8);
/// Events per request, the most the server sends.
const PAGE: u64 = 128;
/// A page with this many updates means the agent streams faster than the events are worth reading one by one: every
/// update carries its whole entry again (a growing message), so the thread jumps to the newest event and reads the
/// transcript once instead.
const CATCH_UP: usize = 16;

pub enum AgentUpdate {
    /// The pane has an agent: its whole transcript, whether its process still runs, and the pane's agent tool's
    /// name ("agent" when none is set).
    Transcript(Vec<Entry>, bool, String),
    /// Entries added or changed, by transcript index, oldest first, each index once.
    Changed(Vec<(usize, Entry)>),
    /// The pane has no agent (any more).
    Gone,
}

pub struct AgentLink {
    stop: Arc<AtomicBool>,
    lane: Client,
    worker: Option<thread::JoinHandle<()>>,
}

impl AgentLink {
    /// Starts following the agent of pane `tab`; updates arrive on the returned channel.
    pub fn start(
        client: &Client,
        tab: String,
    ) -> Result<(Self, async_channel::Receiver<AgentUpdate>), String> {
        let lane = client
            .fork_owner()
            .map_err(|error| format!("opening a server connection for the agent: {error}"))?;
        let (sender, receiver) = async_channel::unbounded();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let waiter = lane.clone();
        let worker = thread::Builder::new()
            .name("agent-updates".into())
            .spawn(move || follow(&waiter, &tab, &sender, &stopping))
            .map_err(|error| format!("starting the agent update thread: {error}"))?;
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

impl Drop for AgentLink {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.lane.disconnect();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// The pane's transcript: its entries and whether the agent runs, or `None` when the pane has no agent.
fn transcript(lane: &Client, tab: &str) -> Result<Option<(Vec<Entry>, bool)>, String> {
    let reply = request_log::exchange(lane, 4, "agent_transcript", &json!({"tab_id": tab}))
        .map_err(|error| error.message)?;
    if reply["pid"].is_null() && reply["entries"].as_array().is_none_or(Vec::is_empty) {
        return Ok(None);
    }
    let entries = reply["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| serde_json::from_value(entry.clone()).ok())
        .collect();
    Ok(Some((entries, reply["running"].as_bool() == Some(true))))
}

/// A page of a pane's events: the agent updates in it (each with its place), the next cursor, and whether events
/// were missed.
type EventPage = (Vec<(usize, Entry)>, u64, bool);

/// One page of the pane's events after `cursor`.
fn events(lane: &Client, tab: &str, cursor: u64, timeout_ms: u64) -> Result<EventPage, String> {
    let reply = request_log::exchange(
        lane,
        4,
        "events",
        &json!({"tab_id": tab, "after": cursor, "limit": PAGE, "timeout_ms": timeout_ms}),
    )
    .map_err(|error| error.message)?;
    let updates = reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == "agent_update")
        .filter_map(|event| {
            let index = usize::try_from(event["index"].as_u64()?).ok()?;
            let entry: Entry = serde_json::from_value(event["entry"].clone()).ok()?;
            Some((index, entry))
        })
        .collect();
    let next = reply["next_cursor"].as_u64().unwrap_or(cursor);
    Ok((updates, next, reply["gap"] == Value::Bool(true)))
}

/// The name of the pane's agent tool, as the picker or `agent_tool_set` set it.
fn tool_name(lane: &Client, tab: &str) -> String {
    request_log::exchange(lane, 3, "look_state", &json!({}))
        .ok()
        .and_then(|look| {
            look["agent_panes"].as_array()?.iter().find_map(|pane| {
                (pane["tab_id"].as_str() == Some(tab))
                    .then(|| pane["name"].as_str().map(str::to_owned))
                    .flatten()
            })
        })
        .unwrap_or_else(|| "agent".to_owned())
}

/// The newest event's cursor: asking from past the end answers at once with it.
fn newest(lane: &Client, tab: &str) -> Result<u64, String> {
    events(lane, tab, u64::MAX, 0).map(|(_, next, _)| next)
}

fn follow(
    lane: &Client,
    tab: &str,
    sender: &async_channel::Sender<AgentUpdate>,
    stop: &AtomicBool,
) {
    let send = |update: AgentUpdate| sender.send_blocking(update).is_ok();
    let stopped = || stop.load(Ordering::Acquire);
    'pane: while !stopped() {
        // No agent yet: look again soon.
        let Ok(cursor) = newest(lane, tab) else {
            thread::sleep(LOOK_FOR_AGENT);
            continue;
        };
        let mut cursor = cursor;
        match transcript(lane, tab) {
            Ok(Some((entries, running))) => {
                if !send(AgentUpdate::Transcript(
                    entries,
                    running,
                    tool_name(lane, tab),
                )) {
                    return;
                }
            }
            Ok(None) | Err(_) => {
                thread::sleep(LOOK_FOR_AGENT);
                continue;
            }
        }
        let mut checked = Instant::now();
        while !stopped() {
            let (mut updates, next, mut gap) = match events(lane, tab, cursor, WAIT_MS) {
                Ok(page) => page,
                Err(_) => {
                    thread::sleep(LOOK_FOR_AGENT);
                    continue 'pane;
                }
            };
            cursor = next;
            if updates.len() >= CATCH_UP && !gap {
                match newest(lane, tab) {
                    Ok(newest) => {
                        cursor = newest;
                        gap = true;
                    }
                    Err(_) => continue 'pane,
                }
            }
            // Read what else is queued before drawing: a streaming agent sends many updates a frame.
            let gathering = Instant::now();
            while !updates.is_empty() && !gap && gathering.elapsed() < GATHER {
                match events(lane, tab, cursor, 0) {
                    Ok((more, next, missed)) if !more.is_empty() || missed => {
                        updates.extend(more);
                        cursor = next;
                        gap = missed;
                    }
                    Ok((_, next, _)) => {
                        cursor = next;
                        break;
                    }
                    Err(_) => break,
                }
            }
            if gap {
                match transcript(lane, tab) {
                    Ok(Some((entries, running))) => {
                        if !send(AgentUpdate::Transcript(
                            entries,
                            running,
                            tool_name(lane, tab),
                        )) {
                            return;
                        }
                    }
                    Ok(None) => {
                        if !send(AgentUpdate::Gone) {
                            return;
                        }
                        continue 'pane;
                    }
                    Err(_) => continue 'pane,
                }
                continue;
            }
            if !updates.is_empty() {
                checked = Instant::now();
                if !send(AgentUpdate::Changed(newest_of_each(updates))) {
                    return;
                }
                continue;
            }
            if checked.elapsed() >= STILL_THERE {
                checked = Instant::now();
                if let Ok(None) = transcript(lane, tab) {
                    if !send(AgentUpdate::Gone) {
                        return;
                    }
                    continue 'pane;
                }
            }
        }
    }
}

/// The updates with only the last one of each index kept, in index order.
fn newest_of_each(updates: Vec<(usize, Entry)>) -> Vec<(usize, Entry)> {
    let mut kept: std::collections::BTreeMap<usize, Entry> = std::collections::BTreeMap::new();
    for (index, entry) in updates {
        kept.insert(index, entry);
    }
    kept.into_iter().collect()
}
