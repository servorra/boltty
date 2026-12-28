//! One pane's command input: what its keys do to the text, when it steps aside for the program, what Enter sends,
//! Tab completion, and the history it learns from the pane's finished blocks. The window turns its key events into
//! a [`Chord`], sends the bytes a [`Step`] names, and draws the input from [`PaneInput::view`].

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;

use crate::command_input::{self, Candidate, Highlighter, LineEdit, Tok, Word};
use crate::keys::{Chord, Key};
use crate::recall::{History, Recall};

/// Why the input steps aside: keys go to the program, and the input says so, dimmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aside {
    Running,
    FullScreen,
    NoMarks,
    /// The program reads a line with echo off: a password. Keys go to it, and the input keeps nothing.
    Secret,
    /// Ctrl+R was handed to the shell at this prompt ([`PaneInput::hand_over_to_shell`]): no command runs, and the
    /// shell's own search has the keys.
    ShellSearch,
}

impl Aside {
    /// Where keys go, in the mockup's words.
    pub fn text(self) -> &'static str {
        match self {
            Aside::Running => "A command is running: keys go to it. Ctrl+C stops it.",
            Aside::FullScreen => "A full-screen program has the keys.",
            Aside::NoMarks => "No shell marks: keys go to the shell.",
            Aside::Secret => "The program asks for a secret: keys go to it, nothing is kept.",
            Aside::ShellSearch => "Ctrl+R went to the shell: keys go to it until the next prompt.",
        }
    }
}

/// What a key asks of the window, beyond the change to the text the input already made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Not the input's key: it goes to the program.
    Ignored,
    /// Taken; draw the input again.
    Done,
    /// Enter: send the text ([`PaneInput::submit`]).
    Submit,
    /// Tab: complete the word before the caret ([`PaneInput::complete`]).
    Complete,
    /// These bytes go straight to the shell (Ctrl+C, Ctrl+D or Ctrl+L on an empty line).
    Shell(&'static [u8]),
}

/// The completion list: the word it replaces, its candidates and the highlighted one.
#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    pub word: Word,
    pub items: Vec<Candidate>,
    pub selected: usize,
}

/// A walk through earlier commands with Up and Down. Its commands are fixed at the first Up, so none moves, comes twice
/// or is skipped when another pane runs something or the saved commands arrive meanwhile.
#[derive(Clone, Debug)]
struct Walk {
    /// The text typed before the first Up, which every command starts with.
    typed: String,
    commands: Vec<Arc<str>>,
    /// The command shown now.
    at: usize,
}

/// One pane's input.
#[derive(Clone, Debug, Default)]
pub struct PaneInput {
    edit: LineEdit,
    /// The prompt (its mark's number) a command was last sent at: the input waits for the next one.
    sent_seq: u64,
    /// The prompt Ctrl+R was last handed to the shell at.
    searched_seq: Option<u64>,
    /// The walk through earlier commands, from the first Up until the text is edited.
    recall: Option<Walk>,
    popup: Option<Popup>,
    /// Escape hid the ghost text until the next edit.
    ghost_off: bool,
    notice: Option<String>,
}

/// One character of the text as drawn: the character, its bash colour role, and whether it is selected.
pub type Shown = (char, Tok, bool);

/// The completion list as drawn: its items (shown text and kind), the highlighted one, and the column of the word.
pub type PopupView = (Vec<(String, &'static str)>, usize, usize);

/// The input as the window draws it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub lines: Vec<Vec<Shown>>,
    /// The caret's line and column (in characters).
    pub caret: (usize, usize),
    /// The rest of a history entry the text starts, drawn in grey after the caret.
    pub ghost: String,
    pub notice: Option<String>,
    /// The completion list's items (shown text and kind), the highlighted one, and the column of the word.
    pub popup: Option<PopupView>,
}

/// Why a pane's input steps aside now, from the prompt state the server sends with each snapshot (`prompt` of the
/// block view), or None when it takes keys.
pub fn aside(prompt: &Value, alternate_screen: bool, sent_seq: u64) -> Option<Aside> {
    decide(prompt, alternate_screen, sent_seq, None, &Rules::default()).err()
}

/// Programs whose reads with the terminal in raw mode are line editors (readline, libedit, Python's REPL, node's,
/// a shell's own): the input sends them a line as typing it would. The config's `line_input_programs` adds more.
pub const LINE_EDITORS: &[&str] = &[
    "python", "python3", "ipython", "ipython3", "node", "deno", "bun", "psql", "mysql", "mariadb", "sqlite3", "irb",
    "ghci", "lua", "R", "bc", "bash", "sh", "dash", "zsh", "fish",
];

/// Where the input sends a line, and so which history the line joins: the pane's shell at its prompt (any depth),
/// or a program reading a line (python3, psql, `read` in bash), by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Shell,
    Program(String),
}

/// What [`decide`] reads a waiting program by: the programs added to [`LINE_EDITORS`] and the planted faults.
#[derive(Clone, Debug, Default)]
pub struct Rules {
    pub programs: Vec<String>,
    /// `echo-off-taken`: a read with echo off is taken like one with echo on.
    pub echo_off_taken: bool,
    /// `node-any-argv`: node counts as a REPL also when it runs a script.
    pub node_any_argv: bool,
}

impl Rules {
    /// The list entry a program's name (`/proc/<pid>/comm`) is, if any: the name itself, or the name and a thread's
    /// suffix (node's main thread is `node-MainThread`).
    pub fn line_editor(&self, program: &str) -> Option<String> {
        LINE_EDITORS
            .iter()
            .copied()
            .chain(self.programs.iter().map(String::as_str))
            .find(|entry| program == *entry || program.strip_prefix(*entry).is_some_and(|rest| rest.starts_with('-')))
            .map(str::to_owned)
    }
}

/// Whether the input takes keys now, and for whom, or why it steps aside (docs/terminal.md, "Command input"). In
/// order: a pane without prompt marks and a full-screen program keep the keys; at a prompt mark newer than the last
/// line sent the shell takes them; otherwise a command runs, and `line` (the server's `input_state.line_read`,
/// taken after the last line was sent) says who waits for input and how: a read with the kernel editing the line
/// and echo on takes a line from the input, one with echo off is a secret, and a raw read takes one only from a
/// line editor on the list that was not started with a script.
pub fn decide(
    prompt: &Value,
    alternate_screen: bool,
    sent_seq: u64,
    line: Option<&Value>,
    rules: &Rules,
) -> Result<Target, Aside> {
    if prompt["integrated"] != true {
        return Err(Aside::NoMarks);
    }
    if alternate_screen {
        return Err(Aside::FullScreen);
    }
    let seq = prompt["seq"].as_u64().unwrap_or(0);
    if prompt["at_prompt"] == true {
        return if seq > sent_seq { Ok(Target::Shell) } else { Err(Aside::Running) };
    }
    let Some(line) = line.filter(|line| line.is_object()) else {
        return Err(Aside::Running);
    };
    let program = line["program"].as_str().unwrap_or_default();
    if line["canonical"] == true {
        if line["echo"] == true || rules.echo_off_taken {
            return Ok(Target::Program(program.to_owned()));
        }
        return Err(Aside::Secret);
    }
    match rules.line_editor(program) {
        Some(editor) if line["script"] != true || (editor == "node" && rules.node_any_argv) => {
            Ok(Target::Program(editor))
        }
        _ => Err(Aside::Running),
    }
}

/// A line sent to a program joins that program's history unless it holds what the masker hides (a token, a value
/// from a secret-named environment variable): REPL lines are kept in memory only, never masked text.
pub fn keep_program_line(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let secrets: Vec<(String, String)> = std::env::vars()
        .filter(|(name, _)| {
            let upper = name.to_ascii_uppercase();
            ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD"].iter().any(|word| upper.contains(word))
        })
        .collect();
    let env: Vec<(&str, &str)> = secrets.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    boltty_mask::Masker::mask_display(&env, &[], text.as_bytes()).is_ok_and(|masked| masked == text.as_bytes())
}

/// The commands the pane's finished blocks ran, with when each started (Unix ms, None when the server does not say),
/// each block once (`seen` holds the block ids already taken). Left out are commands that held a secret, which would run
/// as stars, and the ones an agent ran. An older server says neither: a run of stars tells a masked command
/// then, and an agent's is not told apart. A block whose `actor` is null is looked at again: the server does not know
/// yet who ran it.
pub fn learn(seen: &mut std::collections::BTreeSet<String>, view: &Value) -> Vec<(String, Option<i64>)> {
    let mut commands = Vec::new();
    for block in view["blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["complete"] == true)
    {
        let (Some(id), Some(command)) = (block["block_id"].as_str(), block["command"].as_str())
        else {
            continue;
        };
        let actor = block.get("actor");
        if actor.is_some_and(Value::is_null) || !seen.insert(id.to_owned()) {
            continue;
        }
        let masked = block["masked"].as_bool().unwrap_or_else(|| command.contains("****"));
        if !masked && actor.is_none_or(|actor| actor == "you") {
            commands.push((command.to_owned(), block["started_unix_ms"].as_i64()));
        }
    }
    commands
}

/// The git branch of the repository holding `dir` (a short commit for a detached head), read from its `HEAD` file,
/// for the input's branch chip. A worktree's `.git` file points to its own folder.
pub fn git_branch(dir: &Path) -> Option<String> {
    for folder in dir.ancestors().take(64) {
        let git = folder.join(".git");
        let head = if git.is_dir() {
            std::fs::read_to_string(git.join("HEAD")).ok()
        } else if git.is_file() {
            std::fs::read_to_string(&git)
                .ok()
                .and_then(|text| text.trim().strip_prefix("gitdir:").map(|d| folder.join(d.trim())))
                .and_then(|linked| std::fs::read_to_string(linked.join("HEAD")).ok())
        } else {
            None
        };
        if let Some(head) = head {
            let head = head.trim();
            return Some(match head.strip_prefix("ref: refs/heads/") {
                Some(branch) => branch.to_owned(),
                None => head.chars().take(7).collect(),
            });
        }
    }
    None
}

impl PaneInput {
    pub fn sent_seq(&self) -> u64 {
        self.sent_seq
    }

    /// [`decide`]'s answer for the block view `view`, with Ctrl+R handed to the shell told apart from a line sent:
    /// both leave the prompt sent to, but after the handover nothing runs. The shell's search has the keys until the
    /// next prompt, also after an Enter that only picked a line in it; a command it starts opens a block and counts
    /// as running.
    pub fn after_handover(&self, view: &Value, decided: Result<Target, Aside>) -> Result<Target, Aside> {
        let prompt = &view["prompt"];
        let same_prompt = prompt["seq"].as_u64().unwrap_or(0) == self.sent_seq && self.searched_seq == Some(self.sent_seq);
        let runs = prompt["at_prompt"] != true
            && view["blocks"]
                .as_array()
                .and_then(|blocks| blocks.last())
                .is_some_and(|block| block["complete"] != true);
        match decided {
            Err(Aside::Running) | Ok(_) if same_prompt && !runs => Err(Aside::ShellSearch),
            decided => decided,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.edit.is_empty()
    }

    fn edited(&mut self) {
        self.recall = None;
        self.ghost_off = false;
    }

    /// A key while the input takes keys. `text` is what the key types, if anything.
    pub fn key(&mut self, chord: Chord, text: Option<&str>, history: &Recall<'_>) -> Step {
        let (ctrl, shift, alt) = (chord.mods.ctrl, chord.mods.shift, chord.mods.alt);
        self.notice = None;
        // The completion list takes Tab, Enter, Up, Down and Escape; any other key closes it first.
        if let Some(popup) = self.popup.take() {
            let n = popup.items.len().max(1);
            match chord.key {
                Key::Tab | Key::Enter if !ctrl && !alt => {
                    if let Some(item) = popup.items.get(popup.selected) {
                        self.edit
                            .replace(popup.word.start..popup.word.end, &item.insert);
                    }
                    return if chord.key == Key::Tab {
                        Step::Done
                    } else {
                        Step::Submit
                    };
                }
                Key::Down => {
                    self.popup = Some(Popup {
                        selected: (popup.selected + 1) % n,
                        ..popup
                    });
                    return Step::Done;
                }
                Key::Up => {
                    self.popup = Some(Popup {
                        selected: (popup.selected + n - 1) % n,
                        ..popup
                    });
                    return Step::Done;
                }
                Key::Escape => return Step::Done,
                _ => {}
            }
        }
        if ctrl {
            return self.control_key(chord);
        }
        match chord.key {
            Key::Enter if shift => {
                self.edit.insert("\n");
                self.edited();
            }
            Key::Enter => return Step::Submit,
            Key::Tab if !shift => return Step::Complete,
            Key::Escape => self.ghost_off = true,
            Key::Backspace => {
                self.edit.backspace();
                self.edited();
            }
            Key::Delete => {
                self.edit.delete();
                self.edited();
            }
            Key::Left => self.edit.left(shift),
            Key::Home => self.edit.home(shift),
            Key::Right | Key::End => {
                let ghost = (!shift && self.edit.at_end() && !self.ghost_off)
                    .then(|| history.ghost(self.edit.text()).map(str::to_owned))
                    .flatten();
                if let Some(rest) = ghost {
                    self.edit.insert(&rest);
                    self.edited();
                } else if chord.key == Key::End {
                    self.edit.end(shift);
                } else {
                    self.edit.right(shift);
                }
            }
            Key::Up | Key::Down => self.recall_step(chord.key == Key::Down, shift, history),
            Key::PageUp | Key::PageDown | Key::F(_) | Key::Tab | Key::Insert => {}
            Key::Char(_) if alt => {}
            Key::Char(_) => {
                if let Some(text) =
                    text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
                {
                    self.edit.insert(text);
                    self.edited();
                }
            }
        }
        Step::Done
    }

    fn control_key(&mut self, chord: Chord) -> Step {
        let shift = chord.mods.shift;
        match chord.key {
            Key::Enter if !shift => return Step::Submit,
            Key::Char('z') => {
                if shift {
                    self.edit.redo();
                } else {
                    self.edit.undo();
                }
                self.edited();
            }
            Key::Char('y') => {
                self.edit.redo();
                self.edited();
            }
            Key::Char('a') => self.edit.home(shift),
            Key::Char('e') => self.edit.end(shift),
            Key::Char('u') => {
                let end = self.edit.cursor();
                let start = self.edit.offset(self.edit.caret().0, 0);
                self.edit.replace(start..end, "");
                self.edited();
            }
            Key::Char('k') => {
                let start = self.edit.cursor();
                let end = self.edit.offset(self.edit.caret().0, usize::MAX);
                self.edit.replace(start..end, "");
                self.edited();
            }
            // Ctrl+C clears the text; on an empty line it goes to the shell, as in a terminal.
            Key::Char('c') if !self.edit.is_empty() => {
                self.edit.clear();
                self.edited();
            }
            Key::Char('c') => return Step::Shell(b"\x03"),
            Key::Char('d') if self.edit.is_empty() => return Step::Shell(b"\x04"),
            Key::Char('d') => {
                self.edit.delete();
                self.edited();
            }
            Key::Char('l') => return Step::Shell(b"\x0c"),
            _ => {}
        }
        Step::Done
    }

    fn recall_step(&mut self, down: bool, shift: bool, history: &Recall<'_>) {
        if self.edit.vertical(down, shift) || shift {
            return;
        }
        let Some(walk) = &mut self.recall else {
            if !down {
                let typed = self.edit.text().to_owned();
                let commands = history.walk(&typed);
                if let Some(newest) = commands.first() {
                    self.edit.set(newest);
                    self.recall = Some(Walk { typed, commands, at: 0 });
                }
            }
            return;
        };
        if history.live() {
            walk.commands = history.walk(&walk.typed);
            walk.at = walk.at.min(walk.commands.len().saturating_sub(1));
        }
        if !down {
            if walk.at + 1 < walk.commands.len() {
                walk.at += 1;
                self.edit.set(&walk.commands[walk.at]);
            }
        } else if walk.at > 0 {
            walk.at -= 1;
            self.edit.set(&walk.commands[walk.at]);
        } else {
            self.edit.set(&walk.typed);
            self.recall = None;
        }
    }

    /// The commands known have lost one (it was deleted): the next Up starts over without it.
    pub fn end_recall(&mut self) {
        self.recall = None;
    }

    /// A line under the input that says why its text was not sent; the next key takes it away.
    pub fn set_notice(&mut self, text: String) {
        self.notice = Some(text);
    }

    /// A line that was submitted but could not be sent: it is back in the input as `text`, the prompt counts as not
    /// sent to (`sent_seq` as it was before), and `notice` says why.
    pub fn unsend(&mut self, text: &str, sent_seq: u64, notice: String) {
        self.replace_text(text);
        self.sent_seq = sent_seq;
        self.notice = Some(notice);
    }

    /// The whole text replaced by `text` (a command taken from the history panel) as one undo step.
    pub fn replace_text(&mut self, text: &str) {
        self.popup = None;
        let end = self.edit.text().len();
        self.edit.replace(0..end, text);
        self.edited();
    }

    /// Text from the input method or a paste: line breaks kept, other control characters as spaces.
    pub fn insert_text(&mut self, text: &str) {
        let clean: String = text
            .replace("\r\n", "\n")
            .chars()
            .map(|c| match c {
                '\r' => '\n',
                c if c.is_control() && c != '\n' && c != '\t' => ' ',
                c => c,
            })
            .collect();
        self.popup = None;
        self.edit.insert(&clean);
        self.edited();
    }

    /// Enter: the bytes to send (one bracketed paste and a carriage return), or None for blank text or text that
    /// cannot be sent (the notice says why). `seq` is the prompt the command goes to.
    pub fn submit(&mut self, bracketed: bool, seq: u64, history: &mut History) -> Option<Vec<u8>> {
        let text = self.edit.text().to_owned();
        if text.trim().is_empty() {
            return None;
        }
        match command_input::submit_bytes(&text, bracketed) {
            Ok(bytes) => {
                self.sent_seq = seq;
                self.edit = LineEdit::default();
                self.edited();
                history.push(&text);
                Some(bytes)
            }
            Err(why) => {
                self.notice = Some(why);
                None
            }
        }
    }

    /// Enter in a program reading a line: the bytes to send, as for the shell, except that an empty line is sent too
    /// (it ends a block in Python's REPL) and a single line goes as typed, without a bracketed paste (Python's REPL
    /// reads a pasted line and Enter as the start of a multi-line entry). The line joins `history` when
    /// [`keep_program_line`] allows it.
    pub fn submit_line(&mut self, bracketed: bool, history: &mut History) -> Option<Vec<u8>> {
        let text = self.edit.text().to_owned();
        let bytes = if text.is_empty() {
            Ok(b"\r".to_vec())
        } else {
            command_input::submit_bytes(&text, bracketed && text.contains('\n'))
        };
        match bytes {
            Ok(bytes) => {
                self.edit = LineEdit::default();
                self.edited();
                if keep_program_line(&text) {
                    history.push(&text);
                }
                Some(bytes)
            }
            Err(why) => {
                self.notice = Some(why);
                None
            }
        }
    }

    /// The input's text, lines joined with "\n".
    pub fn text(&self) -> &str {
        self.edit.text()
    }

    /// Takes the text out for another use (an agent's task in Agent mode), leaving the input empty; None when empty.
    pub fn take_text(&mut self) -> Option<String> {
        let text = self.edit.text().to_owned();
        if text.trim().is_empty() {
            return None;
        }
        self.edit = LineEdit::default();
        self.edited();
        Some(text)
    }

    /// Ctrl+R handed to the shell's own binding: the typed line as typed (a tab as Ctrl+V and a tab, so readline and
    /// zle take it as text rather than completing), then `end` (Ctrl+R, which runs the shell's binding on that line).
    /// No Enter: nothing runs. The input is left empty and steps aside until the prompt after `seq`.
    pub fn hand_over_to_shell(&mut self, seq: u64, end: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for c in self.edit.text().chars().filter(|c| !c.is_control() || *c == '\t') {
            if c == '\t' {
                bytes.push(0x16);
            }
            let mut buffer = [0; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buffer).as_bytes());
        }
        bytes.extend_from_slice(end);
        self.sent_seq = seq;
        self.searched_seq = Some(seq);
        self.edit = LineEdit::default();
        self.edited();
        bytes
    }

    /// Shift+Tab in a program: the text to hand to it as typed, without Enter, so its own completion and editing take
    /// over the line; the input is left empty. None when there is no text or it cannot be sent.
    pub fn hand_over(&mut self) -> Option<Vec<u8>> {
        let text = self.edit.text().to_owned();
        if text.is_empty() || text.contains('\n') || text.chars().any(char::is_control) {
            return None;
        }
        self.edit = LineEdit::default();
        self.edited();
        Some(text.into_bytes())
    }

    /// Tab in a program: the word at the caret completed from `words` (the program's history and the words on the
    /// pane's screen); one match goes in at once, more open the list.
    pub fn complete_from(&mut self, words: &[String]) {
        let (lo, hi) = self.edit.selection();
        if lo != hi {
            return;
        }
        let text = self.edit.text();
        let start = text[..hi]
            .char_indices()
            .rev()
            .find(|(_, c)| !(c.is_alphanumeric() || *c == '_' || *c == '.'))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let prefix = &text[start..hi];
        if prefix.is_empty() {
            return;
        }
        let mut found: Vec<String> = Vec::new();
        for word in words {
            if word.len() > prefix.len() && word.starts_with(prefix) && !found.contains(word) {
                found.push(word.clone());
            }
        }
        let word = Word { start, end: hi, text: prefix.to_owned(), place: command_input::Place::Argument };
        match found.as_slice() {
            [] => {}
            [only] => {
                self.edit.replace(start..hi, only);
                self.edited();
            }
            _ => {
                self.popup = Some(Popup {
                    word,
                    items: found
                        .into_iter()
                        .take(50)
                        .map(|w| Candidate { shown: w.clone(), insert: w, kind: command_input::Kind::Command })
                        .collect(),
                    selected: 0,
                })
            }
        }
    }

    /// Tab: one candidate goes in at once; more open the list. `cwd` is the shell's folder.
    pub fn complete(&mut self, cwd: &Path, home: Option<&Path>, path: Option<&std::ffi::OsStr>) {
        self.complete_asking(cwd, home, path, |_| Vec::new());
    }

    /// Tab with the shell's own completions: for a word after the command, `ask` gets the text up to the caret and
    /// returns what the pane's shell would offer (`shell_complete::ask`); when it offers nothing, and for the command
    /// word itself, Boltty's own completer answers (commands, files, git branches).
    pub fn complete_asking(
        &mut self,
        cwd: &Path,
        home: Option<&Path>,
        path: Option<&std::ffi::OsStr>,
        ask: impl FnOnce(&str) -> Vec<String>,
    ) {
        let (lo, hi) = self.edit.selection();
        if lo != hi {
            return;
        }
        let text = self.edit.text();
        let word = command_input::word_at(text, hi);
        let found = if word.place == command_input::Place::Command {
            Vec::new()
        } else {
            ask(&text[..hi])
        };
        let (word, items) = if found.is_empty() {
            command_input::complete(text, hi, cwd, home, path)
        } else {
            (word, crate::shell_complete::candidates(&found, cwd))
        };
        match items.as_slice() {
            [] => {}
            [only] => {
                self.edit.replace(word.start..word.end, &only.insert);
                self.recall = None;
            }
            _ => {
                self.popup = Some(Popup {
                    word,
                    items,
                    selected: 0,
                })
            }
        }
    }

    /// Puts row `index` of the completion list in place of the word and closes the list, as Tab does on the
    /// highlighted row (a click on a row, or Enter on a row that has the keyboard). False when no list is open or it
    /// has no such row; the list stays as it was then.
    pub fn pick(&mut self, index: usize) -> bool {
        let Some(item) = self.popup.as_ref().and_then(|popup| {
            popup
                .items
                .get(index)
                .map(|item| (popup.word.clone(), item.insert.clone()))
        }) else {
            return false;
        };
        let (word, insert) = item;
        self.popup = None;
        self.edit.replace(word.start..word.end, &insert);
        self.edited();
        true
    }

    /// Whether the completion list is open.
    pub fn popup_open(&self) -> bool {
        self.popup.is_some()
    }

    /// Closes the completion list and leaves the text as typed, as Escape does. False when none was open.
    pub fn close_popup(&mut self) -> bool {
        self.popup.take().is_some()
    }

    /// A click or drag in the text: the caret to that line and column.
    pub fn click(&mut self, line: usize, col: usize, extend: bool) {
        self.popup = None;
        self.edit.click(line, col, extend);
    }

    /// The input as drawn. `highlighter` colours bash; without it the text is plain.
    pub fn view(&self, history: &Recall<'_>, highlighter: Option<&mut Highlighter>) -> View {
        let text = self.edit.text();
        let toks = highlighter.map_or_else(|| vec![Tok::Plain; text.len()], |h| h.tokens(text));
        let (lo, hi) = self.edit.selection();
        let lines = self
            .edit
            .lines()
            .into_iter()
            .map(|(start, end)| {
                text[start..end]
                    .char_indices()
                    .map(|(i, ch)| {
                        (
                            ch,
                            toks.get(start + i).copied().unwrap_or(Tok::Plain),
                            start + i >= lo && start + i < hi,
                        )
                    })
                    .collect()
            })
            .collect();
        let caret = self.edit.caret();
        let ghost = (self.popup.is_none() && !self.ghost_off && self.edit.at_end())
            .then(|| history.ghost(text).map(str::to_owned))
            .flatten()
            .unwrap_or_default();
        let popup = self.popup.as_ref().map(|popup| {
            (
                popup
                    .items
                    .iter()
                    .map(|c| (c.shown.clone(), c.kind.label()))
                    .collect(),
                popup.selected,
                self.edit.line_col(popup.word.start).1,
            )
        });
        View {
            lines,
            caret,
            ghost,
            notice: self.notice.clone(),
            popup,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Mods;
    use serde_json::json;

    fn press(input: &mut PaneInput, mods: Mods, key: Key, history: &History) -> Step {
        input.key(Chord::new(mods, key), None, &Recall::only(history))
    }

    fn typed(input: &mut PaneInput, text: &str, history: &History) {
        for ch in text.chars() {
            input.key(
                Chord::new(Mods::NONE, Key::Char(ch)),
                Some(&ch.to_string()),
                &Recall::only(history),
            );
        }
    }

    #[test]
    fn the_input_steps_aside_until_the_next_prompt() {
        let at = |seq| json!({"integrated": true, "seq": seq, "at_prompt": true});
        assert_eq!(
            aside(&json!({"integrated": false}), false, 0),
            Some(Aside::NoMarks)
        );
        assert_eq!(aside(&at(3), true, 0), Some(Aside::FullScreen));
        assert_eq!(aside(&at(3), false, 3), Some(Aside::Running));
        assert_eq!(aside(&at(4), false, 3), None);
        assert_eq!(
            aside(
                &json!({"integrated": true, "seq": 4, "at_prompt": false}),
                false,
                3
            ),
            Some(Aside::Running)
        );
    }

    /// After Ctrl+R was handed to the shell the input says so until the next prompt, also after an Enter that only
    /// picks in the search; a command the shell then runs, and a line sent from the input, read as running.
    #[test]
    fn a_handed_over_search_is_not_a_running_command() {
        let view = |seq, waiting: bool, complete: bool| {
            json!({"prompt": {"integrated": true, "seq": seq, "at_prompt": waiting}, "blocks": [{"complete": complete}]})
        };
        let reads = json!({"program": "bash", "canonical": false, "echo": false, "script": false});
        let mut input = PaneInput::default();
        assert_eq!(input.hand_over_to_shell(3, b"\x12"), b"\x12");
        let why = |input: &PaneInput, view: &Value, line: Option<&Value>| {
            let decided = decide(&view["prompt"], false, input.sent_seq(), line, &Rules::default());
            input.after_handover(view, decided).err()
        };
        assert_eq!(why(&input, &view(3, true, true), None), Some(Aside::ShellSearch));
        assert_eq!(why(&input, &view(3, false, true), None), Some(Aside::ShellSearch));
        assert_eq!(why(&input, &view(3, false, true), Some(&reads)), Some(Aside::ShellSearch));
        assert_eq!(why(&input, &view(3, false, false), None), Some(Aside::Running));
        assert_eq!(why(&input, &view(4, true, true), None), None);
        input.insert_text("sleep 30");
        assert!(input.submit(true, 4, &mut History::default()).is_some());
        assert_eq!(why(&input, &view(4, true, true), None), Some(Aside::Running));
    }

    /// Enter sends the text as a bracketed paste and a carriage return, and the input waits for the next prompt.
    #[test]
    fn enter_sends_the_text_and_remembers_it() {
        let mut history = History::default();
        let mut input = PaneInput::default();
        typed(&mut input, "ls -la", &history);
        assert_eq!(
            press(&mut input, Mods::NONE, Key::Enter, &history),
            Step::Submit
        );
        assert_eq!(
            input.submit(true, 7, &mut history),
            Some(b"\x1b[200~ls -la\x1b[201~\r".to_vec())
        );
        assert_eq!((input.is_empty(), input.sent_seq()), (true, 7));
        assert_eq!(history.newest().collect::<Vec<_>>(), ["ls -la"]);
        assert_eq!(input.submit(true, 8, &mut history), None);
    }

    #[test]
    fn ghost_text_and_recall_come_from_history() {
        let mut history = History::default();
        history.push("cargo build --release");
        history.push("cargo test");
        let mut input = PaneInput::default();
        typed(&mut input, "cargo b", &history);
        assert_eq!(input.view(&Recall::only(&history), None).ghost, "uild --release");
        press(&mut input, Mods::NONE, Key::Right, &history);
        assert_eq!(
            input.view(&Recall::only(&history), None).lines[0]
                .iter()
                .map(|c| c.0)
                .collect::<String>(),
            "cargo build --release"
        );
        let mut fresh = PaneInput::default();
        press(&mut fresh, Mods::NONE, Key::Up, &history);
        assert_eq!(
            fresh.view(&Recall::only(&history), None).lines[0]
                .iter()
                .map(|c| c.0)
                .collect::<String>(),
            "cargo test"
        );
    }

    #[test]
    fn control_keys_on_an_empty_line_go_to_the_shell() {
        let history = History::default();
        let mut input = PaneInput::default();
        assert_eq!(
            press(&mut input, Mods::CTRL, Key::Char('c'), &history),
            Step::Shell(b"\x03")
        );
        typed(&mut input, "x", &history);
        assert_eq!(
            press(&mut input, Mods::CTRL, Key::Char('c'), &history),
            Step::Done
        );
        assert!(input.is_empty());
        assert_eq!(
            press(&mut input, Mods::CTRL, Key::Char('d'), &history),
            Step::Shell(b"\x04")
        );
    }

    /// A picked row replaces the word with that candidate's text (readline's for a file: the path and a space) and
    /// closes the list; closing leaves the text as typed. Expected texts come from the files the test makes.
    #[test]
    fn a_picked_row_goes_in_and_closing_keeps_the_text() {
        let root = std::env::temp_dir().join(format!("boltty-pick-test-{}", std::process::id()));
        std::fs::create_dir_all(root.join("scripts")).expect("a scratch folder in the temp dir");
        for name in ["gate-menu.sh", "gate-mouse.sh", "gate-exit.sh"] {
            std::fs::write(root.join("scripts").join(name), "").expect("writing a scratch file");
        }
        let history = History::default();
        let text = |input: &PaneInput| {
            input.view(&Recall::only(&history), None).lines[0]
                .iter()
                .map(|c| c.0)
                .collect::<String>()
        };
        let mut input = PaneInput::default();
        typed(&mut input, "ls scripts/gate-m", &history);
        input.complete(&root, None, None);
        let rows: Vec<String> = input
            .view(&Recall::only(&history), None)
            .popup
            .expect("two candidates open the list")
            .0
            .into_iter()
            .map(|row| row.0)
            .collect();
        assert_eq!(rows, ["scripts/gate-menu.sh", "scripts/gate-mouse.sh"]);
        assert!(!input.pick(2), "no third row");
        assert!(input.pick(1));
        assert_eq!(text(&input), "ls scripts/gate-mouse.sh ");
        assert_eq!(input.view(&Recall::only(&history), None).popup, None);
        assert!(!input.pick(0), "the list is closed");
        let mut closing = PaneInput::default();
        typed(&mut closing, "ls scripts/gate-m", &history);
        closing.complete(&root, None, None);
        assert!(closing.close_popup());
        assert!(!closing.close_popup());
        assert_eq!(text(&closing), "ls scripts/gate-m");
        std::fs::remove_dir_all(&root).expect("removing the scratch folder");
    }

    #[test]
    fn the_branch_comes_from_the_nearest_head() {
        let root = std::env::temp_dir().join(format!("boltty-branch-test-{}", std::process::id()));
        let inner = root.join("repo/src/deep");
        std::fs::create_dir_all(&inner).expect("a scratch folder in the temp dir");
        std::fs::create_dir_all(root.join("repo/.git")).expect("a scratch folder in the temp dir");
        std::fs::write(root.join("repo/.git/HEAD"), "ref: refs/heads/gpui-g2\n").expect("writing a scratch file");
        assert_eq!(git_branch(&inner).as_deref(), Some("gpui-g2"));
        std::fs::write(root.join("repo/.git/HEAD"), "9983a68f00d1\n").expect("writing a scratch file");
        assert_eq!(git_branch(&inner).as_deref(), Some("9983a68"));
        std::fs::remove_dir_all(&root).expect("removing the scratch folder");
    }

    #[test]
    fn finished_blocks_teach_the_history_once_and_never_masked_text() {
        let mut seen = std::collections::BTreeSet::new();
        let view = json!({"blocks": [
            {"block_id": "a", "command": "make", "complete": true, "started_unix_ms": 7},
            {"block_id": "b", "command": "export TOKEN=********", "complete": true},
            {"block_id": "c", "command": "sleep 9", "complete": false}
        ]});
        assert_eq!(learn(&mut seen, &view), [("make".to_owned(), Some(7))]);
        assert_eq!(learn(&mut seen, &view), []);
    }

    /// A server that says who ran a block and whether its command is masked is believed over the look of the command.
    #[test]
    fn blocks_say_whose_command_they_ran_and_whether_it_is_masked() {
        let mut seen = std::collections::BTreeSet::new();
        let block = |id: &str, command: &str, actor: Value, masked: bool| {
            json!({"block_id": id, "command": command, "complete": true, "actor": actor, "masked": masked})
        };
        let view = json!({"blocks": [
            block("a", "ls ****", json!("you"), false),
            block("b", "login ***", json!("you"), true),
            block("c", "make", json!("Agent"), false),
            block("d", "git log", Value::Null, false)
        ]});
        assert_eq!(learn(&mut seen, &view), [("ls ****".to_owned(), None)]);
        let later = json!({"blocks": [block("d", "git log", json!("you"), false)]});
        assert_eq!(learn(&mut seen, &later), [("git log".to_owned(), None)]);
    }

    /// Up walks the commands as they were at the first Up; Down past the newest gives the typed text back.
    #[test]
    fn a_walk_keeps_its_commands_until_the_text_is_edited() {
        let mut history = History::default();
        for (at, command) in ["git log", "make", "git diff"].into_iter().enumerate() {
            history.push_at(command, at as i64);
        }
        let mut input = PaneInput::default();
        typed(&mut input, "git", &history);
        press(&mut input, Mods::NONE, Key::Up, &history);
        assert_eq!(input.text(), "git diff");
        history.push("git push");
        press(&mut input, Mods::NONE, Key::Up, &history);
        assert_eq!(input.text(), "git log");
        press(&mut input, Mods::NONE, Key::Up, &history);
        assert_eq!(input.text(), "git log");
        press(&mut input, Mods::NONE, Key::Down, &history);
        press(&mut input, Mods::NONE, Key::Down, &history);
        assert_eq!(input.text(), "git");
        press(&mut input, Mods::NONE, Key::Down, &history);
        assert_eq!(input.text(), "git");
        press(&mut input, Mods::NONE, Key::Up, &history);
        assert_eq!(input.text(), "git push");
    }
}
