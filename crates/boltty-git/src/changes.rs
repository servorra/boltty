//! A work tree's uncommitted changes against HEAD: staged and unstaged together, untracked files with their lines,
//! ignored files left out. The window's badge, chip and Changes list all read it, so they cannot disagree.
//!
//! Nothing here runs a program and nothing writes. A repository can name programs in its configuration and its
//! `.gitattributes` (filters, textconv, `diff.external`, `core.fsmonitor`, hooks) that the `git` program runs; this
//! reads the index, HEAD's blobs and the files' raw bytes through gix instead, and parses `.gitattributes` itself
//! for the one thing it needs, whether a file is marked binary. The ignore rules are
//! [`worktrees`](crate::worktrees)'s, so a worktree's "has changes" and these counts follow the same rules.
//!
//! A read that follows another of the same tree reads again only what changed since (see `memory`).

use std::{
    collections::HashMap,
    fs,
    io::Read,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::Arc,
};

use gix::{
    ObjectId,
    bstr::{BStr, ByteSlice},
    index::entry::Mode,
};

use crate::{
    Error,
    faults::planted,
    line_hunks_bytes,
    memory::{FileStamp, Folders, Rules, Seen, Tracked, holds_home, same_stat},
};

/// A file is binary when a NUL byte is among its first bytes, as git decides.
const BINARY_PROBE: usize = 8000;
/// The largest text, on each side, that is compared line by line; a larger one counts its lines only.
const MAX_DIFF_BYTES: u64 = 2 * 1024 * 1024;
/// The largest tracked file read into memory to compare with HEAD's blob.
const MAX_COMPARE_BYTES: u64 = 64 * 1024 * 1024;

/// What counts as untracked.
const RULES: Rules = Rules { global_ignores: true, skip_nested: true, report_ignored: false, walk_ignored: false };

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
    /// Precomputed `(files, added, removed)`, worked out once per read.
    totals: (usize, usize, usize),
    /// The changed files in byte order of their paths.
    pub files: Vec<ChangedFile>,
}

impl Changes {
    /// The number of files, of lines added and of lines removed.
    pub fn totals(&self) -> (usize, usize, usize) {
        self.totals
    }
}

fn sum_totals(files: &[ChangedFile]) -> (usize, usize, usize) {
    let added = files.iter().map(|file| file.added).sum();
    let removed = files.iter().map(|file| file.removed).sum();
    (files.len(), added, removed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CachedEntry {
    stamp: FileStamp,
    lines: usize,
    content_binary: bool,
}

/// A tracked file whose bytes were compared with HEAD's blob, and what came of it.
#[derive(Clone, Copy, Debug)]
struct Compared {
    seen: Seen,
    head: ObjectId,
    /// `.gitattributes` marked it binary then.
    marked: bool,
    /// Lines added and removed and whether it is binary; None when the bytes were the same.
    found: Option<(usize, usize, bool)>,
}

/// What the last read of one work tree found, for the next one to build on: the index and HEAD, each folder's untracked
/// files, the line counts of untracked and added files (kept while a file's device, inode, size, mtime and ctime are
/// unchanged) and the comparisons with HEAD.
#[derive(Default, Debug)]
pub struct Cache {
    top: PathBuf,
    entries: HashMap<Vec<u8>, CachedEntry>,
    compared: HashMap<Vec<u8>, Compared>,
    /// The lines of HEAD's blobs that the work tree lost, and whether each is binary.
    gone: HashMap<ObjectId, (usize, bool)>,
    tracked: Option<Tracked>,
    folders: Folders,
    /// What the last read found, given again while nothing changed.
    last: Option<Arc<Changes>>,
    #[cfg(test)]
    last_opens: usize,
}

/// What a read looks up in the last read's cache, and what it leaves for the next.
struct CountState<'a> {
    repo: &'a gix::Repository,
    attributes: Attributes,
    old: HashMap<Vec<u8>, CachedEntry>,
    next: HashMap<Vec<u8>, CachedEntry>,
    old_compared: HashMap<Vec<u8>, Compared>,
    next_compared: HashMap<Vec<u8>, Compared>,
    old_gone: HashMap<ObjectId, (usize, bool)>,
    next_gone: HashMap<ObjectId, (usize, bool)>,
    #[cfg(test)]
    opens: usize,
}

/// The changes of the work tree that holds `folder`; None outside any work tree. An error means the repository could
/// not be read (a damaged index, say), which the window words as such.
pub fn read(folder: &Path) -> Result<Option<Arc<Changes>>, Error> {
    read_with_cache(folder, &mut Cache::default())
}

/// As [`read`], reusing line counts from `cache` for untracked and added files whose metadata has not changed since
/// the last read of the same work tree, and dropping entries for files that are no longer present.
pub fn read_with_cache(folder: &Path, cache: &mut Cache) -> Result<Option<Arc<Changes>>, Error> {
    let Ok(repo) = gix::discover_opts(
        folder,
        gix::discover::upwards::Options::default(),
        gix::open::Options::isolated(),
    ) else {
        *cache = Cache::default();
        return Ok(None);
    };
    let Some(workdir) = repo.workdir() else {
        *cache = Cache::default();
        return Ok(None);
    };
    let Ok(mut top) = fs::canonicalize(workdir) else {
        *cache = Cache::default();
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
    if cache.top != top {
        *cache = Cache { top: top.clone(), ..Cache::default() };
    }
    // The planted `rebuilds-every-read` keeps the line counts alone, as if nothing else had been remembered.
    if planted("rebuilds-every-read") {
        cache.tracked = None;
        cache.folders = Folders::default();
        cache.compared.clear();
        cache.gone.clear();
    }
    if cache.folders.unchanged(&repo, cache.tracked.as_ref(), RULES)
        && let Some(last) = &cache.last
    {
        #[cfg(test)]
        {
            cache.last_opens = 0;
        }
        return Ok(Some(Arc::clone(last)));
    }
    let tracked = Tracked::load(&repo, cache.tracked.take())?;
    let mut files: Vec<ChangedFile> = Vec::new();
    let mut state = CountState {
        repo: &repo,
        attributes: Attributes::new(&repo, &top),
        old: std::mem::take(&mut cache.entries),
        next: HashMap::new(),
        old_compared: std::mem::take(&mut cache.compared),
        next_compared: HashMap::new(),
        old_gone: std::mem::take(&mut cache.gone),
        next_gone: HashMap::new(),
        #[cfg(test)]
        opens: 0,
    };
    // One buffer for every path: a big tree has tens of thousands.
    let mut file = top.clone().into_os_string().into_encoded_bytes();
    file.push(b'/');
    let below_top = file.len();
    for entry in tracked.index.entries() {
        // A submodule's commit is not a file of this tree.
        if entry.mode == Mode::COMMIT {
            continue;
        }
        let path: &[u8] = entry.path(&tracked.index);
        file.truncate(below_top);
        file.extend_from_slice(path);
        let file = Path::new(std::ffi::OsStr::from_bytes(&file));
        let in_head = tracked.in_head(path, entry);
        let Ok(meta) = fs::symlink_metadata(file) else {
            if let Some(id) = in_head {
                files.push(deleted(path, id, &mut state));
            }
            continue;
        };
        match in_head {
            Some(id) => {
                if entry.id == id && same_stat(&meta, entry) {
                    continue;
                }
                files.extend(against_head(file, &meta, path, id, &mut state));
            }
            None => files.push(counted(file, &meta, path, Status::Added, &mut state)),
        }
    }
    // What HEAD has that the index lost: a staged deletion (or a file taken out of the index and put back).
    for (path, id) in &tracked.lost {
        let file = top.join(std::ffi::OsStr::from_bytes(path));
        match fs::symlink_metadata(&file) {
            Err(_) => files.push(deleted(path, *id, &mut state)),
            Ok(meta) => files.extend(against_head(&file, &meta, path, *id, &mut state)),
        }
    }
    if !planted("untracked-uncounted") && !holds_home(&top) {
        for found in cache.folders.walk(&repo, &tracked, &top, RULES)? {
            let file = top.join(std::ffi::OsStr::from_bytes(&found.path));
            let Ok(meta) = fs::symlink_metadata(&file) else { continue };
            // A FIFO, a socket or a device is never opened: it may block, and it holds no lines.
            if meta.is_file() || meta.file_type().is_symlink() {
                files.push(counted(&file, &meta, &found.path, Status::Untracked, &mut state));
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files.dedup_by(|a, b| a.path == b.path);
    let totals = sum_totals(&files);
    #[cfg(test)]
    {
        cache.last_opens = state.opens;
    }
    cache.entries = state.next;
    cache.compared = state.next_compared;
    cache.gone = state.next_gone;
    cache.tracked = Some(tracked);
    let changes = Arc::new(Changes { top, totals, files });
    cache.last = Some(Arc::clone(&changes));
    Ok(Some(changes))
}

/// The planted `run-repo-programs`: runs `git status`, which runs the repository's fsmonitor and filters.
fn run_git(top: &Path) {
    let _ = std::process::Command::new("git").args(["status", "--porcelain"]).current_dir(top).output();
}

/// A file HEAD has as blob `id` and the work tree lost.
fn deleted(path: &[u8], id: ObjectId, state: &mut CountState<'_>) -> ChangedFile {
    let known = state.next_gone.get(&id).or_else(|| state.old_gone.get(&id)).copied();
    let (lines, holds_nul) = known.unwrap_or_else(|| {
        state.repo.find_object(id).map_or((0, false), |blob| (line_count(&blob.data), is_binary(&blob.data)))
    });
    state.next_gone.insert(id, (lines, holds_nul));
    let binary = holds_nul || state.attributes.binary(path);
    ChangedFile {
        path: path.to_vec(),
        status: Status::Deleted,
        added: 0,
        removed: if binary { 0 } else { lines },
        binary,
    }
}

/// The file at `file` against HEAD's blob `id`: None when it holds the same bytes. An unchanged file is not read again.
fn against_head(
    file: &Path,
    meta: &fs::Metadata,
    path: &[u8],
    id: ObjectId,
    state: &mut CountState<'_>,
) -> Option<ChangedFile> {
    let seen = Seen::new(meta);
    let marked = state.attributes.binary(path);
    let known = state
        .old_compared
        .get(path)
        .filter(|old| old.head == id && (old.marked == marked || planted("attributes-remembered")) && old.seen.holds(&seen))
        .copied();
    let compared = match known {
        Some(known) => known,
        None => Compared { seen, head: id, marked, found: compare(state.repo, file, meta, id, marked)? },
    };
    state.next_compared.insert(path.to_vec(), compared);
    let (added, removed, binary) = compared.found?;
    Some(ChangedFile { path: path.to_vec(), status: Status::Modified, added, removed, binary })
}

/// Reads the file at `file` and compares it with HEAD's blob `id`: the lines added and removed and whether it is binary,
/// or an inner None when the bytes are the same. The outer None means either could not be read, or the file is too large.
#[allow(clippy::option_option)]
fn compare(
    repo: &gix::Repository,
    file: &Path,
    meta: &fs::Metadata,
    id: ObjectId,
    marked: bool,
) -> Option<Option<(usize, usize, bool)>> {
    let new = if meta.file_type().is_symlink() {
        fs::read_link(file).ok()?.into_os_string().into_encoded_bytes()
    } else if meta.is_file() && meta.len() <= MAX_COMPARE_BYTES {
        fs::read(file).ok()?
    } else {
        return None;
    };
    if gix::objs::compute_hash(repo.object_hash(), gix::objs::Kind::Blob, &new).is_ok_and(|found| found == id) {
        return Some(None);
    }
    let head_blob = repo.find_object(id).ok()?;
    let head_blob = &head_blob.data;
    let binary = is_binary(&new) || is_binary(head_blob) || marked;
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
    Some(Some((added, removed, binary)))
}

/// A file with no counterpart in HEAD (added or untracked): every line is an added one. A link counts as one line,
/// and a file is read in chunks, so a huge one costs time and no memory. When the file's metadata matches its cached
/// entry from the previous read of this tree, the file is not opened again (the planted `untracked-recount` always
/// recounts it, and `folder-stamp-only` never does).
fn counted(
    file: &Path,
    meta: &fs::Metadata,
    path: &[u8],
    status: Status,
    state: &mut CountState<'_>,
) -> ChangedFile {
    let mut changed = ChangedFile { path: path.to_vec(), status, added: 0, removed: 0, binary: false };
    if meta.file_type().is_symlink() {
        changed.added = 1;
        return changed;
    }
    if !meta.is_file() {
        return changed;
    }
    let stamp = FileStamp::from_metadata(meta);
    let attr_binary = state.attributes.binary(path);
    if !planted("untracked-recount")
        && let Some(&cached) = state.old.get(path)
        && (cached.stamp.same(&stamp) || planted("folder-stamp-only"))
    {
        state.next.insert(path.to_vec(), cached);
        changed.binary = cached.content_binary || attr_binary;
        changed.added = if changed.binary { 0 } else { cached.lines };
        return changed;
    }
    if attr_binary && !planted("binary-read-whole") {
        changed.binary = true;
        return changed;
    }
    #[cfg(test)]
    {
        state.opens += 1;
    }
    let Ok((lines, content_binary)) = stream_lines(file) else {
        return changed;
    };
    state.next.insert(path.to_vec(), CachedEntry { stamp, lines, content_binary });
    changed.binary = content_binary || attr_binary;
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
    stream_lines_from(&mut file)
}

fn read_chunk(reader: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    loop {
        match reader.read(buf) {
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            other => return other,
        }
    }
}

/// The lines of `reader` and whether it looks binary: stops after the first chunk when a NUL byte appears among the
/// first `BINARY_PROBE` bytes (the planted `binary-read-whole` reads the whole file to its end).
fn stream_lines_from(reader: &mut impl Read) -> std::io::Result<(usize, bool)> {
    let read_whole = planted("binary-read-whole");
    let mut probe = [0u8; BINARY_PROBE];
    let (mut lines, mut seen, mut last) = (0usize, 0usize, b'\n');
    let mut binary = false;
    while seen < BINARY_PROBE {
        let read = read_chunk(reader, &mut probe[..BINARY_PROBE - seen])?;
        if read == 0 {
            if seen > 0 && last != b'\n' {
                lines += 1;
            }
            return Ok((lines, binary));
        }
        let chunk = &probe[..read];
        if chunk.contains(&0) {
            binary = true;
            if !read_whole {
                return Ok((0, true));
            }
        }
        seen += read;
        lines += chunk.iter().filter(|&&byte| byte == b'\n').count();
        last = chunk[read - 1];
    }
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = read_chunk(reader, &mut buffer)?;
        if read == 0 {
            break;
        }
        let chunk = &buffer[..read];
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

    struct CountingReader<'a> {
        data: &'a [u8],
        pos: usize,
        reads: usize,
    }

    impl<'a> CountingReader<'a> {
        fn new(data: &'a [u8]) -> Self {
            Self { data, pos: 0, reads: 0 }
        }
    }

    impl Read for CountingReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.reads += 1;
            let remaining = &self.data[self.pos..];
            let take = remaining.len().min(buf.len());
            buf[..take].copy_from_slice(&remaining[..take]);
            self.pos += take;
            Ok(take)
        }
    }

    fn set_mtime(path: &Path, secs: i64, nsecs: i64) {
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        let times = [
            libc::timespec { tv_sec: 0, tv_nsec: libc::UTIME_OMIT },
            libc::timespec { tv_sec: secs as libc::time_t, tv_nsec: nsecs as libc::c_long },
        ];
        let rc = unsafe { libc::utimensat(libc::AT_FDCWD, c_path.as_ptr(), times.as_ptr(), 0) };
        assert_eq!(rc, 0, "utimensat failed: {}", std::io::Error::last_os_error());
    }

    #[test]
    fn binary_file_stops_after_first_chunk() {
        // NUL at byte 0 of a 256 KiB buffer: stops after reading only the 8000-byte probe chunk.
        let mut at_zero = vec![b'\n'; 256 * 1024];
        at_zero[0] = 0;
        let mut reader = CountingReader::new(&at_zero);
        assert_eq!(stream_lines_from(&mut reader).unwrap(), (0, true));
        assert_eq!(reader.pos, BINARY_PROBE);
        assert_eq!(reader.reads, 1);

        // NUL at byte 7999 (last byte of the probe window): still binary, still stops after the probe chunk.
        let mut at_edge = vec![b'a'; 256 * 1024];
        at_edge[BINARY_PROBE - 1] = 0;
        let mut reader = CountingReader::new(&at_edge);
        assert_eq!(stream_lines_from(&mut reader).unwrap(), (0, true));
        assert_eq!(reader.pos, BINARY_PROBE);
        assert_eq!(reader.reads, 1);

        // NUL at byte 8000 (just past the probe window): treated as text and read to the end.
        // 8000 'a' bytes + 1 NUL + 1000 copies of "x\n" (2000 bytes, 1000 LFs) + "tail" (4 bytes, no LF)
        // = 10005 bytes and 1001 lines.
        let mut past_edge = vec![b'a'; BINARY_PROBE];
        past_edge.push(0);
        for _ in 0..1000 {
            past_edge.extend_from_slice(b"x\n");
        }
        past_edge.extend_from_slice(b"tail");
        let mut reader = CountingReader::new(&past_edge);
        assert_eq!(stream_lines_from(&mut reader).unwrap(), (1001, false));
        assert_eq!(reader.pos, 10_005);

        // End-to-end check on a work tree with both an early-NUL binary file and a late-NUL text file.
        let base = std::env::temp_dir().join(format!("boltty-changes-bin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("repo");
        fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        fs::write(repo.join("early.bin"), &at_zero).unwrap();
        let mut late = vec![b'a'; BINARY_PROBE];
        late.extend_from_slice(b"\0\nline2\n");
        fs::write(repo.join("late.txt"), &late).unwrap();
        let found = read(&repo).unwrap().unwrap();
        let shown: Vec<(String, Status, usize, usize, bool)> = found
            .files
            .iter()
            .map(|f| (String::from_utf8_lossy(&f.path).into_owned(), f.status, f.added, f.removed, f.binary))
            .collect();
        assert_eq!(
            shown,
            [
                ("early.bin".to_owned(), Status::Untracked, 0, 0, true),
                ("late.txt".to_owned(), Status::Untracked, 2, 0, false),
            ]
        );
        assert_eq!(found.totals(), (2, 2, 0));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn untracked_and_added_cache_reuses_recounts_and_drops() {
        use std::os::unix::fs::MetadataExt;
        let base = std::env::temp_dir().join(format!("boltty-changes-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("repo");
        fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        fs::write(repo.join("keep.txt"), "keep\n").unwrap();
        git(&repo, &["add", "keep.txt"]);
        git(&repo, &["commit", "-q", "-m", "start"]);

        // Three files with hand-counted lines: a1.txt (Added, 2), u1.txt (Untracked, 4), u2.txt (Untracked, 3).
        let a1 = repo.join("a1.txt");
        let u1 = repo.join("u1.txt");
        let u2 = repo.join("u2.txt");
        fs::write(&a1, "p\nq\n").unwrap();
        git(&repo, &["add", "a1.txt"]);
        fs::write(&u1, "aa\nbb\ncc\ndd\n").unwrap();
        fs::write(&u2, "x\ny\nz\n").unwrap();

        let mut cache = Cache::default();
        let first = read_with_cache(&repo, &mut cache).unwrap().unwrap();
        assert_eq!(first.totals(), (3, 9, 0));
        assert_eq!(cache.last_opens, 3);
        assert_eq!(cache.entries.len(), 3);

        // Second read with nothing changed opens no untracked or added file.
        let second = read_with_cache(&repo, &mut cache).unwrap().unwrap();
        assert_eq!(second.totals(), (3, 9, 0));
        assert_eq!(cache.last_opens, 0);
        assert_eq!(cache.entries.len(), 3);

        // Same-size, same-mtime replacement in place: same dev, inode, size and mtime; only ctime changes.
        let before = fs::symlink_metadata(&u1).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&u1, "aabbccdd\nee\n").unwrap(); // 12 bytes, 2 lines (was 12 bytes, 4 lines).
        set_mtime(&u1, before.mtime(), before.mtime_nsec());
        let after = fs::symlink_metadata(&u1).unwrap();
        assert_eq!(after.dev(), before.dev());
        assert_eq!(after.ino(), before.ino());
        assert_eq!(after.len(), before.len());
        assert_eq!((after.mtime(), after.mtime_nsec()), (before.mtime(), before.mtime_nsec()));
        assert_ne!((after.ctime(), after.ctime_nsec()), (before.ctime(), before.ctime_nsec()));

        let third = read_with_cache(&repo, &mut cache).unwrap().unwrap();
        assert_eq!(third.totals(), (3, 7, 0));
        assert_eq!(cache.last_opens, 1);

        // Same-size, same-mtime replacement by rename (new inode and ctime) on an added file.
        let before_a = fs::symlink_metadata(&a1).unwrap();
        let staged_tmp = base.join("a1.tmp");
        fs::write(&staged_tmp, "abcd").unwrap(); // 4 bytes, 1 line (was 4 bytes, 2 lines).
        set_mtime(&staged_tmp, before_a.mtime(), before_a.mtime_nsec());
        fs::rename(&staged_tmp, &a1).unwrap();
        let after_a = fs::symlink_metadata(&a1).unwrap();
        assert_eq!(after_a.len(), before_a.len());
        assert_eq!((after_a.mtime(), after_a.mtime_nsec()), (before_a.mtime(), before_a.mtime_nsec()));

        let fourth = read_with_cache(&repo, &mut cache).unwrap().unwrap();
        assert_eq!(fourth.totals(), (3, 6, 0));
        assert_eq!(cache.last_opens, 1);

        // Removing a file drops its cache entry without reopening the remaining files.
        fs::remove_file(&u2).unwrap();
        let fifth = read_with_cache(&repo, &mut cache).unwrap().unwrap();
        assert_eq!(fifth.totals(), (2, 3, 0));
        assert_eq!(cache.last_opens, 0);
        assert_eq!(cache.entries.len(), 2);
        assert!(!cache.entries.contains_key(b"u2.txt".as_slice()));

        let _ = fs::remove_dir_all(&base);
    }
}
