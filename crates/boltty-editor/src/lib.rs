//! The editing core of Boltty's code editor, without gpui: a buffer (`boltty_edit::Document`), several selections,
//! grouped undo, VS Code's keys, line operations, comments, brackets, find and replace, and the clipboard. The gpui
//! pane draws an [`Editor`] and feeds it keys; the gates drive it the same way.
//!
//! Every position here is a character index into the text. Selections are kept sorted and merged. An edit made at
//! several selections at once is one undo step, and typed characters join one step until a pause, a move or a new
//! word, as in VS Code.

mod clock;
mod faults;
mod find;
pub mod folds;
mod language;

use std::{ops::Range, path::Path, time::Duration};

use boltty_edit::{Document, Open, Rope, TextEdit, with_line_ends};
use boltty_syntax::Syntax;

pub use clock::Clock;
pub use find::{FindCount, FindQuery, MAX_COUNT};
pub use language::Language;

/// One selection: `anchor` stays, `head` is the cursor. Equal ends are a plain cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sel {
    anchor: usize,
    head: usize,
}

impl Sel {
    fn cursor(at: usize) -> Self {
        Self {
            anchor: at,
            head: at,
        }
    }

    fn start(self) -> usize {
        self.anchor.min(self.head)
    }

    fn end(self) -> usize {
        self.anchor.max(self.head)
    }

    fn is_empty(self) -> bool {
        self.anchor == self.head
    }
}

/// The editor's settings that change how keys behave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub tab_size: usize,
    pub insert_spaces: bool,
    pub auto_close: bool,
    /// Typed characters closer together than this join one undo step.
    pub undo_group: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            tab_size: 4,
            insert_spaces: true,
            auto_close: true,
            undo_group: Duration::from_millis(1000),
        }
    }
}

/// One replacement, in characters, before any of its transaction is applied.
struct Edit {
    range: Range<usize>,
    text: String,
}

/// One applied replacement, as undo needs it: where it started (in the text before its transaction) and what it
/// took out and put in.
struct Applied {
    start: usize,
    removed: String,
    removed_len: usize,
    inserted: String,
    inserted_len: usize,
}

/// One transaction: its replacements, ascending, and the selections before and after.
struct Step {
    changes: Vec<Applied>,
    before: Vec<Sel>,
    after: Vec<Sel>,
}

/// What made a transaction, for undo grouping.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Typing(char),
    Other,
}

/// The last typed character and when, while typing may still join the same undo step.
#[derive(Clone, Copy)]
struct Typing {
    at: Duration,
    word: bool,
}

/// What a cut or copy left: the text, its pieces (one per selection), and whether it was whole lines.
#[derive(Default)]
struct Clip {
    text: String,
    pieces: Vec<String>,
    lines: bool,
}

/// The editing core for one buffer.
pub struct Editor {
    doc: Document,
    language: Language,
    clock: Clock,
    options: Options,
    sels: Vec<Sel>,
    /// Undo groups, oldest first, each with the id the buffer's state has after it.
    history: Vec<(u64, Vec<Step>)>,
    future: Vec<(u64, Vec<Step>)>,
    next_id: u64,
    /// The state's id when the file was last saved (0: as opened).
    saved: u64,
    /// How many lines the view shows, for Page Up and Page Down.
    view_lines: usize,
    typing: Option<Typing>,
    clip: Clip,
    newline: &'static str,
    /// The column cursors added above and below aim for, kept while they are added one after another.
    goal: Option<usize>,
    /// True while Ctrl+D adds matches of a word it selected itself: whole words and exact case.
    word_search: bool,
    /// The selections before each added cursor, for Ctrl+U.
    cursor_undo: Vec<Vec<Sel>>,
    /// A Ctrl+K chord waiting for its second key.
    chord: bool,
    /// The tree for structure (indent, structural selection), made when first asked for and kept up to date with the
    /// edits since; None for plain text or a file too big to parse.
    structure: Option<Syntax>,
    /// Edits not yet replayed into `structure`, and edits not yet taken by the pane.
    unparsed: Vec<TextEdit>,
    untaken: Vec<TextEdit>,
    /// The selections before each structural grow, for Shift+Alt+Left.
    grown: Vec<Vec<Sel>>,
    /// +1 for every change to the text (typing, undo, redo, edits from outside), for whoever mirrors the text.
    changes: u64,
}

/// Commands the command palette runs, by their names.
pub const COMMANDS: &[&str] = &[
    "Editor: Delete line",
    "Editor: Insert line above",
    "Editor: Insert line below",
    "Editor: Toggle line comment",
    "Editor: Toggle block comment",
    "Editor: Select all",
    "Editor: Select all occurrences",
    "Editor: Undo",
    "Editor: Redo",
];

impl Editor {
    /// An editor on `text`, with no file behind it.
    pub fn from_text(text: &str, language: Language, clock: Clock) -> Self {
        Self::with_document(Document::from_text(text), language, clock)
    }

    /// An editor on the file at `path`, its language from the file name. The file must be UTF-8.
    pub fn open(path: impl AsRef<Path>, clock: Clock) -> boltty_edit::Result<Self> {
        let language = Language::from_path(path.as_ref());
        Ok(Self::with_document(Document::open(path)?, language, clock))
    }

    /// As `open`, with `options` deciding what happens to a file that is not UTF-8.
    pub fn open_with(
        path: impl AsRef<Path>,
        options: Open,
        clock: Clock,
    ) -> boltty_edit::Result<Self> {
        let language = Language::from_path(path.as_ref());
        Ok(Self::with_document(
            Document::open_with(path, options)?,
            language,
            clock,
        ))
    }

    fn with_document(doc: Document, language: Language, clock: Clock) -> Self {
        let newline = newline_of(doc.rope());
        Self {
            doc,
            language,
            clock,
            options: Options::default(),
            sels: vec![Sel::cursor(0)],
            history: Vec::new(),
            future: Vec::new(),
            next_id: 1,
            saved: 0,
            view_lines: 30,
            typing: None,
            clip: Clip::default(),
            newline,
            goal: None,
            word_search: false,
            cursor_undo: Vec::new(),
            chord: false,
            structure: None,
            unparsed: Vec::new(),
            untaken: Vec::new(),
            grown: Vec::new(),
            changes: 0,
        }
    }

    pub fn set_options(&mut self, options: Options) {
        self.options = options;
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// The buffer, for drawing and for the language server.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Makes the file read-only: no key changes it and Save writes nothing.
    pub fn set_read_only(&mut self) {
        self.doc.set_read_only();
    }

    /// Puts a single cursor at `line` and `column`, both from 1 as printed in `path:line:column`, each clamped to
    /// the text (a column past the line's end lands at its end).
    pub fn go_to(&mut self, line: usize, column: usize) {
        let rope = self.doc.rope();
        let line = line.clamp(1, rope.len_lines()) - 1;
        let start = rope.line_to_char(line);
        let length = self.doc.line(line).map_or(0, |slice| {
            let text = slice.to_string();
            text.trim_end_matches(['\n', '\r']).chars().count()
        });
        let at = start + (column.max(1) - 1).min(length);
        self.set_selections(&[(at, at)]);
    }

    /// The whole text as one string; a full copy after each change, for small buffers and tests.
    pub fn text(&self) -> &str {
        self.doc.text()
    }

    /// Saves the file. Typing after a save starts a new undo step, so undoing back to here reads as saved.
    pub fn save(&mut self) -> boltty_edit::Result<()> {
        self.doc.save()?;
        self.saved = self.state();
        self.typing = None;
        Ok(())
    }

    // ----- review of an agent's change -----

    /// Proposes `replacement` for the bytes `range` of the text as it is now, as a hunk under review: nothing in the
    /// text, the selections or the file changes. The hunk's range follows later edits, and one that overlaps it makes
    /// the hunk stale.
    pub fn propose(&mut self, range: Range<usize>, replacement: &str) -> boltty_edit::Result<u64> {
        self.drain_edits();
        self.doc.propose(range, replacement)
    }

    /// The hunks under review, in the order they were proposed, with their states.
    pub fn hunks(&self) -> &[boltty_edit::Hunk] {
        self.doc.hunks()
    }

    /// Decides pending hunk `id`: accepted or rejected. With `apply` its replacement goes into the text as one undo
    /// step, the cursor after it; without, the text stays. False when the hunk is not pending or the file is
    /// read-only, and then nothing is decided.
    pub fn decide(&mut self, id: u64, accepted: bool, apply: bool) -> bool {
        if self.doc.read_only() {
            return false;
        }
        let Some(hunk) = self
            .doc
            .hunks()
            .iter()
            .find(|hunk| hunk.id == id && hunk.state == boltty_edit::HunkState::Pending)
            .cloned()
        else {
            return false;
        };
        let rope = self.doc.rope();
        if hunk.range.end > rope.len_bytes() {
            return false;
        }
        let start = rope.byte_to_char(hunk.range.start);
        let end = rope.byte_to_char(hunk.range.end);
        if self.doc.settle(id, accepted).is_err() {
            return false;
        }
        if apply {
            let caret = start + hunk.replacement.chars().count();
            self.typing = None;
            self.commit(
                vec![Edit {
                    range: start..end,
                    text: hunk.replacement,
                }],
                vec![Sel::cursor(caret)],
                Kind::Other,
            );
        }
        true
    }

    /// Replaces the byte ranges `edits` (ascending, not overlapping) with their texts as one undo step, the cursor at
    /// the first one's start: the gutter's revert of git marks. False on a read-only file or a range off the text.
    pub fn replace_bytes(&mut self, edits: &[(Range<usize>, String)]) -> bool {
        if self.doc.read_only() || edits.is_empty() {
            return false;
        }
        let rope = self.doc.rope();
        if edits.iter().any(|(range, _)| range.end > rope.len_bytes() || range.start > range.end) {
            return false;
        }
        let edits: Vec<Edit> = edits
            .iter()
            .map(|(range, text)| Edit {
                range: rope.byte_to_char(range.start)..rope.byte_to_char(range.end),
                text: text.clone(),
            })
            .collect();
        let caret = edits[0].range.start;
        self.drain_edits();
        self.typing = None;
        self.commit(edits, vec![Sel::cursor(caret)], Kind::Other)
    }

    /// Makes the whole text `text` as one undo step that touches only what differs, so an undo goes back to the text
    /// before in one go. True when the text is `text` now; false on a read-only file with another text.
    pub fn overlay(&mut self, text: &str) -> bool {
        let old = self.doc.text();
        if old == text {
            return true;
        }
        let mut start = old.bytes().zip(text.bytes()).take_while(|(a, b)| a == b).count();
        while !old.is_char_boundary(start) || !text.is_char_boundary(start) {
            start -= 1;
        }
        let most = old.len().min(text.len()) - start;
        let mut tail = old.bytes().rev().zip(text.bytes().rev()).take(most).take_while(|(a, b)| a == b).count();
        while !old.is_char_boundary(old.len() - tail) || !text.is_char_boundary(text.len() - tail) {
            tail -= 1;
        }
        let edit = (start..old.len() - tail, text[start..text.len() - tail].to_owned());
        self.replace_bytes(&[edit])
    }

    /// The file on disk is not what this text began from: a save asks first, as when the file changes meanwhile.
    pub fn latch_disk_change(&mut self) {
        self.doc.latch_conflict();
    }

    /// Whether the file on disk changed since it was opened or saved (the check is latched: true until a reload).
    pub fn disk_changed(&mut self) -> bool {
        self.doc.refresh().map_or(true, |same| !same)
    }

    /// Reads the file at `path` again with `options`, as if just opened: the text, a clean state, no undo history,
    /// no hunks, the cursor kept where it was (clamped to the new text).
    pub fn reload(&mut self, path: impl AsRef<Path>, options: Open) -> boltty_edit::Result<()> {
        let doc = Document::open_with(path, options)?;
        let cursor = self.primary().min(doc.rope().len_chars());
        let read_only = self.doc.read_only();
        let mut fresh = Self::with_document(doc, self.language, self.clock.clone());
        fresh.options = self.options.clone();
        fresh.view_lines = self.view_lines;
        fresh.clip = std::mem::take(&mut self.clip);
        if read_only {
            fresh.doc.set_read_only();
        }
        fresh.sels = vec![Sel::cursor(cursor)];
        *self = fresh;
        Ok(())
    }

    /// Whether the text differs from the file as last saved (or opened): undoing back to it counts as no change.
    pub fn dirty(&self) -> bool {
        self.state() != self.saved
    }

    /// The id of the buffer's state: the newest undo group's, 0 for the text as opened.
    fn state(&self) -> u64 {
        self.history.last().map_or(0, |(id, _)| *id)
    }

    /// Tells the editor how many lines the view shows, for Page Up and Page Down.
    pub fn set_view_lines(&mut self, lines: usize) {
        self.view_lines = lines.max(1);
    }

    /// Whether a Ctrl+K chord waits for its second key, which the caller takes instead (the pane's fold chords).
    pub fn take_chord(&mut self) -> bool {
        std::mem::take(&mut self.chord)
    }

    /// The buffer's changes since the last call, oldest first, for a syntax tree to replay.
    pub fn take_edits(&mut self) -> Vec<TextEdit> {
        self.drain_edits();
        std::mem::take(&mut self.untaken)
    }

    /// The file's line break: `"\r\n"` when its first line ends with one, else `"\n"`.
    pub fn text_newline(&self) -> &'static str {
        self.newline
    }

    /// The newest selection's cursor, which the view keeps in sight.
    pub fn primary(&self) -> usize {
        self.sels[self.sels.len() - 1].head
    }

    /// Committed text from the keyboard or an input method, typed as its keys would be.
    pub fn insert_text(&mut self, text: &str) {
        self.type_text(text);
    }

    /// The selections as (anchor, head), sorted by position.
    pub fn selections(&self) -> Vec<(usize, usize)> {
        self.sels.iter().map(|s| (s.anchor, s.head)).collect()
    }

    /// Sets the selections; positions past the end are clamped.
    pub fn set_selections(&mut self, selections: &[(usize, usize)]) {
        let len = self.len();
        let sels = selections
            .iter()
            .map(|&(anchor, head)| Sel {
                anchor: anchor.min(len),
                head: head.min(len),
            })
            .collect();
        self.sels = normalized(sels);
        self.after_move();
    }

    /// The text the last cut or copy put on the clipboard.
    pub fn clipboard(&self) -> &str {
        &self.clip.text
    }

    /// Puts text on the editor's clipboard, as a paste from elsewhere brings it, with the file's own line ends.
    pub fn set_clipboard(&mut self, text: &str) {
        self.clip = Clip {
            text: with_line_ends(text, self.newline).into_owned(),
            pieces: Vec::new(),
            lines: false,
        };
    }

    /// Types characters as their keys would, one key each.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            if c == '\n' {
                self.enter();
            } else {
                self.type_char(c);
            }
        }
    }

    /// Presses a key, written as VS Code's Linux key names in lower case joined by `+` ("ctrl+shift+alt+down").
    /// Returns whether the editor took it; a key that stays Boltty's (or that the editor does not know) returns
    /// false and changes nothing.
    pub fn key(&mut self, key: &str) -> bool {
        let chord = Chord::parse(key);
        if std::mem::take(&mut self.chord) {
            return self.second_key(&chord);
        }
        let Chord {
            ctrl,
            shift,
            alt,
            key,
        } = chord;
        match (ctrl, shift, alt, key.as_str()) {
            // Moves, with Shift extending the selection.
            (false, s, false, "left") => self.move_to(s, |ed, sel| {
                if !s && !sel.is_empty() {
                    sel.start()
                } else {
                    ed.prev_char(sel.head)
                }
            }),
            (false, s, false, "right") => self.move_to(s, |ed, sel| {
                if !s && !sel.is_empty() {
                    sel.end()
                } else {
                    ed.next_char(sel.head)
                }
            }),
            (false, s, false, "up") => self.move_to(s, |ed, sel| ed.vertical(sel.head, -1)),
            (false, s, false, "down") => self.move_to(s, |ed, sel| ed.vertical(sel.head, 1)),
            (false, true, true, "right") => self.grow_selection(),
            (false, true, true, "left") => self.shrink_selection(),
            (false, s, false, "pageup") => {
                let by = -(self.view_lines as isize);
                self.move_to(s, move |ed, sel| ed.vertical(sel.head, by))
            }
            (false, s, false, "pagedown") => {
                let by = self.view_lines as isize;
                self.move_to(s, move |ed, sel| ed.vertical(sel.head, by))
            }
            (false, s, false, "home") => self.move_to(s, |ed, sel| ed.smart_home(sel.head)),
            (false, s, false, "end") => {
                self.move_to(s, |ed, sel| ed.line_end(ed.line_of(sel.head)))
            }
            (true, s, false, "left") => self.move_to(s, |ed, sel| ed.word_left(sel.head)),
            (true, s, false, "right") => self.move_to(s, |ed, sel| ed.word_right(sel.head)),
            (true, s, false, "home") => self.move_to(s, |_, _| 0),
            (true, s, false, "end") => self.move_to(s, |ed, _| ed.len()),
            (false, false, false, "escape") => self.collapse(),
            // Several cursors.
            (true, false, false, "d") => self.add_next_match(),
            (true, true, false, "l") => self.select_all_matches(),
            (false, true, true, "up") => self.add_cursor(-1),
            (false, true, true, "down") => self.add_cursor(1),
            (true, false, false, "u") => self.undo_cursor(),
            (true, false, false, "l") => self.select_lines(),
            (true, false, false, "a") => self.select_all(),
            // Text.
            (false, false, false, "backspace") => self.backspace(),
            (false, false, false, "delete") => self.delete(),
            (true, false, false, "backspace") => self.delete_word(false),
            (true, false, false, "delete") => self.delete_word(true),
            (false, false, false, "enter") => self.enter(),
            (true, false, false, "enter") => self.insert_line(true),
            (false, false, false, "tab") => self.tab(),
            (false, true, false, "tab") => self.indent_lines(false),
            (true, false, false, "]") => self.indent_lines(true),
            (true, false, false, "[") => self.indent_lines(false),
            (false, false, true, "up") => self.move_lines(-1),
            (false, false, true, "down") => self.move_lines(1),
            (true, true, true, "up") => self.copy_lines(-1),
            (true, true, true, "down") => self.copy_lines(1),
            (true, false, false, "/") => self.toggle_line_comment(),
            // Clipboard and history.
            (true, false, false, "x") => self.cut(),
            (true, false, false, "c") => self.copy(),
            (true, false, false, "v") => self.paste(),
            (true, false, false, "z") => self.undo(),
            (true, true, false, "z") | (true, false, false, "y") => self.redo(),
            (true, false, false, "k") => {
                self.chord = true;
                true
            }
            _ => false,
        }
    }

    /// The second key of a Ctrl+K chord.
    fn second_key(&mut self, chord: &Chord) -> bool {
        match (chord.ctrl, chord.shift, chord.alt, chord.key.as_str()) {
            (true, false, false, "d") => self.skip_match(),
            _ => false,
        }
    }

    /// Runs a command palette action by its name (see [`COMMANDS`]).
    pub fn run(&mut self, command: &str) -> Result<(), String> {
        match command {
            "Editor: Delete line" => self.delete_lines(),
            "Editor: Insert line above" => self.insert_line(false),
            "Editor: Insert line below" => self.insert_line(true),
            "Editor: Toggle line comment" => self.toggle_line_comment(),
            "Editor: Toggle block comment" => self.toggle_block_comment(),
            "Editor: Select all" => self.select_all(),
            "Editor: Select all occurrences" => self.select_all_matches(),
            "Editor: Undo" => self.undo(),
            "Editor: Redo" => self.redo(),
            _ => return Err(format!("no command named {command:?}")),
        };
        Ok(())
    }

    // ----- find and replace -----

    /// Counts the matches of `query`, at most 10,000; the error is the text shown under the field.
    pub fn find(&self, query: &FindQuery) -> Result<FindCount, String> {
        let finder = find::Finder::new(query)?;
        let mut count = 0;
        for (start, end) in self.search_ranges(query) {
            count += finder
                .matches(&self.text()[start..end], MAX_COUNT + 1 - count)
                .len();
            if count > MAX_COUNT {
                break;
            }
        }
        Ok(FindCount {
            count: count.min(MAX_COUNT),
            capped: count > MAX_COUNT,
        })
    }

    /// Replaces every match of `query` with `replacement` as one undo step, and says how many it replaced.
    pub fn replace_all(&mut self, query: &FindQuery, replacement: &str) -> Result<usize, String> {
        let finder = find::Finder::new(query)?;
        let mut edits = Vec::new();
        {
            let text = self.text();
            let rope = self.doc.rope();
            for (start, end) in self.search_ranges(query) {
                let part = &text[start..end];
                for (a, b) in finder.matches(part, usize::MAX) {
                    let text = finder.replacement(part, (a, b), replacement);
                    edits.push(Edit {
                        range: rope.byte_to_char(start + a)..rope.byte_to_char(start + b),
                        text,
                    });
                }
            }
        }
        let count = edits.len();
        if count > 0 {
            let after = self.mapped(&edits);
            self.commit(edits, after, Kind::Other);
        }
        Ok(count)
    }

    /// The matches of `query` that lie inside `range` (characters), as character ranges, at most 10,000: for
    /// shading the matches on screen.
    pub fn find_matches(
        &self,
        query: &FindQuery,
        range: Range<usize>,
    ) -> Result<Vec<(usize, usize)>, String> {
        let finder = find::Finder::new(query)?;
        let rope = self.rope();
        let end = range.end.min(self.len());
        let start = range.start.min(end);
        let (from, to) = (rope.char_to_byte(start), rope.char_to_byte(end));
        Ok(finder
            .matches(&self.text()[from..to], MAX_COUNT)
            .into_iter()
            .map(|(a, b)| (rope.byte_to_char(from + a), rope.byte_to_char(from + b)))
            .collect())
    }

    /// Selects the next match after the newest selection (or the one before it), going round the text's end.
    /// False when there is none.
    pub fn find_next(&mut self, query: &FindQuery, forward: bool) -> Result<bool, String> {
        let finder = find::Finder::new(query)?;
        let newest = self.sels[self.sels.len() - 1];
        let text = self.text();
        let rope = self.rope();
        let found = if forward {
            let after = rope.char_to_byte(newest.end());
            finder
                .matches(&text[after..], 1)
                .first()
                .map(|&(a, b)| (after + a, after + b))
                .or_else(|| finder.matches(text, 1).first().copied())
        } else {
            let before = rope.char_to_byte(newest.start());
            finder
                .matches(&text[..before], usize::MAX)
                .last()
                .copied()
                .or_else(|| finder.matches(text, usize::MAX).last().copied())
        };
        let Some((a, b)) = found else {
            return Ok(false);
        };
        let (a, b) = (rope.byte_to_char(a), rope.byte_to_char(b));
        self.sels = vec![Sel { anchor: a, head: b }];
        self.after_move();
        Ok(true)
    }

    /// Replaces the newest selection when it is exactly a match (one undo step), then selects the next match.
    /// False when there is no match left.
    pub fn replace_next(&mut self, query: &FindQuery, replacement: &str) -> Result<bool, String> {
        let finder = find::Finder::new(query)?;
        let newest = self.sels[self.sels.len() - 1];
        if !newest.is_empty() {
            let rope = self.rope();
            let (from, to) = (
                rope.char_to_byte(newest.start()),
                rope.char_to_byte(newest.end()),
            );
            let text = self.text();
            let exact = finder
                .matches(&text[from..], 1)
                .first()
                .is_some_and(|&(a, b)| a == 0 && from + b == to);
            if exact {
                let new = finder.replacement(&text[from..], (0, to - from), replacement);
                let caret = newest.start() + new.chars().count();
                let edit = Edit {
                    range: newest.start()..newest.end(),
                    text: new,
                };
                self.commit(vec![edit], vec![Sel::cursor(caret)], Kind::Other);
            }
        }
        self.find_next(query, true)
    }

    /// The byte ranges a query searches: the selections with `in_selection`, else the whole text.
    fn search_ranges(&self, query: &FindQuery) -> Vec<(usize, usize)> {
        let rope = self.doc.rope();
        if query.in_selection && self.sels.iter().any(|s| !s.is_empty()) {
            self.sels
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| (rope.char_to_byte(s.start()), rope.char_to_byte(s.end())))
                .collect()
        } else {
            vec![(0, rope.len_bytes())]
        }
    }

    // ----- the buffer's geometry -----

    fn rope(&self) -> &Rope {
        self.doc.rope()
    }

    fn len(&self) -> usize {
        self.rope().len_chars()
    }

    fn char_at(&self, at: usize) -> Option<char> {
        (at < self.len()).then(|| self.rope().char(at))
    }

    fn line_of(&self, at: usize) -> usize {
        self.rope().char_to_line(at)
    }

    fn line_start(&self, line: usize) -> usize {
        self.rope().line_to_char(line)
    }

    fn line_count(&self) -> usize {
        self.rope().len_lines()
    }

    /// The end of a line's content: before its LF, and before a CR that precedes it.
    fn line_end(&self, line: usize) -> usize {
        if line + 1 >= self.line_count() {
            return self.len();
        }
        let mut end = self.line_start(line + 1) - 1;
        if end > self.line_start(line) && self.char_at(end - 1) == Some('\r') {
            end -= 1;
        }
        end
    }

    /// The start of the next line, or the end of the text for the last.
    fn next_line_start(&self, line: usize) -> usize {
        if line + 1 < self.line_count() {
            self.line_start(line + 1)
        } else {
            self.len()
        }
    }

    fn line_text(&self, line: usize) -> String {
        self.rope()
            .slice(self.line_start(line)..self.line_end(line))
            .to_string()
    }

    fn slice(&self, range: Range<usize>) -> String {
        self.rope().slice(range).to_string()
    }

    /// The leading spaces and tabs of a line.
    fn indent_of(&self, line: usize) -> String {
        self.line_text(line)
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect()
    }

    fn column(&self, at: usize) -> usize {
        at - self.line_start(self.line_of(at))
    }

    fn prev_char(&self, at: usize) -> usize {
        if at >= 2 && self.char_at(at - 1) == Some('\n') && self.char_at(at - 2) == Some('\r') {
            at - 2
        } else {
            at.saturating_sub(1)
        }
    }

    fn next_char(&self, at: usize) -> usize {
        if self.char_at(at) == Some('\r') && self.char_at(at + 1) == Some('\n') {
            at + 2
        } else {
            (at + 1).min(self.len())
        }
    }

    fn vertical(&self, at: usize, by: isize) -> usize {
        let line = self.line_of(at);
        let last = self.line_count() - 1;
        let target = match line.checked_add_signed(by) {
            Some(target) if target <= last => target,
            // A page past either end stops on the first or last line; one line past it goes to its start or end.
            _ if by.abs() > 1 => {
                if by < 0 {
                    0
                } else {
                    last
                }
            }
            _ => return if by < 0 { 0 } else { self.len() },
        };
        let column = self.goal.unwrap_or_else(|| self.column(at));
        (self.line_start(target) + column).min(self.line_end(target))
    }

    fn smart_home(&self, at: usize) -> usize {
        let line = self.line_of(at);
        let first = self.line_start(line) + self.indent_of(line).chars().count();
        if at == first {
            self.line_start(line)
        } else {
            first
        }
    }

    fn word_left(&self, at: usize) -> usize {
        let mut at = at;
        while at > 0 && self.char_at(at - 1).is_some_and(char::is_whitespace) {
            at -= 1;
        }
        let word = self.char_at(at.wrapping_sub(1)).is_some_and(is_word);
        while at > 0
            && self
                .char_at(at - 1)
                .is_some_and(|c| !c.is_whitespace() && is_word(c) == word)
        {
            at -= 1;
        }
        at
    }

    fn word_right(&self, at: usize) -> usize {
        let mut at = at;
        while self.char_at(at).is_some_and(char::is_whitespace) {
            at += 1;
        }
        let word = self.char_at(at).is_some_and(is_word);
        while self
            .char_at(at)
            .is_some_and(|c| !c.is_whitespace() && is_word(c) == word)
        {
            at += 1;
        }
        at
    }

    /// The word around `at`, if the cursor touches one.
    fn word_at(&self, at: usize) -> Option<Range<usize>> {
        let mut start = at;
        while start > 0 && self.char_at(start - 1).is_some_and(is_word) {
            start -= 1;
        }
        let mut end = at;
        while self.char_at(end).is_some_and(is_word) {
            end += 1;
        }
        (start < end).then_some(start..end)
    }

    /// The lines a selection covers; a selection that ends at the start of a later line leaves that line out.
    fn lines_of(&self, sel: Sel) -> Range<usize> {
        let first = self.line_of(sel.start());
        let mut last = self.line_of(sel.end());
        if !sel.is_empty() && last > first && self.column(sel.end()) == 0 {
            last -= 1;
        }
        first..last + 1
    }

    /// Every selection's lines, merged where they touch, ascending.
    fn line_blocks(&self) -> Vec<Range<usize>> {
        let mut blocks: Vec<Range<usize>> = Vec::new();
        for sel in &self.sels {
            let lines = self.lines_of(*sel);
            match blocks.last_mut() {
                Some(last) if lines.start <= last.end => last.end = last.end.max(lines.end),
                _ => blocks.push(lines),
            }
        }
        blocks
    }

    fn indent_unit(&self) -> String {
        if self.options.insert_spaces {
            " ".repeat(self.options.tab_size.max(1))
        } else {
            "\t".to_owned()
        }
    }

    // ----- transactions and history -----

    /// Applies `edits` (ascending, not overlapping) as one transaction, then sets the selections to `after`.
    fn commit(&mut self, edits: Vec<Edit>, after: Vec<Sel>, kind: Kind) -> bool {
        if self.doc.read_only() {
            return false;
        }
        let before = self.sels.clone();
        let mut changes = Vec::with_capacity(edits.len());
        for edit in edits.iter().rev() {
            let removed = self.slice(edit.range.clone());
            self.replace_chars(edit.range.clone(), &edit.text);
            changes.push(Applied {
                start: edit.range.start,
                removed_len: edit.range.len(),
                removed,
                inserted_len: edit.text.chars().count(),
                inserted: edit.text.clone(),
            });
        }
        changes.reverse();
        self.sels = normalized(after);
        self.future.clear();
        let now = self.clock.now();
        let steps = if faults::on("multi-two-steps")
            && matches!(kind, Kind::Typing(_))
            && changes.len() > 1
        {
            // The planted fault: each cursor's part of a typed edit is its own undo step, the last cursor's first.
            changes
                .into_iter()
                .rev()
                .map(|change| {
                    vec![Step {
                        changes: vec![change],
                        before: before.clone(),
                        after: self.sels.clone(),
                    }]
                })
                .collect()
        } else {
            vec![vec![Step {
                changes,
                before,
                after: self.sels.clone(),
            }]]
        };
        for group in steps {
            let joins = match (kind, self.typing) {
                (Kind::Typing(c), Some(last)) => {
                    !faults::on("undo-per-key")
                        && now.saturating_sub(last.at) < self.options.undo_group
                        && !(is_word(c) && !last.word)
                }
                _ => false,
            };
            match self.history.last_mut() {
                Some((_, last)) if joins => last.extend(group),
                _ => {
                    self.history.push((self.next_id, group));
                    self.next_id += 1;
                }
            }
        }
        self.typing = match kind {
            Kind::Typing(c) => Some(Typing {
                at: now,
                word: is_word(c),
            }),
            Kind::Other => None,
        };
        self.goal = None;
        self.grown.clear();
        true
    }

    /// Replaces a range of characters in the document.
    fn replace_chars(&mut self, range: Range<usize>, text: &str) {
        let rope = self.doc.rope();
        let bytes = rope.char_to_byte(range.start)..rope.char_to_byte(range.end);
        // Character indices from the rope are always boundaries, and a read-only document never gets here.
        let _ = self.doc.apply(bytes, text);
        self.changes += 1;
    }

    /// How many changes the text has had since the file was opened: a mirror of the text (a language server's copy)
    /// is up to date while this stays the same.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Where each selection lands when `edits` are applied: positions after a change move by its length change, and
    /// a position inside a replaced range goes to its start.
    fn mapped(&self, edits: &[Edit]) -> Vec<Sel> {
        let map = |at: usize| {
            let mut shift: isize = 0;
            for edit in edits {
                if edit.range.end <= at && !(edit.range.is_empty() && edit.range.start == at) {
                    shift += edit.text.chars().count() as isize - edit.range.len() as isize;
                } else if edit.range.start < at {
                    return (edit.range.start as isize + shift) as usize;
                }
            }
            (at as isize + shift) as usize
        };
        self.sels
            .iter()
            .map(|s| Sel {
                anchor: map(s.anchor),
                head: map(s.head),
            })
            .collect()
    }

    fn undo(&mut self) -> bool {
        let Some((id, group)) = self.history.pop() else {
            return false;
        };
        for step in group.iter().rev() {
            let mut shift: isize = 0;
            let mut spans = Vec::with_capacity(step.changes.len());
            for change in &step.changes {
                let start = (change.start as isize + shift) as usize;
                spans.push(start..start + change.inserted_len);
                shift += change.inserted_len as isize - change.removed_len as isize;
            }
            for (change, span) in step.changes.iter().zip(spans).rev() {
                self.replace_chars(span, &change.removed);
            }
        }
        self.sels = group[0].before.clone();
        self.future.push((id, group));
        self.typing = None;
        true
    }

    fn redo(&mut self) -> bool {
        let Some((id, group)) = self.future.pop() else {
            return false;
        };
        for step in &group {
            for change in step.changes.iter().rev() {
                self.replace_chars(
                    change.start..change.start + change.removed_len,
                    &change.inserted,
                );
            }
        }
        self.sels = group[group.len() - 1].after.clone();
        self.history.push((id, group));
        self.typing = None;
        true
    }

    fn after_move(&mut self) {
        self.typing = None;
        self.goal = None;
        self.word_search = false;
        self.grown.clear();
    }

    // ----- structure -----

    /// Moves the document's new edits to the two that want them: the structure tree and the pane.
    fn drain_edits(&mut self) {
        let edits = self.doc.take_edits();
        if !edits.is_empty() {
            self.unparsed.extend(edits.iter().copied());
            self.untaken.extend(edits);
        }
    }

    /// The structure tree, brought up to date; None for a language without a grammar or a file too big.
    fn structure(&mut self) -> Option<&Syntax> {
        self.drain_edits();
        let language = self.language.syntax()?;
        if self.structure.is_none() {
            self.unparsed.clear();
            let syntax = Syntax::open(language, self.doc.text());
            self.structure = syntax.coloured().then_some(syntax);
        } else if !self.unparsed.is_empty() {
            let edits = std::mem::take(&mut self.unparsed);
            let text = self.doc.text().to_owned();
            if let Some(syntax) = &mut self.structure {
                syntax.edit(&edits, &text);
            }
        }
        self.structure.as_ref()
    }

    /// Shift+Alt+Right: the newest selection grows to the smallest syntax node that holds more than it.
    fn grow_selection(&mut self) -> bool {
        let newest = self.sels[self.sels.len() - 1];
        let rope = self.doc.rope().clone();
        let bytes = rope.char_to_byte(newest.start())..rope.char_to_byte(newest.end());
        let Some(syntax) = self.structure() else {
            return true;
        };
        let Some(mut grown) = syntax.grow(bytes) else {
            return true;
        };
        if faults::on("grow-skips") {
            // The planted fault: each step goes two nodes up.
            if let Some(further) = syntax.grow(grown.clone()) {
                grown = further;
            }
        }
        let before = self.sels.clone();
        self.sels = vec![Sel {
            anchor: rope.byte_to_char(grown.start),
            head: rope.byte_to_char(grown.end),
        }];
        self.typing = None;
        self.grown.push(before);
        true
    }

    /// Shift+Alt+Left: back to the selection before the last grow.
    fn shrink_selection(&mut self) -> bool {
        if let Some(before) = self.grown.pop() {
            self.sels = before;
            self.typing = None;
        }
        true
    }

    // ----- moves and selections -----

    fn move_to(&mut self, extend: bool, to: impl Fn(&Self, Sel) -> usize) -> bool {
        let sels = self
            .sels
            .iter()
            .map(|&sel| {
                let head = to(self, sel);
                Sel {
                    anchor: if extend { sel.anchor } else { head },
                    head,
                }
            })
            .collect();
        self.sels = normalized(sels);
        self.after_move();
        true
    }

    fn collapse(&mut self) -> bool {
        if let Some(last) = self.sels.last().copied() {
            self.sels = vec![Sel::cursor(last.head)];
        }
        self.after_move();
        true
    }

    fn select_all(&mut self) -> bool {
        self.sels = vec![Sel {
            anchor: 0,
            head: self.len(),
        }];
        self.after_move();
        true
    }

    fn select_lines(&mut self) -> bool {
        let sels = self
            .sels
            .iter()
            .map(|&sel| {
                let lines = self.lines_of(sel);
                Sel {
                    anchor: self.line_start(lines.start),
                    head: self.next_line_start(lines.end - 1),
                }
            })
            .collect();
        self.sels = normalized(sels);
        self.after_move();
        true
    }

    fn add_cursor(&mut self, by: isize) -> bool {
        let edge = if by < 0 {
            self.sels[0]
        } else {
            self.sels[self.sels.len() - 1]
        };
        let line = self.line_of(edge.head);
        let column = edge.head - self.line_start(line);
        let goal = *self.goal.get_or_insert(column);
        let Some(target) = line
            .checked_add_signed(by)
            .filter(|l| *l < self.line_count())
        else {
            return true;
        };
        let room = self.line_end(target) - self.line_start(target);
        self.cursor_undo.push(self.sels.clone());
        if goal > room && faults::on("column-skips-short") {
            // The planted fault: a line shorter than the column gets no cursor.
            return true;
        }
        let at = self.line_start(target) + goal.min(room);
        let mut sels = self.sels.clone();
        sels.push(Sel::cursor(at));
        self.sels = normalized(sels);
        self.typing = None;
        true
    }

    fn undo_cursor(&mut self) -> bool {
        if let Some(sels) = self.cursor_undo.pop() {
            self.sels = sels;
        }
        self.typing = None;
        true
    }

    /// Ctrl+D: selects the word under an empty cursor, else adds the next match of the newest selection.
    fn add_next_match(&mut self) -> bool {
        let newest = self.sels[self.sels.len() - 1];
        if self.sels.len() == 1 && newest.is_empty() {
            if let Some(word) = self.word_at(newest.head) {
                self.sels = vec![Sel {
                    anchor: word.start,
                    head: word.end,
                }];
                self.word_search = true;
            }
            self.typing = None;
            return true;
        }
        if let Some(found) = self.next_match(newest) {
            self.cursor_undo.push(self.sels.clone());
            let mut sels = self.sels.clone();
            sels.push(found);
            self.sels = normalized(sels);
        }
        self.typing = None;
        true
    }

    /// Ctrl+K Ctrl+D: moves the newest selection on to the next match instead of adding one.
    fn skip_match(&mut self) -> bool {
        let newest = self.sels[self.sels.len() - 1];
        if let Some(found) = self.next_match(newest) {
            let mut sels = self.sels.clone();
            sels.pop();
            sels.push(found);
            self.sels = normalized(sels);
        }
        true
    }

    fn select_all_matches(&mut self) -> bool {
        let Some(first) = self.sels.first().copied() else {
            return false;
        };
        let range = if first.is_empty() {
            match self.word_at(first.head) {
                Some(word) => {
                    self.word_search = true;
                    word
                }
                None => return true,
            }
        } else {
            first.start()..first.end()
        };
        let needle = self.slice(range);
        let mut sels = Vec::new();
        let text = self.text();
        let rope = self.rope();
        let mut from = 0;
        while let Some(found) = text[from..].find(&needle) {
            let start = from + found;
            let end = start + needle.len();
            if !self.word_search || whole_word(text, start, end) {
                sels.push(Sel {
                    anchor: rope.byte_to_char(start),
                    head: rope.byte_to_char(end),
                });
            }
            from = end.max(start + 1);
        }
        if !sels.is_empty() {
            self.cursor_undo.push(self.sels.clone());
            self.sels = normalized(sels);
        }
        self.typing = None;
        true
    }

    /// The next occurrence of `sel`'s text after it, going round to the start, that is not selected already.
    fn next_match(&self, sel: Sel) -> Option<Sel> {
        if sel.is_empty() {
            return None;
        }
        let rope = self.rope();
        let text = self.text();
        let needle = self.slice(sel.start()..sel.end());
        let after = rope.char_to_byte(sel.end());
        let candidates = text[after..]
            .match_indices(&needle)
            .map(|(i, _)| after + i)
            .chain(text[..after].match_indices(&needle).map(|(i, _)| i));
        for start in candidates {
            let end = start + needle.len();
            if self.word_search && !whole_word(text, start, end) {
                continue;
            }
            let found = Sel {
                anchor: rope.byte_to_char(start),
                head: rope.byte_to_char(end),
            };
            if !self
                .sels
                .iter()
                .any(|s| s.start() == found.anchor && s.end() == found.head)
            {
                return Some(found);
            }
        }
        None
    }

    // ----- typing -----

    fn type_char(&mut self, c: char) {
        let closer = closing(c);
        let mut edits = Vec::new();
        let mut after = Vec::new();
        let mut shift: isize = 0;
        for &sel in &self.sels {
            let next = self.char_at(sel.end());
            let (edit, caret) = if sel.is_empty() && is_closer(c) && next == Some(c) {
                // Typing the closing bracket that is already there steps over it.
                (None, 1isize)
            } else if let Some(edit) = self.outdented(sel, c) {
                // A closing bracket typed alone on its line takes the line back one level.
                // The caret ends after the bracket, which the edit puts further left than the cursor was.
                let caret =
                    edit.text.chars().count() as isize - (sel.start() - edit.range.start) as isize;
                (Some(edit), caret)
            } else if let Some(close) = closer.filter(|_| {
                self.options.auto_close
                    && sel.is_empty()
                    && (faults::on("pair-always")
                        || next.is_none_or(|n| n.is_whitespace() || is_closer(n)))
                    && (!is_quote(c)
                        || !self.char_at(sel.head.wrapping_sub(1)).is_some_and(is_word))
            }) {
                (
                    Some(Edit {
                        range: sel.head..sel.head,
                        text: format!("{c}{close}"),
                    }),
                    1,
                )
            } else {
                (
                    Some(Edit {
                        range: sel.start()..sel.end(),
                        text: c.to_string(),
                    }),
                    1,
                )
            };
            let start = (sel.start() as isize + shift) as usize;
            if let Some(edit) = edit {
                shift += edit.text.chars().count() as isize - edit.range.len() as isize;
                edits.push(edit);
            }
            after.push(Sel::cursor((start as isize + caret) as usize));
        }
        if edits.is_empty() {
            self.sels = normalized(after);
            self.typing = None;
        } else {
            self.commit(edits, after, Kind::Typing(c));
        }
    }

    /// For a closing bracket typed on a line holding only indentation before the cursor: the edit that puts it one
    /// level further out.
    fn outdented(&self, sel: Sel, c: char) -> Option<Edit> {
        if !sel.is_empty() || !matches!(c, '}' | ')' | ']') {
            return None;
        }
        let line = self.line_of(sel.head);
        let start = self.line_start(line);
        let before = self.slice(start..sel.head);
        if before.is_empty() || !before.chars().all(|ch| ch == ' ' || ch == '\t') {
            return None;
        }
        let width = if before.starts_with('\t') {
            1
        } else {
            self.options.tab_size.max(1)
        };
        let keep: String = before
            .chars()
            .take(before.chars().count().saturating_sub(width))
            .collect();
        Some(Edit {
            range: start..sel.head,
            text: format!("{keep}{c}"),
        })
    }

    fn enter(&mut self) -> bool {
        let newline = if faults::on("newline-lf") {
            "\n"
        } else {
            self.newline
        };
        let unit = if faults::on("indent-none") {
            String::new()
        } else {
            self.indent_unit()
        };
        let colon_opens = self.language.colon_opens_block();
        self.each_cursor_edit(Kind::Other, |ed, sel| {
            let line = ed.line_of(sel.start());
            let indent = ed.indent_of(line);
            let indent: String = indent.chars().take(ed.column(sel.start())).collect();
            // One level more after a line that opens a block: a bracket, or a colon in Python and YAML.
            let before = ed.slice(ed.line_start(line)..sel.start());
            let before = before.trim_end();
            let opens = before.ends_with(['{', '(', '[']) || (colon_opens && before.ends_with(':'));
            let extra = if opens { unit.as_str() } else { "" };
            let text = format!("{newline}{indent}{extra}");
            let caret = text.chars().count();
            (sel.start()..sel.end(), text, caret)
        })
    }

    fn tab(&mut self) -> bool {
        if self
            .sels
            .iter()
            .any(|s| self.line_of(s.start()) != self.line_of(s.end()))
        {
            return self.indent_lines(true);
        }
        let unit = self.indent_unit();
        let size = self.options.tab_size.max(1);
        let spaces = self.options.insert_spaces;
        self.each_cursor_edit(Kind::Other, |ed, sel| {
            let text = if spaces {
                " ".repeat(size - ed.column(sel.start()) % size)
            } else {
                unit.clone()
            };
            let caret = text.chars().count();
            (sel.start()..sel.end(), text, caret)
        })
    }

    fn backspace(&mut self) -> bool {
        self.each_cursor_edit(Kind::Other, |ed, sel| {
            if !sel.is_empty() {
                return (sel.start()..sel.end(), String::new(), 0);
            }
            let at = sel.head;
            let before = ed.char_at(at.wrapping_sub(1));
            // An empty bracket pair goes as one.
            if before.and_then(closing) == ed.char_at(at) && before.and_then(closing).is_some() {
                return (at - 1..at + 1, String::new(), 0);
            }
            (ed.prev_char(at)..at, String::new(), 0)
        })
    }

    fn delete(&mut self) -> bool {
        self.each_cursor_edit(Kind::Other, |ed, sel| {
            if sel.is_empty() {
                (sel.head..ed.next_char(sel.head), String::new(), 0)
            } else {
                (sel.start()..sel.end(), String::new(), 0)
            }
        })
    }

    fn delete_word(&mut self, forward: bool) -> bool {
        self.each_cursor_edit(Kind::Other, |ed, sel| {
            if !sel.is_empty() {
                return (sel.start()..sel.end(), String::new(), 0);
            }
            let range = if forward {
                sel.head..ed.word_right(sel.head)
            } else {
                ed.word_left(sel.head)..sel.head
            };
            (range, String::new(), 0)
        })
    }

    /// One edit per selection: `f` gives its range, new text and the cursor's place within the new text. Ranges that
    /// would overlap a previous selection's are trimmed to start after it.
    fn each_cursor_edit(
        &mut self,
        kind: Kind,
        f: impl Fn(&Self, Sel) -> (Range<usize>, String, usize),
    ) -> bool {
        let mut edits: Vec<Edit> = Vec::new();
        let mut after = Vec::new();
        let mut shift: isize = 0;
        for &sel in &self.sels {
            let (mut range, text, caret) = f(self, sel);
            if let Some(last) = edits.last() {
                range.start = range.start.max(last.range.end);
                range.end = range.end.max(range.start);
            }
            let start = (range.start as isize + shift) as usize;
            shift += text.chars().count() as isize - range.len() as isize;
            after.push(Sel::cursor(start + caret));
            edits.push(Edit { range, text });
        }
        self.commit(edits, after, kind)
    }

    // ----- lines -----

    fn move_lines(&mut self, by: isize) -> bool {
        let blocks = self.line_blocks();
        let last_line = self.line_count() - 1;
        if blocks
            .iter()
            .any(|b| (by < 0 && b.start == 0) || (by > 0 && b.end - 1 == last_line))
        {
            return true;
        }
        let newline = self.newline;
        let mut edits = Vec::new();
        let mut moves: Vec<(Range<usize>, isize)> = Vec::new();
        for block in &blocks {
            let (first, last) = if by < 0 {
                (block.start - 1, block.end - 1)
            } else {
                (block.start, block.end)
            };
            let mut lines: Vec<String> = (first..=last).map(|l| self.line_text(l)).collect();
            let neighbour_len;
            if by < 0 {
                let neighbour = lines.remove(0);
                neighbour_len = neighbour.chars().count();
                lines.push(neighbour);
            } else {
                let neighbour = lines.pop().unwrap_or_default();
                neighbour_len = neighbour.chars().count();
                lines.insert(0, neighbour);
            }
            if faults::on("move-loses-last") && last == last_line {
                // The planted fault: the file's last line loses its text when it moves.
                let at = if by < 0 {
                    lines.len() - 2
                } else {
                    lines.len() - 1
                };
                lines[at].clear();
            }
            edits.push(Edit {
                range: self.line_start(first)..self.line_end(last),
                text: lines.join(newline),
            });
            let step = (neighbour_len + newline.chars().count()) as isize;
            let block_chars = self.line_start(block.start)..self.line_end(block.end - 1) + 1;
            moves.push((block_chars, if by < 0 { -step } else { step }));
        }
        let after = self
            .sels
            .iter()
            .map(|s| {
                let delta = moves
                    .iter()
                    .find(|(range, _)| range.contains(&s.head) || range.contains(&s.anchor))
                    .map_or(0, |(_, d)| *d);
                Sel {
                    anchor: (s.anchor as isize + delta) as usize,
                    head: (s.head as isize + delta) as usize,
                }
            })
            .collect();
        self.commit(edits, after, Kind::Other)
    }

    fn copy_lines(&mut self, by: isize) -> bool {
        let blocks = self.line_blocks();
        let newline = self.newline;
        let mut edits = Vec::new();
        for block in &blocks {
            let text: Vec<String> = block.clone().map(|l| self.line_text(l)).collect();
            let at = self.line_end(block.end - 1);
            edits.push(Edit {
                range: at..at,
                text: format!("{newline}{}", text.join(newline)),
            });
        }
        // Copying down moves the selections onto the copy; copying up leaves them on the original, now the copy.
        let after = if by > 0 {
            let mut shift = 0;
            let mut after = Vec::new();
            for (block, edit) in blocks.iter().zip(&edits) {
                let len = edit.text.chars().count();
                let range = self.line_start(block.start)..self.line_end(block.end - 1) + 1;
                for s in self.sels.iter().filter(|s| range.contains(&s.head)) {
                    after.push(Sel {
                        anchor: s.anchor + shift + len,
                        head: s.head + shift + len,
                    });
                }
                shift += len;
            }
            after
        } else {
            self.mapped(&edits)
        };
        self.commit(edits, after, Kind::Other)
    }

    fn delete_lines(&mut self) -> bool {
        let blocks = self.line_blocks();
        let mut edits: Vec<Edit> = Vec::new();
        for block in &blocks {
            let start = self.line_start(block.start);
            let end = self.next_line_start(block.end - 1);
            let range = if block.end == self.line_count() && block.start > 0 {
                // The last line takes the line break before it.
                self.line_end(block.start - 1)..end
            } else {
                start..end
            };
            edits.push(Edit {
                range,
                text: String::new(),
            });
        }
        let after = self.mapped(&edits);
        self.commit(edits, after, Kind::Other)
    }

    fn insert_line(&mut self, below: bool) -> bool {
        let newline = self.newline;
        self.each_cursor_edit(Kind::Other, |ed, sel| {
            let line = ed.line_of(sel.head);
            let indent = ed.indent_of(line);
            let caret = indent.chars().count();
            if below {
                let at = ed.line_end(line);
                (
                    at..at,
                    format!("{newline}{indent}"),
                    caret + newline.chars().count(),
                )
            } else {
                let at = ed.line_start(line);
                (at..at, format!("{indent}{newline}"), caret)
            }
        })
    }

    fn indent_lines(&mut self, inward: bool) -> bool {
        let unit = self.indent_unit();
        let size = self.options.tab_size.max(1);
        let mut edits = Vec::new();
        for block in self.line_blocks() {
            for line in block {
                let start = self.line_start(line);
                if inward {
                    if self.line_end(line) > start {
                        edits.push(Edit {
                            range: start..start,
                            text: unit.clone(),
                        });
                    }
                } else {
                    let indent = self.indent_of(line);
                    let take = if indent.starts_with('\t') {
                        1
                    } else {
                        indent.chars().take_while(|c| *c == ' ').count().min(size)
                    };
                    if take > 0 {
                        edits.push(Edit {
                            range: start..start + take,
                            text: String::new(),
                        });
                    }
                }
            }
        }
        if edits.is_empty() {
            return true;
        }
        let after = self.mapped(&edits);
        self.commit(edits, after, Kind::Other)
    }

    /// Ctrl+/: comments every selected line at the smallest indent of the non-blank ones, or takes the comments out
    /// when every non-blank line already has one.
    fn toggle_line_comment(&mut self) -> bool {
        let Some(token) = self.language.line_comment() else {
            return self.toggle_block_comment();
        };
        let lines: Vec<usize> = self
            .line_blocks()
            .into_iter()
            .flatten()
            .filter(|&l| !self.line_text(l).trim().is_empty())
            .collect();
        if lines.is_empty() {
            return true;
        }
        let commented = lines
            .iter()
            .all(|&l| self.line_text(l).trim_start().starts_with(token));
        let mut edits = Vec::new();
        if commented {
            for &line in &lines {
                let text = self.line_text(line);
                let indent = self.indent_of(line).chars().count();
                let rest: String = text.chars().skip(indent + token.chars().count()).collect();
                let len = token.chars().count() + usize::from(rest.starts_with(' '));
                let at = self.line_start(line) + indent;
                edits.push(Edit {
                    range: at..at + len,
                    text: String::new(),
                });
            }
        } else {
            let column = if faults::on("comment-col0") {
                0
            } else {
                lines
                    .iter()
                    .map(|&l| self.indent_of(l).chars().count())
                    .min()
                    .unwrap_or(0)
            };
            for &line in &lines {
                let at = self.line_start(line) + column;
                edits.push(Edit {
                    range: at..at,
                    text: format!("{token} "),
                });
            }
        }
        let after = self.mapped(&edits);
        self.commit(edits, after, Kind::Other)
    }

    /// Wraps each selection in the language's block comment, or unwraps one that is wrapped already.
    fn toggle_block_comment(&mut self) -> bool {
        let Some((open, close)) = self.language.block_comment() else {
            return true;
        };
        let mut edits = Vec::new();
        for sel in &self.sels {
            let text = self.slice(sel.start()..sel.end());
            match text.strip_prefix(open).and_then(|t| t.strip_suffix(close)) {
                Some(inner) => edits.push(Edit {
                    range: sel.start()..sel.end(),
                    text: inner
                        .trim_start_matches(' ')
                        .trim_end_matches(' ')
                        .to_owned(),
                }),
                None => edits.push(Edit {
                    range: sel.start()..sel.end(),
                    text: format!("{open} {text} {close}"),
                }),
            }
        }
        let after = self.mapped(&edits);
        self.commit(edits, after, Kind::Other)
    }

    // ----- clipboard -----

    fn copy(&mut self) -> bool {
        self.clip = self.clip_of_selections();
        true
    }

    fn cut(&mut self) -> bool {
        self.clip = self.clip_of_selections();
        if self.clip.lines {
            return self.delete_lines();
        }
        self.each_cursor_edit(Kind::Other, |_, sel| {
            (sel.start()..sel.end(), String::new(), 0)
        })
    }

    /// What a copy takes: the selected text, or with no selection the cursors' whole lines.
    fn clip_of_selections(&self) -> Clip {
        if self.sels.iter().all(|s| s.is_empty()) {
            let pieces: Vec<String> = self
                .line_blocks()
                .into_iter()
                .flatten()
                .map(|l| format!("{}{}", self.line_text(l), self.newline))
                .collect();
            return Clip {
                text: pieces.concat(),
                pieces,
                lines: true,
            };
        }
        let pieces: Vec<String> = self
            .sels
            .iter()
            .filter(|s| !s.is_empty())
            .map(|s| self.slice(s.start()..s.end()))
            .collect();
        Clip {
            text: pieces.join(self.newline),
            pieces,
            lines: false,
        }
    }

    fn paste(&mut self) -> bool {
        if self.clip.text.is_empty() {
            return true;
        }
        let spread = self.clip.pieces.len() == self.sels.len()
            && self.sels.len() > 1
            && !faults::on("paste-joins");
        let pieces = self.clip.pieces.clone();
        let whole = self.clip.text.clone();
        let lines = self.clip.lines;
        let mut edits: Vec<Edit> = Vec::new();
        let mut after = Vec::new();
        let mut shift: isize = 0;
        for (index, &sel) in self.sels.clone().iter().enumerate() {
            let text = if spread {
                pieces[index].clone()
            } else {
                whole.clone()
            };
            let (range, caret_at_end) = if lines && sel.is_empty() && !spread {
                // Whole lines go in above the cursor's line, and the cursor stays where it was.
                let at = self.line_start(self.line_of(sel.head));
                (at..at, false)
            } else {
                (sel.start()..sel.end(), true)
            };
            let start = (range.start as isize + shift) as usize;
            let len = text.chars().count();
            let caret = if caret_at_end {
                start + len
            } else {
                (sel.head as isize + shift) as usize + len
            };
            shift += len as isize - range.len() as isize;
            after.push(Sel::cursor(caret));
            edits.push(Edit { range, text });
        }
        self.commit(edits, after, Kind::Other)
    }
}

/// A key as `key()` takes it: its modifiers and its name.
struct Chord {
    ctrl: bool,
    shift: bool,
    alt: bool,
    key: String,
}

impl Chord {
    fn parse(text: &str) -> Self {
        let mut chord = Self {
            ctrl: false,
            shift: false,
            alt: false,
            key: String::new(),
        };
        let lower = text.to_ascii_lowercase();
        // "ctrl++" is Ctrl and the plus key.
        let (mods, key) = match lower.strip_suffix("++") {
            Some(mods) => (mods, "+"),
            None => lower.rsplit_once('+').unwrap_or(("", lower.as_str())),
        };
        for part in mods.split('+') {
            match part {
                "ctrl" => chord.ctrl = true,
                "shift" => chord.shift = true,
                "alt" => chord.alt = true,
                _ => {}
            }
        }
        chord.key = key.to_owned();
        chord
    }
}

/// Sorts selections and merges those that overlap or share a cursor.
fn normalized(mut sels: Vec<Sel>) -> Vec<Sel> {
    sels.sort_by_key(|s| (s.start(), s.end()));
    let mut out: Vec<Sel> = Vec::with_capacity(sels.len());
    for sel in sels {
        match out.last_mut() {
            Some(last)
                if sel.start() < last.end()
                    || (sel.start() == last.start() && sel.end() == last.end()) =>
            {
                let start = last.start().min(sel.start());
                let end = last.end().max(sel.end());
                *last = if last.anchor <= last.head {
                    Sel {
                        anchor: start,
                        head: end,
                    }
                } else {
                    Sel {
                        anchor: end,
                        head: start,
                    }
                };
            }
            _ => out.push(sel),
        }
    }
    if out.is_empty() {
        out.push(Sel::cursor(0));
    }
    out
}

/// The file's line break: CRLF when its first line ends with one, else LF.
fn newline_of(rope: &Rope) -> &'static str {
    if rope.len_lines() > 1 {
        let lf = rope.line_to_char(1) - 1;
        if lf > 0 && rope.char(lf - 1) == '\r' {
            return "\r\n";
        }
    }
    "\n"
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn whole_word(text: &str, start: usize, end: usize) -> bool {
    !text[..start].chars().next_back().is_some_and(is_word)
        && !text[end..].chars().next().is_some_and(is_word)
}

fn closing(c: char) -> Option<char> {
    match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        '`' => Some('`'),
        _ => None,
    }
}

fn is_closer(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '"' | '\'' | '`')
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'' | '`')
}
