//! `boltty-cli connect HOST`: reaches the session server on another machine over the system's `ssh` and says what
//! runs there.
//!
//! One `ssh` connection carries every connection to the remote server as lanes (`boltty-server --stdio --lanes` on
//! the far side), so sshd's limit on sessions per connection is never met. The remote command is fixed; the host is
//! the only thing the user types into the `ssh` command line, after `--`, and only once it passed the checks below.
//! The user's ssh config decides user, port, keys and jumps; Boltty never sets host-key checking or touches
//! known_hosts. Connections are shared through ssh's ControlMaster, its socket in a folder private to the user.
//!
//! With a display (WAYLAND_DISPLAY or DISPLAY set) it opens a window for the host: the `boltty` program found on
//! PATH, as `boltty --connect HOST`, which signs in with Boltty's own dialogs; boltty-cli itself links no graphics.
//! Without one it prints the remote server's version, pid and pane count, then disconnects; the shells there keep
//! running. A session name after the host opens that session in the window; without a display it is attached in
//! this terminal instead, as `boltty-cli attach` does it on the host, over the same ssh connection (see `attach`).

use std::{
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

use boltty_client::{
    faults::Faults,
    lanes::plain,
    remote::{ConnectError, connect, failure, host_problem},
};
use serde_json::json;

const USAGE: &str = "usage: boltty-cli connect HOST [SESSION]";
/// Runs `boltty-cli connect ...`, given the arguments after `connect`.
pub fn run(args: &[String]) -> ExitCode {
    let (host, session) = match args {
        [host] => (host, None),
        [host, session] => (host, Some(session.as_str())),
        _ => {
            eprintln!("boltty-cli connect: say which host, and at most one session\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    // A name that starts with "-" would read as an option (the planted fault `connect-session-dash` takes it).
    let dash = |name: &str| name.starts_with('-') && !Faults::from_environment().is("connect-session-dash");
    if session.is_some_and(|name| name.is_empty() || dash(name) || name.chars().any(char::is_control)) {
        eprintln!("boltty-cli: a session name cannot be empty, start with \u{201c}-\u{201d} or hold control characters");
        return ExitCode::from(2);
    }
    if let Some(problem) = host_problem(host) {
        eprintln!("boltty-cli: {problem}");
        return ExitCode::from(2);
    }
    // The planted faults `connect-cli-line-only` (never a window) and `connect-cli-window-headless` (a window
    // without a display).
    let faults = Faults::from_environment();
    let display = ["WAYLAND_DISPLAY", "DISPLAY"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    if (display && !faults.is("connect-cli-line-only")) || faults.is("connect-cli-window-headless") {
        return match open_window(host, session) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("boltty-cli: {message}");
                ExitCode::FAILURE
            }
        };
    }
    if let Some(name) = session {
        return crate::attach::run_remote(host, name);
    }
    match status(host) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        },
        Err(message) => {
            eprintln!("boltty-cli: {message}");
            ExitCode::FAILURE
        },
    }
}

/// How long the window is watched after it starts: one that fails at once (an older boltty that does not know
/// `--connect`, no display it can open) has ended by then.
const START_WATCH: Duration = Duration::from_millis(1500);

/// Starts the window for `host`, on its own: `boltty --connect HOST` from PATH, left running after this ends. A window
/// that ends within [`START_WATCH`] with a failure is reported (its own message is already on this terminal, since it
/// shares the error output); the planted fault `connect-cli-ignores-window-exit` does not look.
fn open_window(host: &str, session: Option<&str>) -> Result<(), String> {
    let mut command = Command::new("boltty");
    command.arg("--connect").arg(host);
    if let Some(name) = session {
        command.arg("--session").arg(name);
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start the window (boltty): {e}"))?;
    if Faults::from_environment().is("connect-cli-ignores-window-exit") {
        return Ok(());
    }
    let deadline = Instant::now() + START_WATCH;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                let how = status.code().map_or_else(|| "a signal".to_owned(), |code| format!("status {code}"));
                return Err(format!("the window could not start (boltty exited with {how})"));
            }
            Ok(Some(_)) | Err(_) => return Ok(()),
            Ok(None) => thread::sleep(Duration::from_millis(50)),
        }
    }
    Ok(())
}

/// Connects, asks the remote server who it is (on one lane) and how many panes it holds (on another, a fork of
/// the first client), and disconnects.
fn status(host: &str) -> Result<String, String> {
    let reached = |found: Result<_, ConnectError>| found.map_err(|error| failed_text(host, error));
    let (lanes, first) = reached(connect(host, &[]))?;
    // The planted fault `lane-per-channel`: a second ssh for the second connection instead of a second lane.
    let (_second, other) = if Faults::from_environment().is("lane-per-channel") {
        let (lanes, client) = reached(connect(host, &[]))?;
        (Some(lanes), client)
    } else {
        (None, first.fork_owner().map_err(|e| format!("the session server on {host} refused the connection: {e}"))?)
    };
    let hello = first.exchange(3, "hello", &json!({})).map_err(|e| plain(e.message.as_bytes()))?;
    let panes = other.tab_ids().map_err(|e| plain(e.message.as_bytes()))?.len();
    first.disconnect();
    other.disconnect();
    drop(lanes);
    let version = plain(hello["build"]["version"].as_str().unwrap_or("unknown").as_bytes());
    let pid = hello["server_pid"].as_u64().unwrap_or(0);
    let panes = if panes == 1 { "1 pane".to_owned() } else { format!("{panes} panes") };
    Ok(format!("Session server on {host}: version {version}, pid {pid}, {panes}."))
}

/// A connection to `host` that did not come about, as one line: ssh's failure as the window's dialog words it (title,
/// ssh's text, Boltty's line), or why Boltty could not start ssh.
pub(crate) fn failed_text(host: &str, error: ConnectError) -> String {
    match error {
        ConnectError::Setup(message) => message,
        ConnectError::Ssh(start) => {
            let shown = failure(host, &start);
            let mut message = format!("{}: {}", shown.title, shown.text.replace('\n', " "));
            if let Some(line) = shown.line {
                message.push(' ');
                message.push_str(&line);
            }
            message
        }
    }
}
