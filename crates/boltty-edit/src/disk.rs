//! Optimistic disk conflict checks and atomic, same-directory saves.
//!
//! Files are read in blocks, never whole into memory: opening builds the rope as it reads, and the conflict check
//! compares the file block by block with a snapshot of what was last read or saved. The snapshot is a clone of the
//! buffer's rope at that moment, so it shares every chunk the user has not edited since.

use crate::{Error, NonUtf8, Result, faults, platform};
use ropey::{Rope, RopeBuilder};
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

/// How much of a file is read at a time.
const BLOCK: usize = 64 * 1024;

/// A NUL byte this early in a file makes it binary, as git decides.
pub(crate) const BINARY_PROBE: usize = 8_000;

/// What the file held when it was last read or saved.
enum Baseline {
    /// The text, as a rope sharing the buffer's unedited chunks.
    Text(Rope),
    /// The raw bytes: for a file opened with U+FFFD in place of bytes that are not UTF-8, whose text is not its bytes.
    Bytes(Vec<u8>),
}

impl Baseline {
    fn len(&self) -> usize {
        match self {
            Self::Text(rope) => rope.len_bytes(),
            Self::Bytes(bytes) => bytes.len(),
        }
    }
}

/// Storage pinned to the canonical target resolved at open, not its input link.
pub(crate) struct Disk {
    path: PathBuf,
    stamp: platform::Stamp,
    baseline: Baseline,
}

/// The text read from a file, and whether bytes that are not UTF-8 were replaced.
pub(crate) struct Opened {
    pub(crate) disk: Disk,
    pub(crate) text: Rope,
    pub(crate) replaced: bool,
}

impl Disk {
    /// Open an existing regular file, following symlinks only here. A NUL in the first 8,000 bytes is
    /// `Error::Binary`; bytes that are not UTF-8 are `Error::InvalidUtf8`, or U+FFFD under `NonUtf8::ReadOnly`.
    pub(crate) fn open(path: &Path, non_utf8: NonUtf8) -> Result<Opened> {
        let path = fs::canonicalize(path)?;
        let mut decoder = Decoder::new();
        let read = read_stable(&path, |block| decoder.feed(block));
        let failure = decoder.failure.take();
        let (meta, text) = match (read?, failure) {
            (_, Some(Error::InvalidUtf8)) => return Self::open_lossy(path, non_utf8),
            (_, Some(error)) => return Err(error),
            (Some(meta), None) => match decoder.finish() {
                Ok(text) => (meta, text),
                Err(Error::InvalidUtf8) => return Self::open_lossy(path, non_utf8),
                Err(error) => return Err(error),
            },
            // The decoder stops only with a failure.
            (None, None) => return Err(Error::Conflict),
        };
        let baseline = if faults::on("disk-keeps-copy") {
            Baseline::Bytes(text.to_string().into_bytes())
        } else {
            Baseline::Text(text.clone())
        };
        Ok(Opened {
            disk: Self {
                path,
                stamp: platform::stamp(&meta),
                baseline,
            },
            text,
            replaced: false,
        })
    }

    /// A file that is not UTF-8: `Error::InvalidUtf8` under `Refuse`; under `ReadOnly`, its bytes read whole and its
    /// text with U+FFFD for each byte sequence that is not UTF-8.
    fn open_lossy(path: PathBuf, non_utf8: NonUtf8) -> Result<Opened> {
        if non_utf8 == NonUtf8::Refuse {
            return Err(Error::InvalidUtf8);
        }
        let mut bytes = Vec::new();
        let mut binary = false;
        let meta = read_stable(&path, |block| {
            let probe = BINARY_PROBE.saturating_sub(bytes.len()).min(block.len());
            if !faults::on("binary-opened") && block[..probe].contains(&0) {
                binary = true;
                return false;
            }
            bytes.extend_from_slice(block);
            true
        })?;
        let Some(meta) = meta.filter(|_| !binary) else {
            return Err(Error::Binary);
        };
        let text = Rope::from_str(&String::from_utf8_lossy(&bytes));
        Ok(Opened {
            disk: Self {
                path,
                stamp: platform::stamp(&meta),
                baseline: Baseline::Bytes(bytes),
            },
            text,
            replaced: true,
        })
    }

    /// Compare identity, metadata and exact bytes with the open/last-save state.
    /// IO errors fail closed; callers latch both errors and mismatches.
    pub(crate) fn matches(&self) -> Result<bool> {
        let meta = fs::symlink_metadata(&self.path)?;
        if platform::stamp(&meta) != self.stamp {
            return Ok(false);
        }
        if faults::on("hash-ignored") {
            return Ok(true);
        }
        if meta.len() != self.baseline.len() as u64 {
            return Ok(false);
        }
        same_bytes(&self.path, &self.baseline, &self.stamp)
    }

    /// Write and sync a private sibling, recheck the baseline, then rename it
    /// over the pinned target and sync its parent. Never truncates the old inode.
    /// This is optimistic: another writer can race the final check and rename.
    pub(crate) fn save(&mut self, text: &Rope) -> Result<()> {
        if !self.matches()? {
            return Err(Error::Conflict);
        }
        let parent = self.path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "file has no parent directory")
        })?;
        let meta = fs::symlink_metadata(&self.path)?;
        if platform::stamp(&meta) != self.stamp {
            return Err(Error::Conflict);
        }
        let (mut temp, mut file) = Temp::create(parent)?;
        for chunk in text.chunks() {
            file.write_all(chunk.as_bytes())?;
        }
        platform::preserve_permissions(&file, &meta)?;
        file.sync_all()?;
        if !self.matches()? {
            return Err(Error::Conflict);
        }
        fs::rename(&temp.path, &self.path)?;
        temp.owned = false;
        // A failure here is still a save error even though rename took effect.
        platform::sync_directory(parent)?;
        let saved = fs::symlink_metadata(&self.path)?;
        let stamp = platform::stamp(&saved);
        if !platform::same_file(&file.metadata()?, &saved)
            || saved.len() != text.len_bytes() as u64
            || !same_bytes(&self.path, &Baseline::Text(text.clone()), &stamp)?
        {
            return Err(Error::Conflict);
        }
        self.saved(text, stamp);
        Ok(())
    }

    /// After a save that ended in an error: whether the file holds exactly `text` all the same, because the error came
    /// after the rename. It then counts as saved, as it is now.
    pub(crate) fn holds(&mut self, text: &Rope) -> Result<bool> {
        let Some(stamp) = stamp_of(&self.path, &Baseline::Text(text.clone()))? else {
            return Ok(false);
        };
        self.saved(text, stamp);
        Ok(true)
    }

    /// Takes `text` in the file with `stamp` as what was last saved.
    fn saved(&mut self, text: &Rope, stamp: platform::Stamp) {
        self.stamp = stamp;
        self.baseline = if faults::on("disk-keeps-copy") {
            Baseline::Bytes(text.to_string().into_bytes())
        } else {
            Baseline::Text(text.clone())
        };
    }
}

/// Whether the file at `path` holds exactly `baseline`'s bytes, read as one stable inode whose stamp is `stamp`.
fn same_bytes(path: &Path, baseline: &Baseline, stamp: &platform::Stamp) -> Result<bool> {
    Ok(stamp_of(path, baseline)?.as_ref() == Some(stamp))
}

/// The stamp of the file at `path` when it holds exactly `baseline`'s bytes, read as one stable inode.
fn stamp_of(path: &Path, baseline: &Baseline) -> Result<Option<platform::Stamp>> {
    let mut compare = Compare::new(baseline);
    let meta = read_stable(path, |block| compare.feed(block))?;
    Ok(meta.filter(|_| compare.done()).map(|meta| platform::stamp(&meta)))
}

/// Reads one stable regular inode in blocks, passing each to `sink` until it returns false, and checks that the
/// pathname still names that inode, unchanged, afterwards. Returns its metadata, or None when `sink` stopped early.
fn read_stable(path: &Path, mut sink: impl FnMut(&[u8]) -> bool) -> Result<Option<Metadata>> {
    let mut file: File = platform::open_target(path)?;
    let before = file.metadata()?;
    if !before.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file").into());
    }
    let mut block = vec![0; BLOCK];
    let mut total: u64 = 0;
    loop {
        let read = match file.read(&mut block) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        total += read as u64;
        if !sink(&block[..read]) {
            return Ok(None);
        }
    }
    let after = file.metadata()?;
    let named = fs::symlink_metadata(path)?;
    if platform::stamp(&before) != platform::stamp(&after)
        || platform::stamp(&after) != platform::stamp(&named)
        || !named.is_file()
        || after.len() != total
    {
        return Err(Error::Conflict);
    }
    Ok(Some(after))
}

/// Builds a rope from blocks of a file, checking UTF-8 across block edges and looking for NUL in the first 8,000
/// bytes. It stops at the first byte that is not UTF-8: `Disk::open` then reads the file again whole, under
/// `NonUtf8::ReadOnly`, so a valid file never costs a second copy.
struct Decoder {
    builder: RopeBuilder,
    /// The start of a character cut by the block edge, waiting for the next block.
    carry: Vec<u8>,
    seen: usize,
    failure: Option<Error>,
}

impl Decoder {
    fn new() -> Self {
        Self {
            builder: RopeBuilder::new(),
            carry: Vec::new(),
            seen: 0,
            failure: None,
        }
    }

    /// Takes one block; false stops the reading, with the reason in `failure`.
    fn feed(&mut self, block: &[u8]) -> bool {
        if self.seen < BINARY_PROBE && !faults::on("binary-opened") {
            let probe = &block[..block.len().min(BINARY_PROBE - self.seen)];
            if probe.contains(&0) {
                self.failure = Some(Error::Binary);
                return false;
            }
        }
        self.seen += block.len();
        let joined;
        let rest: &[u8] = if self.carry.is_empty() {
            block
        } else {
            self.carry.extend_from_slice(block);
            joined = std::mem::take(&mut self.carry);
            &joined
        };
        match std::str::from_utf8(rest) {
            Ok(text) => {
                self.builder.append(text);
                true
            }
            // A character cut by the block edge: finish it with the next block.
            Err(error) if error.error_len().is_none() => {
                let (valid, cut) = rest.split_at(error.valid_up_to());
                self.builder
                    .append(std::str::from_utf8(valid).unwrap_or_default());
                self.carry = cut.to_vec();
                true
            }
            Err(_) => {
                self.failure = Some(Error::InvalidUtf8);
                false
            }
        }
    }

    /// The rope, or `Error::InvalidUtf8` when the file ends inside a character.
    fn finish(self) -> Result<Rope> {
        if self.carry.is_empty() {
            Ok(self.builder.finish())
        } else {
            Err(Error::InvalidUtf8)
        }
    }
}

/// Compares blocks of a file with a baseline, in order.
struct Compare<'a> {
    chunks: Box<dyn Iterator<Item = &'a [u8]> + 'a>,
    current: &'a [u8],
    same: bool,
}

impl<'a> Compare<'a> {
    fn new(baseline: &'a Baseline) -> Self {
        let chunks: Box<dyn Iterator<Item = &'a [u8]> + 'a> = match baseline {
            Baseline::Text(rope) => Box::new(rope.chunks().map(str::as_bytes)),
            Baseline::Bytes(bytes) => Box::new(std::iter::once(bytes.as_slice())),
        };
        Self {
            chunks,
            current: &[],
            same: true,
        }
    }

    fn feed(&mut self, mut block: &[u8]) -> bool {
        while !block.is_empty() {
            if self.current.is_empty() {
                match self.chunks.next() {
                    Some(chunk) => self.current = chunk,
                    None => {
                        self.same = false;
                        return false;
                    }
                }
                continue;
            }
            let n = self.current.len().min(block.len());
            if self.current[..n] != block[..n] {
                self.same = false;
                return false;
            }
            self.current = &self.current[n..];
            block = &block[n..];
        }
        true
    }

    /// True when every block matched and the baseline has nothing left.
    fn done(&mut self) -> bool {
        self.same && self.current.is_empty() && self.chunks.all(<[u8]>::is_empty)
    }
}

/// Own only the unique file we created, never a pre-existing name collision.
struct Temp {
    path: PathBuf,
    owned: bool,
}

impl Temp {
    fn create(parent: &Path) -> io::Result<(Self, File)> {
        for _ in 0..128 {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".boltty-edit-{}-{id}.tmp", std::process::id()));
            match platform::create_temp(&path) {
                Ok(file) => {
                    // Establish cleanup ownership immediately after create_new;
                    // no fallible metadata call may leave an unguarded sibling.
                    return Ok((Self { path, owned: true }, file));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "temporary file names exhausted",
        ))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        if self.owned {
            let _ = fs::remove_file(&self.path);
        }
    }
}
