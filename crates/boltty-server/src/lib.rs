//! The session server: the process that owns the shells, their screens and history. Windows and commands are its
//! clients over a local socket.

pub mod lanes;

use std::{
    io,
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    thread,
    time::Duration,
};

use boltty_client::{faults::Faults, programs};
use boltty_core::{Engine, platform};
use boltty_state::{config, restore, settings};

/// Runs the session server on `socket` for instance `instance` as the program does for `--server`: the planted faults
/// of a gate build, then what the panes' programs are told (BOLTTY_SOCKET and BOLTTY_INSTANCE, the program that draws
/// the logo), then the server itself. A take-over serves the instance its saved state names, when it names one.
pub fn serve(
    socket: &Path,
    instance: &str,
    config_path: Option<&Path>,
    flags: config::StartupOverrides,
    take_over: Option<std::os::fd::RawFd>,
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
    // Nothing else runs yet in this process.
    boltty_core::handover::update::note_ended_shells();
    // Programs in the panes find this server through BOLTTY_SOCKET (`boltty hook ask` does), also when it runs on a
    // socket other than the default one.
    // SAFETY: nothing else runs yet in this process (the server starts its threads below), so no other thread
    // reads the environment while it changes.
    unsafe { std::env::set_var("BOLTTY_SOCKET", socket) };
    // What names one pane's conversation is that pane's alone: a server started from such a pane does not hand it on.
    if !faults.is("conversation-in-every-environment") {
        // SAFETY: as above, no other thread runs yet.
        unsafe { std::env::remove_var(boltty_core::restore_support::CONVERSATION_VARIABLE) };
    }
    // Nor the token its programs sign their resume reports with: each pane gets its own.
    if !faults.is("token-inherited") {
        // SAFETY: as above, no other thread runs yet.
        unsafe { std::env::remove_var(boltty_core::program_resume::TOKEN_VARIABLE) };
    }
    let taken = match take_over {
        // Read before any thread starts: the state and every kept fd are this process's own from the exec on. A
        // state of version 5 or later names the instance and sets it.
        Some(fd) => Some(
            boltty_core::handover::update::take_over(fd)
                .map_err(|error| format!("cannot take over from the previous server: {error}"))?,
        ),
        None => None,
    };
    // The instance's name, unless the state set it, for the server and for the panes' scripts and prompts to read;
    // no Boltty program takes BOLTTY_INSTANCE as an input.
    boltty_core::instance::set_name(instance);
    // SAFETY: as above, no other thread runs yet.
    unsafe { std::env::set_var("BOLTTY_INSTANCE", boltty_core::instance::name()) };
    if taken.is_some() {
        return run_server_with(socket, config_path, flags, taken);
    }
    run_server_configured(socket, config_path, flags)
}

pub fn run_server(socket: &Path) -> Result<(), String> {
    run_server_configured(socket, None, config::StartupOverrides::default())
}

pub fn run_server_configured(socket: &Path, config_path: Option<&Path>, flags: config::StartupOverrides) -> Result<(), String> {
    run_server_with(socket, config_path, flags, None)
}
/// Gives the engine instance `instance`'s profile (Full when `full_anyway`) and the instances it is driven from.
fn apply_entry(engine: &Engine, config: &config::Config, instance: &str, full_anyway: bool) {
    // The planted fault `main-profile-ignored` keeps `main` Full whatever its config says.
    let ignored = instance == boltty_core::instance::MAIN && boltty_core::faults::main_profile_ignored();
    let light =
        boltty_client::servers::profile_of(config, instance) == boltty_state::instances::Profile::Light && !ignored;
    if engine.light() != (light && !full_anyway) {
        engine.set_light(light && !full_anyway);
    }
    engine.set_driven_from(config.instance(instance).map(|entry| entry.driven_from.clone()).unwrap_or_default());
}

/// Runs the server: a new one, or with `taken` the one an earlier build of this process handed over (same engine,
/// shells, socket and lock).
fn run_server_with(
    socket: &Path,
    config_path: Option<&Path>,
    flags: config::StartupOverrides,
    taken: Option<boltty_core::handover::update::TakeOver>,
) -> Result<(), String> {
    // Before anything is created or bound: a /proc of another pid namespace makes every owner check read the wrong
    // processes, so such a server does not start.
    platform::check_proc_namespace()?;
    // An instance runs with the top-level settings and its own entry's put over them; `main` with the top-level ones.
    let instance = boltty_core::instance::name();
    let own = move |config: &config::Config| config.for_instance(instance).unwrap_or_else(|| config.clone());
    let mut config = own(&config::Config::load(config_path)?);
    flags.apply(&mut config);
    let settings_path = config_path.map(Path::to_owned).or_else(boltty_state::platform::settings_path);
    let mut settings = settings_path.clone().map(settings::Settings::open).transpose()?;
    if let Some(settings) = &settings {
        config.post_ai = settings.config().post_ai;
        flags.apply(&mut config);
    }
    let (taken_engine, taken_listener, taken_lock) = match taken {
        Some(taken) => (Some(taken.engine), taken.listener, taken.lock),
        None => (None, None, None),
    };
    let lock = match taken_lock {
        Some(fd) => platform::ServerLock::take_over(fd).map_err(|e| format!("cannot keep the session server's lock: {e}")),
        None => platform::ServerLock::acquire(socket).map_err(|e| {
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
    }),
    }?;
    boltty_core::handover::update::keep_lock(lock.raw_fd());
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
    let took_over = taken_engine.is_some();
    let engine = Shutdown(taken_engine.unwrap_or_else(Engine::new));
    // A server that took over keeps the AI features switch and its latch as they were.
    if took_over {
        engine.0.set_post_ai_choice(config.post_ai);
    } else {
        engine.0.configure_post_ai(config.post_ai, flags.post_ai);
    }
    // The profile and who may drive this server come from its config entry; a server that took over reads them
    // again, since a profile switch is written there. The planted fault `profile-lost-on-handover` starts it Full.
    let entry_config = settings.as_ref().map_or_else(|| config.clone(), |s| own(s.config()));
    apply_entry(&engine.0, &entry_config, instance, took_over && boltty_core::faults::profile_lost_on_handover());
    if let Some(path) = settings_path {
        engine.0.set_profile_writer(Box::new(move |light| {
            let mut settings = settings::Settings::open(&path)?;
            let profile = serde_json::json!(if light { "light" } else { "full" });
            // `main`'s profile is the top-level key, another instance's the one in its entry.
            if instance == boltty_core::instance::MAIN {
                settings.set("profile", profile).map(|_| ())
            } else {
                settings.set_instance(instance, "profile", Some(profile))
            }
        }));
    }
    // The secrets the keyring holds for AI help (the sign-ins' tokens) go to the masker. The keyring may wait for its
    // password or never answer, so the socket opens without it: masked text is held back until they are known.
    engine.0.learn_stored_secrets(took_over);
    let keep_shells = |config: &config::Config| boltty_core::handover::update::set_keep_shells(config.keep_shells_on_upgrade);
    keep_shells(&settings.as_ref().map_or_else(|| config.clone(), |s| own(s.config())));
    let editor = move |config: &config::Config| flags.editor_mode(config);
    boltty_core::shell::set_editor(settings.as_ref().map_or_else(|| editor(&config), |s| editor(&own(s.config()))));
    let history_settings = settings.as_ref().map_or_else(|| config.history_settings(), |s| own(s.config()).history_settings());
    let notices = engine.0.clone();
    engine.0.set_history(boltty_core::history::History::start(platform::history_path(), history_settings,
        Box::new(move |message| notices.notice(&message))));
    let current = |settings: &Option<settings::Settings>| settings.as_ref().map_or_else(|| config.clone(), |s| own(s.config()));
    engine.0.configure_sessions(current(&settings).sessions);
    // The logs, in this server's own folder under `log_folder`; a server that took over goes on in its folders.
    engine.0.start_logs(current(&settings).log_settings(instance));
    // Runner sessions an earlier build of this server handed over stay runners.
    engine.0.adopt_handed_runners();
    // The server keeps what a restart can bring back, and brings it back when it starts with nothing open
    // (boltty-state's `restore`): also with no window, for a server started by its unit or reached over ssh.
    let keeper = restore::Restore::new(engine.0.clone(), socket, restore::Settings::of(&current(&settings))).map(Arc::new);
    // Its last save runs as the server stops (SIGTERM at logout and shutdown too), while the panes still exist.
    if let Some(keeper) = keeper.clone() {
        let answers = keeper.clone();
        boltty_core::restore_support::on_program_check(Box::new(move |pane| answers.program_check(pane)));
        boltty_core::restore_support::on_stop(Box::new(move |_| keeper.save_at_stop()));
    }
    // Only the planted fault `handover-no-layout-hold` saves through this, once the shells of an update ended: it
    // writes what an unheld save writes after the end-shells path has closed every pane, a layout without tabs.
    let fault_keeper = keeper.clone();
    boltty_core::handover::update::set_layout_saver(move |_| {
        if let Some(keeper) = &fault_keeper {
            keeper.save_emptied_layout();
        }
    });
    let monitor_keeper = keeper.clone();
    let stop = Arc::new(AtomicBool::new(false));
    // Set once the server takes connections: the monitor then makes the save a takeover left.
    let serving = Arc::new(AtomicBool::new(false));
    let monitor_serving = serving.clone();
    let monitor_stop = stop.clone();
    let monitor_engine = engine.0.clone();
    let mut histories = boltty_core::HistoryMemory::new(engine.0.clone());
    let monitor = thread::spawn(move || {
        while !monitor_stop.load(std::sync::atomic::Ordering::Acquire) {
            if let Some(settings) = &mut settings {
                match settings.reload() {
                    Ok(true) => {
                        let config = own(settings.config());
                        if let Some(keeper) = &monitor_keeper {
                            keeper.configure(restore::Settings::of(&config));
                        }
                        monitor_engine.configure_sessions(config.sessions);
                        monitor_engine.set_post_ai(config.post_ai);
                        boltty_core::handover::update::set_keep_shells(config.keep_shells_on_upgrade);
                        boltty_core::shell::set_editor(editor(&config));
                        if let Some(history) = monitor_engine.history() { history.configure(config.history_settings()); }
                        monitor_engine.start_logs(config.log_settings(instance));
                        apply_entry(&monitor_engine, &config, instance, false);
                    }
                    Err(error) => eprintln!("boltty: {error}"),
                    _ => (),
                }
            }
            histories.look();
            // What a restart brings back is kept up to date (held while an update ends the shells and while the
            // server stops, when the workspace empties without the user closing anything). After a takeover the
            // first save waits until the server serves, so the first client is not kept waiting behind it.
            if let Some(keeper) = &monitor_keeper {
                if monitor_serving.load(std::sync::atomic::Ordering::Acquire) {
                    keeper.save_after_takeover();
                }
                keeper.tick();
            }
            thread::park_timeout(Duration::from_millis(250));
        }
    });
    // A server that took over a running one keeps its panes, and the restore reads none of this; it runs either way,
    // so its files are swept and kept from here on.
    let restore_keeper = keeper.clone();
    let restore = move |_: &Engine| {
        if let Some(keeper) = &restore_keeper {
            keeper.restore_at_start();
        }
    };
    let served = match taken_listener {
        Some(fd) => {
            if let Some(keeper) = &keeper {
                keeper.take_over_at_start();
            }
            let monitor_thread = monitor.thread().clone();
            let started = move || {
                serving.store(true, std::sync::atomic::Ordering::Release);
                monitor_thread.unpark();
            };
            platform::LocalListener::take_over(fd, socket).and_then(|listener| {
                boltty_api::serve_owned_taken(engine.0.clone(), listener, stop.clone(), token, started)
            })
        }
        None => boltty_api::serve_owned_prepared(engine.0.clone(), socket, stop.clone(), token, &lock, restore),
    };
    let result = served.map_err(|e| format!("session server failed: {e}"));
    // The planted fault `layout-save-not-held` saves once more after the shells have ended: a layout without tabs.
    if boltty_core::faults::layout_save_not_held()
        && let Some(keeper) = &keeper
    {
        keeper.save_emptied_layout();
    }
    stop.store(true, std::sync::atomic::Ordering::Release);
    monitor.thread().unpark();
    let _ = monitor.join();
    // Running commands are saved as interrupted before the shells stop.
    engine.0.finish_history();
    engine.0.finish_logs();
    result
}
