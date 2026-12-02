//! Faults the gates plant in the session server, to show each check fails when the behaviour it checks is broken.
//! The window binary names them (its `control-faults` build reads BOLTTY_CONTROL_FAULT) and plants them here before
//! the server starts; a build without the `control-faults` feature has none, and every check below is `false`.

#[cfg(feature = "control-faults")]
static PLANTED: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Plants the fault `name` for this process (the first call wins). Without the feature it does nothing.
pub fn plant(name: &str) {
    #[cfg(feature = "control-faults")]
    let _ = PLANTED.set(name.to_owned());
    #[cfg(not(feature = "control-faults"))]
    let _ = name;
}

/// The session server counts owner-eligible connections against the agents' limit of 32 too, as it once did, so a
/// window with many tabs cannot open them all.
pub fn owners_count_as_agents() -> bool {
    planted("owners-count-as-agents")
}

/// A pane's wait for its own tab sleeps on the session-wide change signal, as it once did, so every tab's output
/// wakes every waiting pane inside the server.
pub(crate) fn pane_wait_session_wide() -> bool {
    planted("pane-wait-session-wide")
}

/// The readiness check looks for the process blocked on the pane's terminal in every process on the machine on every
/// call, as it once did: no cached answer, no hint, no walk of the pane's own process tree.
pub(crate) fn proc_walk() -> bool {
    planted("proc-walk")
}

/// A pane's cached readiness answer is kept for a long time whatever happens in the pane, so a program that starts
/// reading after typed input is not seen.
pub(crate) fn stale_input_cache() -> bool {
    planted("stale-input-cache")
}

/// Starting an agent in a pane publishes no `agent_started` event, so a window that waits for one is not woken.
pub(crate) fn no_agent_started_event() -> bool {
    planted("no-agent-started-event")
}

/// A pane's change wait never says that its shell has finished.
pub(crate) fn exit_no_signal() -> bool {
    planted("exit-no-signal")
}

/// The owner's live screen is masked from its first visible row only, so a private key whose BEGIN line has
/// scrolled above the screen shows in clear.
pub(crate) fn mask_screen_only() -> bool {
    planted("mask-screen-only")
}

/// The owner's live screen is masked with the whole scrollback every time, as it once was.
pub(crate) fn mask_whole_scrollback() -> bool {
    planted("mask-whole-scrollback")
}

/// A command's output goes through the masker a second time.
pub(crate) fn mask_twice() -> bool {
    planted("mask-twice")
}

/// A stale socket is treated as before it could be replaced: the launcher starts no server over it, and a server
/// does not remove it, so binding fails.
pub fn stale_socket_refused() -> bool {
    planted("stale-socket-refused")
}

/// The server, holding its instance lock, removes whatever is at the socket path (a folder excepted) before it binds,
/// without looking at its kind, its owner or whether something listens; its check of the socket's folder stays.
pub(crate) fn stale_socket_unlink_any() -> bool {
    planted("stale-socket-unlink-any")
}

/// The session server is no child subreaper, as before: a program that leaves its pane and whose parents exit goes
/// to init, out of the server's reach. Everything else stays.
pub(crate) fn owner_escape_setsid() -> bool {
    planted("owner-escape-setsid")
}

/// The session server adopts the orphans of its panes but never reaps them, so they stay zombies.
pub(crate) fn owner_escape_no_reap() -> bool {
    planted("owner-escape-no-reap")
}

/// The shell integration's scripts folder is installed, and other versions' folders cleaned up, for any program a
/// tab starts as a one-word argv, as before, not only for a lone bash or zsh.
pub(crate) fn shell_dir_any_program() -> bool {
    planted("shell-dir-any-program")
}

/// Whether the fault `name` is planted.
pub(crate) fn planted(name: &str) -> bool {
    #[cfg(feature = "control-faults")]
    return PLANTED.get().is_some_and(|planted| planted == name);
    #[cfg(not(feature = "control-faults"))]
    {
        let _ = name;
        false
    }
}
