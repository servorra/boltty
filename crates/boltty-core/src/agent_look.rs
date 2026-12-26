//! Owner `agent_look`: a short summary of every pane's agent session for the window's side tabs, status line and
//! tools panel, cheap enough to ask for several times a second. The full transcript stays behind `agent_transcript`.
use super::*;
use boltty_acp::transcript::{Entry, PermissionState};

impl Engine {
    /// One line per pane that has an agent session: whether one of its permission requests waits, whether a turn
    /// runs (a prompt not yet answered by the end of a turn, the agent still running), how many turns ended, the exit
    /// code once it stopped, and its edits (title, lines added and removed) in transcript order.
    pub(super) fn agent_look(&self) -> Value {
        let tabs: Vec<_> = self.0.0.lock().unwrap().tabs.values().cloned().collect();
        let sessions: Vec<Value> = tabs
            .iter()
            .filter(|tab| !tab.closed.load(Ordering::Acquire))
            .filter_map(|tab| {
                let session = tab.agent.lock().unwrap().clone()?;
                let running = !session.client.stopped();
                let entries = session.client.transcript();
                let waiting = entries.iter().any(|entry| {
                    matches!(entry, Entry::Permission { state: PermissionState::Waiting, .. })
                });
                let last_user = entries.iter().rposition(|entry| matches!(entry, Entry::User { .. }));
                let last_end = entries.iter().rposition(|entry| matches!(entry, Entry::TurnEnd { .. }));
                let turn = running && last_user.is_some_and(|user| last_end.is_none_or(|end| end < user));
                let turn_ends = entries.iter().filter(|entry| matches!(entry, Entry::TurnEnd { .. })).count();
                let exit = entries.iter().rev().find_map(|entry| match entry {
                    Entry::Stopped { exit, .. } => Some(*exit),
                    _ => None,
                });
                let edits: Vec<Value> = entries
                    .iter()
                    .filter_map(|entry| match entry {
                        Entry::Edit { title, added, removed, .. } => Some(json!({
                            "title": self.0.1.policy.label(title), "added": added, "removed": removed})),
                        _ => None,
                    })
                    .collect();
                let name = tab.agent_tool.lock().unwrap().clone();
                Some(json!({"tab_id": tab.id, "name": name, "pid": session.client.pid(), "running": running,
                    "waiting": waiting, "turn": turn, "turn_ends": turn_ends, "stopped": exit.is_some(),
                    "exit": exit.flatten(), "edits": edits}))
            })
            .collect();
        json!({"post_ai": self.post_ai(), "sessions": sessions})
    }
}
