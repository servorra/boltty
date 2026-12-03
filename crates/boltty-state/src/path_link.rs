//! `path:line` links in terminal output: the word under a click read as a file and a place in it
//! (`src/main.rs:2:5`, `/tmp/notes.txt:12`, `~/x.py:3`), resolved against the folder of the pane that printed it,
//! and whether the file lies outside that pane's project.
//!
//! A relative path needs the pane's folder: when the shell has not said where it is (no OSC 7, or the folder was
//! removed), the link is refused with [`UNKNOWN_DIRECTORY`] rather than guessed from the window's own folder.

use std::path::{Path, PathBuf};

use crate::project::worktree_of;

/// Why a relative link cannot be followed: the pane's folder is not known.
pub const UNKNOWN_DIRECTORY: &str = "unknown directory";

/// A file and a place in it, as printed: 1-based line and column (column 1 when none was printed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathLink {
    pub path: String,
    pub line: usize,
    pub column: usize,
}

/// Characters a link may be wrapped in, dropped from its start.
const OPENERS: &[char] = &['(', '[', '{', '<', '"', '\'', '`', '\u{201c}', '\u{2018}'];
/// Punctuation after a link in prose, dropped from its end.
const CLOSERS: &[char] = &[
    ')', ']', '}', '>', '"', '\'', '`', '\u{201d}', '\u{2019}', '.', ',', ';', ':', '!', '?',
];

/// The link in the word under column `col` of one screen row's characters, if that word is one.
pub fn link_at(row: &[char], col: usize) -> Option<PathLink> {
    let boundary = |c: char| c.is_whitespace() || c.is_control();
    if col >= row.len() || boundary(row[col]) {
        return None;
    }
    let mut start = col;
    while start > 0 && !boundary(row[start - 1]) {
        start -= 1;
    }
    let mut end = col + 1;
    while end < row.len() && !boundary(row[end]) {
        end += 1;
    }
    let word: String = row[start..end].iter().collect();
    parse(&word)
}

/// `word` read as `path:line` or `path:line:column`, with wrapping brackets, quotes and trailing punctuation
/// dropped; None for anything else.
pub fn parse(word: &str) -> Option<PathLink> {
    let word = word.trim_start_matches(OPENERS).trim_end_matches(CLOSERS);
    let number = |text: &str| -> Option<usize> {
        (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse().ok())
            .flatten()
            .filter(|&n| n >= 1)
    };
    let (rest, last) = word.rsplit_once(':')?;
    let last = number(last)?;
    let (path, line, column) = match rest.rsplit_once(':') {
        Some((path, line)) if number(line).is_some() => (path, number(line)?, last),
        _ => (rest, last, 1),
    };
    (!path.is_empty()).then(|| PathLink {
        path: path.to_owned(),
        line,
        column,
    })
}

/// The file a link names: an absolute path as it is, `~/` under `home`, anything else under `cwd`, the pane's
/// folder. Err([`UNKNOWN_DIRECTORY`]) for a relative path when the folder is not known.
pub fn resolve(
    path: &str,
    cwd: Option<&Path>,
    home: Option<&Path>,
) -> Result<PathBuf, &'static str> {
    if Path::new(path).is_absolute() {
        return Ok(PathBuf::from(path));
    }
    if let (Some(rest), Some(home)) = (path.strip_prefix("~/"), home) {
        return Ok(home.join(rest));
    }
    cwd.map(|cwd| cwd.join(path)).ok_or(UNKNOWN_DIRECTORY)
}

/// Whether `file` lies outside the project of `cwd`, the pane's folder: its git work tree, or the folder itself
/// when it is in none. Both are compared after links are followed, so a link inside the project to a folder beside
/// it counts as outside.
pub fn outside(file: &Path, cwd: &Path) -> bool {
    let root = worktree_of(cwd)
        .or_else(|| cwd.canonicalize().ok())
        .unwrap_or_else(|| cwd.to_path_buf());
    let file = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    !file.starts_with(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(path: &str, line: usize, column: usize) -> Option<PathLink> {
        Some(PathLink {
            path: path.into(),
            line,
            column,
        })
    }

    #[test]
    fn a_word_is_read_with_its_line_and_column() {
        assert_eq!(parse("src/main.rs:2:5"), link("src/main.rs", 2, 5));
        assert_eq!(parse("/tmp/a.txt:12"), link("/tmp/a.txt", 12, 1));
        assert_eq!(parse("(src/lib.rs:7:1)."), link("src/lib.rs", 7, 1));
        assert_eq!(parse("src/main.rs:2:5:"), link("src/main.rs", 2, 5));
        assert_eq!(parse("src/main.rs"), None);
        assert_eq!(parse("src/main.rs:0"), None);
        assert_eq!(parse(":3"), None);
        assert_eq!(parse("main.rs:x"), None);
        assert_eq!(parse("12:30"), link("12", 30, 1));
    }

    #[test]
    fn the_word_under_the_click_is_the_one_read() {
        let row: Vec<char> = "error at src/main.rs:2:5 here".chars().collect();
        assert_eq!(link_at(&row, 9), link("src/main.rs", 2, 5));
        assert_eq!(link_at(&row, 23), link("src/main.rs", 2, 5));
        assert_eq!(link_at(&row, 8), None, "a space");
        assert_eq!(link_at(&row, 0), None, "a plain word");
        assert_eq!(link_at(&row, 99), None, "past the row");
    }

    #[test]
    fn a_relative_link_needs_the_panes_folder() {
        let (cwd, home) = (Path::new("/w/proj"), Path::new("/home/u"));
        assert_eq!(
            resolve("src/a.rs", Some(cwd), Some(home)),
            Ok(PathBuf::from("/w/proj/src/a.rs"))
        );
        assert_eq!(
            resolve("/etc/hosts", None, None),
            Ok(PathBuf::from("/etc/hosts"))
        );
        assert_eq!(
            resolve("~/x.py", None, Some(home)),
            Ok(PathBuf::from("/home/u/x.py"))
        );
        assert_eq!(
            resolve("src/a.rs", None, Some(home)),
            Err(UNKNOWN_DIRECTORY)
        );
    }
}
