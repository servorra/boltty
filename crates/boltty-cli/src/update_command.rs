//! `boltty-cli update-server [--end-shells] [--socket PATH]`: moves the running session server to the build
//! installed now, keeping its shells.
//!
//! The server replaces itself in its own process (the socket API's owner-only `update_server`): same pid, same
//! shells, the screens and history as they were. This command waits until the new build answers and says which
//! version runs. With `keep_shells_on_upgrade` off the server refuses unless `--end-shells` is given; the refusal
//! says how many shells would end. A server older than 2.1 cannot keep its shells: it is told so, and
//! `--end-shells` restarts it instead. Exit status: 0 done (or no server), 1 refused or failed, 2 bad use.

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

use boltty_client::lifecycle::{NONE_RUNNING, hello_version, running, start, stop};
use boltty_core::platform;
use boltty_state::config;
use serde_json::json;

const USAGE: &str = "usage: boltty-cli update-server [--end-shells] [--socket PATH]";
/// How long the new build may take to answer after the update.
const BACK_WAIT: Duration = Duration::from_secs(20);

/// What the second line of a refusal says, after the settings: what comes back when the shells end.
const BACK_ON: &str = "Tabs, names and folders come back with new shells.";
const BACK_OFF: &str = "Nothing comes back: \"Restore layout\" is off, so tabs and names are not restored either.";

/// Runs `boltty-cli update-server ...`, given the arguments after `update-server`.
pub fn run(args: &[String]) -> ExitCode {
    let (mut end_shells, mut socket) = (false, None);
    let mut items = args.iter();
    while let Some(item) = items.next() {
        match item.as_str() {
            "--end-shells" => end_shells = true,
            "--socket" => match items.next() {
                Some(path) => socket = Some(PathBuf::from(path)),
                None => return usage("--socket needs a value"),
            },
            other => return usage(&format!("unknown argument {other}")),
        }
    }
    // Without --socket: the server of the pane this runs in, else the default one (as `server` does).
    let socket = match socket.or_else(|| std::env::var_os("BOLTTY_SOCKET").filter(|p| !p.is_empty()).map(PathBuf::from)) {
        Some(path) => path,
        None => match platform::default_socket() {
            Ok(path) => path,
            Err(error) => return failed(&format!("finding the session socket: {error}")),
        },
    };
    match update(&socket, end_shells) {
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

/// The words of a count: "1 shell", "3 shells".
fn shells(count: usize) -> String {
    format!("{count} shell{}", if count == 1 { "" } else { "s" })
}

/// Does the update; Ok is the line to print, Err the lines of a refusal or failure.
fn update(socket: &Path, end_shells: bool) -> Result<String, Vec<String>> {
    let one = |message: String| vec![format!("boltty-cli: {message}")];
    let Some(server) = running(socket).map_err(one)? else {
        return Ok(NONE_RUNNING.to_owned());
    };
    if !server.takes_update {
        if !end_shells {
            return Err(one(format!(
                "this session server ({}) cannot keep shells across an update. Run again with --end-shells to end them.",
                server.version
            )));
        }
        // An older server: the update that ends the shells is a restart.
        stop(server, socket).map_err(one)?;
        let (client, hello) = start(socket, None, config::StartupOverrides::default()).map_err(one)?;
        client.disconnect();
        return Ok(format!("The session server runs {}. Its shells were ended.", hello_version(&hello)));
    }
    let (pid, image) = (server.pid, server.image.clone());
    let reply = server.client.exchange(3, "update_server", &json!({"end_shells": end_shells}));
    server.client.disconnect();
    let result = match reply {
        Ok(result) => result,
        Err(error) if error.code == "update_refused" && error.message.starts_with("This update ends ") => {
            // keep_shells_on_upgrade is off: say what would end, what comes back, and how to go ahead.
            let message = error.message.replacen("This update ends ", "this update ends ", 1);
            let restore = config::Config::load(None).map_or(true, |config| config.restore_layout);
            return Err(vec![
                format!("boltty-cli: {message}"),
                (if restore { BACK_ON } else { BACK_OFF }).to_owned(),
                "Nothing was changed. To go ahead: boltty-cli update-server --end-shells".to_owned(),
            ]);
        },
        Err(error) => return Err(one(error.message)),
    };
    let ended = result["shells_ended"] == true;
    // The same pid answers again once the new build runs; with the shells ended, any pid that answers.
    let deadline = Instant::now() + BACK_WAIT;
    loop {
        thread::sleep(Duration::from_millis(50));
        // The old image answers under the same pid until its exec: wait for a new one.
        if let Ok(Some(back)) = running(socket)
            && (ended || back.pid == pid)
            && (image.is_null() || back.image != image)
        {
            let panes = back.client.tab_ids().map(|tabs| tabs.len()).unwrap_or(0);
            back.client.disconnect();
            return Ok(if ended {
                format!("The session server runs {}. Its shells were ended.", back.version)
            } else {
                format!("The session server runs {}. {} kept running.", back.version, shells(panes))
            });
        }
        if Instant::now() >= deadline {
            return Err(one(format!(
                "the session server did not answer within {} s of its update",
                BACK_WAIT.as_secs()
            )));
        }
    }
}
