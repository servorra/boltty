//! The new window's compose box: one draft per pane, kept in memory only, and what Ctrl+Enter does with it for the
//! program the box is over (docs/terminal.md, "Compose box").
//!
//! [`Draft`] is the text and its editing: a caret and a selection, undo and redo, at most [`LIMIT`] bytes, and no
//! control characters but tab and newline. [`plan`] reads the pane's state ([`Facts`]) and says what the send button
//! does, how it reads, and the note under the text; [`Plan::changed_from`] says what a first Ctrl+Enter after the
//! program changed tells the user instead of sending. The window gathers the facts, draws the box and sends the bytes
//! [`Plan::bytes`] names.

use crate::pane_input::{Aside, Target};

/// The most a draft holds, in UTF-8 bytes: 256 KiB.
pub const LIMIT: usize = 256 * 1024;

/// Why an insert was refused whole; the draft is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The draft would hold more than [`LIMIT`] bytes.
    TooLong,
    /// The text holds this control character, which is not tab or newline (a paste's end mark, Ctrl+C, DEL, a C1
    /// code).
    Control(char),
}

impl Refusal {
    /// The note the box shows: it names the character, so each refusal says what it refused.
    pub fn note(self) -> String {
        match self {
            Refusal::TooLong => "The box holds at most 256 KiB. Nothing was added.".to_owned(),
            Refusal::Control(ch) => format!(
                "The text holds U+{:04X}, a control character; only tab and newline are taken. Nothing was added.",
                u32::from(ch)
            ),
        }
    }
}

/// Whether `ch` is refused in a draft: C0 controls but tab and newline, DEL and the C1 controls.
fn refused(ch: char) -> bool {
    (ch.is_control() && ch != '\t' && ch != '\n') || ch == '\u{7f}'
}

/// What kind of edit an undo step began with: typed characters in a row make one step, as in an editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edit {
    Typing,
    Other,
}

/// One draft: its text, the caret and the selection's other end (byte offsets on character boundaries), and the
/// undo and redo steps (text and caret before each).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    text: String,
    caret: usize,
    anchor: Option<usize>,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    last: Option<Edit>,
}

impl Draft {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Lines of text (an empty draft has none; a final newline starts one more).
    pub fn lines(&self) -> usize {
        if self.text.is_empty() {
            0
        } else {
            self.text.split('\n').count()
        }
    }

    /// The selected bytes, start before end, when the selection is not empty.
    pub fn selection(&self) -> Option<std::ops::Range<usize>> {
        let anchor = self.anchor?;
        (anchor != self.caret).then(|| anchor.min(self.caret)..anchor.max(self.caret))
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selection().map(|range| &self.text[range])
    }

    fn remember(&mut self, edit: Edit) {
        if !(edit == Edit::Typing && self.last == Some(Edit::Typing)) {
            self.undo.push((self.text.clone(), self.caret));
        }
        self.redo.clear();
        self.last = Some(edit);
    }

    /// Typed text, a paste or the input method's text in place of the selection. `checked` false lets control
    /// characters through (the planted fault `compose-passes-controls`). A carriage return, alone or before a
    /// newline, is a line end.
    pub fn insert(&mut self, text: &str, checked: bool) -> Result<(), Refusal> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if checked && let Some(bad) = text.chars().find(|ch| refused(*ch)) {
            return Err(Refusal::Control(bad));
        }
        let range = self.selection().unwrap_or(self.caret..self.caret);
        if self.text.len() - range.len() + text.len() > LIMIT {
            return Err(Refusal::TooLong);
        }
        if text.is_empty() && range.is_empty() {
            return Ok(());
        }
        let typing = text.chars().count() == 1 && text != "\n" && range.is_empty();
        self.remember(if typing { Edit::Typing } else { Edit::Other });
        self.text.replace_range(range.clone(), &text);
        self.caret = range.start + text.len();
        self.anchor = None;
        Ok(())
    }

    /// Replaces `range` (a word the spelling list corrects) as one undo step, the caret after it.
    pub fn replace(&mut self, range: std::ops::Range<usize>, text: &str) {
        if range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
        {
            return;
        }
        self.remember(Edit::Other);
        self.text.replace_range(range.clone(), text);
        self.caret = range.start + text.len();
        self.anchor = None;
    }

    /// The whole text replaced as one undo step (the shell's input text when the box opens over a prompt).
    pub fn set_text(&mut self, text: &str) {
        if text == self.text {
            return;
        }
        self.remember(Edit::Other);
        self.text = text.to_owned();
        self.caret = self.text.len();
        self.anchor = None;
    }

    /// After a send: the box is empty, and one undo brings the sent text back.
    pub fn clear_sent(&mut self) {
        self.set_text("");
        self.last = None;
    }

    /// Backspace: the selection, else the character before the caret.
    pub fn backspace(&mut self) {
        let range = match self.selection() {
            Some(range) => range,
            None if self.caret > 0 => self.before(self.caret)..self.caret,
            None => return,
        };
        self.remember(Edit::Other);
        self.text.replace_range(range.clone(), "");
        self.caret = range.start;
        self.anchor = None;
    }

    /// Delete: the selection, else the character after the caret.
    pub fn delete(&mut self) {
        let range = match self.selection() {
            Some(range) => range,
            None if self.caret < self.text.len() => self.caret..self.after(self.caret),
            None => return,
        };
        self.remember(Edit::Other);
        self.text.replace_range(range.clone(), "");
        self.caret = range.start;
        self.anchor = None;
    }

    pub fn undo(&mut self) -> bool {
        let Some((text, caret)) = self.undo.pop() else {
            return false;
        };
        self.redo
            .push((std::mem::replace(&mut self.text, text), self.caret));
        self.caret = caret.min(self.text.len());
        self.anchor = None;
        self.last = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some((text, caret)) = self.redo.pop() else {
            return false;
        };
        self.undo
            .push((std::mem::replace(&mut self.text, text), self.caret));
        self.caret = caret.min(self.text.len());
        self.anchor = None;
        self.last = None;
        true
    }

    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.caret = self.text.len();
        self.last = None;
    }

    fn before(&self, at: usize) -> usize {
        self.text[..at]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn after(&self, at: usize) -> usize {
        self.text[at..]
            .chars()
            .next()
            .map_or(at, |ch| at + ch.len_utf8())
    }

    /// Moves the caret to `to`, extending the selection with `select`.
    pub fn move_to(&mut self, to: usize, select: bool) {
        let to = to.min(self.text.len());
        if select {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.anchor = None;
        }
        self.caret = to;
        self.last = None;
    }

    pub fn left(&mut self, select: bool) {
        let to = match self.selection() {
            Some(range) if !select => range.start,
            _ => self.before(self.caret),
        };
        self.move_to(to, select);
    }

    pub fn right(&mut self, select: bool) {
        let to = match self.selection() {
            Some(range) if !select => range.end,
            _ => self.after(self.caret),
        };
        self.move_to(to, select);
    }

    /// The start of the caret's line.
    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |index| index + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |index| at + index)
    }

    pub fn home(&mut self, select: bool) {
        self.move_to(self.line_start(self.caret), select);
    }

    pub fn end(&mut self, select: bool) {
        self.move_to(self.line_end(self.caret), select);
    }

    /// Up or down one line, keeping the column in characters as far as the line allows.
    pub fn vertical(&mut self, down: bool, select: bool) {
        let start = self.line_start(self.caret);
        let column = self.text[start..self.caret].chars().count();
        let target = if down {
            let end = self.line_end(self.caret);
            if end >= self.text.len() {
                self.move_to(self.text.len(), select);
                return;
            }
            end + 1
        } else {
            if start == 0 {
                self.move_to(0, select);
                return;
            }
            self.line_start(start - 1)
        };
        let end = self.line_end(target);
        let to = self.text[target..end]
            .char_indices()
            .nth(column)
            .map_or(end, |(index, _)| target + index);
        self.move_to(to, select);
    }

    /// The byte offset of character `column` on line `line`, for a click; past the end goes to the line's end.
    pub fn offset_of(&self, line: usize, column: usize) -> usize {
        let mut start = 0;
        for _ in 0..line {
            match self.text[start..].find('\n') {
                Some(index) => start += index + 1,
                None => return self.text.len(),
            }
        }
        let end = self.line_end(start);
        self.text[start..end]
            .char_indices()
            .nth(column)
            .map_or(end, |(index, _)| start + index)
    }
}

/// What the box is over, as far as sending goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An agent tool's own screen: a program named in the config's agent list, however it was started.
    Agent,
    /// An agent speaking the Agent Client Protocol, in Blocks or its Terminal side.
    Blocks,
    /// The shell at its prompt: the text belongs in the input.
    Shell,
    /// A program the input serves (python3, psql, a `read`).
    Served,
    /// Any other running program.
    Program,
    /// A read with echo off: a password.
    Password,
    /// The pane's program has ended.
    Exited,
}

/// The program the box is over: its kind, the name the box shows, and which run of it (pid and start time), so a
/// new run of the same program is a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub kind: Kind,
    pub name: String,
    pub run: Option<(i32, u64)>,
}

/// What Ctrl+Enter does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// One bracketed paste, then Enter when `enter`.
    Paste { enter: bool },
    /// The line's bytes as typed (bracketed paste is off), then Enter when `enter`.
    Type { enter: bool },
    /// The text into the pane's input; nothing runs.
    PutInInput,
    /// The text into the input, then Enter there.
    Run,
    /// A prompt to the ACP agent (queued while a turn runs).
    Prompt,
    /// Nothing is sent; the draft stays.
    Hold,
}

/// The ACP agent of a pane that shows one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Acp {
    pub name: String,
    pub running: bool,
    /// A turn runs: a prompt goes when it ends.
    pub turn: bool,
    /// A permission card waits for an answer.
    pub card: bool,
}

/// The pane's foreground program as the server names it (`input_state.foreground`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub pid: i32,
    pub start: u64,
    pub names: Vec<String>,
}

/// The planted faults the model acts on (all false in a real build).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    /// `compose-enter-to-agent`: the setting's Enter goes to an agent too.
    pub enter_to_agent: bool,
    /// `compose-agent-launched-only`: only programs Boltty's launcher started count as agents.
    pub agent_launched_only: bool,
    /// `compose-sends-into-question`: no hold while a question or a card waits.
    pub sends_into_question: bool,
    /// `compose-types-unbracketed`: without bracketed paste every text is typed.
    pub types_unbracketed: bool,
    /// `compose-sends-to-secret`: a password read counts as a program.
    pub sends_to_secret: bool,
}

/// What the window knows of a pane when the box asks.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// The pane's ACP agent, while the pane shows it.
    pub acp: Option<Acp>,
    /// The pane's program ended and no shell prompt followed.
    pub exited: bool,
    /// The command input's word (`pane_input::decide`): whom it takes keys for, or why it steps aside. None in a pane
    /// without an input.
    pub input: Option<Result<Target, Aside>>,
    pub foreground: Option<Program>,
    /// The agent tool whose name or program the foreground program has, if any (the config's agent list).
    pub agent: Option<String>,
    /// The pane was opened for an agent tool by Boltty's launcher (`agent_tool` set on its server tab).
    pub launched: Option<String>,
    /// The program turned bracketed paste on.
    pub bracketed: bool,
    /// An agent's hook question is open on the pane.
    pub question: bool,
    /// The config's `compose_send_enter`.
    pub send_enter: bool,
    pub faults: Faults,
}

/// What the box shows and does now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub place: Place,
    /// The header: "to NAME".
    pub to: String,
    /// The send button's label: what it does.
    pub button: &'static str,
    pub enabled: bool,
    pub note: String,
    pub action: Action,
    /// The note ends in "Nothing was sent." once a Ctrl+Enter was held (bracketed paste is off).
    held_by_paste_mode: bool,
}

const NOTE_AGENT: &str = "Pastes into the agent's prompt. You press Enter there.";
const NOTE_INPUT: &str = "Nothing runs until you press Enter in the input.";
const NOTE_RUN: &str = "Runs as Enter in the input would.";
const NOTE_TURN: &str = "A turn is running. This goes when it ends.";
const NOTE_PASSWORD: &str = "The program asks for a password. Type it in the pane.";
const NOTE_EXITED: &str = "The pane's program exited. Your draft is kept.";

/// The first name of a foreground program, or a plain word when the server named none.
fn shown_name(program: Option<&Program>) -> String {
    program
        .and_then(|program| program.names.first().cloned())
        .unwrap_or_else(|| "The program".to_owned())
}

/// The plan for `text` over a pane with `facts` (docs/terminal.md, "Compose box", the table of where the text goes).
pub fn plan(facts: &Facts, text: &str) -> Plan {
    let run = facts
        .foreground
        .as_ref()
        .map(|program| (program.pid, program.start));
    let program = shown_name(facts.foreground.as_ref());
    let make = |kind, name: String, button, action, note: String| Plan {
        to: format!("to {name}"),
        place: Place { kind, name, run },
        button,
        enabled: action != Action::Hold,
        note,
        action,
        held_by_paste_mode: false,
    };
    let mut plan = if let Some(acp) = &facts.acp {
        let mut plan = make(
            Kind::Blocks,
            acp.name.clone(),
            "Send",
            Action::Prompt,
            if acp.turn {
                NOTE_TURN.to_owned()
            } else {
                format!("Sends to {} as a prompt.", acp.name)
            },
        );
        plan.place.run = None;
        if !acp.running {
            plan.action = Action::Hold;
            plan.enabled = false;
            plan.note = format!("{} stopped. Your draft is kept.", acp.name);
        } else if acp.card && !facts.faults.sends_into_question {
            plan.action = Action::Hold;
            plan.enabled = false;
            plan.note = format!(
                "{} is waiting for your answer above. Answer it, then send.",
                acp.name
            );
        }
        return plan;
    } else if facts.exited {
        let mut plan = make(
            Kind::Exited,
            program,
            "Paste",
            Action::Hold,
            NOTE_EXITED.to_owned(),
        );
        plan.place.run = None;
        return plan;
    } else {
        match &facts.input {
            Some(Ok(Target::Shell)) => {
                let mut plan = if facts.send_enter {
                    make(
                        Kind::Shell,
                        "the shell".to_owned(),
                        "Run",
                        Action::Run,
                        NOTE_RUN.to_owned(),
                    )
                } else {
                    make(
                        Kind::Shell,
                        "the shell".to_owned(),
                        "Put in input",
                        Action::PutInInput,
                        NOTE_INPUT.to_owned(),
                    )
                };
                plan.place.run = None;
                return plan;
            }
            Some(Ok(Target::Program(name))) => {
                return if facts.send_enter {
                    make(
                        Kind::Served,
                        name.clone(),
                        "Run",
                        Action::Run,
                        NOTE_RUN.to_owned(),
                    )
                } else {
                    make(
                        Kind::Served,
                        name.clone(),
                        "Put in input",
                        Action::PutInInput,
                        NOTE_INPUT.to_owned(),
                    )
                };
            }
            Some(Err(Aside::Secret)) if !facts.faults.sends_to_secret => {
                return make(
                    Kind::Password,
                    program,
                    "Paste",
                    Action::Hold,
                    NOTE_PASSWORD.to_owned(),
                );
            }
            _ => {}
        }
        let agent = if facts.faults.agent_launched_only {
            facts.launched.clone()
        } else {
            facts.agent.clone()
        };
        let lines = text.split('\n').count();
        match agent {
            Some(agent) => {
                let enter = facts.send_enter && facts.faults.enter_to_agent;
                if facts.bracketed {
                    make(
                        Kind::Agent,
                        agent,
                        "Paste",
                        Action::Paste { enter },
                        NOTE_AGENT.to_owned(),
                    )
                } else if facts.faults.types_unbracketed {
                    make(
                        Kind::Agent,
                        agent,
                        "Paste",
                        Action::Type { enter },
                        NOTE_AGENT.to_owned(),
                    )
                } else {
                    let note = format!(
                        "{agent} has bracketed paste off, so typed text could answer one of its menus."
                    );
                    let mut plan = make(Kind::Agent, agent, "Paste", Action::Hold, note);
                    plan.held_by_paste_mode = true;
                    plan
                }
            }
            None => {
                let enter = facts.send_enter;
                if facts.bracketed {
                    let note = if enter {
                        format!("Pastes into {program}, then presses Enter.")
                    } else {
                        format!("Pastes into {program}. Nothing presses Enter.")
                    };
                    make(
                        Kind::Program,
                        program,
                        "Paste",
                        Action::Paste { enter },
                        note,
                    )
                } else if facts.faults.types_unbracketed || (lines == 1 && !text.contains('\t')) {
                    make(
                        Kind::Program,
                        program.clone(),
                        "Paste",
                        Action::Type { enter },
                        format!(
                            "{program} has bracketed paste off, so this line goes as typed keys."
                        ),
                    )
                } else {
                    let note = if lines > 1 {
                        format!(
                            "{program} has bracketed paste off, so these {lines} lines would arrive as typed keys."
                        )
                    } else {
                        format!(
                            "{program} has bracketed paste off, so the tab would arrive as a typed key."
                        )
                    };
                    let mut plan = make(Kind::Program, program, "Paste", Action::Hold, note);
                    plan.held_by_paste_mode = true;
                    plan
                }
            }
        }
    };
    if facts.question && !facts.faults.sends_into_question {
        plan.note = format!(
            "{} is asking a question. Answer it above, then paste.",
            plan.place.name
        );
        plan.action = Action::Hold;
        plan.enabled = false;
        plan.held_by_paste_mode = false;
    }
    plan
}

impl Plan {
    /// The note after a Ctrl+Enter that was held: a hold for bracketed paste says that nothing was sent.
    pub fn held_note(&self) -> String {
        if self.held_by_paste_mode {
            format!("{} Nothing was sent.", self.note)
        } else {
            self.note.clone()
        }
    }

    /// What a Ctrl+Enter that finds the program changed since `before` (the place the box last showed when it
    /// opened or last said so) tells the user instead of sending, or None when nothing changed that matters: the same
    /// place, or a place that holds anyway.
    pub fn changed_from(&self, before: &Place) -> Option<String> {
        if *before == self.place || self.action == Action::Hold {
            return None;
        }
        let what = match self.action {
            Action::PutInInput => "to put the draft in the input",
            Action::Run => "to run the draft",
            Action::Prompt => "to send it",
            Action::Type { .. } => "to type it there",
            Action::Paste { .. } => "to paste it there",
            Action::Hold => return None,
        };
        let now = &self.place;
        Some(match now.kind {
            Kind::Shell => {
                let gone = if matches!(before.kind, Kind::Shell) {
                    "The program".to_owned()
                } else {
                    before.name.clone()
                };
                format!("{gone} ended. This pane is your shell now. Press Ctrl+Enter again {what}.")
            }
            _ if now.name == before.name => {
                format!(
                    "{} was started again since you looked. Press Ctrl+Enter again {what}.",
                    now.name
                )
            }
            _ => format!(
                "{} has the pane now, not {}. Press Ctrl+Enter again {what}.",
                now.name, before.name
            ),
        })
    }

    /// The bytes a paste or typed send writes to the program for `text`; None for the other actions.
    pub fn bytes(&self, text: &str) -> Option<Vec<u8>> {
        let (mut bytes, enter) = match self.action {
            Action::Paste { enter } => (crate::mouse::pastify(text, true), enter),
            Action::Type { enter } => (text.replace('\n', "\r").into_bytes(), enter),
            _ => return None,
        };
        if enter {
            bytes.push(b'\r');
        }
        Some(bytes)
    }

    /// Whether spelling is checked here: not over a shell's prompt or a program the input serves, where the text is
    /// a command.
    pub fn spelling(&self) -> bool {
        !matches!(self.place.kind, Kind::Shell | Kind::Served)
    }
}

/// Whether a foreground program with `names` is the agent tool `tool` (its name, or its command's program).
pub fn is_agent(names: &[String], tool_name: &str, command: &str) -> bool {
    let program = command
        .split_whitespace()
        .next()
        .map(|word| word.rsplit('/').next().unwrap_or(word))
        .unwrap_or_default();
    names
        .iter()
        .any(|name| name == tool_name || (!program.is_empty() && name == program))
}

/// The chip of a closed box with a draft: "Draft · N lines".
pub fn chip(draft: &Draft) -> Option<String> {
    match draft.lines() {
        0 => None,
        1 => Some("Draft · 1 line".to_owned()),
        lines => Some(format!("Draft · {lines} lines")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: &str, pid: i32) -> Option<Program> {
        Some(Program {
            pid,
            start: 7,
            names: vec![name.to_owned()],
        })
    }

    fn running() -> Facts {
        Facts {
            input: Some(Err(Aside::Running)),
            ..Facts::default()
        }
    }

    #[test]
    fn inserts_are_refused_whole() {
        let mut draft = Draft::default();
        assert_eq!(draft.insert(&"a".repeat(LIMIT), true), Ok(()));
        assert_eq!(draft.insert("x", true), Err(Refusal::TooLong));
        assert_eq!(draft.text().len(), LIMIT);
        let mut draft = Draft::default();
        for bad in ["a\x1b[201~b", "a\x03b", "a\x7fb", "a\u{9b}b"] {
            assert!(
                matches!(draft.insert(bad, true), Err(Refusal::Control(_))),
                "{bad:?}"
            );
        }
        assert_eq!(draft.text(), "");
        assert_eq!(draft.insert("x\ty\r\nz", true), Ok(()));
        assert_eq!(draft.text(), "x\ty\nz");
        assert_eq!(draft.insert("a\x03", false), Ok(()));
    }

    #[test]
    fn typing_is_one_undo_step_and_a_send_comes_back() {
        let mut draft = Draft::default();
        for ch in "Fix it.".chars() {
            draft.insert(&ch.to_string(), true).unwrap();
        }
        draft.insert("\n", true).unwrap();
        draft.insert("K", true).unwrap();
        draft.undo();
        assert_eq!(draft.text(), "Fix it.\n");
        draft.undo();
        assert_eq!(draft.text(), "Fix it.");
        draft.undo();
        assert_eq!(draft.text(), "");
        draft.redo();
        assert_eq!(draft.text(), "Fix it.");
        draft.clear_sent();
        assert_eq!(draft.text(), "");
        draft.undo();
        assert_eq!(draft.text(), "Fix it.");
    }

    #[test]
    fn caret_moves_by_lines_and_columns() {
        let mut draft = Draft::default();
        draft.insert("abcd\nxy\nlonger", true).unwrap();
        draft.vertical(false, false);
        assert_eq!(draft.caret(), draft.offset_of(1, 2));
        draft.vertical(false, false);
        assert_eq!(draft.caret(), draft.offset_of(0, 2));
        draft.end(true);
        assert_eq!(draft.selected_text(), Some("cd"));
        draft.backspace();
        assert_eq!(draft.text(), "ab\nxy\nlonger");
    }

    #[test]
    fn an_agent_gets_a_paste_and_never_enter() {
        let facts = Facts {
            foreground: program("fakeagent", 9),
            agent: Some("fakeagent".into()),
            bracketed: true,
            send_enter: true,
            ..running()
        };
        let plan = plan(&facts, "Fix it.\nKeep β.");
        assert_eq!(
            (plan.button, plan.enabled, plan.to.as_str()),
            ("Paste", true, "to fakeagent")
        );
        assert_eq!(plan.note, NOTE_AGENT);
        assert_eq!(
            plan.bytes("Fix it.\nKeep β.").unwrap(),
            "\x1b[200~Fix it.\rKeep β.\x1b[201~".as_bytes()
        );
        let faulty = Facts {
            faults: Faults {
                enter_to_agent: true,
                ..Faults::default()
            },
            ..facts.clone()
        };
        assert!(
            super::plan(&faulty, "x")
                .bytes("x")
                .unwrap()
                .ends_with(b"\r")
        );
        let no_paste = Facts {
            bracketed: false,
            ..facts
        };
        let plan = super::plan(&no_paste, "yes");
        assert_eq!(plan.action, Action::Hold);
        assert!(
            plan.held_note().contains("bracketed paste off")
                && plan.held_note().ends_with("Nothing was sent.")
        );
    }

    #[test]
    fn other_programs_paste_type_or_hold() {
        let facts = Facts {
            foreground: program("rawprog", 9),
            send_enter: true,
            bracketed: true,
            ..running()
        };
        assert_eq!(
            plan(&facts, "a\nb").bytes("a\nb").unwrap(),
            b"\x1b[200~a\rb\x1b[201~\r"
        );
        let typed = Facts {
            bracketed: false,
            ..facts.clone()
        };
        assert_eq!(
            plan(&typed, "yes now").bytes("yes now").unwrap(),
            b"yes now\r"
        );
        assert_eq!(plan(&typed, "a\tb").action, Action::Hold);
        let two = Facts {
            send_enter: false,
            ..typed
        };
        assert_eq!(
            plan(&two, "one\ntwo").held_note(),
            "rawprog has bracketed paste off, so these 2 lines would arrive as typed keys. Nothing was sent."
        );
    }

    #[test]
    fn holds_and_the_input() {
        let shell = Facts {
            input: Some(Ok(Target::Shell)),
            ..Facts::default()
        };
        assert_eq!(plan(&shell, "x").button, "Put in input");
        assert_eq!(
            plan(
                &Facts {
                    send_enter: true,
                    ..shell.clone()
                },
                "x"
            )
            .action,
            Action::Run
        );
        let served = Facts {
            input: Some(Ok(Target::Program("python3".into()))),
            ..Facts::default()
        };
        assert_eq!(plan(&served, "x").action, Action::PutInInput);
        let secret = Facts {
            input: Some(Err(Aside::Secret)),
            foreground: program("bash", 3),
            ..Facts::default()
        };
        assert_eq!(
            (plan(&secret, "x").action, plan(&secret, "x").note.as_str()),
            (Action::Hold, NOTE_PASSWORD)
        );
        let asking = Facts {
            foreground: program("fakeagent", 9),
            agent: Some("fakeagent".into()),
            bracketed: true,
            question: true,
            ..running()
        };
        let plan_asking = plan(&asking, "x");
        assert_eq!((plan_asking.button, plan_asking.enabled), ("Paste", false));
        assert_eq!(
            plan_asking.note,
            "fakeagent is asking a question. Answer it above, then paste."
        );
        let exited = Facts {
            exited: true,
            ..Facts::default()
        };
        assert_eq!(plan(&exited, "x").note, NOTE_EXITED);
        let card = Facts {
            acp: Some(Acp {
                name: "Fake ACP".into(),
                running: true,
                turn: false,
                card: true,
            }),
            ..Facts::default()
        };
        assert_eq!(
            (plan(&card, "x").button, plan(&card, "x").enabled),
            ("Send", false)
        );
    }

    #[test]
    fn a_change_is_said_once() {
        let agent = Facts {
            foreground: program("fakeagent", 9),
            agent: Some("fakeagent".into()),
            bracketed: true,
            ..running()
        };
        let before = plan(&agent, "x").place;
        let shell = plan(
            &Facts {
                input: Some(Ok(Target::Shell)),
                ..Facts::default()
            },
            "x",
        );
        assert_eq!(
            shell.changed_from(&before).as_deref(),
            Some(
                "fakeagent ended. This pane is your shell now. Press Ctrl+Enter again to put the draft in the input."
            )
        );
        let again = plan(
            &Facts {
                foreground: program("fakeagent", 10),
                ..agent.clone()
            },
            "x",
        );
        assert!(
            again
                .changed_from(&before)
                .unwrap()
                .contains("Ctrl+Enter again")
        );
        assert_eq!(plan(&agent, "x").changed_from(&before), None);
    }

    #[test]
    fn agents_are_known_by_name() {
        let names = vec!["python3".to_owned(), "fakeagent".to_owned()];
        assert!(is_agent(&names, "fakeagent", "fakeagent"));
        assert!(is_agent(&names, "Fake", "/usr/bin/fakeagent --x"));
        assert!(!is_agent(&names, "claude", "claude"));
    }
}
