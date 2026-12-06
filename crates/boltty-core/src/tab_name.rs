//! The names users give tabs: what a saved name keeps, shared by the window's field and the owner API so both save the
//! same thing.

use crate::faults;

/// The most characters (Unicode scalar values) a name keeps.
pub const MAX_CHARS: usize = 64;

/// Whether `c` never belongs in a name: a control character (C0, DEL, C1) or a bidirectional control (the embeddings
/// and overrides U+202A to U+202E, the isolates U+2066 to U+2069, the marks U+200E, U+200F and U+061C), which would
/// reorder the text drawn around the name.
fn dropped(c: char) -> bool {
    matches!(c,
        '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        | '\u{200e}' | '\u{200f}' | '\u{61c}')
}

/// The name `raw` saves as: its controls and bidi controls dropped, spaces at both ends cut, at most [`MAX_CHARS`]
/// characters. None when nothing is left, which clears a tab's name.
pub fn clean(raw: &str) -> Option<String> {
    // The planted faults `raw-bidi-name` and `name-keeps-bidi` keep the bidi controls, `no-trim` keeps the spaces at
    // the ends.
    let keep_bidi = faults::planted("raw-bidi-name") || faults::planted("name-keeps-bidi");
    let kept: String = raw.chars().filter(|c| !dropped(*c) || (keep_bidi && !c.is_control())).collect();
    if faults::planted("no-trim") {
        let cut: String = kept.chars().take(MAX_CHARS).collect();
        return (!cut.is_empty()).then_some(cut);
    }
    let cut: String = kept.trim().chars().take(MAX_CHARS).collect();
    let cut = cut.trim_end();
    (!cut.is_empty()).then(|| cut.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_as_they_are_saved() {
        assert_eq!(clean("  Build  ").as_deref(), Some("Build"));
        assert_eq!(clean("x\u{1b}y\tz\n").as_deref(), Some("xyz"));
        assert_eq!(clean("a\u{85}b").as_deref(), Some("ab"));
        assert_eq!(clean("\u{202e}abc\u{200e}").as_deref(), Some("abc"));
        assert_eq!(clean(&"a".repeat(100)).as_deref(), Some("a".repeat(64).as_str()));
        assert_eq!(clean(&"\u{e9}".repeat(70)).as_deref(), Some("\u{e9}".repeat(64).as_str()));
        assert_eq!(clean(""), None);
        assert_eq!(clean(" \u{1b}\u{202e} "), None);
        // The cut leaves no space at the end.
        assert_eq!(clean(&format!("{} b", "a".repeat(63))).as_deref(), Some("a".repeat(63).as_str()));
    }
}
