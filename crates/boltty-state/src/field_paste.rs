//! A paste into a field the window draws itself: what of the clipboard's text goes in, and where. Every such field uses
//! [`paste`], with the [`Rule`] for its kind. A paste goes in whole or not at all: one that would not fit, or has line
//! breaks the field cannot take, changes nothing and gives the words that say why.
//!
//! Planted faults: `paste-keeps-controls` puts line breaks and control characters into a one-line field,
//! `paste-cuts-long` inserts what fits of a text that is too long, `paste-joins-lines` joins the lines a field should
//! refuse, and `paste-refused-deselects` ends the selection at a refused paste.

use crate::faults::planted;

/// The most a one-line field holds after a paste, in bytes: a path's longest length on Linux.
pub const FIELD_LIMIT: usize = 4096;

/// What becomes of the line breaks between a paste's lines. The ones at its end are never text of a one-line field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Breaks {
    /// Left out: a name, a search, a path.
    Drop,
    /// One space each: a sentence.
    Space,
    /// Kept: a text area.
    Keep,
    /// Kept, and so is every other control character: the field says itself what is wrong with them.
    Raw,
    /// The paste is refused with these words: joined lines would be another command, or another key.
    Refuse(&'static str),
}

/// The most text a field holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Bytes(usize),
    Characters(usize),
}

impl Limit {
    /// Whether `text` without `gone`, a part of it, has room for `more`.
    pub(crate) fn holds(self, text: &str, gone: &str, more: &str) -> bool {
        match self {
            Limit::Bytes(most) => text.len() - gone.len() + more.len() <= most,
            Limit::Characters(most) => text.chars().count() - gone.chars().count() + more.chars().count() <= most,
        }
    }

    fn refusal(self) -> String {
        let (most, unit) = match self {
            Limit::Bytes(most) => (most, "bytes"),
            Limit::Characters(most) => (most, "characters"),
        };
        format!("Not pasted: this field holds at most {} {unit}.", grouped(most))
    }
}

/// How one kind of field takes a paste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub breaks: Breaks,
    /// White space around the text is left out: a key copied from a web page.
    pub trim: bool,
    pub limit: Limit,
}

/// A name, a filter, a search or a path.
pub const LINE: Rule = Rule { breaks: Breaks::Drop, trim: false, limit: Limit::Bytes(FIELD_LIMIT) };
/// A name that is refused, never changed: what is wrong with it stays to be seen.
pub const RAW: Rule = Rule { breaks: Breaks::Raw, ..LINE };
/// A question in words.
pub const QUESTION: Rule = Rule { breaks: Breaks::Space, ..LINE };
/// A command line, or a program's password read, that holds one line.
pub const COMMAND: Rule = Rule { breaks: Breaks::Refuse("Paste one line at a time here."), ..LINE };
/// A provider's key or a sign-in code.
pub const SECRET: Rule =
    Rule { breaks: Breaks::Refuse("Not pasted: the text has more than one line."), trim: true, ..LINE };

impl Rule {
    /// A search that holds at most `most` bytes.
    pub const fn search(most: usize) -> Self {
        Self { limit: Limit::Bytes(most), ..LINE }
    }

    /// A text area that holds at most `most` characters.
    pub const fn area(most: usize) -> Self {
        Self { breaks: Breaks::Keep, trim: false, limit: Limit::Characters(most) }
    }
}

/// Puts the clipboard's `text` after what `field` holds, or in its place when all of it is `selected` (which a paste
/// ends). True when it changed the field, false when the text holds nothing to insert; the error says why a paste was
/// refused, and then the field and its selection are as before.
///
/// Control characters are left out. A tab becomes a space where words matter ([`Breaks::Space`] and
/// [`Breaks::Refuse`]). A one-line field also leaves out the marks that reorder the text drawn around them.
pub fn paste(field: &mut String, selected: &mut bool, text: &str, rule: &Rule) -> Result<bool, String> {
    let outcome = insert(field, selected, text, rule);
    if outcome.is_err() && planted("paste-refused-deselects") {
        *selected = false;
    }
    outcome
}

fn insert(field: &mut String, selected: &mut bool, text: &str, rule: &Rule) -> Result<bool, String> {
    let clean = cleaned(if *selected { "" } else { field }, text, rule)?;
    if clean.is_empty() {
        return Ok(false);
    }
    if std::mem::take(selected) {
        field.clear();
    }
    field.push_str(&clean);
    Ok(true)
}

/// What of the clipboard's `text` goes into a field that keeps `held` beside it, "" when nothing does.
pub(crate) fn cleaned(held: &str, text: &str, rule: &Rule) -> Result<String, String> {
    let text = if rule.trim { text.trim() } else { text };
    let text = if rule.breaks == Breaks::Keep { text } else { text.trim_end_matches(is_break) };
    let held = match rule.limit {
        Limit::Bytes(_) => held.len(),
        Limit::Characters(_) => held.chars().count(),
    };
    let mut clean = String::new();
    let mut size = held;
    let mut after_return = false;
    for c in text.chars() {
        // A carriage return and a newline are one line break.
        let second_half = after_return && c == '\n';
        after_return = c == '\r';
        let kept = match c {
            c if rule.breaks == Breaks::Raw => Some(c),
            _ if second_half => None,
            c if rule.breaks == Breaks::Drop && planted("paste-keeps-controls") => Some(c),
            c if is_break(c) => match rule.breaks {
                Breaks::Drop | Breaks::Raw => None,
                Breaks::Space => Some(' '),
                Breaks::Keep => Some('\n'),
                Breaks::Refuse(_) if planted("paste-joins-lines") => None,
                Breaks::Refuse(why) => return Err(why.to_owned()),
            },
            '\t' if rule.breaks != Breaks::Drop => Some(' '),
            c if c.is_control() || (rule.breaks != Breaks::Keep && reorders(c)) => None,
            c => Some(c),
        };
        let Some(kept) = kept else {
            continue;
        };
        let (added, most) = match rule.limit {
            Limit::Bytes(most) => (kept.len_utf8(), most),
            Limit::Characters(most) => (1, most),
        };
        size += added;
        // Checked while reading, so a huge clipboard is given up at the field's limit.
        if size > most {
            if planted("paste-cuts-long") {
                break;
            }
            return Err(rule.limit.refusal());
        }
        clean.push(kept);
    }
    Ok(clean)
}

fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The bidirectional embeddings, overrides and isolates.
fn reorders(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// A number with a comma between its thousands.
fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` pasted into a field holding `held`: the outcome, the field and whether it is still selected.
    fn after(held: &str, mut selected: bool, text: &str, rule: &Rule) -> (Result<bool, String>, String, bool) {
        let mut field = held.to_owned();
        let outcome = paste(&mut field, &mut selected, text, rule);
        (outcome, field, selected)
    }

    #[test]
    fn a_paste_follows_the_text_or_replaces_the_selection() {
        assert_eq!(after("crg", false, "bd", &LINE), (Ok(true), "crgbd".into(), false));
        assert_eq!(after("crg", true, "gix cargo", &LINE), (Ok(true), "gix cargo".into(), false));
        assert_eq!(after("crg", true, "\n\u{1b}", &LINE), (Ok(false), "crg".into(), true));
    }

    #[test]
    fn line_breaks_go_by_the_kind_of_field() {
        assert_eq!(after("", false, "crg\nbd\t", &LINE).1, "crgbd");
        assert_eq!(after("", false, "a\u{202e}b\u{2028}c", &LINE).1, "abc");
        assert_eq!(after("", false, "why does\r\nthis fail\n", &QUESTION).1, "why does this fail");
        assert_eq!(after("", false, "one\r\n\ttwo\n", &Rule::area(20)).1, "one\n two\n");
        assert_eq!(after("ls ", false, "-la\r\n", &COMMAND).1, "ls -la");
        assert_eq!(after("ls", false, "rm a\nb", &COMMAND), (Err("Paste one line at a time here.".into()), "ls".into(), false));
        assert_eq!(after("", false, " \n key-1 \n", &SECRET).1, "key-1");
        assert_eq!(after("k", true, "key\n1", &SECRET), (Err("Not pasted: the text has more than one line.".into()), "k".into(), true));
    }

    #[test]
    fn a_paste_that_does_not_fit_changes_nothing() {
        let most = "x".repeat(FIELD_LIMIT);
        assert_eq!(after("", false, &most, &LINE).0, Ok(true));
        assert_eq!(after(&most, true, &most, &LINE).0, Ok(true));
        let refused = Err("Not pasted: this field holds at most 4,096 bytes.".to_owned());
        assert_eq!(after("a", false, &most, &LINE), (refused, "a".into(), false));
        assert_eq!(after("", false, "\u{e9}\u{e9}\u{e9}", &Rule::area(3)).0, Ok(true));
        assert_eq!(
            after("", false, "four", &Rule::area(3)).0,
            Err("Not pasted: this field holds at most 3 characters.".into())
        );
        assert_eq!(
            after("", false, &"y".repeat(1 << 20), &Rule::search(256)).0,
            Err("Not pasted: this field holds at most 256 bytes.".into())
        );
    }
}
