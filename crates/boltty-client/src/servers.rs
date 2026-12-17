//! The session server instances as Settings > Servers and `boltty-cli instance` see them, and one function for each
//! of their actions (Start, Stop, Restart, Reset, Update, Remove, the profile and Start with login), which the window
//! and the commands both call. Every action that reaches a running server needs its owner, as `server stop` does.

use std::{
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use boltty_core::platform;
use boltty_state::{
    config::{Config, StartupOverrides},
    instances::{MAIN, Profile},
    settings::Settings,
};
use serde_json::json;

use crate::{
    faults::Faults,
    instance::socket_of,
    lifecycle::{self, NONE_RUNNING, hello_version, running},
};

/// How long the new build may take to answer after an update.
const BACK_WAIT: Duration = Duration::from_secs(20);
/// What an update's refusal says after the settings: what comes back when the shells end.
const BACK_ON: &str = "Tabs, names and folders come back with new shells.";
const BACK_OFF: &str = "Nothing comes back: \"Restore layout\" is off, so tabs and names are not restored either.";

/// One instance as Settings > Servers and `boltty-cli instance list` show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerState {
    pub name: String,
    pub profile: Profile,
    pub socket: PathBuf,
    pub running: bool,
    pub pid: Option<u32>,
    /// How many panes it has; 0 when it does not run.
    pub panes: usize,
    /// The build it runs, when it runs.
    pub version: Option<String>,
    /// Whether it runs the installed `boltty-server` file; false is "Another build" with Update. None when it does
    /// not run or did not say.
    pub runs_installed: Option<bool>,
    pub uptime_secs: Option<u64>,
    /// Whether its user unit starts with the login (`systemctl --user is-enabled`).
    pub enabled: bool,
    /// Why it could not be asked (a socket it does not own, a server that does not answer as its owner).
    pub socket_error: Option<String>,
}

/// The profile of instance `name` in `config`: `main` is always Full.
pub fn profile_of(config: &Config, name: &str) -> Profile {
    if name == MAIN {
        return Profile::Full;
    }
    config.instance(name).map_or(Profile::default(), |entry| entry.profile)
}

/// The unit of instance `name`: `boltty-server.service` (or `BOLTTY_UNIT`) for `main`, else
/// `boltty-server@NAME.service`.
pub fn unit_of(name: &str) -> String {
    if name == MAIN { lifecycle::configured_unit() } else { format!("boltty-server@{name}.service") }
}

/// Every instance, `main` first and the others by name, with whether each runs.
pub fn list(config: &Config) -> Vec<ServerState> {
    let mut names: Vec<&str> = config.instances.iter().map(|entry| entry.name.as_str()).collect();
    names.sort_unstable();
    std::iter::once(MAIN).chain(names).map(|name| state(config, name)).collect()
}

/// Instance `name` as it is now.
pub fn state(config: &Config, name: &str) -> ServerState {
    let socket = socket_of(name).unwrap_or_default();
    let mut found = ServerState {
        name: name.to_owned(),
        profile: profile_of(config, name),
        socket: socket.clone(),
        running: false,
        pid: None,
        panes: 0,
        version: None,
        runs_installed: None,
        uptime_secs: None,
        enabled: unit_enabled(&unit_of(name)),
        socket_error: None,
    };
    match running(&socket) {
        Ok(None) => {}
        Ok(Some(server)) => {
            found.running = true;
            found.pid = Some(server.pid);
            found.version = Some(server.version.clone());
            found.uptime_secs = platform::process_seconds(server.pid);
            let installed = crate::programs::server().ok().and_then(|path| platform::file_identity(&path));
            found.runs_installed = server
                .client
                .exchange(3, "hello", &json!({}))
                .ok()
                .and_then(|hello| Some(hello["build"]["executable"].as_str()? == installed.as_deref()?));
            match server.client.tab_ids() {
                Ok(tabs) => found.panes = tabs.len(),
                Err(error) => found.socket_error = Some(error.message),
            }
            server.client.disconnect();
        }
        Err(error) => found.socket_error = Some(error),
    }
    found
}

/// Whether `unit` is enabled for the user's login; false without a user manager.
fn unit_enabled(unit: &str) -> bool {
    platform::systemctl_user(&["is-enabled", unit])
        .is_ok_and(|output| output.status.success() && String::from_utf8_lossy(&output.stdout).trim() == "enabled")
}

/// The settings file the instances are listed in.
fn settings() -> Result<Settings, String> {
    let path = boltty_state::platform::settings_path().ok_or("no settings folder (HOME is not set)")?;
    Settings::open(path)
}

/// Start: starts instance `name` when it does not run, through its unit when that is enabled, else the installed
/// `boltty-server`. Ok(None) when it already ran, else Ok(the version that now runs).
pub fn start(name: &str) -> Result<Option<String>, String> {
    let socket = socket_of(name).map_err(|e| format!("finding the session socket: {e}"))?;
    if let Some(server) = running(&socket)? {
        server.client.disconnect();
        return Ok(None);
    }
    let (client, hello) = lifecycle::start(&socket, None, StartupOverrides::default())?;
    client.disconnect();
    Ok(Some(hello_version(&hello)))
}

/// Stop: stops instance `name` and ends its shells. False when it did not run.
pub fn stop(name: &str) -> Result<bool, String> {
    let socket = socket_of(name).map_err(|e| format!("finding the session socket: {e}"))?;
    let Some(server) = running(&socket)? else {
        return Ok(false);
    };
    lifecycle::stop(server, &socket)?;
    Ok(true)
}

/// Restart: a new server for instance `name` (started when it does not run); gives the version that runs.
pub fn restart(name: &str) -> Result<String, String> {
    let socket = socket_of(name).map_err(|e| format!("finding the session socket: {e}"))?;
    let overrides = StartupOverrides::default();
    let (client, hello) = match running(&socket)? {
        Some(server) => lifecycle::restart(server, &socket, None, overrides)?,
        None => lifecycle::start(&socket, None, overrides)?,
    };
    client.disconnect();
    Ok(hello_version(&hello))
}

/// Reset: ends instance `name`'s shells and starts it afresh; gives the version that runs.
pub fn reset(name: &str) -> Result<String, String> {
    restart(name)
}

/// Update: moves instance `name`'s running server to the build installed now, keeping its shells unless
/// `end_shells`. Ok is the line to print, Err the lines of a refusal or failure.
pub fn update(name: &str, end_shells: bool) -> Result<String, Vec<String>> {
    let socket = socket_of(name).map_err(|e| vec![format!("boltty-cli: finding the session socket: {e}")])?;
    update_socket(&socket, name, end_shells)
}

/// [`update`] for the server at `socket`, which serves instance `name`.
pub fn update_socket(socket: &Path, name: &str, end_shells: bool) -> Result<String, Vec<String>> {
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
        lifecycle::stop(server, socket).map_err(one)?;
        let (client, hello) = lifecycle::start(socket, None, StartupOverrides::default()).map_err(one)?;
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
            let restore = Config::load(None)
                .ok()
                .and_then(|config| config.for_instance(name))
                .is_none_or(|config| config.restore_layout);
            let again = if name == MAIN {
                "boltty-cli update-server --end-shells".to_owned()
            } else {
                format!("boltty-cli --instance {name} update-server --end-shells")
            };
            return Err(vec![
                format!("boltty-cli: {message}"),
                (if restore { BACK_ON } else { BACK_OFF }).to_owned(),
                format!("Nothing was changed. To go ahead: {again}"),
            ]);
        }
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

/// The words of a count: "1 shell", "3 shells".
fn shells(count: usize) -> String {
    format!("{count} shell{}", if count == 1 { "" } else { "s" })
}

/// Add a server: lists instance `name` with `profile` in the settings file. It does not start.
pub fn add(name: &str, profile: Profile) -> Result<(), String> {
    settings()?.add_instance(name, profile)
}

/// Remove…: takes instance `name` out of the settings file and deletes its restore folder and AI conversations; its
/// logs stay (they are the user's record). Refused for `main` and while it runs with panes; a server running
/// without panes is stopped first. The planted fault `remove-takes-logs` deletes the logs too.
pub fn remove(name: &str) -> Result<(), String> {
    if name == MAIN {
        return Err("main cannot be removed".to_owned());
    }
    let mut settings = settings()?;
    if settings.config().instance(name).is_none() {
        return Err(format!("there is no instance named {name}"));
    }
    let now = state(settings.config(), name);
    if now.running && now.panes > 0 {
        return Err(format!("{name} runs with {} panes: stop it first: boltty-cli --instance {name} server stop", now.panes));
    }
    if let Some(error) = now.socket_error {
        return Err(error);
    }
    if now.running {
        stop(name)?;
    }
    settings.remove_instance(name)?;
    if let Some(folder) = boltty_state::restore::folder(&now.socket) {
        remove_folder(&folder)?;
    }
    if let Some(state) = boltty_state::platform::state_folder() {
        remove_folder(&state.join("ai").join(name))?;
        if Faults::from_environment().is("remove-takes-logs") {
            remove_folder(&state.join("logs").join(name))?;
        }
    }
    Ok(())
}

/// Deletes `folder` and what it holds; a link there is removed as a link, never followed.
fn remove_folder(folder: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", folder.display())),
        Ok(meta) if meta.is_dir() => {
            std::fs::remove_dir_all(folder).map_err(|error| format!("removing {}: {error}", folder.display()))
        }
        Ok(_) => std::fs::remove_file(folder).map_err(|error| format!("removing {}: {error}", folder.display())),
    }
}

/// How a profile change reached the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileApplied {
    /// The running server switched now.
    Now,
    /// The server does not run, or cannot switch while it runs: it takes the profile at its next start.
    NextStart,
}

/// The profile control: writes instance `name`'s profile to the settings file and, when it runs, asks the server to
/// switch. Refused for `main`, which is always Full.
pub fn set_profile(name: &str, profile: Profile) -> Result<ProfileApplied, String> {
    if name == MAIN {
        return Err("main is always a Full server".to_owned());
    }
    settings()?.set_instance(name, "profile", Some(json!(profile.name())))?;
    let socket = socket_of(name).map_err(|e| format!("finding the session socket: {e}"))?;
    let Some(server) = running(&socket)? else {
        return Ok(ProfileApplied::NextStart);
    };
    let reply = server.client.exchange(3, "profile_set", &json!({"profile": profile.name()}));
    server.client.disconnect();
    match reply {
        Ok(_) => Ok(ProfileApplied::Now),
        Err(error) if error.code == "permission_denied" => Err(error.message),
        // A server from before profiles does not know the request: it reads the file at its next start.
        Err(_) => Ok(ProfileApplied::NextStart),
    }
}

/// Start with login: enables or disables instance `name`'s user unit.
pub fn set_start_with_login(name: &str, on: bool) -> Result<(), String> {
    let unit = unit_of(name);
    let verb = if on { "enable" } else { "disable" };
    let output = platform::systemctl_user(&[verb, &unit])
        .map_err(|e| format!("no systemd user manager to {verb} {unit}: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!("systemctl --user {verb} {unit} failed: {}", String::from_utf8_lossy(&output.stderr).trim()))
}
