//! boltty-server: the session server, and the bridge to it over standard input and output.
//!
//! ```text
//!   boltty-server [--server] [--socket PATH | --instance NAME] [--config PATH] [--post-ai]
//!   boltty-server --stdio [--lanes] [--socket PATH | --instance NAME] [--config PATH] [--post-ai]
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
//! Without `--socket` or `--instance` it serves `main`, the default socket (never the `BOLTTY_SOCKET` of a pane it
//! may be started from). Instance NAME other than `main` must be listed in the settings file first.
//!
//! ```text
//!   boltty-server --check-state
//!   boltty-server [--server] [--socket PATH] [--config PATH] [--post-ai] --take-over FD
//! ```

use std::{path::PathBuf, process::ExitCode};

use boltty_client::{BUILD_VERSION, faults::Faults, instance, session};
use boltty_state::config::StartupOverrides;

const USAGE: &str = "usage: boltty-server [--server|--stdio] [--socket PATH | --instance NAME] [--config PATH] [--post-ai]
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
                // Which build this is, for the update's reply, so the running server need not start it again.
                eprintln!("build {BUILD_VERSION}");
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
    let mut named: Option<String> = None;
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
            "--instance" => match args.next() {
                Some(name) => named = Some(name),
                None => return usage("--instance needs a name"),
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
    let resolved = if socket.is_none() && named.is_none() {
        instance::socket_of(instance::MAIN).map(|socket| instance::Resolved { socket, name: instance::MAIN.to_owned() })
    } else {
        match instance::resolve_configured(socket, named.as_deref(), config.as_deref()) {
            Ok(resolved) => Ok(resolved),
            Err(error) => {
                eprintln!("boltty-server: {}", error.message());
                return ExitCode::from(error.code());
            }
        }
    };
    let instance::Resolved { mut socket, name } = match resolved {
        Ok(resolved) => resolved,
        Err(error) => return failed(&error.to_string()),
    };
    let unit = boltty_core::platform::own_unit().or_else(|| std::env::var("BOLTTY_UNIT").ok());
    // `main` has its own unit, so it never runs as two.
    if !stdio && name == instance::MAIN && unit.as_deref() == Some("boltty-server@main.service") {
        return failed("main runs as boltty-server.service, not boltty-server@main.service");
    }
    // The planted fault: a server its template unit starts serves the default socket instead of its instance's.
    if Faults::from_environment().is("unit-template-wrong-socket")
        && unit.as_deref().is_some_and(|unit| unit.starts_with("boltty-server@"))
        && let Ok(main) = instance::socket_of(instance::MAIN)
    {
        socket = main;
    }
    // The planted fault: an instance other than main refuses a stale socket instead of replacing it as main does.
    if Faults::from_environment().is("instance-stale-refused")
        && !stdio
        && name != instance::MAIN
        && boltty_core::platform::socket_is_stale(&socket)
    {
        return failed(&format!("{} is in the way", socket.display()));
    }
    // A take-over goes on as the instance the saved state names (an older state names none: then this one).
    if take_over.is_none() {
        boltty_core::instance::set_name(&name);
    }
    if lanes && !stdio {
        return usage("--lanes goes with --stdio");
    }
    // A server under a systemd unit of its own marks the unit's cgroup; any other runs below a reaper, so what leaves
    // its panes never loses a session server above it (the owner check refuses both). A takeover keeps its reaper, and so
    // does a server that an update with end_shells started afresh in the same process: its parent is already its own
    // reaper, and the pid the window waits for stays the server's (the planted fault `end-shells-new-pid` forks again).
    #[cfg(feature = "control-faults")]
    if let Ok(name) = std::env::var("BOLTTY_CONTROL_FAULT") {
        boltty_core::faults::plant(&name);
    }
    let reaped = boltty_core::platform::under_own_reaper();
    if !stdio
        && take_over.is_none()
        && !reaped
        && !boltty_core::platform::mark_own_cgroup()
        && let Err(error) = boltty_core::platform::start_reaper(&socket)
    {
        return failed(&format!("cannot start the server's reaper: {error}"));
    }
    boltty_core::platform::raise_open_files();
    boltty_core::platform::give_back_large_blocks();
    let done = if stdio && lanes {
        boltty_server::lanes::bridge(&socket, config.as_deref(), overrides)
    } else if stdio {
        session::stdio_configured(&socket, config.as_deref(), overrides)
    } else {
        boltty_server::serve(&socket, &name, config.as_deref(), overrides, take_over)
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
