//! `boltty-gui server stop|restart|status [--socket PATH]`: the session server from the command line.
//!
//! - `stop` asks the running server to stop (the socket API's owner-only `server_stop`, the same stop as SIGTERM:
//!   every pane ends at once) and waits until its socket is gone and its process has ended, at most
//!   [`STOP_WAIT`]. Without a server it says so and succeeds.
//! - `restart` stops it as above and starts a new one from this program, the way a window starts one. Open windows
//!   find the new server by themselves and open a new tab on it.
//! - `status` prints the running server's version, pid and pane count, or exits [`EXIT_NONE`] when none runs.
//!
//! The server is the one at --socket, else the one of the pane the command runs in (BOLTTY_SOCKET), else the
//! default one.
//!
//! Only the server's owner may stop it: the same check as every owner request, which a program inside one of the
//! server's own panes does not pass. An older server without `server_stop` is sent SIGTERM instead, once its owner
//! check has passed.

use std::{
    io,
    path::{Path, PathBuf},
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

use boltty_api::Client;
use boltty_core::platform;
use serde_json::{Value, json};

/// How long `stop` waits for the server to be gone.
pub const STOP_WAIT: Duration = Duration::from_secs(5);
/// `status`'s exit code when no server runs.
const EXIT_NONE: u8 = 3;
const USAGE: &str = "usage: boltty-gui server stop|restart|status [--socket PATH]";
pub const NONE_RUNNING: &str = "No session server is running.";
/// Why a refused owner check is refused, and what to do instead.
const NOT_OWNER: &str = "only the session server's owner may do this, and a program inside one of its panes is not \
                         the owner: run it from another terminal, or use Restart session server or Stop session \
                         server in Boltty's command palette";

/// The planted faults this command reads (BOLTTY_CONTROL_FAULT, in builds with control-faults).
fn faults() -> crate::control_record::Faults {
    crate::control_record::Faults::from_environment()
}

/// What a running server said about itself.
pub struct Running {
    pub client: Client,
    pub pid: u32,
    pub version: String,
    /// Whether it takes `server_stop` (servers from 2.0.2 on).
    takes_stop: bool,
}

/// The owner's connection to the server at `socket`, or None when no server runs there (nothing at the path, or a
/// socket an ended server left behind).
pub fn running(socket: &Path) -> Result<Option<Running>, String> {
    let client = match Client::connect_owner(socket) {
        Ok(client) => client,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) && (std::fs::symlink_metadata(socket).is_err()
                || platform::socket_is_stale(socket)) =>
        {
            return Ok(None);
        }
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            return Err(NOT_OWNER.to_owned());
        }
        Err(error) => {
            return Err(format!(
                "cannot reach the session server at {}: {error}",
                socket.display()
            ));
        }
    };
    let hello = client
        .exchange(3, "hello", &json!({}))
        .map_err(|e| format!("asking the session server who it is: {}", e.message))?;
    let pid = hello["server_pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
        .ok_or("the session server did not say its pid")?;
    let version = hello_version(&hello);
    Ok(Some(Running {
        client,
        pid,
        version,
        takes_stop: hello["server_stop"] == true,
    }))
}

/// Asks `server` to stop and waits until its socket is gone and its process has ended, at most [`STOP_WAIT`].
pub fn stop(server: Running, socket: &Path) -> Result<(), String> {
    if server.takes_stop {
        server
            .client
            .exchange(3, "server_stop", &json!({}))
            .map_err(|e| format!("asking the session server to stop: {}", e.message))?;
    } else {
        platform::terminate(server.pid)
            .map_err(|e| format!("stopping the session server (pid {}): {e}", server.pid))?;
    }
    server.client.disconnect();
    if faults().stop_skips_wait() {
        return Ok(());
    }
    let deadline = Instant::now() + STOP_WAIT;
    loop {
        let socket_gone = std::fs::symlink_metadata(socket).is_err();
        let ended = !platform::process_running(server.pid);
        if socket_gone && ended {
            return Ok(());
        }
        if Instant::now() >= deadline {
            let left = match (socket_gone, ended) {
                (false, false) => format!(
                    "its process (pid {}) still runs and its socket {} is still there",
                    server.pid,
                    socket.display()
                ),
                (false, true) => format!("its socket {} is still there", socket.display()),
                _ => format!("its process (pid {}) still runs", server.pid),
            };
            return Err(format!(
                "the session server did not stop within {} s: {left}",
                STOP_WAIT.as_secs()
            ));
        }
        thread::sleep(Duration::from_millis(25));
    }
}

/// Starts a new server at `socket` from this program, as a window does (with the window's settings file and
/// command-line overrides when a window asks), and gives its hello.
pub fn start(
    socket: &Path,
    config: Option<&Path>,
    overrides: boltty::config::StartupOverrides,
) -> Result<(Client, Value), String> {
    let client = boltty::session::prepare_window_configured(socket, None, config, overrides)?;
    let hello = client
        .exchange(3, "hello", &json!({}))
        .map_err(|e| format!("asking the new session server who it is: {}", e.message))?;
    Ok((client, hello))
}

/// The pane count's words: "1 pane", "3 panes".
fn panes(count: usize) -> String {
    format!("{count} pane{}", if count == 1 { "" } else { "s" })
}

/// Runs `boltty-gui server ...`, given the arguments after `server`.
pub fn run(args: &[String]) -> ExitCode {
    match run_inner(args) {
        Ok(code) => code,
        Err(Problem::Usage(message)) => {
            eprintln!("boltty-gui server: {message}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Problem::Failed(message)) => {
            eprintln!("boltty-gui server: {message}");
            ExitCode::FAILURE
        }
    }
}

enum Problem {
    Usage(String),
    Failed(String),
}

fn run_inner(args: &[String]) -> Result<ExitCode, Problem> {
    let Some((command, rest)) = args.split_first() else {
        return Err(Problem::Usage("say what to do".to_owned()));
    };
    let mut socket: Option<PathBuf> = None;
    let mut items = rest.iter();
    while let Some(item) = items.next() {
        match item.as_str() {
            "--socket" => {
                let path = items
                    .next()
                    .ok_or_else(|| Problem::Usage("--socket needs a value".to_owned()))?;
                socket = Some(PathBuf::from(path));
            }
            other => return Err(Problem::Usage(format!("unknown argument {other}"))),
        }
    }
    // Without --socket: the server of the pane this runs in (BOLTTY_SOCKET, which the server sets in its panes, as
    // `boltty-gui hook` reads it), else the default one.
    let socket = match socket.or_else(|| {
        std::env::var_os("BOLTTY_SOCKET")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    }) {
        Some(path) => path,
        None => platform::default_socket()
            .map_err(|e| Problem::Failed(format!("finding the session socket: {e}")))?,
    };
    let failed = Problem::Failed;
    match command.as_str() {
        "status" => match running(&socket).map_err(failed)? {
            None => {
                println!("{NONE_RUNNING}");
                if faults().status_none_exit_0() {
                    return Ok(ExitCode::SUCCESS);
                }
                Ok(ExitCode::from(EXIT_NONE))
            }
            Some(server) => {
                let count = server
                    .client
                    .tab_ids()
                    .map_err(|e| Problem::Failed(format!("counting the panes: {}", e.message)))?
                    .len();
                println!(
                    "Session server version {}, pid {}, {}.",
                    server.version,
                    server.pid,
                    panes(count)
                );
                Ok(ExitCode::SUCCESS)
            }
        },
        "stop" => match running(&socket).map_err(failed)? {
            None => {
                println!("{NONE_RUNNING}");
                Ok(ExitCode::SUCCESS)
            }
            Some(server) => {
                stop(server, &socket).map_err(Problem::Failed)?;
                println!("Session server stopped.");
                Ok(ExitCode::SUCCESS)
            }
        },
        "restart" => {
            if let Some(server) = running(&socket).map_err(failed)?
                && !faults().restart_keeps_server()
            {
                stop(server, &socket).map_err(Problem::Failed)?;
            }
            let (client, hello) = start(&socket, None, boltty::config::StartupOverrides::default())
                .map_err(Problem::Failed)?;
            client.disconnect();
            println!(
                "Session server restarted (version {}).",
                hello_version(&hello)
            );
            Ok(ExitCode::SUCCESS)
        }
        other => Err(Problem::Usage(format!("unknown command {other}"))),
    }
}

/// The build version a server's hello names.
pub fn hello_version(hello: &Value) -> String {
    hello["build"]["version"]
        .as_str()
        .unwrap_or("unknown")
        .to_owned()
}
