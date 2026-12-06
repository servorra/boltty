//! Agent events (docs/agent-api.md, `agent_events`): what the window's agent cards and desktop notifications show.
//! An agent needs the person (a permission request, a hook question), that is over (resolved), a turn or an agent
//! tool's command ended (done), or an agent stopped. Events come from every pane, are numbered in the order they
//! happened, masked as an agent connection reads text, and kept 256 deep. Only the owner reads them, and Post-AI mode
//! publishes none.
#[path = "handover/agent_events.rs"]
mod handover;
use super::*;
use std::collections::{BTreeSet, VecDeque};

/// The most events kept; older ones go.
const KEPT: usize = 256;
/// The longest an `agent_events` call waits for an event.
const MAX_WAIT_MS: u64 = 1000;

/// The numbered events and the signal a waiting reader wakes on.
#[derive(Default)]
pub(super) struct AgentEvents {
    state: Mutex<(u64, VecDeque<Value>)>,
    added: Condvar,
}

impl events::Safety {
    /// Publishes one event, masked, unless Post-AI mode is on. `extra` holds the fields of its kind.
    pub(super) fn agent_event(&self, kind: &str, tab_id: &str, agent: Option<&str>, text: &str, extra: Value) {
        let anyway = crate::faults::planted("postai-events") || crate::faults::planted("postai-cards");
        if self.post_ai.load(Ordering::Acquire) && !anyway {
            return;
        }
        let text = if crate::faults::planted("event-text-unmasked") {
            text.to_owned()
        } else {
            self.policy.text(text, true).unwrap_or_default()
        };
        let agent = agent.map(|name| self.policy.text(name, true).unwrap_or_default());
        let mut state = self.agent_events.state.lock().unwrap();
        state.0 += 1;
        let mut event = json!({"id": state.0, "kind": kind, "tab_id": tab_id, "agent": agent, "text": text});
        if let (Value::Object(fields), Value::Object(more)) = (&mut event, extra) {
            fields.extend(more);
        }
        state.1.push_back(event);
        while state.1.len() > KEPT {
            state.1.pop_front();
        }
        drop(state);
        self.agent_events.added.notify_all();
    }
}

/// What a session's observer remembers to turn transcript changes into events once each.
#[derive(Default)]
pub(super) struct SessionEvents {
    /// Permission requests announced as needing the person, and those already resolved.
    announced: BTreeSet<String>,
    resolved: BTreeSet<String>,
    /// The last non-empty line of the agent's latest message, for the done event of its turn.
    last_line: String,
    /// The session ended its turn or stopped through the stop key: no done for it.
    stopped_by_key: bool,
}

/// The last non-empty line of a text.
fn last_line(text: &str) -> &str {
    text.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or("")
}

/// Turns one transcript change of an ACP session into its events.
pub(super) fn session_entry(
    safety: &events::Safety,
    seen: &Mutex<SessionEvents>,
    tab_id: &str,
    agent: &str,
    entry: &boltty_acp::transcript::Entry,
) {
    use boltty_acp::transcript::{Entry, PermissionState, StopReason};
    let mut seen = seen.lock().unwrap();
    match entry {
        Entry::Permission { id, title, options, state } => {
            if *state == PermissionState::Waiting {
                if seen.announced.insert(id.clone()) && !crate::faults::planted("no-needs-you-event") {
                    let options: Vec<Value> =
                        options.iter().map(|o| json!({"id": o.id, "name": o.label})).collect();
                    safety.agent_event("needs_you", tab_id, Some(agent), title,
                        json!({"permission_id": id, "options": options}));
                }
            } else if seen.announced.contains(id)
                && seen.resolved.insert(id.clone())
                && !crate::faults::planted("no-resolved-event")
            {
                safety.agent_event("resolved", tab_id, Some(agent), "", json!({"permission_id": id}));
            }
        }
        Entry::Text { text } => {
            let line = last_line(text);
            if !line.is_empty() {
                seen.last_line = line.to_owned();
            }
        }
        Entry::User { .. } => {
            seen.last_line.clear();
            seen.stopped_by_key = false;
        }
        Entry::TurnEnd { stop_reason } => {
            if *stop_reason == StopReason::EndTurn && !crate::faults::planted("turn-end-no-event") {
                let text = std::mem::take(&mut seen.last_line);
                safety.agent_event("done", tab_id, Some(agent), &text, json!({"exit_code": null}));
            }
        }
        Entry::Stopped { exit, .. } => {
            if *exit == Some(0) && !crate::faults::planted("exit0-stopped") {
                safety.agent_event("done", tab_id, Some(agent), "", json!({"exit_code": 0}));
            } else {
                let text = match exit {
                    Some(code) => format!("exit code {code}"),
                    None => "killed by signal".to_owned(),
                };
                // The server keeps the agent's start, so agent_restart can run it again.
                safety.agent_event("stopped", tab_id, Some(agent), &text, json!({"exit_code": exit, "restartable": true}));
            }
        }
        _ => {}
    }
}

/// The stop key ended a running turn of this session.
pub(super) fn stopped_by_key(safety: &events::Safety, seen: &Mutex<SessionEvents>, tab_id: &str, agent: &str) {
    if crate::faults::planted("stopkey-no-event") {
        return;
    }
    let mut seen = seen.lock().unwrap();
    if !seen.stopped_by_key {
        seen.stopped_by_key = true;
        safety.agent_event("stopped", tab_id, Some(agent), "stopped by the stop key",
            json!({"exit_code": null, "restartable": true}));
    }
}

/// An agent tool pane's watched command ended.
pub(super) fn tool_command_ended(safety: &events::Safety, tab_id: &str, agent: &str, code: Option<i32>, signal: Option<i32>) {
    if crate::faults::planted("tool-pane-no-event") {
        return;
    }
    if code == Some(0) {
        safety.agent_event("done", tab_id, Some(agent), "", json!({"exit_code": 0}));
    } else {
        let text = match (code, signal) {
            (Some(code), _) => format!("exit code {code}"),
            (None, Some(signal)) => format!("killed by signal {signal}"),
            (None, None) => "stopped".to_owned(),
        };
        safety.agent_event("stopped", tab_id, Some(agent), &text, json!({"exit_code": code, "restartable": false}));
    }
}

impl Engine {
    /// Owner `agent_events {after, timeout_ms}`: the events numbered after `after`, oldest first, waiting up to
    /// `timeout_ms` for one when there are none yet.
    pub(super) fn agent_events_request(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["after", "timeout_ms"])?;
        let after = optional_number(args, "after", 0, u64::MAX, 0)?;
        let wait = optional_number(args, "timeout_ms", 0, MAX_WAIT_MS, 0)?;
        let repeats = crate::faults::planted("cursor-repeats");
        let events = &self.0.1.agent_events;
        let deadline = Instant::now() + Duration::from_millis(wait);
        let mut state = events.state.lock().unwrap();
        loop {
            let found: Vec<Value> = state
                .1
                .iter()
                .filter(|event| {
                    let id = event["id"].as_u64().unwrap_or(0);
                    if repeats { id >= after } else { id > after }
                })
                .cloned()
                .collect();
            let now = Instant::now();
            // A stopping server answers at once, so the client thread it joins ends within one look.
            if !found.is_empty() || now >= deadline || self.0.1.stopping() {
                let next = found.last().and_then(|event| event["id"].as_u64()).unwrap_or(after);
                return Ok(json!({"events": found, "next": next}));
            }
            let left = (deadline - now).min(Duration::from_millis(100));
            state = events.added.wait_timeout(state, left).unwrap().0;
        }
    }
}
