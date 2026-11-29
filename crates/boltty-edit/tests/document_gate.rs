//! Gates D2 to D5 for the Document on ropey (the editor plan, section 12): speed, memory, edit points and the disk
//! conflict check. They use only the Document's public calls that exist before and after the change of storage, so
//! the same file measures both.
//!
//! The corpora come from `scripts/editor/make_corpora.py`; `scripts/editor/gate_document.py` makes them, sets
//! `BOLTTY_EDITOR_CORPORA` and runs each test in a process of its own (`--exact`), so one test's memory does not count
//! in another's. Expected values, fixed before the run:
//!
//! - D2 speed, on `lines.rs` (1,500,000 lines): open under 500 ms; 1,000 one-character inserts typed at the start of
//!   line 750,001, each under 1 ms; 1,000 undos, each under 1 ms; then, with `text()` read once untimed, the start
//!   offsets of lines 1,200,000 to 1,200,060 and the 60 lines between them read in under 1 ms in all.
//! - D3 memory, on `big.json` (100,000,000 bytes): the process's resident memory with the document open is at most
//!   1.5 x the file plus 40,000,000 bytes (190,000,000).
//! - D4 points: in `crlf.txt`, "X" inserted at line 2 column 1 (offset 5) is one edit whose start point is (1, 0), and
//!   the saved bytes are exactly `one\r\nXtwo\r\nthree\r\n`. In `a\rb\nc\n`, a lone CR does not end a row: offset 2
//!   (the `b`) is the point (0, 2), line 2 starts at offset 4, line 3 (the empty last line) at 6, and line 4 does not
//!   exist.
//! - D5 conflict without a copy: another writer replaces the first byte of an open file in place (same length) and
//!   sets its modification time back to the time it had: `save` after an edit gives `Error::Conflict`, and the file
//!   keeps the other writer's bytes.

use std::{
    env, fs,
    io::{Seek, SeekFrom, Write},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use boltty_edit::{Document, Error};

fn corpora() -> PathBuf {
    PathBuf::from(
        env::var_os("BOLTTY_EDITOR_CORPORA")
            .expect("BOLTTY_EDITOR_CORPORA is not set: run scripts/editor/gate_document.py"),
    )
}

/// A private scratch folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!(
            "boltty-doc-gate-{name}-{}-{stamp}",
            std::process::id()
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn longest(times: &[Duration]) -> Duration {
    times.iter().copied().max().unwrap_or_default()
}

#[test]
fn d2_speed() {
    let path = corpora().join("lines.rs");
    let started = Instant::now();
    let mut doc = Document::open(&path).unwrap();
    let open = started.elapsed();

    let mid = doc.offset(750_001, 1).unwrap();
    let mut keys = Vec::with_capacity(1000);
    for i in 0..1000 {
        let at = mid + i;
        let started = Instant::now();
        doc.edit(at..at, "x").unwrap();
        keys.push(started.elapsed());
        doc.take_edits();
    }
    let mut undos = Vec::with_capacity(1000);
    for _ in 0..1000 {
        let started = Instant::now();
        assert!(doc.undo().unwrap());
        undos.push(started.elapsed());
        doc.take_edits();
    }

    let _ = doc.text(); // made once, outside the timing: reading lines does not rebuild the text
    let started = Instant::now();
    let mut starts = Vec::with_capacity(61);
    for line in 1_200_000..=1_200_060 {
        starts.push(doc.offset(line, 1).unwrap());
    }
    let text = doc.text();
    let read: usize = starts
        .windows(2)
        .map(|pair| text[pair[0]..pair[1]].len())
        .sum();
    let jump = started.elapsed();

    let (key, undo) = (longest(&keys), longest(&undos));
    println!(
        "D2 open {:.1} ms, slowest key {:.3} ms, slowest undo {:.3} ms, jump and 60 lines {:.3} ms ({read} bytes)",
        open.as_secs_f64() * 1e3,
        key.as_secs_f64() * 1e3,
        undo.as_secs_f64() * 1e3,
        jump.as_secs_f64() * 1e3,
    );
    let limit = Duration::from_millis(1);
    assert!(
        open < Duration::from_millis(500)
            && key < limit
            && undo < limit
            && jump < limit
            && read > 0,
        "D2: expected open under 500 ms and every key, undo and the jump under 1 ms; observed open {open:?}, key \
         {key:?}, undo {undo:?}, jump {jump:?}"
    );
}

fn resident_bytes() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let kb: u64 = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse().ok())
        .expect("VmRSS in /proc/self/status");
    kb * 1024
}

#[test]
fn d3_memory() {
    let path = corpora().join("big.json");
    let size = fs::metadata(&path).unwrap().len();
    assert_eq!(
        size, 100_000_000,
        "big.json is the corpus's 100,000,000 bytes"
    );
    let doc = Document::open(&path).unwrap();
    let resident = resident_bytes();
    let limit = size * 3 / 2 + 40_000_000;
    println!("D3 resident {resident} bytes with big.json open, limit {limit}");
    assert!(
        resident <= limit,
        "D3: expected at most {limit} bytes resident, observed {resident}"
    );
    drop(doc);
}

#[test]
fn d4_points() {
    let scratch = Scratch::new("d4");
    let path = scratch.file("crlf.txt", &fs::read(corpora().join("crlf.txt")).unwrap());
    let mut doc = Document::open(&path).unwrap();
    let at = doc.offset(2, 1).unwrap();
    assert_eq!(
        at, 5,
        "D4: line 2 column 1 of one\\r\\ntwo\\r\\nthree\\r\\n is byte 5"
    );
    doc.take_edits();
    doc.edit(at..at, "X").unwrap();
    let edits = doc.take_edits();
    assert_eq!(edits.len(), 1, "D4: one edit");
    assert_eq!(edits[0].start_point, (1, 0), "D4: the insert's start point");
    doc.save().unwrap();
    assert_eq!(
        fs::read(&path).unwrap(),
        b"one\r\nXtwo\r\nthree\r\n",
        "D4: saved bytes"
    );

    let path = scratch.file("lone-cr.txt", b"a\rb\nc\n");
    let mut doc = Document::open(&path).unwrap();
    doc.take_edits();
    doc.edit(2..2, "Y").unwrap();
    let edits = doc.take_edits();
    assert_eq!(
        edits[0].start_point,
        (0, 2),
        "D4: a lone CR does not end a row"
    );
    assert!(doc.undo().unwrap());
    assert_eq!(
        doc.offset(2, 1).unwrap(),
        4,
        "D4: line 2 starts after the LF"
    );
    assert_eq!(
        doc.offset(3, 1).unwrap(),
        6,
        "D4: line 3 is the empty last line"
    );
    assert!(doc.offset(4, 1).is_err(), "D4: there is no line 4");
}

#[test]
fn d5_conflict_without_copy() {
    let scratch = Scratch::new("d5");
    let path = scratch.file("same-length.txt", b"one\ntwo\n");
    let before = fs::metadata(&path).unwrap().modified().unwrap();
    let mut doc = Document::open(&path).unwrap();
    other_writer(&path, before);
    assert_eq!(
        fs::metadata(&path).unwrap().modified().unwrap(),
        before,
        "D5: the other writer's change keeps the modification time"
    );
    doc.edit(4..7, "TWO").unwrap();
    let saved = doc.save();
    assert!(
        matches!(saved, Err(Error::Conflict)),
        "D5: expected Err(Conflict) from save, observed {saved:?}"
    );
    assert_eq!(
        fs::read(&path).unwrap(),
        b"One\ntwo\n",
        "D5: the other writer's bytes stay"
    );
}

/// Replaces the first byte in place, as another program writing the file would, and puts the time back.
fn other_writer(path: &Path, modified: SystemTime) {
    let mut file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.seek(SeekFrom::Start(0)).unwrap();
    file.write_all(b"O").unwrap();
    file.set_modified(modified).unwrap();
    file.sync_all().unwrap();
}
