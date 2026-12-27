//! One line of text being edited: what every one-line field of the window has in common. The text, its caret and
//! selection, undo, what may go in, and the text an input method is still composing. A field asks it what a key does and
//! never edits the text itself. Nothing here touches the window or the clipboard: a key's answer names what to copy, or
//! that a paste is wanted.
//!
//! A secret field gives neither its text nor its selection out: it copies and cuts nothing, has no primary selection,
//! moves over its whole text instead of word by word, and keeps no undo.
//!
//! Planted faults: `field-old-editing:NAME` lets the one field of that name only type and erase at its end,
//! `field-arrows-ignored` leaves the arrow keys to the place, `field-words-split-on-space` takes only
//! blanks for the ends of words, `field-steps-by-code-point` splits an accent from its letter, `field-no-primary` makes
//! no primary selection, `secret-copies` lets a secret be copied and cut, and `secret-words` moves in it word by word.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::{
    command_input::LineEdit,
    faults::{planted, planted_for},
    field_paste::{self, Rule},
    keys::{Chord, Key},
};

/// What a key did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not a field's key: it is the place's, or goes where it went before.
    Ignored,
    /// Taken, and the text is as it was: the caret or the selection may have moved.
    Kept,
    /// The text changed.
    Changed,
    /// This belongs on the clipboard; the text is as it was.
    Copy(String),
    /// This belongs on the clipboard, and is gone from the text.
    Cut(String),
    /// The clipboard's text is wanted: [`LineField::paste`].
    Paste,
}

/// A one-line field's text and what is being done to it. Places in it are bytes, always between whole letters.
#[derive(Clone, Debug)]
pub struct LineField {
    edit: LineEdit,
    rule: Rule,
    digits: bool,
    secret: bool,
    composing: String,
    /// What a planted fault for one field calls it.
    name: &'static str,
}

impl LineField {
    pub fn new(rule: Rule) -> Self {
        Self { edit: LineEdit::default(), rule, digits: false, secret: false, composing: String::new(), name: "" }
    }

    /// The field takes digits only.
    #[must_use]
    pub fn digits(mut self) -> Self {
        self.digits = true;
        self
    }

    #[must_use]
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    /// Names the field for a planted fault that is meant for it alone.
    pub fn set_name(&mut self, name: &'static str) {
        self.name = name;
    }

    /// The planted fault `field-old-editing:NAME`: the field called NAME only types and erases at its end.
    fn old_editing(&self) -> bool {
        planted_for("field-old-editing", self.name)
    }

    pub fn is_secret(&self) -> bool {
        self.secret
    }

    pub fn text(&self) -> &str {
        self.edit.text()
    }

    pub fn is_empty(&self) -> bool {
        self.edit.is_empty()
    }

    /// The caret's place.
    pub fn caret(&self) -> usize {
        self.edit.cursor()
    }

    /// The selected bytes; None when nothing is selected.
    pub fn selection(&self) -> Option<Range<usize>> {
        let (from, to) = self.edit.selection();
        (from != to).then_some(from..to)
    }

    /// What the primary selection holds after a selection was made: the selected text, never a secret's.
    pub fn primary(&self) -> Option<&str> {
        if (self.secret && !planted("secret-copies")) || planted("field-no-primary") {
            return None;
        }
        self.selection().map(|range| &self.text()[range])
    }

    /// Another text altogether, as when a field opens or is emptied: the caret at its end, nothing to undo.
    pub fn set(&mut self, text: &str) {
        self.edit.set(text);
        self.edit.forget();
        self.composing.clear();
    }

    /// Nothing before now can be undone.
    pub fn forget(&mut self) {
        self.edit.forget();
    }

    pub fn select_all(&mut self) {
        self.edit.select(0, self.text().len());
    }

    // ----- text going in

    /// Typed text, or what an input method finished, in the selection's place. False when none of it may go in.
    pub fn insert(&mut self, typed: &str) -> bool {
        self.composing.clear();
        let clean: String = typed.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() || (self.digits && !clean.chars().all(|c| c.is_ascii_digit())) || !self.fits(&clean) {
            return false;
        }
        self.put(&clean);
        true
    }

    /// The clipboard's text in the selection's place, by the field's rule: whole or not at all. True when the text
    /// changed; the error says why a paste was refused.
    pub fn paste(&mut self, text: &str) -> Result<bool, String> {
        let rest = {
            let selected = self.selection().unwrap_or(0..0);
            let mut rest = self.text().to_owned();
            rest.replace_range(selected, "");
            rest
        };
        // A line number copied with blanks around it is still one.
        let text = if self.digits { text.trim() } else { text };
        let clean = match field_paste::cleaned(&rest, text, &self.rule) {
            Ok(clean) => clean,
            Err(why) => {
                if planted("paste-refused-deselects") {
                    self.edit.select(self.caret(), self.caret());
                }
                return Err(why);
            }
        };
        if self.digits && !clean.chars().all(|c| c.is_ascii_digit()) {
            return Err("Not pasted: Go to line takes a line number.".to_owned());
        }
        if clean.is_empty() {
            return Ok(false);
        }
        self.composing.clear();
        self.put(&clean);
        Ok(true)
    }

    fn fits(&self, more: &str) -> bool {
        let gone = self.selection().map_or("", |range| &self.text()[range]);
        self.rule.limit.holds(self.text(), gone, more)
    }

    fn put(&mut self, text: &str) {
        self.edit.insert(text);
        self.keep_secret();
    }

    fn remove(&mut self, range: Range<usize>) -> bool {
        if range.is_empty() {
            return false;
        }
        self.edit.replace(range, "");
        self.keep_secret();
        true
    }

    /// Nothing of a secret stays behind to be undone.
    fn keep_secret(&mut self) {
        if self.secret {
            self.edit.forget();
        }
    }

    // ----- the input method

    /// The text an input method is composing at the caret, not part of the text yet.
    pub fn composing(&self) -> &str {
        &self.composing
    }

    pub fn compose(&mut self, text: &str) {
        self.composing = text.chars().filter(|c| !c.is_control()).collect();
    }

    // ----- moving

    /// A click, or with `extend` a Shift+click or a drag, at byte `at`.
    pub fn place(&mut self, at: usize, extend: bool) {
        if self.old_editing() {
            return;
        }
        let at = self.whole(at);
        let anchor = if extend { self.edit.anchor() } else { at };
        self.edit.select(anchor, at);
    }

    /// A double click at byte `at`: the word there, or the run of blanks or of signs; all of a secret.
    pub fn select_word(&mut self, at: usize) {
        if self.guarded() {
            self.select_all();
            return;
        }
        let at = self.whole(at);
        let letters: Vec<(usize, &str)> = self.text().grapheme_indices(true).collect();
        // Past the last letter the click is on that letter.
        let Some(here) = letters.iter().rposition(|(start, _)| *start <= at) else { return };
        let here = if at == self.text().len() { letters.len() - 1 } else { here };
        let kind = class(letters[here].1);
        let first = letters[..here].iter().rposition(|(_, letter)| class(letter) != kind).map_or(0, |i| i + 1);
        let last = letters[here..].iter().position(|(_, letter)| class(letter) != kind).map(|i| here + i);
        let end = last.map_or(self.text().len(), |i| letters[i].0);
        self.edit.select(letters[first].0, end);
    }

    /// Whether word by word movement would tell something about the text.
    fn guarded(&self) -> bool {
        self.secret && !planted("secret-words")
    }

    /// `at`, or the start of the letter it is inside.
    fn whole(&self, at: usize) -> usize {
        if at >= self.text().len() {
            return self.text().len();
        }
        self.text().grapheme_indices(true).map(|(start, _)| start).take_while(|start| *start <= at).last().unwrap_or(0)
    }

    fn before(&self, at: usize) -> usize {
        let head = &self.text()[..at];
        if planted("field-steps-by-code-point") {
            return head.char_indices().next_back().map_or(0, |(i, _)| i);
        }
        head.grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    fn after(&self, at: usize) -> usize {
        let tail = &self.text()[at..];
        if planted("field-steps-by-code-point") {
            return tail.chars().next().map_or(at, |c| at + c.len_utf8());
        }
        tail.graphemes(true).next().map_or(at, |letter| at + letter.len())
    }

    /// The start of the word before `at`.
    fn word_before(&self, at: usize) -> usize {
        if self.guarded() {
            return 0;
        }
        let mut found = at;
        let mut inside = false;
        for (start, letter) in self.text()[..at].grapheme_indices(true).rev() {
            let word = class(letter) == Class::Word;
            if inside && !word {
                break;
            }
            inside |= word;
            found = start;
        }
        found
    }

    /// The end of the word after `at`.
    fn word_after(&self, at: usize) -> usize {
        if self.guarded() {
            return self.text().len();
        }
        let mut inside = false;
        for (start, letter) in self.text()[at..].grapheme_indices(true) {
            let word = class(letter) == Class::Word;
            if inside && !word {
                return at + start;
            }
            inside |= word;
        }
        self.text().len()
    }

    // ----- keys

    /// What `chord` does, with the text the key types, if any. A place looks at its own keys first.
    pub fn key(&mut self, chord: Option<Chord>, typed: Option<&str>) -> Outcome {
        let Some(chord) = chord else {
            return self.typed(typed);
        };
        let (ctrl, shift) = (chord.mods.ctrl, chord.mods.shift);
        if chord.mods.alt {
            return Outcome::Ignored;
        }
        if self.old_editing()
            && !matches!(
                (chord.key, ctrl),
                (Key::Backspace, false) | (Key::Char('a' | 'v'), true) | (Key::Char(_), false)
            )
        {
            return Outcome::Ignored;
        }
        match chord.key {
            Key::Left | Key::Right if !planted("field-arrows-ignored") => self.arrow(chord.key == Key::Right, ctrl, shift),
            Key::Home if !ctrl => self.go(0, shift),
            Key::End if !ctrl => self.go(self.text().len(), shift),
            Key::Backspace => self.erase(false, ctrl),
            Key::Delete if !shift => self.erase(true, ctrl),
            Key::Insert if shift && !ctrl => Outcome::Paste,
            Key::Insert if ctrl && !shift => self.copy(false),
            Key::Char('a') if ctrl && !shift => {
                self.select_all();
                Outcome::Kept
            }
            Key::Char('c') if ctrl => self.copy(false),
            Key::Char('x') if ctrl && !shift => self.copy(true),
            Key::Char('v') if ctrl => Outcome::Paste,
            Key::Char('z') if ctrl => self.undo(shift),
            Key::Char(_) if !ctrl => self.typed(typed),
            _ => Outcome::Ignored,
        }
    }

    fn typed(&mut self, typed: Option<&str>) -> Outcome {
        match typed.filter(|text| text.chars().any(|c| !c.is_control())) {
            Some(text) if self.insert(text) => Outcome::Changed,
            // A letter that may not go in is still the field's, never the pane's behind it.
            Some(_) => Outcome::Kept,
            None => Outcome::Ignored,
        }
    }

    fn go(&mut self, to: usize, extend: bool) -> Outcome {
        let anchor = if extend { self.edit.anchor() } else { to };
        self.edit.select(anchor, to);
        Outcome::Kept
    }

    fn arrow(&mut self, right: bool, word: bool, extend: bool) -> Outcome {
        let at = self.caret();
        let to = match (word, right, self.selection()) {
            // An arrow alone leaves a selection at its end on that side.
            (false, true, Some(selected)) if !extend => selected.end,
            (false, false, Some(selected)) if !extend => selected.start,
            (true, true, _) => self.word_after(at),
            (true, false, _) => self.word_before(at),
            (false, true, _) => self.after(at),
            (false, false, _) => self.before(at),
        };
        self.go(to, extend)
    }

    fn erase(&mut self, forward: bool, word: bool) -> Outcome {
        let at = self.caret();
        let range = match self.selection() {
            Some(selected) => selected,
            None if forward => at..if word { self.word_after(at) } else { self.after(at) },
            None => (if word { self.word_before(at) } else { self.before(at) })..at,
        };
        if self.remove(range) { Outcome::Changed } else { Outcome::Kept }
    }

    /// Copies the selection, or with `cut` takes it out too. With nothing selected the key is the place's.
    fn copy(&mut self, cut: bool) -> Outcome {
        let Some(range) = self.selection() else {
            return Outcome::Ignored;
        };
        if self.secret && !planted("secret-copies") {
            return Outcome::Kept;
        }
        let text = self.text()[range.clone()].to_owned();
        if cut {
            self.remove(range);
            Outcome::Cut(text)
        } else {
            Outcome::Copy(text)
        }
    }

    fn undo(&mut self, redo: bool) -> Outcome {
        let before = self.text().to_owned();
        if redo {
            self.edit.redo();
        } else {
            self.edit.undo();
        }
        if self.text() == before { Outcome::Kept } else { Outcome::Changed }
    }
}

/// What a letter counts as for words.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Blank,
    Sign,
}

/// A word is a run of letters, digits and `_`, an accent counted with its letter.
fn class(letter: &str) -> Class {
    match letter.chars().next() {
        Some(c) if c.is_whitespace() => Class::Blank,
        Some(_) if planted("field-words-split-on-space") => Class::Word,
        Some(c) if c.is_alphanumeric() || c == '_' => Class::Word,
        _ => Class::Sign,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        field_paste::{LINE, SECRET},
        keys::Mods,
    };

    const S: &str = "cargo test -p boltty";
    const SHIFT: Mods = Mods { shift: true, ..Mods::NONE };

    fn field(text: &str) -> LineField {
        let mut field = LineField::new(LINE);
        field.set(text);
        field
    }

    fn press(field: &mut LineField, mods: Mods, key: Key, times: usize) -> Outcome {
        (0..times).map(|_| field.key(Some(Chord::new(mods, key)), None)).last().unwrap()
    }

    fn typed(field: &mut LineField, text: &str) {
        for c in text.chars() {
            field.key(Some(Chord::new(Mods::NONE, Key::Char(c.to_ascii_lowercase()))), Some(&c.to_string()));
        }
    }

    #[test]
    fn arrows_home_and_end_move_the_caret() {
        let mut f = field(S);
        press(&mut f, Mods::NONE, Key::Left, 3);
        assert_eq!(f.caret(), 17);
        typed(&mut f, "X");
        assert_eq!((f.text(), f.caret()), ("cargo test -p bolXtty", 18));
        press(&mut f, Mods::NONE, Key::Backspace, 1);
        press(&mut f, Mods::NONE, Key::Right, 10);
        assert_eq!((f.text(), f.caret()), (S, 20));
        press(&mut f, Mods::NONE, Key::Home, 1);
        typed(&mut f, "A");
        press(&mut f, Mods::NONE, Key::End, 1);
        typed(&mut f, "Z");
        assert_eq!((f.text(), f.caret()), ("Acargo test -p bolttyZ", 22));
    }

    #[test]
    fn words_are_letters_digits_and_underscores() {
        let mut f = field(S);
        let at = |f: &mut LineField, key| {
            press(f, Mods::CTRL, key, 1);
            f.caret()
        };
        assert_eq!([(); 5].map(|()| at(&mut f, Key::Left)), [14, 12, 6, 0, 0]);
        assert_eq!([(); 5].map(|()| at(&mut f, Key::Right)), [5, 10, 13, 20, 20]);
        press(&mut f, Mods::CTRL, Key::Backspace, 2);
        assert_eq!((f.text(), f.caret()), ("cargo test -", 12));
        press(&mut f, Mods::NONE, Key::Home, 1);
        press(&mut f, Mods::CTRL, Key::Delete, 1);
        assert_eq!((f.text(), f.caret()), (" test -", 0));
    }

    #[test]
    fn shift_selects_and_typing_replaces() {
        let mut f = field(S);
        press(&mut f, SHIFT, Key::Left, 3);
        assert_eq!(f.selection(), Some(17..20));
        typed(&mut f, "X");
        assert_eq!((f.text(), f.selection()), ("cargo test -p bolX", None));
        let mut f = field(S);
        press(&mut f, SHIFT, Key::Home, 1);
        assert_eq!(f.selection(), Some(0..20));
        press(&mut f, Mods::NONE, Key::Left, 1);
        assert_eq!((f.caret(), f.selection()), (0, None));
        press(&mut f, SHIFT, Key::End, 1);
        press(&mut f, Mods::NONE, Key::Right, 1);
        assert_eq!((f.caret(), f.selection()), (20, None));
        press(&mut f, Mods::CTRL_SHIFT, Key::Left, 1);
        assert_eq!(f.selection(), Some(14..20));
    }

    #[test]
    fn copy_cut_and_paste() {
        let mut f = field(S);
        assert_eq!(press(&mut f, Mods::CTRL, Key::Char('c'), 1), Outcome::Ignored);
        assert_eq!(press(&mut f, Mods::CTRL, Key::Char('x'), 1), Outcome::Ignored);
        press(&mut f, Mods::CTRL_SHIFT, Key::Left, 1);
        for (mods, key) in [(Mods::CTRL, Key::Char('c')), (Mods::CTRL_SHIFT, Key::Char('c')), (Mods::CTRL, Key::Insert)] {
            assert_eq!(press(&mut f, mods, key, 1), Outcome::Copy("boltty".into()));
        }
        assert_eq!(f.primary(), Some("boltty"));
        assert_eq!(press(&mut f, Mods::CTRL, Key::Char('x'), 1), Outcome::Cut("boltty".into()));
        assert_eq!((f.text(), f.caret()), ("cargo test -p ", 14));
        for (mods, key) in [(Mods::CTRL, Key::Char('v')), (Mods::CTRL_SHIFT, Key::Char('v')), (SHIFT, Key::Insert)] {
            assert_eq!(press(&mut f, mods, key, 1), Outcome::Paste);
        }
        press(&mut f, Mods::NONE, Key::Home, 1);
        assert_eq!(f.paste("my\n "), Ok(true));
        assert_eq!((f.text(), f.caret()), ("my cargo test -p ", 3));
        // The place's own keys.
        assert_eq!(press(&mut f, SHIFT, Key::Delete, 1), Outcome::Ignored);
        assert_eq!(press(&mut f, Mods::CTRL_SHIFT, Key::Char('x'), 1), Outcome::Ignored);
    }

    #[test]
    fn a_paste_fits_after_what_it_replaces() {
        let mut f = LineField::new(Rule::search(5));
        f.set("abcde");
        assert!(f.paste("x").is_err());
        f.select_all();
        assert_eq!((f.paste("vwxyz"), f.text()), (Ok(true), "vwxyz"));
        assert!(!f.insert("!"));
        assert_eq!(f.text(), "vwxyz");
    }

    #[test]
    fn letters_stay_whole() {
        // a, e with its accent, a hand with its skin tone, b.
        let mut f = field("ae\u{301}\u{1f44d}\u{1f3fd}b");
        let places: Vec<usize> = (0..4)
            .map(|_| {
                press(&mut f, Mods::NONE, Key::Left, 1);
                f.text()[..f.caret()].chars().count()
            })
            .collect();
        assert_eq!(places, [5, 3, 1, 0]);
        press(&mut f, Mods::NONE, Key::End, 1);
        press(&mut f, Mods::NONE, Key::Left, 1);
        press(&mut f, Mods::NONE, Key::Backspace, 1);
        assert_eq!(f.text(), "ae\u{301}b");
        f.place(2, false);
        assert_eq!(f.caret(), 1);
    }

    #[test]
    fn clicks_take_a_place_a_word_or_a_stretch() {
        let mut f = field(S);
        f.select_word(8);
        assert_eq!(f.selection(), Some(6..10));
        f.select_word(12);
        assert_eq!(f.selection(), Some(12..13));
        f.select_word(20);
        assert_eq!(f.selection(), Some(14..20));
        f.place(6, false);
        f.place(10, true);
        assert_eq!(f.selection(), Some(6..10));
        field("").select_word(0);
    }

    #[test]
    fn undo_goes_back_by_change() {
        let mut f = field("");
        typed(&mut f, "ab");
        f.select_all();
        typed(&mut f, "X");
        assert_eq!(press(&mut f, Mods::CTRL, Key::Char('z'), 1), Outcome::Changed);
        assert_eq!(f.text(), "ab");
        press(&mut f, Mods::CTRL_SHIFT, Key::Char('z'), 1);
        assert_eq!(f.text(), "X");
        f.set("new");
        assert_eq!(press(&mut f, Mods::CTRL, Key::Char('z'), 1), Outcome::Kept);
    }

    #[test]
    fn a_secret_stays_in_its_field() {
        let mut f = LineField::new(SECRET).secret();
        typed(&mut f, "alpha beta");
        f.select_all();
        for (mods, key) in [
            (Mods::CTRL, Key::Char('c')),
            (Mods::CTRL_SHIFT, Key::Char('c')),
            (Mods::CTRL, Key::Insert),
            (Mods::CTRL, Key::Char('x')),
        ] {
            assert_eq!(press(&mut f, mods, key, 1), Outcome::Kept);
        }
        assert_eq!((f.text(), f.primary()), ("alpha beta", None));
        f.select_word(2);
        assert_eq!(f.selection(), Some(0..10));
        press(&mut f, Mods::NONE, Key::End, 1);
        press(&mut f, Mods::CTRL, Key::Left, 1);
        assert_eq!(f.caret(), 0);
        press(&mut f, Mods::CTRL, Key::Delete, 1);
        assert_eq!(press(&mut f, Mods::CTRL, Key::Char('z'), 1), Outcome::Kept);
        assert_eq!(f.text(), "");
    }

    #[test]
    fn a_number_field_takes_digits() {
        let mut f = LineField::new(LINE).digits();
        typed(&mut f, "1a2");
        assert_eq!(f.text(), "12");
        assert_eq!(f.paste(" 34\n"), Ok(true));
        assert!(f.paste("x").is_err());
        assert_eq!(f.text(), "1234");
    }

    #[test]
    fn composed_text_is_not_text_yet() {
        let mut f = field("ab");
        f.compose("zhong");
        assert_eq!((f.text(), f.composing()), ("ab", "zhong"));
        assert!(f.insert("\u{4e2d}"));
        assert_eq!((f.text(), f.composing()), ("ab\u{4e2d}", ""));
    }
}
