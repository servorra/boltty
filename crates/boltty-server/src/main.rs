//! boltty-server: the session server, and the bridge to it over standard input and output.
//!
//! ```text
//!   boltty-server [--server] [--socket PATH] [--config PATH] [--post-ai]
//!   boltty-server --stdio [--lanes] [--socket PATH] [--config PATH] [--post-ai]
//!   boltty-server --version
//! ```
//!
//! `boltty-server --reaper PID --socket PATH` is the process a server without a systemd unit of its own starts above
//! itself; it is not for people to run either (see `platform::start_reaper`).
//!
//! Two modes are for an update that keeps the shells, and are not for people to run: `--check-state` reads a saved
//! server state on fd 3 and prints `ok VERSION`; `--take-over FD` is how a running server replaces itself with this
//! build, its state on fd FD.
//!
//! ```text
//!   boltty-server --check-state
//!   boltty-server [--server] [--socket PATH] [--config PATH] [--post-ai] --take-over FD
//! ```

use std::{path::PathBuf, process::ExitCode};

use boltty_client::{BUILD_VERSION, session};
use boltty_state::config::StartupOverrides;

const USAGE: &str = "usage: boltty-server [--server|--stdio] [--socket PATH] [--config PATH] [--post-ai]
boltty-server --version";

fn main() -> ExitCode {
    // The check runs before anything else: it only reads fd 3 and answers. A planted fault reaches it too (the
    // update passes the server's environment on to the new build it checks).
    if std::env::args().nth(1).as_deref() == Some("--check-state") {
        #[cfg(feature = "control-faults")]
        if let Ok(name) = std::env::var("BOLTTY_CONTROL_FAULT") {
            boltty_core::faults::plant(&name);
        }
        return match boltty_core::handover::update::check_state() {
            Ok(version) => {
                println!("ok {version}");
                ExitCode::SUCCESS
            },
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            },
        };
    }
    // The reaper a server started above itself: it reaps, passes signals on, and exits after the server and every
    // program the server left behind.
    if std::env::args().nth(1).as_deref() == Some("--reaper") {
        #[cfg(feature = "control-faults")]
        if let Ok(name) = std::env::var("BOLTTY_CONTROL_FAULT") {
            boltty_core::faults::plant(&name);
        }
        return match std::env::args().nth(2).and_then(|pid| pid.parse::<i32>().ok()) {
            Some(server) => ExitCode::from(boltty_core::platform::run_reaper(server).clamp(0, 255) as u8),
            None => usage("--reaper needs the server's pid"),
        };
    }
    boltty_core::handover::update::set_build(BUILD_VERSION);
    let (mut stdio, mut socket, mut config, mut take_over) = (false, None, None, None);
    let mut lanes = false;
    let mut overrides = StartupOverrides::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" | "--headless" => {}
            "--stdio" => stdio = true,
            "--lanes" => lanes = true,
            "--take-over" => match args.next().and_then(|fd| fd.parse().ok()) {
                Some(fd) => take_over = Some(fd),
                None => return usage("--take-over needs an fd number"),
            },
            "--socket" => match args.next() {
                Some(path) => socket = Some(PathBuf::from(path)),
                None => return usage("--socket needs a path"),
            },
            "--config" => match args.next() {
                Some(path) => config = Some(PathBuf::from(path)),
                None => return usage("--config needs a path"),
            },
            "--version" | "-V" => {
                println!("boltty-server {}", BUILD_VERSION);
                return ExitCode::SUCCESS;
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            _ if overrides.parse_flag(&arg) => {}
            _ => {
                eprintln!("boltty-server: unknown argument: {arg}");
                return ExitCode::from(2);
            }
        }
    }
    let socket = match socket.map_or_else(boltty_core::platform::default_socket, Ok) {
        Ok(socket) => socket,
        Err(error) => return failed(&error.to_string()),
    };
    if lanes && !stdio {
        return usage("--lanes goes with --stdio");
    }
    // A server under a systemd unit of its own marks the unit's cgroup; any other runs below a reaper, so what leaves
    // its panes never loses a session server above it (the owner check refuses both). A takeover keeps its reaper.
    if !stdio
        && take_over.is_none()
        && !boltty_core::platform::mark_own_cgroup()
        && let Err(error) = boltty_core::platform::start_reaper(&socket)
    {
        return failed(&format!("cannot start the server's reaper: {error}"));
    }
    let done = if stdio && lanes {
        boltty_server::lanes::bridge(&socket, config.as_deref(), overrides)
    } else if stdio {
        session::stdio_configured(&socket, config.as_deref(), overrides)
    } else {
        boltty_server::serve(&socket, config.as_deref(), overrides, take_over)
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => failed(&message),
    }
}

fn usage(message: &str) -> ExitCode {
    eprintln!("boltty-server: {message}\n{USAGE}");
    ExitCode::from(2)
}

fn failed(message: &str) -> ExitCode {
    eprintln!("boltty-server: {message}");
    ExitCode::FAILURE
}
