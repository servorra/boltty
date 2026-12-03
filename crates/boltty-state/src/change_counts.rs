//! How a work tree's change counts are worded: the side tabs' badge ("+11 −8"), the input's chip ("8 files +11 −8")
//! and the Changes tool's totals. A count under 10,000 reads in full; from there it reads in thousands, rounded to the
//! nearest (12,345 is "12k", 12,500 "13k"), so a long number never takes the room of the branch.

/// The minus sign the counts use (U+2212), as a typographic minus: a hyphen would read as a range or a dash.
pub const MINUS: char = '\u{2212}';

/// One count as drawn: "9999", then "10k".
pub fn number(count: usize) -> String {
    if count < 10_000 {
        count.to_string()
    } else {
        format!("{}k", (count + 500) / 1000)
    }
}

/// "+A −D" with a side left out when it is zero; empty when no line changed.
pub fn lines(added: usize, removed: usize) -> String {
    match (added, removed) {
        (0, 0) => String::new(),
        (a, 0) => format!("+{}", number(a)),
        (0, d) => format!("{MINUS}{}", number(d)),
        (a, d) => format!("+{} {MINUS}{}", number(a), number(d)),
    }
}

/// The input chip's words: "8 files +11 −8", "1 file", or "1 file +4"; empty for a clean tree.
pub fn chip(files: usize, added: usize, removed: usize) -> String {
    if files == 0 {
        return String::new();
    }
    let noun = if files == 1 { "file" } else { "files" };
    let counts = lines(added, removed);
    if counts.is_empty() {
        format!("{files} {noun}")
    } else {
        format!("{files} {noun} {counts}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_as_they_are_worded() {
        assert_eq!(lines(11, 8), "+11 \u{2212}8");
        assert_eq!(lines(0, 2), "\u{2212}2");
        assert_eq!(lines(3, 0), "+3");
        assert_eq!(lines(0, 0), "");
        assert_eq!(lines(12_345, 0), "+12k");
        assert_eq!(lines(9_999, 0), "+9999");
        assert_eq!(lines(10_000, 0), "+10k");
        assert_eq!(lines(12_500, 0), "+13k");
        assert_eq!(lines(2_097_152, 0), "+2097k");
        assert_eq!(chip(8, 11, 8), "8 files +11 \u{2212}8");
        assert_eq!(chip(1, 4, 0), "1 file +4");
        assert_eq!(chip(1, 0, 0), "1 file");
        assert_eq!(chip(0, 0, 0), "");
        assert_eq!(chip(1, 12_345, 0), "1 file +12k");
    }
}
