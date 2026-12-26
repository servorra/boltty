//! A pane's connection to the agent the session server runs for it over the Agent Client Protocol. A background
//! thread asks whether the pane has an agent, reads its transcript once, then follows the server's `agent_update`
//! events and sends what changed, so the window thread never waits on the socket.
//!
//! While the pane has no agent the thread sleeps in one long `events` wait for the server's `agent_started` event, so
//! an idle pane costs the server about one request in [`WAIT_FOR_AGENT_MS`] (a server without the event, and the
//! planted fault `agent-poll`, are asked every [`LOOK_FOR_AGENT`] instead).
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

use crate::{request_log, server_lane::Lane};

/// How often the thread asks whether the pane has an agent while it has none, from a server that does not say when
/// one starts.
const LOOK_FOR_AGENT: Duration = Duration::from_millis(200);
/// How long one wait for an agent to start lasts before it is asked again (the server's longest wait).
const WAIT_FOR_AGENT_MS: u64 = 30_000;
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
    lane: Lane,
    worker: Option<thread::JoinHandle<()>>,
}

impl AgentLink {
    /// Starts following the agent of pane `tab`; updates arrive on the returned channel.
    pub fn start(
        client: &Client,
        tab: String,
    ) -> Result<(Self, async_channel::Receiver<AgentUpdate>), String> {
        let lane = Lane::open(client)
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
        self.lane.end();
        if let Some(worker) = self.worker.take() {
            crate::link::end(worker);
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
    events_of(lane, tab, cursor, timeout_ms, None).map(|(page, _)| page)
}

/// One page of the pane's events after `cursor`, only of the given kinds when `kinds` is set; the last value says
/// whether the page held any event at all.
fn events_of(
    lane: &Client,
    tab: &str,
    cursor: u64,
    timeout_ms: u64,
    kinds: Option<&[&str]>,
) -> Result<(EventPage, bool), String> {
    let mut args = json!({"tab_id": tab, "after": cursor, "limit": PAGE, "timeout_ms": timeout_ms});
    if let Some(kinds) = kinds {
        args["kinds"] = json!(kinds);
    }
    let reply = request_log::exchange(lane, 4, "events", &args).map_err(|error| error.message)?;
    let any = reply["events"]
        .as_array()
        .is_some_and(|events| !events.is_empty());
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
    Ok(((updates, next, reply["gap"] == Value::Bool(true)), any))
}

/// Sleeps until an agent starts in the pane (the server's `agent_started` event after `cursor`), the thread is
/// stopped, or a request fails. True when the pane may have an agent now.
fn wait_for_agent(lane: &Client, tab: &str, mut cursor: u64, stop: &AtomicBool) -> bool {
    while !stop.load(Ordering::Acquire) {
        match events_of(
            lane,
            tab,
            cursor,
            WAIT_FOR_AGENT_MS,
            Some(&["agent_started"]),
        ) {
            Ok(((_, _, gap), any)) if any || gap => return true,
            Ok(((_, next, _), _)) => cursor = next,
            Err(_) => return false,
        }
    }
    false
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

/// Follows the pane's agent until the link ends. A lost connection is opened again, unless the window's own closed too (its
/// reconnect starts a new link) or `pane-link-stays-lost` is planted; the pane's screen link says when that fails.
fn follow(
    lane: &Lane,
    tab: &str,
    sender: &async_channel::Sender<AgentUpdate>,
    stop: &AtomicBool,
) {
    let send = |update: AgentUpdate| sender.send_blocking(update).is_ok();
    let stopped = || stop.load(Ordering::Acquire);
    let faults = crate::control_record::Faults::from_environment();
    let Some(mut client) = lane.client() else { return };
    // A server that publishes `agent_started` lets the thread sleep until an agent starts.
    let waits = !faults.agent_poll()
        && request_log::exchange(&client, 3, "hello", &json!({}))
            .is_ok_and(|hello| hello["agent_started"] == true);
    'pane: while !stopped() {
        if client.is_closed() && !lane.window_lost() && !faults.is("pane-link-stays-lost") && lane.renew() {
            let Some(fresh) = lane.client() else { return };
            client = fresh;
        }
        let lane = &client;
        // No agent yet: look again soon.
        let Ok(cursor) = newest(lane, tab) else {
            thread::park_timeout(LOOK_FOR_AGENT);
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
            Ok(None) if waits => {
                if !wait_for_agent(lane, tab, cursor, stop) {
                    thread::park_timeout(LOOK_FOR_AGENT);
                }
                continue;
            }
            Ok(None) | Err(_) => {
                thread::park_timeout(LOOK_FOR_AGENT);
                continue;
            }
        }
        let mut checked = Instant::now();
        while !stopped() {
            let (mut updates, next, mut gap) = match events(lane, tab, cursor, WAIT_MS) {
                Ok(page) => page,
                Err(_) => {
                    thread::park_timeout(LOOK_FOR_AGENT);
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
