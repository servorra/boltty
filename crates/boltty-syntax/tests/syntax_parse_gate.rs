//! Gates S3 to S6 and S8 (the editor plan, sections 4 and 12): parsing off the window thread, the size limits,
//! cancelling, folds and the outline. `scripts/editor/gate_syntax.py` runs each test in a process of its own, with
//! the corpora (`make_corpora.py`) in `BOLTTY_EDITOR_CORPORA`; S3 and S5 run only while the load average is under 8.
//!
//! The contract these tests set for `boltty-syntax`, beside today's `Syntax::open`, `spans` and `sexp`:
//!
//! - `Syntax::plain_reason()` is `Some(text)` with the editor bar's words when the file is shown plain for its size.
//! - `Syntax::folds(text)` lists the fold ranges as `(first, last)` lines, 1-based, sorted by first line and then by
//!   last; folding a range hides the lines after its first.
//! - `Syntax::outline(text)` lists `(name, line)` in document order, line 1-based; a function in an `impl` is named
//!   `Type::function`.
//! - `ParseWorker::spawn(language, rope)` parses on a thread of its own (version 0). `update(version, rope, edits)`
//!   hands it a newer rope with the `TextEdit`s since the last update and returns at once; a newer update cancels a
//!   parse that is running. `wait_for(version, timeout)` is true once a tree for that version is in. `spans(range)`
//!   and `sexp()` read the newest tree, `finished_parses()` counts the parses that ran to their end.
//! - The rope is `boltty_edit::Document::rope()`'s.
//!
//! Expected values, fixed before the run:
//!
//! - S3 never on the window thread: on `proj/src/main.rs` padded with `lines.rs` to just under 8 MiB, 50 keys typed at
//!   line 3 (each `Document::edit`, `take_edits` and `ParseWorker::update`) take under 20 ms each, and within 100 ms
//!   of the last one the worker's spans of line 3 equal a fresh parse's.
//! - S4 limits: a 9 MiB Rust file (`lines.rs` cut at a line end) has no spans and the reason
//!   `Colours are off for files over 8 MiB`; `big.json` (100 MB) the same; a Rust file of 8 MiB less 1 KiB has spans.
//!   In `long-line.min.js` the 300,000-byte first line has no spans and the line after it has some.
//! - S5 cancel: on the same 8 MiB file, 20 keys 10 ms apart: from the first key to the tree for the twentieth, the
//!   worker finishes at most 3 parses, and its tree then equals a fresh parse's (S-expressions equal).
//! - S6 folds: in the fixture's `proj/src/lib.rs`, exactly (2, 5), (7, 9), (10, 15) and (11, 14): the three functions
//!   and the `impl` block.
//! - S8 outline: in `proj/src/lib.rs`, exactly alpha_one (line 2), alpha_two (7), Beta (10), Beta::new (11).

use std::{
    env, fs,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use boltty_edit::Document;
use boltty_syntax::{Language, ParseWorker, Syntax};

const PLAIN: &str = "Colours are off for files over 8 MiB";
const MIB: usize = 1024 * 1024;

fn corpora() -> PathBuf {
    PathBuf::from(
        env::var_os("BOLTTY_EDITOR_CORPORA")
            .expect("BOLTTY_EDITOR_CORPORA is not set: run scripts/editor/gate_syntax.py"),
    )
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!(
            "boltty-syntax-gate-{name}-{}-{stamp}",
            std::process::id()
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `lines.rs` cut at the last line end at or before `limit` bytes.
fn lines_rs_up_to(limit: usize) -> String {
    let text = fs::read_to_string(corpora().join("lines.rs")).unwrap();
    let cut = text[..limit.min(text.len())].rfind('\n').unwrap() + 1;
    text[..cut].to_owned()
}

/// The fixture's main.rs followed by `lines.rs`, just under 8 MiB, as a file in `scratch`.
fn padded_main(scratch: &Scratch) -> PathBuf {
    let main = fs::read_to_string(corpora().join("proj/src/main.rs")).unwrap();
    let text = main.clone() + &lines_rs_up_to(8 * MIB - 4096 - main.len());
    assert!(text.len() < 8 * MIB);
    let path = scratch.0.join("main.rs");
    fs::write(&path, text).unwrap();
    path
}

/// The byte range of 1-based line `line` in `text`, its newline left out.
fn line_range(text: &str, line: usize) -> std::ops::Range<usize> {
    let start: usize = text.split('\n').take(line - 1).map(|l| l.len() + 1).sum();
    start..start + text[start..].find('\n').unwrap_or(text.len() - start)
}

#[test]
fn s3_off_the_window_thread() {
    let scratch = Scratch::new("s3");
    let mut doc = Document::open(padded_main(&scratch)).unwrap();
    let worker = ParseWorker::spawn(Language::Rust, doc.rope().clone());
    assert!(
        worker.wait_for(0, Duration::from_secs(60)),
        "S3: the first parse"
    );
    let at = doc.offset(3, 5).unwrap();
    let mut slowest = Duration::ZERO;
    for version in 1..=50u64 {
        let started = Instant::now();
        let caret = at + (version as usize - 1);
        doc.edit(caret..caret, "x").unwrap();
        let edits = doc.take_edits();
        worker.update(version, doc.rope().clone(), edits);
        slowest = slowest.max(started.elapsed());
    }
    let last_key = Instant::now();
    let caught_up = worker.wait_for(50, Duration::from_millis(100));
    let behind = last_key.elapsed();
    let text = doc.text().to_owned();
    let line = line_range(&text, 3);
    let fresh = Syntax::open(Language::Rust, &text).spans(&text, line.clone());
    println!(
        "S3 slowest key {:.2} ms, tree for the last key after {:.1} ms",
        slowest.as_secs_f64() * 1e3,
        behind.as_secs_f64() * 1e3
    );
    assert!(
        slowest < Duration::from_millis(20),
        "S3: expected every key under 20 ms, observed {slowest:?}"
    );
    assert!(
        caught_up,
        "S3: expected the tree for the last key within 100 ms"
    );
    assert_eq!(
        worker.spans(line),
        fresh,
        "S3: the typed line's colours equal a fresh parse's"
    );
}

#[test]
fn s4_limits() {
    let nine = lines_rs_up_to(9 * MIB);
    assert!(nine.len() > 8 * MIB, "S4: the file is over 8 MiB");
    let mut syntax = Syntax::open(Language::Rust, &nine);
    assert_eq!(
        syntax.plain_reason(),
        Some(PLAIN),
        "S4: a 9 MiB Rust file is plain"
    );
    assert!(
        syntax.spans(&nine, 0..4096).is_empty(),
        "S4: no spans in the 9 MiB file"
    );

    let big = fs::read_to_string(corpora().join("big.json")).unwrap();
    let mut syntax = Syntax::open(Language::Json, &big);
    assert_eq!(syntax.plain_reason(), Some(PLAIN), "S4: big.json is plain");
    assert!(
        syntax.spans(&big, 0..4096).is_empty(),
        "S4: no spans in big.json"
    );

    let under = lines_rs_up_to(8 * MIB - 1024);
    let mut syntax = Syntax::open(Language::Rust, &under);
    assert_eq!(
        syntax.plain_reason(),
        None,
        "S4: a file under 8 MiB is coloured"
    );
    assert!(
        !syntax.spans(&under, 0..4096).is_empty(),
        "S4: spans in the file under 8 MiB"
    );

    let long = fs::read_to_string(corpora().join("long-line.min.js")).unwrap();
    let mut syntax = Syntax::open(Language::JavaScript, &long);
    let first = line_range(&long, 1);
    assert_eq!(first.len(), 300_000);
    let second = line_range(&long, 2);
    assert!(
        syntax.spans(&long, first).is_empty(),
        "S4: the 300,000-byte line is drawn plain"
    );
    assert!(
        !syntax.spans(&long, second).is_empty(),
        "S4: the line after it has its colours"
    );
}

#[test]
fn s5_cancel() {
    let scratch = Scratch::new("s5");
    let mut doc = Document::open(padded_main(&scratch)).unwrap();
    let worker = ParseWorker::spawn(Language::Rust, doc.rope().clone());
    assert!(
        worker.wait_for(0, Duration::from_secs(60)),
        "S5: the first parse"
    );
    let before = worker.finished_parses();
    let at = doc.offset(3, 5).unwrap();
    let start = Instant::now();
    for version in 1..=20u64 {
        let due = start + Duration::from_millis(10 * (version - 1));
        thread::sleep(due.saturating_duration_since(Instant::now()));
        let caret = at + (version as usize - 1);
        doc.edit(caret..caret, "x").unwrap();
        let edits = doc.take_edits();
        worker.update(version, doc.rope().clone(), edits);
    }
    assert!(
        worker.wait_for(20, Duration::from_secs(10)),
        "S5: the tree for the last key"
    );
    let parses = worker.finished_parses() - before;
    println!("S5 {parses} parses finished for 20 keys");
    assert!(
        parses <= 3,
        "S5: expected at most 3 finished parses, observed {parses}"
    );
    let text = doc.text().to_owned();
    assert!(
        worker.sexp() == Syntax::open(Language::Rust, &text).sexp(),
        "S5: the worker's tree equals a fresh parse's"
    );
}

#[test]
fn s6_folds() {
    let text = fs::read_to_string(corpora().join("proj/src/lib.rs")).unwrap();
    let syntax = Syntax::open(Language::Rust, &text);
    assert_eq!(
        syntax.folds(&text),
        vec![(2, 5), (7, 9), (10, 15), (11, 14)],
        "S6: the three functions and the impl block"
    );
}

#[test]
fn s8_outline() {
    let text = fs::read_to_string(corpora().join("proj/src/lib.rs")).unwrap();
    let syntax = Syntax::open(Language::Rust, &text);
    let outline = syntax.outline(&text);
    let want: Vec<(String, usize)> = [
        ("alpha_one", 2),
        ("alpha_two", 7),
        ("Beta", 10),
        ("Beta::new", 11),
    ]
    .into_iter()
    .map(|(name, line)| (name.to_owned(), line))
    .collect();
    assert_eq!(outline, want, "S8: the outline of lib.rs");
}
