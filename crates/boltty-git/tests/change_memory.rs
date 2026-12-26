//! A read that remembers earlier ones finds what a fresh one finds: every row of `data/change-memory.rows`, for the
//! change counts and for the Files tree's states.

use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    thread,
    time::Duration,
};

use boltty_git::{
    Repo, StatusMemory,
    changes::{Cache, Changes, Status, read, read_with_cache},
};

/// Longer than a change must be old for the reader to trust what it remembers of it.
const SETTLED: Duration = Duration::from_millis(1100);
/// Rows run in this many repositories side by side, each with one memory over all of its rows.
const LANES: usize = 8;

#[derive(Default)]
struct Row {
    name: String,
    before: Vec<String>,
    steps: Vec<String>,
    was: Option<String>,
    files: Vec<String>,
    worktree_was: Option<String>,
    worktree: Option<String>,
    /// No event tells of the change: only the look at every file, once a minute, finds it.
    late: bool,
}

fn rows() -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    for line in include_str!("data/change-memory.rows").lines() {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word == "==" {
            rows.push(Row {
                name: rest.to_owned(),
                ..Row::default()
            });
            continue;
        }
        let Some(row) = rows.last_mut() else { continue };
        match word {
            "before" => row.before.push(rest.to_owned()),
            "step" => row.steps.push(rest.to_owned()),
            "was" => row.was = Some(rest.to_owned()),
            "file" => row.files.push(rest.to_owned()),
            "wt" => row.worktree = Some(rest.to_owned()),
            "wt-was" => row.worktree_was = Some(rest.to_owned()),
            "late" => row.late = true,
            "" | "#" | "##" | "here" => {}
            other => panic!("unknown word {other:?} in the rows"),
        }
    }
    rows
}

fn bash(folder: &Path, commands: &[String]) {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/change-memory.sh");
    for command in commands {
        let done = Command::new("bash")
            .args(["-euc", &format!(". {script}\n{command}")])
            .current_dir(folder)
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
    }
}

fn shown(changes: &Changes) -> Vec<String> {
    changes
        .files
        .iter()
        .map(|file| {
            let status = match file.status {
                Status::Modified => 'M',
                Status::Added => 'A',
                Status::Deleted => 'D',
                Status::Untracked => 'U',
            };
            let path = String::from_utf8_lossy(&file.path);
            if file.binary {
                format!("{status} {path} binary")
            } else {
                format!("{status} {path} {} {}", file.added, file.removed)
            }
        })
        .collect()
}

fn run(lane: usize, base: &Path, rows: &[Row]) -> String {
    let repo = base.join(format!("lane{lane}"));
    let beside = PathBuf::from(format!("{}-wt", repo.display()));
    fs::create_dir_all(&repo).unwrap();
    bash(&repo, &["make".to_owned()]);
    let mut wrong = String::new();
    let (mut cache, mut beside_cache) = (Cache::default(), Cache::default());
    let mut states = StatusMemory::default();
    for row in rows {
        bash(&repo, &["reset".to_owned()]);
        bash(&repo, &row.before);
        thread::sleep(SETTLED);
        // Three reads: the first watches the folders, the second may be the last to look, the third may not look at all.
        let _ = read_with_cache(&repo, &mut cache).unwrap();
        let looked = read_with_cache(&repo, &mut cache).unwrap().unwrap();
        let first = read_with_cache(&repo, &mut cache).unwrap().unwrap();
        if cfg!(target_os = "linux") && !Arc::ptr_eq(&looked, &first) {
            let _ = writeln!(wrong, "{}: a quiet tree was read again", row.name);
        }
        let (files, added, removed) = first.totals();
        let was = row.was.as_deref().unwrap_or("4 31 1");
        if format!("{files} {added} {removed}") != was {
            let _ = writeln!(
                wrong,
                "{}: first {files} {added} {removed}, not {was}",
                row.name
            );
        }
        let _ = read_with_cache(&beside, &mut beside_cache).unwrap();
        let _ = Repo::discover(&repo)
            .unwrap()
            .status_with(&mut states)
            .unwrap();
        bash(&repo, &row.steps);
        if row.late {
            let fresh = read(&repo).unwrap().unwrap();
            if shown(&fresh) != row.files {
                let _ = writeln!(
                    wrong,
                    "{}: {:?}, not {:?}",
                    row.name,
                    shown(&fresh),
                    row.files
                );
            }
            continue;
        }
        let second = read_with_cache(&repo, &mut cache).unwrap().unwrap();
        if shown(&second) != row.files {
            let _ = writeln!(
                wrong,
                "{}: {:?}, not {:?}",
                row.name,
                shown(&second),
                row.files
            );
        }
        if second != read(&repo).unwrap().unwrap() {
            let _ = writeln!(wrong, "{}: a fresh read finds something else", row.name);
        }
        let there = read_with_cache(&beside, &mut beside_cache)
            .unwrap()
            .unwrap();
        if there != read(&beside).unwrap().unwrap() {
            let _ = writeln!(
                wrong,
                "{}: a fresh read of the worktree finds something else",
                row.name
            );
        }
        if let Some(expected) = &row.worktree {
            let (_, added, removed) = there.totals();
            if format!("{added} {removed}") != *expected {
                let _ = writeln!(
                    wrong,
                    "{}: worktree {added} {removed}, not {expected}",
                    row.name
                );
            }
        }
        let tree = Repo::discover(&repo).unwrap();
        if row.name.starts_with("C1 ") && tree.status_unchanged(&mut states) {
            let _ = writeln!(
                wrong,
                "{}: the Files states hold a changed tree for quiet",
                row.name
            );
        }
        let remembered = tree.status_with(&mut states).unwrap();
        if remembered != tree.status().unwrap() {
            let _ = writeln!(
                wrong,
                "{}: the Files states differ from a fresh read",
                row.name
            );
        }
    }
    wrong
}

#[test]
fn a_remembered_read_finds_what_a_fresh_one_finds() {
    let base = std::env::temp_dir().join(format!("boltty-change-memory-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let rows = rows();
    assert_eq!(rows.len(), 72);
    let share = rows.len().div_ceil(LANES);
    let base = &base;
    let wrong: String = thread::scope(|scope| {
        let lanes: Vec<_> = rows
            .chunks(share)
            .enumerate()
            .map(|(lane, rows)| scope.spawn(move || run(lane, base, rows)))
            .collect();
        lanes.into_iter().map(|lane| lane.join().unwrap()).collect()
    });
    let _ = fs::remove_dir_all(base);
    assert!(wrong.is_empty(), "\n{wrong}");
}

/// Writes that follow each other within one clock tick, the size kept: each is found.
#[test]
fn quick_writes_of_one_size_are_all_found() {
    let base = std::env::temp_dir().join(format!("boltty-change-ticks-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    bash(
        &base,
        &["git init -q; lines 1 a >a.txt; git add -A; git commit -q -m a".to_owned()],
    );
    let mut cache = Cache::default();
    for turn in 0..200 {
        // Eight bytes each time: two lines of three, or one of seven.
        let (text, added) = if turn % 2 == 0 {
            ("bcd\nbcd\n", 2)
        } else {
            ("bcdebcd\n", 1)
        };
        fs::write(base.join("a.txt"), text).unwrap();
        let found = read_with_cache(&base, &mut cache).unwrap().unwrap();
        assert_eq!(found.totals(), (1, added, 1), "turn {turn}");
    }
    let _ = fs::remove_dir_all(&base);
}
