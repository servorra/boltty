//! Copy mode: moving a cursor over a terminal's history and screen with the keyboard, selecting and copying, with
//! `vi` or `emacs` keys (`copy_keys`). The window and the attached terminal both run it; each supplies the rows (from
//! the session server's `rows`, masked) through [`Lines`] and draws the result. Nothing typed in copy mode reaches the
//! program.
//!
//! Lines are numbered from the first line the terminal ever had, so a cursor or a view keeps naming the same text
//! while output arrives.

use std::ops::RangeInclusive;

/// The most bytes one copy may hold; a longer selection is refused with a message instead of being sent.
pub const COPY_MOST: usize = 1_000_000;

/// The two key sets of `copy_keys`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeySet {
    #[default]
    Vi,
    Emacs,
}

impl KeySet {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "vi" => Some(Self::Vi),
            "emacs" => Some(Self::Emacs),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Vi => "vi",
            Self::Emacs => "emacs",
        }
    }
}

/// The config error for a `copy_keys` value Boltty does not read.
pub const COPY_KEYS_ERROR: &str = "copy_keys must be \"vi\" or \"emacs\"";

/// A key as copy mode reads it. A control chord is `Ctrl` with its lower-case letter (Ctrl+Space is `Ctrl(' ')`),
/// an Alt chord `Alt` with the character typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Alt(char),
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Escape,
    Enter,
    Backspace,
}

/// What a key does in copy mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Left,
    Down,
    Up,
    Right,
    WordNext,
    WordEnd,
    WordBack,
    /// Emacs's forward-word: past the end of the next word.
    WordAfter,
    LineStart,
    FirstNonBlank,
    LineEnd,
    Top,
    Bottom,
    HalfUp,
    HalfDown,
    PageUp,
    PageDown,
    ViewTop,
    ViewMiddle,
    ViewBottom,
    SearchForward,
    SearchBackward,
    SearchAgain,
    SearchReverse,
    Select(Kind),
    Copy,
    Leave,
}

/// What a selection takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chars,
    Lines,
    Block,
}

/// Keys both sets share.
const SHARED: &[(Key, Action)] = &[
    (Key::Up, Action::Up),
    (Key::Down, Action::Down),
    (Key::Left, Action::Left),
    (Key::Right, Action::Right),
    (Key::PageUp, Action::PageUp),
    (Key::PageDown, Action::PageDown),
    (Key::Escape, Action::Leave),
    (Key::Char('q'), Action::Leave),
];

/// The `vi` keys, as tmux's vi copy mode has them.
const VI: &[(Key, Action)] = &[
    (Key::Char('h'), Action::Left),
    (Key::Char('j'), Action::Down),
    (Key::Char('k'), Action::Up),
    (Key::Char('l'), Action::Right),
    (Key::Char('w'), Action::WordNext),
    (Key::Char('e'), Action::WordEnd),
    (Key::Char('b'), Action::WordBack),
    (Key::Char('0'), Action::LineStart),
    (Key::Char('^'), Action::FirstNonBlank),
    (Key::Char('$'), Action::LineEnd),
    (Key::Char('g'), Action::Top),
    (Key::Char('G'), Action::Bottom),
    (Key::Ctrl('u'), Action::HalfUp),
    (Key::Ctrl('d'), Action::HalfDown),
    (Key::Ctrl('b'), Action::PageUp),
    (Key::Ctrl('f'), Action::PageDown),
    (Key::Char('H'), Action::ViewTop),
    (Key::Char('M'), Action::ViewMiddle),
    (Key::Char('L'), Action::ViewBottom),
    (Key::Char('/'), Action::SearchForward),
    (Key::Char('?'), Action::SearchBackward),
    (Key::Char('n'), Action::SearchAgain),
    (Key::Char('N'), Action::SearchReverse),
    (Key::Char('v'), Action::Select(Kind::Chars)),
    (Key::Char('V'), Action::Select(Kind::Lines)),
    (Key::Ctrl('v'), Action::Select(Kind::Block)),
    (Key::Char('y'), Action::Copy),
];

/// The `emacs` keys.
const EMACS: &[(Key, Action)] = &[
    (Key::Ctrl('b'), Action::Left),
    (Key::Ctrl('n'), Action::Down),
    (Key::Ctrl('p'), Action::Up),
    (Key::Ctrl('f'), Action::Right),
    (Key::Alt('f'), Action::WordAfter),
    (Key::Alt('b'), Action::WordBack),
    (Key::Ctrl('a'), Action::LineStart),
    (Key::Ctrl('e'), Action::LineEnd),
    (Key::Alt('<'), Action::Top),
    (Key::Alt('>'), Action::Bottom),
    (Key::Alt('v'), Action::PageUp),
    (Key::Ctrl('v'), Action::PageDown),
    (Key::Alt('r'), Action::ViewMiddle),
    (Key::Ctrl('s'), Action::SearchForward),
    (Key::Ctrl('r'), Action::SearchBackward),
    (Key::Char('n'), Action::SearchAgain),
    (Key::Char('N'), Action::SearchReverse),
    (Key::Ctrl(' '), Action::Select(Kind::Chars)),
    (Key::Char('R'), Action::Select(Kind::Block)),
    (Key::Alt('w'), Action::Copy),
    (Key::Ctrl('g'), Action::Leave),
];

/// One row of the terminal: a string per column (a character and any zero-width ones, `""` for the right half of a
/// wide character, `" "` for a blank), and whether the line goes on in the next row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub cells: Vec<String>,
    pub wrapped: bool,
}

impl Row {
    /// The row up to its last non-blank cell, in cells.
    pub fn length(&self) -> usize {
        self.cells.iter().rposition(|cell| cell != " ").map_or(0, |last| last + 1)
    }
}

/// Where copy mode's rows come from.
pub trait Lines {
    /// The oldest line still kept.
    fn first(&self) -> u64;
    /// One past the newest line.
    fn next(&self) -> u64;
    /// Line `line`, when it is kept and can be had.
    fn row(&mut self, line: u64) -> Option<Row>;
}

/// A place in the text: a line and a column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub line: u64,
    pub col: usize,
}

/// What a key did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Copy mode goes on.
    Stay,
    /// The key is not in the table: it did nothing here (the attached terminal may take it as its prefix).
    Unknown,
    /// Copy mode ends.
    Leave,
    /// Copy mode ends with this text copied.
    Copy(String),
}

/// The planted faults that act inside copy mode.
#[derive(Clone, Copy, Debug, Default)]
pub struct Faults {
    /// `copy-vi-excludes-cursor`: a vi selection stops before the cursor's cell.
    pub vi_excludes_cursor: bool,
    /// `copy-wrap-newline`: a soft-wrapped line is copied with a line break.
    pub wrap_newline: bool,
    /// `copy-follows-output`: the view and the cursor move with new output.
    pub follows_output: bool,
}

/// Copy mode's state over one terminal.
#[derive(Clone, Debug)]
pub struct CopyMode {
    keys: KeySet,
    faults: Faults,
    pub cursor: Place,
    /// The column up and down keep to.
    want: usize,
    anchor: Option<(Place, Kind)>,
    /// The search prompt's text and direction while it is open.
    prompt: Option<(String, bool)>,
    /// The last search: its text and whether it ran backward.
    query: Option<(String, bool)>,
    pub message: Option<String>,
    /// The first line the view shows, and how many rows it has.
    pub top: u64,
    pub rows: usize,
    /// One past the newest line when copy mode opened, and as last seen.
    opened_next: u64,
    first: u64,
    next: u64,
}

impl CopyMode {
    /// Copy mode opening with the cursor at `cursor` and the view's first line at `top`, `rows` rows high.
    pub fn open(keys: KeySet, faults: Faults, cursor: Place, top: u64, rows: usize, lines: &mut dyn Lines) -> Self {
        let mut mode = Self {
            keys,
            faults,
            cursor,
            want: cursor.col,
            anchor: None,
            prompt: None,
            query: None,
            message: None,
            top,
            rows: rows.max(1),
            opened_next: lines.next(),
            first: lines.first(),
            next: lines.next(),
        };
        mode.cursor.line = mode.cursor.line.clamp(mode.first, mode.next.saturating_sub(1).max(mode.first));
        mode.clamp_col(lines);
        mode.want = mode.cursor.col;
        mode.show_cursor();
        mode
    }

    pub fn keys(&self) -> KeySet {
        self.keys
    }

    /// The lines kept changed (output arrived, old lines dropped): the view and cursor stay on their lines; a cursor
    /// whose line is gone goes to the oldest kept line.
    pub fn update(&mut self, lines: &mut dyn Lines) {
        let (first, next) = (lines.first(), lines.next());
        if self.faults.follows_output && next > self.next {
            let moved = next - self.next;
            self.cursor.line += moved;
            self.top += moved;
        }
        self.first = first;
        self.next = next;
        if self.cursor.line < first {
            self.cursor = Place { line: first, col: 0 };
            self.want = 0;
        }
        self.cursor.line = self.cursor.line.min(next.saturating_sub(1).max(first));
        if let Some((anchor, _)) = &mut self.anchor
            && anchor.line < first
        {
            *anchor = Place { line: first, col: 0 };
        }
        self.show_cursor();
    }

    /// The view's height changed.
    pub fn resize(&mut self, rows: usize) {
        self.rows = rows.max(1);
        self.show_cursor();
    }

    /// The mode's name for the line under the view or the status line.
    pub fn mode_name(&self) -> &'static str {
        match self.anchor.map(|(_, kind)| kind) {
            None => "Moving",
            Some(Kind::Chars) => "Selecting",
            Some(Kind::Lines) => "Selecting lines",
            Some(Kind::Block) => "Selecting a block",
        }
    }

    /// `line N of T`, and ` · K new lines below` once output arrived.
    pub fn place_text(&self) -> String {
        let mut text = format!(
            "line {} of {}",
            thousands(self.cursor.line - self.first + 1),
            thousands(self.next - self.first)
        );
        let new = self.next.saturating_sub(self.opened_next);
        if new > 0 {
            text.push_str(&format!(" · {} new line{} below", thousands(new), if new == 1 { "" } else { "s" }));
        }
        text
    }

    /// The search prompt as shown (`/TEXT` or `?TEXT`), while it is open.
    pub fn prompt_text(&self) -> Option<String> {
        self.prompt.as_ref().map(|(text, back)| format!("{}{text}", if *back { '?' } else { '/' }))
    }

    /// The last search's text, for showing its matches.
    pub fn query(&self) -> Option<&str> {
        self.query.as_ref().map(|(text, _)| text.as_str())
    }

    /// Whether the cell at `line`, `col` is in the selection (as drawn: an emacs selection without the cursor's
    /// cell).
    pub fn selected(&self, line: u64, col: usize) -> bool {
        let Some((anchor, kind)) = self.anchor else { return false };
        let (start, end) = ordered(anchor, self.cursor);
        if line < start.line || line > end.line {
            return false;
        }
        match kind {
            Kind::Lines => true,
            Kind::Block => self.block_cols(anchor).contains(&col),
            Kind::Chars => {
                let place = Place { line, col };
                place >= start && (place < end || (place == end && self.includes_end()))
            }
        }
    }

    /// The text a copy would take now; None without a selection.
    pub fn selection(&self, lines: &mut dyn Lines) -> Option<String> {
        self.anchor.map(|anchor| self.selection_text(anchor, lines))
    }

    /// One key.
    pub fn key(&mut self, key: Key, lines: &mut dyn Lines) -> Outcome {
        if self.prompt.is_some() {
            self.prompt_key(key, lines);
            return Outcome::Stay;
        }
        let table = match self.keys {
            KeySet::Vi => VI,
            KeySet::Emacs => EMACS,
        };
        let Some(action) = table.iter().chain(SHARED).find(|(k, _)| *k == key).map(|(_, action)| *action) else {
            self.message = None;
            return Outcome::Unknown;
        };
        self.message = None;
        self.act(action, lines)
    }

    fn act(&mut self, action: Action, lines: &mut dyn Lines) -> Outcome {
        let half = (self.rows / 2).max(1) as i64;
        let page = self.rows as i64;
        match action {
            Action::Left => self.set_col(self.cursor.col.saturating_sub(1), lines),
            Action::Right => {
                // Over the right half of a wide character to the next one.
                let row = lines.row(self.cursor.line).unwrap_or_default();
                let mut col = self.cursor.col + 1;
                while row.cells.get(col).is_some_and(String::is_empty) {
                    col += 1;
                }
                self.set_col(col, lines);
            }
            Action::Up => self.move_lines(-1, lines),
            Action::Down => self.move_lines(1, lines),
            Action::HalfUp => self.move_lines(-half, lines),
            Action::HalfDown => self.move_lines(half, lines),
            Action::PageUp => self.move_lines(-page, lines),
            Action::PageDown => self.move_lines(page, lines),
            Action::Top => self.go_line(self.first, lines),
            Action::Bottom => self.go_line(self.next.saturating_sub(1), lines),
            Action::ViewTop => self.go_line(self.top, lines),
            Action::ViewMiddle => {
                let bottom = (self.top + self.rows as u64 - 1).min(self.next.saturating_sub(1));
                self.go_line(self.top + (bottom - self.top) / 2, lines)
            }
            Action::ViewBottom => self.go_line(self.top + self.rows as u64 - 1, lines),
            Action::LineStart => self.set_col(0, lines),
            Action::FirstNonBlank => {
                let row = lines.row(self.cursor.line).unwrap_or_default();
                let first = row.cells.iter().position(|cell| cell != " ").unwrap_or(0);
                self.set_col(first, lines);
            }
            Action::LineEnd => {
                let length = lines.row(self.cursor.line).unwrap_or_default().length();
                self.set_col(length, lines);
            }
            Action::WordNext => self.word_next(lines),
            Action::WordEnd => self.word_end(lines),
            Action::WordBack => self.word_back(lines),
            Action::WordAfter => self.word_after(lines),
            Action::SearchForward => self.prompt = Some((String::new(), false)),
            Action::SearchBackward => self.prompt = Some((String::new(), true)),
            Action::SearchAgain => {
                if let Some((text, back)) = self.query.clone() {
                    self.find(&text, back, lines);
                }
            }
            Action::SearchReverse => {
                if let Some((text, back)) = self.query.clone() {
                    self.find(&text, !back, lines);
                }
            }
            Action::Select(kind) => {
                self.anchor = match self.anchor {
                    Some((_, current)) if current == kind => None,
                    Some((anchor, _)) => Some((anchor, kind)),
                    None => Some((self.cursor, kind)),
                };
            }
            Action::Copy => {
                let text = self.anchor.map(|anchor| self.selection_text(anchor, lines)).unwrap_or_default();
                if self.anchor.is_none() || text.is_empty() {
                    self.message = Some(
                        match self.keys {
                            KeySet::Vi => "Nothing selected: v begins a selection.",
                            KeySet::Emacs => "Nothing selected: Ctrl+Space begins a selection.",
                        }
                        .into(),
                    );
                    return Outcome::Stay;
                }
                if text.len() > COPY_MOST {
                    self.message = Some(format!("Too long to copy: {} bytes", thousands(text.len() as u64)));
                    return Outcome::Stay;
                }
                return Outcome::Copy(text);
            }
            Action::Leave => return Outcome::Leave,
        }
        Outcome::Stay
    }

    fn prompt_key(&mut self, key: Key, lines: &mut dyn Lines) {
        let Some((text, back)) = &mut self.prompt else { return };
        match key {
            Key::Escape => self.prompt = None,
            Key::Backspace => {
                text.pop();
            }
            Key::Enter => {
                let (text, back) = (text.clone(), *back);
                self.prompt = None;
                if !text.is_empty() {
                    self.query = Some((text.clone(), back));
                    self.find(&text, back, lines);
                }
            }
            Key::Char(c) if !c.is_control() => text.push(c),
            _ => {}
        }
    }

    /// Whether a character selection takes the cell under the cursor at its end (vi) or stops before it (emacs).
    fn includes_end(&self) -> bool {
        self.keys == KeySet::Vi && !self.faults.vi_excludes_cursor
    }

    /// A block's columns: between the anchor's and the cursor's, the later one included in vi only.
    fn block_cols(&self, anchor: Place) -> RangeInclusive<usize> {
        let (low, high) = (anchor.col.min(self.cursor.col), anchor.col.max(self.cursor.col));
        if self.includes_end() || high == low {
            low..=high
        } else {
            low..=high - 1
        }
    }

    /// The highest column the cursor may stand on in `row`: vi stays on the text, emacs may stand just after it.
    fn last_col(&self, row: &Row) -> usize {
        let length = row.length();
        match self.keys {
            KeySet::Vi => length.saturating_sub(1),
            KeySet::Emacs => length,
        }
    }

    fn clamp_col(&mut self, lines: &mut dyn Lines) {
        let row = lines.row(self.cursor.line).unwrap_or_default();
        self.cursor.col = self.cursor.col.min(self.last_col(&row));
        // Never on the right half of a wide character.
        while self.cursor.col > 0 && row.cells.get(self.cursor.col).is_some_and(String::is_empty) {
            self.cursor.col -= 1;
        }
    }

    fn set_col(&mut self, col: usize, lines: &mut dyn Lines) {
        self.cursor.col = col;
        self.clamp_col(lines);
        self.want = self.cursor.col;
        self.show_cursor();
    }

    fn go_line(&mut self, line: u64, lines: &mut dyn Lines) {
        self.cursor.line = line.clamp(self.first, self.next.saturating_sub(1).max(self.first));
        self.cursor.col = self.want;
        self.clamp_col(lines);
        self.show_cursor();
    }

    fn move_lines(&mut self, by: i64, lines: &mut dyn Lines) {
        let line = (self.cursor.line as i64 + by).max(0) as u64;
        self.go_line(line, lines);
    }

    /// Moves the view by as little as keeps the cursor in it, within the lines kept.
    fn show_cursor(&mut self) {
        let rows = self.rows as u64;
        if self.cursor.line < self.top {
            self.top = self.cursor.line;
        } else if self.cursor.line >= self.top + rows {
            self.top = self.cursor.line + 1 - rows;
        }
        let highest = self.next.saturating_sub(rows).max(self.first);
        self.top = self.top.clamp(self.first, highest.max(self.cursor.line.saturating_sub(rows - 1)));
    }

    /// The class of the cell at `place`: 0 blank, 1 word, 2 other. The right half of a wide character counts as its
    /// left half; a place past the row's text is blank.
    fn class(row: &Row, col: usize) -> u8 {
        let mut col = col;
        while col > 0 && row.cells.get(col).is_some_and(String::is_empty) {
            col -= 1;
        }
        match row.cells.get(col).and_then(|cell| cell.chars().next()) {
            None | Some(' ') => 0,
            Some(c) if c.is_alphanumeric() || c == '_' => 1,
            Some(_) => 2,
        }
    }

    /// The place after `place` in reading order, with whether a hard line end lies between them; None at the end.
    fn step(&self, place: Place, lines: &mut dyn Lines) -> Option<(Place, bool)> {
        let row = lines.row(place.line)?;
        let width = row.cells.len().max(1);
        if place.col + 1 < width.max(row.length()) {
            return Some((Place { line: place.line, col: place.col + 1 }, false));
        }
        if place.line + 1 >= self.next {
            return None;
        }
        Some((Place { line: place.line + 1, col: 0 }, !row.wrapped))
    }

    /// The place before `place`, with whether a hard line end lies between them; None at the start.
    fn step_back(&self, place: Place, lines: &mut dyn Lines) -> Option<(Place, bool)> {
        if place.col > 0 {
            return Some((Place { line: place.line, col: place.col - 1 }, false));
        }
        if place.line <= self.first {
            return None;
        }
        let row = lines.row(place.line - 1)?;
        Some((Place { line: place.line - 1, col: row.cells.len().saturating_sub(1) }, !row.wrapped))
    }

    fn class_at(place: Place, lines: &mut dyn Lines) -> u8 {
        lines.row(place.line).map_or(0, |row| Self::class(&row, place.col))
    }

    /// vi `w`: the start of the next word (or an empty line).
    fn word_next(&mut self, lines: &mut dyn Lines) {
        let mut place = self.cursor;
        let class = Self::class_at(place, lines);
        let mut crossed = false;
        if class != 0 {
            while let Some((next, hard)) = self.step(place, lines) {
                place = next;
                crossed = hard;
                if hard || Self::class_at(place, lines) != class {
                    break;
                }
            }
        }
        loop {
            let empty = place.col == 0 && lines.row(place.line).is_some_and(|row| row.length() == 0);
            if Self::class_at(place, lines) != 0 && place != self.cursor || (crossed && empty) {
                break;
            }
            match self.step(place, lines) {
                Some((next, hard)) => {
                    place = next;
                    crossed |= hard;
                }
                None => break,
            }
        }
        self.cursor = place;
        self.finish_word_move(lines);
    }

    /// vi `e`: the end of this word or the next.
    fn word_end(&mut self, lines: &mut dyn Lines) {
        let Some((mut place, _)) = self.step(self.cursor, lines) else { return };
        while Self::class_at(place, lines) == 0 {
            match self.step(place, lines) {
                Some((next, _)) => place = next,
                None => break,
            }
        }
        let class = Self::class_at(place, lines);
        while let Some((next, hard)) = self.step(place, lines) {
            if hard || Self::class_at(next, lines) != class {
                break;
            }
            place = next;
        }
        self.cursor = place;
        self.finish_word_move(lines);
    }

    /// vi `b` and emacs Alt+B: the start of this word or the one before.
    fn word_back(&mut self, lines: &mut dyn Lines) {
        let Some((mut place, _)) = self.step_back(self.cursor, lines) else { return };
        let skip = |class: u8, keys: KeySet| match keys {
            KeySet::Vi => class == 0,
            KeySet::Emacs => class != 1,
        };
        while skip(Self::class_at(place, lines), self.keys) {
            match self.step_back(place, lines) {
                Some((back, _)) => place = back,
                None => break,
            }
        }
        let class = Self::class_at(place, lines);
        while let Some((back, hard)) = self.step_back(place, lines) {
            if hard || Self::class_at(back, lines) != class {
                break;
            }
            place = back;
        }
        self.cursor = place;
        self.finish_word_move(lines);
    }

    /// Emacs Alt+F: past the end of the next word.
    fn word_after(&mut self, lines: &mut dyn Lines) {
        let mut place = self.cursor;
        while Self::class_at(place, lines) != 1 {
            match self.step(place, lines) {
                Some((next, _)) => place = next,
                None => break,
            }
        }
        while Self::class_at(place, lines) == 1 {
            match self.step(place, lines) {
                Some((next, hard)) if !hard => place = next,
                Some(_) | None => {
                    // The word ends the line: the cursor stands just after it.
                    place.col += 1;
                    break;
                }
            }
        }
        self.cursor = place;
        self.finish_word_move(lines);
    }

    fn finish_word_move(&mut self, lines: &mut dyn Lines) {
        self.clamp_col(lines);
        self.want = self.cursor.col;
        self.show_cursor();
    }

    /// The lines kept, joined at soft wraps, each with the place of every byte's character.
    fn logical_lines(&self, lines: &mut dyn Lines) -> Vec<(String, Vec<Place>)> {
        let mut out = Vec::new();
        let mut text = String::new();
        let mut places = Vec::new();
        for line in self.first..self.next {
            let Some(row) = lines.row(line) else { continue };
            for (col, cell) in row.cells.iter().enumerate() {
                for _ in 0..cell.len() {
                    places.push(Place { line, col });
                }
                text.push_str(cell);
            }
            if !row.wrapped {
                out.push((std::mem::take(&mut text), std::mem::take(&mut places)));
            }
        }
        if !text.is_empty() {
            out.push((text, places));
        }
        out
    }

    /// The next match of `text` after the cursor (before it, `back`), wrapping round.
    fn find(&mut self, text: &str, back: bool, lines: &mut dyn Lines) {
        let mut hits: Vec<Place> = Vec::new();
        for (line_text, places) in self.logical_lines(lines) {
            hits.extend(line_text.match_indices(text).map(|(at, _)| places[at]));
        }
        let hit = if back {
            hits.iter().rev().find(|hit| **hit < self.cursor).or_else(|| hits.last())
        } else {
            hits.iter().find(|hit| **hit > self.cursor).or_else(|| hits.first())
        };
        match hit {
            Some(hit) => {
                self.cursor = *hit;
                self.want = hit.col;
                self.show_cursor();
            }
            None => self.message = Some(format!("Not found: {text}")),
        }
    }

    /// The text a copy takes now.
    fn selection_text(&self, (anchor, kind): (Place, Kind), lines: &mut dyn Lines) -> String {
        let (start, end) = ordered(anchor, self.cursor);
        let mut out = String::new();
        let trimmed = |text: &str| text.trim_end_matches(' ').to_owned();
        match kind {
            Kind::Lines => {
                // Whole lines: from the first row of the start's line to the last row of the end's.
                let mut first = start.line;
                while first > self.first && lines.row(first - 1).is_some_and(|row| row.wrapped) {
                    first -= 1;
                }
                let mut last = end.line;
                while last + 1 < self.next && lines.row(last).is_some_and(|row| row.wrapped) {
                    last += 1;
                }
                let width = lines.row(last).map_or(1, |row| row.cells.len().max(1));
                out = self.span_text(Place { line: first, col: 0 }, Place { line: last, col: width - 1 }, lines);
                out.push('\n');
            }
            Kind::Block => {
                let cols = self.block_cols(anchor);
                let rows: Vec<String> = (start.line..=end.line)
                    .map(|line| trimmed(&cells_text(&lines.row(line).unwrap_or_default(), cols.clone())))
                    .collect();
                out = rows.join("\n");
            }
            Kind::Chars => {
                if self.includes_end() {
                    out = self.span_text(start, end, lines);
                } else if end.col > 0 {
                    out = self.span_text(start, Place { line: end.line, col: end.col - 1 }, lines);
                } else if end.line > start.line {
                    // The selection ends before the first cell of its last row: up to the row before, with that
                    // row's line break when it has one.
                    let before = lines.row(end.line - 1).unwrap_or_default();
                    let last = Place { line: end.line - 1, col: before.cells.len().saturating_sub(1) };
                    out = self.span_text(start, last, lines);
                    if !before.wrapped || self.faults.wrap_newline {
                        out.push('\n');
                    }
                }
            }
        }
        out
    }

    /// The text from `start` to `last`, both cells included: rows joined by a soft wrap are joined with nothing,
    /// other rows with a line break, and blanks at the end of each line are removed.
    fn span_text(&self, start: Place, last: Place, lines: &mut dyn Lines) -> String {
        let trimmed = |text: &str| text.trim_end_matches(' ').to_owned();
        let mut out = String::new();
        let mut line_text = String::new();
        for line in start.line..=last.line {
            let row = lines.row(line).unwrap_or_default();
            let from = if line == start.line { start.col } else { 0 };
            let to = if line == last.line { last.col } else { row.cells.len().saturating_sub(1) };
            if to >= from {
                line_text.push_str(&cells_text(&row, from..=to));
            }
            if line == last.line {
                break;
            }
            if row.wrapped && !self.faults.wrap_newline {
                continue;
            }
            out.push_str(&trimmed(&line_text));
            out.push('\n');
            line_text.clear();
        }
        out.push_str(&trimmed(&line_text));
        out
    }
}

/// The text of `row`'s cells in `cols`; a wide character whose right half starts the range is taken whole.
fn cells_text(row: &Row, cols: RangeInclusive<usize>) -> String {
    let mut text = String::new();
    let start = *cols.start();
    if start > 0 && row.cells.get(start).is_some_and(String::is_empty) {
        text.push_str(&row.cells[start - 1]);
    }
    for col in cols {
        match row.cells.get(col) {
            Some(cell) => text.push_str(cell),
            None => text.push(' '),
        }
    }
    text
}

fn ordered(a: Place, b: Place) -> (Place, Place) {
    if a <= b { (a, b) } else { (b, a) }
}

/// The columns of `row` inside a match of `query`, for drawing the last search's matches.
pub fn matches(row: &Row, query: Option<&str>) -> Vec<usize> {
    let Some(query) = query.filter(|q| !q.is_empty()) else { return Vec::new() };
    let mut text = String::new();
    let mut cols = Vec::new();
    for (col, cell) in row.cells.iter().enumerate() {
        for _ in 0..cell.len() {
            cols.push(col);
        }
        text.push_str(cell);
    }
    let mut out = Vec::new();
    for (at, found) in text.match_indices(query) {
        out.extend(cols[at..at + found.len()].iter().copied());
    }
    out
}

/// A count with its thousands separated by commas (8,292).
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows from plain text, 20 columns wide; a `\` at a row's end marks a soft wrap into the next.
    struct Text(Vec<Row>);

    impl Text {
        fn new(rows: &[&str]) -> Self {
            Self(
                rows.iter()
                    .map(|text| {
                        let (text, wrapped) = text.strip_suffix('\\').map_or((*text, false), |text| (text, true));
                        let mut cells: Vec<String> = Vec::new();
                        for c in text.chars() {
                            cells.push(c.to_string());
                            if c == '日' || c == '本' {
                                cells.push(String::new());
                            }
                        }
                        cells.resize(20, " ".into());
                        Row { cells, wrapped }
                    })
                    .collect(),
            )
        }
    }

    impl Lines for Text {
        fn first(&self) -> u64 {
            0
        }
        fn next(&self) -> u64 {
            self.0.len() as u64
        }
        fn row(&mut self, line: u64) -> Option<Row> {
            self.0.get(line as usize).cloned()
        }
    }

    fn run(keys: KeySet, rows: &[&str], at: (u64, usize), typed: &[Key]) -> (Outcome, CopyMode) {
        let mut text = Text::new(rows);
        let mut mode = CopyMode::open(keys, Faults::default(), Place { line: at.0, col: at.1 }, 0, 10, &mut text);
        let mut last = Outcome::Stay;
        for key in typed {
            last = mode.key(*key, &mut text);
        }
        (last, mode)
    }

    use Key::{Alt, Char, Ctrl};

    #[test]
    fn vi_copies_a_word() {
        let keys = [Char('0'), Char('w'), Char('v'), Char('e'), Char('y')];
        assert_eq!(run(KeySet::Vi, &["alpha beta gamma"], (0, 12), &keys).0, Outcome::Copy("beta".into()));
    }

    #[test]
    fn emacs_copies_a_word() {
        let mut keys = vec![Ctrl('a')];
        keys.extend([Ctrl('f'); 6]);
        keys.extend([Ctrl(' '), Alt('f'), Alt('w')]);
        assert_eq!(run(KeySet::Emacs, &["alpha beta gamma"], (0, 12), &keys).0, Outcome::Copy("beta".into()));
    }

    #[test]
    fn the_other_sets_keys_copy_nothing() {
        let (outcome, mode) = run(KeySet::Vi, &["alpha beta gamma"], (0, 0), &[Ctrl(' '), Alt('w')]);
        assert_eq!((outcome, mode.anchor), (Outcome::Unknown, None));
        let (outcome, mode) = run(KeySet::Emacs, &["alpha beta gamma"], (0, 0), &[Char('v'), Char('y')]);
        assert_eq!((outcome, mode.anchor), (Outcome::Unknown, None));
    }

    #[test]
    fn soft_wraps_join_and_lines_and_blocks_copy() {
        // A soft-wrapped row is full to its last column.
        let rows = ["one two three four f\\", "ive", "six seven"];
        let keys = [Char('v'), Char('j'), Char('j'), Char('$'), Char('y')];
        let copied = run(KeySet::Vi, &rows, (0, 0), &keys).0;
        assert_eq!(copied, Outcome::Copy("one two three four five\nsix seven".into()));
        let keys = [Char('V'), Char('j'), Char('y')];
        assert_eq!(run(KeySet::Vi, &rows, (0, 2), &keys).0, Outcome::Copy("one two three four five\n".into()));
        // A line selection takes whole lines, from either row of a soft-wrapped one.
        let keys = [Char('V'), Char('y')];
        assert_eq!(run(KeySet::Vi, &rows, (0, 2), &keys).0, Outcome::Copy("one two three four five\n".into()));
        assert_eq!(run(KeySet::Vi, &rows, (1, 0), &keys).0, Outcome::Copy("one two three four five\n".into()));
        let keys = [Ctrl('v'), Char('j'), Char('l'), Char('y')];
        assert_eq!(run(KeySet::Vi, &["abcd", "efgh"], (0, 1), &keys).0, Outcome::Copy("bc\nfg".into()));
    }

    #[test]
    fn wide_characters_copy_once() {
        let keys = [Char('v'), Char('l'), Char('l'), Char('y')];
        assert_eq!(run(KeySet::Vi, &["a日本b"], (0, 0), &keys).0, Outcome::Copy("a日本".into()));
    }

    #[test]
    fn search_wraps_round_and_says_when_there_is_none() {
        let rows = ["find me", "other", "find you"];
        let mut keys = vec![Char('/')];
        keys.extend("find".chars().map(Char));
        keys.push(Key::Enter);
        let (_, mode) = run(KeySet::Vi, &rows, (0, 2), &keys);
        assert_eq!(mode.cursor, Place { line: 2, col: 0 });
        let (_, mode) = run(KeySet::Vi, &rows, (0, 2), &[keys.clone(), vec![Char('n')]].concat());
        assert_eq!(mode.cursor, Place { line: 0, col: 0 });
        let (_, mode) = run(KeySet::Vi, &rows, (0, 2), &[Char('/'), Char('z'), Key::Enter]);
        assert_eq!(mode.message.as_deref(), Some("Not found: z"));
    }

    #[test]
    fn counts_have_commas() {
        assert_eq!(thousands(8292), "8,292");
        assert_eq!(thousands(1_000_001), "1,000,001");
        assert_eq!(thousands(42), "42");
    }
}
