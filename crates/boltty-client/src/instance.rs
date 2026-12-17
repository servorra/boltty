//! Which session server a program talks to, the same way in `boltty`, `boltty-cli` and `boltty-server`:
//!
//! 1. `--socket PATH` (gates and old scripts),
//! 2. else `--instance NAME`,
//! 3. else `BOLTTY_SOCKET`, which a server sets in its own panes,
//! 4. else `main`, the default server at `$XDG_RUNTIME_DIR/boltty/server.sock`.
//!
//! Instance `NAME` other than `main` lives at `instance-NAME.sock` in the same private folder, and must be listed in
//! the settings file first (`boltty-cli instance new NAME`). `BOLTTY_INSTANCE`, which a server also sets in its panes,
//! is for scripts and prompts to read and is never an input here, so a user's own `export` cannot send a command to
//! another server.

use std::{
    fmt, io,
    path::{Path, PathBuf},
};

use boltty_core::platform;
use boltty_state::config::Config;
pub use boltty_state::instances::{MAIN, NAME_RULE, valid_name};

use crate::faults::Faults;

/// What a program says when it is given both flags.
pub const BOTH_FLAGS: &str = "give --socket or --instance, not both";

/// A server chosen by [`resolve`]: its socket, and the instance name it serves (`main` for the default socket and
/// for a socket that names no instance).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub socket: PathBuf,
    pub name: String,
}

/// Why no server could be chosen. [`code`](Self::code) is the exit status a command ends with: 2 for a usage error
/// (an invalid name, both flags), 1 for an instance the settings file does not list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstanceError {
    code: u8,
    message: String,
}

impl InstanceError {
    fn usage(message: impl Into<String>) -> Self {
        Self { code: 2, message: message.into() }
    }

    fn failed(message: impl Into<String>) -> Self {
        Self { code: 1, message: message.into() }
    }

    /// The exit status for this error.
    pub fn code(&self) -> u8 {
        self.code
    }

    /// The sentence to print after the program's name.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for InstanceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// The socket of instance `name`: the default socket for `main`, `instance-NAME.sock` beside it for any other.
/// The planted fault `instance-socket-shared` gives every instance the default socket, `main-moved` gives `main`
/// `instance-main.sock`.
pub fn socket_of(name: &str) -> io::Result<PathBuf> {
    let faults = Faults::from_environment();
    let main = platform::default_socket()?;
    if faults.is("instance-socket-shared") || (name == MAIN && !faults.is("main-moved")) {
        return Ok(main);
    }
    Ok(main.with_file_name(format!("instance-{name}.sock")))
}

/// The instance a socket's file name says it serves: `main` for `server.sock`, NAME for `instance-NAME.sock`, None
/// for any other name.
pub fn name_of_socket(socket: &Path) -> Option<String> {
    let file = socket.file_name()?.to_str()?;
    if file == "server.sock" {
        return Some(MAIN.to_owned());
    }
    let name = file.strip_prefix("instance-")?.strip_suffix(".sock")?;
    valid_name(name).then(|| name.to_owned())
}

/// Checks the instance name `name`. The planted fault `name-unchecked` takes any name.
pub fn check_name(name: &str) -> Result<(), InstanceError> {
    if valid_name(name) || Faults::from_environment().is("name-unchecked") {
        return Ok(());
    }
    Err(InstanceError::usage(NAME_RULE))
}

/// The server to talk to, from the program's `--socket` and `--instance` and the environment, with the settings at
/// their usual place. See [`resolve_configured`].
pub fn resolve(socket: Option<PathBuf>, instance: Option<&str>) -> Result<Resolved, InstanceError> {
    resolve_configured(socket, instance, None)
}

/// The server to talk to: `socket`, else instance `instance`, else the pane's own server (`BOLTTY_SOCKET`), else
/// `main`. An instance other than `main` must be listed in the settings file at `config` (the usual place when
/// None). The planted fault `env-instance-read` reads `BOLTTY_INSTANCE` before `BOLTTY_SOCKET`.
pub fn resolve_configured(
    socket: Option<PathBuf>,
    instance: Option<&str>,
    config: Option<&Path>,
) -> Result<Resolved, InstanceError> {
    if socket.is_some() && instance.is_some() {
        return Err(InstanceError::usage(BOTH_FLAGS));
    }
    if let Some(socket) = socket {
        let name = name_of_socket(&socket).unwrap_or_else(|| MAIN.to_owned());
        return Ok(Resolved { socket, name });
    }
    let environment = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    let named = instance.map(str::to_owned).or_else(|| {
        Faults::from_environment()
            .is("env-instance-read")
            .then(|| environment("BOLTTY_INSTANCE").and_then(|value| value.into_string().ok()))
            .flatten()
    });
    if let Some(name) = named {
        check_name(&name)?;
        if name != MAIN {
            let settings = Config::load(config).map_err(InstanceError::failed)?;
            if !settings.knows_instance(&name) {
                return Err(InstanceError::failed(format!(
                    "there is no instance named {name}: add it with boltty-cli instance new {name}"
                )));
            }
        }
        let socket = socket_of(&name)
            .map_err(|error| InstanceError::failed(format!("finding the session socket: {error}")))?;
        return Ok(Resolved { socket, name });
    }
    if let Some(socket) = environment("BOLTTY_SOCKET").map(PathBuf::from) {
        let name = name_of_socket(&socket).unwrap_or_else(|| MAIN.to_owned());
        return Ok(Resolved { socket, name });
    }
    let socket =
        socket_of(MAIN).map_err(|error| InstanceError::failed(format!("finding the session socket: {error}")))?;
    Ok(Resolved { socket, name: MAIN.to_owned() })
}

/// Takes `--instance NAME` out of `args`, anywhere before a `--`, as every command accepts it before or after its
/// own word. Returns the name given last, or an error when `--instance` has no value.
pub fn take_instance_flag(args: &mut Vec<String>) -> Result<Option<String>, InstanceError> {
    let mut end = args.iter().position(|arg| arg == "--").unwrap_or(args.len());
    let mut found = None;
    let mut index = 0;
    while index < end {
        if args[index] == "--instance" {
            if index + 1 >= end {
                return Err(InstanceError::usage("--instance needs a name"));
            }
            found = Some(args[index + 1].clone());
            args.drain(index..index + 2);
            end -= 2;
        } else if let Some(name) = args[index].strip_prefix("--instance=") {
            found = Some(name.to_owned());
            args.remove(index);
            end -= 1;
        } else {
            index += 1;
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socket_names_give_their_instance() {
        assert_eq!(name_of_socket(Path::new("/run/user/1/boltty/server.sock")).as_deref(), Some("main"));
        assert_eq!(name_of_socket(Path::new("/r/instance-agents.sock")).as_deref(), Some("agents"));
        assert_eq!(name_of_socket(Path::new("/r/instance-Bad.sock")), None);
        assert_eq!(name_of_socket(Path::new("/r/del.sock")), None);
    }

    #[test]
    fn the_flag_is_taken_before_and_after_the_command_but_not_after_dashes() {
        let mut args: Vec<String> = ["ls", "--instance", "work"].map(str::to_owned).to_vec();
        assert_eq!(take_instance_flag(&mut args).unwrap().as_deref(), Some("work"));
        assert_eq!(args, ["ls"]);
        let mut args: Vec<String> = ["--instance=w", "new", "--", "x", "--instance", "y"].map(str::to_owned).to_vec();
        assert_eq!(take_instance_flag(&mut args).unwrap().as_deref(), Some("w"));
        assert_eq!(args, ["new", "--", "x", "--instance", "y"]);
        let mut args: Vec<String> = ["ls", "--instance"].map(str::to_owned).to_vec();
        assert_eq!(take_instance_flag(&mut args).unwrap_err().code(), 2);
    }
}
