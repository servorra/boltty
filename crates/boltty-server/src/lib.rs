//! The session server: the process that owns the shells, their screens and history. Windows and commands are its
//! clients over a local socket.

use std::{
    io,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    thread,
    time::Duration,
};

use boltty_client::{faults::Faults, programs};
use boltty_core::{Engine, platform};
use boltty_state::{config, layout_store::Owner, settings};

/// Runs the session server on `socket` as the program does for `--server`: the planted faults of a gate build, then
/// what the panes' programs are told (BOLTTY_SOCKET, the program that draws the logo), then the server itself.
pub fn serve(
    socket: &Path,
    config_path: Option<&Path>,
    flags: config::StartupOverrides,
) -> Result<(), String> {
    let faults = Faults::from_environment();
    // The planted fault makes the server need a display, which a server of a machine without one never has.
    if faults.is("server-needs-display")
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        return Err("cannot open a display".to_owned());
    }
    // The server's own planted faults (images, notifications read in boltty-core) come from the same variable.
    #[cfg(feature = "control-faults")]
    if let Ok(name) = std::env::var("BOLTTY_CONTROL_FAULT") {
        boltty_core::faults::plant(&name);
    }
    // The program that draws Boltty's logo (`+logo`), so the server can start a first-start tab with it.
    if let Ok(program) = programs::cli() {
        boltty_core::shell::set_logo_program(program);
    }
    // The planted resize fault: the shells this server starts repaint their prompt after a resize, on top of the
    // grid's own reflow, as fish did before `fish_handle_reflow=0` was passed to it.
    if faults.is("resize-junk") {
        // SAFETY: nothing else runs yet in this process (the server starts its threads below), so no other
        // thread reads the environment while it changes.
        unsafe { std::env::set_var("fish_handle_reflow", "1") };
    }
    if faults.is("shell-cleanup-ignores-use") {
        boltty_core::shell::plant_cleanup_ignores_use();
    }
    // Programs in the panes find this server through BOLTTY_SOCKET (`boltty hook ask` does), also when it runs on a
    // socket other than the default one.
    // SAFETY: nothing else runs yet in this process (the server starts its threads below), so no other thread
    // reads the environment while it changes.
    unsafe { std::env::set_var("BOLTTY_SOCKET", socket) };
    run_server_configured(socket, config_path, flags)
}

pub fn run_server(socket: &Path) -> Result<(), String> {
    run_server_configured(socket, None, config::StartupOverrides::default())
}
pub fn run_server_configured(socket: &Path, config_path: Option<&Path>, flags: config::StartupOverrides) -> Result<(), String> {
    // Before anything is created or bound: a /proc of another pid namespace makes every owner check read the wrong
    // processes, so such a server does not start.
    platform::check_proc_namespace()?;
    let mut config = config::Config::load(config_path)?;
    flags.apply(&mut config);
    let settings_path = config_path.map(Path::to_owned).or_else(boltty_state::platform::settings_path);
    let mut settings = settings_path.map(settings::Settings::open).transpose()?;
    if let Some(settings) = &settings {
        config.post_ai = settings.config().post_ai;
        flags.apply(&mut config);
    }
    let lock = platform::ServerLock::acquire(socket).map_err(|e| {
        if e.kind() == io::ErrorKind::WouldBlock {
            format!(
                "cannot lock session server for {}: another session server for it is starting or running \
                 ({}.lock is held)",
                socket.display(),
                socket.display()
            )
        } else {
            format!("cannot lock session server for {}: {e}", socket.display())
        }
    })?;
    let token = platform::owner_token(socket, true)
        .map_err(|_| "cannot load owner capability".to_string())?;
    // Programs that leave their panes stay the server's descendants, so they never pass as the owner.
    platform::adopt_orphans().map_err(|e| format!("cannot adopt the panes' orphans: {e}"))?;
    platform::install_shutdown_signals()
        .map_err(|e| format!("cannot install shutdown signals: {e}"))?;
    struct Shutdown(Engine);
    impl Drop for Shutdown {
        fn drop(&mut self) {
            self.0.shutdown();
        }
    }
    let engine = Shutdown(Engine::new());
    engine.0.configure_post_ai(config.post_ai, flags.post_ai);
    let editor = move |config: &config::Config| flags.editor_mode(config);
    boltty_core::shell::set_editor(settings.as_ref().map_or_else(|| editor(&config), |s| editor(s.config())));
    let history_settings = settings.as_ref().map_or_else(|| config.history_settings(), |s| s.config().history_settings());
    let notices = engine.0.clone();
    engine.0.set_history(boltty_core::history::History::start(platform::history_path(), history_settings,
        Box::new(move |message| notices.notice(&message))));
    let current = |settings: &Option<settings::Settings>| settings.as_ref().map_or(&config, |s| s.config()).clone();
    engine.0.configure_sessions(current(&settings).sessions);
    // A server keeps its own layout, so its sessions come back after a restart also when no window saved them; a
    // window that starts it then finds the tabs already there and restores nothing again.
    let layout_file = boltty_state::layout_store::default_path().filter(|_| current(&settings).restore_layout);
    let restore_file = layout_file.clone();
    // Nothing is saved before the saved layout has been read back, so an empty start never overwrites it.
    let restored = Arc::new(AtomicBool::new(false));
    let monitor_restored = restored.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let monitor_stop = stop.clone();
    let monitor_engine = engine.0.clone();
    let monitor = thread::spawn(move || {
        let mut saved = (None, std::time::Instant::now());
        while !monitor_stop.load(std::sync::atomic::Ordering::Acquire) {
            if let Some(settings) = &mut settings {
                match settings.reload() {
                    Ok(true) => {
                        monitor_engine.configure_sessions(settings.config().sessions);
                        monitor_engine.set_post_ai(settings.config().post_ai);
                        boltty_core::shell::set_editor(editor(settings.config()));
                        if let Some(history) = monitor_engine.history() { history.configure(settings.config().history_settings()); }
                    }
                    Err(error) => eprintln!("boltty: {error}"),
                    _ => (),
                }
            }
            // The layout is saved when the workspace changed, and every 10 s for folders the shells moved to.
            let restore = settings.as_ref().is_none_or(|s| s.config().restore_layout);
            let ready = monitor_restored.load(std::sync::atomic::Ordering::Acquire);
            if let Some(path) = layout_file.as_ref().filter(|_| restore && ready) {
                let revision = Owner::workspace_get(&monitor_engine).ok().map(|w| w.revision);
                if revision.is_some()
                    && (revision != saved.0 || saved.1.elapsed() >= Duration::from_secs(10))
                    && boltty_state::layout_store::save(&monitor_engine, path).is_ok()
                {
                    saved = (revision, std::time::Instant::now());
                }
            }
            thread::park_timeout(Duration::from_millis(250));
        }
    });
    let restore = move |engine: &Engine| {
        if let Some(path) = &restore_file
            && let Err(error) = boltty_state::layout_store::restore(engine, path, true)
        {
            eprintln!("boltty: {error}");
        }
        restored.store(true, std::sync::atomic::Ordering::Release);
    };
    let result = boltty_api::serve_owned_prepared(engine.0.clone(), socket, stop.clone(), token, &lock, restore)
        .map_err(|e| format!("session server failed: {e}"));
    stop.store(true, std::sync::atomic::Ordering::Release);
    monitor.thread().unpark();
    let _ = monitor.join();
    // Running commands are saved as interrupted before the shells stop.
    engine.0.finish_history();
    result
}
