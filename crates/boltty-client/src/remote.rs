//! Reaching a session server on another machine over the system's `ssh`.
//!
//! One `ssh` connection carries every connection to the remote server as lanes (`boltty-server --stdio --lanes` on
//! the far side, `boltty_api::lanes` here). The remote command is fixed; the host is the only thing a person types
//! into the `ssh` command line, after `--`, and only once it passed [`host_problem`]. The user's ssh config decides
//! user, port, keys and jumps; Boltty never sets host-key checking or touches known_hosts. Connections are shared
//! through ssh's ControlMaster, its socket in a folder private to the user ([`control_folder`]).

use std::{
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::PathBuf,
    process::{Command, Stdio},
    sync::Arc,
};

use boltty_api::{
    Client,
    lanes::{Lanes, StartFailure},
};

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

/// The `ssh` command that reaches `host`'s session server. A `quiet` one never asks anything (BatchMode): a window's
/// retries after a lost link use it, since nobody is there to answer.
pub fn ssh_command(host: &str, control: &std::path::Path, quiet: bool) -> Command {
    ssh_command_for(host, control, quiet, None)
}

/// What `ssh` runs on the far side for `instance`: [`REMOTE_COMMAND`], with `--instance NAME` for an instance other
/// than the far side's default. The name was checked (letters, digits and '-'), so it adds nothing a shell reads
/// specially. The planted fault `remote-instance-ignored` leaves it out.
pub fn remote_command(instance: Option<&str>) -> String {
    match instance.filter(|_| !crate::faults::Faults::from_environment().is("remote-instance-ignored")) {
        Some(name) if crate::instance::valid_name(name) => {
            format!("sh -c 'PATH=\"$HOME/.local/bin:$PATH\" exec boltty-server --stdio --lanes --instance {name}'")
        }
        _ => REMOTE_COMMAND.to_owned(),
    }
}

/// As [`ssh_command`], reaching instance `instance` of `host`'s servers (None: the far side's `main`).
pub fn ssh_command_for(host: &str, control: &std::path::Path, quiet: bool, instance: Option<&str>) -> Command {
    let mut command = Command::new("ssh");
    command.arg("-T");
    if quiet {
        command.args(["-o", "BatchMode=yes"]);
    }
    command
        .args(["-o", "ControlMaster=auto"])
        .arg("-o")
        .arg(format!("ControlPath={}/%C", control.display()))
        .args(["-o", "ControlPersist=60", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3", "--"])
        .arg(host)
        .arg(remote_command(instance))
        .stdin(Stdio::piped())
        // Kept, so a failure can show what ssh said; ssh asks its questions on the terminal or through askpass.
        .stderr(Stdio::piped());
    boltty_core::platform::restore_open_files(&mut command);
    command
}

/// A connection that did not come about, as a dialog shows it: its title, ssh's own text (plain), a line of Boltty's
/// under it, and whether trying again makes sense (a changed host key needs a person on the host first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub title: String,
    pub text: String,
    pub line: Option<String>,
    pub retry: bool,
}

/// The longest ssh text a failure shows, in characters.
const SAID_SHOWN: usize = 2048;

/// What a failed start means, from ssh's own words and exit status.
pub fn failure(host: &str, start: &StartFailure) -> Failure {
    let said = plain_text(&start.said);
    let lower = start.said.to_lowercase();
    let could_not = format!("Could not connect to {host}");
    if lower.contains("remote host identification has changed") || lower.contains("host key verification failed") {
        let line = format!(
            "This happens after a reinstall, and also when someone sits between you and the host. Check the new \
             fingerprint with whoever runs it. Only after that, remove the old line with ssh-keygen -R {host} and \
             connect again."
        );
        Failure { title: format!("ssh refused {host}: its key changed"), text: said, line: Some(line), retry: false }
    } else if lower.contains("permission denied") {
        Failure { title: could_not, text: said, line: Some("ssh was refused. Boltty tried once.".into()), retry: true }
    } else if start.status == Some(127) || lower.contains("boltty-server: not found") {
        Failure {
            title: format!("There is no boltty-server on {host}"),
            text: "ssh signed in, but boltty-server was not found in ~/.local/bin or on the PATH. Install it there, \
                   then try again. No root is needed."
                .into(),
            line: None,
            retry: true,
        }
    } else if lower.contains("timed out") || lower.contains("no route to host") {
        Failure { title: could_not, text: said, line: Some("The host did not answer.".into()), retry: true }
    } else {
        let text = if said.is_empty() { start.reason.clone() } else { said };
        Failure { title: could_not, text, line: None, retry: true }
    }
}

/// ssh's text as plain text: control characters removed (line breaks kept), cut to [`SAID_SHOWN`] characters.
fn plain_text(said: &str) -> String {
    let lines: Vec<String> = said
        .lines()
        .map(|line| line.chars().filter(|c| !c.is_control()).collect::<String>())
        .filter(|line| !line.trim().is_empty())
        .collect();
    let text = lines.join("\n");
    if text.chars().count() > SAID_SHOWN {
        let mut cut: String = text.chars().take(SAID_SHOWN - 1).collect();
        cut.push('\u{2026}');
        cut
    } else {
        text
    }
}

/// Connects to `host`'s session server: lanes over one ssh (with `env` added, for askpass), and an owner client on
/// the first lane. `lane_per_channel` is the planted fault that would start one ssh per connection.
pub fn connect(host: &str, env: &[(String, String)]) -> Result<(Arc<Lanes>, Client), ConnectError> {
    connect_with(host, env, |_| {})
}

/// As [`connect`], telling `spawned` ssh's pid as soon as it runs (the askpass server takes questions from it alone).
pub fn connect_with(
    host: &str,
    env: &[(String, String)],
    spawned: impl FnOnce(u32),
) -> Result<(Arc<Lanes>, Client), ConnectError> {
    connect_command(host, env, false, spawned)
}

/// As [`connect`], without asking anything: ssh in BatchMode and no askpass. What a window's quiet retries run.
pub fn connect_quiet(host: &str) -> Result<(Arc<Lanes>, Client), ConnectError> {
    connect_command(host, &[], true, |_| {})
}

/// Whether a failed quiet attempt failed for want of an answer (a passphrase, a password, a host key to accept), so
/// a retry cannot succeed until a person answers.
pub fn needs_answer(start: &StartFailure) -> bool {
    let said = start.said.to_lowercase();
    said.contains("permission denied") || said.contains("host key verification failed") || said.contains("passphrase")
}

/// The instance on the far side this process connects to (`--instance NAME` with `connect` or `--connect`); unset,
/// the far side's `main`.
static REMOTE_INSTANCE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Sets the far side's instance for every connection this process makes, before the first. The first call wins.
pub fn set_remote_instance(name: &str) {
    let _ = REMOTE_INSTANCE.set(name.to_owned());
}

fn connect_command(
    host: &str,
    env: &[(String, String)],
    quiet: bool,
    spawned: impl FnOnce(u32),
) -> Result<(Arc<Lanes>, Client), ConnectError> {
    let control = control_folder().map_err(ConnectError::Setup)?;
    let mut command = ssh_command_for(host, &control, quiet, REMOTE_INSTANCE.get().map(String::as_str));
    if quiet {
        // Nothing may ask: the askpass program would open a dialog the retries promise not to show.
        for name in ["SSH_ASKPASS", "SSH_ASKPASS_REQUIRE", crate::askpass::ENV] {
            command.env_remove(name);
        }
    }
    command.envs(env.iter().map(|(key, value)| (key, value)));
    let lanes = Arc::new(Lanes::start_with(command, spawned).map_err(ConnectError::Ssh)?);
    let client = Client::connect_lanes(&lanes)
        .map_err(|e| ConnectError::Setup(format!("the session server on {host} refused the connection: {e}")))?;
    Ok((lanes, client))
}

/// What this window knows that a server may lack, from the v3 hello: the hello's flag, what it gives, the server
/// version that has it, and what the window does without it.
const NEEDS: &[(&str, &str, &str, &str)] = &[(
    "client_view",
    "A tab of its own in each window",
    "2.1.0",
    "this window shows the tab the host's other windows show",
)];

/// How a host's session server fits this window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fit {
    /// They talk.
    Fine,
    /// The server is older and lacks something the window knows: the banner's sentence.
    Older(String),
    /// The server will not talk to a window this old: the dialog's title and text.
    TooNew { title: String, text: String },
}

/// The numbers of a version such as "2.1.0" or "2.1.0-dev.7"; what follows a "-" does not count.
fn numbers(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('-').next()?.split('.').map(|part| part.parse::<u64>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

/// How the server whose v3 `hello` this is fits a window of version `window` (see [`Fit`]).
pub fn fit(host: &str, hello: &serde_json::Value, window: &str) -> Fit {
    let server = hello["build"]["version"].as_str().unwrap_or("unknown");
    let server = crate::lanes::plain(server.as_bytes());
    let oldest = hello["oldest_window"].as_str().and_then(numbers);
    if let (Some(oldest), Some(mine)) = (oldest, numbers(window))
        && mine < oldest
    {
        return Fit::TooNew {
            title: format!("{host} runs a newer boltty-server"),
            text: format!(
                "It runs {server} and this Boltty is {window}; they no longer speak the same protocol. Update Boltty \
                 on this computer. Your shells on {host} keep running."
            ),
        };
    }
    let missing: Vec<String> = NEEDS
        .iter()
        .filter(|(flag, ..)| hello[*flag] != true)
        .map(|(_, what, version, without)| format!("{what} needs {version} there; {without}."))
        .collect();
    if missing.is_empty() {
        Fit::Fine
    } else {
        Fit::Older(format!("{host} runs boltty-server {server}. {}", missing.join(" ")))
    }
}

/// Why [`connect`] failed: before ssh ran (a setup problem, already a sentence), or ssh itself.
#[derive(Debug)]
pub enum ConnectError {
    Setup(String),
    Ssh(StartFailure),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(said: &str, status: Option<i32>) -> StartFailure {
        StartFailure { reason: "the remote side is not a Boltty session server bridge".into(), said: said.into(), status }
    }

    #[test]
    fn a_server_says_when_it_is_too_new_or_lacks_something() {
        let now = serde_json::json!({"build": {"version": "2.1.0"}, "oldest_window": "2.1.0", "client_view": true});
        assert_eq!(fit("vps", &now, "2.1.0-dev.8"), Fit::Fine);
        let newer = serde_json::json!({"build": {"version": "2.4.0"}, "oldest_window": "2.3.0", "client_view": true});
        assert_eq!(
            fit("vps", &newer, "2.1.0"),
            Fit::TooNew {
                title: "vps runs a newer boltty-server".into(),
                text: "It runs 2.4.0 and this Boltty is 2.1.0; they no longer speak the same protocol. Update Boltty \
                       on this computer. Your shells on vps keep running."
                    .into(),
            }
        );
        // A server from before the field talks to every window.
        let older = serde_json::json!({"build": {"version": "2.0.9"}});
        assert_eq!(
            fit("vps", &older, "2.1.0"),
            Fit::Older(
                "vps runs boltty-server 2.0.9. A tab of its own in each window needs 2.1.0 there; this window shows \
                 the tab the host's other windows show."
                    .into()
            )
        );
    }

    #[test]
    fn failures_get_the_mockups_texts() {
        let changed = failure("gate-changed", &start("@@@\nWARNING: REMOTE HOST IDENTIFICATION HAS CHANGED!\nHost key verification failed.\n", Some(255)));
        assert_eq!((changed.title.as_str(), changed.retry), ("ssh refused gate-changed: its key changed", false));
        assert!(changed.text.ends_with("Host key verification failed."));
        let refused = failure("gate", &start("u@127.0.0.1: Permission denied (publickey).\n", Some(255)));
        assert_eq!(
            (refused.title.as_str(), refused.text.as_str(), refused.line.as_deref(), refused.retry),
            ("Could not connect to gate", "u@127.0.0.1: Permission denied (publickey).", Some("ssh was refused. Boltty tried once."), true)
        );
        let missing = failure("vps", &start("sh: line 1: exec: boltty-server: not found\n", Some(127)));
        assert_eq!(missing.title, "There is no boltty-server on vps");
        let quiet = failure("vps", &start("ssh: connect to host vps port 22: Connection timed out\n", Some(255)));
        assert_eq!(quiet.line.as_deref(), Some("The host did not answer."));
        // A text from the host is shown as plain text, cut.
        let long = failure("vps", &start(&format!("x\x1b[31m{}\n", "y".repeat(10_000)), Some(1)));
        assert!(!long.text.contains('\x1b') && long.text.chars().count() == SAID_SHOWN);
    }
}
