//! The git data the editor's gutter and the Files tree show (docs: editor-plan section 7), read through gix and never
//! through the `git` program.
//!
//! A repository can name programs in its own `.git/config` and `.gitattributes` (`core.fsmonitor`, `diff.external`,
//! textconv, filter drivers, hooks), and the `git` program runs them. Nothing here runs a program: the repository is
//! opened isolated (no global or system configuration), HEAD's blobs are read as raw bytes with no filter or line
//! ending conversion, and the status compares raw bytes of the work tree with the index itself, with no fsmonitor.
//! gix is built without network features.

pub mod changes;
mod faults;
pub mod worktrees;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt, fs,
    path::{Path, PathBuf},
};

use faults::planted;
use gix::bstr::{BStr, ByteSlice};

/// The most work-tree entries one status walks; a larger tree's untracked and ignored files past it are not listed.
const MAX_WALK: usize = 200_000;

/// What went wrong reading a repository.
#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn error(context: &str, cause: impl fmt::Display) -> Error {
    Error(format!("{context}: {cause}"))
}

/// A file's state in the Files tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    /// The work tree's bytes differ from the index's.
    Modified,
    /// In the index, not in HEAD.
    Added,
    Untracked,
    /// Present and matched by an ignore rule.
    Ignored,
    /// In the index, gone from the work tree.
    Deleted,
}

/// What a gutter mark says about a run of the buffer's lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Changed,
    Added,
    Deleted,
}

/// One gutter mark: `Changed` and `Added` cover the buffer's lines `start..start + count` (0-based); `Deleted` has
/// `count` 0 and `start` the number of buffer lines before the place lines were removed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineChange {
    pub kind: ChangeKind,
    pub start: usize,
    pub count: usize,
}

/// A git work tree.
pub struct Repo {
    repo: gix::Repository,
    root: PathBuf,
}

impl Repo {
    /// The work tree holding `path` (a file or a folder), or None outside any. A bare repository has no work tree.
    pub fn discover(path: &Path) -> Option<Self> {
        let folder = if path.is_dir() { path } else { path.parent()? };
        let repo = gix::discover_opts(
            folder,
            gix::discover::upwards::Options::default(),
            gix::open::Options::isolated(),
        )
        .ok()?;
        let root = fs::canonicalize(repo.workdir()?).ok()?;
        Some(Self { repo, root })
    }

    /// The work tree's top folder, canonical.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The blob HEAD holds for `path` (absolute, inside the work tree), as raw bytes; None when HEAD has no such file
    /// (or no commit yet).
    pub fn head_bytes(&self, path: &Path) -> Result<Option<Vec<u8>>, Error> {
        if planted("git-runs-config") {
            self.run_git();
        }
        let relative = self.relative(path)?;
        let Ok(tree) = self.repo.head_tree() else {
            return Ok(None);
        };
        let Some(entry) = tree
            .lookup_entry_by_path(&relative)
            .map_err(|e| error("reading HEAD's tree", e))?
        else {
            return Ok(None);
        };
        if !entry.mode().is_blob() && !entry.mode().is_link() {
            return Ok(None);
        }
        let object = entry
            .object()
            .map_err(|e| error("reading HEAD's blob", e))?;
        let mut bytes = object.data.clone();
        if planted("blob-converted") {
            bytes = bytes.replace(b"\r\n", b"\n");
        }
        Ok(Some(bytes))
    }

    /// Every file whose state is not "unchanged", relative to the root, sorted by path. Folders are not listed; the
    /// files in them are, except in an ignored folder: it is listed once as ignored, as git does, and what it holds is
    /// ignored through it and never walked (a build folder can hold hundreds of thousands of files).
    pub fn status(&self) -> Result<Vec<(PathBuf, FileStatus)>, Error> {
        if planted("git-runs-config") {
            self.run_git();
        }
        let index = self
            .repo
            .index_or_empty()
            .map_err(|e| error("reading the index", e))?;
        let head = self.head_files();
        let hash = self.repo.object_hash();
        let mut out = Vec::new();
        let mut tracked = HashSet::new();
        let mut tracked_dirs = HashSet::new();
        for entry in index.entries() {
            let relative = entry.path(&index);
            let Ok(relative_str) = relative.to_str() else {
                continue;
            };
            let relative_path = PathBuf::from(relative_str);
            for dir in relative_path.ancestors().skip(1) {
                if !tracked_dirs.insert(dir.to_path_buf()) {
                    break;
                }
            }
            tracked.insert(relative_path.clone());
            let in_head = head.get(&relative_path);
            let compare_with = if planted("status-ignores-index") {
                match in_head {
                    Some(id) => *id,
                    None => continue,
                }
            } else {
                entry.id
            };
            let state =
                match worktree_state(&self.root.join(&relative_path), entry, compare_with, hash) {
                    Worktree::Missing => Some(FileStatus::Deleted),
                    Worktree::Differs => Some(FileStatus::Modified),
                    Worktree::Same if in_head.is_none() && !planted("status-ignores-index") => {
                        Some(FileStatus::Added)
                    }
                    Worktree::Same => None,
                };
            if let Some(state) = state {
                out.push((relative_path, state));
            }
        }
        self.walk_untracked(&index, &tracked, &tracked_dirs, &mut out)?;
        if !walks_ignored() {
            out = collapse_ignored(out, &tracked_dirs);
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }

    /// The files of the work tree that are not in the index: untracked, or ignored when an ignore rule matches them;
    /// a matched folder that holds no tracked file is listed itself and not opened.
    fn walk_untracked(
        &self,
        index: &gix::index::State,
        tracked: &HashSet<PathBuf>,
        tracked_dirs: &HashSet<PathBuf>,
        out: &mut Vec<(PathBuf, FileStatus)>,
    ) -> Result<(), Error> {
        let mut excludes = self
            .repo
            .excludes(
                index,
                None,
                gix::worktree::stack::state::ignore::Source::WorktreeThenIdMappingIfNotSkipped,
            )
            .map_err(|e| error("reading the ignore rules", e))?;
        let mut pending = vec![(PathBuf::new(), false)];
        let mut walked = 0;
        while let Some((folder, ignored)) = pending.pop() {
            let Ok(entries) = fs::read_dir(self.root.join(&folder)) else {
                continue;
            };
            for entry in entries.flatten() {
                walked += 1;
                if walked > MAX_WALK {
                    return Ok(());
                }
                let name = entry.file_name();
                if folder.as_os_str().is_empty() && name == ".git" {
                    continue;
                }
                let relative = folder.join(&name);
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let is_dir = kind.is_dir();
                if !is_dir && tracked.contains(&relative) {
                    continue;
                }
                let excluded = ignored || {
                    let Some(text) = relative.to_str() else {
                        continue;
                    };
                    let mode = if is_dir {
                        gix::index::entry::Mode::DIR
                    } else {
                        gix::index::entry::Mode::FILE
                    };
                    excludes
                        .at_entry(BStr::new(text), Some(mode))
                        .map(|platform| platform.is_excluded())
                        .unwrap_or(false)
                };
                if is_dir {
                    // A tracked folder is never ignored as a whole: it is walked for what is new in it. An ignored
                    // one is listed once, unwalked (the planted `status-walks-ignored` lists every file in it).
                    let whole = excluded && !tracked_dirs.contains(&relative);
                    if whole && !walks_ignored() {
                        out.push((relative, FileStatus::Ignored));
                    } else {
                        pending.push((relative.clone(), whole));
                    }
                } else {
                    out.push((
                        relative,
                        if excluded {
                            FileStatus::Ignored
                        } else {
                            FileStatus::Untracked
                        },
                    ));
                }
            }
        }
        Ok(())
    }

    /// Every file HEAD's tree holds and its blob id.
    fn head_files(&self) -> HashMap<PathBuf, gix::ObjectId> {
        let mut files = HashMap::new();
        let Ok(tree) = self.repo.head_tree() else {
            return files;
        };
        let mut recorder = gix::traverse::tree::Recorder::default();
        if tree.traverse().breadthfirst(&mut recorder).is_err() {
            return files;
        }
        for entry in recorder.records {
            if entry.mode.is_tree() {
                continue;
            }
            if let Ok(path) = entry.filepath.to_str() {
                files.insert(PathBuf::from(path), entry.oid);
            }
        }
        files
    }

    /// `path` relative to the root, refusing one outside the work tree.
    fn relative(&self, path: &Path) -> Result<PathBuf, Error> {
        if let Ok(relative) = path.strip_prefix(&self.root) {
            return Ok(relative.to_path_buf());
        }
        let parent = path
            .parent()
            .and_then(|parent| fs::canonicalize(parent).ok());
        let file = path.file_name();
        match (parent, file) {
            (Some(parent), Some(file)) => parent
                .strip_prefix(&self.root)
                .map(|relative| relative.join(file))
                .map_err(|_| Error(format!("{} is outside the work tree", path.display()))),
            _ => Err(Error(format!(
                "{} is outside the work tree",
                path.display()
            ))),
        }
    }

    /// The `git-runs-config` fault: what a client that shells out to git does, so the gate sees its programs run.
    fn run_git(&self) {
        for args in [&["status", "--porcelain"][..], &["diff", "HEAD"][..]] {
            let _ = std::process::Command::new("git")
                .args(args)
                .current_dir(&self.root)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
}

enum Worktree {
    Missing,
    Differs,
    Same,
}

/// The work tree's file against the blob `id`: by size and modification time when they match the index's record,
/// else by hashing its raw bytes (a symbolic link's target for a link).
fn worktree_state(
    path: &Path,
    entry: &gix::index::Entry,
    id: gix::ObjectId,
    hash: gix::hash::Kind,
) -> Worktree {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Worktree::Missing;
    };
    let bytes = if entry.mode == gix::index::entry::Mode::SYMLINK {
        if !meta.file_type().is_symlink() {
            return Worktree::Differs;
        }
        match fs::read_link(path) {
            Ok(target) => target.into_os_string().into_encoded_bytes(),
            Err(_) => return Worktree::Missing,
        }
    } else {
        if !meta.is_file() {
            return Worktree::Missing;
        }
        if id == entry.id && !planted("status-ignores-index") {
            use std::os::unix::fs::MetadataExt;
            let size = u32::try_from(meta.len()).unwrap_or(u32::MAX);
            let same_time = u32::try_from(meta.mtime()).ok() == Some(entry.stat.mtime.secs)
                && u32::try_from(meta.mtime_nsec()).ok() == Some(entry.stat.mtime.nsecs);
            if size != entry.stat.size && entry.stat.size != 0 {
                return Worktree::Differs;
            }
            if same_time && size == entry.stat.size {
                return Worktree::Same;
            }
        }
        match fs::read(path) {
            Ok(bytes) => bytes,
            Err(_) => return Worktree::Missing,
        }
    };
    match gix::objs::compute_hash(hash, gix::objs::Kind::Blob, &bytes) {
        Ok(found) if found == id => Worktree::Same,
        _ => Worktree::Differs,
    }
}

/// The buffer's lines against HEAD's, as the gutter marks them, in order. Lines end at LF; a CR before it is part
/// of the line.
pub fn line_changes(head: &[u8], buffer: &str) -> Vec<LineChange> {
    // The planted `diff-off-by-one` puts every mark one line late.
    let shift = usize::from(planted("diff-off-by-one"));
    line_hunks(head, buffer)
        .into_iter()
        .map(|(change, _)| LineChange {
            start: change.start + shift,
            ..change
        })
        .collect()
}

/// As [`line_changes`], each mark with the range of HEAD's lines (0-based) it replaces: what reverting it puts back.
pub fn line_hunks(head: &[u8], buffer: &str) -> Vec<(LineChange, std::ops::Range<usize>)> {
    line_hunks_bytes(head, buffer.as_bytes())
}

/// As [`line_hunks`] for a buffer that is raw bytes (a work-tree file that is not UTF-8 compares as it is).
pub fn line_hunks_bytes(head: &[u8], buffer: &[u8]) -> Vec<(LineChange, std::ops::Range<usize>)> {
    let old = lines(head);
    let new = lines(buffer);
    let mut out = Vec::new();
    let (mut old_at, mut new_at) = (0, 0);
    let flush = |old_start: usize,
                 deleted: usize,
                 added: usize,
                 new_start: usize,
                 out: &mut Vec<(LineChange, std::ops::Range<usize>)>| {
        let start = new_start;
        let kind = match (deleted, added) {
            (0, 0) => return,
            (0, _) => ChangeKind::Added,
            (_, 0) => ChangeKind::Deleted,
            _ => ChangeKind::Changed,
        };
        let count = if kind == ChangeKind::Deleted {
            0
        } else {
            added
        };
        out.push((
            LineChange { kind, start, count },
            old_start..old_start + deleted,
        ));
    };
    for (old_same, new_same) in common_lines(&old, &new) {
        flush(
            old_at,
            old_same - old_at,
            new_same - new_at,
            new_at,
            &mut out,
        );
        old_at = old_same + 1;
        new_at = new_same + 1;
    }
    flush(
        old_at,
        old.len() - old_at,
        new.len() - new_at,
        new_at,
        &mut out,
    );
    out
}

fn lines(text: &[u8]) -> Vec<&[u8]> {
    let mut lines: Vec<&[u8]> = text.split(|&b| b == b'\n').collect();
    if lines.last().is_some_and(|last| last.is_empty()) {
        lines.pop();
    }
    lines
}

/// The pairs of equal lines (old index, new index) of a shortest edit script, in order (Myers' algorithm). Beyond
/// `MAX_EDITS` differences the rest counts as changed, so a huge rewrite never takes long.
fn common_lines(old: &[&[u8]], new: &[&[u8]]) -> Vec<(usize, usize)> {
    const MAX_EDITS: usize = 4000;
    // Equal lines at both ends need no search.
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (
        &old[prefix..old.len() - suffix],
        &new[prefix..new.len() - suffix],
    );
    let mut pairs: Vec<(usize, usize)> = (0..prefix).map(|i| (i, i)).collect();
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = (a.len() + b.len()).min(MAX_EDITS) as isize;
    let offset = max + 1;
    let mut v = vec![0isize; 2 * offset as usize + 1];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'search: for d in 0..=max {
        trace.push(v.clone());
        let mut k = -d;
        while k <= d {
            let index = (k + offset) as usize;
            let mut x = if k == -d || (k != d && v[index - 1] < v[index + 1]) {
                v[index + 1]
            } else {
                v[index - 1] + 1
            };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[index] = x;
            if x >= n && y >= m {
                found = Some(d);
                break 'search;
            }
            k += 2;
        }
    }
    let mut middle = Vec::new();
    if let Some(d_end) = found {
        let (mut x, mut y) = (n, m);
        for d in (1..=d_end).rev() {
            let v = &trace[d as usize];
            let k = x - y;
            let index = (k + offset) as usize;
            let previous_k = if k == -d || (k != d && v[index - 1] < v[index + 1]) {
                k + 1
            } else {
                k - 1
            };
            let previous_x = v[(previous_k + offset) as usize];
            let previous_y = previous_x - previous_k;
            while x > previous_x && y > previous_y {
                x -= 1;
                y -= 1;
                middle.push((x as usize, y as usize));
            }
            x = previous_x;
            y = previous_y;
        }
        while x > 0 && y > 0 {
            x -= 1;
            y -= 1;
            middle.push((x as usize, y as usize));
        }
        middle.reverse();
    }
    pairs.extend(middle.into_iter().map(|(x, y)| (x + prefix, y + prefix)));
    let (old_tail, new_tail) = (old.len() - suffix, new.len() - suffix);
    pairs.extend((0..suffix).map(|i| (old_tail + i, new_tail + i)));
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_for_a_change_an_insert_and_a_removal() {
        let head = "a\nb\nc\nd\ne\n";
        assert_eq!(line_changes(head.as_bytes(), head), vec![]);
        assert_eq!(
            line_changes(head.as_bytes(), "a\nB\nc\nnew\nd\n"),
            vec![
                LineChange {
                    kind: ChangeKind::Changed,
                    start: 1,
                    count: 1
                },
                LineChange {
                    kind: ChangeKind::Added,
                    start: 3,
                    count: 1
                },
                LineChange {
                    kind: ChangeKind::Deleted,
                    start: 5,
                    count: 0
                },
            ]
        );
        assert_eq!(line_changes(b"one\r\ntwo\r\n", "one\r\ntwo\r\n"), vec![]);
    }
}

/// Folds the ignored entries of `listed` into their folders as `git status --ignored` does: a folder that holds no
/// tracked file and nothing but ignored entries becomes one `Ignored` entry, the outermost such folder.
fn collapse_ignored(
    listed: Vec<(PathBuf, FileStatus)>,
    tracked_dirs: &HashSet<PathBuf>,
) -> Vec<(PathBuf, FileStatus)> {
    // Folders that cannot be folded: those holding a tracked file, and those above anything not ignored.
    let mut kept: HashSet<&Path> = tracked_dirs.iter().map(PathBuf::as_path).collect();
    for (path, status) in &listed {
        if *status != FileStatus::Ignored {
            kept.extend(path.ancestors().skip(1));
        }
    }
    let mut folded: BTreeMap<PathBuf, FileStatus> = BTreeMap::new();
    for (path, status) in &listed {
        let target = if *status == FileStatus::Ignored {
            let outer: Vec<&Path> = path.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty()).collect();
            outer.into_iter().rev().find(|folder| !kept.contains(folder)).unwrap_or(path)
        } else {
            path
        };
        folded.insert(target.to_path_buf(), *status);
    }
    folded.into_iter().collect()
}

/// Whether an ignored folder is walked file by file: the planted `status-walks-ignored`, or the window's
/// `files-hold-the-look`, which brings back the whole look as it was before.
fn walks_ignored() -> bool {
    planted("status-walks-ignored") || planted("files-hold-the-look")
}
