#[path = "actions.rs"]
mod actions;
#[path = "handover/engine.rs"]
pub(crate) mod handover;
#[path = "agent.rs"]
mod agent;
#[path = "agent_session.rs"]
mod agent_session;
#[path = "restore_support.rs"]
pub mod restore_support;
#[path = "history_memory.rs"]
pub mod history_memory;
#[path = "ai_help.rs"]
mod ai_help;
#[path = "ai_signin.rs"]
mod ai_signin;
#[path = "agent_events.rs"]
mod agent_events;
#[path = "events.rs"]
mod events;
#[path = "masking.rs"]
mod masking;
pub use masking::set_request_owner;
#[path = "kept_output.rs"]
pub mod kept_output;
#[path = "shown_commands.rs"]
mod shown_commands;
#[path = "stored_secrets.rs"]
pub mod stored_secrets;
#[path = "status.rs"]
mod status;
pub use status::set_request_connection;
#[path = "window_changes.rs"]
mod window_changes;
#[path = "window_groups.rs"]
pub(crate) mod window_groups;
#[path = "parcels.rs"]
pub(crate) mod parcels;
#[path = "readiness.rs"]
mod readiness;
#[path = "question.rs"]
mod question;
#[path = "agent_look.rs"]
mod agent_look;
#[path = "sessions.rs"]
pub mod sessions;
#[path = "sessions_pane.rs"]
mod sessions_pane;
#[path = "runner.rs"]
mod runner;
#[path = "profile.rs"]
pub mod profile;

/// For the handover tests: `pairs` as the pane door saves them, what reading them back as state `version` gives, and
/// the bytes a save of that gives.
#[cfg(test)]
pub(crate) fn started_from_round_trip(pairs: &[(&str, &str)], version: u32) -> (Vec<u8>, Vec<(String, String)>, Vec<u8>) {
    let mut door = sessions_pane::PaneDoor::default();
    door.started_from = pairs.iter().map(|(s, p)| ((*s).to_owned(), (*p).to_owned())).collect();
    let mut w = crate::handover::Writer::new();
    door.save_carried(&mut w);
    let saved = w.into_bytes();
    let mut r = crate::handover::Reader::new(&saved);
    let back = sessions_pane::PaneDoor::restore_carried(&mut r, version).unwrap();
    let mut again = crate::handover::Writer::new();
    back.save_carried(&mut again);
    let pairs = back.started_from.clone().into_iter().collect();
    (saved, pairs, again.into_bytes())
}

impl Engine {
    /// For the handover sample: records that `pane`'s command started session `session`.
    #[cfg(test)]
    pub(crate) fn handover_sample_started_from(&self, session: &str, pane: &str) {
        self.0.0.lock().unwrap().pane_door.started_from.insert(session.to_owned(), pane.to_owned());
    }
}
pub use sessions::set_request_client;
pub use sessions_pane::PANE_OPS;
use agent::optional_number;
#[cfg(test)]
#[path = "anchor_tests.rs"]
mod anchor_tests;
#[cfg(test)]
#[path = "readiness_tests.rs"]
mod readiness_tests;
#[cfg(test)]
#[path = "pane_changes_tests.rs"]
mod pane_changes_tests;

use crate::{
    TerminalSnapshot, Workspace, faults,
    tab_name,
    platform::{self, Control, Process},
    terminal::Terminal,
};
use base64::Engine as _;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    fmt,
    path::Path,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct CoreError {
    pub code: String,
    pub message: String,
}
impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for CoreError {}
/// What a request that needs the workspace gets while the server stops.
fn stopping_error() -> CoreError {
    error("server_stopping", "The session server is stopping")
}
/// How long a read of the history file waits for another process's lock before it gives up.
const HISTORY_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// A saved run as the history operations send it.
fn saved_row(run: &crate::history::SavedRun) -> Value {
    json!({"command": run.command, "cwd": run.cwd, "actor": run.actor, "started_at": run.started_at,
        "exit_code": run.exit_code, "masked": run.masked, "instance": run.instance})
}

fn error(code: &str, message: impl Into<String>) -> CoreError {
    CoreError {
        code: code.into(),
        message: message.into(),
    }
}
fn invalid(message: impl Into<String>) -> CoreError {
    error("invalid_request", message)
}
fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str, CoreError> {
    v.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(format!("{key} must be a string")))
}
/// The most rows one `rows` request reads (copy mode pages through history in pieces this size or smaller).
const ROWS_MOST: u64 = 512;
fn number(v: &Value, key: &str, min: u64, max: u64) -> Result<u64, CoreError> {
    let n = v
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| invalid(format!("{key} must be an integer")))?;
    if n < min || n > max {
        return Err(invalid(format!("{key} is out of range")));
    }
    Ok(n)
}
fn dimensions(rows: usize, cols: usize) -> Result<(), CoreError> {
    if rows == 0 || cols == 0 || rows > 1000 || cols > 1000 || rows * cols > 250000 {
        Err(invalid("invalid terminal dimensions"))
    } else {
        Ok(())
    }
}
fn fields(v: &Value, allowed: &[&str]) -> Result<(), CoreError> {
    let obj = v
        .as_object()
        .ok_or_else(|| invalid("request must be an object"))?;
    for k in obj.keys() {
        if !["v", "id", "op"].contains(&k.as_str()) && !allowed.contains(&k.as_str()) {
            return Err(invalid(format!("unknown field {k}")));
        }
    }
    Ok(())
}

struct ResultState {
    safe: kept_output::KeptOutput,
    safe_total: u64,
    masker: Option<boltty_mask::Masker>,
    /// The planted fault `mask-twice`: a second masker the output goes through again after the first.
    second: Option<boltty_mask::Masker>,
    masking_failed: bool,
    finished_event: bool,
    output: kept_output::KeptOutput,
    total: u64,
    exited: bool,
    drained: bool,
    code: Option<i32>,
    signal: Option<i32>,
    failure: Option<String>,
    /// The user's own shell as a pane starts it: less of its output is kept, since the pane has its scrollback too.
    shell: bool,
}
impl ResultState {
    fn done(&self) -> bool {
        self.exited && self.drained
    }
    /// Whether the masked copy of the output was begun, or cannot be made. Until then all of the output is needed: the
    /// copy is made from its first byte.
    fn copied(&self) -> bool {
        self.masker.is_some() || self.masking_failed
    }
    /// Keeps the newest `most` bytes of a shell's output from now on, once it has its masked copy. The planted faults:
    /// `shell-output-whole` keeps a shell's as any other command's, `run-output-cut` cuts every command's,
    /// `shell-output-cut-early` does not wait for the copy.
    fn limit_shell(&mut self, most: usize) {
        let shell = (self.shell && !crate::faults::planted("shell-output-whole")) || crate::faults::planted("run-output-cut");
        if shell && (self.copied() || crate::faults::planted("shell-output-cut-early")) {
            self.output.keep_at_most(most);
            self.safe.keep_at_most(most);
        }
    }
    fn status(&self) -> Value {
        json!({"done": self.done(), "state": if self.done() {"exited"} else if self.exited {"draining"} else {"running"}, "exit_code": if self.done() {self.code} else {None}, "signal": if self.done() {self.signal} else {None}})
    }
}
/// What `Engine::start_command` starts: the program, its folder, what the panes' first start adds, more variables
/// for its environment, and whether its pane closes when it ends (a window's own shell does, as in Ptyxis).
pub(crate) struct Launch<'a> {
    pub argv: Vec<String>,
    pub cwd: &'a Path,
    pub logo_first: bool,
    pub appearance: Option<&'a str>,
    pub env: Vec<(String, String)>,
    pub owner: bool,
    /// The user's own shell, started by the owner.
    pub shell: bool,
}
pub(crate) struct Command {
    pub id: String,
    state: Mutex<ResultState>,
    changed: Condvar,
    safety: Arc<events::Safety>,
    tab_id: String,
    allowed: Arc<AtomicBool>,
    /// The tab's own change notice: the end of the command ends the wait of the pane that shows it.
    pane_signal: Arc<window_changes::WindowSignal>,
    /// Started by the window's owner connection: its pane closes when it ends, as in Ptyxis.
    owner: bool,
    /// The agent tool this command was started as (the first command after `agent_tool_set` marked its pane):
    /// its end is an agent event.
    watched: Option<String>,
}
impl Command {
    fn new(id: String, tab_id: String, tab: &Tab, owner: bool, shell: bool) -> Result<Self, CoreError> {
        Ok(Self {
            id,
            state: Mutex::new(ResultState {
                safe: kept_output::KeptOutput::default(),
                safe_total: 0,
                masker: None,
                second: None,
                masking_failed: false,
                finished_event: false,
                output: kept_output::KeptOutput::default(),
                total: 0,
                exited: false,
                drained: false,
                code: None,
                signal: None,
                failure: None,
                shell,
            }),
            changed: Condvar::new(),
            safety: tab.safety.clone(),
            tab_id,
            allowed: tab.allowed.clone(),
            pane_signal: tab.pane_signal.clone(),
            owner,
            watched: if tab.tool_armed.swap(false, Ordering::AcqRel) {
                tab.agent_tool.lock().unwrap().clone()
            } else {
                None
            },
        })
    }
    fn append_safe(&self, s: &mut ResultState, bytes: &[u8]) {
        let start = s.safe_total;
        s.safe_total += bytes.len() as u64;
        s.safe.add(bytes);
        // The logs keep what the masker passed (the planted `log-unmasked` gives them the output before it).
        if !crate::faults::log_unmasked()
            && let Some(logs) = self.safety.logs.get()
        {
            logs.raw(&self.tab_id, bytes);
        }
        self.safety
            .output(&self.tab_id, &self.allowed, &self.id, bytes, start);
    }
    fn completion(&self, s: &mut ResultState) {
        if s.done() && !s.finished_event {
            s.finished_event = true;
            self.safety.window_signal.notify();
            self.pane_signal.notify();
            self.safety.publish(&self.tab_id, &self.allowed, json!({"kind":"command_finished", "command_id":self.id,"exit_code":s.code,"signal":s.signal}));
        }
    }
    /// Makes the command's masker once the policy gives one, and sends it the output printed until then, from its
    /// first byte. While the policy waits for stored secrets the output stays in `output` alone; when that has lost its
    /// beginning, a secret may be cut and no longer be recognised, so the command has no masked copy.
    fn catch_up(&self, s: &mut ResultState) {
        let early = crate::faults::planted("keyring-stream-early");
        if s.masker.is_some() || s.masking_failed || (self.safety.policy.ready().is_err() && !early) {
            return;
        }
        s.masker = self.safety.policy.known_stream().ok();
        s.second = crate::faults::mask_twice().then(|| self.safety.policy.known_stream().ok()).flatten();
        if s.total > s.output.len() as u64 {
            s.masking_failed = true;
            s.limit_shell(self.safety.kept.shell());
            if let Some(logs) = self.safety.logs.get() {
                logs.raw(&self.tab_id, format!("[{}]\n", masking::OUTGREW).as_bytes());
            }
            self.log_end(s);
            return;
        }
        let waiting: Vec<u8> = s.output.iter().copied().collect();
        s.limit_shell(self.safety.kept.shell());
        self.mask(s, &waiting);
        if s.drained {
            self.finish_masking(s);
        }
        if s.exited {
            self.log_end(s);
        }
    }
    /// Says that the command, carried over an update, is the user's own shell. The planted fault
    /// `shell-forgotten-on-update` does not say it.
    fn carried_shell(&self) {
        if !crate::faults::planted("shell-forgotten-on-update") {
            self.state.lock().unwrap().shell = true;
            self.limit_shell();
        }
    }
    /// Applies the limit for a shell's output as it is now.
    fn limit_shell(&self) {
        self.state.lock().unwrap().limit_shell(self.safety.kept.shell());
    }
    /// The command's end in the logs, after its output.
    fn log_end(&self, s: &ResultState) {
        if let Some(logs) = self.safety.logs.get() {
            logs.ended(&self.tab_id, s.code.or_else(|| s.signal.map(|n| 128 + n)));
        }
    }
    /// The command's state for a reader of its masked output: Err while that is held back, or when there is none.
    fn masked(&self) -> Result<std::sync::MutexGuard<'_, ResultState>, CoreError> {
        self.safety.policy.ready()?;
        let mut s = self.state.lock().unwrap();
        self.catch_up(&mut s);
        if s.masking_failed {
            // A shell's output may have been cut since, so its length does not say it.
            let outgrew = s.total > kept_output::KEPT_MOST as u64 && s.safe_total == 0;
            return Err(error("masking_unavailable", if outgrew { masking::OUTGREW } else { "masking policy unavailable" }));
        }
        Ok(s)
    }
    /// Sends `bytes` of the command's output through its masker.
    fn mask(&self, s: &mut ResultState, bytes: &[u8]) {
        let pushed = s.masker.as_mut().map(|m| m.push(bytes));
        let pushed = match (pushed, s.second.as_mut()) {
            (Some(Ok(safe)), Some(second)) => {
                crate::mask_count::note(&self.tab_id, safe.len(), "output-command");
                Some(second.push(&safe))
            }
            (pushed, _) => pushed,
        };
        match pushed {
            Some(Ok(safe)) => self.append_safe(s, &safe),
            _ => s.masking_failed = true,
        }
    }
    /// The end of the output: what the masker still held back comes out.
    fn finish_masking(&self, s: &mut ResultState) {
        let mut finished = s.masker.as_mut().map(boltty_mask::Masker::finish);
        if let (Some(Ok(safe)), Some(mut second)) = (&finished, s.second.take()) {
            finished = Some(second.push(safe).and_then(|mut safe| {
                safe.extend(second.finish()?);
                Ok(safe)
            }));
        }
        match finished {
            Some(Ok(safe)) => self.append_safe(s, &safe),
            _ => s.masking_failed = true,
        }
    }
    pub fn append(&self, bytes: &[u8]) {
        let mut s = self.state.lock().unwrap();
        self.catch_up(&mut s);
        // Each chunk of output goes through the command's masker once; the safe screen and the events take its
        // result, so nothing masks the same bytes again.
        crate::mask_count::note(&self.tab_id, bytes.len(), "output-command");
        if crate::faults::log_unmasked()
            && let Some(logs) = self.safety.logs.get()
        {
            logs.raw(&self.tab_id, bytes);
        }
        if s.masker.is_some() {
            self.mask(&mut s, bytes);
        }
        s.total += bytes.len() as u64;
        s.output.add(bytes);
    }
    pub fn exited(&self, code: Option<i32>, signal: Option<i32>) {
        let mut s = self.state.lock().unwrap();
        s.exited = true;
        s.code = code;
        s.signal = signal;
        self.completion(&mut s);
        self.changed.notify_all();
        // Output still held back is logged later, and the end after it (`catch_up`).
        if s.masker.is_some() || s.masking_failed || self.safety.policy.ready().is_ok() {
            self.log_end(&s);
        }
        drop(s);
        if let Some(agent) = &self.watched {
            agent_events::tool_command_ended(&self.safety, &self.tab_id, agent, code, signal);
        }
    }
    pub fn failed(&self, message: String) {
        self.state.lock().unwrap().failure = Some(message);
    }
    /// The output was read to its end. `make_room` gets the bytes the command keeps before anyone is told that it is
    /// done; the command's state is locked meanwhile.
    fn drained(&self, make_room: impl FnOnce(usize)) {
        let mut s = self.state.lock().unwrap();
        if !s.drained {
            self.catch_up(&mut s);
            if s.masker.is_some() {
                self.finish_masking(&mut s);
            }
            make_room(s.output.len() + s.safe.len());
            s.drained = true;
            self.completion(&mut s);
        }
        self.changed.notify_all();
    }
}
struct Commands {
    driver: Option<status::Driver>,
    current: Option<String>,
    all: BTreeMap<String, Arc<Command>>,
}
pub(crate) struct Tab {
    allowed: Arc<AtomicBool>,
    permission: AtomicU64,
    safety: Arc<events::Safety>,
    id: String,
    last_output: Mutex<Instant>,
    last_input: Mutex<Option<Instant>>,
    was_waiting: AtomicBool,
    closed: AtomicBool,
    lifecycle: Mutex<()>,
    terminal: Mutex<Terminal>,
    commands: Mutex<Commands>,
    process: Mutex<Option<Process>>,
    actions: Mutex<actions::ActionState>,
    /// The commands the pane's last screen named, as it showed them.
    shown_commands: Mutex<shown_commands::ShownCommands>,
    /// Saved history's actor: 'you' or the agent whose input came last.
    last_actor: Mutex<String>,
    /// The configured agent tool this terminal was opened for, named by the owner.
    agent_tool: Mutex<Option<String>>,
    /// The line that runs here as last masked for the restore, which asks for it several times a second.
    masked_line: Mutex<Option<masking::MaskedLine>>,
    /// The coding agent the owner started for this pane over the Agent Client Protocol.
    agent: Mutex<Option<Arc<agent_session::AgentSession>>>,
    /// The pane's AI help conversation, shared by Ask and the help panel.
    ai: Mutex<ai_help::Conversation>,
    /// `agent_tool_set` marked the pane: the next command started in it is the agent tool, watched for its end.
    tool_armed: AtomicBool,
    /// This tab's own change notice, so a window pane waiting for its tab is not woken by every other tab's output.
    pane_signal: Arc<window_changes::WindowSignal>,
    /// The last answer to who reads the pane's input, and what it was worked out from (agent.rs, `input_state`).
    reader_cache: Mutex<Option<agent::ReaderCache>>,
    /// A pane's side shell (`side_shell_open`): reached by the owner alone, never by an agent; its commands stay out
    /// of saved history, the recent commands and the notices.
    side: AtomicBool,
    /// The pane of a runner session (`boltty-cli run`): its commands are runs, each with its whole kept output.
    runs: AtomicBool,
    /// The token of the terminal's programs and what they reported about starting them again.
    reports: Mutex<crate::program_resume::Reports>,
}
impl Tab {
    #[allow(clippy::too_many_arguments)]
    fn new(
        rows: usize,
        cols: usize,
        allowed: bool,
        id: String,
        safety: Arc<events::Safety>,
        focus: Arc<Mutex<Option<(u64, String)>>>,
        history_lines: usize,
        extended_keys: bool,
    ) -> Self {
        let mut terminal = Terminal::with_options(rows, cols, history_lines, extended_keys);
        terminal.set_focus_tracker(focus);
        Self {
            allowed: Arc::new(AtomicBool::new(allowed)),
            permission: AtomicU64::new(0),
            safety,
            id,
            last_output: Mutex::new(Instant::now()),
            last_input: Mutex::new(None),
            was_waiting: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            lifecycle: Mutex::new(()),
            terminal: Mutex::new(terminal),
            commands: Mutex::new(Commands {
                driver: None,
                current: None,
                all: BTreeMap::new(),
            }),
            process: Mutex::new(None),
            actions: Mutex::new(actions::ActionState::default()),
            shown_commands: Mutex::default(),
            last_actor: Mutex::new("you".into()),
            agent_tool: Mutex::new(None),
            masked_line: Mutex::new(None),
            tool_armed: AtomicBool::new(false),
            agent: Mutex::new(None),
            ai: Mutex::new(ai_help::Conversation::default()),
            pane_signal: Arc::new(window_changes::WindowSignal::new()),
            reader_cache: Mutex::new(None),
            side: AtomicBool::new(false),
            runs: AtomicBool::new(false),
            reports: Mutex::default(),
        }
    }
    /// The command the window started in this tab (its shell) has exited and been read to the end: the window closes
    /// the pane (`finished_shells`, and `finished` in the tab's `window_changes`).
    pub(crate) fn shell_finished(&self) -> bool {
        let commands = self.commands.lock().unwrap();
        commands.current.as_ref().and_then(|id| commands.all.get(id))
            .is_some_and(|c| c.owner && c.state.lock().unwrap().done())
    }
    /// Wakes the window: the pane waiting for this tab, and anything waiting for the whole session.
    fn notify_window(&self) {
        self.pane_signal.notify();
        self.safety.window_signal.notify();
    }
    pub(crate) fn set_actor(&self, actor: String) {
        *self.last_actor.lock().unwrap() = actor;
    }
    /// Send blocks sealed since the last call to saved history and the logs, masked by the strict
    /// policy (history's capped). Raw text never leaves this function.
    fn save_history(&self) {
        let history = self.safety.history.get();
        let logs = self.safety.logs.get().filter(|logs| logs.enabled());
        if history.is_none() && logs.is_none() {
            return;
        }
        // Blocks are sealed whether or not history is saved: the history panel lists the commands of this run
        // from the server's memory, also with history off. Only saving to the file depends on the setting.
        let enabled = history.is_some_and(crate::history::History::enabled);
        let needs_origin = {
            let mut terminal = self.terminal.lock().unwrap();
            terminal.record_history(true);
            terminal.needs_origin()
        };
        // Never hold the terminal lock while taking the process lock.
        let cwd = if needs_origin { self.process.lock().unwrap().as_ref().and_then(Process::cwd) } else { None };
        let actor = self.last_actor.lock().unwrap().clone();
        // Until the stored secrets are known the blocks wait in the terminal.
        if masking::saving(|| self.safety.policy.ready()).is_err_and(|e| e.code == "secrets_pending") {
            self.terminal.lock().unwrap().keep_sealed(
                |block| (block.reported_cwd.clone().or_else(|| cwd.clone()), actor.clone()),
                stored_secrets::SEALED_MAX,
            );
            return;
        }
        let sealed = self.terminal.lock().unwrap()
            .take_sealed(|block| (block.reported_cwd.clone().or_else(|| cwd.clone()), actor.clone()));
        for mut block in sealed {
            let typed = block.command.clone();
            // The planted `log-unmasked` logs the block as the screen read it, before the masker.
            let unmasked = crate::faults::log_unmasked().then(|| block.clone());
            if masking::saving(|| self.safety.policy.block(&mut block, true)).is_err() { continue; }
            // The masker changed the command, as it was read off the screen or now: it held a secret, so lists of
            // commands leave it out.
            let masked = block.command_masked || block.command != typed;
            let (cwd, actor) = block.origin.take().unwrap_or((None, "you".into()));
            if let Some(logs) = logs {
                let logged = unmasked.as_ref().unwrap_or(&block);
                logs.record(crate::logs::Record {
                    pane: self.id.clone(),
                    started_unix_ms: block.started_unix_ms,
                    cwd: cwd.clone(),
                    typed_by: if actor == "you" { "owner".into() } else { format!("agent {actor}") },
                    command: logged.command.clone().unwrap_or_default(),
                    output: logged.output.clone(),
                    end: match (block.complete, block.exit_code) {
                        (true, Some(code)) => crate::logs::End::Exit { code, duration_ms: block.duration_ms.unwrap_or(0) },
                        _ => crate::logs::End::Interrupted,
                    },
                });
            }
            let Some(history) = history else { continue };
            if let Some(command) = &block.command {
                history.remember(crate::history::SessionRun {
                    tab_id: self.id.clone(),
                    run: crate::history::SavedRun {
                        command: command.clone(), cwd: cwd.clone(), actor: actor.clone(),
                        started_at: block.started_unix_ms, exit_code: block.exit_code, masked,
                        instance: crate::instance::name().to_owned(),
                    },
                });
            }
            if !enabled { continue; }
            let cut = crate::history::cap_output(&mut block.output, history.output_cap());
            history.command(crate::history::Record {
                tab_id: self.id.clone(), started_at: block.started_unix_ms, cwd, actor, command: block.command,
                masked, exit_code: block.exit_code, duration_ms: block.duration_ms, complete: block.complete,
                output: block.output, output_truncated: cut || block.truncated,
            });
        }
    }
    /// The stored secrets are known: what the pane held back goes on, masked. Gives how many finished blocks were dropped
    /// meanwhile.
    fn release_held(&self) -> usize {
        let commands = self.commands_in_order();
        for (at, command) in commands.iter().enumerate() {
            let copied = {
                let mut s = command.state.lock().unwrap();
                let waited = !s.copied();
                command.catch_up(&mut s);
                waited && s.copied()
            };
            command.changed.notify_all();
            // One after the other, so that the masked copies of many commands are never all held at once.
            if copied {
                self.limit_finished(&commands[..=at], None);
            }
        }
        self.limit_finished(&commands, None);
        if !self.side.load(Ordering::Acquire) {
            self.save_history();
        }
        self.notify_window();
        self.terminal.lock().unwrap().take_sealed_dropped()
    }
    /// Server shutdown: a running block is saved as interrupted.
    pub(crate) fn interrupt_for_history(&self) {
        self.terminal.lock().unwrap().interrupt();
        self.save_history();
    }
    pub fn feed(&self, command: &str, bytes: &[u8]) {
        self.take_output(bytes, !bytes.is_empty(), |terminal, mask| terminal.feed_masked(command, bytes, mask));
        if crate::faults::planted("running-output-counts") {
            self.limit_finished(&self.commands_in_order(), None);
        }
    }
    /// When output the terminal holds back for a synchronized update must show; None while it holds none.
    pub fn held_until(&self) -> Option<Instant> {
        self.terminal.lock().unwrap().held_until()
    }
    /// Until when the windows are not told of a large output whose rest may follow; None when they know all.
    pub fn untold_until(&self) -> Option<Instant> {
        self.terminal.lock().unwrap().untold_until()
    }
    /// Tells the windows of the output that waited for its rest.
    pub fn tell_window(&self) {
        self.terminal.lock().unwrap().untold = None;
        self.notify_window();
    }
    /// Shows the output held back for a synchronized update that the program has not ended.
    pub fn release_held_output(&self) {
        self.take_output(&[], true, Terminal::release_held);
    }
    /// Has the terminal take output with `take`, which returns the replies the program is owed, then does what new
    /// output brings with it. `bytes` is what just came from the program, and `shows` says whether anything did.
    fn take_output(&self, bytes: &[u8], shows: bool, take: impl FnOnce(&mut Terminal, &crate::terminal::LineMask<'_>) -> Vec<Vec<u8>>) {
        *self.last_output.lock().unwrap() = Instant::now();
        let (responses,starts,notices,reports,told)={
            let mut terminal=self.terminal.lock().unwrap();
            let before=terminal.woken_for();
            let responses=take(&mut terminal,&|lines: &mut [String],wraps: &[bool],cursor| {
                // While the policy is held a command is kept as typed: every later reader masks it.
                self.safety.policy.held().is_some() || self.safety.policy.mask_lines(lines,wraps,cursor).is_ok()
            });
            // Once the terminal shows shell marks, its output is logged in records, never as output without a command.
            if let Some(logs) = self.safety.logs.get()
                && logs.enabled()
                && terminal.shell_marked()
            {
                logs.marked(&self.id);
            }
            (responses,terminal.take_command_starts(),terminal.take_notices(),terminal.take_reports(),terminal.told()!=before)
        };
        self.take_reports(bytes, reports);
        // A side shell's commands and notices are the user's alone: nothing of them is recorded or saved.
        let side = self.side.load(Ordering::Acquire);
        let (starts, notices) = if side {
            (Vec::new(), Vec::new())
        } else {
            (starts, notices)
        };
        // A command is held as typed: masked whole before it is cut to 128 characters and recorded.
        for command in starts {
            let command = self.safety.policy.owner_label(&command);
            if command.is_empty() { continue; }
            let command: String = command.chars().take(128).collect();
            self.safety.record_recent("command_run", &self.id, json!({"program": command}));
        }
        // A program's notification is terminal text: masked as the screen is before the window sees it.
        for (title, body) in notices {
            let mask = |text: &str| if text.is_empty() { String::new() } else { self.safety.policy.text(text, true).unwrap_or_default() };
            // The notification leaves for the desktop: held back, it still says that the program wants something.
            let held = self.safety.policy.ready().is_err_and(|e| e.code == "secrets_pending");
            let body = if held { "Sent a notification. Its text is held back until the system keyring answers.".into() } else { mask(&body) };
            if !body.is_empty() {
                self.safety.record_notice(&self.id, mask(&title), body);
            }
        }
        if !side {
            self.save_history();
        }
        if shows {
            *self.last_output.lock().unwrap()=Instant::now();
            if !side {
                self.safety.readiness.activity(&self.id);
            }
        }
        if told {
            self.notify_window();
        }
        if !responses.is_empty()
            && let Some(p) = &*self.process.lock().unwrap()
        {
            for r in responses {
                let _ = p.input(r);
            }
        }
    }
    /// Takes the resume reports that came with the output `bytes`.
    fn take_reports(&self, bytes: &[u8], reports: Vec<Vec<u8>>) {
        if !reports.is_empty() && !crate::faults::report_in_pieces(bytes) {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |now| now.as_secs());
            let process = self.process.lock().unwrap();
            let look = |pid| process.as_ref()?.member(pid);
            let mut kept = self.reports.lock().unwrap();
            for report in reports {
                kept.take(&report, now, &look);
            }
        }
        // After the reports: output can bring one and what follows it at once.
        crate::faults::plant_reports(bytes, &self.reports);
    }
    pub fn eof(&self, _: &str) {
        // The program is gone, so the end of its update will not come.
        if self.held_until().is_some() {
            self.release_held_output();
        }
        self.terminal.lock().unwrap().eof();
        if !self.side.load(Ordering::Acquire) {
            self.save_history();
        }
    }
    fn command(&self, id: &str) -> Result<Arc<Command>, CoreError> {
        self.commands
            .lock()
            .unwrap()
            .all
            .get(id)
            .cloned()
            .ok_or_else(|| error("not_found", "unknown command"))
    }
    /// Asks the tab's program to end without waiting for it (the process's `begin_stop`); `close` then waits for it.
    fn begin_stop(&self) {
        if let Some(process) = self.process.lock().unwrap().as_ref() {
            process.begin_stop();
        }
    }
    fn close(&self) {
        let _guard = self.lifecycle.lock().unwrap();
        if !self.closed.swap(true, Ordering::AcqRel) {
            if let Some(logs) = self.safety.logs.get() {
                logs.closed(&self.id);
            }
            self.commands.lock().unwrap().driver = None;
            self.safety.status.close_tab(&self.id);
            self.safety
                .publish(&self.id, &self.allowed, json!({"kind":"terminal_closed"}));
            self.safety.forget_event_signal(&self.id);
        }
        let process = self.process.lock().unwrap().take();
        if let Some(p) = process {
            p.stop();
        }
        // Ends the pane's agent process.
        drop(self.agent.lock().unwrap().take());
    }
}
struct State {
    tabs: BTreeMap<String, Arc<Tab>>,
    next_tab: u64,
    next_command: u64,
    shutdown: bool,
    workspace: Workspace,
    /// Each client's view, the panes' sizes and the sessions' handles.
    clients: sessions::Clients,
    /// The sessions' settings from the config file.
    settings: sessions::SessionSettings,
    /// What commands typed in panes may do, their questions and grants.
    pane_door: sessions_pane::PaneDoor,
    /// The panes' side shells, by their own id (`<pane>~side`); not tabs: never listed, laid out or restored.
    sides: BTreeMap<String, Arc<Tab>>,
    /// Which window holds each tab (window_groups.rs).
    windows: window_groups::Windows,
}
struct Inner(
    Mutex<State>,
    Arc<events::Safety>,
    Mutex<Option<std::thread::JoinHandle<()>>>,
    Arc<Mutex<Option<(u64, String)>>>,
);
impl Drop for Inner {
    fn drop(&mut self) {
        self.1.stop.store(true, Ordering::Release);
        self.1.wake_waits();
        self.1.readiness.wake();
        if let Some(handle) = self.2.get_mut().unwrap().take()
            && handle.thread().id() != std::thread::current().id()
        {
            let _ = handle.join();
        }
        let s = self.0.get_mut().unwrap();
        for t in s.tabs.values().chain(s.sides.values()) {
            t.close();
        }
    }
}
#[derive(Clone)]
pub struct Engine(Arc<Inner>);
impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}
impl Engine {
    pub fn new() -> Self {
        let engine = Self(Arc::new(Inner(
            Mutex::new(State {
                tabs: BTreeMap::new(),
                next_tab: 0,
                next_command: 0,
                shutdown: false,
                workspace: Workspace::empty(),
                clients: sessions::Clients::default(),
                settings: sessions::SessionSettings::default(),
                pane_door: sessions_pane::PaneDoor::default(),
                sides: BTreeMap::new(),
                windows: window_groups::Windows::default(),
            }),
            Arc::new(events::Safety::new()),
            Mutex::new(None),
            Arc::new(Mutex::new(None)),
        )));
        engine.start_monitor();
        engine
    }
    /// Saved history for this server; set once, before the first tab.
    pub fn set_history(&self, history: crate::history::History) {
        let _ = self.0.1.history.set(history);
    }
    pub fn history(&self) -> Option<crate::history::History> {
        self.0.1.history.get().cloned()
    }
    /// Shutdown: save every running block as interrupted, then write, end the
    /// session and checkpoint. Call before the shells are stopped.
    pub fn finish_history(&self) {
        let Some(history) = self.0.1.history.get() else { return; };
        let tabs: Vec<_> = self.0.0.lock().unwrap().tabs.values().cloned().collect();
        for tab in tabs { tab.interrupt_for_history(); }
        history.finish();
    }
    /// Starts the server's logs (once; later calls change their settings). A server that took over from an earlier
    /// build goes on in the folders that build handed over.
    pub fn start_logs(&self, settings: crate::logs::Settings) {
        if let Some(logs) = self.0.1.logs.get() {
            logs.configure(settings);
            return;
        }
        let sessions = Arc::downgrade(&self.0);
        let resolve: crate::logs::Resolve = Box::new(move |pane| {
            let inner = sessions.upgrade()?;
            let s = inner.0.lock().ok()?;
            let group = s.workspace.groups.iter().find(|g| g.layout.contains(pane))?;
            Some(crate::logs::SessionInfo { panes: group.layout.leaves(), name: group.name.clone() })
        });
        let notices = Arc::downgrade(&self.0);
        let notice: crate::logs::Notice = Box::new(move |message| {
            if let Some(inner) = notices.upgrade() {
                Self(inner).notice(message);
            } else {
                eprintln!("boltty: {message}");
            }
        });
        let handed = self.0.1.logs_handed.lock().unwrap().take();
        let _ = self.0.1.logs.set(crate::logs::Logs::start(settings, resolve, notice, handed));
    }
    /// The server's logs, once started.
    pub fn logs(&self) -> Option<crate::logs::Logs> {
        self.0.1.logs.get().cloned()
    }
    /// Writes the log records queued so far to their files; the logs go on.
    pub(crate) fn flush_logs(&self) {
        if let Some(logs) = self.0.1.logs.get() {
            logs.flush();
        }
    }
    /// Writes every queued log line out and ends the logs' writer (the server stops).
    pub fn finish_logs(&self) {
        if let Some(logs) = self.0.1.logs.get() {
            logs.finish();
        }
    }
    /// What the next build of this server needs to go on writing the same log folders: everything queued is written
    /// first. Empty when no logs run.
    pub fn logs_handover_state(&self) -> String {
        self.0.1.logs.get().map(crate::logs::Logs::handover_state).unwrap_or_default()
    }
    /// Keeps what an earlier build handed over about its logs, for `start_logs`.
    pub fn set_logs_handover_state(&self, state: String) {
        if !state.is_empty() {
            *self.0.1.logs_handed.lock().unwrap() = Some(state);
        }
    }
    /// A one-line notice the person should see (Recent activity and the server log).
    pub fn notice(&self, message: &str) {
        eprintln!("boltty: {message}");
        self.0.1.record_recent("notice", "", json!({"message": self.0.1.policy.owner_label(message)}));
    }
    /// Publish focus only from an authenticated owner connection.
    pub fn set_window_focus(&self, connection: u64, tab: Option<&str>) -> Result<(), CoreError> {
        if let Some(id) = tab {
            self.tab(id, true)?;
            *self.0.3.lock().map_err(|_| error("internal", "focus state unavailable"))? = Some((connection, id.to_owned()));
            self.window_focus_set(connection, id);
        } else {
            self.clear_window_focus(connection);
        }
        Ok(())
    }
    /// A disconnected/unfocused window cannot clear another owner's focus.
    pub fn clear_window_focus(&self, connection: u64) {
        if let Ok(mut focus) = self.0.3.lock()
            && focus.as_ref().is_some_and(|(owner, _)| *owner == connection) { *focus = None; }
    }
    fn tab(&self, id: &str, trusted: bool) -> Result<Arc<Tab>, CoreError> {
        // Do not admit a fresh lease halfway through an epoch-wide revoke.
        let _authority = (!trusted).then(|| self.0.1.authority.lock().unwrap());
        self.check_agent_mode(trusted)?;
        let tab = {
            let s = self.0.0.lock().unwrap();
            // A side shell is the owner's alone: an agent never finds one.
            s.tabs
                .get(id)
                .or_else(|| if trusted { s.sides.get(id) } else { None })
                .cloned()
        }
        .ok_or_else(|| error("not_found", "unknown tab"))?;
        if !trusted && !tab.allowed.load(Ordering::Acquire) {
            return Err(error(
                "permission_denied",
                "Agent access is disabled for this tab",
            ));
        }
        Ok(tab)
    }
    /// A side shell by its own id, for the owner (`tab` never offers one to an agent).
    fn side_tab(&self, id: &str) -> Option<Arc<Tab>> {
        self.0.0.lock().unwrap().sides.get(id).cloned()
    }
    /// The side shell of a pane, if it has one.
    pub(crate) fn side_of(&self, pane: &str) -> Option<Arc<Tab>> {
        self.side_tab(&side_id(pane))
    }
    /// Ends a pane's side shell and its processes.
    fn close_side(&self, pane: &str) {
        let side = self.0.0.lock().unwrap().sides.remove(&side_id(pane));
        if let Some(side) = side {
            side.close();
            crate::shell::forget(&side_id(pane));
        }
    }
    /// `side_shell_open`: the pane's side shell, the user's shell started in `cwd` with Boltty's prompt marks so its
    /// commands become blocks. A pane has one; asking again answers with the one it has.
    fn side_shell_open(&self, args: &Value) -> Result<Value, CoreError> {
        let pane = string(args, "tab_id")?;
        let id = side_id(pane);
        let rows = number(args, "rows", 1, 1000)? as usize;
        let cols = number(args, "cols", 1, 1000)? as usize;
        dimensions(rows, cols)?;
        {
            let mut s = self.0.0.lock().unwrap();
            if !s.tabs.contains_key(pane) {
                return Err(error("not_found", "unknown tab"));
            }
            if s.sides.contains_key(&id) {
                return Ok(json!({"side_id": id, "opened": false}));
            }
            if s.shutdown {
                return Err(error("resource_limit", "engine shut down"));
            }
            let history = Self::history_lines(&s);
            let extended_keys = Self::extended_keys(&s);
            let tab = Tab::new(rows, cols, false, id.clone(), self.0.1.clone(), self.0.3.clone(), history, extended_keys);
            tab.side.store(true, Ordering::Release);
            s.sides.insert(id.clone(), Arc::new(tab));
        }
        let run = json!({"tab_id": id, "argv": args.get("argv").cloned().unwrap_or(Value::Null),
            "cwd": args.get("cwd").cloned().unwrap_or(Value::Null)});
        if let Err(failure) = self.request("run", &run, true) {
            self.close_side(pane);
            return Err(failure);
        }
        Ok(json!({"side_id": id, "opened": true}))
    }
    pub fn tab_ids(&self) -> Vec<String> {
        self.0.0.lock().unwrap().tabs.keys().cloned().collect()
    }
    pub fn agent_permission(&self, tab_id: &str) -> Result<bool, CoreError> {
        Ok(self.tab(tab_id, true)?.allowed.load(Ordering::Acquire))
    }
    pub fn set_agent_permission(&self, tab_id: &str, allowed: bool) -> Result<(), CoreError> {
        let tab = self.tab(tab_id, true)?;
        let _authority = self.0.1.authority.lock().unwrap();
        let _guard = tab.lifecycle.lock().unwrap();
        tab.allowed.store(allowed, Ordering::Release);
        tab.permission.fetch_add(1, Ordering::AcqRel);
        tab.safety.wake_waits();
        tab.safety.window_signal.notify();
        for command in tab.commands.lock().unwrap().all.values() {
            command.changed.notify_all();
        }
        Ok(())
    }
    /// Masks a block for reading (agents' `list_blocks`, the palette's block actions). A block still running, or cut
    /// at its 1 MiB limit, is masked as unfinished: a secret that may go on past its end is held back, not shown in
    /// part. The planted fault `blocks-raw` masks nothing; `no-truncated-rule` masks a cut block as finished.
    pub(crate) fn mask_block(&self, tab: &Tab, block: &mut crate::terminal::Block) -> Result<(), CoreError> {
        if crate::faults::planted("blocks-raw") {
            return Ok(());
        }
        let finished = block.complete
            || tab.command(&block.command_id).ok().is_some_and(|c| c.state.lock().unwrap().done());
        let complete = finished && (!block.truncated || crate::faults::planted("no-truncated-rule"));
        self.0.1.policy.block(block, complete)
    }
    pub fn snapshot(&self, tab_id: &str) -> Result<TerminalSnapshot, CoreError> {
        let tab = self.tab(tab_id, true)?;
        let whole = crate::faults::mask_whole_scrollback() || self.0.1.policy.spans_lines();
        let (text, screen) = tab.terminal.lock().unwrap().display_window(whole, crate::faults::mask_screen_only());
        Ok(screen.masked(&self.0.1.policy.display_text(text)?))
    }
    pub fn input(&self, tab_id: &str, bytes: &[u8]) -> Result<(), CoreError> {
        if bytes.len() > 1024 * 1024 {
            return Err(error("resource_limit", "input exceeds 1 MiB"));
        }
        let t = self.tab(tab_id, true)?;
        let p = t.process.lock().unwrap();
        let p = p
            .as_ref()
            .ok_or_else(|| error("not_found", "no active process"))?;
        *t.last_input.lock().unwrap() = Some(Instant::now());
        t.set_actor("you".into());
        {
            let mut terminal = t.terminal.lock().unwrap();
            terminal.note_input();
            // Only a line break submits: a key the shell edits its line with (Ctrl+U, an arrow) leaves it at its
            // prompt with no new marks to say so, and the window's command input must not step aside for it.
            if bytes.iter().any(|byte| matches!(byte, b'\r' | b'\n')) {
                terminal.input_submitted();
            }
        }
        let result=p.input(bytes.to_vec()).map_err(|e| error("resource_limit", e.to_string()));
        if result.is_ok(){self.0.1.readiness.activity(tab_id);}
        result
    }
    pub fn resize(&self, tab_id: &str, rows: usize, cols: usize) -> Result<(), CoreError> {
        dimensions(rows, cols)?;
        let t = self.tab(tab_id, true)?;
        let _guard = t.lifecycle.lock().unwrap();
        // The grid first, then the PTY: the shell's redraw after SIGWINCH must land on the reflowed grid (and on a
        // prompt line already emptied for it), never be fed before the grid changes size.
        t.terminal.lock().unwrap().resize(rows, cols);
        if let Some(p) = &*t.process.lock().unwrap() {
            match p.tx.try_send(Control::Resize(rows, cols)) {
                // An exited PTY has no reader, but its retained screen must
                // still resize when a split collapses or the window changes.
                Ok(()) => p.wake_control(),
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {}
                Err(std::sync::mpsc::TrySendError::Full(_)) => {
                    return Err(error("resource_limit", "PTY control queue unavailable"));
                }
            }
        }
        // Every window showing the pane fetches it again, also one waiting on this tab alone: with several clients the
        // size may be another client's, and each draws the pane at the size it has.
        t.notify_window();
        Ok(())
    }
    pub fn shutdown(&self) {
        // The restore saves each pane's last output while the panes still exist (restore_support.rs).
        restore_support::before_stop(self);
        self.0.1.stop.store(true, Ordering::Release);
        self.record_ended_runs();
        // Every long wait looks at `stopping` when it wakes and answers at once, so the client threads the server
        // joins next all end within one look.
        if !crate::faults::shutdown_skips_wait_wake() {
            self.0.1.wake_waits();
            self.0.1.window_signal.notify();
            self.0.1.workspace_signal.notify();
        }
        self.0.1.readiness.wake();
        let tabs = {
            let mut s = self.0.0.lock().unwrap();
            s.shutdown = true;
            s.workspace = Workspace::empty();
            std::mem::take(&mut s.tabs)
        };
        // Every pane is asked to end first and then waited for, so the server takes as long as its slowest pane
        // rather than the sum of them (each may take up to 0.7 s). The planted `shutdown-panes-in-turn` asks one at
        // a time.
        if !crate::faults::shutdown_panes_in_turn() {
            for t in tabs.values() {
                t.begin_stop();
            }
        }
        if crate::faults::stop_kills_detached() {
            platform::kill_detached_children();
        }
        for t in tabs.values() {
            t.close();
        }
        if let Some(handle) = self.0.2.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
    /// True only after the final explicitly closed tab, not on client loss.
    pub fn idle_exit_ready(&self) -> bool {
        let s = self.0.0.lock().unwrap();
        s.next_tab > 0 && s.tabs.is_empty()
    }

    pub fn scroll(&self, tab_id: &str, delta: i32) -> Result<(), CoreError> {
        let tab = self.tab(tab_id, true)?;
        tab.terminal.lock().unwrap().scroll(delta);
        tab.notify_window();
        Ok(())
    }

    /// The history panel's list of a window's own commands: those finished in the tabs `tab_ids` while this
    /// server ran, masked, with who ran them, whether or not history is saved; and whether it is saved.
    fn history_runs(&self, args: &Value) -> Result<Value, CoreError> {
        let tabs: Vec<String> = match args.get("tab_ids") {
            Some(Value::Array(items)) if items.len() <= 4096 => items
                .iter()
                .map(|item| item.as_str().map(str::to_owned).ok_or_else(|| invalid("tab_ids holds a non-string")))
                .collect::<Result<_, _>>()?,
            _ => return Err(invalid("tab_ids must be a list of at most 4096 tab ids")),
        };
        let Some(history) = self.0.1.history.get() else {
            return Ok(json!({"runs": [], "saving": false}));
        };
        let runs: Vec<Value> = history
            .session_runs(&tabs)
            .into_iter()
            .map(|run| {
                let mut row = saved_row(&run.run);
                row["tab_id"] = run.tab_id.into();
                row
            })
            .collect();
        Ok(json!({"runs": runs, "saving": history.enabled()}))
    }

    /// One page of this machine's saved history, for the history panel of a window on another machine, which must never
    /// read its own machine's file instead: `runs`, newest first, older than `before` (`[started_at, id]`, the last
    /// page's `next`; null for the newest), and `next`, null after the last page.
    fn history_saved(&self, args: &Value) -> Result<Value, CoreError> {
        let before = match args.get("before") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                serde_json::from_value::<crate::history::Cursor>(value.clone())
                    .map_err(|_| invalid("before must be [started_at, id] or null"))?,
            ),
        };
        let Some(path) = crate::platform::history_path() else {
            return Ok(json!({"runs": [], "next": null}));
        };
        let page = crate::history::saved_page(&path, HISTORY_WAIT, before).map_err(|why| error("history_failed", why))?;
        Ok(json!({"runs": page.runs.iter().map(saved_row).collect::<Vec<_>>(), "next": page.next}))
    }

    /// The repository each of `folders` belongs to on this machine (its main folder, null outside any), and this
    /// machine's home folder.
    fn history_folders(&self, args: &Value) -> Result<Value, CoreError> {
        let folders: Vec<String> = args
            .get("folders")
            .and_then(|folders| serde_json::from_value(folders.clone()).ok())
            .filter(|folders: &Vec<String>| folders.len() <= 4096)
            .ok_or_else(|| invalid("folders must be a list of at most 4096 folders"))?;
        let repositories: serde_json::Map<String, Value> = folders
            .into_iter()
            .map(|folder| {
                let main = crate::project::project_of(Path::new(&folder)).map(|main| main.display().to_string());
                (folder, json!(main))
            })
            .collect();
        let home = crate::platform::home_dir().map(|home| home.display().to_string());
        Ok(json!({"repositories": repositories, "home": home}))
    }

    /// How many saved runs of exactly `command` this machine's file holds, or (`delete`) deletes them, their text
    /// overwritten, and forgets the runs kept in memory. Replies with `runs`, how many there were.
    fn history_change(&self, command: &str, delete: bool) -> Result<Value, CoreError> {
        use crate::history::{DeleteHow, Store};
        let store = crate::platform::history_path().map(|path| Store::open(&path)).transpose();
        // The planted faults `history-delete-one-run` and `history-delete-leaves-text`, as the window plants them for
        // this machine's own panel.
        let how = if crate::faults::planted("history-delete-one-run") {
            DeleteHow::Latest
        } else if crate::faults::planted("history-delete-leaves-text") {
            DeleteHow::LeavingText
        } else {
            DeleteHow::All
        };
        let runs = store
            .and_then(|store| match store {
                None => Ok(0),
                Some(store) if delete => store.delete_command(command, how),
                Some(store) => store.count_command(command),
            })
            .map_err(|why| error("history_failed", why))?;
        if delete && let Some(history) = self.0.1.history.get() {
            history.forget(command);
        }
        Ok(json!({"runs": runs}))
    }

    /// The title a tab goes by while it has no name: its shell's or program's title (OSC 0 or 2), else the name of its
    /// working folder.
    fn automatic_title(&self, tab: &Tab) -> Option<String> {
        if let Some(title) = tab.terminal.lock().unwrap().title().filter(|title| !title.is_empty()) {
            return Some(title);
        }
        let reported = tab.terminal.lock().unwrap().cwd();
        let folder = reported.or_else(|| tab.process.lock().unwrap().as_ref().and_then(Process::cwd))?;
        Path::new(&folder).file_name().map(|name| name.to_string_lossy().into_owned())
    }

    /// `tab_rename`: names the window tab that holds pane `tab_id`, or clears its name. The name is saved as
    /// [`tab_name::clean`] leaves it, and a name equal to the tab's automatic title is no name. Replies with the name
    /// saved, null when there is none.
    fn tab_rename(&self, args: &Value) -> Result<Value, CoreError> {
        let pane = string(args, "tab_id")?;
        let name = match args.get("name") {
            None | Some(Value::Null) => None,
            Some(Value::String(name)) => Some(name.as_str()),
            Some(_) => return Err(invalid("name must be a string or null")),
        };
        let (focus, tab) = {
            let s = self.0.0.lock().unwrap();
            let group = s
                .workspace
                .groups
                .iter()
                .find(|group| group.layout.contains(pane))
                .ok_or_else(|| error("not_found", "unknown pane"))?;
            (group.focus.clone(), s.tabs.get(&group.focus).cloned())
        };
        let automatic = tab.and_then(|tab| self.automatic_title(&tab)).and_then(|title| tab_name::clean(&title));
        let saved = name
            .and_then(tab_name::clean)
            .filter(|name| automatic.as_deref() != Some(name.as_str()));
        if let Some(handle) = args.get("handle") {
            self.set_handle(pane, handle)?;
            if args.get("name").is_none() {
                let s = self.0.0.lock().unwrap();
                let name = s.workspace.groups.iter().find(|group| group.focus == focus).and_then(|g| g.name.clone());
                return Ok(json!({"name": name}));
            }
        }
        let mut s = self.0.0.lock().unwrap();
        let index = s
            .workspace
            .groups
            .iter()
            .position(|group| group.focus == focus)
            .ok_or_else(|| error("not_found", "unknown pane"))?;
        self.rename_check(&s, index, saved.as_deref())?;
        let group = &mut s.workspace.groups[index];
        // The planted fault `api-no-clear` leaves the old name when the new one is empty or null.
        if saved.is_some() || !faults::planted("api-no-clear") {
            group.name.clone_from(&saved);
        }
        let saved = group.name.clone();
        s.workspace.revision += 1;
        self.0.1.window_signal.notify();
        self.0.1.workspace_signal.notify();
        if let Some(logs) = self.0.1.logs.get() {
            logs.names_changed();
        }
        Ok(json!({"name": saved}))
    }

    /// Owner `tab_place`: puts the tab that holds `tab_id` in the project or group `place`, or with null back in its
    /// folder's project. With `like` instead, where the tab of that pane is: what is opened from a tab belongs with it.
    fn tab_place(&self, args: &Value) -> Result<Value, CoreError> {
        let pane = string(args, "tab_id")?;
        let mut s = self.0.0.lock().unwrap();
        let of = |s: &State, pane: &str| {
            let found = s.workspace.groups.iter().position(|group| group.layout.contains(pane));
            found.ok_or_else(|| error("not_found", "unknown pane"))
        };
        let index = of(&s, pane)?;
        let place = match (args.get("place"), args.get("like")) {
            (Some(Value::Null), None) => None,
            (Some(Value::String(place)), None) if crate::session::valid_place(place) => Some(place.clone()),
            (None, Some(Value::String(like))) => s.workspace.groups[of(&s, like)?].place.clone(),
            _ => return Err(invalid("place must be a project's absolute path, a group's name after a colon, or null; or like a pane")),
        };
        if s.workspace.groups[index].place != place {
            s.workspace.groups[index].place.clone_from(&place);
            s.workspace.revision += 1;
            self.0.1.window_signal.notify();
            self.0.1.workspace_signal.notify();
        }
        Ok(json!({"place": place}))
    }

    /// Owner-only operations. The transport must authenticate before calling.
    /// Deliberately separate from the unprivileged v1/v2 dispatcher.
    pub fn owner_request(&self, op: &str, args: &Value) -> Result<Value, CoreError> {
        if faults::refused_after_update(op) {
            return Err(error("invalid_request", format!("{op} is refused (planted fault)")));
        }
        if let Some(result) = self.window_request(op, args) {
            return result;
        }
        let allowed: &[&str] = match op {
            "workspace_get" | "shell_defaults" | "look_state" | "finished_shells" => &[],
            "workspace_set" => &["revision", "groups", "active"],
            "workspace_wait" => &["after", "timeout_ms"],
            "status" => &["tab_ids"],
            "tab_rename" => &["tab_id", "name", "handle"],
            "tab_place" => &["tab_id", "place", "like"],
            "session_new" => &["name", "handle", "title", "cwd", "argv", "rows", "cols", "window"],
            "session_get" => &["name"],
            "session_list" => &["windows", "facts"],
            "session_value" => &["tab_id", "key", "value"],
            "session_handles" | "pane_commands_state" | "session_access_list" => &[],
            "pane_commands_confirm" => &["value", "forward_clipboard"],
            "session_access_end" => &["tab_id"],
            "session_detach_others" | "session_show" | "session_detach" => &["tab_id"],
            "window_changes" => &["after", "timeout_ms", "tab_id"],
            "snapshot" => &["tab_id", "known_generation", "known_images", "known_rows", "known_cols", "rows_format"],
            "history" => &["tab_id", "offset", "limit"],
            "rows" => &["tab_id", "from", "count"],
            "scroll" => &["tab_id", "delta"],
            "input" => &["tab_id", "data"],
            "run_again" => &["tab_id", "block_id"],
            "resize" => &["tab_id", "rows", "cols", "cell_width", "cell_height"],
            "reset" => &["tab_id", "clear"],
            "permission_get" | "terminal_cwd" | "terminal_info" | "close_info" => &["tab_id"],
            "notices" => &["after"],
            "block_events" => &["tab_id", "after", "limit"],
            "permission_set" => &["tab_id", "allow_agent"],
            "pane_classic" => &["tab_id", "classic"],
            "side_shell_open" => &["tab_id", "argv", "cwd", "rows", "cols"],
            "side_shell_close" | "side_shell_cwds" => &["tab_id"],
            "agent_tool_set" => &["tab_id", "name"],
            "restore_program_check" => &["tab_id"],
            "window_search" => &["tab_id", "query", "after", "backwards"],
            "clipboard_events" => &["tab_id", "write", "read"],
            "clipboard_reply" => &["tab_id", "request_id", "data"],
            "question_answer" => &["question_id", "option"],
            "agent_look" => &[],
            "history_runs" => &["tab_ids"],
            "history_forget" | "history_count" | "history_delete" => &["command"],
            "history_saved" => &["before"],
            "history_folders" => &["folders"],
            "run_start" => &["session", "new", "cwd", "argv", "env", "rows", "cols", "key"],
            "run_wait" => &["session", "run", "timeout_ms"],
            "run_output" => &["session", "run", "offset", "limit"],
            "profile_set" => &["profile"],
            _ => return Err(error("unknown_operation", "unknown operation")),
        };
        fields(args, allowed)?;
        // The planted fault `light-blocks-owner` refuses the owner's session commands on a Light server too.
        if self.light()
            && crate::faults::light_blocks_owner()
            && matches!(op, "session_new" | "session_get" | "session_list" | "tab_rename" | "input" | "run_start")
        {
            return Err(error("permission_denied", self.light_reason()));
        }
        match op {
            "profile_set" => return self.profile_set(args),
            "run_start" => return self.run_start(args),
            "run_wait" => return self.run_wait(args),
            "run_output" => return self.run_output(args),
            "session_new" => return self.session_new(args),
            "session_get" => return self.session_get(args),
            "session_list" => {
                let windows = match args.get("windows") {
                    None => false,
                    Some(value) => value.as_bool().ok_or_else(|| invalid("windows must be boolean"))?,
                };
                let facts = match args.get("facts") {
                    None => false,
                    Some(value) => value.as_bool().ok_or_else(|| invalid("facts must be boolean"))?,
                };
                let mut list = self.session_list(true);
                if facts {
                    list = self.session_list_facts(list);
                }
                return Ok(if windows { self.session_list_windows(list) } else { list });
            }
            "session_value" => return self.session_value(args),
            "session_handles" => return Ok(self.session_handles()),
            "session_detach_others" => return self.session_detach_others(args),
            "session_detach" => return self.session_detach(args),
            "pane_commands_state" => return Ok(self.pane_commands_state()),
            "pane_commands_confirm" => return self.pane_commands_confirm(args),
            "session_access_list" => return Ok(self.session_access_list()),
            "session_access_end" => return self.session_access_end(args),
            "session_show" => return self.session_show(args),
            _ => {}
        }
        if op == "history_runs" {
            return self.history_runs(args);
        }
        if op == "history_saved" {
            return self.history_saved(args);
        }
        if op == "history_folders" {
            return self.history_folders(args);
        }
        if op == "history_count" || op == "history_delete" {
            return self.history_change(string(args, "command")?, op == "history_delete");
        }
        if op == "history_forget" {
            let command = string(args, "command")?;
            if let Some(history) = self.0.1.history.get() {
                history.forget(command);
            }
            return Ok(json!({}));
        }
        if op == "question_answer" {
            return self.answer_question(args);
        }
        if op == "side_shell_open" {
            return self.side_shell_open(args);
        }
        if op == "side_shell_cwds" {
            // Where the pane's program is now (its foreground process, the agent) and where the side shell is (its
            // last reported folder, else its process's): the window offers Sync folder while they differ.
            let pane = string(args, "tab_id")?;
            let tab = self.tab(pane, true)?;
            let agent = tab.process.lock().unwrap().as_ref().and_then(Process::cwd);
            let side = self.side_of(pane).and_then(|side| {
                let reported = side.terminal.lock().unwrap().cwd();
                reported.or_else(|| side.process.lock().unwrap().as_ref().and_then(Process::cwd))
            });
            return Ok(json!({"agent": agent, "side": side}));
        }
        if op == "side_shell_close" {
            let pane = string(args, "tab_id")?;
            self.close_side(pane);
            self.0.1.window_signal.notify();
            return Ok(json!({"closed": true}));
        }
        if op == "agent_look" {
            return Ok(self.agent_look());
        }
        if op == "window_changes" {
            let after=number(args,"after",0,u64::MAX)?;
            // A window waits long on an idle pane: a change ends the wait at once, so only quiet panes wait it out.
            let timeout=optional_number(args,"timeout_ms",0,30_000,1000)?;
            // With a tab, the revision is that tab's generation and only its own changes end the wait. A tab that
            // is already gone answers "changed" at once, so the window's next fetch reports it.
            if args.get("tab_id").is_some() {
                let tab_id=string(args,"tab_id")?;
                let Ok(tab)=self.tab(tab_id,true) else {
                    return Ok(json!({"revision":after.wrapping_add(1),"changed":true}));
                };
                let (revision,changed,finished)=window_changes::wait_tab(&tab,after,Duration::from_millis(timeout));
                // `finished` is there only once the shell has finished, so the reply is as before until then.
                let mut reply=json!({"revision":revision,"changed":changed});
                if finished{reply["finished"]=json!(true);}
                return Ok(reply);
            }
            // Shutdown's notify wakes a wait that already sleeps, but not one that starts after it (a request read
            // just as the server stops): each sleep is short and the wait ends once the server stops, so the client
            // thread the server joins ends within one look rather than at the wait's deadline.
            let deadline=Instant::now()+Duration::from_millis(timeout);
            let revision=loop{
                let left=deadline.saturating_duration_since(Instant::now());
                let revision=self.0.1.window_signal.wait(after,left.min(Duration::from_millis(100)));
                if revision!=after || left.is_zero() || self.0.1.stopping(){break revision;}
            };
            return Ok(json!({"revision":revision,"changed":revision!=after}));
        }
        if op == "look_state" {
            return Ok(self.look_state());
        }
        if op == "notices" {
            return Ok(self.0.1.notices_after(optional_number(args, "after", 0, u64::MAX, 0)?));
        }
        if op == "finished_shells" {
            // Tabs whose window-started process has exited and been read to the end.
            let s = self.0.0.lock().unwrap();
            let ids: Vec<_> = s.tabs.iter().filter(|(_, tab)| tab.shell_finished()).map(|(id, _)| id.clone()).collect();
            return Ok(json!({"tab_ids": ids}));
        }
        if op == "shell_defaults" {
            let shell = crate::shell::users_shell();
            let cwd = std::env::current_dir().map_err(|e| error("io_error", e.to_string()))?;
            let home = platform::home_dir().and_then(|path| path.to_str().map(str::to_owned));
            return Ok(json!({"argv":[shell],"cwd":cwd,"home":home}));
        }
        if op == "workspace_get" {
            let mut s = self.0.0.lock().unwrap();
            if s.shutdown || self.0.1.stopping() {
                return Err(stopping_error());
            }
            Self::windows_tidy(&mut s);
            // A window that named its group sees its own tabs; every other caller sees them all, as before.
            if let Some(id) = Self::request_window(&s) {
                return Ok(self.window_view(&s, &id));
            }
            // A window whose group went away sees no tabs, not every tab.
            if let Some((_, view)) = Self::gone_view(&s) {
                return Ok(view);
            }
            return Ok(self.plain_workspace_view(&s));
        }
        if op == "status" {
            return self.status_request(args);
        }
        if op == "workspace_wait" {
            // The workspace once its revision differs from `after`, or as it is when the timeout ends: a window
            // follows tab switches made by other owners at once instead of polling for them.
            let after = number(args, "after", 0, u64::MAX)?;
            let timeout = optional_number(args, "timeout_ms", 0, 30000, 30000)?;
            let deadline = Instant::now() + Duration::from_millis(timeout);
            loop {
                let seen = self.0.1.workspace_signal.current();
                {
                    let mut s = self.0.0.lock().unwrap();
                    let left = deadline.saturating_duration_since(Instant::now());
                    // A stopping server has emptied its workspace: a window must not take that for its last tab
                    // closing (and close itself) when the server ends under it.
                    if s.shutdown || self.0.1.stopping() {
                        return Err(stopping_error());
                    }
                    Self::windows_tidy(&mut s);
                    // A window waits on its own group's revision, every other caller on the global one.
                    let window = Self::request_window(&s);
                    // A window whose group went away waits on, and gets, its empty view.
                    let gone = if window.is_none() { Self::gone_view(&s) } else { None };
                    let revision = match (&window, &gone) {
                        (Some(id), _) => s.windows.group(id).map_or(0, |g| g.revision),
                        (None, Some((revision, _))) => *revision,
                        (None, None) => s.workspace.revision,
                    };
                    if revision != after || left.is_zero() {
                        return Ok(match (&window, gone) {
                            (Some(id), _) => self.window_view(&s, id),
                            (None, Some((_, view))) => view,
                            (None, None) => self.plain_workspace_view(&s),
                        });
                    }
                }
                let left = deadline.saturating_duration_since(Instant::now());
                // Every change notifies the signal; the short sleep only bounds a change made some other way.
                self.0.1.workspace_signal.wait(seen, left.min(Duration::from_millis(500)));
            }
        }
        if op == "tab_rename" {
            return self.tab_rename(args);
        }
        if op == "tab_place" {
            return self.tab_place(args);
        }
        if op == "workspace_set" {
            let revision = number(args, "revision", 0, u64::MAX)?;
            let mut s = self.0.0.lock().unwrap();
            Self::windows_tidy(&mut s);
            // A window's own tabs, merged into the global order (window_groups.rs).
            if let Some(id) = Self::request_window(&s) {
                let reply = self.window_set(&mut s, &id, args)?;
                drop(s);
                self.apply_sizes();
                self.0.1.window_signal.notify();
                self.0.1.workspace_signal.notify();
                if let Some(logs) = self.0.1.logs.get() {
                    logs.names_changed();
                }
                return Ok(reply);
            }
            // A window whose group went away sets nothing: its tabs are not the whole workspace.
            if let Some((id, _)) = s.windows.gone_for(&sessions::request_client()) {
                return Err(error("not_found", format!("window {id} is gone")));
            }
            if revision != s.workspace.revision {
                return Err(error("conflict", "workspace revision changed"));
            }
            let mut workspace: Workspace = serde_json::from_value(json!({
                "revision": revision, "groups": args.get("groups"), "active": args.get("active")
            }))
            .map_err(|_| invalid("invalid workspace"))?;
            workspace.keep_places(&s.workspace.groups);
            if !workspace.valid(s.tabs.keys()) {
                return Err(invalid("invalid workspace layout, focus or active group"));
            }
            workspace.revision = revision
                .checked_add(1)
                .ok_or_else(|| error("resource_limit", "workspace revision exhausted"))?;
            s.workspace = workspace;
            self.workspace_chosen(&mut s);
            let reply = self.workspace_view(&s);
            drop(s);
            self.apply_sizes();
            self.0.1.window_signal.notify();
            self.0.1.workspace_signal.notify();
            if let Some(logs) = self.0.1.logs.get() {
                logs.names_changed();
            }
            return Ok(reply);
        }
        let tab_id = string(args, "tab_id")?;
        let tab = self.tab(tab_id, true)?;
        match op {
            "window_search" => {
                let query = string(args, "query")?;
                let after = match args.get("after") {
                    None | Some(Value::Null) => None,
                    Some(value) => {
                        fields(value, &["row", "col"])?;
                        Some((number(value, "row", 0, usize::MAX as u64)? as usize,
                            number(value, "col", 0, usize::MAX as u64)? as usize))
                    }
                };
                let backwards = match args.get("backwards") {
                    None => false,
                    Some(value) => value.as_bool().ok_or_else(|| invalid("backwards must be boolean"))?,
                };
                let mut terminal = tab.terminal.lock().unwrap();
                let lines = self.0.1.policy.terminal_lines(&terminal)?;
                terminal.window_search(&lines, query, after, backwards)
                    .map_err(|message| error("invalid_request", message))
            }
            "clipboard_events" => {
                let write = args.get("write").and_then(Value::as_bool).ok_or_else(|| invalid("write must be boolean"))?;
                let read = args.get("read").and_then(Value::as_bool).ok_or_else(|| invalid("read must be boolean"))?;
                let _guard = tab.lifecycle.lock().unwrap();
                let commands = tab.commands.lock().unwrap();
                let current = commands.current.as_deref();
                let client = sessions::request_client();
                tab.terminal.lock().unwrap().clipboard_events(current, write, read, &client,
                    &|text| self.0.1.policy.text(text, true).map_err(|_| "Clipboard masking unavailable".into()))
                    .map_err(|_| self.0.1.policy.ready().err()
                        .unwrap_or_else(|| error("masking_unavailable", "Clipboard masking unavailable")))
            }
            "clipboard_reply" => {
                // `id` belongs to the RPC envelope, not the clipboard request.
                let id = number(args, "request_id", 1, u64::MAX)?;
                let data = string(args, "data")?;
                // The lifecycle lock excludes run/close through enqueueing the response.
                let _guard = tab.lifecycle.lock().unwrap();
                let commands = tab.commands.lock().unwrap();
                let current = commands.current.as_deref().filter(|id| {
                    !tab.closed.load(Ordering::Acquire) && commands.all.get(*id)
                        .is_some_and(|c| !c.state.lock().unwrap().exited)
                });
                let response = tab.terminal.lock().unwrap().clipboard_reply(current, id, data,
                    &|text| self.0.1.policy.text(text, true).map_err(|_| "Clipboard masking unavailable".into()))
                    .map_err(|_| invalid("Invalid, expired or oversized clipboard reply"))?;
                let process = tab.process.lock().unwrap();
                process.as_ref().ok_or_else(|| error("not_found", "no active process"))?
                    .input(response).map_err(|_| error("resource_limit", "Clipboard response queue unavailable"))?;
                Ok(json!({}))
            }
            "pane_classic" => {
                // A window's Classic pane: its shell shows its own prompt whatever every pane's mode is. With
                // `classic` the pane's own mode is set; the reply says the mode it has and whether that is its own.
                match args.get("classic") {
                    None | Some(Value::Null) => {}
                    Some(Value::Bool(classic)) => crate::shell::set_pane_editor(tab_id, !classic),
                    Some(_) => return Err(invalid("classic must be a boolean")),
                }
                let (editor, own) = crate::shell::pane_editor(tab_id);
                Ok(json!({"classic": !editor, "own": own}))
            }
            "terminal_cwd" => {
                // Release the terminal guard before touching the PTY or /proc.
                let reported = { tab.terminal.lock().unwrap().cwd() };
                if let Some(cwd) = reported {
                    return Ok(json!({"cwd":cwd,"source":"osc7"}));
                }
                let cwd = tab.process.lock().unwrap().as_ref().and_then(Process::cwd);
                Ok(json!({"source":cwd.as_ref().map(|_| "proc"),"cwd":cwd}))
            }
            "snapshot" => {
                let known_generation = match args.get("known_generation") {
                    None => None,
                    Some(v) => Some(
                        v.as_u64()
                            .ok_or_else(|| invalid("invalid known_generation"))?,
                    ),
                };
                let mut known = std::collections::BTreeSet::new();
                if let Some(value) = args.get("known_images") {
                    let values = value
                        .as_array()
                        .filter(|a| a.len() <= 4096)
                        .ok_or_else(|| invalid("invalid known_images"))?;
                    for value in values {
                        known.insert(value.as_u64().ok_or_else(|| invalid("invalid image key"))?);
                    }
                }
                // Rows as one object per cell (the default), or in the compact form of `crate::rows`.
                let runs = match args.get("rows_format") {
                    None | Some(Value::Null) => false,
                    Some(Value::String(format)) if format == "runs" => true,
                    Some(_) => return Err(invalid("unknown rows_format")),
                };
                let mut terminal = tab.terminal.lock().unwrap();
                let generation = terminal.generation;
                if known_generation == Some(generation) {
                    return Ok(json!({"generation":generation,"unchanged":true}));
                }
                let whole = crate::faults::mask_whole_scrollback() || self.0.1.policy.spans_lines();
                // Owner live view only: show provisional text, hide recognized secrets. The copies are masked
                // after the lock is released, so the PTY feed runs while the masker works; nothing unmasked
                // leaves this function. Placements clone only Arc headers, never their RGBA buffers.
                let (text, screen) = terminal.display_window(whole, crate::faults::mask_screen_only());
                let mut block_anchors = terminal.card_metadata();
                drop(terminal);
                self.mask_cards(&tab, &mut block_anchors);
                let snapshot = screen.masked(&self.0.1.policy.display_text(text)?);
                let mut pixels = Vec::new();
                for image in &snapshot.images {
                    if known.insert(image.image_key) {
                        pixels.push(json!({"image_key":image.image_key,
                            "data":base64::engine::general_purpose::STANDARD.encode(image.rgba.as_slice())}));
                    }
                }
                // A window that names the rows it holds gets only the rows that differ.
                let known_rows = match args.get("known_rows") {
                    None => None,
                    Some(value) => {
                        let values = value
                            .as_array()
                            .filter(|a| a.len() <= 1000)
                            .ok_or_else(|| invalid("invalid known_rows"))?;
                        let mut hashes = Vec::with_capacity(values.len());
                        for value in values {
                            hashes.push(value.as_u64().ok_or_else(|| invalid("invalid row hash"))?);
                        }
                        Some(hashes)
                    }
                };
                let known_cols = match args.get("known_cols") { None => None, Some(v) => Some(v.as_u64().ok_or_else(|| invalid("invalid known_cols"))?) };
                // Deltas only for a window holding exactly these dimensions.
                let known = known_rows.filter(|known| known.len() == snapshot.rows && known_cols == Some(snapshot.cols as u64));
                if runs {
                    let cols = snapshot.cols;
                    let mut header = snapshot;
                    let cells = std::mem::take(&mut header.cells);
                    let sent = cells.chunks(cols).enumerate()
                        .filter(|(row, cells)| known.as_ref().is_none_or(|known| crate::row_hash(cells) != known[*row]));
                    let (styles, mut rows) = crate::rows::encode(sent);
                    // The planted fault `style-off-by-one`: each run names the next style in the list.
                    if crate::faults::planted("style-off-by-one") {
                        let count = styles.as_array().map_or(1, Vec::len).max(1) as u64;
                        for run in rows.as_array_mut().into_iter().flatten().filter_map(|row| row.get_mut(2)?.as_array_mut()).flatten() {
                            if let Some(style) = run.get_mut(1) {
                                *style = json!((style.as_u64().unwrap_or(0) + 1) % count);
                            }
                        }
                    }
                    return Ok(json!({"generation":generation,"unchanged":false,"delta":known.is_some(),
                        "snapshot":header,"styles":styles,"rows":rows,"pixels":pixels,"block_anchors":block_anchors}));
                }
                if let Some(known) = known {
                    let cols = snapshot.cols;
                    let changed: Vec<Value> = snapshot
                        .cells
                        .chunks(cols)
                        .enumerate()
                        .filter(|(row, cells)| crate::row_hash(cells) != known[*row])
                        .map(|(row, cells)| json!([row, cells]))
                        .collect();
                    let mut header = snapshot;
                    header.cells = Vec::new();
                    return Ok(json!({"generation":generation,"unchanged":false,"delta":true,
                        "snapshot":header,"changed_rows":changed,"pixels":pixels,"block_anchors":block_anchors}));
                }
                Ok(
                    json!({"generation":generation,"unchanged":false,"snapshot":snapshot,"pixels":pixels,
                        "block_anchors":block_anchors}),
                )
            }
            "rows" => {
                // Copy mode's rows by line number, masked as a snapshot is; the terminal's shared view stays.
                let from = number(args, "from", 0, u64::MAX)?;
                let count = number(args, "count", 1, ROWS_MOST)? as usize;
                let whole = crate::faults::mask_whole_scrollback() || self.0.1.policy.spans_lines();
                let (text, rows) = tab.terminal.lock().unwrap().rows_window(from, count, whole);
                Ok(rows.masked(&self.0.1.policy.display_text(text)?, crate::faults::rows_unmasked()))
            }
            "history" => {
                let offset = if args.get("offset").is_some() {
                    number(args, "offset", 0, usize::MAX as u64)? as usize
                } else {
                    0
                };
                // Up to 4096 lines a page: each request masks the whole history, so a long read takes few pages.
                let limit = if args.get("limit").is_some() {
                    number(args, "limit", 1, 4096)? as usize
                } else {
                    64
                };
                let terminal = tab.terminal.lock().unwrap();
                let total = terminal.history_size();
                let lines: Vec<_> = self.0.1.policy.terminal_lines(&terminal)?
                    .into_iter().take(total).skip(offset).take(limit)
                    .map(|line| line.trim_end_matches(' ').to_owned()).collect();
                if offset > total {
                    return Err(invalid("offset exceeds history"));
                }
                Ok(
                    json!({"total":total,"offset":offset,"next_offset":offset+lines.len(),"lines":lines}),
                )
            }
            "reset" => {
                let clear = match args.get("clear") {
                    None => false,
                    Some(Value::Bool(clear)) => *clear,
                    _ => return Err(invalid("clear must be true or false")),
                };
                tab.terminal.lock().unwrap().reset(clear);
                tab.notify_window();
                Ok(json!({}))
            }
            "scroll" => {
                let delta = args
                    .get("delta")
                    .and_then(Value::as_i64)
                    .and_then(|n| i32::try_from(n).ok())
                    .ok_or_else(|| invalid("invalid scroll delta"))?;
                let offset = tab.terminal.lock().unwrap().scroll(delta);
                // The view moved: windows waiting on change notices fetch it, as after Engine::scroll and reset.
                tab.notify_window();
                Ok(json!({"display_offset":offset}))
            }
            "input" => {
                let data = string(args, "data")?;
                if data.len() > 65536usize.div_ceil(3) * 4 {
                    return Err(error("resource_limit", "input exceeds 64 KiB"));
                }
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .map_err(|_| invalid("invalid input base64"))?;
                if bytes.len() > 65536 {
                    return Err(error("resource_limit", "input exceeds 64 KiB"));
                }
                self.refuse_masked_command(&tab, &bytes)?;
                self.client_typed(tab_id)?;
                self.input(tab_id, &bytes)?;
                Ok(json!({}))
            }
            "run_again" => self.run_again(&tab, string(args, "block_id")?),
            "resize" => {
                // The window's cell size in logical pixels, when it sends one: images sized in pixels or percent
                // (iTerm2) are laid out in cells with it.
                let cell = |key: &str| -> Result<Option<f64>, CoreError> {
                    match args.get(key) {
                        None | Some(Value::Null) => Ok(None),
                        Some(value) => value.as_f64().filter(|v| (1.0..=1000.0).contains(v)).map(Some)
                            .ok_or_else(|| invalid(format!("invalid {key}"))),
                    }
                };
                let cell = cell("cell_width")?.zip(cell("cell_height")?);
                let (rows, cols) = self.client_resize(
                    tab_id,
                    number(args, "rows", 1, 1000)? as usize,
                    number(args, "cols", 1, 1000)? as usize,
                )?;
                if let Some((width, height)) = cell {
                    let tab = self.tab(tab_id, true)?;
                    tab.terminal.lock().unwrap().set_cell_size(width as f32, height as f32);
                }
                Ok(json!({"rows": rows, "cols": cols}))
            }
            "block_events" => {
                let limit = if args.get("limit").is_some() { number(args, "limit", 1, 64)? as usize } else { 64 };
                let after = match args.get("after") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(id)) => Some(id.as_str()),
                    _ => return Err(invalid("after must be string or null")),
                };
                let blocks = tab.terminal.lock().unwrap().block_events();
                let start = match after {
                    Some(id) => blocks.iter().position(|b| b.block_id == id).map(|i| i + 1)
                        .ok_or_else(|| error("not_found", "block cursor no longer retained"))?,
                    None => 0,
                };
                let page: Vec<_> = blocks.iter().skip(start).take(limit).collect();
                let next = page.last().map(|b| b.block_id.as_str()).or(after);
                Ok(json!({"blocks":page,"has_more":blocks.len().saturating_sub(start)>page.len(),"next_after":next}))
            }
            "terminal_info" => {
                let (cwd, exe, program) = {
                    let guard = tab.process.lock().unwrap();
                    let process = guard.as_ref().ok_or_else(|| error("not_found", "terminal has no process"))?;
                    (process.current_cwd().map_err(|e| error("io_error", e.to_string()))?,
                     process.current_exe().map_err(|e| error("io_error", e.to_string()))?, process.foreground_program().ok())
                };
                let cwd = cwd.to_str().ok_or_else(|| invalid("terminal directory is not UTF-8"))?;
                let exe = exe.to_str().ok_or_else(|| invalid("terminal executable is not UTF-8"))?;
                let agent_tool = tab.agent_tool.lock().unwrap().clone();
                // Where the user put its tab, for a window that lists the projects of others.
                let place = {
                    let id = string(args, "tab_id")?;
                    let s = self.0.0.lock().unwrap();
                    s.workspace.groups.iter().find(|group| group.layout.contains(id)).and_then(|group| group.place.clone())
                };
                let terminal = tab.terminal.lock().unwrap();
                let title = terminal.title().map(|title| self.0.1.policy.label(&title));
                // A typed command still running (its block open), even while the shell itself is the foreground
                // program between the command's own children (a `while` loop between its `sleep`s).
                let command_running = terminal.command_running();
                Ok(json!({"cwd":cwd,"exe":exe,"program":program.map(|name|self.0.1.policy.label(&name)),"title":title,"rows":terminal.size.0,"cols":terminal.size.1,"agent_tool":agent_tool,"command_running":command_running,"place":place}))
            }
            "close_info" => {
                // What a close of this terminal would end, for the window's question: every process in its
                // session besides the shell, named and with its arguments masked like the screen.
                let members = {
                    let guard = tab.process.lock().unwrap();
                    let process = guard.as_ref().ok_or_else(|| error("not_found", "terminal has no process"))?;
                    process.session_members().map_err(|e| error("io_error", e.to_string()))?
                };
                let members: Vec<Value> = members
                    .iter()
                    .map(|m| {
                        let argv: Vec<String> = m.argv.iter().map(|arg| self.0.1.policy.label(arg)).collect();
                        json!({"pid":m.pid,"name":self.0.1.policy.label(&m.name),"argv":argv,"state":m.state.to_string(),
                            "foreground":m.foreground,"seconds":m.seconds})
                    })
                    .collect();
                // A command running in the pane's side shell is ended by the close too, so the question names it.
                let mut members = members;
                if let Some(side) = self.side_of(tab_id) {
                    let side_members = side.process.lock().unwrap().as_ref().map(|p| p.session_members());
                    for m in side_members.and_then(Result::ok).unwrap_or_default() {
                        let argv: Vec<String> = m.argv.iter().map(|arg| self.0.1.policy.label(arg)).collect();
                        members.push(json!({"pid":m.pid,"name":self.0.1.policy.label(&m.name),"argv":argv,
                            "state":m.state.to_string(),"foreground":m.foreground,"seconds":m.seconds,"side":true}));
                    }
                }
                let title = tab.terminal.lock().unwrap().title().map(|title| self.0.1.policy.label(&title));
                Ok(json!({"members":members,"title":title}))
            }
            "permission_get" => Ok(json!({"allow_agent":tab.allowed.load(Ordering::Acquire)})),
            "restore_program_check" => restore_support::program_check(tab_id),
            "agent_tool_set" => {
                let name = string(args, "name")?;
                if name.trim().is_empty() || name.len() > 256 || name.chars().any(char::is_control) {
                    return Err(invalid("name must be 1-256 bytes without control characters"));
                }
                *tab.agent_tool.lock().unwrap() = Some(name.to_owned());
                tab.tool_armed.store(true, Ordering::Release);
                self.0.1.window_signal.notify();
                Ok(json!({}))
            }
            "permission_set" => {
                let allowed = args
                    .get("allow_agent")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| invalid("allow_agent must be boolean"))?;
                self.set_agent_permission(tab_id, allowed)?;
                Ok(json!({"allow_agent":allowed}))
            }
            _ => unreachable!(),
        }
    }

    /// One look for a window's status tick (`status`): the server's `look_state` and `agent_look`, the workspace's
    /// revision as the caller's `workspace_get` gives it (a window's own group has its own), and for
    /// each pane asked for its `terminal_info`, `input_state` and agent access, so the tick is one request however
    /// many panes the window has. A pane that is gone, or whose terminal cannot say, answers its error instead.
    fn status_request(&self, args: &Value) -> Result<Value, CoreError> {
        let ids = args
            .get("tab_ids")
            .and_then(Value::as_array)
            .filter(|ids| ids.len() <= 1024)
            .ok_or_else(|| invalid("tab_ids must be an array of at most 1024 tab ids"))?;
        let mut panes = serde_json::Map::new();
        for id in ids {
            let id = id.as_str().ok_or_else(|| invalid("tab_ids must be strings"))?;
            if panes.contains_key(id) {
                continue;
            }
            let Ok(tab) = self.tab(id, true) else {
                panes.insert(id.to_owned(), json!({"error": {"code": "not_found", "message": "unknown tab"}}));
                continue;
            };
            let info = match self.owner_request("terminal_info", &json!({"tab_id": id})) {
                Ok(info) => info,
                Err(e) => json!({"error": {"code": e.code, "message": e.message}}),
            };
            panes.insert(id.to_owned(), json!({
                "info": info,
                "input": tab.observe_input(),
                "allow_agent": tab.allowed.load(Ordering::Acquire),
            }));
        }
        let revision = Self::request_revision(&self.0.0.lock().unwrap());
        Ok(json!({"look": self.look_state(), "agent_look": self.agent_look(), "workspace_revision": revision,
            "panes": panes}))
    }

    /// Opens a terminal of `rows` by `cols` in a tab of its own, within `max_terminals`. Its history keeps
    /// `scrollback_lines` lines as the setting is now.
    fn add_tab(&self, s: &mut State, rows: usize, cols: usize, allow: bool) -> Result<String, CoreError> {
        if s.shutdown {
            return Err(error("resource_limit", "tab limit or engine shut down"));
        }
        let limit = Self::terminal_limit(s);
        if s.tabs.len() >= limit {
            return Err(Self::terminal_limit_error(limit));
        }
        s.next_tab += 1;
        let id = format!("t{}", s.next_tab);
        let history = Self::history_lines(s);
        let extended_keys = Self::extended_keys(s);
        s.tabs.insert(
            id.clone(),
            Arc::new(Tab::new(rows, cols, allow, id.clone(), self.0.1.clone(), self.0.3.clone(), history, extended_keys)),
        );
        s.workspace.add(id.clone());
        Self::place_new_tab(s, &id);
        Ok(id)
    }

    /// Starts `launch.argv` as the tab's new command (the v1 `run`, and each run of a runner session): the tab's
    /// previous program is stopped first, and a tab whose command still runs is refused (`busy`).
    fn start_command(&self, tab: &Arc<Tab>, tab_id: &str, lease: (u64, u64), trusted: bool, launch: Launch)
        -> Result<String, CoreError>
    {
        let argv = launch.argv;
        let cwd = launch.cwd;
        let _authority = self.0.1.authority.lock().unwrap();
        let _guard = tab.lifecycle.lock().unwrap();
        self.check_lease(tab, lease, trusted)?;
        if tab.closed.load(Ordering::Acquire) {
            return Err(error("not_found", "tab closed"));
        }
        {
            let commands = tab.commands.lock().unwrap();
            if let Some(c) = commands
                .current
                .as_ref()
                .and_then(|id| commands.all.get(id))
                && !c.state.lock().unwrap().done()
            {
                return Err(error("busy", "tab already running"));
            }
            if commands.all.len() >= 1024 {
                return Err(error("resource_limit", "command history limit reached"));
            }
        }
        let previous = tab.process.lock().unwrap().take();
        if let Some(p) = previous {
            p.stop();
        }
        let id = {
            let mut s = self.0.0.lock().unwrap();
            s.next_command += 1;
            format!("c{}", s.next_command)
        };
        let command = Arc::new(Command::new(id.clone(), tab_id.into(), tab, launch.owner, launch.shell)?);
        let size = tab.terminal.lock().unwrap().size;
        // The owner's shell gets Boltty's prompt marks; an agent's argv runs as given.
        let (argv, mut env) = trusted.then(|| crate::shell::integrate(&argv, tab_id)).flatten()
            .unwrap_or((argv, Vec::new()));
        env.extend(launch.env);
        env.extend(restore_support::conversation_for(tab_id));
        // The first program of a new terminal gets a token of its own; what the last one's programs said is over.
        let reports = crate::program_resume::Reports::new(platform::user_id());
        env.extend(reports.variable());
        *tab.reports.lock().unwrap() = reports;
        if let Some(appearance) = launch.appearance {
            env.push(("BOLTTY_APPEARANCE".to_owned(), appearance.to_owned()));
        }
        // The logo runs first and then becomes the shell (`+logo --then`), so the shell keeps its integration
        // and the logo is ordinary output above its first prompt. The command keeps the shell's name.
        let program_argv = argv.clone();
        let argv = match crate::shell::logo_program() {
            Some(logo) if launch.logo_first && trusted => [logo.to_string_lossy().into_owned(), "+logo".into(), "--then".into()]
                .into_iter()
                .chain(argv)
                .collect(),
            _ => argv,
        };
        let process =
            platform::spawn(&argv, cwd, size.0, size.1, &env, command.clone(), tab.clone())
                .map_err(|e| error("spawn_failed", e.to_string()))?;
        *tab.process.lock().unwrap() = Some(process);
        let mut commands = tab.commands.lock().unwrap();
        commands.driver = None;
        commands.current = Some(id.clone());
        commands.all.insert(id.clone(), command.clone());
        drop(commands);
        // Settings that changed while it started did not find it in its pane.
        command.limit_shell();
        *tab.last_output.lock().unwrap()=Instant::now();
        *tab.last_input.lock().unwrap()=None;
        self.0.1.readiness.activity(tab_id);
        let program=Path::new(&program_argv[0]).file_name().and_then(|name|name.to_str()).unwrap_or("command");
        // "by" lets the window credit an agent's command to the agent, not the pane.
        let by = if trusted { "owner" } else { "agent" };
        if !tab.side.load(Ordering::Acquire) {
            self.0.1.record_recent("command_run",tab_id,json!({"program":self.0.1.policy.owner_label(program),"by":by}));
        }
        Ok(id)
    }

    pub fn request(&self, op: &str, args: &Value, trusted: bool) -> Result<Value, CoreError> {
        self.check_agent_mode(trusted)?;
        if let Some(action) = op.strip_prefix("v4.") {
            return self.agent_request(action, args, trusted);
        }
        if let Some(action) = op.strip_prefix("v2.") {
            return self.palette_action(action, args, trusted);
        }
        let allowed: &[&str] = match op {
            "open_tab" => &["rows", "cols", "allow_agent"],
            "list_tabs" => &[],
            "run" => &["tab_id", "argv", "cwd", "logo_first", "appearance"],
            "wait" => &["tab_id", "command_id", "timeout_ms"],
            "get_exit_code" => &["tab_id", "command_id"],
            "get_output" => &["tab_id", "command_id", "offset", "limit", "encoding"],
            "list_blocks" => &["tab_id", "command_id", "after", "limit"],
            "close_tab" => &["tab_id"],
            "session_list" => &[],
            _ => return Err(error("unknown_operation", "unknown operation")),
        };
        fields(args, allowed)?;
        if op == "session_list" {
            return Ok(self.session_list(trusted));
        }
        if op == "open_tab" {
            let rows = if args.get("rows").is_some() {
                number(args, "rows", 1, 1000)? as usize
            } else {
                24
            };
            let cols = if args.get("cols").is_some() {
                number(args, "cols", 1, 1000)? as usize
            } else {
                80
            };
            dimensions(rows, cols)?;
            let allow = match args.get("allow_agent") {
                None => false,
                Some(Value::Bool(b)) => *b,
                _ => return Err(invalid("allow_agent must be boolean")),
            };
            let mut s = self.0.0.lock().unwrap();
            self.check_agent_mode(trusted)?;
            if !trusted && self.0.1.latched.load(Ordering::Acquire) {
                return Err(error("permission_denied", "agent creation is revoked"));
            }
            let id = self.add_tab(&mut s, rows, cols, allow)?;
            self.0.1.workspace_signal.notify();
            return Ok(json!({"tab_id": id, "allow_agent": allow}));
        }
        if op == "list_tabs" {
            let s = self.0.0.lock().unwrap();
            let tabs: Vec<_> = s.tabs.iter().filter(|(_,t)| trusted || t.allowed.load(Ordering::Acquire)).map(|(id,t)| json!({"tab_id": id, "allow_agent": t.allowed.load(Ordering::Acquire), "command_id": t.commands.lock().unwrap().current})).collect();
            return Ok(json!({"tabs": tabs}));
        }
        let tab_id = string(args, "tab_id")?;
        let tab = self.tab(tab_id, trusted)?;
        let lease = self.lease(&tab);
        match op {
            "run" => {
                let values = args
                    .get("argv")
                    .and_then(Value::as_array)
                    .filter(|v| !v.is_empty())
                    .ok_or_else(|| invalid("argv must be a nonempty string array"))?;
                let argv: Vec<String> = values
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .filter(|s| !s.contains('\0'))
                            .map(str::to_owned)
                            .ok_or_else(|| invalid("argv must contain NUL-free strings"))
                    })
                    .collect::<Result<_, _>>()?;
                if argv[0].is_empty()
                    || argv.iter().map(|s| s.len() + 1).sum::<usize>() > 1024 * 1024
                {
                    return Err(invalid("invalid argv size"));
                }
                // A first-start tab draws Boltty's logo before its shell, and every pane can be told whether the
                // window is dark or light (BOLTTY_APPEARANCE), which the logo's moving front follows.
                let logo_first = match args.get("logo_first") {
                    None => false,
                    Some(value) => value.as_bool().ok_or_else(|| invalid("logo_first must be boolean"))?,
                };
                let appearance = match args.get("appearance") {
                    None => None,
                    Some(value) => Some(
                        value
                            .as_str()
                            .filter(|v| matches!(*v, "dark" | "light"))
                            .ok_or_else(|| invalid("appearance must be \"dark\" or \"light\""))?,
                    ),
                };
                let cwd = string(args, "cwd")?;
                let cwd = Path::new(cwd);
                if !cwd.is_absolute()
                    || !cwd.is_dir()
                    || cwd.as_os_str().as_encoded_bytes().contains(&0)
                {
                    return Err(invalid("cwd must be an existing absolute directory"));
                }
                let shell = trusted && argv == [crate::shell::users_shell()];
                let id = self.start_command(&tab, tab_id, lease, trusted, Launch {
                    argv, cwd, logo_first, appearance, env: Vec::new(), owner: trusted, shell,
                })?;
                Ok(json!({"command_id": id, "state": "running"}))
            }
            "wait" | "get_exit_code" => {
                let command = tab.command(string(args, "command_id")?)?;
                let mut s = command.state.lock().unwrap();
                if op == "wait" {
                    let deadline = Instant::now()
                        + Duration::from_millis(number(args, "timeout_ms", 0, 30000)?);
                    while !s.done() {
                        self.check_lease(&tab, lease, trusted)?;
                        let now = Instant::now();
                        if now >= deadline || self.0.1.stopping() {
                            break;
                        }
                        let (next, _) = command
                            .changed
                            .wait_timeout(s, (deadline - now).min(Duration::from_millis(100)))
                            .unwrap();
                        s = next;
                    }
                }
                if let Some(failure) = &s.failure {
                    return Err(error("internal", failure.clone()));
                }
                self.check_lease(&tab, lease, trusted)?;
                Ok(s.status())
            }
            "get_output" => {
                let offset = number(args, "offset", 0, u64::MAX)?;
                let limit = number(args, "limit", 1, 65536)? as usize;
                let encoding = string(args, "encoding")?;
                if !["utf8", "base64"].contains(&encoding) {
                    return Err(invalid("invalid output encoding"));
                }
                let command = tab.command(string(args, "command_id")?)?;
                if let Some(failure) = &command.state.lock().unwrap().failure {
                    return Err(error("internal", failure.clone()));
                }
                let s = if trusted { command.state.lock().unwrap() } else { command.masked()? };
                let (output, output_start) = if trusted {
                    (&s.output, s.total - s.output.len() as u64)
                } else {
                    (&s.safe, s.safe_total - s.safe.len() as u64)
                };
                // Preserve v1 raw coordinates and retention metadata. An unsafe
                // pending suffix yields no bytes, not a different offset space.
                let total = s.total;
                let start = (s.total - s.output.len() as u64).max(output_start);
                if offset < total {
                    command.still_kept(&s)?;
                }
                let gone = s.output.is_empty() && crate::faults::planted("gone-output-reads-empty");
                if offset < start && !gone {
                    return Err(error(
                        "output_evicted",
                        format!("earliest available offset: {start}"),
                    ));
                }
                if offset > total {
                    return Err(invalid("offset exceeds total bytes"));
                }
                let bytes: Vec<u8> = output
                    .iter()
                    .skip(offset.saturating_sub(output_start) as usize)
                    .take(limit)
                    .copied()
                    .collect();
                let next = offset + bytes.len() as u64;
                let data = if encoding == "base64" {
                    base64::engine::general_purpose::STANDARD.encode(&bytes)
                } else {
                    String::from_utf8_lossy(&bytes).into_owned()
                };
                self.check_lease(&tab, lease, trusted)?;
                Ok(
                    json!({"encoding": encoding, "data": data, "next_offset": next, "retained_start": start, "total_bytes": total, "truncated": start != 0, "eof": s.done() && next == total}),
                )
            }
            "list_blocks" => {
                let limit = number(args, "limit", 1, 64)? as usize;
                let command = match args.get("command_id") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(id)) => {
                        tab.command(id)?;
                        Some(id.as_str())
                    }
                    _ => return Err(invalid("command_id must be string or null")),
                };
                let after = match args.get("after") {
                    None | Some(Value::Null) => None,
                    Some(Value::String(id)) => Some(id.as_str()),
                    _ => return Err(invalid("after must be string or null")),
                };
                let (mut blocks, evicted) = tab.terminal.lock().unwrap().blocks();
                for block in &mut blocks {
                    self.mask_block(&tab, block)?;
                }
                let start = if let Some(id) = after {
                    match blocks.iter().position(|b| b.block_id == id) {
                        Some(i) => i + 1,
                        None => return Err(error("not_found", "block cursor no longer retained")),
                    }
                } else {
                    0
                };
                let matching: Vec<_> = blocks
                    .into_iter()
                    .skip(start)
                    .filter(|b| command.is_none_or(|id| b.command_id == id))
                    .collect();
                let mut page = Vec::new();
                let mut budget = 256 * 1024;
                for mut b in matching.iter().take(limit).cloned() {
                    if budget == 0 {
                        break;
                    }
                    if b.output.len() > budget {
                        let mut end = budget;
                        while !b.output.is_char_boundary(end) {
                            end -= 1;
                        }
                        b.output.truncate(end);
                        b.truncated = true;
                    }
                    budget -= b.output.len();
                    page.push(b);
                }
                let next = page
                    .last()
                    .map(|b| b.block_id.clone())
                    .or_else(|| after.map(str::to_owned));
                self.check_lease(&tab, lease, trusted)?;
                Ok(
                    json!({"has_more": matching.len() > page.len(), "blocks": page, "next_after": next, "evicted": evicted}),
                )
            }
            "close_tab" => {
                let _authority = self.0.1.authority.lock().unwrap();
                self.check_lease(&tab, lease, trusted)?;
                tab.close();
                crate::shell::forget(tab_id);
                self.close_side(tab_id);
                let mut s = self.0.0.lock().unwrap();
                if s.tabs.remove(tab_id).is_some() {
                    Self::forget_pane(&mut s, tab_id);
                    s.workspace.remove(tab_id);
                    self.0.1.workspace_signal.notify();
                }
                Ok(json!({"closed": true}))
            }
            _ => unreachable!(),
        }
    }
}

/// The id of a pane's side shell.
pub(crate) fn side_id(pane: &str) -> String {
    format!("{pane}~side")
}
