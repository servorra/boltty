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
}
