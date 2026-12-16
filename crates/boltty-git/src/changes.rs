//! A work tree's uncommitted changes against HEAD: staged and unstaged together, untracked files with their lines,
//! ignored files left out. The window's badge, chip and Changes list all read it, so they cannot disagree.
//!
//! Nothing here runs a program and nothing writes. A repository can name programs in its configuration and its
//! `.gitattributes` (filters, textconv, `diff.external`, `core.fsmonitor`, hooks) that the `git` program runs; this
//! reads the index, HEAD's blobs and the files' raw bytes through gix instead, and parses `.gitattributes` itself
//! for the one thing it needs, whether a file is marked binary. The ignore rules and the index comparisons are
//! [`worktrees`](crate::worktrees)'s, so a worktree's "has changes" and these counts follow the same rules.

use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use gix::bstr::{BStr, ByteSlice};

use crate::{
    Error, error,
    faults::planted,
    line_hunks_bytes,
    worktrees::{excludes_for, head_files, is_excluded, same_as_index},
};

/// The most work-tree entries one read walks for untracked files.
const MAX_WALK: usize = 200_000;
/// A file is binary when a NUL byte is among its first bytes, as git decides.
const BINARY_PROBE: usize = 8000;
/// The largest text, on each side, that is compared line by line; a larger one counts its lines only.
const MAX_DIFF_BYTES: u64 = 2 * 1024 * 1024;
/// The largest tracked file read into memory to compare with HEAD's blob.
const MAX_COMPARE_BYTES: u64 = 64 * 1024 * 1024;

/// How a file differs from HEAD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// In HEAD and in the work tree, with other bytes.
    Modified,
    /// In the index, not in HEAD.
    Added,
    /// In HEAD, gone from the work tree.
    Deleted,
    /// Neither in HEAD nor in the index, and not ignored.
    Untracked,
}

/// One changed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedFile {
    /// Its path below the work tree's top folder, raw bytes, "/"-separated.
    pub path: Vec<u8>,
    pub status: Status,
    /// Lines the work tree has that HEAD does not, and lines HEAD has that it does not; both 0 for a binary file.
    pub added: usize,
    pub removed: usize,
    /// Marked binary in `.gitattributes`, or holding a NUL byte: it counts as a file and adds no lines.
    pub binary: bool,
}

/// A work tree's changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changes {
    /// The work tree's top folder, canonical.
    pub top: PathBuf,
    /// The changed files in byte order of their paths.
    pub files: Vec<ChangedFile>,
}

impl Changes {
    /// The number of files, of lines added and of lines removed.
    pub fn totals(&self) -> (usize, usize, usize) {
        let added = self.files.iter().map(|file| file.added).sum();
        let removed = self.files.iter().map(|file| file.removed).sum();
        (self.files.len(), added, removed)
    }
}

/// The changes of the work tree that holds `folder`; None outside any work tree. An error means the repository could
/// not be read (a damaged index, say), which the window words as such.
pub fn read(folder: &Path) -> Result<Option<Changes>, Error> {
    let Ok(repo) = gix::discover_opts(
        folder,
        gix::discover::upwards::Options::default(),
        gix::open::Options::isolated(),
    ) else {
        return Ok(None);
    };
    let Some(workdir) = repo.workdir() else {
        return Ok(None);
    };
    let Ok(mut top) = fs::canonicalize(workdir) else {
        return Ok(None);
    };
    // The planted `worktree-shares-count` reads the main folder's work tree for every worktree of a repository.
    // gix gives a linked worktree's common folder as `.git/worktrees/<name>/../..`, so it is made canonical before
    // its parent is taken.
    let mut repo = repo;
    if planted("worktree-shares-count")
        && let Ok(common) = fs::canonicalize(repo.common_dir())
        && let Some(main) = common.parent().map(Path::to_path_buf)
        && let Ok(shared) = gix::open_opts(&main, gix::open::Options::isolated())
    {
        top = fs::canonicalize(&main).unwrap_or(main);
        repo = shared;
    }
    if planted("run-repo-programs") {
        run_git(&top);
    }
    let index = repo.index_or_empty().map_err(|e| error("reading the index", e))?;
    let hash = repo.object_hash();
    let head = head_files(&repo);
    let mut attributes = Attributes::new(&repo, &top);
    let mut files: Vec<ChangedFile> = Vec::new();
    let mut tracked: HashSet<Vec<u8>> = HashSet::new();
    let mut tracked_dirs: HashSet<Vec<u8>> = HashSet::new();
    for entry in index.entries() {
        let path = entry.path(&index).to_vec();
        tracked.insert(path.clone());
        for (at, byte) in path.iter().enumerate() {
            if *byte == b'/' {
                tracked_dirs.insert(path[..at].to_vec());
            }
        }
        // A submodule's commit is not a file of this tree.
        if entry.mode == gix::index::entry::Mode::COMMIT {
            continue;
        }
        let file = top.join(std::ffi::OsStr::from_bytes(&path));
        let in_head = head.get(&path);
        let Ok(meta) = fs::symlink_metadata(&file) else {
            if let Some(id) = in_head {
                files.push(deleted(&repo, &mut attributes, &path, id));
            }
            continue;
        };
        match in_head {
            Some(id) => {
                if entry.id == *id && same_as_index(&file, entry, hash) {
                    continue;
                }
                if let Some(changed) = against_head(&repo, &mut attributes, &file, &meta, &path, id, hash) {
                    files.push(changed);
                }
            }
            None => files.push(counted(&file, &meta, &path, Status::Added, &mut attributes)),
        }
    }
    // What HEAD has that the index lost: a staged deletion (or a file taken out of the index and put back).
    for (path, id) in &head {
        if tracked.contains(path) {
            continue;
        }
        let file = top.join(std::ffi::OsStr::from_bytes(path));
        match fs::symlink_metadata(&file) {
            Err(_) => files.push(deleted(&repo, &mut attributes, path, id)),
            Ok(meta) => {
                if let Some(changed) = against_head(&repo, &mut attributes, &file, &meta, path, id, hash) {
                    files.push(changed);
                }
            }
        }
    }
    if !planted("untracked-uncounted") {
        untracked(&repo, &index, &top, &tracked, &tracked_dirs, &head, &mut attributes, &mut files)?;
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    Ok(Some(Changes { top, files }))
}

/// The planted `run-repo-programs`: runs `git status`, which runs the repository's fsmonitor and filters.
fn run_git(top: &Path) {
    let _ = std::process::Command::new("git").args(["status", "--porcelain"]).current_dir(top).output();
}

/// Untracked files: those neither tracked nor ignored, found by walking the work tree.
#[allow(clippy::too_many_arguments)]
fn untracked(
    repo: &gix::Repository,
    index: &gix::index::State,
    top: &Path,
    tracked: &HashSet<Vec<u8>>,
    tracked_dirs: &HashSet<Vec<u8>>,
    head: &HashMap<Vec<u8>, gix::ObjectId>,
    attributes: &mut Attributes,
    files: &mut Vec<ChangedFile>,
) -> Result<(), Error> {
    let mut excludes = excludes_for(repo, index)?;
    let hash = repo.object_hash();
    let mut pending = vec![Vec::<u8>::new()];
    let mut walked = 0usize;
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(top.join(std::ffi::OsStr::from_bytes(&dir))) else {
            continue;
        };
        for entry in entries.flatten() {
            walked += 1;
            if walked > MAX_WALK {
                return Ok(());
            }
            let name = entry.file_name();
            let name = name.as_bytes();
            if dir.is_empty() && name == b".git" {
                continue;
            }
            let relative = if dir.is_empty() { name.to_vec() } else { [&dir[..], b"/", name].concat() };
            let Ok(kind) = entry.file_type() else { continue };
            let is_dir = kind.is_dir();
            if !is_dir && tracked.contains(&relative) {
                continue;
            }
            if is_excluded(&mut excludes, &relative, is_dir) && !tracked_dirs.contains(&relative) {
                continue;
            }
            if is_dir {
                // A folder with a `.git` of its own is another repository, not part of this tree's files.
                if !tracked_dirs.contains(&relative) && entry.path().join(".git").exists() {
                    continue;
                }
                pending.push(relative);
            } else if kind.is_file() || kind.is_symlink() {
                let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
                // HEAD has it, the index does not: a file put back after a staged deletion counts against HEAD.
                if let Some(id) = head.get(&relative) {
                    if let Some(changed) = against_head(repo, attributes, &entry.path(), &meta, &relative, id, hash) {
                        files.push(changed);
                    }
                } else {
                    files.push(counted(&entry.path(), &meta, &relative, Status::Untracked, attributes));
                }
            }
            // A FIFO, a socket or a device is never opened: it may block, and it holds no lines.
        }
    }
    Ok(())
}

/// A file HEAD has and the work tree lost.
fn deleted(repo: &gix::Repository, attributes: &mut Attributes, path: &[u8], id: &gix::ObjectId) -> ChangedFile {
    let blob = repo.find_object(*id).map(|object| object.data.clone()).unwrap_or_default();
    let binary = is_binary(&blob) || attributes.binary(path);
    ChangedFile {
        path: path.to_vec(),
        status: Status::Deleted,
        added: 0,
        removed: if binary { 0 } else { line_count(&blob) },
        binary,
    }
}

/// The file at `file` against HEAD's blob `id`: None when it holds the same bytes.
fn against_head(
    repo: &gix::Repository,
    attributes: &mut Attributes,
    file: &Path,
    meta: &fs::Metadata,
    path: &[u8],
    id: &gix::ObjectId,
    hash: gix::hash::Kind,
) -> Option<ChangedFile> {
    let head_blob = repo.find_object(*id).ok()?;
    let head_blob = &head_blob.data;
    let new = if meta.file_type().is_symlink() {
        fs::read_link(file).ok()?.into_os_string().into_encoded_bytes()
    } else if meta.is_file() && meta.len() <= MAX_COMPARE_BYTES {
        fs::read(file).ok()?
    } else {
        return None;
    };
    if gix::objs::compute_hash(hash, gix::objs::Kind::Blob, &new).is_ok_and(|found| found == *id) {
        return None;
    }
    let binary = is_binary(&new) || is_binary(head_blob) || attributes.binary(path);
    let (added, removed) = if binary {
        (0, 0)
    } else if head_blob.len() as u64 > MAX_DIFF_BYTES || new.len() as u64 > MAX_DIFF_BYTES {
        (line_count(&new), line_count(head_blob))
    } else {
        let hunks = line_hunks_bytes(head_blob, &new);
        (
            hunks.iter().map(|(change, _)| change.count).sum(),
            hunks.iter().map(|(_, old)| old.len()).sum(),
        )
    };
    Some(ChangedFile { path: path.to_vec(), status: Status::Modified, added, removed, binary })
}

/// A file with no counterpart in HEAD (added or untracked): every line is an added one. A link counts as one line,
/// and a file is read in chunks, so a huge one costs time and no memory.
fn counted(file: &Path, meta: &fs::Metadata, path: &[u8], status: Status, attributes: &mut Attributes) -> ChangedFile {
    let mut changed = ChangedFile { path: path.to_vec(), status, added: 0, removed: 0, binary: false };
    if meta.file_type().is_symlink() {
        changed.added = 1;
        return changed;
    }
    if !meta.is_file() {
        return changed;
    }
    let Ok((lines, binary)) = stream_lines(file) else {
        return changed;
    };
    changed.binary = binary || attributes.binary(path);
    changed.added = if changed.binary { 0 } else { lines };
    changed
}

/// The lines of the file at `path` and whether it looks binary, read in chunks.
fn stream_lines(path: &Path) -> std::io::Result<(usize, bool)> {
    let mut file = fs::File::open(path)?;
    // The file is checked once more after it opens: a FIFO swapped in between is not read.
    if !file.metadata()?.is_file() {
        return Ok((0, false));
    }
    let mut buffer = vec![0u8; 64 * 1024];
    let (mut lines, mut seen, mut last) = (0usize, 0usize, b'\n');
    let mut binary = false;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read];
        if seen < BINARY_PROBE && chunk[..chunk.len().min(BINARY_PROBE - seen)].contains(&0) {
            binary = true;
        }
        seen += read;
        lines += chunk.iter().filter(|&&byte| byte == b'\n').count();
        last = chunk[read - 1];
    }
    if seen > 0 && last != b'\n' {
        lines += 1;
    }
    Ok((lines, binary))
}

/// How many lines `bytes` holds: one per LF, and one for text after the last LF.
fn line_count(bytes: &[u8]) -> usize {
    let lines = bytes.iter().filter(|&&byte| byte == b'\n').count();
    lines + usize::from(bytes.last().is_some_and(|&last| last != b'\n'))
}

/// Whether `bytes` looks binary: a NUL among the first bytes.
fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_PROBE)].contains(&0)
}

/// What the `.gitattributes` files say of the `diff` attribute: `-diff` and the `binary` macro mark a file binary,
/// a later `diff` or `!diff` line takes it back. Read as files, with `info/attributes` last (it wins).
struct Attributes {
    top: PathBuf,
    info: Vec<Rule>,
    /// Each folder's rules, by the folder's path below the top (empty for the top), read once.
    folders: HashMap<Vec<u8>, Vec<Rule>>,
}

/// One `.gitattributes` line that matters: a pattern and what it does to `diff`.
struct Rule {
    pattern: gix::glob::Pattern,
    /// Some(false): marked binary; Some(true): marked text; None: the line leaves it alone.
    diff: Option<bool>,
}

impl Attributes {
    fn new(repo: &gix::Repository, top: &Path) -> Self {
        let info = fs::read(repo.common_dir().join("info/attributes")).map(|text| parse_rules(&text)).unwrap_or_default();
        Self { top: top.to_path_buf(), info, folders: HashMap::new() }
    }

    /// Whether `.gitattributes` marks the file at `path` (below the top, "/"-separated) binary.
    fn binary(&mut self, path: &[u8]) -> bool {
        let mut verdict = None;
        let mut folder: Vec<u8> = Vec::new();
        let parts: Vec<&[u8]> = path.split(|&byte| byte == b'/').collect();
        for depth in 0..parts.len() {
            let rules = self.folders.entry(folder.clone()).or_insert_with(|| {
                let file = self.top.join(std::ffi::OsStr::from_bytes(&folder)).join(".gitattributes");
                fs::read(file).map(|text| parse_rules(&text)).unwrap_or_default()
            });
            let relative = parts[depth..].join(&b'/');
            verdict = decide(rules, &relative).or(verdict);
            if depth + 1 < parts.len() {
                if !folder.is_empty() {
                    folder.push(b'/');
                }
                folder.extend_from_slice(parts[depth]);
            }
        }
        decide(&self.info, path).or(verdict) == Some(false)
    }
}

/// The last matching rule's verdict on `diff` for `relative`.
fn decide(rules: &[Rule], relative: &[u8]) -> Option<bool> {
    let basename = relative.iter().rposition(|&byte| byte == b'/').map(|at| at + 1);
    rules
        .iter()
        .rev()
        .find(|rule| {
            rule.pattern.matches_repo_relative_path(
                BStr::new(relative),
                basename,
                Some(false),
                gix::glob::pattern::Case::Sensitive,
                gix::glob::wildmatch::Mode::NO_MATCH_SLASH_LITERAL,
            )
        })
        .and_then(|rule| rule.diff)
}

/// The rules of a `.gitattributes` file's text that name `diff` or `binary`, in order.
fn parse_rules(text: &[u8]) -> Vec<Rule> {
    let mut rules = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(b"#") {
            continue;
        }
        let mut parts = line.fields();
        let Some(pattern) = parts.next().and_then(gix::glob::Pattern::from_bytes_without_negation) else {
            continue;
        };
        let mut diff = None;
        for attribute in parts {
            match attribute {
                b"binary" | b"-diff" => diff = Some(false),
                b"diff" | b"!diff" => diff = Some(true),
                _ if attribute.starts_with(b"diff=") => diff = Some(true),
                _ => {}
            }
        }
        if diff.is_some() {
            rules.push(Rule { pattern, diff });
        }
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs git (only to build the fixture) in `folder` with no user or system configuration.
    fn git(folder: &Path, args: &[&str]) {
        let done = std::process::Command::new("git")
            .args(args)
            .current_dir(folder)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    }

    fn lines(count: usize, word: &str) -> String {
        (1..=count).map(|n| format!("{word} {n}\n")).collect()
    }

    /// The mockup's example tree: every kind of change, staged and unstaged, with the counts worked out by hand.
    #[test]
    fn the_counts_of_every_kind_of_change() {
        let base = std::env::temp_dir().join(format!("boltty-changes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("repo");
        fs::create_dir_all(repo.join("sub")).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        for (name, text) in [("a.txt", lines(10, "line")), ("b.txt", lines(5, "line")), ("c.txt", lines(3, "line")), ("d.txt", lines(3, "line")), ("gen.dat", lines(3, "gen"))] {
            fs::write(repo.join(name), text).unwrap();
        }
        fs::write(repo.join("img.bin"), (0..=255u8).collect::<Vec<_>>()).unwrap();
        fs::write(repo.join("sub/keep.txt"), "keep\n").unwrap();
        fs::write(repo.join(".gitattributes"), "gen.dat -diff\n").unwrap();
        fs::write(repo.join(".gitignore"), "ignored/\n").unwrap();
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-q", "-m", "start"]);
        assert_eq!(read(&repo).unwrap().unwrap().files, []);
        let a = fs::read_to_string(repo.join("a.txt")).unwrap().replace("line 3\n", "line 3 changed\n") + "line 11\nline 12\n";
        fs::write(repo.join("a.txt"), a).unwrap();
        fs::write(repo.join("b.txt"), lines(3, "line")).unwrap();
        git(&repo, &["add", "b.txt"]);
        fs::write(repo.join("c.txt"), "line 1 staged\nline 2\nline 3\n").unwrap();
        git(&repo, &["add", "c.txt"]);
        fs::write(repo.join("c.txt"), "line 1 staged\nline 2 unstaged\nline 3\n").unwrap();
        fs::remove_file(repo.join("d.txt")).unwrap();
        fs::write(repo.join("e.txt"), "e 1\ne 2\n").unwrap();
        git(&repo, &["add", "e.txt"]);
        fs::write(repo.join("gen.dat"), "gen 1\ngen 2 changed\ngen 3\n").unwrap();
        fs::write(repo.join("img.bin"), (0..=255u8).rev().collect::<Vec<_>>()).unwrap();
        fs::write(repo.join("new.txt"), lines(4, "new")).unwrap();
        fs::create_dir(repo.join("ignored")).unwrap();
        fs::write(repo.join("ignored/x.txt"), lines(100, "x")).unwrap();
        let found = read(&repo).unwrap().unwrap();
        let shown: Vec<(String, Status, usize, usize, bool)> = found
            .files
            .iter()
            .map(|f| (String::from_utf8_lossy(&f.path).into_owned(), f.status, f.added, f.removed, f.binary))
            .collect();
        let name = |s: &str| s.to_owned();
        assert_eq!(
            shown,
            [
                (name("a.txt"), Status::Modified, 3, 1, false),
                (name("b.txt"), Status::Modified, 0, 2, false),
                (name("c.txt"), Status::Modified, 2, 2, false),
                (name("d.txt"), Status::Deleted, 0, 3, false),
                (name("e.txt"), Status::Added, 2, 0, false),
                (name("gen.dat"), Status::Modified, 0, 0, true),
                (name("img.bin"), Status::Modified, 0, 0, true),
                (name("new.txt"), Status::Untracked, 4, 0, false),
            ]
        );
        assert_eq!(found.totals(), (8, 11, 8));
        // Outside a work tree: nothing.
        assert!(read(&base).unwrap().is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn attribute_rules_mark_binary() {
        let rules = parse_rules(b"# c\n*.txt binary\nkeep.txt diff\ngen.dat -diff\n");
        assert_eq!(decide(&rules, b"a.txt"), Some(false));
        assert_eq!(decide(&rules, b"keep.txt"), Some(true));
        assert_eq!(decide(&rules, b"gen.dat"), Some(false));
        assert_eq!(decide(&rules, b"b.md"), None);
    }
}
