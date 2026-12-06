//! Where Boltty's programs are: next to the one that is running, never looked up through PATH, so a program starts
//! the others of its own build.

use std::{
    io,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

static SEPARATE: AtomicBool = AtomicBool::new(false);

/// Says that the running program holds one part of Boltty only, so the others are the programs beside it. A program
/// that still holds every part does not call this and starts its own executable.
pub fn separate() {
    SEPARATE.store(true, Ordering::Relaxed);
}

/// The session server.
pub fn server() -> io::Result<PathBuf> {
    find("boltty-server")
}

/// The window.
pub fn window() -> io::Result<PathBuf> {
    find("boltty")
}

/// The commands.
pub fn cli() -> io::Result<PathBuf> {
    find("boltty-cli")
}

fn find(name: &str) -> io::Result<PathBuf> {
    let own = std::env::current_exe()?;
    if !SEPARATE.load(Ordering::Relaxed) {
        return Ok(own);
    }
    // After an upgrade the own path reads "... (deleted)", but its folder still holds the programs.
    let program = own.with_file_name(name);
    if !program.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} is not installed", program.display()),
        ));
    }
    Ok(program)
}
