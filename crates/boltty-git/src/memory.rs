//! What one read of a work tree remembers for the next one: the index and how it differs from HEAD, each folder's
//! untracked entries, and the files whose bytes had to be compared.
//!
//! A read looks at every tracked file and every folder (one `lstat` each), but it reads the index, HEAD's trees, a
//! folder's entries or a file again only when its stamp says it may have changed. A stamp taken less than [`SETTLED`]
//! after the last change is never trusted: a second change within the same clock tick would leave it as it was.
//!
//! When the system reports that nothing happened in any folder of the tree (see `watch`), and the index, HEAD and the
//! ignore files are as they were, even those looks are left out, for [`LOOK_AFTER`] at most.

use std::{
    cmp::Ordering,
    collections::{HashMap, hash_map::DefaultHasher},
    fs,
    hash::{Hash, Hasher},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use gix::{ObjectId, index::entry::Mode};

use crate::{
    Error, error,
    faults::planted,
    watch::Watches,
    worktrees::{excludes_for, global_ignore_file, head_map, is_excluded},
};

/// The most work-tree entries one read walks for untracked files.
const MAX_WALK: usize = 200_000;
/// How old a change must be before the stamp taken after it is trusted.
const SETTLED: Duration = Duration::from_secs(1);
/// How long folders are remembered at most, for file systems that do not keep a folder's times.
const FORGET_AFTER: Duration = Duration::from_secs(300);

/// How long a tree that reports nothing goes without a look at its files, for changes no event tells of (a mount below
/// the top folder, a folder reached through a link).
const LOOK_AFTER: Duration = Duration::from_secs(60);

/// File metadata identifying one state of a file or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileStamp {
    dev: u64,
    ino: u64,
    size: u64,
    mtime: i64,
    mtime_nsec: i64,
    ctime: i64,
    ctime_nsec: i64,
}

impl FileStamp {
    pub(crate) fn from_metadata(meta: &fs::Metadata) -> Self {
        Self {
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.len(),
            mtime: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
            ctime: meta.ctime(),
            ctime_nsec: meta.ctime_nsec(),
        }
    }

    /// Whether `meta` is of the same file or folder, in whatever state.
    fn same_place(&self, meta: &fs::Metadata) -> bool {
        (self.dev, self.ino) == (meta.dev(), meta.ino())
    }

    /// Whether both name the same state (the planted `size-time-only` leaves the change time out).
    pub(crate) fn same(&self, other: &Self) -> bool {
        if planted("size-time-only") {
            return (self.size, self.mtime, self.mtime_nsec)
                == (other.size, other.mtime, other.mtime_nsec);
        }
        self == other
    }
}

/// A stamp, and whether it was old enough when it was taken to vouch for what was read right after it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seen {
    stamp: FileStamp,
    settled: bool,
}

impl Seen {
    pub(crate) fn new(meta: &fs::Metadata) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let changed = Duration::new(
            u64::try_from(meta.ctime()).unwrap_or(0),
            u32::try_from(meta.ctime_nsec()).unwrap_or(0),
        );
        Self {
            stamp: FileStamp::from_metadata(meta),
            settled: now.checked_sub(changed).is_some_and(|age| age >= SETTLED),
        }
    }

    /// The file `path` leads to, links followed; None when there is none.
    fn at(path: &Path) -> Option<Self> {
        fs::metadata(path).ok().map(|meta| Self::new(&meta))
    }

    /// Whether what was read after this stamp still holds for `now`.
    pub(crate) fn holds(&self, now: &Self) -> bool {
        self.settled && self.stamp.same(&now.stamp)
    }
}

/// As [`Seen::holds`], for something that may be missing: missing before and now is unchanged.
fn still(old: Option<&Seen>, now: Option<&Seen>) -> bool {
    match (old, now) {
        (None, None) => true,
        (Some(old), Some(now)) => old.holds(now),
        _ => false,
    }
}

/// The index and how it differs from HEAD's tree.
#[derive(Debug)]
pub(crate) struct Tracked {
    index_seen: Option<Seen>,
    head: Option<ObjectId>,
    /// HEAD's tree was read whole; false while the repository is damaged or being repacked.
    head_read: bool,
    pub(crate) index: gix::index::File,
    /// Index entries whose blob is not HEAD's, with the blob HEAD has at that path, if any.
    differing: HashMap<Vec<u8>, Option<ObjectId>>,
    /// Files HEAD has and the index does not, by path.
    pub(crate) lost: Vec<(Vec<u8>, ObjectId)>,
    /// A hash of what the walk for untracked files depends on: the paths, and the ignore files' blobs.
    names: u64,
}

impl Tracked {
    /// The index of `repo` against HEAD: `old` when neither changed since.
    pub(crate) fn load(repo: &gix::Repository, old: Option<Self>) -> Result<Self, Error> {
        if let Some(old) = old
            && old.current(repo)
        {
            return Ok(old);
        }
        let index_path = repo.index_path();
        let index_seen = Seen::at(&index_path);
        let head = repo.head_id().ok().map(gix::Id::detach);
        let index = if index_seen.is_some() {
            repo.open_index()
                .map_err(|e| error("reading the index", e))?
        } else {
            gix::index::File::from_state(gix::index::State::new(repo.object_hash()), index_path)
        };
        let (mut unmatched, head_read) = match (head, head_map(repo)) {
            (_, Some(files)) => (files, true),
            (None, None) => (HashMap::new(), true),
            (Some(_), None) => (HashMap::new(), false),
        };
        let mut differing = HashMap::new();
        let mut names = DefaultHasher::new();
        let mut last: Option<(&[u8], Option<ObjectId>)> = None;
        for entry in index.entries() {
            let path: &[u8] = entry.path(&index);
            path.hash(&mut names);
            entry.mode.bits().hash(&mut names);
            entry.flags.bits().hash(&mut names);
            if path == b".gitignore" || path.ends_with(b"/.gitignore") {
                entry.id.as_bytes().hash(&mut names);
            }
            // A path in conflict has several entries, all against the same file of HEAD.
            let in_head = match last {
                Some((name, id)) if name == path => id,
                _ => unmatched.remove(path),
            };
            last = Some((path, in_head));
            if in_head != Some(entry.id) {
                differing.insert(path.to_vec(), in_head);
            }
        }
        let mut lost: Vec<_> = unmatched.into_iter().collect();
        lost.sort_unstable();
        Ok(Self {
            index_seen,
            head,
            head_read,
            index,
            differing,
            lost,
            names: names.finish(),
        })
    }

    /// Whether the index and HEAD of `repo` are the ones this was read from.
    fn current(&self, repo: &gix::Repository) -> bool {
        let head = repo.head_id().ok().map(gix::Id::detach);
        self.head_read
            && (self.head == head || planted("head-file-only"))
            && still(
                self.index_seen.as_ref(),
                Seen::at(&repo.index_path()).as_ref(),
            )
    }

    /// The blob HEAD holds at the path of `entry`, which is `path`.
    pub(crate) fn in_head(&self, path: &[u8], entry: &gix::index::Entry) -> Option<ObjectId> {
        if self.differing.is_empty() {
            return Some(entry.id);
        }
        self.differing.get(path).copied().unwrap_or(Some(entry.id))
    }

    /// Whether the index holds `path`.
    fn has(&self, path: &[u8]) -> bool {
        let entries = self.index.entries();
        let at = entries.partition_point(|entry| {
            let name: &[u8] = entry.path(&self.index);
            name < path
        });
        entries.get(at).is_some_and(|entry| {
            let name: &[u8] = entry.path(&self.index);
            name == path
        })
    }

    /// Whether the index holds a file below the folder `path`.
    pub(crate) fn has_below(&self, path: &[u8]) -> bool {
        let below = |name: &[u8]| {
            let shared = name.len().min(path.len());
            name[..shared]
                .cmp(&path[..shared])
                .then_with(|| match name.get(path.len()) {
                    Some(byte) => byte.cmp(&b'/'),
                    None => Ordering::Less,
                })
        };
        let entries = self.index.entries();
        let at = entries.partition_point(|entry| below(entry.path(&self.index)) == Ordering::Less);
        entries
            .get(at)
            .is_some_and(|entry| below(entry.path(&self.index)) == Ordering::Equal)
    }

    fn is_lost(&self, path: &[u8]) -> bool {
        self.lost
            .binary_search_by(|(name, _)| name.as_slice().cmp(path))
            .is_ok()
    }
}

/// How a walk treats what it meets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rules {
    /// The user's global ignore file counts too.
    pub(crate) global_ignores: bool,
    /// An untracked folder with a `.git` of its own is another repository and is left out.
    pub(crate) skip_nested: bool,
    /// Ignored entries are reported: a folder once, or file by file with `walk_ignored`.
    pub(crate) report_ignored: bool,
    pub(crate) walk_ignored: bool,
}

/// An entry of the work tree that the index does not hold.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Found {
    /// Its path below the top folder, raw bytes, "/"-separated.
    pub(crate) path: Vec<u8>,
    pub(crate) ignored: bool,
}

/// One folder as the last walk found it.
#[derive(Debug)]
struct Folder {
    seen: Seen,
    /// Its `.gitignore`, whose edits leave the folder's own times alone.
    ignore_file: Option<Seen>,
    entries: usize,
    /// Untracked files and links by name, and ignored entries when they are reported.
    files: Vec<(Box<[u8]>, bool)>,
    /// Folders to walk, by name, and whether each is ignored as a whole.
    folders: Vec<(Box<[u8]>, bool)>,
    /// The system reports what happens in it.
    watched: bool,
    round: u64,
}

/// The untracked part of a work tree, folder by folder.
#[derive(Debug, Default)]
pub(crate) struct Folders {
    names: u64,
    rules: Option<Rules>,
    /// The ignore files outside the walk and the configuration that names one.
    sources: Vec<(PathBuf, Option<Seen>)>,
    made: Option<Instant>,
    known: HashMap<Vec<u8>, Folder>,
    round: u64,
    watches: Watches,
    /// When every file and folder was last looked at; None while the last walk was cut short.
    looked: Option<Instant>,
}

fn join(folder: &[u8], name: &[u8]) -> Vec<u8> {
    if folder.is_empty() {
        name.to_vec()
    } else {
        [folder, b"/", name].concat()
    }
}

/// The ignore and attribute files that no folder of the work tree holds, and the configuration files that can name another.
fn outside_sources(repo: &gix::Repository, rules: Rules) -> Vec<(PathBuf, Option<Seen>)> {
    let mut paths = vec![
        repo.common_dir().join("info/exclude"),
        repo.common_dir().join("info/attributes"),
        repo.common_dir().join("config"),
        repo.git_dir().join("config.worktree"),
    ];
    if let Ok(Some(named)) = repo.config_snapshot().trusted_path("core.excludesFile") {
        paths.push(named);
    }
    if rules.global_ignores {
        paths.extend(global_ignore_file());
    }
    paths
        .into_iter()
        .map(|path| {
            let seen = Seen::at(&path);
            (path, seen)
        })
        .collect()
}

impl Folders {
    /// Whether a read would find what the last one found: nothing happened in any folder since before that read began,
    /// and what lies outside the folders is as it was. Ask once, before each read.
    pub(crate) fn unchanged(
        &mut self,
        repo: &gix::Repository,
        tracked: Option<&Tracked>,
        rules: Rules,
    ) -> bool {
        // Asked first and always: it starts the time the next answer covers.
        let quiet = self.watches.quiet();
        quiet
            && self.rules == Some(rules)
            && self
                .looked
                .is_some_and(|looked| looked.elapsed() < LOOK_AFTER)
            && tracked.is_some_and(|tracked| tracked.current(repo))
            && self.same_sources(&outside_sources(repo, rules))
    }

    fn same_sources(&self, now: &[(PathBuf, Option<Seen>)]) -> bool {
        self.sources.len() == now.len()
            && self
                .sources
                .iter()
                .zip(now)
                .all(|((old, was), (new, is))| old == new && still(was.as_ref(), is.as_ref()))
    }

    fn forget(&mut self) {
        self.known.clear();
        self.watches.release();
    }

    /// Forgets every folder unless `tracked`, `rules` and the ignore files outside the walk are as they were.
    fn check(&mut self, repo: &gix::Repository, tracked: &Tracked, rules: Rules) {
        let sources = outside_sources(repo, rules);
        let same_sources = self.same_sources(&sources);
        // Where every folder is watched, its times are kept too.
        let fresh =
            self.looked.is_some() || self.made.is_some_and(|made| made.elapsed() < FORGET_AFTER);
        if !fresh
            || self.names != tracked.names
            || self.rules != Some(rules)
            || (!same_sources && !planted("ignore-rules-remembered"))
        {
            self.forget();
            self.made = Some(Instant::now());
        }
        self.names = tracked.names;
        self.rules = Some(rules);
        self.sources = sources;
    }

    /// Every entry of the work tree at `top` that `tracked` does not hold, in no order. At most `MAX_WALK` entries
    /// are looked at.
    pub(crate) fn walk(
        &mut self,
        repo: &gix::Repository,
        tracked: &Tracked,
        top: &Path,
        rules: Rules,
    ) -> Result<Vec<Found>, Error> {
        self.check(repo, tracked, rules);
        self.looked = None;
        if self.watches.lost_one() {
            for folder in self.known.values_mut() {
                folder.watched = false;
            }
        }
        loop {
            if let Some((found, whole)) = self.walk_once(repo, tracked, top, rules)? {
                let kept = self.known.len();
                self.known.retain(|_, folder| folder.round == self.round);
                if self.known.len() < kept {
                    // Folders that are gone or ignored now must not keep the tree stirring.
                    self.watches.release();
                    for folder in self.known.values_mut() {
                        folder.watched = false;
                    }
                }
                let watched = self.known.values().all(|folder| folder.watched);
                self.looked = (whole && watched).then(Instant::now);
                return Ok(found);
            }
            // An ignore file changed: what was decided below it no longer holds.
            self.forget();
        }
    }

    /// One walk, and whether it saw the whole tree; None when a remembered `.gitignore` turns out to have changed.
    fn walk_once(
        &mut self,
        repo: &gix::Repository,
        tracked: &Tracked,
        top: &Path,
        rules: Rules,
    ) -> Result<Option<(Vec<Found>, bool)>, Error> {
        self.round += 1;
        let mut excludes = None;
        let mut found = Vec::new();
        let mut pending = vec![(Vec::<u8>::new(), false)];
        let mut walked = 0;
        while let Some((dir, ignored)) = pending.pop() {
            let path = top.join(std::ffi::OsStr::from_bytes(&dir));
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_dir() {
                continue;
            }
            let watched = match self.known.get(&dir) {
                Some(old) if old.watched && old.seen.stamp.same_place(&meta) => true,
                _ => self.watches.add(&path),
            };
            let seen = Seen::new(&meta);
            let ignore_path = path.join(".gitignore");
            let old = self.known.get(&dir);
            let ignore_file = match old {
                // Without one, and with the folder unchanged, there still is none.
                Some(old) if old.ignore_file.is_none() && old.seen.holds(&seen) => None,
                _ => Seen::at(&ignore_path),
            };
            if let Some(old) = old
                && !still(old.ignore_file.as_ref(), ignore_file.as_ref())
                && !planted("ignore-rules-remembered")
            {
                return Ok(None);
            }
            if !old.is_some_and(|old| old.seen.holds(&seen)) {
                if excludes.is_none() {
                    excludes = Some(excludes_for(repo, &tracked.index, rules.global_ignores)?);
                }
                let Some(excludes) = excludes.as_mut() else {
                    continue;
                };
                let folder = Folder {
                    seen,
                    ignore_file,
                    round: self.round,
                    ..read_folder(
                        &path,
                        &dir,
                        ignored,
                        tracked,
                        excludes,
                        rules,
                        MAX_WALK - walked,
                    )
                };
                self.known.insert(dir.clone(), folder);
            }
            let Some(folder) = self.known.get_mut(&dir) else {
                continue;
            };
            folder.round = self.round;
            folder.watched = watched;
            walked += folder.entries;
            for (name, ignored) in &folder.files {
                found.push(Found {
                    path: join(&dir, name),
                    ignored: *ignored,
                });
            }
            for (name, ignored) in &folder.folders {
                pending.push((join(&dir, name), *ignored));
            }
            if walked >= MAX_WALK {
                // The folder that reached the limit was read in part.
                self.known.remove(&dir);
                return Ok(Some((found, false)));
            }
        }
        Ok(Some((found, true)))
    }
}

/// What the folder at `path` (`dir` below the top) holds that `tracked` does not, `room` entries of it at most.
fn read_folder(
    path: &Path,
    dir: &[u8],
    ignored: bool,
    tracked: &Tracked,
    excludes: &mut gix::AttributeStack<'_>,
    rules: Rules,
    room: usize,
) -> Folder {
    let mut folder = Folder {
        seen: Seen {
            stamp: FileStamp {
                dev: 0,
                ino: 0,
                size: 0,
                mtime: 0,
                mtime_nsec: 0,
                ctime: 0,
                ctime_nsec: 0,
            },
            settled: false,
        },
        ignore_file: None,
        entries: 0,
        files: Vec::new(),
        folders: Vec::new(),
        watched: false,
        round: 0,
    };
    if rules.skip_nested && !dir.is_empty() && !tracked.has_below(dir) && path.join(".git").exists()
    {
        return folder;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return folder;
    };
    for entry in entries.flatten() {
        if folder.entries == room {
            break;
        }
        folder.entries += 1;
        let name = entry.file_name();
        let name = name.as_bytes();
        if dir.is_empty() && name == b".git" {
            continue;
        }
        let relative = join(dir, name);
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let is_dir = kind.is_dir();
        // A file HEAD has and the index lost is compared with HEAD, not listed as untracked.
        if !is_dir
            && (tracked.has(&relative) || (!rules.report_ignored && tracked.is_lost(&relative)))
        {
            continue;
        }
        let excluded = ignored || is_excluded(excludes, &relative, is_dir);
        if is_dir {
            // A folder that holds a tracked file is never ignored as a whole.
            let whole = excluded && !tracked.has_below(&relative);
            if !whole || rules.walk_ignored {
                folder.folders.push((name.into(), whole));
            } else if rules.report_ignored {
                folder.files.push((name.into(), true));
            }
        } else if !excluded || rules.report_ignored {
            folder.files.push((name.into(), excluded));
        }
    }
    folder
}

/// Whether the work tree at `top` is the user's home folder or holds it: everything the user owns would count as
/// untracked there, so only its tracked files are looked at (the planted `home-walked` walks it all the same).
pub(crate) fn holds_home(top: &Path) -> bool {
    !planted("home-walked")
        && std::env::var_os("HOME")
            .and_then(|home| fs::canonicalize(home).ok())
            .is_some_and(|home| home.starts_with(top))
}

/// Whether `entry` records a regular file's size and modification time as `meta` has them.
pub(crate) fn same_stat(meta: &fs::Metadata, entry: &gix::index::Entry) -> bool {
    entry.mode != Mode::SYMLINK
        && meta.is_file()
        && u32::try_from(meta.len()).unwrap_or(u32::MAX) == entry.stat.size
        && u32::try_from(meta.mtime()).ok() == Some(entry.stat.mtime.secs)
        && u32::try_from(meta.mtime_nsec()).ok() == Some(entry.stat.mtime.nsecs)
}
