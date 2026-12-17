//! The name of the session server instance this process serves: `main` for the default server, else the name given
//! with `--instance` (or read back from an `instance-NAME.sock` socket). It names the server in its hello, tags the
//! commands it saves in the shared history, and picks the folder of its AI conversations.

use std::sync::OnceLock;

static NAME: OnceLock<String> = OnceLock::new();

/// The name of the default instance.
pub const MAIN: &str = "main";

/// Sets this process's instance name, before the server starts. The first call wins.
pub fn set_name(name: &str) {
    let _ = NAME.set(name.to_owned());
}

/// This process's instance name: `main` unless [`set_name`] gave another.
pub fn name() -> &'static str {
    NAME.get().map_or(MAIN, String::as_str)
}

/// Whether this process serves `main`.
pub fn is_main() -> bool {
    name() == MAIN
}
