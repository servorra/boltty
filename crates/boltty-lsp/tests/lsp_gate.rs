//! Gates L1 to L11 for `boltty-lsp` (the editor plan, sections 5 and 12), against the fake language server
//! `scripts/editor/fake_lsp_server.py`. `scripts/editor/gate_lsp.py` runs each test in a process of its own, with the
//! fake's path in `BOLTTY_FAKE_LSP` and an empty work folder holding a copy of the fixture project (`proj/`) in
//! `BOLTTY_LSP_WORK`. What the server saw is checked by the runner afterwards from the fake's log, `fake.log` in the
//! work folder (and a second log where a test starts two servers); a test leaves what the runner needs beside it.
//! L12 (no async runtime) is the runner's own `cargo tree` check.
//!
//! The contract these tests set for `boltty-lsp` (std threads, no async runtime):
//!
//! - `Clock::manual()` moves only by `clock.advance(Duration)`; clones share it. Restart windows and the stop after
//!   the last file closes read it.
//! - `Client::start(ServerConfig { argv, root, language_id }, clock)` starts the server from `argv` with no shell, in
//!   `root`, in a process group of its own, and returns at once. `wait_ready(timeout)` is `Ok(())` once `initialize`
//!   is answered and `initialized` sent, or `Err(reason)` when the session ended. `state()` is the state now and
//!   `states()` every state in order (among them `exited (status N)`, `stopped after 5 crashes`, and the end reasons
//!   `sent a malformed message` and `sent a message over 32 MiB`). `server_pid()` is the running server's pid.
//! - `open(path, text)` (version 1), `change(path, byte range, text)` (one `didChange` each, the version one up),
//!   `close(path)`. Positions in calls are byte offsets in the text the client holds.
//! - `completion`, `hover`, `definition`, `signature_help` and `formatting` return a `Pending`, whose
//!   `wait(timeout)` gives `Answer::Value`, `Answer::Dropped` (cancelled, or the answer is for an older version),
//!   `Answer::NoAnswer` (none within the timeout) or `Answer::Ended(reason)`. Completion gives the labels, hover the
//!   Markdown, definition `Location { path, line, column }` (0-based, as the server sent them), signature help the
//!   label and the active parameter, formatting `(byte range, new text)` edits in the client's text.
//! - `diagnostics(path)` is the messages kept for a file; `progress_handled()` counts `$/progress` notifications.
//!
//! Expected values, fixed before the run (LSP positions 0-based):
//!
//! - L1 start: `echo` starts and is ready. The runner: the log's first message in is `initialize` with `rootUri` the
//!   root's URI, one workspace folder, `general.positionEncodings` exactly `["utf-8", "utf-16"]` and `processId` the
//!   test's pid (`client.pid`); the second is `initialized`; the start note's argv is exactly the config's list and
//!   its cwd the root.
//! - L2 argv, no shell: the last argument `a;touch <work>/marker` reaches the server as one argument, exactly; the
//!   marker does not exist.
//! - L3 requests (`basic`): completion labels exactly alpha_one, alpha_two, beta; hover exactly
//!   `**fn alpha_one()**\n\nReturns one.`; definition `<root>/src/lib.rs` 2:3; signature help on `alpha_one(1, `
//!   active parameter 1; the formatting edit on `fn  x() {}\n` gives `fn x() {}\n`.
//! - L4 versions (`slow`): five changes to main.rs; a completion asked at version 3 and answered after version 6 is
//!   `Dropped`. The runner: the `didChange` versions are 2, 3, 4, 5, 6, each change has a range, and replaying them
//!   on the original text gives the client's text (`final.txt`).
//! - L5 UTF-16: on the line `"é😀x`, a hover at the `x` (byte 7). The runner: the hover sent character 4 with
//!   `positionEncoding` utf-16 (`utf16.log`), and 7 with utf-8 (`utf8.log`).
//! - L6 crash (`crash`): the states hold `exited (status 101)` and end with `stopped after 5 crashes` within 10 s, the
//!   clock never moved; the runner: the log holds exactly 5 start notes.
//! - L7 cancel (`slow`): a second completion 0.2 s after the first: the first's answer is `Dropped` within 50 ms of the
//!   second's call. The runner: the log holds `$/cancelRequest` for the first's id.
//! - L8 malformed: `bad-length`, `no-length`, `not-json` and `deep` each end with `Err("sent a malformed message")`
//!   within 1 s, the test's process alive.
//! - L9 huge: `Err("sent a message over 32 MiB")`, and the test's resident memory grows under 40 MB.
//! - L10 flood: main.rs keeps exactly 10,000 diagnostics; all 1,000 progress notifications are handled, the last
//!   within 1 s of the server writing it (the runner compares `progress.time` with the log).
//! - L11 shutdown (`echo` ignoring SIGTERM, with a child): the last file closed, nothing is sent until the clock has
//!   moved 60 s; then `shutdown` and `exit` (the runner checks the log); the server is still running 2 s on the clock
//!   later, after SIGTERM, and 5 s on no process of its group (`pgid`) is left.

use std::{
    env, fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use boltty_lsp::{Answer, Client, Clock, Location, ServerConfig};

const SIGNATURE: &str = "alpha_one(first: u8, second: u8)";
const HOVER: &str = "**fn alpha_one()**\n\nReturns one.";

fn work() -> PathBuf {
    PathBuf::from(
        env::var_os("BOLTTY_LSP_WORK").expect("BOLTTY_LSP_WORK: run scripts/editor/gate_lsp.py"),
    )
}

fn root() -> PathBuf {
    work().join("proj")
}

/// The fake started with `scenario`, logging to `log` in the work folder, with `extra` arguments.
fn config(scenario: &str, log: &str, extra: &[String]) -> ServerConfig {
    let fake =
        env::var("BOLTTY_FAKE_LSP").expect("BOLTTY_FAKE_LSP: run scripts/editor/gate_lsp.py");
    let mut argv = vec![
        fake,
        "--scenario".to_owned(),
        scenario.to_owned(),
        "--log".to_owned(),
        work().join(log).to_string_lossy().into_owned(),
    ];
    argv.extend_from_slice(extra);
    ServerConfig {
        argv,
        root: root(),
        language_id: "rust".to_owned(),
    }
}

fn start(scenario: &str) -> (Client, Clock) {
    let clock = Clock::manual();
    (
        Client::start(config(scenario, "fake.log", &[]), clock.clone()),
        clock,
    )
}

fn main_rs() -> (PathBuf, String) {
    let path = root().join("src/main.rs");
    let text = fs::read_to_string(&path).unwrap();
    (path, text)
}

fn wait() -> Duration {
    Duration::from_secs(5)
}

fn leave(name: &str, text: &str) {
    fs::write(work().join(name), text).unwrap();
}

#[test]
fn l1_start() {
    leave("client.pid", &std::process::id().to_string());
    let (client, _clock) = start("echo");
    assert_eq!(client.wait_ready(wait()), Ok(()), "L1: echo is ready");
    thread::sleep(Duration::from_millis(300));
}

#[test]
fn l2_argv_without_a_shell() {
    let marker = work().join("marker");
    let last = format!("a;touch {}", marker.display());
    let clock = Clock::manual();
    let client = Client::start(config("echo", "fake.log", std::slice::from_ref(&last)), clock);
    assert_eq!(client.wait_ready(wait()), Ok(()), "L2: echo is ready");
    thread::sleep(Duration::from_millis(300));
    leave("last-argument.txt", &last);
    assert!(!marker.exists(), "L2: no shell ran the argument");
}

#[test]
fn l3_requests() {
    let (client, _clock) = start("basic");
    assert_eq!(client.wait_ready(wait()), Ok(()));
    let (main, text) = main_rs();
    client.open(&main, &text);
    let at = text.find("alpha_one").unwrap() + 2;
    assert_eq!(
        client.completion(&main, at).wait(wait()),
        Answer::Value(vec![
            "alpha_one".to_owned(),
            "alpha_two".to_owned(),
            "beta".to_owned()
        ]),
        "L3: completion"
    );
    assert_eq!(
        client.hover(&main, at).wait(wait()),
        Answer::Value(HOVER.to_owned()),
        "L3: hover"
    );
    assert_eq!(
        client.definition(&main, at).wait(wait()),
        Answer::Value(vec![Location {
            path: root().join("src/lib.rs"),
            line: 2,
            column: 3
        }]),
        "L3: definition"
    );
    let sig = root().join("src/sig.rs");
    let sig_text = "alpha_one(1, \n";
    client.open(&sig, sig_text);
    assert_eq!(
        client.signature_help(&sig, 13).wait(wait()),
        Answer::Value((SIGNATURE.to_owned(), 1)),
        "L3: signature help"
    );
    let fmt = root().join("src/fmt.rs");
    let fmt_text = "fn  x() {}\n";
    client.open(&fmt, fmt_text);
    let Answer::Value(edits) = client.formatting(&fmt).wait(wait()) else {
        panic!("L3: formatting answered nothing");
    };
    let mut formatted = fmt_text.to_owned();
    for (range, new) in edits.iter().rev() {
        formatted.replace_range(range.clone(), new);
    }
    assert_eq!(formatted, "fn x() {}\n", "L3: the formatting edit");
}

#[test]
fn l4_versions() {
    let (client, _clock) = start("slow");
    assert_eq!(client.wait_ready(wait()), Ok(()));
    let (main, mut text) = main_rs();
    client.open(&main, &text);
    let change = |client: &Client, text: &mut String, at: usize, new: &str| {
        text.replace_range(at..at, new);
        client.change(&main, at..at, new);
    };
    change(&client, &mut text, 0, "// one\n");
    change(&client, &mut text, 7, "// two\n");
    let pending = client.completion(&main, text.find("alpha_one").unwrap() + 2);
    change(&client, &mut text, 14, "// three\n");
    let end = text.len();
    change(&client, &mut text, end, "// four\n");
    change(&client, &mut text, 0, "x");
    leave("final.txt", &text);
    assert_eq!(
        pending.wait(Duration::from_secs(6)),
        Answer::Dropped,
        "L4: an answer for version 3 after version 6"
    );
}

#[test]
fn l5_utf16() {
    let scenario = work().join("utf16.json");
    fs::write(
        &scenario,
        r#"{"base": "basic", "position_encoding": "utf-16"}"#,
    )
    .unwrap();
    let file = root().join("src/wide.rs");
    let text = "\"é😀x\n";
    assert_eq!(&text[7..8], "x");
    for (scenario, log) in [
        (scenario.to_string_lossy().into_owned(), "utf16.log"),
        ("basic".to_owned(), "utf8.log"),
    ] {
        let client = Client::start(config(&scenario, log, &[]), Clock::manual());
        assert_eq!(client.wait_ready(wait()), Ok(()));
        client.open(&file, text);
        let _ = client.hover(&file, 7).wait(wait());
    }
}

#[test]
fn l6_crash() {
    let (client, _clock) = start("crash");
    let end = Instant::now() + Duration::from_secs(10);
    while client.state() != "stopped after 5 crashes" && Instant::now() < end {
        thread::sleep(Duration::from_millis(50));
    }
    let states = client.states();
    assert!(
        states.iter().any(|s| s == "exited (status 101)"),
        "L6: a crash is reported, states {states:?}"
    );
    assert_eq!(
        client.state(),
        "stopped after 5 crashes",
        "L6: states {states:?}"
    );
}

#[test]
fn l7_cancel() {
    let (client, _clock) = start("slow");
    assert_eq!(client.wait_ready(wait()), Ok(()));
    let (main, text) = main_rs();
    client.open(&main, &text);
    let at = text.find("alpha_one").unwrap() + 2;
    let first = client.completion(&main, at);
    thread::sleep(Duration::from_millis(200));
    let asked = Instant::now();
    let _second = client.completion(&main, at);
    let answer = first.wait(Duration::from_secs(1));
    let took = asked.elapsed();
    assert_eq!(
        answer,
        Answer::Dropped,
        "L7: the first completion is cancelled"
    );
    assert!(
        took < Duration::from_millis(50),
        "L7: expected under 50 ms, observed {took:?}"
    );
    thread::sleep(Duration::from_millis(300));
}

#[test]
fn l8_malformed() {
    for scenario in ["bad-length", "no-length", "not-json", "deep"] {
        let started = Instant::now();
        let (client, _clock) = start(scenario);
        let ready = client.wait_ready(Duration::from_secs(1));
        let took = started.elapsed();
        assert_eq!(
            ready,
            Err("sent a malformed message".to_owned()),
            "L8: {scenario}"
        );
        assert!(
            took <= Duration::from_millis(1100),
            "L8: {scenario} ended after {took:?}"
        );
    }
}

fn resident_bytes() -> u64 {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let kb: u64 = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|rest| rest.trim().trim_end_matches("kB").trim().parse().ok())
        .unwrap();
    kb * 1024
}

#[test]
fn l9_huge() {
    let before = resident_bytes();
    let (client, _clock) = start("huge");
    let ready = client.wait_ready(Duration::from_secs(5));
    thread::sleep(Duration::from_millis(500));
    let grown = resident_bytes().saturating_sub(before);
    assert_eq!(
        ready,
        Err("sent a message over 32 MiB".to_owned()),
        "L9: the header refused"
    );
    assert!(
        grown < 40_000_000,
        "L9: expected under 40 MB more, observed {grown}"
    );
}

#[test]
fn l10_flood() {
    let (client, _clock) = start("flood");
    assert_eq!(client.wait_ready(wait()), Ok(()));
    let (main, _) = main_rs();
    let end = Instant::now() + Duration::from_secs(20);
    while client.diagnostics(&main).len() < 10_000 && Instant::now() < end {
        thread::sleep(Duration::from_millis(20));
    }
    let end = Instant::now() + Duration::from_secs(10);
    while client.progress_handled() < 1000 && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    let done = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    leave("progress.time", &format!("{done:.6}"));
    assert_eq!(
        client.diagnostics(&main).len(),
        10_000,
        "L10: 10,000 kept, the rest dropped"
    );
    assert_eq!(
        client.progress_handled(),
        1000,
        "L10: every progress notification handled"
    );
}

/// The processes of process group `pgid`, from /proc.
fn group(pgid: u32) -> Vec<u32> {
    let mut members = Vec::new();
    for entry in fs::read_dir("/proc").unwrap().flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let fields: Vec<&str> = stat
            .rsplit_once(')')
            .map(|(_, rest)| rest.split_whitespace().collect())
            .unwrap_or_default();
        if fields.get(2).and_then(|g| g.parse::<u32>().ok()) == Some(pgid)
            && fields.first() != Some(&"Z")
        {
            members.push(pid);
        }
    }
    members
}

#[test]
fn l11_shutdown() {
    let extra = ["--var", "ignore_term=1", "--var", "child=1"].map(str::to_owned);
    let clock = Clock::manual();
    let client = Client::start(config("echo", "fake.log", &extra), clock.clone());
    assert_eq!(client.wait_ready(wait()), Ok(()));
    let pgid = client.server_pid().expect("L11: the server runs");
    leave("pgid", &pgid.to_string());
    let (main, text) = main_rs();
    client.open(&main, &text);
    client.close(&main);
    clock.advance(Duration::from_secs(59));
    thread::sleep(Duration::from_millis(500));
    leave(
        "at-59s",
        &fs::read_to_string(work().join("fake.log")).unwrap(),
    );
    clock.advance(Duration::from_secs(1));
    thread::sleep(Duration::from_millis(1000));
    clock.advance(Duration::from_secs(2));
    thread::sleep(Duration::from_millis(500));
    let after_term = group(pgid);
    assert!(
        after_term.contains(&pgid),
        "L11: the server ignores SIGTERM and still runs"
    );
    clock.advance(Duration::from_secs(3));
    let end = Instant::now() + Duration::from_secs(2);
    while !group(pgid).is_empty() && Instant::now() < end {
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        group(pgid),
        Vec::<u32>::new(),
        "L11: no process of the server's group is left"
    );
}
