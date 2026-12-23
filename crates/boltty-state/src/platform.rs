//! Desktop lookups stay behind this boundary; config and state code is platform-neutral. The window toolkit's own
//! lookups (the system's light or dark preference) live with each window.
use std::path::{Path, PathBuf};

/// Ask the desktop's file association to open a settings file without a shell.
pub fn open_settings_file(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "linux")] {
        let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
        let mut command = std::process::Command::new("xdg-open");
        command
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        boltty_core::platform::restore_open_files(&mut command);
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        std::thread::spawn(move || { let _ = child.wait(); });
        Ok(())
    }
    #[cfg(not(target_os = "linux"))] { let _ = path; Err("Opening settings is not implemented on this platform".into()) }
}

/// Open an untrusted theme path without following a final symlink or blocking
/// on a FIFO. The caller checks the opened descriptor is a regular file.
pub fn open_theme_document(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    #[cfg(target_os = "linux")] {
        use std::os::unix::fs::OpenOptionsExt;
        // O_NOFOLLOW | O_NONBLOCK from libc (the raw values differ on ARM64),
        // kept behind the platform boundary.
        std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path)
    }
    #[cfg(not(target_os = "linux"))] {
        let _ = path;
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "safe theme reads are not implemented on this platform"))
    }
}

pub fn private_file(options: &mut std::fs::OpenOptions) {
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))] let _ = options;
}

#[cfg(target_os = "linux")]
pub fn settings_path() -> Option<PathBuf> {
    linux::settings_path()
}
/// The folder of per-user state shared by windows on this machine (`$XDG_STATE_HOME/boltty`), never an SSH host
/// path.
#[cfg(target_os = "linux")]
pub fn state_folder() -> Option<PathBuf> { linux::state_folder() }
#[cfg(not(target_os = "linux"))]
pub fn state_folder() -> Option<PathBuf> { None }

#[cfg(target_os = "linux")]
mod linux {
    use super::PathBuf;
    pub fn state_folder() -> Option<PathBuf> {
        std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty())
                .map(|home| PathBuf::from(home).join(".local/state")))
            .map(|base| base.join("boltty"))
    }
    pub fn settings_path() -> Option<PathBuf> {
        std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty())
                .map(|home| PathBuf::from(home).join(".config")))
            .map(|base| base.join("boltty/config.xml"))
    }
}

// Other desktop ports must supply their usual settings location here.
#[cfg(not(target_os = "linux"))]
pub fn settings_path() -> Option<PathBuf> { None }

/// Whether a path is a regular file someone may execute (agent tools on PATH).
pub fn is_executable(path: &std::path::Path) -> bool {
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        path.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))] { path.is_file() }
}

/// Start `program` detached (a window for `boltty agent`), with its own process group so
/// the caller's terminal signals do not reach it.
pub fn spawn_detached(program: &Path, args: &[std::ffi::OsString]) -> std::io::Result<()> {
    let mut command = std::process::Command::new(program);
    command.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(target_os = "linux")]
    boltty_core::platform::restore_open_files(&mut command);
    #[cfg(unix)] { use std::os::unix::process::CommandExt; command.process_group(0); }
    let mut child = command.spawn()?;
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

/// GNOME's cursor blink setting (org.gnome.desktop.interface cursor-blink,
/// cursor-blink-time in ms, cursor-blink-timeout in s), when gsettings can read it.
pub fn gnome_cursor_blink() -> Option<(bool, u32, u32)> {
    #[cfg(target_os = "linux")] {
        let get = |key: &str| -> Option<String> {
            let mut command = std::process::Command::new("gsettings");
            command
                .args(["get", "org.gnome.desktop.interface", key])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            boltty_core::platform::restore_open_files(&mut command);
            let out = command.output().ok()?;
            out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        };
        let number = |text: String| text.rsplit(' ').next()?.parse::<u32>().ok();
        let blink = match get("cursor-blink")?.as_str() { "true" => true, "false" => false, _ => return None };
        Some((blink, get("cursor-blink-time").and_then(number)?, get("cursor-blink-timeout").and_then(number)?))
    }
    #[cfg(not(target_os = "linux"))] { None }
}

/// Runs `command` (its stdin, stdout and stderr are set here) and returns what it printed, or None when it could not
/// start, failed, or took longer than `limit`. A command still running at the limit is killed with everything it
/// started (it runs in a session and process group of its own), so a slow shell completion never outlives the key press.
pub fn output_within(mut command: std::process::Command, limit: std::time::Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::process::Stdio;
    // A session of its own: no controlling terminal (an interactive bash in a background group of the window's
    // terminal would stop for job control), and one process group to kill at the limit.
    #[cfg(target_os = "linux")]
    // SAFETY: setsid is async-signal-safe and the closure touches nothing else between fork and exec.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut command, || {
            boltty_core::platform::restore_open_files_in_child();
            if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
        });
    }
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = stdout.read_to_end(&mut out);
        out
    });
    let deadline = std::time::Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(5)),
            _ => break None,
        }
    };
    if status.is_none() {
        #[cfg(target_os = "linux")]
        if let Ok(pid) = i32::try_from(child.id()) {
            // SAFETY: kill only sends a signal; the negative pid names the child's own process group.
            unsafe { libc::kill(-pid, libc::SIGKILL) };
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    let out = reader.join().ok()?;
    status.filter(std::process::ExitStatus::success).map(|_| out)
}
