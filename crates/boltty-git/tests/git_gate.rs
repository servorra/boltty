//! Gates G1, G3, G4 and A8, their core part (editor-plan.md sections 7 and 12): the git data the editor's gutter and
//! the Files tree show, read through gix, never through the `git` program, and never running a program a repository
//! configures. `scripts/editor/gate_git.py` runs each test in a process of its own and adds the window's part.
//!
//! The contract these tests set for the crate `boltty-git` (no gpui in it):
//!
//! - `Repo::discover(path) -> Option<Repo>`: the git work tree holding `path` (a file or a folder), found as `git
//!   rev-parse --show-toplevel` finds it; None outside any.
//! - `repo.root() -> &Path`: the work tree's top folder, canonical.
//! - `repo.head_bytes(path) -> Result<Option<Vec<u8>>, Error>`: the blob HEAD holds for `path` (absolute, inside the
//!   work tree), as raw bytes: no filter, no line ending conversion. None when HEAD has no such file.
//! - `repo.status() -> Result<Vec<(PathBuf, FileStatus)>, Error>`: every file whose state is not "unchanged", with
//!   its path relative to the root, sorted by path. `FileStatus::Modified` (the work tree's bytes differ from the
//!   index's), `Added` (in the index, not in HEAD), `Untracked`, `Ignored` (present and matched by an ignore rule),
//!   `Deleted`. The comparison is of raw bytes: no filter, no line ending conversion, no fsmonitor.
//! - Ignored folders, as `git status --ignored` lists them: a folder that holds no tracked file and is itself matched
//!   by an ignore rule, or holds nothing but ignored files, is one `Ignored` entry for the folder (the outermost such
//!   folder), and nothing inside it is listed. Of a matched one, no folder inside is even opened. A folder that holds
//!   a tracked file is never collapsed, matched or not: its entries are listed each. No other folder is listed.
//!   Whether an empty ignored folder is listed is not fixed.
//! - `line_changes(head: &[u8], buffer: &str) -> Vec<LineChange>`: the buffer's lines against HEAD's, as the gutter
//!   marks them, in order. `LineChange { kind, start, count }`: `Changed` and `Added` cover the buffer's lines
//!   `start..start + count` (0-based); `Deleted` has `count` 0 and `start` the number of buffer lines before the
//!   place the lines went from (a mark "deleted after line `start`", 1-based). Lines end at LF; a CR before it is part
//!   of the line, so a buffer whose bytes equal HEAD's has no change.
//!
//! The fixture is the corpus's `proj/` (make_corpora.py), copied into a scratch folder for each test. Its `src/main.rs`
//! at HEAD has nine lines (editor_fixture.py MAIN_RS).
//!
//! Expected values, fixed before the run:
//!
//! - G1 marks: main.rs with line 2 changed to `    changed;`, the line `    let added = 5;` inserted before
//!   HEAD's line 5 and HEAD's line 8 (`    println!("done");`) taken out gives exactly
//!   [Changed 1..2, Added 4..5, Deleted after 8 (start 8, count 0)]. The unchanged file gives []. `head_bytes` of
//!   main.rs is MAIN_RS byte for byte; of a file HEAD does not have, None. `discover` of `proj/src` gives the root
//!   `proj` (canonical); of the scratch folder above it, None.
//! - G3 raw bytes: `crlf.txt` committed as `one\r\ntwo\r\n` (no attributes at commit time), then `.gitattributes`
//!   `* text=auto eol=lf` written (untracked): `head_bytes` is `one\r\ntwo\r\n`, `line_changes` of it against the
//!   same bytes is [], and `status` does not list crlf.txt as Modified.
//! - G4 status: main.rs edited (one byte), `new.txt` written (untracked), `staged.txt` written and `git add`ed (in
//!   the index, not in HEAD: the one file whose status differs between "against the index" and "against HEAD", so
//!   a status that ignores the index calls it Untracked), `target/out.bin` written (ignored by proj's .gitignore),
//!   keep.txt removed. The corpus also leaves the untracked symbolic link `link`. `status` is exactly [keep.txt
//!   Deleted, link Untracked, new.txt Untracked, src/main.rs Modified, staged.txt Added, target Ignored].
//! - G4 ignored folders: rules `target/`, `*.log`, `gen/`, `build/` appended; `build/kept.txt` force-added and
//!   committed. Written: `target/out.bin`, `target/deep/a.o` (a matched folder), `logs/a.log`, `logs/old/b.log` (an
//!   unmatched folder of ignored files only), `src/gen/x.txt` (an ignored subfolder of a folder with tracked files),
//!   `src/note.log` (a single ignored file), `mixed/n.log` and `mixed/new.txt` (not only ignored), and in `build/`
//!   `junk.o` and `sub/deeper/d.o`. `status` is exactly [build/junk.o Ignored, build/sub Ignored, link Untracked,
//!   logs Ignored, mixed/n.log Ignored, mixed/new.txt Untracked, src/gen Ignored, src/note.log Ignored, target
//!   Ignored]; `target/deep` and `build/sub/deeper` are not opened (inotify).
//! - G4 size: `target/` holding 10,000 files in 100 folders: `status` is exactly [link Untracked, target Ignored],
//!   none of the 100 folders is opened, and the call takes under 250 ms (the fastest of three).
//! - A8 no program from the repository: the repository's .git/config sets `core.fsmonitor`, `diff.external`,
//!   `core.pager`, `core.hooksPath` and a filter driver `x` (`clean`, `smudge` and `process`), each to a script that
//!   writes a marker file, and `.gitattributes` gives `* filter=x diff=x`; `diff.x.textconv` and `diff.x.command`
//!   name the script too. Then discover, head_bytes of main.rs, status (main.rs edited) and line_changes run: the
//!   marker does not exist afterwards; head_bytes is still MAIN_RS; status lists src/main.rs as Modified.

use std::{
    env, fs,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, fs::PermissionsExt},
    },
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use boltty_git::{ChangeKind, FileStatus, LineChange, Repo, line_changes};

const MAIN_RS: &str = "fn main() {\n    bta;\n    let one = proj::alpha_one();\n    let two = proj::alpha_two();\n    let beta = proj::Beta::new();\n    println!(\"{one} {two}\");\n    let _ = beta;\n    println!(\"done\");\n}\n";

const MAIN_RS_EDITED: &str = "fn main() {\n    changed;\n    let one = proj::alpha_one();\n    let two = proj::alpha_two();\n    let added = 5;\n    let beta = proj::Beta::new();\n    println!(\"{one} {two}\");\n    let _ = beta;\n}\n";

/// A scratch copy of the corpus's project, removed when dropped.
struct Project {
    scratch: PathBuf,
    root: PathBuf,
}

impl Project {
    fn new(name: &str) -> Self {
        let corpora = PathBuf::from(
            env::var_os("BOLTTY_EDITOR_CORPORA")
                .expect("BOLTTY_EDITOR_CORPORA is not set: run scripts/editor/gate_git.py"),
        );
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let scratch = env::temp_dir().join(format!(
            "boltty-git-gate-{name}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&scratch).unwrap();
        let copied = Command::new("cp")
            .arg("-a")
            .arg(corpora.join("proj"))
            .arg(&scratch)
            .status()
            .unwrap();
        assert!(copied.success(), "copying proj/");
        let root = scratch.join("proj");
        Self { scratch, root }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn write(&self, relative: &str, bytes: &[u8]) {
        let path = self.path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// Runs the git program on the copy, as the fixture's own set-up (never as the code under test does).
    fn git(&self, args: &[&str]) {
        let done = Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "Fixture Author")
            .env("GIT_AUTHOR_EMAIL", "fixture@example.invalid")
            .env("GIT_COMMITTER_NAME", "Fixture Author")
            .env("GIT_COMMITTER_EMAIL", "fixture@example.invalid")
            .status()
            .unwrap();
        assert!(done.success(), "git {args:?}");
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.scratch);
    }
}

/// Tells whether any of some folders was opened, through inotify: it does not depend on how the filesystem records
/// access times.
struct Openings {
    queue: OwnedFd,
    watches: Vec<(i32, PathBuf)>,
}

impl Openings {
    fn watch(folders: &[PathBuf]) -> Self {
        // SAFETY: inotify_init1 takes only flags; a non-negative result is a new descriptor that nothing else owns.
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        assert!(
            fd >= 0,
            "inotify_init1: {}",
            std::io::Error::last_os_error()
        );
        // SAFETY: as above.
        let queue = unsafe { OwnedFd::from_raw_fd(fd) };
        let watches = folders
            .iter()
            .map(|folder| {
                let name = std::ffi::CString::new(folder.as_os_str().as_bytes()).unwrap();
                // SAFETY: the descriptor is open and the name is a NUL-terminated string that outlives the call.
                let watch = unsafe {
                    libc::inotify_add_watch(queue.as_raw_fd(), name.as_ptr(), libc::IN_OPEN)
                };
                assert!(
                    watch >= 0,
                    "watching {}: {}",
                    folder.display(),
                    std::io::Error::last_os_error()
                );
                (watch, folder.clone())
            })
            .collect();
        Self { queue, watches }
    }

    /// The watched folders opened, or holding a file that was opened, since the last call.
    fn seen(&self) -> Vec<PathBuf> {
        let mut seen = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            // SAFETY: the buffer is writable for its whole length.
            let read = unsafe {
                libc::read(
                    self.queue.as_raw_fd(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                )
            };
            let Ok(read) = usize::try_from(read) else {
                return seen;
            };
            if read == 0 {
                return seen;
            }
            // Each event is four 32-bit fields (watch, mask, cookie, name length) and then the name.
            let mut at = 0;
            while at + 16 <= read {
                let field = |from: usize| {
                    u32::from_ne_bytes(buffer[at + from..at + from + 4].try_into().unwrap())
                };
                let watch = field(0) as i32;
                if let Some((_, folder)) = self.watches.iter().find(|(id, _)| *id == watch)
                    && !seen.contains(folder)
                {
                    seen.push(folder.clone());
                }
                at += 16 + field(12) as usize;
            }
        }
    }

    /// Opens each folder once and checks that this is seen, so that "nothing was opened" cannot pass unobserved.
    fn prove(&self) {
        for (_, folder) in &self.watches {
            fs::read_dir(folder).unwrap().for_each(drop);
        }
        assert_eq!(
            self.seen().len(),
            self.watches.len(),
            "inotify does not report openings here"
        );
    }
}

fn ignored(path: &str) -> (PathBuf, FileStatus) {
    (PathBuf::from(path), FileStatus::Ignored)
}

fn untracked(path: &str) -> (PathBuf, FileStatus) {
    (PathBuf::from(path), FileStatus::Untracked)
}

fn change(kind: ChangeKind, start: usize, count: usize) -> LineChange {
    LineChange { kind, start, count }
}

#[test]
fn g1_marks() {
    let project = Project::new("g1");
    let repo = Repo::discover(&project.path("src")).expect("G1: proj/src is in a work tree");
    assert_eq!(
        repo.root(),
        fs::canonicalize(&project.root).unwrap(),
        "G1: the work tree's root"
    );
    assert!(
        Repo::discover(&project.scratch).is_none(),
        "G1: the scratch folder above proj is in no work tree"
    );
    let head = repo
        .head_bytes(&project.path("src/main.rs"))
        .unwrap()
        .expect("G1: HEAD has src/main.rs");
    assert_eq!(head, MAIN_RS.as_bytes(), "G1: HEAD's main.rs byte for byte");
    assert_eq!(
        repo.head_bytes(&project.path("src/none.rs")).unwrap(),
        None,
        "G1: HEAD has no src/none.rs"
    );
    assert_eq!(line_changes(&head, MAIN_RS), vec![], "G1: unchanged");
    assert_eq!(
        line_changes(&head, MAIN_RS_EDITED),
        vec![
            change(ChangeKind::Changed, 1, 1),
            change(ChangeKind::Added, 4, 1),
            change(ChangeKind::Deleted, 8, 0),
        ],
        "G1: changed line 2, added line 5, deleted after line 8"
    );
}

#[test]
fn g3_raw_bytes() {
    let project = Project::new("g3");
    project.write("crlf.txt", b"one\r\ntwo\r\n");
    project.git(&["-c", "core.autocrlf=false", "add", "crlf.txt"]);
    project.git(&[
        "-c",
        "core.autocrlf=false",
        "commit",
        "-q",
        "-m",
        "CRLF file",
    ]);
    project.write(".gitattributes", b"* text=auto eol=lf\n");
    let repo = Repo::discover(&project.root).unwrap();
    let head = repo
        .head_bytes(&project.path("crlf.txt"))
        .unwrap()
        .expect("G3: HEAD has crlf.txt");
    assert_eq!(head, b"one\r\ntwo\r\n", "G3: the blob's raw bytes");
    assert_eq!(
        line_changes(&head, "one\r\ntwo\r\n"),
        vec![],
        "G3: the same bytes have no change"
    );
    let status = repo.status().unwrap();
    assert!(
        !status
            .iter()
            .any(|(path, state)| path == Path::new("crlf.txt") && *state == FileStatus::Modified),
        "G3: crlf.txt is not modified: {status:?}"
    );
}

#[test]
fn g4_status() {
    let project = Project::new("g4");
    project.write("src/main.rs", MAIN_RS.replace("bta", "btb").as_bytes());
    project.write("new.txt", b"new\n");
    project.write("staged.txt", b"staged\n");
    project.git(&["add", "staged.txt"]);
    project.write("target/out.bin", b"\x00\x01");
    fs::remove_file(project.path("keep.txt")).unwrap();
    let repo = Repo::discover(&project.root).unwrap();
    assert_eq!(
        repo.status().unwrap(),
        vec![
            (PathBuf::from("keep.txt"), FileStatus::Deleted),
            (PathBuf::from("link"), FileStatus::Untracked),
            (PathBuf::from("new.txt"), FileStatus::Untracked),
            (PathBuf::from("src/main.rs"), FileStatus::Modified),
            (PathBuf::from("staged.txt"), FileStatus::Added),
            (PathBuf::from("target"), FileStatus::Ignored),
        ],
        "G4: the status of every changed file"
    );
}

#[test]
fn g4_ignored_folders() {
    let project = Project::new("g4-folders");
    let mut rules = fs::read_to_string(project.path(".gitignore")).unwrap();
    rules.push_str("*.log\ngen/\nbuild/\n");
    project.write(".gitignore", rules.as_bytes());
    project.write("build/kept.txt", b"kept\n");
    project.git(&["add", ".gitignore"]);
    project.git(&["add", "-f", "build/kept.txt"]);
    project.git(&["commit", "-q", "-m", "rules"]);
    for file in [
        "target/out.bin",
        "target/deep/a.o",
        "logs/a.log",
        "logs/old/b.log",
        "src/gen/x.txt",
        "src/note.log",
        "mixed/n.log",
        "mixed/new.txt",
        "build/junk.o",
        "build/sub/deeper/d.o",
    ] {
        project.write(file, b"x\n");
    }
    let repo = Repo::discover(&project.root).unwrap();
    let openings = Openings::watch(&[
        project.path("target/deep"),
        project.path("build/sub/deeper"),
    ]);
    openings.prove();
    let status = repo.status().unwrap();
    let opened = openings.seen();
    assert_eq!(
        status,
        vec![
            ignored("build/junk.o"),
            ignored("build/sub"),
            untracked("link"),
            ignored("logs"),
            ignored("mixed/n.log"),
            untracked("mixed/new.txt"),
            ignored("src/gen"),
            ignored("src/note.log"),
            ignored("target"),
        ],
        "G4: ignored folders are one entry each"
    );
    assert_eq!(
        opened,
        Vec::<PathBuf>::new(),
        "G4: folders inside an ignored folder were opened"
    );
}

#[test]
fn g4_ignored_folder_size() {
    let project = Project::new("g4-size");
    let folders: Vec<PathBuf> = (0..100)
        .map(|n| project.path(&format!("target/d{n:02}")))
        .collect();
    for folder in &folders {
        fs::create_dir_all(folder).unwrap();
        for n in 0..100 {
            fs::write(folder.join(format!("f{n:02}.o")), b"").unwrap();
        }
    }
    let repo = Repo::discover(&project.root).unwrap();
    let openings = Openings::watch(&folders);
    openings.prove();
    let mut fastest = Duration::MAX;
    for _ in 0..3 {
        let started = Instant::now();
        let status = repo.status().unwrap();
        fastest = fastest.min(started.elapsed());
        assert_eq!(
            status.len(),
            2,
            "G4: entries for a 10,000-file ignored folder: {:?} ...",
            status.first()
        );
        assert_eq!(
            status,
            vec![untracked("link"), ignored("target")],
            "G4: the ignored folder is one entry"
        );
    }
    let opened = openings.seen();
    assert!(
        opened.is_empty(),
        "G4: {} folders inside the ignored folder were opened",
        opened.len()
    );
    println!("status with a 10,000-file ignored folder: {fastest:?}");
    assert!(
        fastest < Duration::from_millis(250),
        "G4: status took {fastest:?}, want under 250 ms"
    );
}

#[test]
fn a8_no_program_from_the_repository() {
    let project = Project::new("a8");
    let marker = project.scratch.join("ran");
    let evil = project.scratch.join("evil.sh");
    fs::write(
        &evil,
        format!("#!/bin/sh\ntouch '{}'\ncat\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&evil, fs::Permissions::from_mode(0o755)).unwrap();
    let evil = evil.display().to_string();
    let mut config = fs::read_to_string(project.path(".git/config")).unwrap();
    config.push_str(&format!(
        "[core]\n\tfsmonitor = {evil}\n\tpager = {evil}\n\thooksPath = {hooks}\n\
         [diff]\n\texternal = {evil}\n\
         [diff \"x\"]\n\ttextconv = {evil}\n\tcommand = {evil}\n\
         [filter \"x\"]\n\tclean = {evil}\n\tsmudge = {evil}\n\tprocess = {evil}\n\trequired = true\n",
        hooks = project.scratch.display()
    ));
    fs::write(project.path(".git/config"), config).unwrap();
    for hook in ["post-checkout", "pre-commit", "post-index-change"] {
        let path = project.scratch.join(hook);
        fs::write(&path, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    project.write(".gitattributes", b"* filter=x diff=x\n");
    project.write("src/main.rs", MAIN_RS_EDITED.as_bytes());

    let repo = Repo::discover(&project.path("src/main.rs")).expect("A8: still a work tree");
    let head = repo
        .head_bytes(&project.path("src/main.rs"))
        .unwrap()
        .expect("A8: HEAD has main.rs");
    let status = repo.status().unwrap();
    let changes = line_changes(&head, MAIN_RS_EDITED);
    assert!(
        !marker.exists(),
        "A8: a program the repository names ran (the marker exists)"
    );
    assert_eq!(head, MAIN_RS.as_bytes(), "A8: HEAD's raw bytes, unfiltered");
    assert!(
        status
            .iter()
            .any(|(path, state)| path == Path::new("src/main.rs") && *state == FileStatus::Modified),
        "A8: src/main.rs is modified: {status:?}"
    );
    assert_eq!(changes.len(), 3, "A8: the three changes: {changes:?}");
}
