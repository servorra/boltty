//! Bounded in-memory notifications and owner audit records.
#[path = "handover/events.rs"]
mod handover;
use super::*;
use std::sync::atomic::AtomicU64;

struct Event {
    seq: u64,
    recorded: Instant,
    tab_id: String,
    allowed: Arc<AtomicBool>,
    value: Value,
    encoded_len: usize,
}
#[derive(Default)]
struct EventRing {
    next: u64,
    items: VecDeque<Event>,
    /// For each tab and kind, the newest of its events that has left the ring. A wait that asks for one tab's events
    /// or for some kinds only has missed events only if one of these is newer than what it has read: other tabs'
    /// output passing through the ring is no gap for it.
    dropped: BTreeMap<String, BTreeMap<String, u64>>,
    /// The marks above were cleared when they grew past `DROPPED_TABS` tabs; events up to this one left the ring
    /// unmarked, so a wait that has not read up to it gets the plain gap.
    forgotten: u64,
}

/// The most tabs whose dropped events the ring remembers before it clears the marks.
const DROPPED_TABS: usize = 1024;

impl EventRing {
    /// Drops the oldest events past the ring's size, marking each one's tab and kind.
    fn trim(&mut self) {
        while self.items.len() > 1024 {
            let Some(event) = self.items.pop_front() else { break };
            if !self.dropped.contains_key(&event.tab_id) && self.dropped.len() >= DROPPED_TABS {
                self.dropped.clear();
                self.forgotten = event.seq;
                continue;
            }
            let kind = event.value["kind"].as_str().unwrap_or_default().to_owned();
            self.dropped.entry(event.tab_id).or_default().insert(kind, event.seq);
        }
    }

    /// Whether an event after `passed` that a wait for `tab_id` and `kinds` would have returned has left the ring.
    fn missed(&self, passed: u64, tab_id: Option<&str>, kinds: Option<&[String]>) -> bool {
        if passed < self.forgotten {
            return true;
        }
        let newer = |marks: &BTreeMap<String, u64>| {
            marks.iter().any(|(kind, &seq)| {
                seq > passed && kinds.is_none_or(|kinds| kinds.iter().any(|wanted| wanted == kind))
            })
        };
        match tab_id {
            Some(tab_id) => self.dropped.get(tab_id).is_some_and(newer),
            None => self.dropped.values().any(newer),
        }
    }
}
struct RecentEvent { recorded:Instant, value:Value }
#[derive(Default)]
struct RecentRing { next:u64, items:VecDeque<RecentEvent> }
#[derive(Default)]
struct AuditRing {
    records: VecDeque<Value>,
    evicted: u64,
    last: u64,
}
#[derive(Default)]
struct Audits {
    next: u64,
    tabs: BTreeMap<String, AuditRing>,
}
/// Agent requests that only read; saved history keeps the ones that act.
const READ_ONLY_OPS: &[&str] = &["hello", "input_state", "wait_input", "screen", "list_tabs", "list_blocks",
    "read_output", "events", "wait", "block_events", "terminal_info", "terminal_cwd", "snapshot", "permission_get",
    "audit", "look_state", "shell_defaults", "history", "window_changes", "window_search", "clipboard_events"];
pub(super) struct Safety {
    pub policy: masking::Policy,
    /// The stored secrets the masker does not know yet.
    pub learning: stored_secrets::Learning,
    pub status: status::Status,
    pub authority: Mutex<()>,
    pub epoch: AtomicU64,
    pub latched: AtomicBool,
    pub post_ai: AtomicBool,
    pub post_ai_forced: AtomicBool,
    /// The AI features switch as the config and the windows last asked for it, before any force (Light, the
    /// command line): what a server switched back from Light to Full goes back to.
    pub post_ai_chosen: AtomicBool,
    /// The server's profile is Light (profile.rs): AI help, the agent API, Blocks and agent cards are off.
    pub light: AtomicBool,
    /// The instances whose panes may drive this server with session rights (`driven_from`), as the config says now.
    pub driven_from: Mutex<Vec<String>>,
    /// Writes a profile change to the settings file (the server gives it; none in a server without a file).
    pub profile_writer: Mutex<Option<super::profile::ProfileWriter>>,
    pub post_ai_epoch: AtomicU64,
    pub stop: AtomicBool,
    events: Mutex<EventRing>,
    recent: Mutex<RecentRing>,
    pub changed: Condvar,
    /// One signal per tab with a waiter: a wait for one tab's events sleeps on it, so other tabs' events do not wake it.
    event_signals: Mutex<BTreeMap<String, Arc<window_changes::WindowSignal>>>,
    pub window_signal: window_changes::WindowSignal,
    /// Moves with every change of the workspace (tabs opened or closed, `workspace_set`): `workspace_wait` sleeps on it.
    pub workspace_signal: window_changes::WindowSignal,
    pub readiness: readiness::ReadinessSchedule,
    audit: Mutex<Audits>,
    pub history: std::sync::OnceLock<crate::history::History>,
    /// The server's logs (`log`), once the server has started them.
    pub logs: std::sync::OnceLock<crate::logs::Logs>,
    /// What an earlier build of this server handed over about its logs, until the logs start.
    pub logs_handed: Mutex<Option<String>>,
    /// The runner sessions (`boltty-cli run`), by their pane.
    pub runners: super::runner::Runners,
    /// How much output the panes keep.
    pub kept: super::kept_output::Limits,
    /// The runner sessions an earlier build of this server handed over, until the server adopts them.
    pub runners_handed: Mutex<Option<super::runner::HandedRunners>>,
    /// Programs' notifications (OSC 9 and 777), masked, numbered from 1, the newest 64 kept for the window.
    notices: Mutex<(u64, std::collections::VecDeque<Value>)>,
    /// Questions programs ask through `boltty-cli hook ask`, open until a click, a timeout or Post-AI mode.
    pub questions: super::question::Questions,
    /// AI help's models and settings, as the window last sent them.
    pub ai: Mutex<super::ai_help::Settings>,
    /// The agent events the window's cards and notifications read (`agent_events`).
    pub agent_events: super::agent_events::AgentEvents,
}
impl Safety {
    pub fn new() -> Self {
        Self {
            policy: masking::Policy::capture(),
            learning: stored_secrets::Learning::default(),
            status: status::Status::new(),
            authority: Mutex::new(()),
            epoch: AtomicU64::new(0),
            latched: AtomicBool::new(false),
            post_ai: AtomicBool::new(false),
            post_ai_forced: AtomicBool::new(false),
            post_ai_chosen: AtomicBool::new(false),
            light: AtomicBool::new(false),
            driven_from: Mutex::new(Vec::new()),
            profile_writer: Mutex::new(None),
            post_ai_epoch: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            events: Mutex::new(EventRing::default()),
            recent: Mutex::new(RecentRing::default()),
            changed: Condvar::new(),
            event_signals: Mutex::new(BTreeMap::new()),
            window_signal: window_changes::WindowSignal::new(),
            workspace_signal: window_changes::WindowSignal::new(),
            readiness: readiness::ReadinessSchedule::new(),
            audit: Mutex::new(Audits::default()),
            history: std::sync::OnceLock::new(),
            logs: std::sync::OnceLock::new(),
            logs_handed: Mutex::new(None),
            runners: super::runner::Runners::default(),
            kept: super::kept_output::Limits::new(),
            runners_handed: Mutex::new(None),
            notices: Mutex::new((0, std::collections::VecDeque::new())),
            questions: super::question::Questions::default(),
            ai: Mutex::new(super::ai_help::Settings::default()),
            agent_events: super::agent_events::AgentEvents::default(),
        }
    }
    /// Keeps a program's notification for the window: its title and body already masked, as the screen shows them.
    pub fn record_notice(&self, tab_id: &str, title: String, body: String) {
        let mut notices = self.notices.lock().unwrap();
        notices.0 += 1;
        let seq = notices.0;
        notices.1.push_back(json!({"seq": seq, "tab_id": tab_id, "title": title, "body": body}));
        while notices.1.len() > 64 {
            notices.1.pop_front();
        }
        drop(notices);
        self.window_signal.notify();
    }
    /// The notifications numbered after `after`, oldest first, and the newest number so far.
    pub fn notices_after(&self, after: u64) -> Value {
        let notices = self.notices.lock().unwrap();
        let items: Vec<&Value> = notices.1.iter().filter(|notice| notice["seq"].as_u64().is_some_and(|seq| seq > after)).collect();
        json!({"notices": items, "last": notices.0})
    }
    /// Project only protocol metadata; never clone output or other event payloads.
    pub fn look_events(&self) -> Vec<Value> {
        let ring = self.events.lock().unwrap();
        ring.items.iter().skip(ring.items.len().saturating_sub(20)).map(|event| {
            json!({"seq":event.seq,"kind":event.value["kind"],"age_ms":event.recorded.elapsed().as_millis().min(u64::MAX as u128) as u64,
                "tab_id":event.tab_id,"command_id":event.value["command_id"]})
        }).collect()
    }
    /// Owner-only human activity, separate from the high-volume replay stream.
    pub fn record_recent(&self,kind:&str,tab_id:&str,mut value:Value){
        let mut ring=self.recent.lock().unwrap();ring.next+=1;
        value["seq"]=json!(ring.next);value["kind"]=json!(kind);value["tab_id"]=json!(tab_id);
        ring.items.push_back(RecentEvent{recorded:Instant::now(),value});
        while ring.items.len()>20{ring.items.pop_front();}
    }
    pub fn look_recent(&self)->Vec<Value>{
        self.recent.lock().unwrap().items.iter().map(|event|{
            let mut value=event.value.clone();value["age_ms"]=json!(event.recorded.elapsed().as_millis().min(u64::MAX as u128) as u64);value
        }).collect()
    }
    pub fn deny_retained_events(&self) {
        let ring = self.events.lock().unwrap();
        for event in &ring.items {
            event.allowed.store(false, Ordering::Release);
        }
    }
    /// The signal of tab `tab_id`'s events, made on first use.
    pub fn event_signal(&self, tab_id: &str) -> Arc<window_changes::WindowSignal> {
        self.event_signals.lock().unwrap().entry(tab_id.to_owned())
            .or_insert_with(|| Arc::new(window_changes::WindowSignal::new())).clone()
    }
    /// Forgets a closed tab's event signal (its waiters keep theirs until they end).
    pub fn forget_event_signal(&self, tab_id: &str) {
        self.event_signals.lock().unwrap().remove(tab_id);
    }
    /// Wakes every events wait, the session-wide ones and each tab's: permissions changed, or the server stops.
    /// True once the server has begun to stop: every long wait then answers at once, so its client thread ends and
    /// the server can exit (the planted fault `shutdown-skips-wait-wake` lets the waits run on).
    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Acquire) && !crate::faults::shutdown_skips_wait_wake()
    }
    pub fn wake_waits(&self) {
        self.changed.notify_all();
        for signal in self.event_signals.lock().unwrap().values() {
            signal.notify();
        }
    }
    pub fn wait_tick(&self, duration: Duration) {
        let ring = self.events.lock().unwrap();
        drop(self.changed.wait_timeout(ring, duration).unwrap());
    }
    pub fn publish(&self, tab_id: &str, allowed: &Arc<AtomicBool>, mut value: Value) {
        // Raw PTY feed notifies only after the grid is updated; masked output
        // can be buffered and must not be the window's typing wakeup source.
        let window_change=!matches!(value["kind"].as_str(),Some("output_appended"|"waiting_for_input"));
        if value["kind"]=="command_finished"{
            self.readiness.activity(tab_id);
            self.record_recent("command_finished",tab_id,json!({"exit_code":value["exit_code"]}));
        }
        if value["kind"]=="terminal_closed"{self.record_recent("pane_closed",tab_id,json!({}));}
        let mut ring = self.events.lock().unwrap();
        ring.next += 1;
        let seq = ring.next;
        value["seq"] = json!(seq);
        value["tab_id"] = json!(tab_id);
        let encoded_len = serde_json::to_vec(&value).map_or(65536, |v| v.len());
        ring.items.push_back(Event {
            seq,
            recorded: Instant::now(),
            tab_id: tab_id.into(),
            allowed: allowed.clone(),
            value,
            encoded_len,
        });
        ring.trim();
        self.changed.notify_all();
        drop(ring);
        if let Some(signal) = self.event_signals.lock().unwrap().get(tab_id) {
            signal.notify();
        }
        if window_change{self.window_signal.notify();}
    }
    pub fn output(
        &self,
        tab_id: &str,
        allowed: &Arc<AtomicBool>,
        command_id: &str,
        bytes: &[u8],
        start: u64,
    ) {
        for (i, chunk) in bytes.chunks(45 * 1024).enumerate() {
            self.publish(
                tab_id,
                allowed,
                json!({"kind":"output_appended", "command_id":command_id,
                "data":base64::engine::general_purpose::STANDARD.encode(chunk), "encoding":"base64",
                "offset":start + (i * 45 * 1024 + chunk.len()) as u64}),
            );
        }
    }
}
impl Engine {
    pub(super) fn events_request(&self, args: &Value, trusted: bool) -> Result<Value, CoreError> {
        fields(args, &["after", "limit", "timeout_ms", "tab_id", "kinds"])?;
        // Only these kinds of event, when given: the others are passed over (the cursor moves past them) and do not
        // end the wait, so a pane waiting for its agent to start sleeps through its terminal's own events.
        let kinds: Option<Vec<String>> = match args.get("kinds") {
            None | Some(Value::Null) => None,
            Some(Value::Array(values)) if values.len() <= 32 => Some(
                values
                    .iter()
                    .map(|value| value.as_str().map(str::to_owned).ok_or_else(|| invalid("kinds must be strings")))
                    .collect::<Result<_, _>>()?,
            ),
            Some(_) => return Err(invalid("kinds must be an array of at most 32 strings")),
        };
        let after = number(args, "after", 0, u64::MAX)?;
        let limit = optional_number(args, "limit", 1, 128, 128)? as usize;
        let timeout = optional_number(args, "timeout_ms", 0, 30000, 0)?;
        let tab_id = args
            .get("tab_id")
            .map(|_| string(args, "tab_id"))
            .transpose()?;
        let tab = tab_id.map(|id| self.tab(id, trusted)).transpose()?;
        let safety = &self.0.1;
        let epoch = {
            let _authority = safety.authority.lock().unwrap();
            safety.epoch.load(Ordering::Acquire)
        };
        let permission = tab.as_ref().map(|t| t.permission.load(Ordering::Acquire));
        let deadline = Instant::now() + Duration::from_millis(timeout);
        // An explicit event request (and its timeout) may refresh readiness.
        // Never run this while holding the ring: observations can publish events.
        let observe=|| {
            let tabs=if let Some(tab)=&tab {vec![tab.clone()]} else {
                self.0.0.lock().unwrap().tabs.values().filter(|tab|trusted || tab.allowed.load(Ordering::Acquire)).cloned().collect()
            };
            for tab in tabs{tab.observe_input();}
        };
        observe();
        // A wait for one tab's events sleeps on that tab's signal: the session's other tabs publish all the time.
        let signal = tab_id.map(|id| safety.event_signal(id));
        let mut ring = safety.events.lock().unwrap();
        // Events up to this one were looked at and passed over on an earlier pass of this wait; a wake looks only at
        // the ones after it, so a long wait costs little however busy the other tabs are.
        let mut passed = after;
        loop {
            if !trusted
                && (epoch != safety.epoch.load(Ordering::Acquire)
                    || tab.as_ref().is_some_and(|t| {
                        !t.allowed.load(Ordering::Acquire)
                            || Some(t.permission.load(Ordering::Acquire)) != permission
                    }))
            {
                return Err(error("permission_denied", "agent permission changed"));
            }
            let oldest = ring.items.front().map_or(ring.next + 1, |e| e.seq);
            // Events this wait already looked at and passed over are no gap when they leave the ring, and neither are
            // events it does not ask for (another tab's, another kind): a pane waiting for its agent to start sleeps
            // on while other panes print. The planted `agent-watch-spins` counts every event that left, as before.
            let filtered = (tab_id.is_some() || kinds.is_some()) && !crate::faults::planted("agent-watch-spins");
            let gap = after > ring.next
                || (passed < oldest.saturating_sub(1)
                    && (!filtered || ring.missed(passed, tab_id, kinds.as_deref())));
            let mut page = Vec::new();
            let mut cursor = after.min(ring.next);
            let mut budget = 512 * 1024;
            // AI help's conversations are the owner's alone: an agent never sees them, not even with access.
            let ai_hidden = !trusted && !crate::faults::planted("ai-update-to-agents");
            let from = ring.items.partition_point(|e| e.seq <= passed);
            for event in ring.items.range(from..) {
                if tab_id.is_some_and(|id| id != event.tab_id)
                    || kinds.as_ref().is_some_and(|kinds| !kinds.iter().any(|kind| event.value["kind"] == kind.as_str()))
                    || (!trusted && !event.allowed.load(Ordering::Acquire))
                    || (ai_hidden && event.value["kind"] == "ai_update")
                {
                    cursor = event.seq;
                    continue;
                }
                if event.encoded_len > budget {
                    break;
                }
                budget -= event.encoded_len;
                cursor = event.seq;
                page.push(event.value.clone());
                if page.len() == limit {
                    break;
                }
            }
            if !page.is_empty() || gap || Instant::now() >= deadline || safety.stopping() {
                // Recheck while retaining the ring lock: revoke publishes under it.
                if !trusted
                    && (epoch != safety.epoch.load(Ordering::Acquire)
                        || tab.as_ref().is_some_and(|t| {
                            !t.allowed.load(Ordering::Acquire)
                                || Some(t.permission.load(Ordering::Acquire)) != permission
                        }))
                {
                    return Err(error("permission_denied", "agent permission changed"));
                }
                if !trusted {
                    page.retain(|value| {
                        ring.items
                            .iter()
                            .find(|event| value["seq"] == event.seq)
                            .is_some_and(|event| event.allowed.load(Ordering::Acquire))
                    });
                }
                if trusted {
                    // Never acquire a command lock while holding the event ring:
                    // producers append under the command lock before publishing.
                    drop(ring);
                    for event in &mut page {
                        if event["kind"] != "output_appended" {
                            continue;
                        }
                        let length = event["data"]
                            .as_str()
                            .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())
                            .map_or(0, |b| b.len());
                        let end = event["offset"].as_u64().unwrap_or(0);
                        let start = end.saturating_sub(length as u64);
                        let output = self.request(
                            "get_output",
                            &json!({
                            "tab_id":event["tab_id"],"command_id":event["command_id"],
                            "offset":start,"limit":length,"encoding":"base64"}),
                            true,
                        );
                        match output {
                            Ok(output) => event["data"] = output["data"].clone(),
                            Err(_) => {
                                event.as_object_mut().unwrap().remove("data");
                                event["data_unavailable"] = json!(true);
                            }
                        }
                    }
                }
                // An agent's transcript entry is kept masked and as it is: the owner reads it as it is, others masked.
                for event in &mut page {
                    if event["kind"] == "agent_update" {
                        let raw = event.as_object_mut().and_then(|object| object.remove("owner_entry"));
                        if let (true, Some(raw)) = (trusted, raw) {
                            event["entry"] = raw;
                        }
                    }
                }
                return Ok(
                    json!({"events":page,"next_cursor":cursor,"oldest_cursor":oldest,"gap":gap}),
                );
            }
            passed = passed.max(cursor);
            let left = deadline.saturating_duration_since(Instant::now());
            // Each sleep is short: shutdown's wake can land between the `stopping` look above and the sleep, and is
            // then not seen by it, so the next look catches the stop instead of the wait's deadline.
            let slice = left.min(Duration::from_millis(100));
            if let Some(signal) = &signal {
                // The revision is read while the ring is held, so an event published after this pass ends the
                // wait at once.
                let seen = signal.current();
                drop(ring);
                let woke = signal.wait(seen, slice) != seen;
                if !woke && Instant::now() >= deadline { observe(); }
                ring = safety.events.lock().unwrap();
                continue;
            }
            let (next, _) = safety.changed.wait_timeout(ring, slice).unwrap();
            ring = next;
            if Instant::now() >= deadline {drop(ring);observe();ring=safety.events.lock().unwrap();}
        }
    }
    pub fn record_agent(
        &self,
        peer: &platform::AgentPeer,
        connection_id: u64,
        version: u64,
        op: &str,
        args: &Value,
        result_code: &str,
    ) {
        let terminal_ancestry: Vec<_> = {
            let s = self.0.0.lock().unwrap();
            s.tabs
                .iter()
                .filter_map(|(id, tab)| {
                    let p = tab.process.lock().unwrap();
                    p.as_ref()
                        .filter(|p| peer.terminal_roots.contains(&p.pid()))
                        .map(|_| id.clone())
                })
                .collect()
        };
        let masked = self
            .0
            .1
            .policy
            .value(args)
            .unwrap_or_else(|_| json!({"unavailable":true}));
        let encoded = serde_json::to_string(&masked).unwrap_or_default();
        let masked = if encoded.len() > 8192 {
            let mut end = 8192;
            loop {
                while !encoded.is_char_boundary(end) {
                    end -= 1;
                }
                let value = json!({"truncated":true,"text":&encoded[..end]});
                let size = serde_json::to_vec(&value).map_or(usize::MAX, |v| v.len());
                if size <= 8192 {
                    break value;
                }
                end = end.saturating_sub((size - 8192).div_ceil(2).max(1));
            }
        } else {
            masked
        };
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let active = self.tab_ids();
        let mut audit = self.0.1.audit.lock().unwrap();
        let requested = args.get("tab_id").and_then(Value::as_str);
        let tab_id = requested
            .filter(|id| {
                active.iter().any(|live| live == id)
                    || audit.tabs.contains_key(*id)
                    || (op == "close_tab" && result_code == "ok")
            })
            .or_else(|| terminal_ancestry.first().map(String::as_str))
            .unwrap_or("_connection");
        audit.next += 1;
        let seq = audit.next;
        if tab_id != "_connection"
            && !audit.tabs.contains_key(tab_id)
            && audit
                .tabs
                .keys()
                .filter(|id| id.as_str() != "_connection")
                .count()
                >= 64
        {
            let oldest = audit
                .tabs
                .iter()
                .filter(|(id, _)| id.as_str() != "_connection")
                .min_by_key(|(id, ring)| (active.contains(id), ring.last))
                .map(|(id, _)| id.clone());
            if let Some(id) = oldest {
                audit.tabs.remove(&id);
            }
        }
        if let Some(history) = self.0.1.history.get().filter(|h| h.enabled() && !READ_ONLY_OPS.contains(&op)) {
            let agent = self.agent_name(connection_id);
            history.agent_event(crate::history::AgentEvent {
                at: time.min(i64::MAX as u128) as i64, agent,
                tab_id: (tab_id != "_connection").then(|| tab_id.to_owned()),
                action: self.0.1.policy.text(op, true).unwrap_or_else(|_| "unavailable".into()),
                detail: serde_json::to_string(&masked).unwrap_or_default(),
                result: result_code.into(),
            });
        }
        let ring = audit.tabs.entry(tab_id.into()).or_default();
        ring.last = seq;
        ring.records.push_back(json!({"seq":seq,"time_unix_ms":time,"connection_id":connection_id,
            "peer_pid":peer.pid,"ancestry":peer.ancestry,"terminal_ancestry":terminal_ancestry,
            "version":version,"op":self.0.1.policy.text(op,true).unwrap_or_else(|_| "unavailable".into()),"args":masked,"result_code":result_code}));
        while ring.records.len() > 512 {
            ring.records.pop_front();
            ring.evicted += 1;
        }
    }
    pub(super) fn audit_request(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["tab_id", "after", "limit"])?;
        let id = string(args, "tab_id")?;
        let after = optional_number(args, "after", 0, u64::MAX, 0)?;
        let limit = optional_number(args, "limit", 1, 128, 128)? as usize;
        let audit = self.0.1.audit.lock().unwrap();
        let ring = audit.tabs.get(id);
        let mut records = Vec::new();
        let mut budget = 512 * 1024;
        for record in ring
            .into_iter()
            .flat_map(|r| &r.records)
            .filter(|r| r["seq"].as_u64().unwrap_or(0) > after)
            .take(limit)
        {
            let size = serde_json::to_vec(record).map_or(budget + 1, |v| v.len());
            if size > budget {
                break;
            }
            budget -= size;
            records.push(record.clone());
        }
        let next = records
            .last()
            .and_then(|r| r["seq"].as_u64())
            .unwrap_or(after);
        Ok(
            json!({"records":records,"oldest_cursor":ring.and_then(|r| r.records.front()).map(|v| v["seq"].clone()).unwrap_or(json!(audit.next+1)),
            "evicted":ring.map_or(0,|r|r.evicted),"next_cursor":next}),
        )
    }
}
