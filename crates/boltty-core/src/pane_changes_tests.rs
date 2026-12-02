//! Per-pane change notices: `window_changes` with a `tab_id` waits for that tab's own terminal generation, so output
//! in one pane no longer wakes every pane's update thread in the window.
//!
//! The contract these checks hold the engine to, fixed before the code was written:
//! - With `tab_id`, the reply is `{"revision": R, "changed": bool}`, R being that tab's terminal generation. It returns
//!   as soon as the generation differs from `after` (`changed: true`), or after `timeout_ms` (0 to 30000, as for
//!   `workspace_wait` and `events`; owner `hello` says `long_waits`) with `revision == after` and `changed: false`.
//!   Output in other tabs does not end the wait, and output in the tab ends even a long wait at once.
//! - A tab that is gone or closed ends the wait at once with `changed: true`.
//! - Without `tab_id` the op keeps its session-wide revision.
use super::*;

/// An engine that is shut down however the test ends.
struct Session(Engine);
impl Drop for Session {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

fn open(engine: &Engine) -> String {
    engine
        .request(
            "open_tab",
            &json!({"rows": 8, "cols": 80, "allow_agent": true}),
            true,
        )
        .unwrap()["tab_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Runs `script` with sh in `tab`.
fn run(engine: &Engine, tab: &str, script: &str) {
    engine
        .request(
            "run",
            &json!({"tab_id": tab, "argv": ["sh", "-c", script], "cwd": "/"}),
            true,
        )
        .unwrap();
}

/// `window_changes` as the window sends it; `tab` None is the session-wide form.
fn changes(
    engine: &Engine,
    tab: Option<&str>,
    after: u64,
    timeout_ms: u64,
) -> Result<Value, CoreError> {
    let mut args = json!({"after": after, "timeout_ms": timeout_ms});
    if let Some(tab) = tab {
        args["tab_id"] = json!(tab);
    }
    engine.owner_request("window_changes", &args)
}

/// The current revision of `tab` (or of the session): a wait for anything but u64::MAX returns at once with it.
fn current(engine: &Engine, tab: Option<&str>) -> u64 {
    changes(engine, tab, u64::MAX, 0).unwrap()["revision"]
        .as_u64()
        .unwrap()
}

/// Waits up to 3 s for `tab`'s revision to move past `from`; true once it has.
fn advances(engine: &Engine, tab: &str, from: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        if current(engine, Some(tab)) != from {
            return true;
        }
        thread_sleep(50);
    }
    false
}

fn thread_sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

const BUSY: &str = "while :; do echo busy; sleep 0.02; done";

#[test]
fn pane_changes_other_tab_output_does_not_wake() {
    let session = Session(Engine::new());
    let engine = &session.0;
    let (a, b) = (open(engine), open(engine));
    thread_sleep(300);
    run(engine, &b, BUSY);
    let b_start = current(engine, Some(&b));
    assert!(advances(engine, &b, b_start), "tab B never printed");
    // P1, worked out before the run: A is quiet while B prints every 20 ms, so a 300 ms wait on A ends by its
    // timeout: changed false, revision equal to after, and no sooner than 250 ms.
    let after = current(engine, Some(&a));
    let started = Instant::now();
    let reply = changes(engine, Some(&a), after, 300).unwrap();
    let took = started.elapsed();
    assert_eq!(reply["changed"], false, "P1: {reply}");
    assert_eq!(reply["revision"], after, "P1: {reply}");
    assert!(
        took >= Duration::from_millis(250),
        "P1: the wait ended after {took:?}"
    );
    // B really printed during the wait: its revision moved on.
    assert!(advances(engine, &b, b_start), "P1: B stopped printing");
}

#[test]
fn pane_changes_own_output_wakes() {
    let session = Session(Engine::new());
    let engine = &session.0;
    let (a, _b) = (open(engine), open(engine));
    thread_sleep(300);
    let after = current(engine, Some(&a));
    // P2, worked out before the run: A prints 200 ms into a 1000 ms wait on A: changed true, a revision above
    // after, and the wait returns well before its timeout (within 1000 ms of the start at the latest).
    run(engine, &a, "sleep 0.2; printf hello");
    let started = Instant::now();
    let reply = changes(engine, Some(&a), after, 1000).unwrap();
    let took = started.elapsed();
    assert_eq!(reply["changed"], true, "P2: {reply}");
    assert!(
        reply["revision"].as_u64().unwrap() > after,
        "P2: {reply} after {after}"
    );
    assert!(
        took < Duration::from_millis(1000),
        "P2: the wait took {took:?}"
    );
}

#[test]
fn pane_changes_quiet_tab_times_out() {
    let session = Session(Engine::new());
    let engine = &session.0;
    let a = open(engine);
    thread_sleep(300);
    // P3, worked out before the run: after = A's current generation and nothing prints anywhere: a 300 ms wait
    // returns changed false with revision equal to after, no sooner than 250 ms.
    let after = current(engine, Some(&a));
    let started = Instant::now();
    let reply = changes(engine, Some(&a), after, 300).unwrap();
    let took = started.elapsed();
    assert_eq!(reply, json!({"revision": after, "changed": false}), "P3");
    assert!(
        took >= Duration::from_millis(250),
        "P3: the wait ended after {took:?}"
    );
    // P7, worked out before the run: timeout_ms runs 0 to 30000 with tab_id: 30000 is accepted (with an `after`
    // that is not the current generation the reply comes at once, changed true), 30001 is invalid_request.
    let started = Instant::now();
    let reply = changes(engine, Some(&a), after + 1, 30000).unwrap();
    assert_eq!(reply["changed"], true, "P7 30000: {reply}");
    assert!(started.elapsed() < Duration::from_millis(200), "P7 30000 waited");
    assert_eq!(
        changes(engine, Some(&a), after, 30001).unwrap_err().code,
        "invalid_request",
        "P7 30001"
    );
}

#[test]
fn pane_changes_long_wait_ends_at_output() {
    let session = Session(Engine::new());
    let engine = &session.0;
    let a = open(engine);
    thread_sleep(300);
    let after = current(engine, Some(&a));
    // P8, worked out before the run: A prints 0.5 s into a 30000 ms wait on A. The wait ends with changed true
    // within 0.2 s of that output: no sooner than 450 ms (it waited for the output) and before 750 ms (0.5 s, up
    // to 50 ms for sh to start, and the 0.2 s allowed).
    run(engine, &a, "sleep 0.5; printf hello");
    let started = Instant::now();
    let reply = changes(engine, Some(&a), after, 30000).unwrap();
    let took = started.elapsed();
    assert_eq!(reply["changed"], true, "P8: {reply}");
    assert!(
        took >= Duration::from_millis(450) && took < Duration::from_millis(750),
        "P8: the wait ended after {took:?}"
    );
}

#[test]
fn pane_changes_gone_tab_ends_at_once() {
    let session = Session(Engine::new());
    let engine = &session.0;
    let a = open(engine);
    let closed = open(engine);
    thread_sleep(300);
    let after = current(engine, Some(&a));
    engine
        .request("close_tab", &json!({"tab_id": closed}), true)
        .unwrap();
    // P4, worked out before the run: a wait of 1000 ms on a tab that never existed, and on one just closed, each
    // ends at once (under 100 ms) with changed true.
    for tab in ["t-unknown-999", closed.as_str()] {
        let started = Instant::now();
        let reply = changes(engine, Some(tab), after, 1000).unwrap();
        let took = started.elapsed();
        assert_eq!(reply["changed"], true, "P4 {tab}: {reply}");
        assert!(
            took < Duration::from_millis(100),
            "P4 {tab}: the wait took {took:?}"
        );
    }
}

#[test]
fn pane_changes_session_wide_form_unchanged() {
    let session = Session(Engine::new());
    let engine = &session.0;
    let (_a, b) = (open(engine), open(engine));
    thread_sleep(300);
    // P5, worked out before the run: without tab_id the revision is the session's, so output in B 200 ms into a
    // 1000 ms wait ends it with changed true, a revision above after, within 1000 ms.
    let after = current(engine, None);
    run(engine, &b, "sleep 0.2; printf hello");
    let started = Instant::now();
    let reply = changes(engine, None, after, 1000).unwrap();
    let took = started.elapsed();
    assert_eq!(reply["changed"], true, "P5: {reply}");
    assert!(
        reply["revision"].as_u64().unwrap() > after,
        "P5: {reply} after {after}"
    );
    assert!(
        took < Duration::from_millis(1000),
        "P5: the wait took {took:?}"
    );
}
