//! `boltty-cli [--instance NAME] server start|stop|restart|reset|status [--socket PATH]`: the session server from the
//! command line.
//!
//! - `stop` asks the running server to stop (the socket API's owner-only `server_stop`, the same stop as SIGTERM:
//!   every pane ends at once) and waits until its socket is gone and its process has ended, at most
//!   [`boltty_client::lifecycle::STOP_WAIT`]. Without a server it says so and succeeds.
//! - `start` starts the server when none runs, as a window does (through its unit when that is enabled), and
//!   succeeds at once when one runs.
//! - `restart` hands the running server over to the installed build in its own process: same pid, every shell kept
//!   (`update-server`'s handover). Refused (an agent mid-turn, or `keep_shells_on_upgrade` off without
//!   `--end-shells`, or commands started by `run` that an older server would lose, without `--drop-runs`), it changes nothing and says what to run instead.
//! - `reset` stops it as above and starts a new one from the installed `boltty-server`, the way a window starts
//!   one, or through systemd when the unit is enabled. Open windows find the new server by themselves and open a new
//!   tab on it.
//! - `status` prints the running server's version, pid and pane count, or exits [`EXIT_NONE`] when none runs. A
//!   server that runs as a systemd user unit adds a line `Run by UNIT.`; `stop` and `reset` then go through
//!   `systemctl --user`, once the owner check has passed. `restart` never does: the handover keeps the unit's process.
//!
//! The server is the one at --socket, else instance NAME, else the one of the pane the command runs in
//! (BOLTTY_SOCKET), else `main`.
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
    lifecycle::{NONE_RUNNING, hello_version, running, start, stop},
    servers,
};
use boltty_core::platform;
use boltty_state::config;

/// `status`'s exit code when no server runs.
const EXIT_NONE: u8 = 3;
const USAGE: &str =
    "usage: boltty-cli [--instance NAME] server start|stop|restart [--end-shells] [--drop-runs]|reset|status [--socket PATH]";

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
    let mut give_up = servers::GiveUp::default();
    let mut items = rest.iter();
    while let Some(item) = items.next() {
        match item.as_str() {
            "--end-shells" if command == "restart" => give_up.shells = true,
            "--drop-runs" if command == "restart" => give_up.runs = true,
            "--socket" => {
                let path = items
                    .next()
                    .ok_or_else(|| Problem::Usage("--socket needs a value".to_owned()))?;
                socket = Some(PathBuf::from(path));
            }
            other => return Err(Problem::Usage(format!("unknown argument {other}"))),
        }
    }
    // The planted fault `cli-command-default-socket` leaves `status` on main's socket whatever instance is given.
    let socket = if faults().is("cli-command-default-socket") && command == "status" && socket.is_none() {
        platform::default_socket().map_err(|e| Problem::Failed(format!("finding the session socket: {e}")))?
    } else {
        crate::server_socket(socket.clone()).map_err(Problem::Failed)?
    };
    // The instance the socket serves, for the hints a refusal prints.
    let name = boltty_client::instance::name_of_socket(&socket).unwrap_or_else(|| boltty_client::instance::MAIN.to_owned());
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
        "start" => {
            if running(&socket).map_err(failed)?.is_some() {
                println!("The session server is already running.");
                return Ok(ExitCode::SUCCESS);
            }
            let (client, hello) = start(&socket, None, config::StartupOverrides::default()).map_err(Problem::Failed)?;
            client.disconnect();
            println!("Session server started (version {}).", hello_version(&hello));
            Ok(ExitCode::SUCCESS)
        }
        // The handover: same process, same shells, the installed build. A refusal changes nothing and says how to
        // reset instead.
        "restart" => match servers::restart_at(&socket, &name, give_up, None) {
            Ok(restarted) => {
                println!("{}", restarted.line());
                Ok(ExitCode::SUCCESS)
            }
            Err(lines) => {
                for line in lines {
                    eprintln!("{line}");
                }
                Ok(ExitCode::FAILURE)
            }
        },
        // Today's restart: every shell ends and a fresh server starts (restore brings back what it can).
        "reset" => {
            let version = servers::reset_at(&socket, None).map_err(Problem::Failed)?;
            println!("Session server reset (version {version}). Its shells were ended.");
            Ok(ExitCode::SUCCESS)
        }
        other => Err(Problem::Usage(format!("unknown command {other}"))),
    }
}
