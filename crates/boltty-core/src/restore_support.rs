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

use super::{CoreError, Engine, ai_help::ai_store, error};

/// What the restore keeps of a pane besides its output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PaneFacts {
    pub cwd: Option<String>,
    pub rows: usize,
    pub cols: usize,
    /// The command running in the pane, masked: the running block's command line as the shell integration reported
    /// it, else the foreground program's arguments; None while the shell waits at its prompt.
    pub command: Option<String>,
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

    /// The limits of the saved AI conversations, from the server's config: days unused and MiB in all.
    pub fn configure_conversations(&self, days: u32, mib: u32) {
        ai_store::configure(days, mib);
    }

    /// The server started: the saved AI conversations' leftovers and limits are seen to (not with AI features off).
    pub fn conversations_at_start(&self) {
        ai_store::at_start(self);
    }

    /// The facts the restore keeps of pane `tab_id`.
    pub fn pane_facts(&self, tab_id: &str) -> Result<PaneFacts, CoreError> {
        let tab = self.tab(tab_id, true)?;
        let (cwd, (rows, cols), waiting, running) = {
            let terminal = tab.terminal.lock().unwrap();
            let running = terminal
                .blocks()
                .0
                .into_iter()
                .rev()
                .find(|block| !block.complete)
                .and_then(|block| block.command);
            (terminal.cwd(), (terminal.size.0, terminal.size.1), terminal.prompt_waiting(), running)
        };
        let mut programs = Vec::new();
        let command = if waiting {
            None
        } else {
            running.filter(|command| !command.trim().is_empty()).or_else(|| {
                let guard = tab.process.lock().unwrap();
                let process = guard.as_ref()?;
                let foreground = process.foreground()?;
                let members = process.session_members().ok()?;
                let member = members.into_iter().find(|member| member.pid == foreground.pid)?;
                programs = foreground.names;
                Some(member.argv.join(" "))
            })
        };
        // Masked like everything else that reaches the state file: a command line may hold a secret.
        let command = command.map(|command| plain_text(self.mask_message(command.trim()).trim())).filter(|command| !command.is_empty());
        let process = tab.process.lock().unwrap().as_ref().and_then(|process| process.foreground_leader());
        let agent = tab.agent_tool.lock().unwrap().clone();
        let acp = tab.agent.lock().unwrap().is_some();
        Ok(PaneFacts { cwd, rows, cols, command, programs, process, agent, acp })
    }

    /// How many rows pane `tab_id`'s history holds now: fewer than before means it was cleared.
    pub fn history_size(&self, tab_id: &str) -> Result<usize, CoreError> {
        let tab = self.tab(tab_id, true)?;
        let (history, ..) = tab.terminal.lock().unwrap().text_context();
        Ok(history)
    }

    /// When pane `tab_id` last had output.
    pub fn last_output(&self, tab_id: &str) -> Result<Instant, CoreError> {
        Ok(*self.tab(tab_id, true)?.last_output.lock().unwrap())
    }

    /// Pane `tab_id`'s output to save, masked, at most `max_lines` logical lines and `max_bytes` bytes: None while a
    /// full-screen program shows (its screen is never saved, and what was saved before stays). The empty prompt the
    /// shell waits at is left out.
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
        let cursor = cursor.filter(|(row, _)| *row < rows.len());
        if crate::faults::planted("rows-masked-one-by-one") {
            let alone = vec![false; rows.len()];
            for row in rows.iter_mut() {
                let mut one = vec![std::mem::take(row)];
                tab.safety.policy.mask_lines(&mut one, &alone[..1], None).map_err(|_| error("masking_unavailable", "masking failed"))?;
                *row = one.pop().unwrap_or_default();
            }
        } else if !crate::faults::planted("unmasked-save") {
            tab.safety.policy.mask_lines(&mut rows, &wraps, cursor)?;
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
        let masked = tab.safety.policy.text(&lines.join("\n"), true)?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
