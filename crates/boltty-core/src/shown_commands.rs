//! The commands of a pane's blocks in what a window shows beside the screen: the block bars, the sticky command line and
//! the side tab's line. The terminal keeps a command as it was typed, so it is masked before it leaves the server, and
//! running it again is the server's work: the window never has the text a secret was in.

use super::{CoreError, Engine, Tab, error, faults, invalid};
use serde_json::{Value, json};
use std::collections::HashMap;

/// The commands of the last screen, by block: how many secrets were known, the command as typed and as shown. A screen
/// is asked for many times a second and names the same blocks, so each command is masked once.
#[derive(Default)]
pub(super) struct ShownCommands(HashMap<String, (usize, String, String)>);

impl Engine {
    /// Masks the commands in a screen's block metadata (`Terminal::card_metadata`) as the screen itself is masked. The
    /// planted `card-command-raw` leaves them as typed, and `card-mask-kept` does not mask again for a new secret.
    pub(super) fn mask_cards(&self, tab: &Tab, cards: &mut Value) {
        let raw = faults::planted("card-command-raw") || faults::command_mask_skipped() || faults::copy_unmasked();
        if raw {
            return;
        }
        // Counted before the masking: a secret learnt meanwhile makes what is kept old.
        let known = self.0.1.policy.known_secrets();
        let mut last = tab.shown_commands.lock().unwrap();
        let mut now = HashMap::new();
        let Value::Object(cards) = cards else { return };
        let blocks = cards.iter_mut().flat_map(|(name, value)| match (name.as_str(), value) {
            ("blocks", Value::Array(blocks)) => blocks.iter_mut().collect(),
            ("sticky", block) => vec![block],
            _ => Vec::new(),
        });
        for block in blocks {
            let id = block["block_id"].as_str().unwrap_or_default().to_owned();
            let Some(typed) = block["command"].as_str().map(str::to_owned) else { continue };
            let kept = last.0.remove(&id).filter(|(count, command, _)| {
                (*count == known || faults::planted("card-mask-kept")) && *command == typed
            });
            let kept = kept.unwrap_or_else(|| {
                let shown = self.0.1.policy.owner_label(&typed);
                (known, typed, shown)
            });
            if kept.1 != kept.2 {
                block["masked"] = json!(true);
            }
            block["command"] = json!(kept.2);
            now.insert(id, kept);
        }
        last.0 = now;
    }

    /// Refuses input that is a command as the screen showed it, with its secret masked, and Enter: a window older than
    /// `run_again` runs a command again that way, and the shell would take the stars for a file pattern. Keys typed one
    /// by one never are such an input. The planted `masked-command-typed` lets it through.
    pub(super) fn refuse_masked_command(&self, tab: &Tab, bytes: &[u8]) -> Result<(), CoreError> {
        // Compared without the blanks around it: a window's menu trims the command, and the terminal keeps the one in
        // front that leaves a line out of the shell's history.
        let line = bytes.strip_suffix(b"\r").and_then(|line| std::str::from_utf8(line).ok()).map(str::trim);
        let Some(line) = line.filter(|line| !line.is_empty()) else { return Ok(()) };
        let last = tab.shown_commands.lock().unwrap();
        let masked = last.0.values().any(|(_, typed, shown)| shown.trim() == line && shown != typed);
        if masked && !faults::planted("masked-command-typed") {
            return Err(error("masked_command", "This command holds a secret; type it again."));
        }
        Ok(())
    }

    /// `run_again`: types the command of block `id` into its pane once more, as it was typed, and runs it. The planted
    /// `run-again-masked` types it as the window shows it.
    pub(super) fn run_again(&self, tab: &Tab, id: &str) -> Result<Value, CoreError> {
        let command = tab.terminal.lock().unwrap().command_of(id).map(str::to_owned);
        let command = command.ok_or_else(|| error("not_found", "this command is no longer on screen"))?;
        // The terminal kept only stars of it, and a shell would take them for a file pattern.
        if !command.is_empty() && command.bytes().all(|byte| byte == b'*') {
            return Err(error("masked_command", "This command holds a secret; type it again."));
        }
        // Any other control character would do something else in the shell than it did the first time.
        if command.trim().is_empty() || command.chars().any(char::is_control) {
            return Err(invalid("this command cannot be typed again"));
        }
        let command = if faults::planted("run-again-masked") { self.0.1.policy.owner_label(&command) } else { command };
        self.client_typed(&tab.id)?;
        self.input(&tab.id, format!("{command}\r").as_bytes())?;
        Ok(json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shell's marks around `command`, which has run and ended.
    fn block(command: &str) -> Vec<u8> {
        format!("\x1b]133;A\x07$ \x1b]133;B\x07{command}\r\n\x1b]133;C\x07out\r\n\x1b]133;D;0\x07").into_bytes()
    }

    /// The command of the screen's block `at`.
    fn shown(engine: &Engine, tab: &str, at: usize) -> String {
        let screen = engine.owner_request("snapshot", &json!({"tab_id": tab})).unwrap();
        screen["block_anchors"]["blocks"][at]["command"].as_str().unwrap().to_owned()
    }

    /// A command that began and ended in one read had no origin when it was sealed; the screen still says who ran it.
    #[test]
    fn a_screen_says_who_ran_a_command() {
        let engine = Engine::new();
        engine.set_history(crate::history::History::start(None, crate::history::Settings::default(), Box::new(|_| ())));
        let id = engine.request("open_tab", &json!({}), true).unwrap()["tab_id"].as_str().unwrap().to_owned();
        let tab = engine.tab(&id, true).unwrap();
        // As from a shell, a prompt comes before the first command: the tab records blocks from its first output on.
        tab.feed("", b"$ ");
        tab.feed("", &block("make"));
        tab.set_actor("Agent".into());
        tab.feed("", &block("cargo fmt"));
        let screen = engine.owner_request("snapshot", &json!({"tab_id": id})).unwrap();
        let actor = |at: usize| screen["block_anchors"]["blocks"][at]["actor"].clone();
        assert_eq!((actor(0), actor(1)), (json!("you"), json!("Agent")));
    }

    #[test]
    fn a_screen_names_its_commands_masked() {
        let engine = Engine::new();
        let id = engine.request("open_tab", &json!({}), true).unwrap()["tab_id"].as_str().unwrap().to_owned();
        let tab = engine.tab(&id, true).unwrap();
        // The form of a known kind of token, made up.
        let token = format!("ghp_{}", "A".repeat(36));
        tab.feed("", &block(&format!("deploy {token}")));
        tab.feed("", &block("login made-up-word-91"));
        assert_eq!(shown(&engine, &id, 0), format!("deploy {}", "*".repeat(40)));
        assert_eq!(shown(&engine, &id, 1), "login made-up-word-91");
        let screen = engine.owner_request("snapshot", &json!({"tab_id": id})).unwrap();
        let masked = |at: usize| screen["block_anchors"]["blocks"][at]["masked"].clone();
        assert_eq!((masked(0), masked(1)), (json!(true), json!(false)));
        // An older window would type a command as shown; its stars must not reach the shell. Others may be typed.
        let line = |at| format!("{}\r", shown(&engine, &id, at)).into_bytes();
        assert_eq!(engine.refuse_masked_command(&tab, &line(0)).unwrap_err().code, "masked_command");
        engine.refuse_masked_command(&tab, &line(1)).unwrap();
        engine.refuse_masked_command(&tab, b"\r").unwrap();
        // With a blank in front, as shells leave a line out of their history, a window's menu sends it without.
        tab.feed("", &block(&format!(" publish {token}")));
        assert_eq!(shown(&engine, &id, 2), format!(" publish {}", "*".repeat(40)));
        assert_eq!(engine.refuse_masked_command(&tab, &line(2)).unwrap_err().code, "masked_command");
        let trimmed = format!("publish {}\r", "*".repeat(40));
        assert_eq!(engine.refuse_masked_command(&tab, trimmed.as_bytes()).unwrap_err().code, "masked_command");
        // A word that becomes a secret later is masked from then on, in the commands before it too.
        engine.0.1.policy.add_literal("MADE_UP", "made-up-word-91").unwrap();
        tab.feed("", b"$ ");
        assert_eq!(shown(&engine, &id, 1), format!("login {}", "*".repeat(15)));
        // The terminal keeps the command as typed, for running it again.
        assert_eq!(tab.terminal.lock().unwrap().command_of("no such block"), None);
        let blocks = tab.terminal.lock().unwrap().blocks().0;
        let kept = tab.terminal.lock().unwrap().command_of(&blocks[0].block_id).map(str::to_owned);
        assert_eq!(kept, Some(format!("deploy {token}")));
        engine.shutdown();
    }

    /// The commands finished in a new pane after `before` was printed and `commands` ran, and whether each is marked as
    /// holding a secret. Each is a prompt and the command typed after it.
    fn finished(before: &[u8], commands: &[(&str, &str)]) -> Vec<(String, bool)> {
        let engine = Engine::new();
        engine.set_history(crate::history::History::start(None, crate::history::Settings::default(), Box::new(|_| ())));
        let id = engine.request("open_tab", &json!({}), true).unwrap()["tab_id"].as_str().unwrap().to_owned();
        let tab = engine.tab(&id, true).unwrap();
        tab.feed("", b"$ ");
        tab.feed("", before);
        for (prompt, command) in commands {
            tab.feed("", format!("\x1b]133;A\x07{prompt}\x1b]133;B\x07{command}\r\n\x1b]133;C\x07\x1b]133;D;0\x07").as_bytes());
        }
        let runs = engine.owner_request("history_runs", &json!({"tab_ids": [id]})).unwrap();
        let runs = runs["runs"].as_array().unwrap().iter();
        let runs = runs.map(|run| (run["command"].as_str().unwrap().to_owned(), run["masked"].as_bool().unwrap())).collect();
        engine.shutdown();
        runs
    }

    /// More lines than a pane keeps (10,000 unless set otherwise).
    fn full() -> Vec<u8> {
        b"\r\n".repeat(10_100)
    }

    /// A full scrollback says nothing of a command: only a secret in its own text marks it.
    #[test]
    fn a_full_scrollback_marks_only_commands_with_a_secret() {
        let token = format!("ghp_{}", "A".repeat(36));
        let deploy = format!("deploy {token}");
        let prompt = format!("{token} $ ");
        let runs = finished(&full(), &[("$ ", "make"), ("$ ", &deploy), (&prompt, "cargo fmt")]);
        let want = [("make".to_owned(), false), (format!("deploy {}", "*".repeat(40)), true), ("cargo fmt".to_owned(), false)];
        assert_eq!(runs, want);
    }

    /// A private key pasted at a prompt runs line by line, and no line of its body looks like a secret by itself. Each
    /// is hidden up to the END line, wherever the BEGIN line is by then; other commands end it too.
    #[test]
    fn the_lines_of_a_pasted_key_are_hidden() {
        let begin = concat!("-----", "BEGIN PRIVATE ", "KEY-----");
        let end = concat!("-----", "END PRIVATE ", "KEY-----");
        let body = "QUJD".repeat(16);
        let typed = ["make", begin, &body, "Zm9v", end, "make", begin, &body, "git status", "make"];
        let commands: Vec<_> = typed.iter().map(|command| ("$ ", *command)).collect();
        let hidden = [false, true, true, true, true, false, true, true, false, false];
        let want: Vec<_> = typed.iter().zip(hidden)
            .map(|(command, hidden)| (if hidden { "*".repeat(command.len()) } else { (*command).to_owned() }, hidden))
            .collect();
        assert_eq!(finished(b"", &commands), want);
        assert_eq!(finished(&full(), &commands), want);
    }

    /// Looking for a BEGIN line is not pasting one.
    #[test]
    fn a_command_that_names_a_key_hides_no_other() {
        let search = concat!("grep -r -e '-----", "BEGIN PRIVATE ", "KEY-----' .");
        let runs = finished(b"", &[("$ ", search), ("$ ", "make")]);
        assert_eq!(runs.iter().map(|run| run.1).collect::<Vec<_>>(), [true, false]);
        assert_eq!(runs[1].0, "make");
    }

    /// A command the terminal itself kept only as stars cannot be typed again: a shell would take them for a pattern.
    #[test]
    fn a_hidden_key_line_is_not_run_again() {
        let engine = Engine::new();
        let id = engine.request("open_tab", &json!({}), true).unwrap()["tab_id"].as_str().unwrap().to_owned();
        let tab = engine.tab(&id, true).unwrap();
        tab.feed("", &block(concat!("-----", "BEGIN PRIVATE ", "KEY-----")));
        tab.feed("", &block(&"QUJD".repeat(16)));
        let blocks = tab.terminal.lock().unwrap().blocks().0;
        assert_eq!(engine.run_again(&tab, &blocks[1].block_id).unwrap_err().code, "masked_command");
        engine.shutdown();
    }

    /// A pane's bytes for a private key pasted line by line in a shell that answers each line with its first word, then
    /// `make`, which prints a line. `begin` is the BEGIN line as the shell echoes it.
    fn pasted_key(begin: &str, body: &str) -> Vec<u8> {
        let end = concat!("-----", "END PRIVATE ", "KEY-----");
        let mut bytes = b"$ ".to_vec();
        for (echo, word) in [(begin, "-----BEGIN"), (body, body), ("Zm9v", "Zm9v"), (end, "-----END")] {
            bytes.extend(format!("\x1b]133;A\x07$ \x1b]133;B\x07{echo}\r\n\x1b]133;C\x07sh: {word}:\tcommand not found\r\n\r\n\
                try {word}\r\n\x1b]133;D;127\x07").bytes());
        }
        bytes.extend(b"\x1b]133;A\x07$ \x1b]133;B\x07make\r\n\x1b]133;C\x07built\r\n\x1b]133;D;0\x07");
        bytes
    }

    /// What the shell answers to a line of a pasted key repeats the line. The block's output is stars, line by line, for
    /// every reader; the exit code stays, and the command after the key keeps its output.
    #[test]
    fn the_answers_to_a_pasted_key_are_hidden() {
        let folder = std::env::temp_dir().join(format!("boltty-key-answers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("history.sqlite3");
        let _ = std::fs::remove_file(&path);
        let engine = Engine::new();
        let history = crate::history::History::start(Some(path.clone()), crate::history::Settings::default(), Box::new(|_| ()));
        engine.set_history(history.clone());
        let id = engine.request("open_tab", &json!({}), true).unwrap()["tab_id"].as_str().unwrap().to_owned();
        let tab = engine.tab(&id, true).unwrap();
        let body = "QUJD".repeat(16);
        tab.feed("", b"$ ");
        tab.feed("", &pasted_key(concat!("-----", "BEGIN PRIVATE ", "KEY-----"), &body));
        // "sh: ", the word, ":", a tab and "command not found"; an empty line; "try " and the word.
        let answer = |word: usize| format!("{}\n\n{}", "*".repeat(word + 23), "*".repeat(word + 4));
        let want = [(answer(10), 127), (answer(64), 127), (answer(4), 127), (answer(8), 127), ("built".to_owned(), 0)];
        let read = |rows: &Value| -> Vec<(String, i64)> {
            let rows = rows.as_array().unwrap().iter();
            rows.map(|row| (row["output"].as_str().unwrap().to_owned(), row["exit_code"].as_i64().unwrap())).collect()
        };
        let listed = engine.request("list_blocks", &json!({"tab_id": id, "limit": 64}), true).unwrap();
        assert_eq!(read(&listed["blocks"]), want);
        let block = listed["blocks"][1]["block_id"].as_str().unwrap();
        let asked = engine.ai_block(&tab, block, 100).unwrap().0;
        assert_eq!(asked, format!("Command: {} (exit 127)\nOutput:\n{}", "*".repeat(64), answer(64)));
        history.finish();
        let saved = crate::history::Store::open(&path).unwrap().list(None).unwrap();
        assert_eq!(read(&json!(saved)), want);
        // The text of the whole pane, for agents and for the restore, is masked from the BEGIN line on.
        let text = engine.saved_output(&id, 1_000, 1_000_000).unwrap().unwrap();
        assert!(!text.contains("QUJD") && !text.contains("Zm9v") && text.contains("built"));
        let lines = engine.0.1.policy.terminal_lines(&tab.terminal.lock().unwrap()).unwrap().join("\n");
        assert!(!lines.contains("QUJD") && !lines.contains("Zm9v") && lines.contains("built"));
        engine.shutdown();
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
