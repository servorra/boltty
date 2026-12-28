//! Saving the engine (every pane, its commands and the server's counters) for a server update and reading it back
//! in the new build; see `crate::handover`.
//!
//! [`Engine::handover_save`] first takes every pane's terminal back from its thread ([`Process::release`]), so no
//! output is read while the state is written; the programs keep running and their output waits in the kernel.
//! If the update then does not happen, [`Handover::resume`] gives the terminals back to new threads in this same
//! process, and the server goes on as before.
//!
//! Not carried: connections and everything tied to one (command drivers, waits, focus, clipboard requests, open
//! questions), answers still streaming from a model, and the input-reader cache (worked out again on first use).

use super::{
    Command, Commands, CoreError, Engine, Inner, ResultState, State, Tab, actions, agent_session, ai_help, error,
    events, kept_output::{KEPT_MOST, KeptOutput}, window_changes,
};
use crate::handover::{
    Reader, Result, Writer, restore_ago, restore_ago_opt, restore_serde, restore_string_opt, save_ago, save_ago_opt,
    save_serde, save_string_opt, write_header,
};
use crate::platform::{self, Released};
use crate::terminal::Terminal;
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

/// The panes and commands a saved state may hold: far above what a server keeps, low enough to bound a damaged
/// count.
const MAX_TABS: usize = 4096;
const MAX_COMMANDS: usize = 1 << 20;

/// A server update in progress: the state written and the terminals taken back from their threads.
pub struct Handover {
    /// The saved state, starting with its header.
    pub state: Vec<u8>,
    /// Every terminal's master side, open in this process, to be kept open across the `exec`.
    pub fds: Vec<RawFd>,
    released: Vec<(Arc<Tab>, Arc<Command>, Released)>,
}

impl Handover {
    /// The state and the fds to keep, for the `exec` that replaces this process. The fds are deliberately left
    /// open and unowned: from here on they belong to the build that reads the state.
    pub fn for_exec(self) -> (Vec<u8>, Vec<RawFd>) {
        let Handover { state, fds, released } = self;
        for (_, _, back) in released {
            std::mem::forget(back.master);
        }
        (state, fds)
    }

    /// The update is not happening: gives every terminal back to a new thread in this process, with the input
    /// that was waiting, as if nothing had been taken.
    pub fn resume(self) {
        let Handover { released, .. } = self;
        for (tab, command, released) in released {
            let (rows, cols) = { let size = tab.terminal.lock().unwrap().size; (size.0, size.1) };
            match platform::adopt(released, rows, cols, command, tab.clone()) {
                Ok(process) => *tab.process.lock().unwrap() = Some(process),
                Err(err) => eprintln!("boltty: pane {} could not be resumed: {err}", tab.id),
            }
        }
    }
}

fn save_result(w: &mut Writer, state: &ResultState) {
    let ResultState {
        safe,
        safe_total,
        masker,
        second,
        masking_failed,
        finished_event,
        output,
        total,
        exited,
        drained,
        code,
        signal,
        failure,
        // Not carried: the program that runs in the pane says it, also for a state of a build without it (`restore_tab`).
        shell: _,
    } = state;
    let (front, back) = safe.as_slices();
    w.usize(safe.len());
    for part in [front, back] {
        for byte in part {
            w.u8(*byte);
        }
    }
    w.u64(*safe_total);
    for masker in [masker, second] {
        w.option(masker.as_ref(), |w, masker| w.bytes(masker.stream_state().as_bytes()));
    }
    w.bool(*masking_failed);
    w.bool(*finished_event);
    let (front, back) = output.as_slices();
    w.usize(output.len());
    for part in [front, back] {
        for byte in part {
            w.u8(*byte);
        }
    }
    w.u64(*total);
    w.bool(*exited);
    w.bool(*drained);
    w.option(*code, Writer::i32);
    w.option(*signal, Writer::i32);
    save_string_opt(w, failure.as_deref());
}

fn restore_kept(r: &mut Reader<'_>) -> Result<KeptOutput> {
    let len = r.usize_max(KEPT_MOST, "a command's kept output")?;
    let mut out = VecDeque::with_capacity(len);
    for _ in 0..len {
        out.push_back(r.u8()?);
    }
    Ok(KeptOutput::carried(out))
}

fn restore_result(r: &mut Reader<'_>, tab: &Tab) -> Result<ResultState> {
    let safe = restore_kept(r)?;
    let safe_total = r.u64()?;
    let mut maskers = [None, None];
    for masker in &mut maskers {
        *masker = r.option(|r| {
            let state = r.bytes()?;
            let mut fresh = tab
                .safety
                .policy
                .known_stream()
                .map_err(|_| crate::handover::error("the masking policy cannot make a stream"))?;
            fresh.resume(state).map_err(|err| crate::handover::error(err.to_string()))?;
            Ok(fresh)
        })?;
    }
    let [masker, second] = maskers;
    Ok(ResultState {
        safe,
        safe_total,
        masker,
        second,
        masking_failed: r.bool()?,
        finished_event: r.bool()?,
        output: restore_kept(r)?,
        total: r.u64()?,
        exited: r.bool()?,
        drained: r.bool()?,
        code: r.option(Reader::i32)?,
        signal: r.option(Reader::i32)?,
        failure: restore_string_opt(r)?,
        shell: false,
    })
}

fn save_command(w: &mut Writer, command: &Command) {
    let Command {
        id,
        state,
        changed: _,
        safety: _,
        tab_id: _,
        allowed: _,
        pane_signal: _,
        owner,
        watched,
    } = command;
    w.str(id);
    save_result(w, &state.lock().unwrap());
    w.bool(*owner);
    save_string_opt(w, watched.as_deref());
}

fn restore_command(r: &mut Reader<'_>, tab: &Tab) -> Result<Command> {
    let id = r.string()?;
    let state = restore_result(r, tab)?;
    Ok(Command {
        id,
        state: Mutex::new(state),
        changed: Condvar::new(),
        safety: tab.safety.clone(),
        tab_id: tab.id.clone(),
        allowed: tab.allowed.clone(),
        pane_signal: tab.pane_signal.clone(),
        owner: r.bool()?,
        watched: restore_string_opt(r)?,
    })
}

/// What one pane's thread handed back, as the state names it: the terminal's fd number (kept open across the
/// exec) and how far the thread had got.
fn save_released(w: &mut Writer, released: &Released) {
    let Released { master, pid, pending, eof, status } = released;
    w.i32(master.as_raw_fd());
    w.u32(*pid);
    w.bytes(pending);
    w.bool(*eof);
    w.bool(*status);
}

fn restore_released(r: &mut Reader<'_>, fds: Option<&mut Vec<RawFd>>) -> Result<Option<Released>> {
    let fd = r.i32()?;
    let pid = r.u32()?;
    let pending = r.bytes()?.to_vec();
    let (eof, status) = (r.bool()?, r.bool()?);
    let Some(fds) = fds else { return Ok(None) };
    // Each fd is taken once: a damaged state cannot make two panes own one terminal.
    let at = fds.iter().position(|kept| *kept == fd).ok_or_else(|| crate::handover::error(format!("fd {fd} was not handed over")))?;
    fds.swap_remove(at);
    // SAFETY: the fd was open in the old build and kept across the exec; it is owned by this pane alone.
    let master = unsafe { OwnedFd::from_raw_fd(fd) };
    crate::handover::update::inheritable(fd, crate::faults::planted("handover-leak-fd"));
    Ok(Some(Released { master, pid, pending, eof, status }))
}

/// Layout saves are held: an update that ends the shells is under way (see [`Engine::hold_layout_saves`]).
static LAYOUT_SAVES_HELD: AtomicBool = AtomicBool::new(false);

impl Engine {
    /// Holds (or lets go of) the saving of the layout file: an update that ends the shells holds it before the first
    /// pane ends, so the file keeps the tabs the new build restores; one that gives up lets go again.
    pub fn hold_layout_saves(&self, hold: bool) {
        LAYOUT_SAVES_HELD.store(hold, Ordering::Release);
    }

    /// Whether the layout must not be saved now: held for an update, or the server is stopping or has stopped, when
    /// the workspace empties without the user closing anything.
    /// The planted faults `handover-no-layout-hold` and `layout-save-not-held` never hold them.
    pub fn layout_saves_held(&self) -> bool {
        if crate::faults::planted("handover-no-layout-hold") || crate::faults::layout_save_not_held() {
            return false;
        }
        LAYOUT_SAVES_HELD.load(Ordering::Acquire) || self.0.1.stop.load(Ordering::Acquire) || self.0.0.lock().unwrap().shutdown
    }

    /// The shells an update would end, and how many of them run a command (their terminal's foreground group is
    /// not the shell's own): the numbers an update's warning gives.
    pub fn shell_counts(&self) -> (usize, usize) {
        let tabs: Vec<Arc<Tab>> = self.0.0.lock().unwrap().tabs.values().cloned().collect();
        let mut counts = (0, 0);
        for tab in tabs {
            if let Some(process) = tab.process.lock().unwrap().as_ref() {
                counts.0 += 1;
                let group = process.foreground_group();
                if group > 0 && group != process.pid() as i32 {
                    counts.1 += 1;
                }
            }
        }
        counts
    }

    /// Takes every terminal back from its thread and writes the whole engine. Refused while a coding agent runs
    /// in Blocks view (its protocol connection cannot be carried) unless the planted fault `handover-ignore-acp`
    /// skips the check. On an error every terminal is already given back.
    pub fn handover_save(&self) -> std::result::Result<Handover, CoreError> {
        // The logs write everything queued first, and their writer looks sessions up, so this comes before the lock.
        let logs = self.logs_handover_state();
        // The planted fault `handover-drops-runners` hands no runner sessions over.
        let mut runners = self.save_runners();
        if crate::faults::planted("handover-drops-runners") {
            runners.panes.clear();
        }
        let state = self.0.0.lock().unwrap();
        if !crate::faults::planted("handover-ignore-acp")
            && let Some(tab) = state.tabs.values().find(|tab| tab.agent.lock().unwrap().is_some())
        {
            return Err(error(
                "update_refused",
                format!("An agent in Blocks view is running in pane {}; update between its turns.", tab.id),
            ));
        }
        let mut released = Vec::new();
        let tabs: Vec<Arc<Tab>> = state.tabs.values().cloned().collect();
        for tab in &tabs {
            let process = tab.process.lock().unwrap().take();
            let Some(process) = process else { continue };
            let current = tab.commands.lock().unwrap().current.clone();
            let command = current.and_then(|id| tab.commands.lock().unwrap().all.get(&id).cloned());
            match (process.release(), command) {
                (Some(back), Some(command)) => released.push((tab.clone(), command, back)),
                // The pane's program had ended and its output was read: its thread is gone and nothing is carried.
                (None, _) => {},
                (Some(back), None) => {
                    drop(state);
                    Handover { state: Vec::new(), fds: Vec::new(), released }.resume();
                    drop(back);
                    return Err(error("update_failed", format!("pane {} has a terminal but no command", tab.id)));
                },
            }
        }
        let mut w = Writer::new();
        write_header(&mut w);
        // From version 5 on, the instance this server serves, which the new build goes on serving. The planted fault
        // `handover-drops-profile` names `main` whatever the instance.
        if crate::handover::written_version() >= 5 {
            let name = if crate::faults::planted("handover-drops-profile") { crate::instance::MAIN } else { crate::instance::name() };
            w.str(name);
        }
        // From version 6 on, the logs' folders and the runner sessions' panes: the new build goes on writing in the
        // same folders, and a runner session stays one.
        if crate::handover::written_version() >= 6 {
            w.str(&logs);
            w.str(&runners.panes);
        }
        // The session settings are read again from the config by the new build; the clients' views belong to their
        // connections and are built again when they connect. Of the pane door only `started_from` is kept (after the
        // tabs); grants and questions end with the server that gave them, as they do at a restart. Side shells are not
        // carried: like a restart, an update ends them. From version 7 on the window groups follow, after the pane door.
        let State { tabs, next_tab, next_command, shutdown: _, workspace, clients, settings: _, pane_door, sides: _, windows } =
            &*state;
        w.u64(*next_tab);
        w.u64(*next_command);
        save_serde(&mut w, workspace);
        clients.save(&mut w);
        w.seq(platform::pty_roots_export().into_iter(), |w, (pid, start)| {
            w.i32(pid);
            w.option(start, Writer::u64);
        });
        self.0.1.save(&mut w);
        w.seq(tabs.values(), |w, tab| {
            let carried = released.iter().find(|(owner, ..)| Arc::ptr_eq(owner, tab)).map(|(_, command, back)| (command, back));
            save_tab(w, tab, carried);
        });
        pane_door.save_carried(&mut w);
        if crate::handover::written_version() >= 7 {
            windows.save(&mut w);
        }
        // From version 8 on, the values kept on the sessions.
        if crate::handover::written_version() >= 8 {
            clients.save_values(&mut w);
        }
        // From version 9 on, the runs of the runner sessions and their queues.
        if crate::handover::written_version() >= 9 {
            w.bytes(&runners.runs);
        }
        let fds = released.iter().map(|(_, _, back)| back.master.as_raw_fd()).collect();
        drop(state);
        Ok(Handover { state: w.into_bytes(), fds, released })
    }

    /// Builds the engine a previous build saved, adopting each pane's terminal from the fds it kept open. `fds` are
    /// the fd numbers that may have been handed over; each one the state names is taken out of the list, and any
    /// it does not name stay open for the caller. Reads the engine's part of the state and stops after it.
    pub fn handover_restore(r: &mut Reader<'_>, fds: &mut Vec<RawFd>) -> Result<Engine> {
        Ok(restore_engine(r, Some(fds))?.1.expect("an engine is built when fds are given"))
    }

    /// Reads the engine's part of a saved state the way [`Engine::handover_restore`] does, building every
    /// terminal, but adopts nothing: the check a new build runs before an old one hands over.
    pub fn handover_check(r: &mut Reader<'_>) -> Result<u32> {
        restore_engine(r, None).map(|(version, _)| version)
    }
}

/// Reads the engine's part of a state, giving the version it was written in and, with `fds`, the engine.
fn restore_engine(r: &mut Reader<'_>, mut fds: Option<&mut Vec<RawFd>>) -> Result<(u32, Option<Engine>)> {
    {
        let version = crate::handover::read_header(r)?;
        if version >= 5 {
            let name = r.string()?;
            if name.is_empty() || name.len() > 32 || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') {
                return Err(crate::handover::error("the saved instance name is not one"));
            }
            // A take-over goes on as the instance the old build served; a check only reads it.
            if fds.is_some() {
                crate::instance::set_name(&name);
            }
        }
        let (logs, runners) = if version >= 6 { (r.string()?, r.string()?) } else { (String::new(), String::new()) };
        let next_tab = r.u64()?;
        let next_command = r.u64()?;
        let workspace = restore_serde(r, "workspace")?;
        let mut clients = super::sessions::Clients::restore(r)?;
        let roots = r.seq(5, |r| Ok((r.i32()?, r.option(Reader::u64)?)))?;
        // Every tab's access switch, made as the events refer to them and given to the tab when it is read.
        let switches: RefCell<BTreeMap<String, Arc<AtomicBool>>> = RefCell::new(BTreeMap::new());
        let switch = |tab_id: &str| -> Option<Arc<AtomicBool>> {
            Some(switches.borrow_mut().entry(tab_id.to_owned()).or_insert_with(|| Arc::new(AtomicBool::new(false))).clone())
        };
        let safety = Arc::new(events::Safety::restore(r, &switch)?);
        // What the logs and the runner sessions need, kept until the server starts them (`start_logs`,
        // `adopt_handed_runners`).
        *safety.logs_handed.lock().unwrap() = Some(logs).filter(|state| !state.is_empty());
        let mut runners = super::runner::HandedRunners::of_panes(&runners);
        let focus = Arc::new(Mutex::new(None));
        let mut adopt = Vec::new();
        let tabs = r.seq(64, |r| {
            let (tab, carried) = restore_tab(r, version, &safety, &focus, &switch, fds.as_deref_mut())?;
            if let Some(carried) = carried {
                adopt.push((tab.clone(), carried));
            }
            Ok((tab.id.clone(), tab))
        })?;
        if tabs.len() > MAX_TABS {
            return Err(crate::handover::error("too many panes"));
        }
        // Before any limit for finished commands is known, so no run is cut by it. The planted fault
        // `runs-forgotten-on-update` leaves the runs' panes unmarked until they are adopted.
        for (id, tab) in &tabs {
            let runs = runners.panes().contains(id) && !crate::faults::planted("runs-forgotten-on-update");
            tab.runs.store(runs, Ordering::Release);
        }
        // Read before a check stops here, so the bytes after it are the update's trailer.
        let pane_door = super::sessions_pane::PaneDoor::restore_carried(r, version)?;
        // From version 7 on, the window groups; an older state's panes are loose until a window takes them.
        let now = std::time::Instant::now();
        let windows = if version >= 7 {
            super::window_groups::Windows::restore(r, now)?
        } else {
            super::window_groups::Windows::before_groups(tabs.iter().map(|(id, _)| id.clone()), now)
        };
        // From version 8 on, the values kept on the sessions; an older build kept none.
        if version >= 8 {
            clients.restore_values(r)?;
        }
        // From version 9 on, the runs; an older build's runner sessions come without any.
        if version >= 9 {
            let mut runs = Reader::new(r.bytes()?);
            runners.restore_runs(&mut runs)?;
            runs.finish()?;
        }
        *safety.runners_handed.lock().unwrap() = Some(runners);
        if fds.is_none() {
            return Ok((version, None));
        }
        platform::pty_roots_import(roots).map_err(|err| crate::handover::error(err.to_string()))?;
        let engine = Engine(Arc::new(Inner(
            Mutex::new(State {
                tabs: tabs.into_iter().collect(),
                next_tab,
                next_command,
                shutdown: false,
                workspace,
                clients,
                settings: super::sessions::SessionSettings::default(),
                pane_door,
                sides: BTreeMap::new(),
                windows,
            }),
            safety,
            Mutex::new(None),
            focus,
        )));
        engine.start_monitor();
        for (tab, (command, released)) in adopt {
            let (rows, cols) = { let size = tab.terminal.lock().unwrap().size; (size.0, size.1) };
            let process = platform::adopt(released, rows, cols, command, tab.clone())
                .map_err(|err| crate::handover::error(format!("pane {}: {err}", tab.id)))?;
            *tab.process.lock().unwrap() = Some(process);
        }
        Ok((version, Some(engine)))
    }
}

fn save_tab(w: &mut Writer, tab: &Tab, carried: Option<(&Arc<Command>, &Released)>) {
    let Tab {
        allowed,
        permission,
        safety: _,
        id,
        last_output,
        last_input,
        was_waiting,
        closed,
        lifecycle: _,
        terminal,
        commands,
        process: _,
        actions,
        last_actor,
        agent_tool,
        agent: _,
        ai,
        tool_armed,
        pane_signal: _,
        masked_line: _,
        reader_cache: _,
        side: _,
        // Not carried: the runner sessions' panes are named with their runs.
        runs: _,
        reports,
        // Masked anew by the next build.
        shown_commands: _,
    } = tab;
    w.str(id);
    w.bool(allowed.load(Ordering::Acquire));
    w.u64(permission.load(Ordering::Acquire));
    terminal.lock().unwrap().save(w);
    // The planted fault `state-keeps-mirror`: a second copy of the terminal, as the masked mirror was saved before
    // version 4, in a state that says version 4.
    if crate::faults::planted("state-keeps-mirror") {
        terminal.lock().unwrap().save(w);
    }
    save_ago(w, *last_output.lock().unwrap());
    save_ago_opt(w, *last_input.lock().unwrap());
    w.bool(was_waiting.load(Ordering::Acquire));
    w.bool(closed.load(Ordering::Acquire));
    {
        let commands = commands.lock().unwrap();
        let Commands { driver: _, current, all } = &*commands;
        save_string_opt(w, current.as_deref());
        w.seq(all.values(), |w, command| save_command(w, command));
    }
    w.option(carried, |w, (command, released)| {
        w.str(&command.id);
        save_released(w, released);
    });
    actions.lock().unwrap().save(w);
    w.str(&last_actor.lock().unwrap());
    save_string_opt(w, agent_tool.lock().unwrap().as_deref());
    ai.lock().unwrap().save(w);
    w.bool(tool_armed.load(Ordering::Acquire));
    // From version 10 on, the terminal's token and its programs' resume reports: they go on using the token.
    if crate::handover::written_version() >= 10 {
        reports.lock().unwrap().save(w);
    }
}

type Carried = (Arc<Command>, Released);

fn restore_tab(
    r: &mut Reader<'_>,
    version: u32,
    safety: &Arc<events::Safety>,
    focus: &Arc<Mutex<Option<(u64, String)>>>,
    switch: &dyn Fn(&str) -> Option<Arc<AtomicBool>>,
    fds: Option<&mut Vec<RawFd>>,
) -> Result<(Arc<Tab>, Option<Carried>)> {
    let id = r.string()?;
    let allowed = switch(&id).ok_or_else(|| crate::handover::error("no access switch"))?;
    allowed.store(r.bool()?, Ordering::Release);
    let permission = AtomicU64::new(r.u64()?);
    let mut terminal = Terminal::restore(r, version)?;
    terminal.set_focus_tracker(focus.clone());
    // Before version 4 a masked mirror of the terminal followed, for agents' blocks; blocks are masked when read now.
    if version < 4 {
        Terminal::restore(r, version)?;
    }
    if crate::faults::planted("handover-skip-mode") {
        terminal.reset(false);
    }
    if crate::faults::planted("handover-drop-parser") {
        terminal.drop_parsers();
    }
    let mut tab = Tab {
        allowed,
        permission,
        safety: safety.clone(),
        id,
        last_output: Mutex::new(restore_ago(r)?),
        last_input: Mutex::new(restore_ago_opt(r)?),
        was_waiting: AtomicBool::new(r.bool()?),
        closed: AtomicBool::new(r.bool()?),
        lifecycle: Mutex::new(()),
        terminal: Mutex::new(terminal),
        commands: Mutex::new(Commands { driver: None, current: None, all: BTreeMap::new() }),
        process: Mutex::new(None),
        actions: Mutex::new(actions::ActionState::default()),
        last_actor: Mutex::new(String::new()),
        agent_tool: Mutex::new(None),
        masked_line: Mutex::new(None),
        agent: Mutex::new(None::<Arc<agent_session::AgentSession>>),
        ai: Mutex::new(ai_help::Conversation::default()),
        tool_armed: AtomicBool::new(false),
        pane_signal: Arc::new(window_changes::WindowSignal::new()),
        reader_cache: Mutex::new(None),
        shown_commands: Mutex::default(),
        side: AtomicBool::new(false),
        runs: AtomicBool::new(false),
        reports: Mutex::default(),
    };
    let current = restore_string_opt(r)?;
    let all = r.seq(64, |r| restore_command(r, &tab).map(|command| (command.id.clone(), Arc::new(command))))?;
    if all.len() > MAX_COMMANDS {
        return Err(crate::handover::error("too many commands"));
    }
    let all: BTreeMap<String, Arc<Command>> = all.into_iter().collect();
    if current.as_ref().is_some_and(|id| !all.contains_key(id)) {
        return Err(crate::handover::error("a pane's current command is not saved"));
    }
    let carried = r
        .option(|r| {
            let command_id = r.string()?;
            let command =
                all.get(&command_id).cloned().ok_or_else(|| crate::handover::error("a terminal's command is not saved"))?;
            let released = restore_released(r, fds)?;
            // An older build kept 8 MiB of its shells' output: what is too much goes once the settings are read.
            if let Some(released) = &released
                && command.owner
                && let Some(argv) = i32::try_from(released.pid).ok().and_then(platform::process_arguments)
                && crate::shell::starts_shell(&argv, &crate::shell::users_shell())
            {
                command.carried_shell();
            }
            Ok(released.map(|released| (command, released)))
        })?
        .flatten();
    tab.commands = Mutex::new(Commands { driver: None, current, all });
    tab.actions = Mutex::new(actions::ActionState::restore(r)?);
    tab.last_actor = Mutex::new(r.string()?);
    tab.agent_tool = Mutex::new(restore_string_opt(r)?);
    tab.ai = Mutex::new(ai_help::Conversation::restore(r)?);
    tab.tool_armed = AtomicBool::new(r.bool()?);
    // A terminal an older build opened has no token until its shell is a new one.
    if version >= 10 {
        tab.reports = Mutex::new(crate::program_resume::Reports::restore(r)?);
    }
    Ok((Arc::new(tab), carried))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{Duration, Instant};

    struct Session(Engine);
    impl Drop for Session {
        fn drop(&mut self) {
            self.0.shutdown();
        }
    }

    fn wait_for(what: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !what() {
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_running_program_goes_on_in_the_restored_engine() {
        let old = Engine::new();
        let tab = old.request("open_tab", &json!({"rows": 8, "cols": 80, "allow_agent": true}), true).unwrap()["tab_id"]
            .as_str().unwrap().to_owned();
        let argv = ["sh", "-c", "stty -echo; printf ready; IFS= read -r line; printf 'got:%s' \"$line\"; exit 7"];
        let command = old.request("run", &json!({"tab_id": tab, "argv": argv, "cwd": "/"}), true).unwrap()["command_id"]
            .as_str().unwrap().to_owned();
        let output = |engine: &Engine| {
            engine.request("get_output", &json!({"tab_id": tab, "command_id": command, "offset": 0, "limit": 1024,
                "encoding": "utf8"}), true).unwrap()["data"].as_str().unwrap().to_owned()
        };
        wait_for(|| output(&old) == "ready");
        let info = old.owner_request("terminal_info", &json!({"tab_id": tab})).unwrap();
        // Typed before the update, written after it.
        old.input(&tab, b"hel").unwrap();
        let ops = |engine: &Engine| {
            [engine.request("list_tabs", &json!({}), true).unwrap(),
             engine.owner_request("snapshot", &json!({"tab_id": tab})).unwrap(),
             engine.owner_request("permission_get", &json!({"tab_id": tab})).unwrap()]
        };
        let before = ops(&old);

        let (state, mut fds) = old.handover_save().unwrap().for_exec();
        drop(old);
        let mut r = Reader::new(&state);
        let new = Session(Engine::handover_restore(&mut r, &mut fds).unwrap());
        r.finish().unwrap();
        assert!(fds.is_empty());
        let new = &new.0;
        assert_eq!(ops(new), before);
        assert_eq!(new.owner_request("terminal_info", &json!({"tab_id": tab})).unwrap()["pid"], info["pid"]);

        new.input(&tab, b"lo\r").unwrap();
        let done = new.request("wait", &json!({"tab_id": tab, "command_id": command, "timeout_ms": 5000}), true).unwrap();
        assert_eq!((done["done"].clone(), done["exit_code"].clone()), (json!(true), json!(7)));
        assert_eq!(output(new), "readygot:hello");
    }

    #[test]
    fn an_update_that_does_not_happen_gives_the_terminals_back() {
        let session = Session(Engine::new());
        let engine = &session.0;
        let tab = engine.request("open_tab", &json!({"rows": 8, "cols": 80}), true).unwrap()["tab_id"]
            .as_str().unwrap().to_owned();
        let command = engine.request("run", &json!({"tab_id": tab, "argv": ["sh", "-c", "read x; echo got:$x"], "cwd": "/"}), true)
            .unwrap()["command_id"].as_str().unwrap().to_owned();
        engine.handover_save().unwrap().resume();
        engine.input(&tab, b"back\r").unwrap();
        let done = engine.request("wait", &json!({"tab_id": tab, "command_id": command, "timeout_ms": 5000}), true).unwrap();
        assert_eq!(done["exit_code"], 0);
    }
}
