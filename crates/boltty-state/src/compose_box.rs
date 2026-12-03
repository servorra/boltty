//! The new window's compose box: one draft per pane, kept in memory only, and what Ctrl+Enter does with it for the
//! program the box is over (docs/terminal.md, "Compose box").
//!
//! [`Draft`] is the text and its editing: carets with their selections (Ctrl+D, Alt+click), moving lines, undo and
//! redo, at most [`LIMIT`] bytes, and no control characters but tab and newline; [`find_all`] is the box's find. [`plan`] reads the pane's state ([`Facts`]) and says what the send button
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

/// One caret: where it is and the other end of its selection (byte offsets on character boundaries).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Caret {
    at: usize,
    anchor: Option<usize>,
}

impl Caret {
    fn at(at: usize) -> Self {
        Self { at, anchor: None }
    }

    /// The selected bytes, start before end (empty without a selection).
    fn range(self) -> std::ops::Range<usize> {
        let other = self.anchor.unwrap_or(self.at);
        other.min(self.at)..other.max(self.at)
    }
}

/// The text and carets before an edit, for undo and redo.
#[derive(Clone, Debug, PartialEq)]
struct Step {
    text: String,
    carets: Vec<Caret>,
    primary: usize,
}

/// One draft: its text, its carets (in text order, none overlapping, at least one) and the one the keys last added
/// (the primary), and the undo and redo steps. Several carets edit as one: typing, Backspace and Delete act at each,
/// and one undo takes the whole edit back, as in VS Code.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    text: String,
    carets: Vec<Caret>,
    primary: usize,
    undo: Vec<Step>,
    redo: Vec<Step>,
    last: Option<Edit>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            text: String::new(),
            carets: vec![Caret::default()],
            primary: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            last: None,
        }
    }
}

/// Whether `ch` belongs to a word, for Ctrl+D: letters, digits and the underscore.
fn word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// The byte ranges of `query` in `text`, ignoring case, in text order and not overlapping; none for an empty query.
pub fn find_all(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let mut found = Vec::new();
    if query.is_empty() {
        return found;
    }
    let wanted: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let mut from = 0;
    while from < text.len() {
        let mut have = text[from..]
            .char_indices()
            .flat_map(|(index, ch)| ch.to_lowercase().map(move |low| (index, ch, low)));
        let mut end = None;
        let mut matched = 0;
        for &want in &wanted {
            match have.next() {
                Some((index, ch, low)) if low == want => {
                    matched += 1;
                    end = Some(from + index + ch.len_utf8());
                }
                _ => break,
            }
        }
        let next = from + text[from..].chars().next().map_or(1, char::len_utf8);
        match end {
            Some(end) if matched == wanted.len() && text.is_char_boundary(end) => {
                found.push(from..end);
                from = end.max(next);
            }
            _ => from = next,
        }
    }
    found
}

impl Draft {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The primary caret.
    pub fn caret(&self) -> usize {
        self.carets[self.primary].at
    }

    /// How many carets the draft has.
    pub fn cursors(&self) -> usize {
        self.carets.len()
    }

    /// Each caret's position, in text order.
    pub fn caret_positions(&self) -> Vec<usize> {
        self.carets.iter().map(|caret| caret.at).collect()
    }

    /// Each caret's selected bytes (empty for none), in text order.
    pub fn ranges(&self) -> Vec<std::ops::Range<usize>> {
        self.carets.iter().map(|caret| caret.range()).collect()
    }

    /// Each caret's selected text ("" for none), in text order.
    pub fn selected_texts(&self) -> Vec<&str> {
        self.carets
            .iter()
            .map(|caret| &self.text[caret.range()])
            .collect()
    }

    /// The first caret in text order as (line, column), both counted from 1, the column in characters.
    pub fn first_caret(&self) -> (usize, usize) {
        let at = self.carets[0].at;
        let start = self.line_start(at);
        (
            self.text[..at].matches('\n').count() + 1,
            self.text[start..at].chars().count() + 1,
        )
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

    /// The primary caret's selected bytes, start before end, when its selection is not empty.
    pub fn selection(&self) -> Option<std::ops::Range<usize>> {
        let range = self.carets[self.primary].range();
        (!range.is_empty()).then_some(range)
    }

    pub fn selected_text(&self) -> Option<&str> {
        self.selection().map(|range| &self.text[range])
    }

    fn remember(&mut self, edit: Edit) {
        if !(edit == Edit::Typing && self.last == Some(Edit::Typing)) {
            self.undo.push(self.step());
        }
        self.redo.clear();
        self.last = Some(edit);
    }

    fn step(&self) -> Step {
        Step {
            text: self.text.clone(),
            carets: self.carets.clone(),
            primary: self.primary,
        }
    }

    fn restore(&mut self, step: Step) {
        self.text = step.text;
        let len = self.text.len();
        self.carets = step
            .carets
            .into_iter()
            .map(|caret| Caret::at(caret.at.min(len)))
            .collect();
        self.primary = step.primary.min(self.carets.len() - 1);
        self.normalise();
        self.last = None;
    }

    /// Sorts the carets, joins those that touch the same text, and keeps the primary on the caret it was.
    fn normalise(&mut self) {
        let primary = self.carets[self.primary];
        let mut carets = std::mem::take(&mut self.carets);
        carets.sort_by_key(|caret| (caret.range().start, caret.at));
        let mut joined: Vec<Caret> = Vec::with_capacity(carets.len());
        let mut primary_at = 0;
        for caret in carets {
            if let Some(last) = joined.last_mut() {
                let (a, b) = (last.range(), caret.range());
                // Carets join when their text overlaps or when they stand at the same place.
                if b.start < a.end || (a.start == b.start && (a.is_empty() || b.is_empty())) {
                    let start = a.start.min(b.start);
                    let end = a.end.max(b.end);
                    let forward = last.anchor.is_none_or(|anchor| anchor <= last.at);
                    *last = if start == end {
                        Caret::at(start)
                    } else if forward {
                        Caret {
                            at: end,
                            anchor: Some(start),
                        }
                    } else {
                        Caret {
                            at: start,
                            anchor: Some(end),
                        }
                    };
                    if caret == primary {
                        primary_at = joined.len() - 1;
                    }
                    continue;
                }
            }
            if caret == primary {
                primary_at = joined.len();
            }
            joined.push(caret);
        }
        self.carets = joined;
        self.primary = primary_at.min(self.carets.len() - 1);
    }

    /// Replaces each caret's range from `ranges` (one per caret, in text order) with `text`, as one edit, each caret
    /// after its text.
    fn edit_each(&mut self, ranges: &[std::ops::Range<usize>], text: &str, edit: Edit) {
        self.remember(edit);
        let mut shift: isize = 0;
        for (caret, range) in self.carets.iter_mut().zip(ranges) {
            let start = (range.start as isize + shift) as usize;
            let end = (range.end as isize + shift) as usize;
            self.text.replace_range(start..end, text);
            *caret = Caret::at(start + text.len());
            shift += text.len() as isize - range.len() as isize;
        }
        self.normalise();
    }

    /// Typed text, a paste or the input method's text in place of each caret's selection. `checked` false lets control
    /// characters through (the planted fault `compose-passes-controls`). A carriage return, alone or before a
    /// newline, is a line end.
    pub fn insert(&mut self, text: &str, checked: bool) -> Result<(), Refusal> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if checked && let Some(bad) = text.chars().find(|ch| refused(*ch)) {
            return Err(Refusal::Control(bad));
        }
        let ranges = self.ranges();
        let removed: usize = ranges.iter().map(|range| range.len()).sum();
        if self.text.len() - removed + text.len() * ranges.len() > LIMIT {
            return Err(Refusal::TooLong);
        }
        if text.is_empty() && removed == 0 {
            return Ok(());
        }
        let typing = text.chars().count() == 1 && text != "\n" && removed == 0;
        self.edit_each(
            &ranges,
            &text,
            if typing { Edit::Typing } else { Edit::Other },
        );
        Ok(())
    }

    /// Replaces `range` (a word the spelling list corrects) as one undo step, one caret after it.
    pub fn replace(&mut self, range: std::ops::Range<usize>, text: &str) {
        if range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
        {
            return;
        }
        self.remember(Edit::Other);
        self.text.replace_range(range.clone(), text);
        self.single(Caret::at(range.start + text.len()));
    }

    /// The whole text replaced as one undo step (the shell's input text when the box opens over a prompt).
    pub fn set_text(&mut self, text: &str) {
        if text == self.text {
            return;
        }
        self.remember(Edit::Other);
        self.text = text.to_owned();
        self.single(Caret::at(self.text.len()));
    }

    fn single(&mut self, caret: Caret) {
        self.carets = vec![caret];
        self.primary = 0;
    }

    /// After a send: the box is empty, and one undo brings the sent text back.
    pub fn clear_sent(&mut self) {
        self.set_text("");
        self.last = None;
    }

    /// Backspace at each caret: its selection, else the character before it.
    pub fn backspace(&mut self) {
        let ranges: Vec<_> = self
            .carets
            .iter()
            .map(|caret| match caret.range() {
                range if !range.is_empty() => range,
                _ => self.before(caret.at)..caret.at,
            })
            .collect();
        if ranges.iter().all(|range| range.is_empty()) {
            return;
        }
        self.edit_each(&ranges, "", Edit::Other);
    }

    /// Delete at each caret: its selection, else the character after it.
    pub fn delete(&mut self) {
        let ranges: Vec<_> = self
            .carets
            .iter()
            .map(|caret| match caret.range() {
                range if !range.is_empty() => range,
                _ => caret.at..self.after(caret.at),
            })
            .collect();
        if ranges.iter().all(|range| range.is_empty()) {
            return;
        }
        self.edit_each(&ranges, "", Edit::Other);
    }

    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.step());
        self.restore(step);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo.pop() else {
            return false;
        };
        self.undo.push(self.step());
        self.restore(step);
        true
    }

    pub fn select_all(&mut self) {
        self.single(Caret {
            at: self.text.len(),
            anchor: Some(0),
        });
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

    /// One caret at `to` (a click, Ctrl+Home, Ctrl+End), extending the primary caret's selection with `select`.
    pub fn move_to(&mut self, to: usize, select: bool) {
        let to = to.min(self.text.len());
        let mut caret = self.carets[self.primary];
        caret.anchor = if select {
            Some(caret.anchor.unwrap_or(caret.at))
        } else {
            None
        };
        caret.at = to;
        self.single(caret);
        self.last = None;
    }

    /// Moves every caret with `to` (its new place, from the caret), extending each selection with `select`.
    fn move_each(&mut self, select: bool, to: impl Fn(&Self, Caret) -> usize) {
        let moved: Vec<Caret> = self
            .carets
            .iter()
            .map(|&caret| {
                let at = to(self, caret);
                Caret {
                    at,
                    anchor: if select {
                        Some(caret.anchor.unwrap_or(caret.at))
                    } else {
                        None
                    },
                }
            })
            .collect();
        self.carets = moved;
        self.normalise();
        self.last = None;
    }

    pub fn left(&mut self, select: bool) {
        self.move_each(select, |draft, caret| match caret.range() {
            range if !select && !range.is_empty() => range.start,
            _ => draft.before(caret.at),
        });
    }

    pub fn right(&mut self, select: bool) {
        self.move_each(select, |draft, caret| match caret.range() {
            range if !select && !range.is_empty() => range.end,
            _ => draft.after(caret.at),
        });
    }

    /// The start of the line holding `at`.
    fn line_start(&self, at: usize) -> usize {
        self.text[..at].rfind('\n').map_or(0, |index| index + 1)
    }

    fn line_end(&self, at: usize) -> usize {
        self.text[at..]
            .find('\n')
            .map_or(self.text.len(), |index| at + index)
    }

    pub fn home(&mut self, select: bool) {
        self.move_each(select, |draft, caret| draft.line_start(caret.at));
    }

    pub fn end(&mut self, select: bool) {
        self.move_each(select, |draft, caret| draft.line_end(caret.at));
    }

    /// Up or down one line at every caret, keeping the column in characters as far as the line allows.
    pub fn vertical(&mut self, down: bool, select: bool) {
        self.move_each(select, |draft, caret| draft.line_from(caret.at, down));
    }

    fn line_from(&self, at: usize, down: bool) -> usize {
        let start = self.line_start(at);
        let column = self.text[start..at].chars().count();
        let target = if down {
            let end = self.line_end(at);
            if end >= self.text.len() {
                return self.text.len();
            }
            end + 1
        } else {
            if start == 0 {
                return 0;
            }
            self.line_start(start - 1)
        };
        let end = self.line_end(target);
        self.text[target..end]
            .char_indices()
            .nth(column)
            .map_or(end, |(index, _)| target + index)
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

    /// Alt+click: one more caret at `at`, which becomes the primary. `moves` (the planted fault
    /// `compose-alt-click-moves`) moves the caret there instead.
    pub fn add_caret(&mut self, at: usize, moves: bool) {
        let at = at.min(self.text.len());
        if moves {
            self.move_to(at, false);
            return;
        }
        self.carets.push(Caret::at(at));
        self.primary = self.carets.len() - 1;
        self.normalise();
        self.last = None;
    }

    /// Only the primary caret stays (Esc with several carets).
    pub fn single_caret(&mut self) -> bool {
        if self.carets.len() == 1 {
            return false;
        }
        self.single(self.carets[self.primary]);
        true
    }

    /// Ctrl+D: without a selection it selects the word at the primary caret; with one it adds a caret selecting the
    /// next place the same text stands (after the primary, going round to the start), until every place has one.
    /// `single` (the planted fault `compose-ctrl-d-single`) never adds a caret.
    pub fn add_next_match(&mut self, single: bool) {
        self.last = None;
        let caret = self.carets[self.primary];
        let range = caret.range();
        if range.is_empty() {
            let at = caret.at;
            let start = self.text[..at]
                .char_indices()
                .rev()
                .take_while(|(_, ch)| word_char(*ch))
                .last()
                .map_or(at, |(index, _)| index);
            let end = self.text[at..]
                .char_indices()
                .find(|(_, ch)| !word_char(*ch))
                .map_or(self.text.len(), |(index, _)| at + index);
            if start < end {
                self.carets[self.primary] = Caret {
                    at: end,
                    anchor: Some(start),
                };
                self.normalise();
            }
            return;
        }
        if single {
            return;
        }
        let needle = &self.text[range.clone()];
        let taken = self.ranges();
        let next = self
            .text
            .match_indices(needle)
            .map(|(index, _)| index..index + needle.len())
            .filter(|found| {
                !taken
                    .iter()
                    .any(|have| have.start < found.end && found.start < have.end)
            })
            .min_by_key(|found| (found.start < range.end, found.start));
        if let Some(found) = next {
            self.carets.push(Caret {
                at: found.end,
                anchor: Some(found.start),
            });
            self.primary = self.carets.len() - 1;
            self.normalise();
        }
    }

    /// Alt+Up and Alt+Down: the lines the carets touch move one line up or down past their neighbour, carets and
    /// selections with them; at the first or last line nothing changes. `copies` (the planted fault
    /// `compose-move-line-copies`) copies the lines there instead and leaves them where they were too.
    pub fn move_lines(&mut self, down: bool, copies: bool) -> bool {
        let first = self
            .carets
            .iter()
            .map(|caret| caret.range().start)
            .min()
            .unwrap_or(0);
        let last = self
            .carets
            .iter()
            .map(|caret| {
                let range = caret.range();
                // A selection that ends at the start of a line leaves that line out.
                if !range.is_empty() && range.end == self.line_start(range.end) {
                    range.end - 1
                } else {
                    range.end
                }
            })
            .max()
            .unwrap_or(0);
        let start = self.line_start(first);
        let end = self.line_end(last);
        let block = self.text[start..end].to_owned();
        let (text, delta): (String, isize) = if down {
            if end >= self.text.len() {
                return false;
            }
            let after = self.line_end(end + 1);
            let neighbour = &self.text[end + 1..after];
            if copies {
                (
                    format!(
                        "{}{block}\n{block}{}",
                        &self.text[..start],
                        &self.text[end..]
                    ),
                    block.len() as isize + 1,
                )
            } else {
                (
                    format!(
                        "{}{neighbour}\n{block}{}",
                        &self.text[..start],
                        &self.text[after..]
                    ),
                    neighbour.len() as isize + 1,
                )
            }
        } else {
            if start == 0 {
                return false;
            }
            let before = self.line_start(start - 1);
            let neighbour = &self.text[before..start - 1];
            if copies {
                (
                    format!(
                        "{}{block}\n{block}{}",
                        &self.text[..start],
                        &self.text[end..]
                    ),
                    0,
                )
            } else {
                (
                    format!(
                        "{}{block}\n{neighbour}{}",
                        &self.text[..before],
                        &self.text[end..]
                    ),
                    -(neighbour.len() as isize + 1),
                )
            }
        };
        self.remember(Edit::Other);
        self.text = text;
        let shift = |at: usize| (at as isize + delta) as usize;
        for caret in &mut self.carets {
            caret.at = shift(caret.at);
            caret.anchor = caret.anchor.map(shift);
        }
        self.normalise();
        true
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
