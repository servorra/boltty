//! The shell integration Boltty ships for bash and zsh: OSC 133 prompt marks (A, B, C, D) and
//! OSC 7 folder reports, so blocks and the window's command input work without user setup. fish
//! writes its own marks; for it Boltty adds only what the command input needs to know of Ctrl+R.
//! The user's own rc file is read first. In the command input's editor mode the shell's own
//! prompt is not printed (the block meta line replaces it); in classic mode it is, marks only.
//! The mode is a file per pane the shell tests at every prompt, so a change applies at the next one. Every pane
//! follows the config's mode unless it was given one of its own (a window's Classic pane).
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

const BASH: &str = include_str!("shell/boltty.bash");
const ZSH: &str = include_str!("shell/boltty.zsh");
const ZSHENV: &str = include_str!("shell/zshenv");
const ZSHRC: &str = include_str!("shell/zshrc");
const FISH: &str = include_str!("shell/boltty.fish");

static EDITOR: AtomicBool = AtomicBool::new(true);
static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
static PANES: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// The panes given a mode of their own (a Classic pane, or an editor pane while every pane is classic), by mode-file
/// name: true for editor mode.
static OWN_MODE: Mutex<BTreeMap<String, bool>> = Mutex::new(BTreeMap::new());
/// The shared lock this server holds on its scripts folder's `.in-use` file while it runs, so another server's
/// cleanup leaves the folder alone.
static IN_USE: OnceLock<Option<std::fs::File>> = OnceLock::new();
/// Set by the gates' planted fault `shell-cleanup-ignores-use`: the cleanup removes folders that are in use too.
static CLEANUP_IGNORES_USE: AtomicBool = AtomicBool::new(false);

/// The gates' planted fault for the scripts folders' cleanup (see the window's `control_record.rs`): from now on it
/// removes the folders of other versions even while they are in use. Never called outside a gate.
pub fn plant_cleanup_ignores_use() {
    CLEANUP_IGNORES_USE.store(true, Ordering::Release);
}

/// Where the scripts live: `$XDG_RUNTIME_DIR/boltty/shell-<version>-<uid>`, else the temporary folder. Only the
/// session server starts shells, so only it gets here: it marks its own folder as in use and removes the folders
/// of other versions that nothing uses any more.
fn dir() -> Option<&'static Path> {
    DIR.get_or_init(|| {
        let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_absolute())
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join("boltty").join(format!("shell-{}-{}", env!("CARGO_PKG_VERSION"), uid()));
        install(&dir).ok()?;
        IN_USE.get_or_init(|| crate::platform::hold_shared_lock(&dir.join(".in-use")).ok());
        if let Some(parent) = dir.parent() {
            remove_unused(parent, &dir);
        }
        Some(dir)
    }).as_deref()
}

/// Removes the scripts folders of other Boltty versions in `parent` that nothing uses: only folders (not links)
/// of this user named exactly `shell-<version>-<uid>`, never `own`, and none that is in use. A folder is in use when
/// another server holds its `.in-use` lock, or when a process of this user has it as `BOLTTY_SHELL_DIR`: the shells
/// of servers from before the lock read their folder at every prompt. Whatever cannot be read is left alone.
fn remove_unused(parent: &Path, own: &Path) {
    use std::os::unix::fs::MetadataExt;
    let Ok(entries) = std::fs::read_dir(parent) else { return; };
    let suffix = format!("-{}", uid());
    let used: BTreeSet<PathBuf> = crate::platform::environment_values("BOLTTY_SHELL_DIR")
        .into_iter()
        .map(PathBuf::from)
        .collect();
    for entry in entries.flatten() {
        let path = entry.path();
        if path == own || !entry.file_name().to_str().is_some_and(|name| is_scripts_folder(name, &suffix)) {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue; };
        let in_use = used.contains(&path) || crate::platform::lock_is_held(&path.join(".in-use"));
        if !meta.is_dir() || meta.uid() != uid() || (in_use && !CLEANUP_IGNORES_USE.load(Ordering::Acquire)) {
            continue;
        }
        // remove_dir_all does not follow links inside the folder.
        let _ = std::fs::remove_dir_all(&path);
    }
}

/// Whether `name` is a scripts folder's name for this user: `shell-` and a package version (three numbers, maybe a
/// pre-release such as `-dev.11`), then `suffix` (`-<uid>`).
fn is_scripts_folder(name: &str, suffix: &str) -> bool {
    let Some(version) = name.strip_prefix("shell-").and_then(|rest| rest.strip_suffix(suffix)) else {
        return false;
    };
    let (release, pre) = match version.split_once('-') {
        Some((release, pre)) => (release, Some(pre)),
        None => (version, None),
    };
    let numbers = release.split('.').collect::<Vec<_>>();
    numbers.len() == 3
        && numbers.iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && pre.is_none_or(|pre| {
            pre.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
        })
}
fn uid() -> u32 {
    // SAFETY: getuid has no preconditions and cannot fail.
    unsafe { libc::getuid() }
}
fn install(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir.join("zsh"))?;
    for path in [dir.to_owned(), dir.join("zsh")] {
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    }
    for (name, text) in [
        ("boltty.bash", BASH),
        ("boltty.zsh", ZSH),
        ("boltty.fish", FISH),
        ("zsh/.zshenv", ZSHENV),
        ("zsh/.zshrc", ZSHRC),
    ] {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text) {
            let tmp = dir.join(format!(".{}.{}", name.replace('/', "_"), std::process::id()));
            std::fs::write(&tmp, text)?;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
            std::fs::rename(&tmp, &path)?;
        }
    }
    Ok(())
}
/// The pane's name in the mode file: the server's process ID and the tab, so two servers never share one.
fn pane_key(tab_id: &str) -> String { format!("{}-{tab_id}", std::process::id()) }
fn write_mode(dir: &Path, key: &str, editor: bool) {
    let path = dir.join(format!("mode-{key}"));
    if editor { let _ = std::fs::write(path, b"editor\n"); } else { let _ = std::fs::remove_file(path); }
}

/// The program that draws Boltty's logo in a terminal (`PROGRAM +logo --then COMMAND...`), set once by the window's
/// binary when it runs as the session server. A server started by a binary without the logo has none, and then offers
/// no first-start logo.
static LOGO_PROGRAM: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Names the program that draws the logo for first-start tabs (the first call wins).
pub fn set_logo_program(program: std::path::PathBuf) {
    let _ = LOGO_PROGRAM.set(program);
}

/// The program that draws the logo, if this server has one.
pub fn logo_program() -> Option<&'static Path> {
    LOGO_PROGRAM.get().map(std::path::PathBuf::as_path)
}

/// The user's own shell, which a new pane runs: `$SHELL`, else `/bin/sh`.
pub(crate) fn users_shell() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|shell| Path::new(shell).is_absolute() && Path::new(shell).is_file())
        .unwrap_or_else(|| "/bin/sh".into())
}

/// Whether `argv` is `shell`, the user's own, as a pane starts it: alone or with what [`integrate`] adds, and also while
/// the logo still draws before it.
pub(crate) fn starts_shell(argv: &[String], shell: &str) -> bool {
    let words: Vec<&str> = argv.iter().map(String::as_str).collect();
    let words = match words.as_slice() {
        [_, "+logo", "--then", rest @ ..] => rest,
        all => all,
    };
    words.first() == Some(&shell)
        && matches!(words[1..], [] | ["-i"] | ["--init-file", _, "-i"] | ["--init-command", _])
}

/// A shell's argv with the integration, and the extra environment it needs.
pub(crate) type Integration = (Vec<String>, Vec<(String, String)>);
/// The argv and extra environment that start `argv` (a lone bash, zsh or fish) with the integration,
/// or None to start it as given.
pub(crate) fn integrate(argv: &[String], tab_id: &str) -> Option<Integration> {
    let [shell] = argv else { return None; };
    let name = Path::new(shell).file_name()?.to_str()?;
    // Only bash, zsh and fish are integrated, so only they need the scripts folder; making it also removes other
    // versions' folders, which a tab running some other program has no business doing.
    if !matches!(name, "bash" | "zsh" | "fish") && !crate::faults::shell_dir_any_program() {
        return None;
    }
    let dir = dir()?;
    let dir_text = dir.to_str()?.to_owned();
    let key = pane_key(tab_id);
    let mut env = vec![("BOLTTY_SHELL_DIR".to_owned(), dir_text.clone()), ("BOLTTY_TAB".to_owned(), key.clone())];
    let argv = match name {
        "bash" => vec![shell.clone(), "--init-file".into(), format!("{dir_text}/boltty.bash"), "-i".into()],
        "zsh" => {
            if let Some(user) = std::env::var_os("ZDOTDIR").and_then(|v| v.into_string().ok()) {
                env.push(("BOLTTY_USER_ZDOTDIR".into(), user));
            }
            env.push(("ZDOTDIR".into(), format!("{dir_text}/zsh")));
            vec![shell.clone(), "-i".into()]
        }
        // After the user's config files, so a Ctrl+R binding of theirs is already there at the first prompt.
        // The planted fault `history-fish-unreported` leaves fish without it, so it never says its Ctrl+R is fish's own.
        "fish" if crate::faults::planted("history-fish-unreported") => return None,
        "fish" => {
            let script = crate::shell_quote::quote(crate::shell_quote::Rules::Fish, &format!("{dir_text}/boltty.fish"));
            vec![shell.clone(), "--init-command".into(), format!("source {script}")]
        }
        _ => return None,
    };
    write_mode(dir, &key, mode_of(&key));
    PANES.lock().ok()?.insert(key);
    Some((argv, env))
}
/// Forget a closed pane's mode file and its own mode.
pub(crate) fn forget(tab_id: &str) {
    let key = pane_key(tab_id);
    if let Ok(mut own) = OWN_MODE.lock() { own.remove(&key); }
    if PANES.lock().is_ok_and(|mut panes| panes.remove(&key))
        && let Some(dir) = DIR.get().and_then(|d| d.as_deref()) { write_mode(dir, &key, false); }
}
/// Whether the pane named `key` runs in editor mode: its own mode when one was set, else every pane's.
fn mode_of(key: &str) -> bool {
    OWN_MODE.lock().ok().and_then(|own| own.get(key).copied()).unwrap_or_else(|| EDITOR.load(Ordering::Acquire))
}
/// Editor mode (no shell prompt) or classic mode (the shell's own prompt) for every pane, now and later; a pane given
/// its own mode keeps it.
pub fn set_editor(editor: bool) {
    if EDITOR.swap(editor, Ordering::AcqRel) == editor { return; }
    let Some(dir) = DIR.get().and_then(|d| d.as_deref()) else { return; };
    if let Ok(panes) = PANES.lock() {
        for key in panes.iter() { write_mode(dir, key, mode_of(key)); }
    }
}
/// Gives pane `tab_id` its own mode, editor or classic, whatever every pane's mode is or becomes: its shell follows
/// from its next prompt on, and a shell started in it later starts in that mode.
pub fn set_pane_editor(tab_id: &str, editor: bool) {
    let key = pane_key(tab_id);
    if let Ok(mut own) = OWN_MODE.lock() { own.insert(key.clone(), editor); }
    if PANES.lock().is_ok_and(|panes| panes.contains(&key))
        && let Some(dir) = DIR.get().and_then(|d| d.as_deref()) { write_mode(dir, &key, editor); }
}
/// Pane `tab_id`'s mode: whether it runs in editor mode, and whether that is its own (set by [`set_pane_editor`]) rather
/// than every pane's.
pub fn pane_editor(tab_id: &str) -> (bool, bool) {
    let key = pane_key(tab_id);
    let own = OWN_MODE.lock().ok().and_then(|own| own.get(&key).copied());
    (own.unwrap_or_else(|| EDITOR.load(Ordering::Acquire)), own.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_shell_is_known_by_how_a_pane_starts_it() {
        let starts = |argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
            starts_shell(&argv, "/bin/bash")
        };
        for own in [
            &["/bin/bash"][..],
            &["/bin/bash", "-i"],
            &["/bin/bash", "--init-file", "/x/boltty.bash", "-i"],
            &["/bin/bash", "--init-command", "source /x/boltty.fish"],
            &["/bin/boltty", "+logo", "--then", "/bin/bash", "-i"],
        ] {
            assert!(starts(own), "{own:?}");
        }
        for other in [
            &[][..],
            &["bash"],
            &["/bin/zsh", "-i"],
            &["/bin/bash", "-c", "x"],
            &["/bin/bash", "run.sh"],
            &["/bin/bash", "-i", "-c", "x"],
            &["/bin/boltty", "+logo"],
        ] {
            assert!(!starts(other), "{other:?}");
        }
    }

    #[test]
    fn only_scripts_folder_names_of_this_user_are_cleanup_candidates() {
        let suffix = "-1000";
        for name in ["shell-1.8.0-1000", "shell-1.8.0-dev.11-1000", "shell-0.0.1-1000", "shell-10.20.30-rc.1-1000"] {
            assert!(is_scripts_folder(name, suffix), "{name} should be a candidate");
        }
        for name in [
            "shell-1.8.0-1001",
            "shell-1.8.0",
            "shell-notes",
            "shell-1.8-1000",
            "shell-1.8.0.1-1000",
            "shell-1.8.0--1000",
            "shell-1.8.0-dev..1-1000",
            "shell-a.b.c-1000",
            "server.sock",
            "xshell-1.8.0-1000",
        ] {
            assert!(!is_scripts_folder(name, suffix), "{name} should not be a candidate");
        }
    }
}
