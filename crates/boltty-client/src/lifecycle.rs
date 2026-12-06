//! Finding, stopping and starting the session server, for `server stop|restart|status` and for the window's own
//! actions.
//!
//! Only the server's owner may stop it: the same check as every owner request, which a program inside one of the
//! server's own panes does not pass. An older server without `server_stop` is sent SIGTERM instead, once its owner
//! check has passed.

use std::{
    io,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use boltty_api::Client;
use boltty_core::platform;
use serde_json::{Value, json};

/// How long `stop` waits for the server to be gone.
pub const STOP_WAIT: Duration = Duration::from_secs(5);
/// What to say when there is no server.
pub const NONE_RUNNING: &str = "No session server is running.";
/// Why a refused owner check is refused, and what to do instead.
const NOT_OWNER: &str = "only the session server's owner may do this, and a program inside one of its panes is not \
                         the owner: run it from another terminal, or use Restart session server or Stop session \
                         server in Boltty's command palette";

/// The planted faults this command reads (BOLTTY_CONTROL_FAULT, in builds with control-faults).
fn faults() -> crate::faults::Faults {
    crate::faults::Faults::from_environment()
}

/// What a running server said about itself.
pub struct Running {
    pub client: Client,
    pub pid: u32,
    pub version: String,
    /// Whether it takes `server_stop` (servers from 2.0.2 on).
    takes_stop: bool,
    /// Whether it takes `update_server`, the update that keeps the shells (servers from 2.1 on).
    pub takes_update: bool,
    /// Its process image's id (`hello.image`): it changes when an update replaces the server in its own process.
    pub image: Value,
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
        takes_update: hello["capabilities"].as_array().is_some_and(|all| all.iter().any(|c| c == "handover")),
        image: hello["image"].clone(),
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
    if faults().is("stop-skips-wait") {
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
    overrides: crate::config::StartupOverrides,
) -> Result<(Client, Value), String> {
    let client = crate::session::prepare_window_configured(socket, None, config, overrides)?;
    let hello = client
        .exchange(3, "hello", &json!({}))
        .map_err(|e| format!("asking the new session server who it is: {}", e.message))?;
    Ok((client, hello))
}

/// The build version a server's hello names.
pub fn hello_version(hello: &Value) -> String {
    hello["build"]["version"]
        .as_str()
        .unwrap_or("unknown")
        .to_owned()
}
