//! Boltty's commands. Each takes the arguments after its name and prints what the user or an agent reads.

pub mod agent_cli;
pub mod attach;
pub mod colours;
pub mod history_cli;
pub mod hook;
pub mod logo;
pub mod mcp;
pub mod connect;
pub mod run;
pub mod server_command;
pub mod sessions;
mod sessions_pane;
pub mod update_command;
pub mod tui;
pub mod instance_cli;
pub mod windows;

use std::{path::PathBuf, sync::OnceLock};

/// The `--instance NAME` the command line gave, before or after the command word (taken out by `main`).
static INSTANCE: OnceLock<Option<String>> = OnceLock::new();

/// Records the `--instance` of this run. The first call wins.
pub fn set_instance(name: Option<String>) {
    let _ = INSTANCE.set(name);
}

/// The `--instance` of this run, if one was given.
pub fn instance() -> Option<&'static str> {
    INSTANCE.get().and_then(|name| name.as_deref())
}

/// The socket of the session server a command talks to: its own `--socket`, else this run's `--instance`, else the
/// pane's own server (`BOLTTY_SOCKET`), else `main` (`boltty_client::instance::resolve`). The error is the sentence
/// to print.
pub fn server_socket(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    boltty_client::instance::resolve(explicit, instance()).map(|resolved| resolved.socket).map_err(|error| error.message().to_owned())
}

use boltty_client::{agent_launch, faults, session};
use boltty_state::{config, platform, settings, terminal_schemes};
