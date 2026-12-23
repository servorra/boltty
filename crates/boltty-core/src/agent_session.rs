//! Coding agents the session server runs for panes over the Agent Client Protocol (docs/agent-api.md, `agent_*`).
//!
//! The server owns each agent's process and transcript, beside the pane's shell, so an agent outlives the window that
//! started it. Starting, prompting, answering and cancelling are owner operations; an agent connection with access to
//! the pane may read the transcript, masked. Everything Boltty sends to an agent is masked first. Post-AI mode
//! refuses to start agents and ends the running ones; the stop key cancels every turn until agents are resumed.
use super::*;
use boltty_acp::transcript::{Entry, PermissionState};
use std::sync::{OnceLock, Weak};

/// How long an agent gets to read `session/cancel` before Post-AI mode ends its process.
const CANCEL_GRACE: Duration = Duration::from_millis(300);
/// The most text one prompt may carry, attached blocks included.
const MAX_PROMPT: usize = 1024 * 1024;
/// How often a changed entry is published at most while it keeps changing (an agent streaming its text): one frame.
/// A request for permission, the end of a turn, the agent stopping and the user's own prompt go out at once.
const UPDATE_EVERY: Duration = Duration::from_millis(16);

/// One pane's agent: its protocol client and the connection that started it.
pub(super) struct AgentSession {
    pub(super) client: boltty_acp::Client,
    started_by: Option<u64>,
    updates: Arc<Updates>,
    /// The agent's name in its events: agent_start's `name`, else the program's file name.
    name: String,
    /// What its agent events have said, so each is said once.
    seen: Arc<Mutex<agent_events::SessionEvents>>,
    /// agent_start's arguments, for agent_restart.
    start: Value,
}

impl Drop for AgentSession {
    fn drop(&mut self) {
        self.updates.stop();
    }
}

/// The entries changed since they were last published as `agent_update` events. The client's observer only marks
/// an entry here, under the client's lock and at the agent's pace; a thread of the session publishes the marked
/// entries, each read, masked and encoded once per round however often it changed, so a streamed message costs
/// one publication a frame, not one per chunk.
#[derive(Default)]
pub(super) struct Updates {
    state: Mutex<Marked>,
    changed: Condvar,
}

#[derive(Default)]
struct Marked {
    entries: std::collections::BTreeSet<usize>,
    urgent: bool,
    stopped: bool,
}

impl Updates {
    fn mark(&self, index: usize, entry: &Entry) {
        let mut marked = self.state.lock().unwrap();
        marked.entries.insert(index);
        marked.urgent |= !matches!(entry, Entry::Text { .. } | Entry::Tool { .. } | Entry::Edit { .. });
        self.changed.notify_all();
    }

    fn stop(&self) {
        self.state.lock().unwrap().stopped = true;
        self.changed.notify_all();
    }

    /// Waits for marked entries and takes them: at once when one is urgent, else when `UPDATE_EVERY` has passed
    /// since `last`. None once the session is gone.
    fn take(&self, last: Instant) -> Option<Vec<usize>> {
        let mut marked = self.state.lock().unwrap();
        loop {
            if marked.stopped {
                return None;
            }
            let due = last + UPDATE_EVERY;
            let now = Instant::now();
            if !marked.entries.is_empty() && (marked.urgent || now >= due) {
                marked.urgent = false;
                return Some(std::mem::take(&mut marked.entries).into_iter().collect());
            }
            let wait = if marked.entries.is_empty() { Duration::from_secs(60) } else { due - now };
            marked = self.changed.wait_timeout(marked, wait).unwrap().0;
        }
    }
}

impl Engine {
    /// The `agent_*` operations of protocol v4. The transport has already refused the owner-only ones to agents.
    pub(super) fn agent_session_request(
        &self,
        op: &str,
        args: &Value,
        trusted: bool,
    ) -> Result<Value, CoreError> {
        let allowed: &[&str] = match op {
            "agent_start" => &["tab_id", "argv", "cwd", "name"],
            "agent_prompt" => &["tab_id", "text", "blocks"],
            "agent_transcript" | "agent_cancel" | "agent_restart" => &["tab_id"],
            "agent_answer" => &["tab_id", "permission_id", "option_id"],
            _ => return Err(error("unknown_operation", "unknown operation")),
        };
        fields(args, allowed)?;
        let tab = self.tab(string(args, "tab_id")?, trusted)?;
        let lease = self.lease(&tab);
        let result = match op {
            "agent_start" => self.agent_start(&tab, args)?,
            // The pane's last agent started again as it was (its card's Restart): the same argv, cwd and name.
            "agent_restart" => {
                let start = tab.agent.lock().unwrap().as_ref().map(|session| session.start.clone());
                let start = start.ok_or_else(|| error("not_found", "the pane has had no agent"))?;
                self.agent_start(&tab, &start)?
            }
            "agent_prompt" => {
                if self.post_ai() {
                    return Err(error("permission_denied", crate::POST_AI_REASON));
                }
                if self.0.1.latched.load(Ordering::Acquire) {
                    return Err(error("permission_denied", "agents stopped"));
                }
                let text = self.prompt_text(string(args, "text")?, args.get("blocks"))?;
                let session = agent_of(&tab)?;
                session.client.prompt(&text).map_err(|e| error("conflict", e))?;
                json!({"sent": true})
            }
            "agent_transcript" => {
                let session = tab.agent.lock().unwrap().clone();
                let Some(session) = session else {
                    return Ok(json!({"entries": [], "pid": null, "running": false}));
                };
                let unmasked = trusted || crate::faults::planted("transcript-unmasked-for-agents");
                let entries: Vec<Value> = session
                    .client
                    .transcript()
                    .iter()
                    .map(|entry| if unmasked { entry_json(entry) } else { self.masked_entry(entry) })
                    .collect();
                json!({"entries": entries, "pid": session.client.pid(),
                    "running": !session.client.stopped()})
            }
            "agent_answer" => {
                let session = agent_of(&tab)?;
                session
                    .client
                    .answer(string(args, "permission_id")?, string(args, "option_id")?)
                    .map_err(|e| error("conflict", e))?;
                json!({"answered": true})
            }
            "agent_cancel" => {
                agent_of(&tab)?.client.cancel();
                json!({"cancelled": true})
            }
            _ => unreachable!(),
        };
        self.check_lease(&tab, lease, trusted)?;
        Ok(result)
    }

    fn agent_start(&self, tab: &Arc<Tab>, args: &Value) -> Result<Value, CoreError> {
        if self.post_ai() && !crate::faults::planted("postai-start-agent") {
            return Err(error("permission_denied", crate::POST_AI_REASON));
        }
        let argv: Vec<String> = args
            .get("argv")
            .and_then(Value::as_array)
            .filter(|values| !values.is_empty())
            .ok_or_else(|| invalid("argv must be a nonempty string array"))?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .filter(|s| !s.contains('\0'))
                    .map(str::to_owned)
                    .ok_or_else(|| invalid("argv must contain NUL-free strings"))
            })
            .collect::<Result<_, _>>()?;
        if argv[0].is_empty() || argv.iter().map(|s| s.len() + 1).sum::<usize>() > 1024 * 1024 {
            return Err(invalid("invalid argv size"));
        }
        let program = Path::new(&argv[0]).file_name().and_then(|n| n.to_str()).unwrap_or("agent").to_owned();
        let name = match args.get("name") {
            None | Some(Value::Null) => program,
            Some(Value::String(name))
                if !name.is_empty() && name.chars().count() <= 256 && !name.chars().any(char::is_control) =>
            {
                name.clone()
            }
            _ => return Err(invalid("name must be 1 to 256 characters without control characters")),
        };
        let cwd = Path::new(string(args, "cwd")?);
        if !cwd.is_absolute() || !cwd.is_dir() {
            return Err(invalid("cwd must be an existing absolute directory"));
        }
        let _guard = tab.lifecycle.lock().unwrap();
        if tab.closed.load(Ordering::Acquire) {
            return Err(error("not_found", "tab closed"));
        }
        let mut slot = tab.agent.lock().unwrap();
        if slot.as_ref().is_some_and(|session| !session.client.stopped()) {
            return Err(error("busy", "the pane already runs an agent"));
        }
        // The observer runs under the client's lock, so it only publishes; the planted auto-answer needs the
        // client itself and runs on a thread of its own.
        let client_cell: Arc<OnceLock<Weak<AgentSession>>> = Arc::new(OnceLock::new());
        let updates = Arc::new(Updates::default());
        let seen = Arc::new(Mutex::new(agent_events::SessionEvents::default()));
        let observer = {
            let cell = client_cell.clone();
            let updates = updates.clone();
            let (safety, tab_id, name, seen) = (self.0.1.clone(), tab.id.clone(), name.clone(), seen.clone());
            move |index: usize, entry: &Entry| {
                updates.mark(index, entry);
                agent_events::session_entry(&safety, &seen, &tab_id, &name, entry);
                if crate::faults::planted("approval-auto-allow")
                    && let Entry::Permission { id, options, state: PermissionState::Waiting, .. } = entry
                    && let Some(first) = options.first()
                {
                    let (cell, id, option) = (cell.clone(), id.clone(), first.id.clone());
                    std::thread::spawn(move || {
                        if let Some(session) = cell.get().and_then(Weak::upgrade) {
                            let _ = session.client.answer(&id, &option);
                        }
                    });
                }
            }
        };
        let client = boltty_acp::Client::spawn_observed_with_before_exec(
            &argv,
            cwd,
            observer,
            Some(crate::platform::restore_open_files_in_child),
        )
        .map_err(|e| error("spawn_failed", e.to_string()))?;
        let pid = client.pid();
        let session = Arc::new(AgentSession {
            client,
            started_by: status::request_connection(),
            updates: updates.clone(),
            name,
            seen,
            start: args.clone(),
        });
        let _ = client_cell.set(Arc::downgrade(&session));
        let (safety, tab_id, allowed) = (self.0.1.clone(), tab.id.clone(), tab.allowed.clone());
        let weak = Arc::downgrade(&session);
        std::thread::Builder::new()
            .name("agent-updates".into())
            .spawn(move || publish_updates(&updates, &weak, &safety, &tab_id, &allowed))
            .map_err(|e| error("spawn_failed", e.to_string()))?;
        *slot = Some(session);
        let program = Path::new(&argv[0]).file_name().and_then(|n| n.to_str()).unwrap_or("agent");
        self.0.1.record_recent("agent_started", &tab.id, json!({"program": self.mask_message(program)}));
        // The window's pane waits on its events for this, so it reads the transcript at once instead of polling.
        if !crate::faults::no_agent_started_event() {
            self.0.1.publish(&tab.id, &tab.allowed, json!({"kind": "agent_started", "pid": pid}));
        }
        self.0.1.window_signal.notify();
        Ok(json!({"pid": pid}))
    }

    /// The prompt as the agent gets it: the text, then each attached block's command and output, all masked.
    fn prompt_text(&self, text: &str, blocks: Option<&Value>) -> Result<String, CoreError> {
        let unmasked = crate::faults::planted("acp-context-unmasked");
        let mask = |text: &str| -> Result<String, CoreError> {
            if unmasked { Ok(text.to_owned()) } else { self.0.1.policy.text(text, true) }
        };
        let mut prompt = mask(text)?;
        let blocks = match blocks {
            None | Some(Value::Null) => &[][..],
            Some(Value::Array(blocks)) if blocks.len() <= 16 => blocks.as_slice(),
            _ => return Err(invalid("blocks must be a list of at most 16 {tab_id, command_id}")),
        };
        for block in blocks {
            let tab = self.tab(string(block, "tab_id")?, true)?;
            let command = tab.command(string(block, "command_id")?)?;
            let state = command.state.lock().unwrap();
            if !state.done() {
                return Err(error("busy", "an attached command is still running"));
            }
            if state.masking_failed && !unmasked {
                return Err(error("masking_unavailable", "masking policy unavailable"));
            }
            // The masked copy of the output is kept beside the raw one as the command runs.
            let output = if unmasked { &state.output } else { &state.safe };
            let output = String::from_utf8_lossy(&output.iter().copied().collect::<Vec<u8>>()).into_owned();
            prompt.push_str(&format!("\n\nOutput of command {} in pane {}:\n{}", command.id, tab.id, output));
            if prompt.len() > MAX_PROMPT {
                return Err(error("resource_limit", "the prompt exceeds 1 MiB"));
            }
        }
        Ok(prompt)
    }

    fn masked_entry(&self, entry: &Entry) -> Value {
        mask_entry(&self.0.1.policy, entry)
    }

    /// The stop key: cancel every agent's turn. Their permission requests are answered `cancelled`.
    pub(super) fn cancel_agent_sessions(&self, tabs: &BTreeMap<String, Arc<Tab>>) {
        if crate::faults::planted("stopall-skips-acp") {
            return;
        }
        for tab in tabs.values() {
            if let Some(session) = tab.agent.lock().unwrap().as_ref() {
                if session.client.turn_running() {
                    agent_events::stopped_by_key(&self.0.1, &session.seen, &tab.id, &session.name);
                }
                session.client.cancel();
            }
        }
    }

    /// Post-AI mode went on: cancel every turn, then end the agents' processes.
    pub(super) fn end_agent_sessions(&self, tabs: &BTreeMap<String, Arc<Tab>>) {
        if crate::faults::planted("postai-live-keeps-agent") {
            return;
        }
        let sessions: Vec<_> = tabs.values().filter_map(|tab| tab.agent.lock().unwrap().take()).collect();
        if sessions.is_empty() {
            return;
        }
        for session in &sessions {
            session.client.cancel();
        }
        // Closing joins the client's threads; do it off the caller's locks, once the cancel had time to go out.
        std::thread::spawn(move || {
            std::thread::sleep(CANCEL_GRACE);
            drop(sessions);
        });
    }

    /// A connection ended. Agents outlive the window that started them; only the planted fault ends them with it.
    pub(super) fn agent_connection_gone(&self, connection: u64) {
        if !crate::faults::planted("agent-dies-with-window") {
            return;
        }
        let tabs: Vec<_> = self.0.0.lock().unwrap().tabs.values().cloned().collect();
        for tab in tabs {
            let mut slot = tab.agent.lock().unwrap();
            if slot.as_ref().is_some_and(|session| session.started_by == Some(connection)) {
                drop(slot.take());
            }
        }
    }
}

/// The session's publishing thread: each round, every marked entry as it is now, masked for agents and as it is for
/// the owner, in transcript order. It ends with the session.
fn publish_updates(
    updates: &Updates,
    session: &Weak<AgentSession>,
    safety: &events::Safety,
    tab_id: &str,
    allowed: &Arc<AtomicBool>,
) {
    let mut last = Instant::now() - UPDATE_EVERY;
    while let Some(indices) = updates.take(last) {
        last = Instant::now();
        let Some(session) = session.upgrade() else { return };
        for index in indices {
            let Some(entry) = session.client.entry(index) else { continue };
            if crate::faults::planted("no-agent-update-event") {
                continue;
            }
            let masked = mask_entry(&safety.policy, &entry);
            safety.publish(tab_id, allowed, json!({"kind": "agent_update", "index": index,
                "entry": masked, "owner_entry": entry_json(&entry)}));
        }
    }
}

fn agent_of(tab: &Tab) -> Result<Arc<AgentSession>, CoreError> {
    tab.agent.lock().unwrap().clone().ok_or_else(|| error("not_found", "the pane runs no agent"))
}

fn entry_json(entry: &Entry) -> Value {
    serde_json::to_value(entry).unwrap_or(Value::Null)
}

/// An entry as an agent connection may read it: every string masked. A string the masker cannot handle is dropped.
fn mask_entry(policy: &masking::Policy, entry: &Entry) -> Value {
    fn walk(value: &mut Value, policy: &masking::Policy) {
        match value {
            Value::String(text) => *text = policy.text(text, true).unwrap_or_default(),
            Value::Array(items) => items.iter_mut().for_each(|item| walk(item, policy)),
            Value::Object(map) => map.values_mut().for_each(|item| walk(item, policy)),
            _ => {}
        }
    }
    let mut value = entry_json(entry);
    walk(&mut value, policy);
    value
}
