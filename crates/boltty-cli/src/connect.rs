//! `boltty-cli connect HOST`: reaches the session server on another machine over the system's `ssh` and says what
//! runs there.
//!
//! One `ssh` connection carries every connection to the remote server as lanes (`boltty-server --stdio --lanes` on
//! the far side), so sshd's limit on sessions per connection is never met. The remote command is fixed; the host is
//! the only thing the user types into the `ssh` command line, after `--`, and only once it passed the checks below.
//! The user's ssh config decides user, port, keys and jumps; Boltty never sets host-key checking or touches
//! known_hosts. Connections are shared through ssh's ControlMaster, its socket in a folder private to the user.
//!
//! Until a window can connect, this prints the remote server's version, pid and pane count, then disconnects; the
//! shells there keep running.

use std::{
    fs,
    sync::Arc,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
};

use boltty_api::Client;
use boltty_client::{
    faults::Faults,
    lanes::{Lanes, plain},
};
use serde_json::json;

const USAGE: &str = "usage: boltty-cli connect HOST";
/// What `ssh` runs on the far side: the user's own install first on PATH, then the session server's lane bridge. A
/// fixed text; nothing the user typed is in it.
pub const REMOTE_COMMAND: &str = "sh -c 'PATH=\"$HOME/.local/bin:$PATH\" exec boltty-server --stdio --lanes'";

/// Why `host` cannot be handed to ssh, if it cannot: empty, an option (a leading `-`, as in `-oProxyCommand=...`),
/// or holding spaces or control characters.
pub fn host_problem(host: &str) -> Option<&'static str> {
    if host.is_empty() {
        Some("a host name cannot be empty")
    } else if host.starts_with('-') {
        Some("a host name cannot start with \u{201c}-\u{201d}")
    } else if host.chars().any(char::is_whitespace) {
        Some("a host name cannot hold a space")
    } else if host.chars().any(char::is_control) {
        Some("a host name cannot hold a control character")
    } else {
        None
    }
}

/// The folder for ssh's ControlMaster sockets: `$XDG_RUNTIME_DIR/boltty/ssh`, made private (0700) if missing, and
/// refused unless it is a real folder owned by this user that nobody else may enter.
pub fn control_folder() -> Result<PathBuf, String> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .ok_or("XDG_RUNTIME_DIR is not set, so there is no private place for ssh's connection sockets")?;
    let folder = runtime.join("boltty/ssh");
    // ssh names each shared connection's socket in this folder with 40 characters (%C) after a slash, and first
    // creates it under a temporary name 17 characters longer; a socket path holds at most 107 bytes. Past that ssh
    // only says the path is too long. Checked before anything is made, so a folder that does not exist yet is judged
    // the same.
    let longest = 107 - 1 - 40 - 17;
    if folder.as_os_str().len() > longest {
        return Err(format!(
            "{} is too long for ssh's connection sockets ({} bytes, at most {longest}); set XDG_RUNTIME_DIR to a \
             shorter folder",
            folder.display(),
            folder.as_os_str().len()
        ));
    }
    if fs::symlink_metadata(&folder).is_err() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&folder)
            .map_err(|e| format!("cannot make {}: {e}", folder.display()))?;
    }
    let meta = fs::symlink_metadata(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & 0o077 != 0 {
        return Err(format!(
            "{} must be a folder of yours that nobody else may enter (mode 0700); fix it or remove it",
            folder.display()
        ));
    }
    Ok(folder)
}

/// The `ssh` command that reaches `host`'s session server.
pub fn ssh_command(host: &str, control: &std::path::Path) -> Command {
    let mut command = Command::new("ssh");
    command
        .args(["-T", "-o", "ControlMaster=auto"])
        .arg("-o")
        .arg(format!("ControlPath={}/%C", control.display()))
        .args(["-o", "ControlPersist=60", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3", "--"])
        .arg(host)
        .arg(REMOTE_COMMAND)
        .stdin(Stdio::piped())
        .stderr(Stdio::inherit());
    command
}

/// Runs `boltty-cli connect ...`, given the arguments after `connect`.
pub fn run(args: &[String]) -> ExitCode {
    let [host] = args else {
        eprintln!("boltty-cli connect: say which host\n{USAGE}");
        return ExitCode::from(2);
    };
    if let Some(problem) = host_problem(host) {
        eprintln!("boltty-cli: {problem}");
        return ExitCode::from(2);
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

/// Connects, asks the remote server who it is (on one lane) and how many panes it holds (on another, a fork of
/// the first client), and disconnects.
fn status(host: &str) -> Result<String, String> {
    let control = control_folder()?;
    let connect = || {
        Lanes::start(ssh_command(host, &control))
            .map(Arc::new)
            .map_err(|e| format!("cannot reach the session server on {host}: {e}"))
    };
    let lanes = connect()?;
    let refused = |e: std::io::Error| format!("the session server on {host} refused the connection: {e}");
    let first = Client::connect_lanes(&lanes).map_err(refused)?;
    // The planted fault `lane-per-channel`: a second ssh for the second connection instead of a second lane.
    let other = if Faults::from_environment().is("lane-per-channel") {
        Client::connect_lanes(&connect()?).map_err(refused)?
    } else {
        first.fork_owner().map_err(refused)?
    };
    let hello = first.exchange(3, "hello", &json!({})).map_err(|e| plain(e.message.as_bytes()))?;
    let panes = other.tab_ids().map_err(|e| plain(e.message.as_bytes()))?.len();
    first.disconnect();
    other.disconnect();
    let version = plain(hello["build"]["version"].as_str().unwrap_or("unknown").as_bytes());
    let pid = hello["server_pid"].as_u64().unwrap_or(0);
    let panes = if panes == 1 { "1 pane".to_owned() } else { format!("{panes} panes") };
    Ok(format!("Session server on {host}: version {version}, pid {pid}, {panes}."))
}
