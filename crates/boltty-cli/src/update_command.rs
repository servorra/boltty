//! `boltty-cli update-server [--end-shells] [--drop-runs] [--socket PATH]`: moves the running session server to the build
//! installed now, keeping its shells.
//!
//! The server replaces itself in its own process (the socket API's owner-only `update_server`): same pid, same
//! shells, the screens and history as they were. This command waits until the new build answers and says which
//! version runs. With `keep_shells_on_upgrade` off the server refuses unless `--end-shells` is given; the refusal
//! says how many shells would end. A server older than 2.1 cannot keep its shells: it is told so, and
//! `--end-shells` restarts it instead. One that cannot hand over the commands `run` started is left alone while there
//! are any, unless `--drop-runs` is given. Exit status: 0 done (or no server), 1 refused or failed, 2 bad use.

use std::{path::PathBuf, process::ExitCode};

use boltty_client::servers::GiveUp;

const USAGE: &str = "usage: boltty-cli [--instance NAME] update-server [--end-shells] [--drop-runs] [--socket PATH]";

/// Runs `boltty-cli update-server ...`, given the arguments after `update-server`.
pub fn run(args: &[String]) -> ExitCode {
    let (mut give_up, mut socket) = (GiveUp::default(), None);
    let mut items = args.iter();
    while let Some(item) = items.next() {
        match item.as_str() {
            "--end-shells" => give_up.shells = true,
            "--drop-runs" => give_up.runs = true,
            "--socket" => match items.next() {
                Some(path) => socket = Some(PathBuf::from(path)),
                None => return usage("--socket needs a value"),
            },
            other => return usage(&format!("unknown argument {other}")),
        }
    }
    // Without --socket: the instance given, else the server of the pane this runs in, else main (as `server` does).
    // The planted fault: the update ignores `--instance` and reaches the pane's own server or main.
    let instance = if boltty_client::faults::Faults::from_environment().is("update-server-ignores-instance") {
        None
    } else {
        crate::instance()
    };
    let resolved = match boltty_client::instance::resolve(socket, instance) {
        Ok(resolved) => resolved,
        Err(error) => return failed(error.message()),
    };
    match boltty_client::servers::update_socket(&resolved.socket, &resolved.name, give_up, None) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        },
        Err(lines) => {
            for line in lines {
                eprintln!("{line}");
            }
            ExitCode::FAILURE
        },
    }
}

fn usage(message: &str) -> ExitCode {
    eprintln!("boltty-cli update-server: {message}\n{USAGE}");
    ExitCode::from(2)
}

fn failed(message: &str) -> ExitCode {
    eprintln!("boltty-cli: {message}");
    ExitCode::FAILURE
}
