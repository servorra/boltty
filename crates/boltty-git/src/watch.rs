//! Whether anything happened in a work tree's folders since they were last read, as Linux's inotify tells it. A tree
//! that stayed quiet needs no reading at all, however large it is.
//!
//! One inotify instance serves every tree of the process (a user has few). Where watching is not possible (another
//! system, a file system whose changes may come from another machine, too many folders) a tree is simply never quiet, and
//! is read as if there were no watches.

#[cfg(target_os = "linux")]
pub(crate) use linux::Watches;

#[cfg(not(target_os = "linux"))]
pub(crate) use none::Watches;

#[cfg(target_os = "linux")]
mod linux {
    use std::{
        collections::{HashMap, HashSet},
        ffi::CString,
        fs,
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::ffi::OsStrExt,
        },
        path::Path,
        sync::{
            LazyLock, Mutex, MutexGuard, PoisonError,
            atomic::{AtomicU64, Ordering},
        },
    };

    use crate::faults::planted;

    /// The most folders the process watches. Each keeps about 1 KiB in the kernel, from a number all of the user's
    /// programs share, of which at most a quarter is taken.
    const MAX_WATCHES: usize = 65_536;
    /// Everything that can change a folder's entries or a file in it. Writes through a mapping show when the file is
    /// closed.
    const EVENTS: u32 = libc::IN_CREATE
        | libc::IN_DELETE
        | libc::IN_MODIFY
        | libc::IN_ATTRIB
        | libc::IN_CLOSE_WRITE
        | libc::IN_MOVED_FROM
        | libc::IN_MOVED_TO
        | libc::IN_DELETE_SELF
        | libc::IN_MOVE_SELF
        | libc::IN_ONLYDIR
        | libc::IN_DONT_FOLLOW;
    /// `struct inotify_event` without its name: descriptor, mask, cookie and the name's length, 4 bytes each.
    const EVENT_HEAD: usize = 16;

    struct Shared {
        /// None when the system gave no instance.
        inotify: Option<OwnedFd>,
        limit: usize,
        /// The trees that watch each descriptor's folder.
        trees: HashMap<i32, Vec<u64>>,
        /// Trees in which something happened since they last asked.
        stirred: HashSet<u64>,
        /// Trees that lost a watch: its folder is gone, and one made anew in its place is not watched.
        lost: HashSet<u64>,
    }

    static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(|| {
        // SAFETY: inotify_init1 takes flags only and gives a new descriptor or -1.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        // SAFETY: a descriptor that is not negative was just opened and belongs to nobody else.
        let inotify = (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) });
        let allowed = fs::read_to_string("/proc/sys/fs/inotify/max_user_watches")
            .ok()
            .and_then(|text| text.trim().parse::<usize>().ok())
            .unwrap_or(0);
        Mutex::new(Shared {
            inotify,
            limit: MAX_WATCHES.min(allowed / 4),
            trees: HashMap::new(),
            stirred: HashSet::new(),
            lost: HashSet::new(),
        })
    });

    fn shared() -> MutexGuard<'static, Shared> {
        SHARED.lock().unwrap_or_else(PoisonError::into_inner)
    }

    impl Shared {
        /// Takes in every event that waits, marking the trees they belong to.
        fn drain(&mut self) {
            let Some(inotify) = &self.inotify else { return };
            let mut buffer = [0u8; 64 * 1024];
            loop {
                // SAFETY: the pointer and length are those of `buffer`, which outlives the call.
                let read = unsafe {
                    libc::read(
                        inotify.as_raw_fd(),
                        buffer.as_mut_ptr().cast(),
                        buffer.len(),
                    )
                };
                let Ok(read) = usize::try_from(read) else {
                    return;
                };
                if read == 0 {
                    return;
                }
                let mut rest = &buffer[..read];
                while rest.len() >= EVENT_HEAD {
                    let word = |at: usize| {
                        u32::from_ne_bytes([rest[at], rest[at + 1], rest[at + 2], rest[at + 3]])
                    };
                    let (descriptor, mask, name) = (word(0).cast_signed(), word(4), word(12));
                    if mask & libc::IN_Q_OVERFLOW != 0 {
                        // Events were lost: anything may have happened anywhere.
                        self.stirred.extend(self.trees.values().flatten());
                    } else if let Some(trees) = self.trees.get(&descriptor) {
                        self.stirred.extend(trees);
                        if mask & libc::IN_IGNORED != 0 {
                            self.lost.extend(trees);
                            self.trees.remove(&descriptor);
                        }
                    }
                    let whole = EVENT_HEAD + name as usize;
                    rest = rest.get(whole..).unwrap_or_default();
                }
            }
        }
    }

    /// Whether every change below `path` is made through this system: a network or user-space file system may change
    /// without an event.
    fn local(path: &CString) -> bool {
        // SAFETY: an all-zero statfs is a valid value of that plain struct.
        let mut stat: libc::statfs = unsafe { std::mem::zeroed() };
        // SAFETY: the path ends in NUL and `stat` is writable for the length of the call.
        if unsafe { libc::statfs(path.as_ptr(), &raw mut stat) } != 0 {
            return false;
        }
        const LOCAL: [i64; 7] = [
            0xEF53,      // ext2, ext3, ext4
            0x9123_683E, // btrfs
            0x5846_5342, // xfs
            0x0102_1994, // tmpfs
            0xF2F5_2010, // f2fs
            0x2FC1_2FC1, // zfs
            0xCA45_1A4E, // bcachefs
        ];
        #[allow(clippy::unnecessary_cast, clippy::useless_conversion)]
        let kind = i64::from(stat.f_type) & 0xFFFF_FFFF;
        LOCAL.contains(&kind)
    }

    /// The watches of one tree.
    #[derive(Debug)]
    pub(crate) struct Watches {
        tree: u64,
        descriptors: HashSet<i32>,
        /// A folder could not be watched, so the tree is never quiet.
        failed: bool,
        /// A folder was added since the last [`Watches::quiet`]: what happened before it was watched is not known.
        grew: bool,
    }

    impl Default for Watches {
        fn default() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            Self {
                tree: NEXT.fetch_add(1, Ordering::Relaxed),
                descriptors: HashSet::new(),
                failed: planted("watch-never"),
                grew: true,
            }
        }
    }

    impl Watches {
        /// Watches the folder at `path`, before it is read. True when it is watched.
        pub(crate) fn add(&mut self, path: &Path) -> bool {
            if self.failed {
                return false;
            }
            self.grew = true;
            let mut shared = shared();
            let added = (|| {
                let inotify = shared.inotify.as_ref()?;
                if shared.trees.len() >= shared.limit {
                    return None;
                }
                let path = CString::new(path.as_os_str().as_bytes()).ok()?;
                // One look per tree: a mount below its top folder is caught by the read that ignores the watches.
                if self.descriptors.is_empty() && !local(&path) {
                    return None;
                }
                // SAFETY: the descriptor is open and the path ends in NUL.
                let descriptor =
                    unsafe { libc::inotify_add_watch(inotify.as_raw_fd(), path.as_ptr(), EVENTS) };
                (descriptor >= 0).then_some(descriptor)
            })();
            let Some(descriptor) = added else {
                drop(shared);
                self.release();
                self.failed = true;
                return false;
            };
            let trees = shared.trees.entry(descriptor).or_default();
            if !trees.contains(&self.tree) {
                trees.push(self.tree);
            }
            self.descriptors.insert(descriptor);
            true
        }

        /// Whether nothing happened in the watched folders since the last call, and all of them were watched then.
        pub(crate) fn quiet(&mut self) -> bool {
            let grew = std::mem::replace(&mut self.grew, false);
            if self.failed || self.descriptors.is_empty() {
                return false;
            }
            let mut shared = shared();
            shared.drain();
            let stirred = shared.stirred.remove(&self.tree);
            (!stirred || planted("watch-blind")) && !grew
        }

        /// Whether a watched folder went away since the last call: every folder must be added again.
        pub(crate) fn lost_one(&mut self) -> bool {
            shared().lost.remove(&self.tree)
        }

        /// Lets every folder go.
        pub(crate) fn release(&mut self) {
            if self.descriptors.is_empty() {
                return;
            }
            let mut shared = shared();
            for descriptor in self.descriptors.drain() {
                let Some(trees) = shared.trees.get_mut(&descriptor) else {
                    continue;
                };
                trees.retain(|tree| *tree != self.tree);
                if trees.is_empty() {
                    shared.trees.remove(&descriptor);
                    if let Some(inotify) = &shared.inotify {
                        // SAFETY: the instance is open; a descriptor it no longer has is refused with an error.
                        unsafe { libc::inotify_rm_watch(inotify.as_raw_fd(), descriptor) };
                    }
                }
            }
            shared.stirred.remove(&self.tree);
            shared.lost.remove(&self.tree);
            self.grew = true;
        }
    }

    impl Drop for Watches {
        fn drop(&mut self) {
            self.release();
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod none {
    use std::path::Path;

    /// No watches: a tree is never quiet.
    #[derive(Debug, Default)]
    pub(crate) struct Watches;

    impl Watches {
        pub(crate) fn add(&mut self, _path: &Path) -> bool {
            false
        }

        pub(crate) fn quiet(&mut self) -> bool {
            false
        }

        pub(crate) fn lost_one(&mut self) -> bool {
            false
        }

        pub(crate) fn release(&mut self) {}
    }
}
