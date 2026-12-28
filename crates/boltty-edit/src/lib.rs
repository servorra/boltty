//! UTF-8 editing and explicit review, independent of rendering and transports.
//!
//! Byte ranges are half-open UTF-8 boundaries. Files retain their original line
//! endings. Edits and accepted proposals remain in memory until explicit save.
//! See `docs/design-m7-core.md` for persistence guarantees and limitations.
//!
//! The text is a rope (ropey), so an edit, an undo or a jump to a line costs O(log n) whatever the file's size.
//! Rows end at LF only: a CR before it stays at the end of its line's content, and a lone CR is content.

mod disk;
mod faults;
#[cfg(target_os = "linux")]
mod platform;
#[cfg(not(target_os = "linux"))]
compile_error!("boltty-edit disk storage currently requires Linux");

use std::{
    borrow::Cow,
    cell::OnceCell,
    fmt,
    ops::Range,
    path::{Path, PathBuf},
};

pub use ropey::{Rope, RopeSlice};

/// A checked editor operation.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors never imply that a pending proposal was accepted.
#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    InvalidUtf8,
    /// A NUL byte in the file's first 8,000 bytes.
    Binary,
    /// The document was opened read-only (its file is not UTF-8) and takes no edits and no save.
    ReadOnly,
    NoPath,
    InvalidRange,
    InvalidPosition,
    InvalidLocation,
    Conflict,
    UnknownHunk,
    NotPending,
    IdExhausted,
}

impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "file operation failed: {error}"),
            Self::InvalidUtf8 => f.write_str("file is not valid UTF-8"),
            Self::Binary => f.write_str("file is binary and is not opened"),
            Self::ReadOnly => f.write_str("file is not valid UTF-8, so it is open read-only"),
            Self::NoPath => f.write_str("memory document has no file path"),
            Self::InvalidRange => f.write_str("range is not ordered UTF-8 boundaries"),
            Self::InvalidPosition => f.write_str("line or column is out of range"),
            Self::InvalidLocation => {
                f.write_str("expected path:line[:column], with positive positions")
            }
            Self::Conflict => {
                f.write_str("file changed on disk; reopen before saving or accepting")
            }
            Self::UnknownHunk => f.write_str("unknown proposal ID"),
            Self::NotPending => f.write_str("proposal is no longer pending"),
            Self::IdExhausted => f.write_str("proposal IDs exhausted"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

/// Direction-preserving selection; both endpoints are UTF-8 byte boundaries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub anchor: usize,
    pub cursor: usize,
}

/// What `Document::open_with` does with a file that is not valid UTF-8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NonUtf8 {
    /// Open it read-only, with U+FFFD for each byte sequence that is not UTF-8; its bytes are never changed.
    ReadOnly,
    /// Refuse it with `Error::InvalidUtf8`, as `Document::open` does.
    Refuse,
}

/// How a file is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Open {
    pub non_utf8: NonUtf8,
}

/// Review decisions are not reversed by text undo/redo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HunkState {
    Pending,
    Accepted,
    Rejected,
    Stale,
}

/// A document-local proposal. Only pending ranges track subsequent local edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub id: u64,
    pub range: Range<usize>,
    pub replacement: String,
    pub state: HunkState,
}

/// One text change as byte offsets and (row, byte column) points, in the order the
/// changes happened. A syntax tree can replay these to re-parse incrementally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
    pub start_point: (usize, usize),
    pub old_end_point: (usize, usize),
    pub new_end_point: (usize, usize),
}

/// The (row, byte column) of a byte offset; rows end at LF.
fn point(text: &Rope, offset: usize) -> (usize, usize) {
    let row = text.byte_to_line(offset);
    let start = text.line_to_byte(row);
    if faults::on("point-counts-cr") {
        // The planted fault: a CR ends a row too.
        let before = text.byte_slice(start..offset);
        let crs = before.bytes().filter(|&b| b == b'\r').count();
        let last = before
            .bytes()
            .enumerate()
            .filter(|&(_, b)| b == b'\r')
            .last();
        return (
            row + crs,
            last.map_or(offset - start, |(i, _)| offset - start - i - 1),
        );
    }
    (row, offset - start)
}

/// Whether `offset` is a character boundary of `text` (its length counts).
fn is_boundary(text: &Rope, offset: usize) -> bool {
    if offset >= text.len_bytes() {
        return offset == text.len_bytes();
    }
    let (chunk, start, _, _) = text.chunk_at_byte(offset);
    chunk.is_char_boundary(offset - start)
}

/// The point reached after writing `inserted` at `start`.
fn advance(start: (usize, usize), inserted: &str) -> (usize, usize) {
    match inserted.rfind('\n') {
        Some(nl) => (
            start.0 + inserted.matches('\n').count(),
            inserted.len() - nl - 1,
        ),
        None => (start.0, start.1 + inserted.len()),
    }
}

struct Change {
    start: usize,
    removed: String,
    inserted: String,
    before: Selection,
    after: Selection,
}

/// A memory document or an open file pinned to its resolved target path.
///
/// Selection and history belong to this document, not a renderer.
pub struct Document {
    disk: Option<disk::Disk>,
    text: Rope,
    /// The whole text as one string, made by `text()` and dropped on every change.
    flat: OnceCell<String>,
    read_only: bool,
    selection: Selection,
    undo: Vec<Change>,
    redo: Vec<Change>,
    hunks: Vec<Hunk>,
    next_id: u64,
    conflict: bool,
    edits: Vec<TextEdit>,
}

impl Document {
    /// Open an existing regular UTF-8 file, following and resolving symlinks. A file that is not UTF-8 is
    /// `Error::InvalidUtf8`, and one with a NUL in its first 8,000 bytes `Error::Binary`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with(
            path,
            Open {
                non_utf8: NonUtf8::Refuse,
            },
        )
    }

    /// Open as `open` does, with `options` deciding what happens to a file that is not UTF-8.
    pub fn open_with(path: impl AsRef<Path>, options: Open) -> Result<Self> {
        let opened = disk::Disk::open(path.as_ref(), options.non_utf8)?;
        let mut document = Self::from_text("");
        document.text = opened.text;
        document.read_only = opened.replaced;
        document.disk = Some(opened.disk);
        Ok(document)
    }

    /// Create a memory-only document with the same editing and review history.
    pub fn from_text(text: &str) -> Self {
        Self {
            disk: None,
            text: Rope::from_str(text),
            flat: OnceCell::new(),
            read_only: false,
            selection: Selection::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            hunks: Vec::new(),
            next_id: 1,
            conflict: false,
            edits: Vec::new(),
        }
    }

    /// The whole text as one string. It is made from the rope on the first call after a change, a full copy, so
    /// it suits small buffers and tests; an editor reads `rope()`, `slice` and `line` instead.
    pub fn text(&self) -> &str {
        self.flat.get_or_init(|| self.text.to_string())
    }

    /// The text as a rope. Cloning it is cheap and shares its chunks, for a parse or a save on another thread.
    pub fn rope(&self) -> &Rope {
        &self.text
    }

    /// The bytes in `range`, which must be on character boundaries.
    pub fn slice(&self, range: Range<usize>) -> Result<RopeSlice<'_>> {
        self.check_range(&range)?;
        Ok(self.text.byte_slice(range))
    }

    pub fn len_bytes(&self) -> usize {
        self.text.len_bytes()
    }

    /// The number of rows: one more than the number of LFs.
    pub fn line_count(&self) -> usize {
        self.text.len_lines()
    }

    /// Row `index` (from 0) with its line ending, or None past the last row.
    pub fn line(&self, index: usize) -> Option<RopeSlice<'_>> {
        (index < self.text.len_lines()).then(|| self.text.line(index))
    }

    /// True for a file opened with U+FFFD in place of bytes that are not UTF-8, or made read-only with
    /// [`Document::set_read_only`]: it takes no edits and no save.
    pub fn read_only(&self) -> bool {
        self.read_only
    }

    /// Makes the document read-only from now on (a file outside the project the terminal's folder belongs to). There
    /// is no way back: the file would have to be opened again.
    pub fn set_read_only(&mut self) {
        self.read_only = true;
    }
    pub fn selection(&self) -> Selection {
        self.selection
    }
    pub fn hunks(&self) -> &[Hunk] {
        &self.hunks
    }

    /// Change selection without adding a text undo step. Backwards is allowed.
    pub fn select(&mut self, selection: Selection) -> Result<()> {
        if !is_boundary(&self.text, selection.anchor) || !is_boundary(&self.text, selection.cursor)
        {
            return Err(Error::InvalidRange);
        }
        self.selection = selection;
        Ok(())
    }

    fn check_range(&self, range: &Range<usize>) -> Result<()> {
        if range.start > range.end
            || !is_boundary(&self.text, range.start)
            || !is_boundary(&self.text, range.end)
        {
            return Err(Error::InvalidRange);
        }
        Ok(())
    }

    /// Replace a span as one undo step. A no-op leaves caret and history alone.
    pub fn edit(&mut self, range: Range<usize>, replacement: &str) -> Result<()> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        self.check_range(&range)?;
        if self.text.byte_slice(range.clone()) == replacement {
            return Ok(());
        }
        let caret = range
            .start
            .checked_add(replacement.len())
            .ok_or(Error::InvalidRange)?;
        let change = Change {
            start: range.start,
            removed: self.text.byte_slice(range.clone()).to_string(),
            inserted: replacement.to_owned(),
            before: self.selection,
            after: Selection {
                anchor: caret,
                cursor: caret,
            },
        };
        self.replace(range, replacement);
        self.selection = change.after;
        self.undo.push(change);
        self.redo.clear();
        Ok(())
    }

    /// Replace a span for an editor that keeps its own undo history (several cursors, grouped typing). Hunks,
    /// `TextEdit`s and the disk state follow it as they follow `edit`. The Document's own undo and redo no longer
    /// match the text afterwards, so both are emptied.
    pub fn apply(&mut self, range: Range<usize>, replacement: &str) -> Result<()> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        self.check_range(&range)?;
        self.undo.clear();
        self.redo.clear();
        if self.text.byte_slice(range.clone()) != replacement {
            self.replace(range, replacement);
        }
        Ok(())
    }

    // All callers validate spans or use internally recorded inverse spans.
    fn replace(&mut self, range: Range<usize>, replacement: &str) {
        for hunk in &mut self.hunks {
            if hunk.state != HunkState::Pending {
                continue;
            }
            let intersects = if range.is_empty() {
                hunk.range.start <= range.start && range.start <= hunk.range.end
            } else if hunk.range.is_empty() {
                range.start <= hunk.range.start && hunk.range.start <= range.end
            } else {
                range.start < hunk.range.end && hunk.range.start < range.end
            };
            if intersects {
                hunk.state = HunkState::Stale;
            } else if hunk.range.start >= range.end {
                // Subtract before adding: no signed conversion or underflow.
                hunk.range.start = hunk.range.start - range.len() + replacement.len();
                hunk.range.end = hunk.range.end - range.len() + replacement.len();
            }
        }
        let start_point = point(&self.text, range.start);
        let old_end_point = point(&self.text, range.end);
        self.edits.push(TextEdit {
            start: range.start,
            old_end: range.end,
            new_end: range.start + replacement.len(),
            start_point,
            old_end_point,
            new_end_point: advance(start_point, replacement),
        });
        let start = self.text.byte_to_char(range.start);
        let end = self.text.byte_to_char(range.end);
        self.text.remove(start..end);
        self.text.insert(start, replacement);
        self.flat = OnceCell::new();
        if faults::on("doc-reflatten") {
            // The planted fault: every edit goes through one String, as before the rope.
            self.text = Rope::from_str(&self.text.to_string());
        }
    }

    /// Text changes since the last call, oldest first (edit, undo, redo and accept).
    pub fn take_edits(&mut self) -> Vec<TextEdit> {
        std::mem::take(&mut self.edits)
    }

    /// Restore text and selection; pending hunks are shifted or made stale.
    pub fn undo(&mut self) -> Result<bool> {
        let Some(change) = self.undo.pop() else {
            return Ok(false);
        };
        self.replace(
            change.start..change.start + change.inserted.len(),
            &change.removed,
        );
        self.selection = change.before;
        self.redo.push(change);
        Ok(true)
    }

    /// Reapply one undone text edit. Does not resurrect old review decisions.
    pub fn redo(&mut self) -> Result<bool> {
        let Some(change) = self.redo.pop() else {
            return Ok(false);
        };
        self.replace(
            change.start..change.start + change.removed.len(),
            &change.inserted,
        );
        self.selection = change.after;
        self.undo.push(change);
        Ok(true)
    }

    /// Treats the file on disk as changed by someone else until it is read again: for unsaved text that began from other
    /// contents than the disk holds now.
    pub fn latch_conflict(&mut self) {
        self.mark_conflict();
    }

    fn mark_conflict(&mut self) {
        self.conflict = true;
        for hunk in &mut self.hunks {
            if hunk.state == HunkState::Pending {
                hunk.state = HunkState::Stale;
            }
        }
    }

    /// True means unchanged. False means a latched disk conflict; reopen to clear.
    /// IO errors also latch a conflict and stale all pending hunks.
    pub fn refresh(&mut self) -> Result<bool> {
        if self.conflict {
            return Ok(false);
        }
        let Some(disk) = &self.disk else {
            return Ok(true);
        };
        match disk.matches() {
            Ok(true) => Ok(true),
            Ok(false) => {
                self.mark_conflict();
                Ok(false)
            }
            Err(error) => {
                self.mark_conflict();
                Err(error)
            }
        }
    }

    fn require_current_disk(&mut self) -> Result<()> {
        if self.refresh()? {
            Ok(())
        } else {
            Err(Error::Conflict)
        }
    }

    /// Atomically replace the resolved target, never the original symlink.
    /// Undo history survives save. After an error the file is looked at again:
    /// - it is still what was last read or saved: the error is returned, and the next save can work;
    /// - it holds exactly this text (the error came after the rename): it is saved;
    /// - it holds anything else, or cannot be read: the conflict is latched.
    pub fn save(&mut self) -> Result<()> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        self.require_current_disk()?;
        let disk = self.disk.as_mut().ok_or(Error::NoPath)?;
        match disk.save(&self.text) {
            Ok(()) => Ok(()),
            Err(error) => self.after_failed_save(error),
        }
    }

    /// What `error` from a save comes to, by what the file holds now (see `save`). A conflict found while saving
    /// is not taken back when the old bytes return.
    fn after_failed_save(&mut self, error: Error) -> Result<()> {
        if let Some(disk) = &mut self.disk
            && !faults::on("save-error-latches")
        {
            if !matches!(error, Error::Conflict) && matches!(disk.matches(), Ok(true)) {
                return Err(error);
            }
            if matches!(disk.holds(&self.text), Ok(true)) {
                return Ok(());
            }
        }
        self.mark_conflict();
        Err(error)
    }

    /// Propose against current text, without changing text, selection or disk.
    pub fn propose(&mut self, range: Range<usize>, replacement: &str) -> Result<u64> {
        if self.read_only {
            return Err(Error::ReadOnly);
        }
        self.check_range(&range)?;
        self.require_current_disk()?;
        let id = self.next_id;
        let next = id.checked_add(1).ok_or(Error::IdExhausted)?;
        self.hunks.push(Hunk {
            id,
            range,
            replacement: replacement.to_owned(),
            state: HunkState::Pending,
        });
        self.next_id = next;
        Ok(id)
    }

    fn pending_index(&self, id: u64) -> Result<usize> {
        let index = self
            .hunks
            .iter()
            .position(|h| h.id == id)
            .ok_or(Error::UnknownHunk)?;
        if self.hunks[index].state != HunkState::Pending {
            return Err(Error::NotPending);
        }
        Ok(index)
    }

    /// Accept one pending hunk as an ordinary undoable in-memory edit.
    pub fn accept(&mut self, id: u64) -> Result<()> {
        self.pending_index(id)?;
        self.require_current_disk()?;
        let index = self.pending_index(id)?;
        let range = self.hunks[index].range.clone();
        let replacement = self.hunks[index].replacement.clone();
        self.check_range(&range)?;
        // Exclude this hunk from the edit's overlap invalidation.
        self.hunks[index].state = HunkState::Accepted;
        if let Err(error) = self.edit(range, &replacement) {
            self.hunks[index].state = HunkState::Pending;
            return Err(error);
        }
        Ok(())
    }

    /// Decide a pending hunk without changing the text: an editor that keeps its own undo history marks it accepted
    /// here, then applies the replacement as its own undoable change (which `apply` follows, skipping this hunk).
    pub fn settle(&mut self, id: u64, accepted: bool) -> Result<()> {
        let index = self.pending_index(id)?;
        self.hunks[index].state = if accepted { HunkState::Accepted } else { HunkState::Rejected };
        Ok(())
    }

    /// Reject only the specified pending proposal; no text or IO is changed.
    pub fn reject(&mut self, id: u64) -> Result<()> {
        let index = self.pending_index(id)?;
        self.hunks[index].state = HunkState::Rejected;
        Ok(())
    }

    /// One-based line/scalar column to byte offset. CRLF and LF are terminators;
    /// standalone CR is content. The column just past content is allowed.
    pub fn offset(&self, line: usize, column: usize) -> Result<usize> {
        if line == 0 || column == 0 || line > self.text.len_lines() {
            return Err(Error::InvalidPosition);
        }
        let start = self.text.line_to_byte(line - 1);
        let end = if line < self.text.len_lines() {
            // Before the LF, and before a CR that precedes it.
            let lf = self.text.line_to_byte(line) - 1;
            if lf > start && self.text.byte(lf - 1) == b'\r' {
                lf - 1
            } else {
                lf
            }
        } else {
            self.text.len_bytes()
        };
        let content = self.text.byte_slice(start..end);
        if column - 1 > content.len_chars() {
            return Err(Error::InvalidPosition);
        }
        Ok(start + content.char_to_byte(column - 1))
    }
}

/// `text` with every line end (CRLF, a lone CR or LF) as `newline`: for a paste, since terminals send a CR for each line
/// end and the clipboard can hold any of them.
pub fn with_line_ends<'a>(text: &'a str, newline: &str) -> Cow<'a, str> {
    let as_is = if newline == "\n" { !text.contains('\r') } else { !text.contains(['\r', '\n']) };
    if as_is || faults::on("paste-keeps-cr") {
        return Cow::Borrowed(text);
    }
    let lines = text.replace("\r\n", "\n").replace('\r', "\n");
    Cow::Owned(if newline == "\n" { lines } else { lines.replace('\n', newline) })
}

/// A clicked source location. Resolve relative paths against an explicit cwd.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
}

impl Location {
    /// Parse numeric suffixes from the right; earlier colons remain in the path.
    /// Numeric path suffixes are inherently ambiguous and treated as line numbers.
    pub fn parse(value: &str) -> Result<Self> {
        fn position(s: &str) -> Result<usize> {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(Error::InvalidLocation);
            }
            let n = s.parse::<usize>().map_err(|_| Error::InvalidLocation)?;
            if n == 0 {
                Err(Error::InvalidLocation)
            } else {
                Ok(n)
            }
        }
        let (prefix, last) = value.rsplit_once(':').ok_or(Error::InvalidLocation)?;
        let last = position(last)?;
        let (path, line, column) = match prefix.rsplit_once(':') {
            Some((path, numeric))
                if !numeric.is_empty() && numeric.bytes().all(|b| b.is_ascii_digit()) =>
            {
                (path, position(numeric)?, last)
            }
            _ => (prefix, last, 1),
        };
        if path.is_empty() || path.contains('\0') {
            return Err(Error::InvalidLocation);
        }
        Ok(Self {
            path: PathBuf::from(path),
            line,
            column,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io, os::unix::fs::PermissionsExt};

    /// A folder of this test's own holding `notes.txt` with "alpha\n", and that file open with an X typed at its start.
    fn edited(name: &str) -> (PathBuf, PathBuf, Document) {
        let folder = std::env::temp_dir().join(format!("boltty-edit-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir(&folder).unwrap();
        let path = folder.join("notes.txt");
        fs::write(&path, "alpha\n").unwrap();
        let mut doc = Document::open(&path).unwrap();
        doc.propose(5..6, "!\n").unwrap();
        doc.edit(0..0, "X").unwrap();
        (folder, path, doc)
    }

    fn mode(path: &Path, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn refused() -> Error {
        Error::Io(io::ErrorKind::StorageFull.into())
    }

    #[test]
    fn a_save_refused_before_the_rename_can_be_repeated() {
        let (folder, path, mut doc) = edited("refused");
        // No new file can be made in the folder.
        mode(&folder, 0o500);
        let first = doc.save();
        mode(&folder, 0o700);
        assert!(matches!(first, Err(Error::Io(_))), "{first:?}");
        assert_eq!(fs::read(&path).unwrap(), b"alpha\n");
        assert_eq!(doc.hunks()[0].state, HunkState::Pending);
        doc.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"Xalpha\n");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_error_after_the_rename_counts_as_saved() {
        let (folder, path, mut doc) = edited("renamed");
        // The new file goes in, but the folder cannot be opened to sync it.
        mode(&folder, 0o300);
        let first = doc.save();
        mode(&folder, 0o700);
        first.unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"Xalpha\n");
        assert!(doc.refresh().unwrap());
        doc.edit(0..0, "Y").unwrap();
        doc.save().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"YXalpha\n");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_changed_while_the_save_failed_is_a_conflict() {
        let (folder, path, mut doc) = edited("changed");
        fs::write(&path, "other\n").unwrap();
        assert!(matches!(doc.after_failed_save(refused()), Err(Error::Io(_))));
        assert_eq!(doc.hunks()[0].state, HunkState::Stale);
        assert!(matches!(doc.save(), Err(Error::Conflict)));
        assert_eq!(fs::read(&path).unwrap(), b"other\n");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_after_an_error_is_a_conflict() {
        let (folder, path, mut doc) = edited("unreadable");
        mode(&path, 0o000);
        assert!(doc.after_failed_save(refused()).is_err());
        mode(&path, 0o644);
        assert!(matches!(doc.save(), Err(Error::Conflict)));
        assert_eq!(fs::read(&path).unwrap(), b"alpha\n");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn line_ends_become_the_files_own() {
        let pasted = "one\rtwo\r\nthree\nfour\r\r";
        assert_eq!(with_line_ends(pasted, "\n"), "one\ntwo\nthree\nfour\n\n");
        assert_eq!(with_line_ends(pasted, "\r\n"), "one\r\ntwo\r\nthree\r\nfour\r\n\r\n");
        assert_eq!(with_line_ends("one", "\r\n"), "one");
    }
}
