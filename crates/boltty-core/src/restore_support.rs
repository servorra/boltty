//! What restore after a restart (boltty-state's `restore`) reads from a pane and writes into one.
//!
//! A pane's saved output is plain text: its history and normal screen as logical lines (wrapped rows joined), masked
//! by the policy that masks every read before any of it leaves this module, never a full-screen program's screen.
//! Restored text goes back into a new pane as dimmed text with every control character removed, so a saved file can
//! only ever put text on the screen.
//!
//! Each pane also has a restore id, which the restore keeps in its state file and gives the pane that comes back in its
//! place, so what belongs to a pane on disk (its saved AI conversation, `ai_store`) finds it again after a restart.

use std::{
    collections::HashMap,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use super::{CoreError, Engine, Value, ai_help::ai_store, error};

/// What the restore keeps of a pane besides its output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PaneFacts {
    /// The folder the shell reported, else that of its foreground process.
    pub cwd: Option<String>,
    pub rows: usize,
    pub cols: usize,
    /// The command running in the pane, masked: the running block's command line as the shell integration reported
    /// it, else the foreground program's arguments; None while the shell waits at its prompt.
    pub command: Option<String>,
    /// That command as it is, for telling which program it starts: it may hold a secret, so it stays in memory. It is
    /// there also while `command` is not, because the stored secrets are not known yet.
    pub line: Option<String>,
    /// The names of the program that has the terminal, when `command` came from it rather than from the shell
    /// integration (a script run by an interpreter is also named by its own file).
    pub programs: Vec<String>,
    /// The pid and start time of the program that has the terminal, also when a prompt mark says the shell waits: any
    /// text a program shows can hold such a mark.
    pub process: Option<(u32, u64)>,
    /// The agent tool the pane was opened for (an owner named it), if any; it stays after the agent has quit.
    pub agent: Option<String>,
    /// The pane runs its agent over the Agent Client Protocol (drawn as Blocks).
    pub acp: bool,
}

/// The line that runs in a pane, for the user to keep: unmasked, so it never leaves the server but to the owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunningLine {
    /// As the shell reported it.
    Typed(String),
    /// The running program's arguments, all of them, where no shell reported the line.
    Arguments(Vec<String>),
}

/// Answers `restore_program_check` for a pane: the restore's, which knows the settings.
type ProgramCheck = Box<dyn Fn(&str) -> Result<Value, CoreError> + Send + Sync>;
static PROGRAM_CHECK: OnceLock<ProgramCheck> = OnceLock::new();

/// Sets what answers `restore_program_check` (one server per process).
pub fn on_program_check(answer: ProgramCheck) {
    let _ = PROGRAM_CHECK.set(answer);
}

/// `restore_program_check`: whether the command running in pane `tab_id` can go on `restore_programs`, as
/// `{command, reason}`.
pub(super) fn program_check(tab_id: &str) -> Result<Value, CoreError> {
    let answer = PROGRAM_CHECK.get().ok_or_else(|| error("unavailable", "this server restores nothing"))?;
    answer(tab_id)
}

/// Why tabs and output are not saved for a restart, as the window's notice says it (one server per process).
static SAVING_PROBLEM: Mutex<Option<String>> = Mutex::new(None);
/// Why the tabs saved by an earlier run have not come back, while they wait.
static TABS_HELD: Mutex<Option<String>> = Mutex::new(None);

/// Removes every control character (C0, DEL, C1) but the line breaks, and the bidirectional controls: what is left
/// can only be text.
pub fn plain_text(text: &str) -> String {
    text.chars()
        .filter(|c| {
            *c == '\n'
                || !(c.is_control()
                    || matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' | '\u{061c}'))
        })
        .collect()
}

/// Rows and their wrap flags joined into logical lines, trailing blanks of each line removed.
fn logical_lines(rows: &[String], wraps: &[bool]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for (index, row) in rows.iter().enumerate() {
        let wrapped = wraps.get(index).copied().unwrap_or(false);
        if wrapped {
            current.push_str(row);
        } else {
            current.push_str(row.trim_end_matches(' '));
            lines.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        lines.push(current.trim_end_matches(' ').to_owned());
    }
    lines
}

/// The last `max_lines` of `lines`, then fewer until they fit `max_bytes` with their line breaks.
fn keep_last(mut lines: Vec<String>, max_lines: usize, max_bytes: usize) -> Vec<String> {
    if lines.len() > max_lines {
        lines.drain(..lines.len() - max_lines);
    }
    let mut size: usize = lines.iter().map(|line| line.len() + 1).sum();
    let mut drop = 0;
    while size > max_bytes && drop < lines.len() {
        size -= lines[drop].len() + 1;
        drop += 1;
    }
    lines.drain(..drop);
    lines
}

/// What runs once when the server stops, before its panes end: the restore's last save.
type BeforeStop = Box<dyn Fn(&Engine) + Send + Sync>;
static BEFORE_STOP: OnceLock<BeforeStop> = OnceLock::new();
static STOPPED: AtomicBool = AtomicBool::new(false);

/// Sets what runs once when this process's server stops, before its panes end (one server per process).
pub fn on_stop(hook: BeforeStop) {
    let _ = BEFORE_STOP.set(hook);
}

/// Runs the hook `on_stop` set, the first time only.
pub(super) fn before_stop(engine: &Engine) {
    if !STOPPED.swap(true, Ordering::AcqRel)
        && let Some(hook) = BEFORE_STOP.get()
    {
        hook(engine);
    }
}

/// What holds the id of the conversation a restored pane had open, in the environment of that pane's shell only.
pub const CONVERSATION_VARIABLE: &str = "BOLTTY_CONVERSATION";
/// The conversations given to panes whose shell has not started yet, by pane id (one server per process).
static CONVERSATIONS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// The variable for the program pane `tab_id` starts now, when a conversation was given to it: once, so what the pane
/// starts later does not have it.
pub(super) fn conversation_for(tab_id: &str) -> Option<(String, String)> {
    let id = CONVERSATIONS.lock().unwrap().as_mut()?.remove(tab_id)?;
    Some((CONVERSATION_VARIABLE.to_owned(), id))
}

/// Each open pane's restore id, by its pane id (one server per process).
static RESTORE_IDS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// The restore ids of the panes open now.
pub(crate) fn bound_restore_ids() -> std::collections::HashSet<String> {
    RESTORE_IDS.lock().unwrap().as_ref().map(|ids| ids.values().cloned().collect()).unwrap_or_default()
}

impl Engine {
    /// Pane `tab_id`'s restore id: the one the restore gave it, else a new one made now. None when there is no such
    /// pane.
    pub fn pane_restore_id(&self, tab_id: &str) -> Option<String> {
        let mut ids = RESTORE_IDS.lock().unwrap();
        let ids = ids.get_or_insert_with(HashMap::new);
        if let Some(id) = ids.get(tab_id) {
            return Some(id.clone());
        }
        self.tab(tab_id, true).ok()?;
        let id = ai_store::new_id();
        ids.insert(tab_id.to_owned(), id.clone());
        Some(id)
    }

    /// Gives pane `tab_id` the restore id `id` its pane had before a restart; false for an id this build never makes
    /// (32 lowercase hex digits) or a pane that does not exist.
    pub fn set_pane_restore_id(&self, tab_id: &str, id: &str) -> bool {
        if !ai_store::valid_id(id) || self.tab(tab_id, true).is_err() {
            return false;
        }
        RESTORE_IDS.lock().unwrap().get_or_insert_with(HashMap::new).insert(tab_id.to_owned(), id.to_owned());
        true
    }

    /// Pane `tab_id` was closed by the user (not ended by an update or the server stopping): what it kept on disk
    /// cannot come back, so its saved AI conversation goes.
    pub fn pane_closed(&self, tab_id: &str) {
        let id = RESTORE_IDS.lock().unwrap().as_mut().and_then(|ids| ids.remove(tab_id));
        if let Some(id) = id {
            ai_store::closed(self, &id);
        }
    }

    /// Says why tabs and output are not saved for a restart, or with None that nothing keeps them from it.
    pub fn set_saving_problem(&self, problem: Option<String>) {
        *SAVING_PROBLEM.lock().unwrap() = problem.map(|problem| self.0.1.policy.owner_label(&problem));
    }

    /// Why tabs and output are not saved for a restart, for `look_state`.
    pub(crate) fn saving_problem(&self) -> Option<String> {
        SAVING_PROBLEM.lock().unwrap().clone()
    }

    /// Says that the tabs an earlier run saved wait to come back, and why; None once they are back.
    pub fn set_tabs_held(&self, why: Option<String>) {
        *TABS_HELD.lock().unwrap() = why;
    }

    /// Why the tabs an earlier run saved have not come back, while they wait: a server that takes over does not know
    /// about them and would save its own over them.
    pub(crate) fn tabs_held(&self) -> Option<String> {
        TABS_HELD.lock().unwrap().clone()
    }

    /// The limits of the saved AI conversations, from the server's config: days unused and MiB in all.
    pub fn configure_conversations(&self, days: u32, mib: u32) {
        ai_store::configure(days, mib);
    }

    /// The server started: the saved AI conversations' leftovers and limits are seen to (not with AI features off).
    pub fn conversations_at_start(&self) {
        ai_store::at_start(self);
    }

    /// The facts the restore keeps of pane `tab_id`.
    /// With `fresh` who has the terminal is looked up now, for a save; a look may give an answer a few seconds old.
    pub fn pane_facts(&self, tab_id: &str, fresh: bool) -> Result<PaneFacts, CoreError> {
        let tab = self.tab(tab_id, true)?;
        let front = tab.process.lock().unwrap().as_ref().map(|process| process.front(fresh));
        let leader = front.as_ref().and_then(|front| front.leader);
        let (cwd, (rows, cols), waiting, running) = {
            let terminal = tab.terminal.lock().unwrap();
            let running = terminal.running_command().map(str::to_owned);
            // A program that its command started, that was there before the mark that ended the command and still has
            // the terminal, has not ended: the mark was in text it showed. A shell inside the shell was there before
            // the command, and what a prompt runs came after it. Process times are 10 ms apart at best. (The planted `prompt-mark-ends-agent` believes the mark.)
            let still = leader
                .filter(|_| terminal.prompt_waiting() && !crate::faults::planted("prompt-mark-ends-agent"))
                .and_then(|(_, start)| crate::platform::started_unix_ms(start))
                .zip(terminal.last_command())
                .filter(|(started, (_, ran))| (ran.start - 20..ran.end).contains(started))
                .map(|(_, (command, _))| command.to_owned());
            let waiting = terminal.prompt_waiting() && still.is_none();
            (terminal.cwd(), (terminal.size.0, terminal.size.1), waiting, still.or(running))
        };
        let cwd = cwd.or_else(|| tab.process.lock().unwrap().as_ref()?.looked_cwd(fresh));
        let mut programs = Vec::new();
        let command = if waiting {
            None
        } else {
            running.filter(|command| !command.trim().is_empty()).or_else(|| {
                let guard = tab.process.lock().unwrap();
                let process = guard.as_ref()?;
                if let Some(own) = front.as_ref().and_then(|front| front.own.clone()) {
                    let argv = crate::platform::process_arguments(own.pid)?;
                    programs = own.names;
                    let short = argv.iter().take(8).map(|arg| arg.chars().take(256).collect::<String>());
                    return Some(short.collect::<Vec<_>>().join(" "));
                }
                let foreground = process.foreground_command(fresh)?;
                programs = foreground.names;
                Some(foreground.argv.join(" "))
            })
        };
        let line = command.as_ref().map(|command| plain_text(command.trim())).filter(|command| !command.is_empty());
        // Masked like everything else that reaches the state file: a command line may hold a secret.
        let command = command
            .and_then(|command| super::masking::saving(|| self.0.1.policy.line(command.trim(), &mut tab.masked_line.lock().unwrap())).ok())
            .map(|command| plain_text(command.trim())).filter(|command| !command.is_empty());
        let process = leader.or_else(|| {
            let own = front?.own?;
            Some((u32::try_from(own.pid).ok()?, own.start))
        });
        let agent = tab.agent_tool.lock().unwrap().clone();
        let acp = tab.agent.lock().unwrap().is_some();
        Ok(PaneFacts { cwd, rows, cols, command, line, programs, process, agent, acp })
    }

    /// Whether masked text is held back until the stored secrets are known: nothing of the panes can be saved now.
    pub fn secrets_held(&self) -> bool {
        self.0.1.policy.held().is_some()
    }

    /// The line that runs in pane `tab_id`, whole and as it is: [`Engine::pane_facts`] has it cut when it comes from a
    /// program's arguments. None while the shell waits at its prompt.
    pub fn running_line(&self, tab_id: &str) -> Option<RunningLine> {
        let tab = self.tab(tab_id, true).ok()?;
        let typed = tab.terminal.lock().unwrap().running_command().map(str::to_owned);
        if let Some(line) = typed.filter(|line| !line.trim().is_empty()) {
            return Some(RunningLine::Typed(line.trim().to_owned()));
        }
        let guard = tab.process.lock().unwrap();
        let process = guard.as_ref()?;
        let program = process.own_program().or_else(|| process.foreground())?;
        crate::platform::process_arguments(program.pid).map(RunningLine::Arguments)
    }

    /// Gives pane `tab_id` the conversation `id`: the shell it starts next has it in [`CONVERSATION_VARIABLE`].
    pub fn give_conversation(&self, tab_id: &str, id: &str) {
        CONVERSATIONS.lock().unwrap().get_or_insert_with(HashMap::new).insert(tab_id.to_owned(), id.to_owned());
    }

    /// Whether a program in pane `tab_id` reported how to start it again (OSC 7577).
    pub fn has_reports(&self, tab_id: &str) -> bool {
        self.tab(tab_id, true).is_ok_and(|tab| !tab.reports.lock().unwrap().is_empty())
    }

    /// What the last of `processes` that reported said about starting it again; see [`crate::program_resume`].
    pub fn reported(&self, tab_id: &str, processes: &[(u32, u64)]) -> Option<crate::program_resume::Said> {
        self.tab(tab_id, true).ok()?.reports.lock().unwrap().said(processes).cloned()
    }

    /// The token of pane `tab_id`'s programs: only for the planted `token-saved`.
    pub fn planted_token(&self, tab_id: &str) -> Option<String> {
        self.tab(tab_id, true).ok()?.reports.lock().unwrap().variable().map(|(_, token)| token)
    }

    /// For the handover sample: a pane with a report.
    #[cfg(test)]
    pub(crate) fn handover_sample_report(&self, tab_id: &str) {
        *self.tab(tab_id, true).unwrap().reports.lock().unwrap() = crate::program_resume::Reports::sample();
    }

    /// The processes that may be the agent in pane `tab_id`, by pid and start time: the innermost one that has the
    /// terminal, then its parents up to the leader of its process group.
    pub fn foreground_chain(&self, tab_id: &str) -> Vec<(u32, u64)> {
        let Ok(tab) = self.tab(tab_id, true) else { return Vec::new() };
        let process = tab.process.lock().unwrap();
        process.as_ref().map(|process| process.foreground_chain()).unwrap_or_default()
    }

    /// The names of the program that has pane `tab_id`'s terminal, the innermost of its process group: empty while
    /// nobody has it.
    pub fn foreground_names(&self, tab_id: &str) -> Vec<String> {
        let Ok(tab) = self.tab(tab_id, true) else { return Vec::new() };
        let process = tab.process.lock().unwrap();
        process.as_ref().and_then(|process| process.foreground()).map(|foreground| foreground.names).unwrap_or_default()
    }

    /// How many rows pane `tab_id`'s history holds now: fewer than before means it was cleared.
    pub fn history_size(&self, tab_id: &str) -> Result<usize, CoreError> {
        let tab = self.tab(tab_id, true)?;
        let terminal = tab.terminal.lock().unwrap();
        // The planted `history-size-from-text` copies the whole history as text to count its rows.
        if crate::faults::planted("history-size-from-text") {
            return Ok(terminal.text_context().0);
        }
        // The planted `history-size-stuck` never sees the history shrink.
        if crate::faults::planted("history-size-stuck") {
            return Ok(0);
        }
        Ok(terminal.history_size())
    }

    /// When pane `tab_id` last had input; None before the first since its shell started.
    pub fn last_input(&self, tab_id: &str) -> Option<Instant> {
        *self.tab(tab_id, true).ok()?.last_input.lock().unwrap()
    }

    /// When pane `tab_id` last had output.
    pub fn last_output(&self, tab_id: &str) -> Result<Instant, CoreError> {
        Ok(*self.tab(tab_id, true)?.last_output.lock().unwrap())
    }

    /// Pane `tab_id`'s output to save, masked, at most `max_lines` logical lines and `max_bytes` bytes: None while a
    /// full-screen program shows (its screen is never saved, and what was saved before stays). The empty prompt the
    /// shell waits at is left out.
    ///
    /// The masker hides the end of a text that may go on into a secret. A line above the shell's own prompt cannot go
    /// on, so it is masked with its line end; everything else keeps that guard.
    ///
    /// The planted `last-line-undecided` leaves the line end out; `any-mark-finishes` takes every prompt mark for the
    /// shell's; `open-text-finished` drops the guard at the cursor.
    ///
    /// The planted `unmasked-save` saves the text as printed; `rows-masked-one-by-one` masks each row alone, so a
    /// secret wrapped over two rows is not found.
    pub fn saved_output(&self, tab_id: &str, max_lines: usize, max_bytes: usize) -> Result<Option<String>, CoreError> {
        let tab = self.tab(tab_id, true)?;
        let (mut rows, mut wraps, truncated, cursor, waiting) = {
            let terminal = tab.terminal.lock().unwrap();
            if terminal.alternate_screen() {
                return Ok(None);
            }
            let (history, _, rows, wraps, truncated) = terminal.text_context();
            // The cursor's row counts from the top of the screen; the rows start at the oldest history row.
            let cursor = terminal.text_cursor().map(|(row, byte)| (history + row, byte));
            (rows, wraps, truncated, cursor, terminal.prompt_waiting())
        };
        // At its prompt the shell's prompt line, and the blank rows under it, are not kept: the new shell draws its
        // own. The prompt line starts where the cursor's logical line does.
        if waiting && let Some((mut row, _)) = cursor {
            while row > 0 && wraps.get(row - 1).copied().unwrap_or(false) {
                row -= 1;
            }
            rows.truncate(row);
            wraps.truncate(row);
        }
        let cursor = cursor.filter(|(row, _)| *row < rows.len() && !crate::faults::planted("open-text-finished"));
        // Asked after the text was read: a program that printed it and has ended since adds nothing to it.
        let at_prompt = || tab.process.lock().unwrap().as_ref().is_some_and(|process| process.shell_edits_line());
        let finished = waiting && (crate::faults::planted("any-mark-finishes") || at_prompt());
        if finished && !crate::faults::planted("last-line-undecided") {
            // An empty row under the last line gives the masker its line end; it is dropped below.
            rows.push(String::new());
            wraps.push(false);
        }
        if crate::faults::planted("rows-masked-one-by-one") {
            let alone = vec![false; rows.len()];
            for row in rows.iter_mut() {
                let mut one = vec![std::mem::take(row)];
                tab.safety.policy.mask_lines(&mut one, &alone[..1], None).map_err(|_| error("masking_unavailable", "masking failed"))?;
                *row = one.pop().unwrap_or_default();
            }
        } else if !crate::faults::planted("unmasked-save") {
            super::masking::saving(|| tab.safety.policy.mask_lines(&mut rows, &wraps, cursor))?;
        }
        let mut lines = logical_lines(&rows, &wraps);
        // The history lost its oldest rows: the first line may be the end of a longer one, which masking could not
        // judge whole, so it is not kept.
        if truncated && !lines.is_empty() {
            lines.remove(0);
        }
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let lines: Vec<String> = keep_last(lines, max_lines, max_bytes).into_iter().map(|line| plain_text(&line)).collect();
        #[cfg(feature = "control-faults")]
        hold_save();
        Ok(Some(lines.join("\n")))
    }

    /// Pane `tab_id`'s agent conversation as text, masked as every read of it is, for an agent shown in Blocks that
    /// comes back as a shell: the user's prompts, the agent's text, each tool's title with its output under it and
    /// each edit's path. None when the pane runs no such agent.
    pub fn agent_conversation(&self, tab_id: &str, max_lines: usize, max_bytes: usize) -> Result<Option<String>, CoreError> {
        use boltty_acp::transcript::Entry;
        let tab = self.tab(tab_id, true)?;
        let Some(session) = tab.agent.lock().unwrap().clone() else {
            return Ok(None);
        };
        let mut lines: Vec<String> = Vec::new();
        for entry in session.client.transcript().iter() {
            match entry {
                Entry::User { text } => lines.push(format!("You: {text}")),
                Entry::Text { text } => lines.extend(text.lines().map(str::to_owned)),
                Entry::Tool { title, output, .. } => {
                    lines.push(title.clone());
                    lines.extend(output.lines().map(|line| format!("  {line}")));
                }
                Entry::Edit { path, added, removed, .. } => {
                    lines.push(format!("Edit {path} (+{added} \u{2212}{removed})"));
                }
                _ => {}
            }
        }
        let masked = super::masking::saving(|| tab.safety.policy.text(&lines.join("\n"), true))?;
        let lines = masked.lines().map(plain_text).collect();
        Ok(Some(keep_last(lines, max_lines, max_bytes).join("\n")))
    }

    /// Puts `text` (the saved output) into new pane `tab_id`, dimmed and with every control character removed, then
    /// `line` (the restored line) and `after` (what the pane says besides), before its shell starts.
    pub fn show_restored(&self, tab_id: &str, text: &str, line: &str, after: &[String]) -> Result<(), CoreError> {
        let tab = self.tab(tab_id, true)?;
        let mut bytes = Vec::new();
        let dim = !crate::faults::planted("restored-not-dimmed");
        // The planted `raw-bytes-shown` puts the saved bytes on screen as they are, escape sequences and all.
        if crate::faults::planted("raw-bytes-shown") {
            bytes.extend_from_slice(text.as_bytes());
            bytes.extend_from_slice(b"\r\n");
        }
        let text = if crate::faults::planted("raw-bytes-shown") { "" } else { text };
        for saved in plain_text(text).lines() {
            if dim {
                bytes.extend_from_slice(b"\x1b[2m");
            }
            bytes.extend_from_slice(saved.as_bytes());
            bytes.extend_from_slice(if dim { b"\x1b[0m\r\n" } else { b"\r\n" });
        }
        if !line.is_empty() {
            bytes.extend_from_slice(b"\x1b[2m");
            bytes.extend_from_slice(plain_text(line).as_bytes());
            bytes.extend_from_slice(b"\x1b[0m\r\n");
        }
        for said in after {
            bytes.extend_from_slice(plain_text(said).as_bytes());
            bytes.extend_from_slice(b"\r\n");
        }
        tab.feed("", &bytes);
        Ok(())
    }

    /// Types `text` and Enter into pane `tab_id` once its shell waits at its first prompt (its integration's mark),
    /// as a pane starts an agent, waiting at most `wait`; a shell that never shows a marked prompt gets nothing.
    pub fn type_at_prompt(&self, tab_id: &str, text: String, wait: Duration) {
        let engine = self.clone();
        let tab_id = tab_id.to_owned();
        thread::spawn(move || {
            let deadline = Instant::now() + wait;
            while Instant::now() < deadline {
                let Ok(tab) = engine.tab(&tab_id, true) else { return };
                if tab.closed.load(Ordering::Acquire) {
                    return;
                }
                if tab.terminal.lock().unwrap().prompt_waiting() {
                    let _ = engine.input(&tab_id, format!("{text}\r").as_bytes());
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
        });
    }
}

/// Holds a save whose text is read, so a gate can print into the pane before the save ends: when the file
/// BOLTTY_GATE_SAVE_HOLD names exists, it is renamed to `<file>.held`, and the save goes on once that is gone (10 s at
/// most).
#[cfg(feature = "control-faults")]
fn hold_save() {
    let Some(path) = std::env::var_os("BOLTTY_GATE_SAVE_HOLD").map(std::path::PathBuf::from) else { return };
    let held = path.with_extension("held");
    if std::fs::rename(&path, &held).is_err() {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while held.exists() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wrapped_rows_join_and_padding_goes() {
        let rows = ["ab".to_owned(), "cd  ".to_owned(), "e   ".to_owned()];
        assert_eq!(logical_lines(&rows, &[true, false, false]), ["abcd", "e"]);
    }

    #[test]
    fn the_last_lines_are_kept_within_both_caps() {
        let lines: Vec<String> = (1..=50).map(|n| format!("L{n}")).collect();
        let kept = keep_last(lines.clone(), 10, 1 << 20);
        assert_eq!(kept.first().map(String::as_str), Some("L41"));
        assert_eq!(kept.len(), 10);
        // "L49\nL50\n" is 8 bytes.
        assert_eq!(keep_last(lines, 2000, 8), ["L49", "L50"]);
    }

    #[test]
    fn control_characters_never_survive() {
        assert_eq!(plain_text("a\x1b]52;c;aGk=\x07b\u{9b}31mc\u{202e}d\r\ne"), "a]52;c;aGk=b31mcd\ne");
    }

    /// The first program of a pipeline ends while the rest still has the terminal: a look right after it names it no
    /// more, also when one just before it did. The shell reports no commands.
    #[test]
    fn a_program_that_ended_is_not_named_again() {
        struct Session(Engine);
        impl Drop for Session {
            fn drop(&mut self) {
                self.0.shutdown();
            }
        }
        let session = Session(Engine::new());
        let engine = &session.0;
        let opened = engine.request("open_tab", &json!({"rows": 8, "cols": 80, "allow_agent": true}), true).unwrap();
        let tab = opened["tab_id"].as_str().unwrap();
        let shell = json!({"tab_id": tab, "argv": ["bash", "--norc", "--noprofile", "-i"], "cwd": "/"});
        engine.request("run", &shell, true).unwrap();
        let command = || engine.pane_facts(tab, false).unwrap().command;
        let until = |wanted: Option<&str>| {
            let deadline = Instant::now() + Duration::from_secs(30);
            while command().as_deref() != wanted {
                assert!(Instant::now() < deadline, "{:?}, want {wanted:?}", command());
                thread::sleep(Duration::from_millis(20));
            }
        };
        // A busy machine can take so long that a kept answer would have run out by itself: that try proves nothing.
        for _ in 0..5 {
            engine.input(tab, b"sleep 0.5 | sleep 3\r").unwrap();
            until(Some("sleep 0.5"));
            let seen = Instant::now();
            // Its end is due 500 ms after its start, which was before `seen`.
            thread::sleep(Duration::from_millis(700));
            let after = command();
            if seen.elapsed() < Duration::from_millis(950) {
                assert_eq!(after, None);
                return;
            }
        }
    }
}
