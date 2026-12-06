//! `boltty-cli server stop|restart|status [--socket PATH]`: the session server from the command line.
//!
//! - `stop` asks the running server to stop (the socket API's owner-only `server_stop`, the same stop as SIGTERM:
//!   every pane ends at once) and waits until its socket is gone and its process has ended, at most
//!   [`boltty_client::lifecycle::STOP_WAIT`]. Without a server it says so and succeeds.
//! - `restart` stops it as above and starts a new one from the installed `boltty-server`, the way a window starts
//!   one, or through systemd when the unit is enabled. Open windows find the new server by themselves and open a new
//!   tab on it.
//! - `status` prints the running server's version, pid and pane count, or exits [`EXIT_NONE`] when none runs. A
//!   server that runs as a systemd user unit adds a line `Run by UNIT.`; `stop` and `restart` then go through
//!   `systemctl --user`, once the owner check has passed.
//!
//! The server is the one at --socket, else the one of the pane the command runs in (BOLTTY_SOCKET), else the
//! default one.
//!
//! Only the server's owner may stop it: the same check as every owner request, which a program inside one of the
//! server's own panes does not pass. An older server without `server_stop` is sent SIGTERM instead, once its owner
//! check has passed.

use std::{
    path::PathBuf,
    process::ExitCode,
};

use boltty_client::{
    faults::Faults,
    lifecycle::{NONE_RUNNING, hello_version, restart, running, start, stop},
};
use boltty_core::platform;
use boltty_state::config;

/// `status`'s exit code when no server runs.
const EXIT_NONE: u8 = 3;
const USAGE: &str = "usage: boltty-cli server stop|restart|status [--socket PATH]";

/// The planted faults this command reads (BOLTTY_CONTROL_FAULT, in builds with control-faults).
fn faults() -> Faults {
    Faults::from_environment()
}

/// The pane count's words: "1 pane", "3 panes".
fn panes(count: usize) -> String {
    format!("{count} pane{}", if count == 1 { "" } else { "s" })
}

/// Runs `boltty-cli server ...`, given the arguments after `server`.
pub fn run(args: &[String]) -> ExitCode {
    match run_inner(args) {
        Ok(code) => code,
        Err(Problem::Usage(message)) => {
            eprintln!("boltty-cli server: {message}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Problem::Failed(message)) => {
            eprintln!("boltty-cli server: {message}");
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
    // `boltty-cli hook` reads it), else the default one.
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
                if faults().is("status-none-exit-0") {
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
                if let Some(unit) = &server.unit {
                    println!("Run by {unit}.");
                }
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
            let overrides = config::StartupOverrides::default();
            let (client, hello) = match running(&socket).map_err(failed)? {
                Some(server) if !faults().is("restart-keeps-server") => {
                    restart(server, &socket, None, overrides)
                }
                _ => start(&socket, None, overrides),
            }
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
