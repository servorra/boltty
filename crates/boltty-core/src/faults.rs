//! Faults the gates plant in the session server, to show each check fails when the behaviour it checks is broken.
//! The window binary names them (its `control-faults` build reads BOLTTY_CONTROL_FAULT) and plants them here before
//! the server starts; a build without the `control-faults` feature has none, and every check below is `false`.

#[cfg(feature = "control-faults")]
static PLANTED: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// What a gate puts over the owner's v3 hello (`BOLTTY_GATE_HELLO`, a JSON object whose keys replace the hello's),
/// so a server can be made to look older or newer than it is; None without the feature or the variable.
pub fn hello_override() -> Option<serde_json::Map<String, serde_json::Value>> {
    #[cfg(feature = "control-faults")]
    {
        let text = std::env::var("BOLTTY_GATE_HELLO").ok()?;
        serde_json::from_str::<serde_json::Value>(&text).ok()?.as_object().cloned()
    }
    #[cfg(not(feature = "control-faults"))]
    None
}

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

/// The window gives the desktop a program's notification body as it came, so tags in it count as markup.
pub fn program_notice_markup() -> bool {
    planted("program-notice-markup")
}

/// A workspace group without a name is written with `"name": null`, as windows did before the name was left out, so
/// a session server older than tab names refuses every workspace a window sends.
pub(crate) fn workspace_name_null() -> bool {
    planted("workspace-name-null")
}

/// Closing a pane gives the keyboard to its tab's first pane, as it once did, rather than to the closed pane's
/// neighbour.
pub(crate) fn close_focus_first_leaf() -> bool {
    planted("close-focus-first-leaf")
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

/// A pane's session members are looked for in every process on the machine, as they once were, instead of in the
/// pane's own process tree, and the restore's save after an update runs before the new server serves (the restore
/// plants this part itself): that save then reads one file per process on the machine for each pane running a
/// program before the first client is answered.
pub(crate) fn session_members_full_scan() -> bool {
    planted("session-members-full-scan")
}

/// The session server checks new connections one at a time again (owner check, peer, driver), as its accept loop
/// once did, so connections opened together wait for each other.
pub fn accept_checks_serial() -> bool {
    planted("accept-checks-serial")
}

/// The agents' connection limit is checked and counted in two steps, so connections arriving together get past it.
pub fn agent_limit_racy() -> bool {
    planted("agent-limit-racy")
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

/// Copy mode's `rows` are sent before masking.
pub(crate) fn rows_unmasked() -> bool {
    planted("rows-unmasked")
}

/// The owner's live screen is masked with the whole scrollback every time, as it once was.
pub(crate) fn mask_whole_scrollback() -> bool {
    planted("mask-whole-scrollback")
}

/// A command's output goes through the masker a second time.
pub(crate) fn mask_twice() -> bool {
    planted("mask-twice")
}

/// A finished command's text is masked with the cursor still in it, as a live screen is, so the word at the cursor
/// loses its tail.
pub(crate) fn command_mask_cursor() -> bool {
    planted("command-mask-cursor")
}

/// A finished command's text is taken off the screen unmasked.
pub(crate) fn command_mask_skipped() -> bool {
    planted("command-mask-skipped")
}

/// A finished command's text is kept unmasked in the blocks every client lists, so the window's Copy command puts a
/// secret on the clipboard in clear. The window names the same fault, and its Copy output then reads the command's
/// raw output.
pub(crate) fn copy_unmasked() -> bool {
    planted("copy-unmasked")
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

/// A process group or session of 0 in /proc/<pid>/stat is invalid, as before pid namespaces were supported: such a
/// process (its session leader is outside the reader's pid namespace) is unknown, so nothing in that namespace works.
pub(crate) fn pidns_zero_refused() -> bool {
    planted("pidns-zero-refused")
}

/// The owner walk takes the first process whose session reads 0 as the end of a trusted chain, checked before the
/// server and pane-root checks, so a program that leaves its pane inside a pid namespace passes as the owner.
pub(crate) fn pidns_zero_ends_walk() -> bool {
    planted("pidns-zero-ends-walk")
}

/// A peer whose SO_PEERCRED pid is 0 (a process this server cannot see) is accepted and owner-eligible without a
/// walk.
pub(crate) fn pidns_unseen_peer_trusted() -> bool {
    planted("pidns-unseen-peer-trusted")
}

/// A connection that is not the owner may call the window operations (`windows_list`, `window_close`, `tab_move`,
/// `tabs_move`, `windows_merge`, `window_reopen`, `window_end`).
pub fn non_owner_window_op() -> bool {
    planted("non-owner-window-op")
}

/// A drag token is taken as owner rights: a `tab_move` carrying one goes through for a client that is not the owner
/// (a pane's program), as no move should.
pub fn drag_token_grants_pane() -> bool {
    planted("drag-token-grants-pane")
}

/// A connection that is not the owner (a pane's program) may read the text one window hands another (`parcel_get`).
pub fn parcel_from_pane() -> bool {
    planted("parcel-from-pane")
}

/// The planted `parcel-in-log`: the text of a parcel is written, as it comes in, to the server's standard error and to
/// `parcel.log` beside its socket (a server that a window started has no standard error).
pub(crate) fn parcel_in_log(text: &str) {
    if !planted("parcel-in-log") {
        return;
    }
    eprintln!("boltty: parcel {text}");
    if let Some(socket) = std::env::var_os("BOLTTY_SOCKET")
        && let path = std::path::Path::new(&socket).with_file_name("parcel.log")
        && let Ok(mut log) = std::fs::OpenOptions::new().create(true).append(true).open(path)
    {
        let _ = std::io::Write::write_all(&mut log, text.as_bytes());
    }
}

/// The owner walk does not look for other Boltty session servers above the peer, as before instances: a program in
/// another server's pane is the owner here.
pub(crate) fn other_server_ancestor_trusted() -> bool {
    planted("other-server-ancestor-trusted")
}

/// The owner walk looks for other Boltty session servers only from the leader of the peer's session up, and finds
/// none when that leader is gone, so a program that left another server's pane with setsid and a double fork passes.
pub(crate) fn ancestry_stops_at_session() -> bool {
    planted("ancestry-stops-at-session")
}

/// The owner walk takes the first process above the peer for a Boltty session server, so no client is the owner.
pub(crate) fn outside_refused() -> bool {
    planted("outside-refused")
}

/// A peer that runs `boltty-server` (a `--stdio` bridge) is judged by its own binary and trusted, and the processes
/// above it are not looked at, so a bridge started in another server's pane is the owner here.
pub(crate) fn peer_exe_counted() -> bool {
    planted("peer-exe-counted")
}

/// The server starts with a /proc that belongs to another pid namespace, without checking it.
pub fn pidns_foreign_proc() -> bool {
    planted("pidns-foreign-proc")
}

/// A connection the server refuses (a peer of another user, or one outside its pid namespace) ends the server, as it
/// did before the accept loop dropped such peers and went on.
pub fn refused_peer_ends_server() -> bool {
    planted("refused-peer-ends-server")
}

/// The server's shutdown stops its panes one after another, each waited for before the next starts, as it did before
/// they were stopped together: with many panes the server takes seconds to exit.
pub fn shutdown_panes_in_turn() -> bool {
    planted("shutdown-panes-in-turn")
}

/// A pane being stopped waits for the SIGKILL step even when its program has ended and nothing holds its terminal, as
/// it did before such a pane was let go at once: closing a tab with an idle shell takes 200 ms.
pub(crate) fn close_waits_deadline() -> bool {
    planted("close-waits-deadline")
}

/// The server's shutdown also ends the processes the user detached from its panes into sessions of their own, such as
/// a tmux server started from one, which a shutdown leaves running, as a closed terminal does.
pub(crate) fn stop_kills_detached() -> bool {
    planted("stop-kills-detached")
}

/// The server's shutdown leaves pending waits (window_changes, workspace_wait, events, wait_input) as they were, so
/// each runs to its own deadline while the server waits for its client threads, as it did before shutdown ended them.
pub fn shutdown_skips_wait_wake() -> bool {
    planted("shutdown-skips-wait-wake")
}

/// The shell integration's scripts folder is installed, and other versions' folders cleaned up, for any program a
/// tab starts as a one-word argv, as before, not only for a lone bash or zsh.
pub(crate) fn shell_dir_any_program() -> bool {
    planted("shell-dir-any-program")
}

/// The session server carries out `server_stop` for any client, not only its owner.
pub fn stop_op_for_anyone() -> bool {
    planted("stop-op-for-anyone")
}

/// A session name another tab already has is taken, so two sessions can share a name.
pub(crate) fn name_not_unique() -> bool {
    planted("name-not-unique")
}

/// `session_new` saves a name the way a rename cleans it instead of refusing a name the rules would change.
pub(crate) fn create_cleans_name() -> bool {
    planted("create-cleans-name")
}

/// `session_get` finds the first session whose name starts with the text asked for.
pub(crate) fn name_prefix_lookup() -> bool {
    planted("name-prefix-lookup")
}

/// Every client shares one current tab, as before per-client views.
pub(crate) fn shared_view() -> bool {
    planted("shared-view")
}

/// A pane keeps the size of the first client that sized it, whoever types.
pub(crate) fn size_first_client() -> bool {
    planted("size-first-client")
}

/// Detaching the other clients from a session also closes its panes' shells.
pub(crate) fn detach_ends_shell() -> bool {
    planted("detach-ends-shell")
}

/// `max_terminals` is ignored and at most 64 terminals open, as before the setting.
pub(crate) fn terminals_fixed_64() -> bool {
    planted("terminals-fixed-64")
}

/// The limit on connections stays 1,024 whatever `max_terminals` is.
pub fn connections_fixed() -> bool {
    planted("connections-fixed")
}

/// `scrollback_lines` is ignored and every terminal keeps 10,000 lines.
pub(crate) fn scrollback_fixed() -> bool {
    planted("scrollback-fixed")
}

/// Every setting of the sessions reads as its default, whatever the config file says.
pub(crate) fn session_setting_ignored() -> bool {
    planted("session-setting-ignored")
}

/// `session_list` asked by a pane's program carries the automatic titles too.
pub(crate) fn pane_gets_titles() -> bool {
    planted("pane-gets-titles")
}

/// Connections from programs in panes are not limited to 32.
pub fn pane_unbounded() -> bool {
    planted("pane-unbounded")
}

/// The server log writes every `auth` request whole, owner token included.
pub fn token_in_log() -> bool {
    planted("token-in-log")
}

/// Commands typed in panes are refused while AI features are off, as every agent request is.
pub fn verbs_blocked_ai_off() -> bool {
    planted("verbs-blocked-ai-off")
}

/// The server saves its layout while the shells are ended on purpose (held, stopping, shut down), reading the
/// emptying workspace as it is, and once more after its shells have ended.
pub fn layout_save_not_held() -> bool {
    planted("layout-save-not-held")
}

/// Whether the fault `name` is planted.
/// The logs take each command's output and record before the masker: secrets reach the files.
pub(crate) fn log_unmasked() -> bool {
    planted("log-unmasked")
}

/// A full log file deletes the one moved aside before it, so only the newest `.N` is kept, and `log_keep_days` 0
/// sweeps old session folders anyway.
pub(crate) fn log_deletes_old() -> bool {
    planted("log-deletes-old")
}

/// A renamed session keeps writing in the folder named after its old name.
pub(crate) fn log_folder_not_renamed() -> bool {
    planted("log-folder-not-renamed")
}

/// Every byte is written to its log with a system call of its own, unbuffered.
pub(crate) fn log_sync_per_byte() -> bool {
    planted("log-sync-per-byte")
}

/// A `run`'s record in commands.log gives an exit status one higher than the run's, so a log no longer matches what
/// the caller was told.
pub(crate) fn run_records_wrong_exit() -> bool {
    planted("run-records-wrong-exit")
}

/// Logging goes on whatever the free space.
pub(crate) fn log_fills_disk() -> bool {
    planted("log-fills-disk")
}

/// Log folders and files are made and opened through links.
pub(crate) fn log_follows_link() -> bool {
    planted("log-follows-link")
}

/// Runs in different runner sessions wait for each other, as if there were one queue.
pub(crate) fn run_queue_global() -> bool {
    planted("run-queue-global")
}

/// An update does not wait for a caller that is still reading the output of a run that ended.
pub(crate) fn update_cuts_readers() -> bool {
    planted("update-cuts-readers")
}

/// Run ids count from the start again after an update, so an old id names a later run.
pub(crate) fn run_id_reused() -> bool {
    planted("run-id-reused")
}

/// A run is queued while an update is on its way, and is lost with the old build.
pub(crate) fn run_start_during_update() -> bool {
    planted("run-start-during-update")
}

/// `run` on a shell session stops its shell and runs there.
pub(crate) fn run_replaces_shell() -> bool {
    planted("run-replaces-shell")
}

/// A Light server answers non-owner agent requests as a Full one does (the post-AI refusal still holds them).
pub fn light_agent_allowed() -> bool {
    planted("light-agent-allowed")
}

/// A window's `post_ai {enabled: false}` lifts the Light server's force.
pub(crate) fn light_window_lifts() -> bool {
    planted("light-window-lifts")
}

/// A Light server takes the owner's AI help requests (models, ask, test).
pub(crate) fn light_model_called() -> bool {
    planted("light-model-called")
}

/// A Light server starts the owner's ACP agents.
pub(crate) fn light_acp_started() -> bool {
    planted("light-acp-started")
}

/// A Light server refuses the owner's session commands too.
pub(crate) fn light_blocks_owner() -> bool {
    planted("light-blocks-owner")
}

/// Full to Light leaves agent grants, agents and AI streams as they are.
pub(crate) fn profile_switch_keeps_grants() -> bool {
    planted("profile-switch-keeps-grants")
}

/// A server that took over from an earlier build starts as Full whatever its profile.
pub fn profile_lost_on_handover() -> bool {
    planted("profile-lost-on-handover")
}

/// A Light server lets as many agents connect as a Full one (32).
pub fn light_agent_limit_32() -> bool {
    planted("light-agent-limit-32")
}

/// A program in a pane of a driving instance gets every owner request, not only session commands.
pub fn driver_gets_owner() -> bool {
    planted("driver-gets-owner")
}

/// `main` stays Full whatever its top-level `profile` says.
pub fn main_profile_ignored() -> bool {
    planted("main-profile-ignored")
}

/// A driver's hello may name a client or claim a window, as the owner's does.
pub fn driver_hello_claims() -> bool {
    planted("driver-hello-claims")
}

/// A client that hangs up during a long wait is seen as gone only when the wait ends and its answer cannot be sent,
/// as before (up to 30 s later), so its window group starts its grace that late.
pub fn wait_hangup_unseen() -> bool {
    planted("wait-hangup-unseen")
}

/// A program that left its pane (after setsid, or whose pane closed) still drives as if it sat in it.
pub fn driver_orphan_allowed() -> bool {
    planted("driver-orphan-allowed")
}

/// Only the owner is told whether a program is one a pane was started with.
pub fn pane_answer_owner_only() -> bool {
    planted("pane-answer-owner-only")
}

/// Any number of connections may be read for that question before they take a seat.
pub fn pane_question_unbounded() -> bool {
    planted("pane-question-unbounded")
}

/// The first line of a connection from a pane is awaited in the accept loop, which holds up every other connection.
pub fn pane_look_in_accept() -> bool {
    planted("pane-look-in-accept")
}

/// Any other instance's panes drive this server, listed in `driven_from` or not (what `driver-transitive`,
/// `run-allows-non-owner` and `value-any-driver` plant).
pub(crate) fn any_instance_drives() -> bool {
    planted("driver-transitive") || planted("run-allows-non-owner") || planted("value-any-driver")
}

/// A server that took over in an update refuses `op`, by the fault planted: `old-window-refused` (every change to the
/// tabs), `update-refuses-tab-move` or `update-refuses-side-shell`.
pub(crate) fn refused_after_update(op: &str) -> bool {
    let fault = match op {
        "workspace_set" => "old-window-refused",
        "tab_move" => "update-refuses-tab-move",
        "side_shell_open" => "update-refuses-side-shell",
        _ => return false,
    };
    planted(fault) && std::env::args_os().any(|arg| arg == "--take-over")
}

/// An update does not wait for the answers to input that was taken, which come late.
pub fn input_answer_cut() -> bool {
    planted("input-answer-cut")
}

/// The runs that wait are not handed over at an update.
pub(crate) fn runs_queue_dropped() -> bool {
    planted("runs-queue-dropped")
}

/// The new build of an updated server does not wait for the run that goes.
pub(crate) fn runs_not_followed() -> bool {
    planted("runs-not-followed")
}

/// The old and the new build of an updated server both record a run.
pub(crate) fn run_record_twice() -> bool {
    planted("run-record-twice")
}

/// A server that stops while it waits for the stored secrets leaves out the record of a run that ended.
pub(crate) fn held_run_record_dropped() -> bool {
    planted("held-run-record-dropped")
}

/// A key a caller gave a run before starts another run.
pub(crate) fn run_asked_again_blindly() -> bool {
    planted("run-asked-again-blindly")
}

/// A session's queue takes any number of runs, however large.
pub(crate) fn runs_limit_ignored() -> bool {
    planted("runs-limit-ignored")
}

/// The sessions' facts are given to programs in panes too.
pub(crate) fn facts_to_panes() -> bool {
    planted("facts-to-panes")
}

/// How many terminals are attached to `session`: `now`, or under `facts-attached-stays` the most there ever were.
pub(crate) fn attached_stays(session: &str, now: usize) -> usize {
    static MOST: std::sync::Mutex<std::collections::BTreeMap<String, usize>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    if !planted("facts-attached-stays") {
        return now;
    }
    let mut most = MOST.lock().unwrap();
    let entry = most.entry(session.to_owned()).or_default();
    *entry = now.max(*entry);
    *entry
}

/// A session's values have no limits.
pub(crate) fn value_unlimited() -> bool {
    planted("value-unlimited")
}

/// A value set on a session is typed into it too.
pub(crate) fn value_typed() -> bool {
    planted("value-typed")
}

/// An update of the server leaves the sessions' values behind.
pub(crate) fn value_lost_on_update() -> bool {
    planted("value-lost-on-update")
}

/// The process keeps the open-files soft limit it was started with instead of raising it.
pub fn open_files_default() -> bool {
    planted("open-files-default")
}

/// Plants what touches the terminals' resume reports as output arrives: `record-lost-on-reset` forgets them at a full
/// reset, and `report-buffer-unbounded` keeps all output from the beginning of a report on.
pub(crate) fn plant_reports(bytes: &[u8], reports: &std::sync::Mutex<crate::program_resume::Reports>) {
    if planted("record-lost-on-reset") && bytes.windows(2).any(|part| part == b"\x1bc") {
        reports.lock().unwrap().forget();
    }
    if planted("report-buffer-unbounded") {
        static KEPT: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());
        let mut kept = KEPT.lock().unwrap();
        if !kept.is_empty() || bytes.windows(7).any(|part| part == b"\x1b]7577;") {
            kept.extend_from_slice(bytes);
        }
    }
}

/// The planted `report-needs-one-read`: a report whose beginning is not in the output `bytes` it ended with is dropped.
pub(crate) fn report_in_pieces(bytes: &[u8]) -> bool {
    planted("report-needs-one-read") && !bytes.windows(7).any(|part| part == b"\x1b]7577;")
}

pub(crate) fn planted(name: &str) -> bool {
    #[cfg(feature = "control-faults")]
    return PLANTED.get().is_some_and(|planted| planted == name);
    #[cfg(not(feature = "control-faults"))]
    {
        let _ = name;
        false
    }
}
