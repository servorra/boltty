//! Version four operations and permission leases shared with legacy requests.
use super::*;
use crate::platform::{InputWait, LineReader};

pub(super) fn optional_number(
    args: &Value,
    key: &str,
    min: u64,
    max: u64,
    default: u64,
) -> Result<u64, CoreError> {
    if args.get(key).is_some() {
        number(args, key, min, max)
    } else {
        Ok(default)
    }
}
/// How long a program in an event-loop wait (InputWait::Poll) must have been
/// quiet, and left without typed input, before it counts as waiting: longer
/// than the gap between a working agent's spinner frames.
pub(super) const POLL_QUIET: Duration = Duration::from_millis(1000);

/// How long a pane's answer to who reads its input is kept while nothing it was worked out from changes: a program
/// can start or stop reading without any output, input or change of foreground group, and is seen within this time.
const READER_KEPT: Duration = Duration::from_secs(1);
/// How long the planted fault `stale-input-cache` keeps an answer, whatever changes.
const READER_KEPT_STALE: Duration = Duration::from_secs(30);

/// One pane's last answer to who reads its input, with what it was worked out from: the terminal's foreground group
/// and the times of the pane's last output and last typed input. While all three are the same and the answer is
/// young, "nobody" is returned without reading /proc, and a process found waiting is only checked again (it still
/// waits) before the pane's other processes are looked at. The terminal's modes and the reader's name are read anew
/// every time, so a program that turns echo off is seen at once.
pub(super) struct ReaderCache {
    group: i32,
    output: Instant,
    input: Option<Instant>,
    taken: Instant,
    found: Option<(InputWait, i32)>,
}

impl Tab {
    /// Who reads the pane's input, from the cache when nothing it depends on changed (see [`ReaderCache`]).
    fn line_reader(&self) -> Option<LineReader> {
        let process = self.process.lock().unwrap();
        let process = process.as_ref()?;
        // The planted fault `proc-walk` looks again on every call, over every process on the machine, as it once did.
        if crate::faults::proc_walk() {
            return process.line_reader_after(None).0;
        }
        let group = process.foreground_group();
        let output = *self.last_output.lock().unwrap();
        let input = *self.last_input.lock().unwrap();
        let mut cache = self.reader_cache.lock().unwrap();
        let kept = cache.as_ref().filter(|kept| {
            if crate::faults::stale_input_cache() {
                kept.taken.elapsed() < READER_KEPT_STALE
            } else {
                kept.group == group && kept.output == output && kept.input == input && kept.taken.elapsed() < READER_KEPT
            }
        });
        match kept.map(|kept| kept.found) {
            Some(None) => return None,
            // The planted fault `stale-input-cache` trusts the old answer without looking again.
            Some(Some((wait, pid))) if crate::faults::stale_input_cache() => return process.describe_reader(wait, pid),
            _ => {}
        }
        let hint = cache.as_ref().and_then(|kept| kept.found).map(|(_, pid)| pid);
        let taken = kept.map_or_else(Instant::now, |kept| kept.taken);
        let (reader, found) = process.line_reader_after(hint);
        *cache = Some(ReaderCache { group, output, input, taken, found });
        reader
    }

    fn input_state(&self) -> Value {
        let command = {
            let commands = self.commands.lock().unwrap();
            commands
                .current
                .as_ref()
                .and_then(|id| commands.all.get(id))
                .cloned()
        };
        let exited = self.closed.load(Ordering::Acquire)
            || command
                .as_ref()
                .is_some_and(|c| c.state.lock().unwrap().done());
        let quiet = self.last_output.lock().unwrap().elapsed() >= Duration::from_millis(200);
        let input_time = *self.last_input.lock().unwrap();
        let after_input =
            input_time.is_none_or(|time| time.elapsed() >= Duration::from_millis(200));
        let prompt = !exited
            && quiet
            && after_input
            && self.terminal.lock().unwrap().prompt_waiting()
            && input_time.is_none_or(|time| *self.last_output.lock().unwrap() > time);
        // An explicit quiet shell prompt is already sufficient evidence; do not
        // scan every process on the desktop ten times a second to confirm it.
        let reader = (!prompt && !exited && quiet && after_input)
            .then(|| self.line_reader())
            .flatten();
        let wait = reader.as_ref().map(|reader| reader.wait);
        // An event loop sits in the same wait between the frames of a working
        // agent's spinner, so it counts only after a longer quiet spell.
        let settled = |time: Instant| time.elapsed() >= POLL_QUIET;
        let wait = wait.filter(|wait| {
            *wait == InputWait::Read
                || (settled(*self.last_output.lock().unwrap()) && input_time.is_none_or(settled))
        });
        let waiting = wait.is_some() || prompt;
        // Who waits and how its terminal is set, for the window's command input (docs/agent-api.md, input_state).
        let line_read = reader.filter(|_| wait.is_some()).map(|reader| json!({
            "program": reader.program, "script": reader.script,
            "canonical": reader.canonical, "echo": reader.echo,
        }));
        let (bracketed_paste, bell, alternate, attention) = {
            let terminal = self.terminal.lock().unwrap();
            (terminal.bracketed_paste(), terminal.bell_unanswered(), terminal.alternate_screen(), terminal.attention())
        };
        let evidence = match wait {
            Some(InputWait::Read) => "pty_read",
            Some(InputWait::Poll) => "pty_poll",
            None if prompt => "prompt",
            None => "none",
        };
        json!({"state":if exited {"exited"} else if waiting {"waiting"} else {"running"},
            "waiting":waiting,"bracketed_paste":bracketed_paste,"evidence":evidence,"bell":bell,"alternate_screen":alternate,"attention":attention,"line_read":line_read,
            "command_id":command.as_ref().map(|c| c.id.clone())})
    }
    pub(super) fn observe_input(&self) -> Value {
        let state = self.input_state();
        let waiting = state["waiting"].as_bool().unwrap_or(false);
        if self.was_waiting.swap(waiting, Ordering::AcqRel) != waiting {
            let mut event = state.clone();
            event["kind"] = json!("waiting_for_input");
            self.safety.publish(&self.id, &self.allowed, event);
        }
        state
    }
}
/// The owner's requests a Light server refuses: starting an agent in Blocks view, and AI help's model requests.
const LIGHT_ACP: [&str; 1] = ["agent_start"];
const LIGHT_AI: [&str; 3] = ["ai_models_set", "ai_ask", "ai_test"];

impl Engine {
    pub fn post_ai(&self) -> bool { self.0.1.post_ai.load(Ordering::Acquire) }
    pub fn post_ai_epoch(&self) -> u64 { self.0.1.post_ai_epoch.load(Ordering::Acquire) }
    pub fn check_agent_mode(&self, trusted: bool) -> Result<(), CoreError> {
        if !trusted && self.post_ai() { return Err(error("permission_denied", crate::POST_AI_REASON)); }
        Ok(())
    }
    /// Configure the process-lifetime CLI override at startup or from an owner.
    pub fn configure_post_ai(&self, enabled: bool, forced: bool) {
        self.0.1.post_ai_forced.store(forced, Ordering::Release);
        self.set_post_ai(enabled);
    }
    /// Owner policy change. Revoke all leases and wake waits before returning.
    /// Turning the mode off does not restore old tab permissions or the revoke latch.
    /// A Light server holds it on whatever is asked (profile.rs); what was asked is kept for a switch back to Full.
    pub fn set_post_ai(&self, enabled: bool) -> bool {
        let _authority = self.0.1.authority.lock().unwrap();
        self.0.1.post_ai_chosen.store(enabled, Ordering::Release);
        let light = self.light() && !crate::faults::light_window_lifts();
        let enabled = enabled || light || self.0.1.post_ai_forced.load(Ordering::Acquire);
        if self.0.1.post_ai.swap(enabled, Ordering::AcqRel) != enabled {
            if enabled {
                self.0.1.post_ai_epoch.fetch_add(1, Ordering::AcqRel);
                self.revoke_agents_locked();
                let tabs = self.0.0.lock().unwrap().tabs.clone();
                self.end_agent_sessions(&tabs);
                self.cancel_ai_streams(&tabs, true);
                self.stop_learning();
            } else {
                self.learn(Self::sign_ins(), true);
            }
            // Open questions are withdrawn: their requests wake and answer nothing.
            self.0.1.questions.wake();
            self.0.1.window_signal.notify();
        }
        enabled
    }
    fn revoke_agents_locked(&self) -> Value {
        let state = self.0.0.lock().unwrap();
        self.0.1.latched.store(true, Ordering::Release);
        let epoch = self.0.1.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        let mut revoked = 0;
        for tab in state.tabs.values() {
            if tab.allowed.swap(false, Ordering::AcqRel) { revoked += 1; }
            tab.permission.fetch_add(1, Ordering::AcqRel);
            for c in tab.commands.lock().unwrap().all.values() { c.changed.notify_all(); }
        }
        self.0.1.deny_retained_events();
        self.0.1.wake_waits();
        self.cancel_agent_sessions(&state.tabs);
        // Post-AI mode closes the streams itself, after this revoke.
        if !self.post_ai() {
            self.cancel_ai_streams(&state.tabs, false);
        }
        json!({"revoked":revoked,"epoch":epoch})
    }
    pub(super) fn lease(&self, tab: &Tab) -> (u64, u64) {
        let _authority = self.0.1.authority.lock().unwrap();
        (
            self.0.1.epoch.load(Ordering::Acquire),
            tab.permission.load(Ordering::Acquire),
        )
    }
    pub(super) fn check_lease(
        &self,
        tab: &Tab,
        lease: (u64, u64),
        trusted: bool,
    ) -> Result<(), CoreError> {
        self.check_agent_mode(trusted)?;
        if !trusted
            && (!tab.allowed.load(Ordering::Acquire)
                || (
                    self.0.1.epoch.load(Ordering::Acquire),
                    tab.permission.load(Ordering::Acquire),
                ) != lease)
        {
            return Err(error("permission_denied", "agent permission changed"));
        }
        Ok(())
    }
    pub(super) fn start_monitor(&self) {
        let weak = Arc::downgrade(&self.0);
        let safety = self.0.1.clone();
        let handle = std::thread::spawn(move || {
            while !safety.stop.load(Ordering::Acquire) {
                // No Engine reference is held while parked, and there is no
                // periodic scan after the quiet-period observation completes.
                let due=safety.readiness.due(&safety.stop);
                if safety.stop.load(Ordering::Acquire){break;}
                let Some(inner) = weak.upgrade() else { break };
                let tabs:Vec<_>={let state=inner.0.lock().unwrap();due.iter().filter_map(|id|state.tabs.get(id).cloned()).collect()};
                drop(inner);
                for tab in tabs {tab.observe_input();}
            }
        });
        *self.0.2.lock().unwrap() = Some(handle);
    }
    /// Sanitize a final transport error without exposing policy diagnostics. The reason masked text is held back is
    /// Boltty's own sentence and passes.
    pub fn mask_message(&self, text: &str) -> String {
        if self.0.1.policy.held() == Some(text) {
            return text.to_owned();
        }
        self.0
            .1
            .policy
            .text(text, true)
            .unwrap_or_else(|failure| match failure.code.as_str() {
                "secrets_pending" => format!("The request was refused. Why is held back too: {}", failure.message),
                _ => "agent request failed".into(),
            })
    }
    /// Register server-owned credentials before any terminal can be created.
    /// This is deliberately not a wire operation.
    pub fn add_mask_literal(&self, label: &str, value: &str) -> Result<(), CoreError> {
        let state = self.0.0.lock().unwrap();
        if state.next_tab != 0 {
            return Err(error("conflict", "masking policy is already in use"));
        }
        self.0.1.policy.add_literal(label, value)
    }
    /// The transport passes its authenticated role, never a role from request JSON.
    pub fn agent_request(&self, op: &str, args: &Value, trusted: bool) -> Result<Value, CoreError> {
        self.check_agent_mode(trusted)?;
        let owner_only = matches!(op, "audit" | "revoke_all" | "resume_agents" | "post_ai"
            | "agent_start" | "agent_prompt" | "agent_cancel" | "agent_restart")
            || (op == "agent_events" && !crate::faults::planted("events-any-client"))
            || (op == "agent_answer" && !crate::faults::planted("answer-any-client"));
        if owner_only && !trusted {
            return Err(error("permission_denied", "owner operation"));
        }
        // A Light server has no AI help and no agents in Blocks view: the owner's requests for them are refused with
        // the reason, and its agent cards have no events.
        if self.light() {
            if op == "agent_events" {
                return Ok(json!({"events": [], "light": true}));
            }
            let refused = (LIGHT_ACP.contains(&op) && !crate::faults::light_acp_started())
                || (LIGHT_AI.contains(&op) && !crate::faults::light_model_called());
            if refused {
                return Err(error("permission_denied", self.light_reason()));
            }
        }
        if op == "agent_events" {
            return self.agent_events_request(args);
        }
        if op.starts_with("agent_") {
            return self.agent_session_request(op, args, trusted);
        }
        if op.starts_with("ai_") {
            if !trusted && !crate::faults::planted("ai-any-client") {
                return Err(error("permission_denied", "owner operation"));
            }
            return self.ai_help_request(op, args);
        }
        match op {
            "post_ai" => {
                fields(args, &["enabled", "force"])?;
                let enabled = args["enabled"].as_bool().ok_or_else(|| invalid("enabled must be boolean"))?;
                let force = match args.get("force") {
                    Some(value) => value.as_bool().ok_or_else(|| invalid("force must be boolean"))?,
                    None => false,
                };
                if force { self.configure_post_ai(true, true); }
                return Ok(json!({"post_ai":self.set_post_ai(enabled)}));
            }
            "audit" => return self.audit_request(args),
            "events" => return self.events_request(args, trusted),
            "revoke_all" => {
                fields(args, &[])?;
                // State lock serializes tab creation and the creation latch. The
                // epoch invalidates every outstanding agent lease in one change.
                let _authority = self.0.1.authority.lock().unwrap();
                return Ok(self.revoke_agents_locked());
            }
            "resume_agents" => {
                fields(args, &[])?;
                let _authority = self.0.1.authority.lock().unwrap();
                if self.post_ai() { return Err(error("permission_denied", crate::POST_AI_REASON)); }
                let _state = self.0.0.lock().unwrap();
                self.0.1.latched.store(false, Ordering::Release);
                return Ok(json!({"resumed":true}));
            }
            _ => (),
        }
        let allowed: &[&str] = match op {
            "input_state" => &["tab_id"],
            "wait_input" => &["tab_id", "timeout_ms"],
            "screen" => &["tab_id", "history_offset", "history_limit"],
            "send_key" => &["tab_id", "key"],
            "paste" => &["tab_id", "text"],
            _ => return Err(error("unknown_operation", "unknown operation")),
        };
        fields(args, allowed)?;
        let id = string(args, "tab_id")?;
        let tab = self.tab(id, trusted)?;
        let lease = self.lease(&tab);
        let result = match op {
            "input_state" => {
                let mut state = tab.observe_input();
                // Asked for here only, never by the watcher that looks at every pane: who has the terminal now, for
                // the window's compose box (docs/agent-api.md, input_state).
                let foreground = tab.process.lock().unwrap().as_ref().and_then(Process::foreground);
                state["foreground"] = foreground.map_or(Value::Null, |foreground| json!({
                    "pid": foreground.pid, "start": foreground.start,
                    "names": foreground.names.iter().map(|name| self.0.1.policy.label(name)).collect::<Vec<_>>()}));
                state
            }
            "wait_input" => {
                let timeout = number(args, "timeout_ms", 0, 30000)?;
                let deadline = Instant::now() + Duration::from_millis(timeout);
                loop {
                    self.check_lease(&tab, lease, trusted)?;
                    let mut value = tab.observe_input();
                    let waiting = value["waiting"] == true;
                    if waiting || Instant::now() >= deadline || self.0.1.stopping() {
                        value["timed_out"] = json!(!waiting);
                        break value;
                    }
                    self.0.1.wait_tick(
                        deadline
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_millis(100)),
                    );
                }
            }
            "send_key" | "paste" => {
                let _authority = self.0.1.authority.lock().unwrap();
                let _guard = tab.lifecycle.lock().unwrap();
                self.check_lease(&tab, lease, trusted)?;
                let bytes = {
                    let mut terminal = tab.terminal.lock().unwrap();
                    let bytes = if op == "send_key" {
                        terminal
                            .key_bytes(string(args, "key")?)
                            .map_err(|_| invalid("unsupported named key"))?
                    } else {
                        let text = string(args, "text")?;
                        if text.len() > 65536 {
                            return Err(error("resource_limit", "paste exceeds 64 KiB"));
                        }
                        terminal.paste_bytes(text)
                    };
                    terminal.input_submitted();
                    bytes
                };
                let process = tab.process.lock().unwrap();
                let process = process
                    .as_ref()
                    .ok_or_else(|| error("not_found", "no active process"))?;
                let sent = bytes.len();
                *tab.last_input.lock().unwrap() = Some(Instant::now());
                tab.set_actor(if trusted { "you".into() } else { self.request_agent_name() });
                process
                    .input(bytes)
                    .map_err(|_| error("resource_limit", "PTY input unavailable"))?;
                self.0.1.readiness.activity(id);
                json!({"sent":sent})
            }
            "screen" => {
                let offset =
                    optional_number(args, "history_offset", 0, usize::MAX as u64, 0)? as usize;
                let limit = optional_number(args, "history_limit", 1, 64, 64)? as usize;
                let (raw, total, display_offset, mut all) = {
                    let terminal = tab.terminal.lock().unwrap();
                    let (total, display_offset) = (terminal.history_size(), terminal.display_offset());
                    let all = self.0.1.policy.terminal_lines(&terminal)?;
                    (
                        terminal.snapshot(),
                        total,
                        display_offset,
                        all,
                    )
                };
                for line in &mut all {
                    *line = line.trim_end_matches(' ').to_owned();
                }
                let mut lines = all
                    .iter()
                    .skip(total.saturating_sub(display_offset))
                    .take(raw.rows)
                    .cloned()
                    .collect::<Vec<_>>();
                // The planted `side-shell-visible-to-agent-api` lets the pane's side shell show through its screen.
                if crate::faults::planted("side-shell-visible-to-agent-api")
                    && let Some(side) = self.side_of(id)
                {
                    lines.extend(self.0.1.policy.terminal_lines(&side.terminal.lock().unwrap())?);
                }
                let history = all
                    .into_iter()
                    .take(total)
                    .skip(offset)
                    .take(limit)
                    .collect::<Vec<_>>();
                if offset > total {
                    return Err(invalid("offset exceeds history"));
                }
                json!({"lines":lines,"cursor":raw.cursor,"rows":raw.rows,"cols":raw.cols,
                    "history":{"total":total,"offset":offset,"next_offset":offset+history.len(),"lines":history}})
            }
            _ => unreachable!(),
        };
        self.check_lease(&tab, lease, trusted)?;
        Ok(result)
    }
}

impl super::masking::Policy {
    pub(super) fn mask_lines(
        &self,
        lines: &mut [String],
        wraps: &[bool],
        cursor: Option<(usize, usize)>,
    ) -> Result<(), CoreError> {
        self.mask_lines_mode(lines, wraps, cursor, false)
    }
    pub(super) fn mask_display_lines(
        &self, lines: &mut [String], wraps: &[bool], cursor: Option<(usize, usize)>,
    ) -> Result<(), CoreError> {
        self.mask_lines_mode(lines, wraps, cursor, true)
    }
    fn mask_lines_mode(
        &self, lines: &mut [String], wraps: &[bool], cursor: Option<(usize, usize)>, display: bool,
    ) -> Result<(), CoreError> {
        let mask = |bytes: &[u8]| if display { self.display_bytes(bytes) } else { self.bytes(bytes, false) };
        let original = lines.to_vec();
        let mut merged: Vec<Vec<u8>> = original.iter().map(|s| s.as_bytes().to_vec()).collect();
        // Consider both literal trailing spaces and terminal padding. Wrapped
        // rows always retain spaces; hard line breaks may have padding stripped.
        for trim_padding in [false, true] {
            let mut context = String::new();
            let mut ranges = Vec::with_capacity(lines.len());
            for (index, line) in original.iter().enumerate() {
                let wrapped = wraps.get(index).copied().unwrap_or(false);
                let text = if trim_padding && !wrapped {
                    line.trim_end_matches(' ')
                } else {
                    line
                };
                let start = context.len();
                context.push_str(text);
                ranges.push(start..context.len());
                if index + 1 < lines.len() && !wrapped {
                    context.push('\n');
                }
            }
            let safe = mask(context.as_bytes())?;
            // Blank cells after the live cursor are not received delimiters:
            // do not release an undecided prefix just because they are present.
            let cut =
                cursor.and_then(|(row, byte)| ranges.get(row).map(|r| r.start + byte.min(r.len())));
            let prefix = cut
                .map(|cut| mask(&context.as_bytes()[..cut]))
                .transpose()?;
            for ((out, original), range) in merged.iter_mut().zip(&original).zip(ranges) {
                // `index` addresses the output, the original line and the masked context together.
                #[allow(clippy::needless_range_loop)]
                for index in 0..range.len() {
                    let position = range.start + index;
                    let pending = cut.is_some_and(|cut| position < cut)
                        && prefix.as_ref().is_some_and(|safe| {
                            safe.get(position)
                                .is_none_or(|b| *b != original.as_bytes()[index])
                        });
                    if pending
                        || safe
                            .get(position)
                            .is_none_or(|b| *b != original.as_bytes()[index])
                    {
                        out[index] = b'*';
                    }
                }
            }
        }
        for (line, bytes) in lines.iter_mut().zip(merged) {
            *line = String::from_utf8_lossy(&bytes).into_owned();
        }
        Ok(())
    }
}
