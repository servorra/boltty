//! A repository's worktrees, as the window's worktree list and its New worktree dialog read them: which worktrees
//! there are, on which branch, how far each is from the main folder's branch, whether a branch name is one git takes,
//! whether a worktree holds anything a removal would lose, and which ignored files and folders it holds.
//!
//! Nothing here runs a program, and nothing writes. `git worktree add`, `git status` and `git worktree remove` run the
//! repository's hooks, filters and fsmonitor; the window types those commands into a visible shell instead. The
//! repository is opened isolated, as the rest of this crate does; the user's global ignore file is read as a file.

use std::{
    collections::{HashMap, HashSet},
    fs,
    os::unix::ffi::OsStrExt,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use gix::bstr::{BStr, ByteSlice};

use crate::{Error, error, faults::planted};

/// How many entries the size of one ignored item counts before it says "at least".
const SIZE_WALK: usize = 200_000;

/// One worktree of a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    /// Its folder, as git recorded it.
    pub folder: PathBuf,
    /// The branch it has checked out (short name), None when its HEAD is detached.
    pub branch: Option<String>,
    /// The main folder (the repository's own work tree), not a linked worktree.
    pub main: bool,
    /// Why it is locked (`git worktree lock`), Some("") when locked without a reason.
    pub locked: Option<String>,
}

/// A repository, found from any folder of its main work tree or of one of its linked worktrees.
pub struct Repository {
    repo: gix::Repository,
    main_folder: PathBuf,
}

/// Why a worktree may not be removed now, apart from the folders open in it (the window knows those).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    Main,
    Locked(String),
    Changes,
}

/// One ignored file or folder of a worktree that a removal would delete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IgnoredItem {
    /// Its path relative to the worktree, raw bytes, a folder with a trailing "/".
    pub name: Vec<u8>,
    /// Its size: the file's, or every file's below the folder (links counted as links, never followed).
    pub bytes: u64,
    /// The size is all of it (false: at least this much, the walk stopped).
    pub complete: bool,
}

impl Repository {
    /// The repository holding `folder`, or None outside any (and for a bare one). A folder whose `.git` file names a
    /// linked worktree's record counts only when that record names this folder back, so a forged `.git` file never
    /// joins a repository.
    pub fn of(folder: &Path) -> Option<Self> {
        let repo = gix::discover_opts(
            folder,
            gix::discover::upwards::Options::default(),
            gix::open::Options::isolated(),
        )
        .ok()?;
        let workdir = fs::canonicalize(repo.workdir()?).ok()?;
        let common = fs::canonicalize(repo.common_dir()).ok()?;
        let git_dir = fs::canonicalize(repo.git_dir()).ok()?;
        if git_dir != common && !planted("trusts-gitdir-file") {
            // A linked worktree: its record's `gitdir` file must name this work tree's `.git`.
            let named = fs::read(git_dir.join("gitdir")).ok()?;
            let named = PathBuf::from(std::ffi::OsStr::from_bytes(named.trim_end()));
            if fs::canonicalize(named.parent()?).ok()? != workdir {
                return None;
            }
        }
        let main_folder = common.parent()?.to_path_buf();
        let main = gix::open_opts(&main_folder, gix::open::Options::isolated()).ok()?;
        Some(Self {
            repo: main,
            main_folder,
        })
    }

    /// The repository's main folder, canonical.
    pub fn main_folder(&self) -> &Path {
        &self.main_folder
    }

    /// The main folder's branch (short name), None when its HEAD is detached.
    pub fn main_branch(&self) -> Option<String> {
        let name = self.repo.head_name().ok()??;
        Some(name.shorten().to_str_lossy().into_owned())
    }

    /// Every worktree: the main folder first, then the linked ones by name. Read from the repository's records each
    /// time, so worktrees git added or removed meanwhile show as they are.
    pub fn worktrees(&self) -> Vec<Worktree> {
        let mut out = vec![Worktree {
            folder: self.main_folder.clone(),
            branch: self.main_branch(),
            main: true,
            locked: None,
        }];
        let Ok(proxies) = self.repo.worktrees() else {
            return out;
        };
        let mut linked: Vec<Worktree> = proxies
            .into_iter()
            .filter_map(|proxy| {
                let folder = proxy.base().ok()?;
                let head = fs::read(proxy.git_dir().join("HEAD")).ok()?;
                let branch = head
                    .trim()
                    .strip_prefix(b"ref: refs/heads/")
                    .map(|name| name.to_str_lossy().into_owned());
                let locked = proxy.is_locked().then(|| {
                    proxy
                        .lock_reason()
                        .map(|r| r.to_str_lossy().trim().to_owned())
                        .unwrap_or_default()
                });
                Some(Worktree {
                    folder,
                    branch,
                    main: false,
                    locked,
                })
            })
            .collect();
        linked.sort_by(|a, b| a.folder.cmp(&b.folder));
        out.extend(linked);
        out
    }

    /// The commit branch `name` points at, None when there is no such branch.
    fn branch_tip(&self, name: &str) -> Option<gix::ObjectId> {
        let reference = self
            .repo
            .try_find_reference(format!("refs/heads/{name}").as_str())
            .ok()??;
        reference.try_id().map(|id| id.detach())
    }

    /// Whether the repository has a branch `name`.
    pub fn has_branch(&self, name: &str) -> bool {
        self.branch_tip(name).is_some()
    }

    /// Whether `name` names a commit-ish the dialog's From field may start a branch at: a branch, or a tag.
    pub fn has_start(&self, name: &str) -> bool {
        self.has_branch(name)
            || self
                .repo
                .try_find_reference(format!("refs/tags/{name}").as_str())
                .ok()
                .flatten()
                .is_some()
    }

    /// How many commits branch `branch` has that the main folder's branch does not; None when either is missing.
    pub fn commits_not_in_main(&self, branch: &str) -> Option<usize> {
        let tip = self.branch_tip(branch)?;
        let main = self.branch_tip(&self.main_branch()?)?;
        let walk = self.repo.rev_walk([tip]).with_hidden([main]).all().ok()?;
        Some(walk.filter(Result::is_ok).count())
    }

    /// The worktree that has branch `name` checked out, if one has.
    pub fn worktree_of_branch(&self, name: &str) -> Option<PathBuf> {
        self.worktrees()
            .into_iter()
            .find(|worktree| worktree.branch.as_deref() == Some(name))
            .map(|worktree| worktree.folder)
    }
}

/// What the dialog says of a branch name git would refuse, or Ok for one it takes: `git check-ref-format --branch`'s
/// rules (no space or control character, no "..", "@{", leading "." in a part, ".lock" at a part's end, "//", a
/// leading or trailing "/", a trailing "."), and no leading "-", which git would read as an option. The planted fault
/// `dash-name-accepted` lets a leading "-" through.
pub fn check_branch_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("Name the branch.");
    }
    let refuse = "Git does not accept this branch name.";
    if name.starts_with('-') && !planted("dash-name-accepted") {
        return Err(refuse);
    }
    let full = format!("refs/heads/{name}");
    if gix::validate::reference::name(BStr::new(full.as_bytes())).is_err() || name.contains('\\') {
        return Err(refuse);
    }
    Ok(())
}

/// Why worktree `folder` must not be removed (the main folder, locked, or with uncommitted changes), or None when a
/// removal loses nothing git tracks. Uncommitted means: an index entry that differs from HEAD (a staged edit, a
/// staged new file or a staged deletion), a file that differs from the index or is gone (by size and time, then by
/// its raw bytes), or a file that is neither tracked nor ignored, whatever bytes its name holds. Nothing stops the
/// walk early but finding a change, however many files there are.
pub fn held(repository: &Repository, worktree: &Worktree) -> Result<Option<Held>, Error> {
    if worktree.main {
        return Ok(Some(Held::Main));
    }
    if let Some(reason) = &worktree.locked {
        return Ok(Some(Held::Locked(reason.clone())));
    }
    let _ = repository;
    Ok(has_changes(&worktree.folder)?.then_some(Held::Changes))
}

/// Whether the work tree at `folder` has uncommitted changes (see [`held`]).
pub fn has_changes(folder: &Path) -> Result<bool, Error> {
    let repo = gix::open_opts(folder, gix::open::Options::isolated())
        .map_err(|e| error("opening the worktree", e))?;
    let index = repo
        .index_or_empty()
        .map_err(|e| error("reading the index", e))?;
    let hash = repo.object_hash();
    let head = head_files(&repo);
    let mut tracked: HashSet<Vec<u8>> = HashSet::new();
    let mut tracked_dirs: HashSet<Vec<u8>> = HashSet::new();
    let staged_only = planted("staged-looks-clean");
    for entry in index.entries() {
        let path = entry.path(&index).to_vec();
        if entry.mode == gix::index::entry::Mode::COMMIT {
            tracked.insert(path);
            continue;
        }
        for (at, byte) in path.iter().enumerate() {
            if *byte == b'/' {
                tracked_dirs.insert(path[..at].to_vec());
            }
        }
        if !staged_only && head.get(&path) != Some(&entry.id) {
            return Ok(true);
        }
        let file = folder.join(std::ffi::OsStr::from_bytes(&path));
        if !same_as_index(&file, entry, hash) {
            return Ok(true);
        }
        tracked.insert(path);
    }
    // A file HEAD has that the index lost: a staged deletion.
    if !staged_only && head.keys().any(|path| !tracked.contains(path)) {
        return Ok(true);
    }
    let mut excludes = excludes_for(&repo, &index, true)?;
    let mut pending = vec![Vec::<u8>::new()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(folder.join(std::ffi::OsStr::from_bytes(&dir))) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.as_bytes();
            if dir.is_empty() && name == b".git" {
                continue;
            }
            let utf8 = std::str::from_utf8(name).is_ok();
            if !utf8 && planted("nonutf8-skipped") {
                continue;
            }
            let relative = if dir.is_empty() {
                name.to_vec()
            } else {
                [&dir[..], b"/", name].concat()
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let is_dir = kind.is_dir();
            if !is_dir && tracked.contains(&relative) {
                continue;
            }
            if is_excluded(&mut excludes, &relative, is_dir) && !tracked_dirs.contains(&relative) {
                continue;
            }
            if is_dir {
                pending.push(relative);
            } else {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The ignored files and folders of the work tree at `folder`, each the topmost ignored path of its part of the tree
/// (an ignored folder is one item; nothing below it is listed apart), in path order, with its size. Every such item
/// is named whatever the number of files; only a size may stop counting (then `complete` is false). Links are never
/// followed. Ignore rules: the work tree's `.gitignore` files, the repository's `info/exclude` and the user's global
/// ignore file.
pub fn ignored_items(folder: &Path) -> Result<Vec<IgnoredItem>, Error> {
    let repo = gix::open_opts(folder, gix::open::Options::isolated())
        .map_err(|e| error("opening the worktree", e))?;
    let index = repo
        .index_or_empty()
        .map_err(|e| error("reading the index", e))?;
    let mut tracked: HashSet<Vec<u8>> = HashSet::new();
    let mut tracked_dirs: HashSet<Vec<u8>> = HashSet::new();
    for entry in index.entries() {
        let path = entry.path(&index).to_vec();
        for (at, byte) in path.iter().enumerate() {
            if *byte == b'/' {
                tracked_dirs.insert(path[..at].to_vec());
            }
        }
        tracked.insert(path);
    }
    let mut excludes = excludes_for(&repo, &index, true)?;
    let mut items = Vec::new();
    let mut pending = vec![Vec::<u8>::new()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(folder.join(std::ffi::OsStr::from_bytes(&dir))) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.as_bytes();
            if dir.is_empty() && name == b".git" {
                continue;
            }
            let relative = if dir.is_empty() {
                name.to_vec()
            } else {
                [&dir[..], b"/", name].concat()
            };
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // A link is a link: never walked into, even when it points at a folder.
            let is_dir =
                kind.is_dir() && !(kind.is_symlink() && !planted("ignored-follows-symlink"));
            if tracked.contains(&relative) {
                continue;
            }
            if is_excluded(&mut excludes, &relative, is_dir) && !tracked_dirs.contains(&relative) {
                let path = folder.join(std::ffi::OsStr::from_bytes(&relative));
                let (bytes, complete) = size_of(&path);
                let mut name = relative.clone();
                if is_dir {
                    name.push(b'/');
                }
                items.push(IgnoredItem {
                    name,
                    bytes,
                    complete,
                });
            } else if is_dir {
                pending.push(relative);
            }
        }
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(items)
}

/// A size as the Remove question shows it: bytes under 1 KB, whole KB under 1 MB, then MB or GB with one decimal.
pub fn size_text(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;
    match bytes {
        b if b < KB => format!("{b} B"),
        b if b < MB => format!("{} KB", (b + KB / 2) / KB),
        b if b < GB => format!("{:.1} MB", b as f64 / MB as f64),
        b => format!("{:.1} GB", b as f64 / GB as f64),
    }
}

/// The size of the file or link at `path`, or of everything below the folder there (links not followed), and
/// whether that is all of it.
fn size_of(path: &Path) -> (u64, bool) {
    let follow = planted("ignored-follows-symlink");
    let meta = if follow {
        fs::metadata(path)
    } else {
        fs::symlink_metadata(path)
    };
    let Ok(meta) = meta else { return (0, true) };
    if !meta.is_dir() {
        return (meta.len(), true);
    }
    let mut total = 0;
    let mut counted = 0;
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            counted += 1;
            if counted > SIZE_WALK {
                return (total, false);
            }
            let path = entry.path();
            let meta = if follow {
                fs::metadata(&path)
            } else {
                fs::symlink_metadata(&path)
            };
            let Ok(meta) = meta else { continue };
            if meta.is_dir() {
                pending.push(path);
            } else {
                total += meta.len();
            }
        }
    }
    (total, true)
}

/// Every file HEAD's tree holds and its blob id, by its raw path.
pub(crate) fn head_files(repo: &gix::Repository) -> HashMap<Vec<u8>, gix::ObjectId> {
    head_map(repo).unwrap_or_default()
}

/// As [`head_files`]; None when HEAD has no tree or it could not be read whole.
pub(crate) fn head_map(repo: &gix::Repository) -> Option<HashMap<Vec<u8>, gix::ObjectId>> {
    let mut files = HashMap::new();
    let tree = repo.head_tree().ok()?;
    let mut recorder = gix::traverse::tree::Recorder::default();
    tree.traverse().breadthfirst(&mut recorder).ok()?;
    for entry in recorder.records {
        if !entry.mode.is_tree() {
            files.insert(entry.filepath.to_vec(), entry.oid);
        }
    }
    Some(files)
}

/// Whether the file at `path` holds what the index entry records: by size and modification time when both match,
/// else by hashing its raw bytes (a link's target for a link).
pub(crate) fn same_as_index(path: &Path, entry: &gix::index::Entry, hash: gix::hash::Kind) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    let bytes = if entry.mode == gix::index::entry::Mode::SYMLINK {
        if !meta.file_type().is_symlink() {
            return false;
        }
        match fs::read_link(path) {
            Ok(target) => target.into_os_string().into_encoded_bytes(),
            Err(_) => return false,
        }
    } else {
        if !meta.is_file() {
            return false;
        }
        let size = u32::try_from(meta.len()).unwrap_or(u32::MAX);
        let same_time = u32::try_from(meta.mtime()).ok() == Some(entry.stat.mtime.secs)
            && u32::try_from(meta.mtime_nsec()).ok() == Some(entry.stat.mtime.nsecs);
        if same_time && size == entry.stat.size {
            return true;
        }
        match fs::read(path) {
            Ok(bytes) => bytes,
            Err(_) => return false,
        }
    };
    gix::objs::compute_hash(hash, gix::objs::Kind::Blob, &bytes)
        .is_ok_and(|found| found == entry.id)
}

/// The ignore rules of `repo`'s work tree: its `.gitignore` files and `info/exclude` (gix reads those), and the
/// user's global ignore file with `global`, read here as a file because the repository is opened without global configuration.
pub(crate) fn excludes_for<'repo>(
    repo: &'repo gix::Repository,
    index: &gix::index::State,
    global: bool,
) -> Result<gix::AttributeStack<'repo>, Error> {
    let mut overrides = gix::ignore::Search::default();
    if global
        && !planted("exclude-file-unread")
        && let Some(global) = global_ignore_file()
        && let Ok(bytes) = fs::read(&global)
    {
        let _ = overrides.add_patterns_buffer(
            &bytes,
            global,
            None,
            gix::ignore::search::Ignore::default(),
        );
    }
    let source = if planted("exclude-file-unread") {
        gix::worktree::stack::state::ignore::Source::IdMapping
    } else {
        gix::worktree::stack::state::ignore::Source::WorktreeThenIdMappingIfNotSkipped
    };
    repo.excludes(index, Some(overrides), source)
        .map_err(|e| error("reading the ignore rules", e))
}

/// Whether `relative` (raw bytes, "/"-separated) is ignored.
pub(crate) fn is_excluded(
    excludes: &mut gix::AttributeStack<'_>,
    relative: &[u8],
    is_dir: bool,
) -> bool {
    let mode = if is_dir {
        gix::index::entry::Mode::DIR
    } else {
        gix::index::entry::Mode::FILE
    };
    excludes
        .at_entry(BStr::new(relative), Some(mode))
        .map(|platform| platform.is_excluded())
        .unwrap_or(false)
}

/// The user's global ignore file: `core.excludesFile` from the global configuration files, else
/// `$XDG_CONFIG_HOME/git/ignore` (or `~/.config/git/ignore`).
pub(crate) fn global_ignore_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.as_ref().map(|home| home.join(".config")));
    let configs = [
        xdg.as_ref().map(|xdg| xdg.join("git/config")),
        home.as_ref().map(|home| home.join(".gitconfig")),
    ];
    for config in configs.into_iter().flatten() {
        let Ok(text) = fs::read_to_string(&config) else {
            continue;
        };
        let mut in_core = false;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_core = line.to_ascii_lowercase().starts_with("[core");
                continue;
            }
            if !in_core {
                continue;
            }
            if let Some((key, value)) = line.split_once('=')
                && key.trim().eq_ignore_ascii_case("excludesfile")
            {
                let value = value.trim().trim_matches('"');
                return Some(match (value.strip_prefix("~/"), &home) {
                    (Some(rest), Some(home)) => home.join(rest),
                    _ => PathBuf::from(value),
                });
            }
        }
    }
    xdg.map(|xdg| xdg.join("git/ignore"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_names_as_git_takes_them() {
        assert_eq!(check_branch_name(""), Err("Name the branch."));
        for refused in [
            "-x", "--force", "-b", "a b", "a..b", "a@{b", ".hid", "a/.b", "a//b", "x.lock", "a/",
            "/a", "a.", "a\tb", "a\u{1b}b",
        ] {
            assert_eq!(
                check_branch_name(refused),
                Err("Git does not accept this branch name."),
                "{refused:?}"
            );
        }
        for taken in ["fix/find-wrap", "release-notes", "a-b", "x;y", "$(m)"] {
            assert_eq!(check_branch_name(taken), Ok(()), "{taken:?}");
        }
    }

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
        assert!(
            done.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
    }

    #[test]
    fn changes_and_ignored_items_of_a_worktree() {
        let base = std::env::temp_dir().join(format!("boltty-worktrees-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("proj");
        fs::create_dir_all(repo.join("src")).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        fs::write(repo.join("README"), "r\n").unwrap();
        fs::write(repo.join("src/main.rs"), "fn main() {}\n").unwrap();
        fs::write(repo.join(".gitignore"), ".env\nignored/\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "one"]);
        git(
            &repo,
            &["worktree", "add", "-q", "-b", "side", "../wt", "main"],
        );
        let wt = base.join("wt");
        let found = Repository::of(&wt).unwrap();
        assert_eq!(found.main_folder(), fs::canonicalize(&repo).unwrap());
        assert_eq!(found.worktrees().len(), 2);
        assert_eq!(found.commits_not_in_main("side"), Some(0));
        assert!(!has_changes(&wt).unwrap());
        // Each kind of change, made and undone in turn.
        fs::write(wt.join("README"), "edited\n").unwrap();
        assert!(has_changes(&wt).unwrap(), "unstaged edit");
        git(&wt, &["add", "README"]);
        assert!(has_changes(&wt).unwrap(), "staged edit");
        git(&wt, &["reset", "-q", "--hard"]);
        assert!(!has_changes(&wt).unwrap());
        git(&wt, &["rm", "-q", "--cached", "src/main.rs"]);
        assert!(has_changes(&wt).unwrap(), "staged deletion");
        git(&wt, &["reset", "-q", "--hard"]);
        fs::write(wt.join(std::ffi::OsStr::from_bytes(b"new-\xff")), "x").unwrap();
        assert!(
            has_changes(&wt).unwrap(),
            "untracked name that is not UTF-8"
        );
        fs::remove_file(wt.join(std::ffi::OsStr::from_bytes(b"new-\xff"))).unwrap();
        // Ignored items: a file, a folder (holding a link to a file outside, counted as a link) and info/exclude.
        fs::write(wt.join(".env"), vec![b'x'; 1024]).unwrap();
        fs::create_dir(wt.join("ignored")).unwrap();
        fs::write(wt.join("ignored/data"), vec![b'y'; 2048]).unwrap();
        fs::write(base.join("big"), vec![b'z'; 5_000_000]).unwrap();
        std::os::unix::fs::symlink(base.join("big"), wt.join("ignored/link")).unwrap();
        fs::write(repo.join(".git/info/exclude"), "secret.key\n").unwrap();
        fs::write(wt.join("secret.key"), "0123456789ab").unwrap();
        assert!(!has_changes(&wt).unwrap(), "ignored files are no change");
        let items = ignored_items(&wt).unwrap();
        let shown: Vec<(String, String)> = items
            .iter()
            .map(|item| {
                (
                    String::from_utf8_lossy(&item.name).into_owned(),
                    size_text(item.bytes),
                )
            })
            .collect();
        let link = fs::symlink_metadata(wt.join("ignored/link")).unwrap().len();
        assert_eq!(
            shown,
            [
                (".env".to_owned(), "1 KB".to_owned()),
                ("ignored/".to_owned(), size_text(2048 + link)),
                ("secret.key".to_owned(), "12 B".to_owned()),
            ]
        );
        // A folder whose .git file names the worktree's record, which does not point back, is not of the repository.
        let forged = base.join("forged");
        fs::create_dir(&forged).unwrap();
        let record = fs::canonicalize(repo.join(".git/worktrees/wt")).unwrap();
        fs::write(
            forged.join(".git"),
            format!("gitdir: {}\n", record.display()),
        )
        .unwrap();
        assert!(Repository::of(&forged).is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn sizes_as_the_question_shows_them() {
        assert_eq!(size_text(12), "12 B");
        assert_eq!(size_text(1024), "1 KB");
        assert_eq!(size_text(4_404_019), "4.2 MB");
        assert_eq!(size_text(3), "3 B");
    }
}
