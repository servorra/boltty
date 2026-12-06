//! boltty-server: the session server, and the bridge to it over standard input and output.
//!
//! ```text
//!   boltty-server [--server] [--socket PATH] [--config PATH] [--post-ai]
//!   boltty-server --stdio [--socket PATH] [--config PATH] [--post-ai]
//!   boltty-server --version
//! ```

use std::{path::PathBuf, process::ExitCode};

use boltty_client::{BUILD_VERSION, programs, session};
use boltty_state::config::StartupOverrides;

const USAGE: &str = "boltty-server [--server|--stdio] [--socket PATH] [--config PATH] [--post-ai]
boltty-server --version";

fn main() -> ExitCode {
    programs::separate();
    let (mut stdio, mut socket, mut config) = (false, None, None);
    let mut overrides = StartupOverrides::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--server" | "--headless" => {}
            "--stdio" => stdio = true,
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
    let done = if stdio {
        session::stdio_configured(&socket, config.as_deref(), overrides)
    } else {
        boltty_server::serve(&socket, config.as_deref(), overrides)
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
