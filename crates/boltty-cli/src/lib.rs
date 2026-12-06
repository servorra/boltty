//! Boltty's commands. Each takes the arguments after its name and prints what the user or an agent reads.

pub mod agent_cli;
pub mod attach;
pub mod colours;
pub mod history_cli;
pub mod hook;
pub mod logo;
pub mod mcp;
pub mod connect;
pub mod server_command;
pub mod sessions;
mod sessions_pane;
pub mod update_command;
pub mod tui;

use boltty_client::{agent_launch, faults, session};
use boltty_state::{config, platform, settings, terminal_schemes};
