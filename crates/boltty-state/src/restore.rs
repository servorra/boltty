//! Restore after a restart: the session server keeps what it can rebuild after a reboot, and brings it back when it
//! starts again (designs/one-boltty-plan.md part 2, mockups/restore.html).
//!
//! What is kept, in `$XDG_STATE_HOME/boltty/restore/<id of the socket path>/` (the folder 0700, every file 0600, each
//! written whole through a temporary file and a rename): `state.json`, with the tabs, splits, names, each pane's
//! folder and size and what ran in it; and one `<pane>.scrollback` per pane, its output as plain text, masked before
//! any of it reaches a file (boltty-core's `restore_support`). A server on another socket keeps its own folder.
//!
//! When it is written: the layout one second after it changes; a pane's output every `restore_save_seconds` while it
//! has new output, when the last client leaves and when the server stops. A closed pane's file goes at once, and so
//! does output that was cleared; with `restore_layout` off or `restore_scrollback_lines` at 0 the files go.
//!
//! What comes back when a server starts with nothing open: the tabs and splits, each pane in its folder (in the home
//! folder when the folder is gone), with its saved output dimmed above the restored line. Programs start again only
//! from `restore_programs`, in a pane whose running command was exactly an entry, typing the entry from the settings;
//! agents only through their own `resume_command`. A pane whose folder is gone starts nothing. They start when the
//! first client connects, or as the server starts. If the server stopped during a restore, the next one brings back
//! tabs and text and starts nothing. A start that still waits (for the first client, or for its shell's first prompt)
//! stays in the state file, so a second restart before it does not lose it. An agent counts as running only while its
//! own command runs in the pane. A program that outlived the server is not started a second time. When a signal stops
//! the server (a logout or a shutdown), what ended in the last few seconds counts as still running: the same shutdown
//! ended it. A server that took over a running one (a handover) already has its panes and restores nothing.
//!
//! Each pane's restore id is kept in the state file and given to the pane that comes back in its place, so the pane's
//! saved AI conversation (boltty-core's `ai_store`) comes back with it; a pane whose folder is gone gets a new one, and
//! its old conversation stays until the age limit. A pane the user closes takes its conversation with it.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use boltty_core::{Engine, PaneFacts, RestoredWindow, Workspace, WorkspaceGroup, platform};
use serde_json::{Map, Value, json};

use crate::config::{AgentTool, Config, RestoreWhen};
use crate::layout_store::{self, Owner};

/// The most a pane's saved output may hold, and the most a state file may.
pub const OUTPUT_BYTES: usize = 1 << 20;
const STATE_BYTES: u64 = 4 << 20;
const STATE: &str = "state.json";
/// Present while a restore runs: a server that finds it knows the last restore did not finish.
const RESTORING: &str = "restoring";
const SCROLLBACK: &str = ".scrollback";
/// How long a restored pane's shell has to show its first prompt before a program would be typed.
const PROMPT_WAIT: Duration = Duration::from_secs(20);
/// How long a pane whose start is being typed is kept as running it, unless its program shows sooner: a little longer
/// than the wait for the prompt.
const START_WAIT: Duration = Duration::from_secs(25);
/// How long programs that end with their server's terminals have to do so, before a restarted server takes them for
/// ones that stay.
const HANGUP_WAIT: Duration = Duration::from_secs(2);
/// What ended at most this long before a signal stopped the server was ended by the same shutdown.
const ENDED_BY_SHUTDOWN: Duration = Duration::from_secs(5);

/// The settings the restore follows, from the config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub layout: bool,
    pub lines: usize,
    pub save_seconds: u64,
    pub programs: Vec<String>,
    pub when: RestoreWhen,
    pub agents: Vec<AgentTool>,
    /// The saved AI conversations' limits: days unused, MiB in all.
    pub conversation_days: u32,
    pub conversation_mib: u32,
}

impl Settings {
    pub fn of(config: &Config) -> Self {
        Settings {
            layout: config.restore_layout,
            lines: config.restore_scrollback_lines,
            save_seconds: config.restore_save_seconds,
            programs: config.restore_programs.clone(),
            when: config.restore_when,
            agents: config.agents.clone(),
            conversation_days: config.ai.number("ai_conversation_days").unwrap_or(30),
            conversation_mib: config.ai.number("ai_conversation_mib").unwrap_or(64),
        }
    }
}

/// Whether the planted fault `name` is set for this server (BOLTTY_CONTROL_FAULT).
fn fault(name: &str) -> bool {
    std::env::var("BOLTTY_CONTROL_FAULT").is_ok_and(|planted| planted == name)
}

/// The socket path's id: FNV-1a over its bytes, so the same path always names the same folder. The planted
/// `socket-ignored` gives every socket one folder.
fn socket_id(socket: &Path) -> String {
    if fault("socket-ignored") {
        return "0".repeat(16);
    }
    use std::os::unix::ffi::OsStrExt;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in socket.as_os_str().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The folder a server on `socket` keeps its restore in.
pub fn folder(socket: &Path) -> Option<PathBuf> {
    Some(crate::platform::state_folder()?.join("restore").join(socket_id(socket)))
}

/// A Unix time as the restored line words it: "today 14:32", "yesterday 09:05" or "on 2026-12-03 09:05".
fn when_saved(saved: i64) -> String {
    let local = |secs: i64| {
        let secs = secs as libc::time_t;
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        // SAFETY: localtime_r writes only into the tm we own.
        let ok = !unsafe { libc::localtime_r(&secs, &mut tm) }.is_null();
        ok.then_some((tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min))
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let (Some(then), Some(today), Some(yesterday)) = (local(saved), local(now), local(now - 86_400)) else {
        return String::new();
    };
    let clock = format!("{:02}:{:02}", then.3, then.4);
    if (then.0, then.1, then.2) == (today.0, today.1, today.2) {
        format!("today {clock}")
    } else if (then.0, then.1, then.2) == (yesterday.0, yesterday.1, yesterday.2) {
        format!("yesterday {clock}")
    } else {
        format!("on {:04}-{:02}-{:02} {clock}", then.0, then.1, then.2)
    }
}

/// The restored line: "── Restored after restart · saved today 14:32 ──".
pub fn restored_line(saved: i64) -> String {
    format!("\u{2500}\u{2500} Restored after restart \u{b7} saved {} \u{2500}\u{2500}", when_saved(saved))
}

/// A folder as the pane's line names it: "~/..." inside the home folder.
fn short(folder: &str) -> String {
    let home = platform::home_dir().map(|home| home.to_string_lossy().into_owned()).unwrap_or_default();
    crate::blocks::home_short(folder, Some(&home))
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Writes `bytes` to `path` whole: a private temporary file in the same folder, synced, then renamed over it. The
/// planted `world-readable` leaves the file readable by everyone.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let dir = path.parent().ok_or("invalid restore path")?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    let temp = dir.join(format!(".{}-{}-{stamp}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("file"), std::process::id()));
    let result = (|| {
        let mut file = platform::create_private_file(&temp).map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        if fault("world-readable") {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temp, fs::Permissions::from_mode(0o644)).map_err(|e| e.to_string())?;
        }
        fs::rename(&temp, path).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Reads a private file of at most `most` bytes: Err(true) when it is larger, Err(false) when it cannot be read.
fn read_capped(path: &Path, most: u64) -> Result<Vec<u8>, bool> {
    let mut file = platform::read_private_file(path).map_err(|_| false)?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file).take(most + 1).read_to_end(&mut bytes).map_err(|_| false)?;
    if bytes.len() as u64 > most {
        return Err(true);
    }
    Ok(bytes)
}

/// One pane as the state file keeps it.
#[derive(Clone, Debug, Default)]
struct Pane {
    cwd: String,
    rows: usize,
    cols: usize,
    command: Option<String>,
    agent: Option<String>,
    /// The process that ran the command.
    process: Option<Running>,
    acp: bool,
    /// The pane's restore id: 32 lowercase hex digits.
    restore_id: Option<String>,
    /// The pane's own mode, when it has one: true for a window's Classic pane (the shell's own prompt), false for an
    /// editor pane while every pane is classic.
    classic: Option<bool>,
}

/// A process as the state file names it: the start time tells it from a later one with its pid, the boot id from one of
/// another boot.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Running {
    pid: u32,
    start: u64,
    boot_id: String,
}

impl Running {
    /// From the state file; None unless every value is there and has its type.
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            pid: value["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok())?,
            start: value["start"].as_u64()?,
            boot_id: value["boot_id"].as_str()?.to_owned(),
        })
    }

    /// The process `pid` started at `start`, of this boot.
    fn now(pid: u32, start: u64) -> Option<Self> {
        Some(Self { pid, start, boot_id: platform::boot_id()? })
    }

    /// Whether the process, one of this boot, has not ended.
    fn runs(&self) -> bool {
        platform::process_running(self.pid) && platform::process_start(self.pid) == Some(self.start)
    }

    /// Whether this very process still runs, as the user's: it outlived the server that had its terminal. The planted
    /// `survivor-ignored` never finds one, and `survivor-by-pid-alone` takes any process with the pid.
    fn alive(&self) -> bool {
        if fault("survivor-ignored") || !platform::process_running(self.pid) {
            return false;
        }
        fault("survivor-by-pid-alone")
            || (platform::boot_id().as_ref() == Some(&self.boot_id)
                && self.runs()
                && platform::process_is_ours(self.pid))
    }
}

/// Whether `id` is a restore id the server made: 32 lowercase hex digits.
fn restore_id(id: &Value) -> Option<String> {
    let hex = |id: &&str| id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    id.as_str().filter(hex).map(str::to_owned)
}

/// A checked state file: its groups, the active group, each pane by its saved id, the sessions' handles, and when it
/// was saved. A pane's folder is not checked here: a folder that is gone is the restore's to handle, pane by pane.
struct Saved {
    groups: Vec<WorkspaceGroup>,
    active: usize,
    panes: BTreeMap<String, Pane>,
    handles: BTreeMap<String, String>,
    saved_at: i64,
    /// The window groups, beside the groups (never inside one, so an older server reads the file as before).
    windows: Vec<SavedWindow>,
}

/// A window group as the state file keeps it: its id, whether it was open, and its tabs by their first pane.
struct SavedWindow {
    id: String,
    open: bool,
    tabs: Vec<String>,
    focused_at: u64,
    closed_at: Option<u64>,
}

/// The state file's window groups. An entry that cannot be read is left out, and a tab that names no saved pane or is
/// given twice is dropped from it: the tabs themselves come back either way, in no window. The planted fault
/// `corrupt-windows-panics` refuses the whole file instead.
fn saved_windows(value: &Value, panes: &BTreeMap<String, Pane>) -> Result<Vec<SavedWindow>, String> {
    let mut windows = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in value.as_array().into_iter().flatten() {
        let (Some(id), Some(state)) = (entry["id"].as_str(), entry["state"].as_str()) else { continue };
        if !matches!(state, "open" | "closed") {
            continue;
        }
        let mut tabs = Vec::new();
        for tab in entry["tabs"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !panes.contains_key(tab) || !seen.insert(tab.to_owned()) {
                if fault("corrupt-windows-panics") {
                    return Err("invalid saved windows".into());
                }
                continue;
            }
            tabs.push(tab.to_owned());
        }
        windows.push(SavedWindow {
            id: id.to_owned(),
            open: state == "open",
            tabs,
            focused_at: entry["focused_at"].as_u64().unwrap_or(0),
            closed_at: entry["closed_at"].as_u64(),
        });
    }
    Ok(windows)
}

fn parse_state(bytes: &[u8]) -> Result<Saved, String> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| format!("invalid saved state: {e}"))?;
    if value["version"] != 2 {
        return Err("unknown saved state version".into());
    }
    let mut groups: Vec<WorkspaceGroup> =
        serde_json::from_value(value["groups"].clone()).map_err(|e| format!("invalid saved groups: {e}"))?;
    for group in &mut groups {
        group.name = group.name.take().and_then(|name| boltty_core::tab_name::clean(&name));
    }
    let active = value["active"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("invalid saved active group")?;
    if groups.len() > boltty_core::MAX_TERMINALS_CAP || (!groups.is_empty() && active >= groups.len()) {
        return Err("invalid saved active group".into());
    }
    let mut ids = BTreeSet::new();
    for group in &groups {
        for leaf in group.layout.leaves() {
            if leaf.is_empty() || !ids.insert(leaf.clone()) || ids.len() > boltty_core::MAX_TERMINALS_CAP {
                return Err("invalid saved pane ids".into());
            }
        }
        if !group.layout.contains(&group.focus) {
            return Err("invalid saved focus".into());
        }
    }
    let terminals = value["terminals"].as_object().ok_or("invalid saved panes")?;
    if terminals.keys().cloned().collect::<BTreeSet<_>>() != ids {
        return Err("saved panes differ from the layout".into());
    }
    let text = |v: &Value, most: usize| {
        v.as_str().filter(|t| !t.is_empty() && t.len() <= most && !t.chars().any(char::is_control)).map(str::to_owned)
    };
    let mut panes = BTreeMap::new();
    for (id, pane) in terminals {
        let cwd = pane["cwd"].as_str().filter(|cwd| Path::new(cwd).is_absolute() && !cwd.contains('\0')).ok_or("invalid saved folder")?;
        let rows = pane["rows"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("invalid saved rows")?;
        let cols = pane["cols"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("invalid saved columns")?;
        if rows == 0 || cols == 0 || rows > 1000 || cols > 1000 || rows * cols > 250_000 {
            return Err("invalid saved size".into());
        }
        panes.insert(id.clone(), Pane {
            cwd: cwd.to_owned(),
            rows,
            cols,
            command: text(&pane["command"], 4096),
            agent: text(&pane["agent"], 256),
            process: Running::read(&pane["process"]),
            acp: pane["acp"] == true,
            restore_id: restore_id(&pane["restore_id"]),
            classic: pane["classic"].as_bool(),
        });
    }
    let mut handles = BTreeMap::new();
    if let Some(saved) = value["handles"].as_object() {
        for (id, handle) in saved {
            let handle = handle.as_str().filter(|h| boltty_core::plain_name(h)).ok_or("invalid saved handle")?;
            if panes.contains_key(id) {
                handles.insert(id.clone(), handle.to_owned());
            }
        }
    }
    let saved_at = value["saved_at"].as_i64().unwrap_or(0);
    let windows = saved_windows(&value["windows"], &panes)?;
    Ok(Saved { groups, active, panes, handles, saved_at, windows })
}

/// A program or agent to start in a restored pane. One in a window that was closed waits until it is reopened.
struct Start {
    tab: String,
    text: String,
    ran: Ran,
}

/// What ran in a pane, as the state file keeps it: its command, the process, and its agent while that is the agent's
/// command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Ran {
    command: Option<String>,
    process: Option<Running>,
    agent: Option<String>,
}

/// What a pane was last seen running.
struct Seen {
    at: Instant,
    ran: Ran,
    /// The program's names, when the command was read from it rather than from the shell's marks.
    programs: Vec<String>,
}

/// The file name of a command line's first word: the program it starts.
fn program(command: &str) -> Option<&str> {
    Path::new(command.split_whitespace().next()?).file_name()?.to_str()
}

/// Whether the pane runs the program that the command line `line` starts. Without the shell integration's command line,
/// the names of the program that has the terminal decide.
fn runs(facts: &PaneFacts, line: &str) -> bool {
    let (Some(command), Some(own)) = (&facts.command, program(line)) else { return false };
    if facts.programs.is_empty() { program(command) == Some(own) } else { facts.programs.iter().any(|name| name == own) }
}

/// Whether `facts` show the pane's agent running: the program of its own command or of its resume command.
fn agent_runs(facts: &PaneFacts, agents: &[AgentTool]) -> bool {
    // The planted `ended-agent-resumed` keeps the agent for as long as the pane has its name.
    if facts.acp || fault("ended-agent-resumed") {
        return true;
    }
    let Some(agent) = agents.iter().find(|agent| Some(&agent.name) == facts.agent.as_ref()) else { return false };
    runs(facts, &agent.command) || agent.resume_command.as_ref().is_some_and(|resume| runs(facts, resume))
}

/// What the server's restore keeps between its looks.
struct Kept {
    settings: Settings,
    /// The state file's bytes as last written, so an unchanged state is not written again.
    state: Option<Vec<u8>>,
    /// When the state last changed, and the bytes it changed to: written a second after.
    state_changed: Option<(Instant, Vec<u8>)>,
    /// Each pane's output as last saved: when, and the history size then (a smaller one means it was cleared).
    saved: HashMap<String, (Instant, usize)>,
    /// The panes with a file now.
    files: BTreeSet<String>,
    last_pass: Instant,
    /// The named clients that had arrived and left at the last look (the engine's counts).
    arrived: u64,
    gone: u64,
    /// Starts waiting for the first client, and those of closed windows waiting for theirs to open.
    pending: Vec<Start>,
    /// Starts typed, or waiting for their shell's first prompt, by pane, and since when: the state keeps what the pane
    /// ran before until the start's own program runs (the shell's start-up files may run others first).
    typed: HashMap<String, (Instant, Start)>,
    /// What each pane was last seen running.
    ran: HashMap<String, Seen>,
    /// The agent each pane was last seen running: it stays the pane's until its process has ended.
    agents: HashMap<String, Ran>,
    /// A client has connected since the restore: a waiting start goes once its window is open.
    released: bool,
    /// The restore at start has run (nothing is saved before it, so an empty start never overwrites the saved state).
    ready: bool,
    /// Saves were held at the last look (an update ending the shells, or the server stopping).
    held: bool,
    /// The save that follows a takeover waits until the server serves (`save_after_takeover`); nothing is saved
    /// before it.
    save_due: bool,
    /// The panes open at the last look: one gone since, with nothing held, was closed.
    panes: BTreeSet<String>,
}

/// The session server's restore after a restart.
pub struct Restore {
    engine: Engine,
    folder: PathBuf,
    socket: PathBuf,
    kept: Mutex<Kept>,
}

impl Restore {
    /// The restore of the server on `socket`, or None when there is no state folder.
    pub fn new(engine: Engine, socket: &Path, settings: Settings) -> Option<Self> {
        engine.configure_conversations(settings.conversation_days, settings.conversation_mib);
        Some(Restore {
            engine,
            folder: folder(socket)?,
            socket: socket.to_owned(),
            kept: Mutex::new(Kept {
                settings,
                state: None,
                state_changed: None,
                saved: HashMap::new(),
                files: BTreeSet::new(),
                last_pass: Instant::now(),
                arrived: 0,
                gone: 0,
                pending: Vec::new(),
                typed: HashMap::new(),
                ran: HashMap::new(),
                agents: HashMap::new(),
                released: false,
                ready: false,
                held: false,
                save_due: false,
                panes: BTreeSet::new(),
            }),
        })
    }

    /// The folder, created private (0700) with its parents in the state folder.
    fn ensure_folder(&self) -> Result<(), String> {
        let restore = self.folder.parent().ok_or("invalid restore folder")?;
        let base = restore.parent().ok_or("invalid restore folder")?;
        fs::create_dir_all(base.parent().ok_or("invalid restore folder")?).map_err(|e| e.to_string())?;
        for folder in [base, restore, &self.folder] {
            platform::create_private_directory(folder).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn file(&self, pane: &str) -> PathBuf {
        self.folder.join(format!("{pane}{SCROLLBACK}"))
    }

    /// The panes that have a scrollback file in the folder now.
    fn files_on_disk(&self) -> BTreeSet<String> {
        fs::read_dir(&self.folder)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| entry.file_name().to_str().and_then(|name| name.strip_suffix(SCROLLBACK)).map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Removes every file of the restore (the planted `files-left` leaves them).
    fn remove_all(&self, kept: &mut Kept) {
        if fault("files-left") {
            return;
        }
        for pane in self.files_on_disk() {
            let _ = fs::remove_file(self.file(&pane));
        }
        kept.files.clear();
        kept.saved.clear();
        if !kept.settings.layout {
            let _ = fs::remove_file(self.folder.join(STATE));
            kept.state = None;
        }
    }

    /// Takes new settings; with the layout off or no lines kept, the files go at once.
    pub fn configure(&self, settings: Settings) {
        let mut kept = self.kept.lock().unwrap();
        if kept.settings == settings {
            return;
        }
        // A limit changed in the config file applies from the next write, without a restart (the planted
        // `conversation-limits-at-start` keeps the limits the server started with).
        if !fault("conversation-limits-at-start") {
            self.engine.configure_conversations(settings.conversation_days, settings.conversation_mib);
        }
        kept.settings = settings;
        if !kept.settings.layout || kept.settings.lines == 0 {
            self.remove_all(&mut kept);
        }
    }

    /// Brings back what the last server on this socket kept, once, before the socket opens: only on a server with
    /// nothing open (a server that took over a running one has its panes already). Says in a notice what could not
    /// come back.
    pub fn restore_at_start(&self) {
        self.start(false);
    }

    /// As `restore_at_start`, for a server that took over a running one: everything but the save that follows, which
    /// reads every pane's processes and output. That save is left to `save_after_takeover`, once the server serves, so
    /// the first client after an update is not kept waiting for it. The planted `session-members-full-scan` saves
    /// here, before the server serves, as it once did.
    pub fn take_over_at_start(&self) {
        self.start(!fault("session-members-full-scan"));
    }

    /// The save `take_over_at_start` left, if it is still due. The server calls this once it serves.
    pub fn save_after_takeover(&self) {
        let due = std::mem::take(&mut self.kept.lock().unwrap().save_due);
        if due {
            self.save_now(true);
        }
    }

    fn start(&self, defer_save: bool) {
        let result = self.restore_inner();
        self.engine.conversations_at_start();
        let mut kept = self.kept.lock().unwrap();
        kept.ready = true;
        kept.panes = self.engine.tab_ids().into_iter().collect();
        if let Err(message) = result {
            eprintln!("boltty: restore: {message}");
        }
        drop(kept);
        // The old panes' files are read, and a file with no pane is left from something else: they go (the planted
        // `files-kept` keeps them). The restored panes are kept at once under their new ids.
        if !fault("files-kept") {
            let panes: BTreeSet<String> = self.engine.tab_ids().into_iter().collect();
            for pane in self.files_on_disk() {
                if !panes.contains(&pane) {
                    let _ = fs::remove_file(self.file(&pane));
                }
            }
        }
        if defer_save {
            self.kept.lock().unwrap().save_due = true;
        } else {
            self.save_now(true);
        }
    }

    fn restore_inner(&self) -> Result<(), String> {
        let settings = self.kept.lock().unwrap().settings.clone();
        // A server that took over a running one (a handover) keeps its live panes and reads none of this. The planted
        // `handover-as-restart` restores on top of them.
        if !self.engine.tab_ids().is_empty() && !fault("handover-as-restart") {
            self.keep_restore_ids();
            return Ok(());
        }
        if !settings.layout {
            let mut kept = self.kept.lock().unwrap();
            self.remove_all(&mut kept);
            return Ok(());
        }
        self.ensure_folder()?;
        let state_path = self.folder.join(STATE);
        let bytes = match read_capped(&state_path, STATE_BYTES) {
            Ok(bytes) => bytes,
            Err(_) if !state_path.exists() => return self.migrate(),
            Err(_) => {
                self.engine.notice("The saved tabs could not be read. Boltty started fresh.");
                return Err("the state file could not be read".into());
            }
        };
        let saved = match parse_state(&bytes) {
            Ok(saved) => saved,
            Err(why) => {
                self.engine.notice("The saved tabs could not be read. Boltty started fresh.");
                return Err(why);
            }
        };
        if saved.groups.is_empty() {
            return Ok(());
        }
        let restoring = self.folder.join(RESTORING);
        let interrupted = restoring.exists() && !fault("programs-restarted");
        write_whole(&restoring, b"restoring\n")?;
        let result = self.bring_back(&saved, &settings, interrupted);
        let _ = fs::remove_file(&restoring);
        if interrupted {
            self.engine.notice(
                "Tabs and output are back; no program was started. The server stopped while restoring last time.",
            );
        }
        result
    }

    /// After a handover the panes are the same panes: each takes its restore id back from the state file.
    fn keep_restore_ids(&self) {
        let Ok(bytes) = read_capped(&self.folder.join(STATE), STATE_BYTES) else { return };
        let Ok(saved) = parse_state(&bytes) else { return };
        for (id, pane) in &saved.panes {
            if let Some(restore_id) = &pane.restore_id {
                self.engine.set_pane_restore_id(id, restore_id);
            }
        }
    }

    /// The 2.0 window's `layout.json`, read once on the default socket when there is no saved state, then removed.
    fn migrate(&self) -> Result<(), String> {
        let default = platform::default_socket().ok();
        if default.as_deref() != Some(self.socket.as_path()) && !fault("socket-ignored") {
            return Ok(());
        }
        let Some(old) = layout_store::default_path().filter(|path| path.exists()) else {
            return Ok(());
        };
        let result = layout_store::restore(&self.engine, &old, true);
        let _ = fs::remove_file(&old);
        result.map(drop)
    }

    /// Opens the saved panes, shows each one's output and line, sets the layout, and starts what was listed.
    fn bring_back(&self, saved: &Saved, settings: &Settings, interrupted: bool) -> Result<(), String> {
        let engine = &self.engine;
        let defaults = engine.call("v3.shell_defaults", json!({}))?;
        let home = defaults["home"].as_str().map(str::to_owned).or_else(|| platform::home_dir().map(|h| h.to_string_lossy().into_owned())).unwrap_or_else(|| "/".into());
        let line = if fault("restored-line-missing") { String::new() } else { restored_line(saved.saved_at) };
        let all_or_nothing = fault("all-or-nothing");
        let hangup = Instant::now() + HANGUP_WAIT;
        let mut ids = BTreeMap::new();
        let mut created = Vec::new();
        let mut skipped: Vec<(String, &str)> = Vec::new();
        let mut starts = Vec::new();
        let name_of = |old: &str| {
            saved.groups.iter().find(|g| g.layout.contains(old)).and_then(|g| g.name.clone()).unwrap_or_else(|| {
                let cwd = saved.panes.get(old).map(|p| p.cwd.as_str()).unwrap_or_default();
                Path::new(cwd).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| old.to_owned())
            })
        };
        let result = (|| {
            for group in &saved.groups {
                for old in group.layout.leaves() {
                    let pane = saved.panes.get(&old).ok_or("missing saved pane")?;
                    let tab = engine.call("open_tab", json!({"rows": pane.rows, "cols": pane.cols, "allow_agent": false}))?;
                    let id = tab["tab_id"].as_str().ok_or("missing new pane id")?.to_owned();
                    created.push(id.clone());
                    // The pane's saved output: skipped, and named in the notice, when it is too large or unreadable.
                    let text = if settings.lines == 0 {
                        String::new()
                    } else {
                        match read_capped(&self.file(&old), crate::restore::OUTPUT_BYTES as u64) {
                            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                            Err(true) => {
                                if all_or_nothing {
                                    return Err("a saved output is too large".to_owned());
                                }
                                skipped.push((name_of(&old), "larger than 1 MiB"));
                                String::new()
                            }
                            Err(false) if self.file(&old).exists() => {
                                skipped.push((name_of(&old), "could not be read"));
                                String::new()
                            }
                            Err(false) => String::new(),
                        }
                    };
                    let gone = !Path::new(&pane.cwd).is_dir();
                    if gone && all_or_nothing {
                        return Err("a saved folder is gone".to_owned());
                    }
                    // The planted `restored-pane-in-home` opens every pane in the home folder.
                    let cwd = if gone || fault("restored-pane-in-home") { home.clone() } else { pane.cwd.clone() };
                    let start = self.start_for(pane, settings);
                    let mut after = Vec::new();
                    if gone {
                        after.push(format!("{} is gone: this pane opened in your home folder.", short(&pane.cwd)));
                        if let Some(start) = &start {
                            after.push(format!("Not started here: {start}"));
                        }
                    }
                    // A program that outlived the server (only the server ended, and it ignored the hangup) is not
                    // started a second time.
                    let starts_here = start.is_some() && !gone && !interrupted;
                    let survives = starts_here
                        && pane.process.as_ref().is_some_and(|process| {
                            // The hangup of the old server's terminals reaches most programs only now.
                            while process.alive() && Instant::now() < hangup {
                                thread::sleep(Duration::from_millis(20));
                            }
                            process.alive()
                        });
                    if survives && let Some(name) = self.running_name(pane, settings) {
                        after.push(format!("Not started here: {name} is still running from before."));
                    }
                    engine.show_restored(&id, &text, &line, &after).map_err(|e| e.message)?;
                    // A pane's own mode comes back before its shell starts, so the first prompt already follows it.
                    if let Some(classic) = pane.classic {
                        engine.call("v3.pane_classic", json!({"tab_id": id, "classic": classic}))?;
                    }
                    engine.call("run", json!({"tab_id": id, "argv": defaults["argv"], "cwd": cwd}))?;
                    // The pane's saved AI conversation comes back with it, not when its folder is gone (the planted
                    // `restore-id-dropped` gives every pane a new id).
                    if !gone && !fault("restore-id-dropped")
                        && let Some(restore_id) = &pane.restore_id
                    {
                        engine.set_pane_restore_id(&id, restore_id);
                    }
                    if let Some(start) = start.filter(|_| starts_here && !survives) {
                        // The pane is the agent's again, as the one before the restart was (the planted
                        // `agent-lost-on-second-restart` leaves it without the name).
                        if let Some(agent) = &pane.agent
                            && !fault("agent-lost-on-second-restart")
                        {
                            // A name the server refuses leaves the pane without one; the restore goes on.
                            let _ = engine.call("v3.agent_tool_set", json!({"tab_id": id, "name": agent}));
                        }
                        let ran = Ran {
                            command: pane.command.clone(),
                            process: pane.process.clone(),
                            agent: pane.agent.clone(),
                        };
                        starts.push(Start { tab: id.clone(), text: start, ran });
                    }
                    ids.insert(old, id);
                }
            }
            let workspace = Owner::workspace_get(engine)?;
            let groups = saved
                .groups
                .iter()
                .map(|g| {
                    Ok(WorkspaceGroup {
                        layout: layout_store::remap(&g.layout, &ids)?,
                        focus: ids.get(&g.focus).ok_or("missing focus")?.clone(),
                        // The planted fault `tab-name-lost-on-move` brings the tab back without its name.
                        name: if fault("tab-name-lost-on-move") { None } else { g.name.clone() },
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Owner::workspace_set(engine, &Workspace { revision: workspace.revision, groups, active: saved.active })?;
            for (old, handle) in &saved.handles {
                if let Some(id) = ids.get(old) {
                    let _ = engine.call("v3.tab_rename", json!({"tab_id": id, "handle": handle}));
                }
            }
            // The window groups, each with the panes of its tabs as they are now. The planted fault
            // `restore-forgets-windows` leaves them out.
            if !fault("restore-forgets-windows") {
                let restored = saved
                    .windows
                    .iter()
                    .map(|window| RestoredWindow {
                        id: window.id.clone(),
                        open: window.open,
                        panes: saved
                            .groups
                            .iter()
                            .filter(|g| g.layout.leaves().iter().any(|leaf| window.tabs.contains(leaf)))
                            .flat_map(|g| g.layout.leaves())
                            .filter_map(|old| ids.get(&old).cloned())
                            .collect(),
                        focused_at: window.focused_at,
                        closed_at: window.closed_at,
                        saved_at: u64::try_from(saved.saved_at).ok().filter(|&at| at > 0),
                    })
                    .collect();
                engine.windows_restored(restored);
            }
            Ok(())
        })();
        if result.is_err() {
            for id in created {
                let _ = engine.call("close_tab", json!({"tab_id": id}));
            }
            self.engine.notice("The saved tabs could not be read. Boltty started fresh.");
            return result;
        }
        if !skipped.is_empty() {
            let names: Vec<String> = skipped.iter().map(|(name, why)| format!("\u{201c}{name}\u{201d} ({why})")).collect();
            let (count, back) = if skipped.len() == 1 { ("1 pane".to_owned(), "Its tab is back.") } else { (format!("{} panes", skipped.len()), "Their tabs are back.") };
            self.engine.notice(&format!("Saved output of {count} was not restored: {}. {back}", names.join(", ")));
        }
        let start_now = settings.when == RestoreWhen::Start || fault("started-before-client");
        let mut kept = self.kept.lock().unwrap();
        if start_now {
            for start in starts {
                self.type_start(start, &mut kept);
            }
        } else {
            kept.pending = starts;
        }
        Ok(())
    }

    /// Types a start at its pane's first prompt.
    fn type_start(&self, start: Start, kept: &mut Kept) {
        self.engine.type_at_prompt(&start.tab, start.text.clone(), PROMPT_WAIT);
        kept.typed.insert(start.tab.clone(), (Instant::now(), start));
    }

    /// What pane `id` runs, as the state keeps it. A start that has not run yet counts, and with `shutdown` so does
    /// what ended in the last few seconds.
    fn ran_now(&self, id: &str, facts: &PaneFacts, kept: &mut Kept, shutdown: bool) -> Ran {
        // The planted `waiting-start-forgotten` keeps only what runs already.
        if !fault("waiting-start-forgotten") {
            if let Some(start) = kept.pending.iter().find(|start| start.tab == id) {
                return start.ran.clone();
            }
            if let Some((since, start)) = kept.typed.get(id) {
                if since.elapsed() < START_WAIT && !runs(facts, &start.text) {
                    return start.ran.clone();
                }
                kept.typed.remove(id);
            }
        }
        let believes_marks = fault("prompt-mark-ends-agent");
        let process = facts.process.and_then(|(pid, start)| Running::now(pid, start));
        // The shell's marks say what runs and when it ended, but any text a program shows can hold them. So the command
        // the shell first reported for a process stays that process's while it has the terminal (the planted
        // `prompt-mark-ends-agent` believes every mark). One read from the process itself follows it.
        let mut facts = facts.clone();
        if let Some(seen) = kept.ran.get(id).filter(|seen| !believes_marks && process.is_some() && seen.ran.process == process)
            && (facts.command.is_none() || seen.programs.is_empty())
        {
            facts.command = seen.ran.command.clone();
            facts.programs = seen.programs.clone();
        }
        let mut now = Ran {
            agent: facts.agent.clone().filter(|_| agent_runs(&facts, &kept.settings.agents)),
            process: process.filter(|_| facts.command.is_some()),
            command: facts.command,
        };
        // An agent is the pane's until its process has ended, also while it is stopped behind the shell's prompt.
        if now.agent.is_some() && now.process.is_some() {
            kept.agents.insert(id.to_owned(), now.clone());
        } else if let Some(seen) = kept.agents.get(id)
            && !believes_marks
            && now.agent.is_none()
            && seen.agent == facts.agent
            && seen.process.as_ref().is_some_and(Running::runs)
        {
            now = if now.command.is_none() { seen.clone() } else { Ran { agent: seen.agent.clone(), ..now } };
        }
        if now.command.is_some() {
            kept.ran.insert(id.to_owned(), Seen { at: Instant::now(), ran: now.clone(), programs: facts.programs });
        } else if shutdown
            && !fault("stopping-agent-forgotten")
            && let Some(seen) = kept.ran.get(id)
            && seen.at.elapsed() <= ENDED_BY_SHUTDOWN
        {
            return seen.ran.clone();
        }
        now
    }

    /// What the pane was running, by name and without arguments: a program on `restore_programs`, else its agent.
    fn running_name(&self, pane: &Pane, settings: &Settings) -> Option<String> {
        let command = pane.command.as_deref()?;
        let listed = settings.programs.iter().any(|entry| entry == command);
        let agent = pane.agent.as_ref().filter(|_| !listed);
        agent.cloned().or_else(|| program(command).map(str::to_owned))
    }

    /// What starts again in a restored pane: the `restore_programs` entry its running command was exactly, typed as the
    /// settings hold it; else its agent's `resume_command`. Nothing for an agent shown in Blocks.
    fn start_for(&self, pane: &Pane, settings: &Settings) -> Option<String> {
        if pane.acp {
            return None;
        }
        if let Some(command) = &pane.command {
            // The planted `any-command-run` starts whatever ran; `state-line-typed` types the state file's line when it
            // starts with an entry.
            if fault("any-command-run") {
                return Some(command.clone());
            }
            if fault("state-line-typed") && settings.programs.iter().any(|entry| command.starts_with(entry.as_str())) {
                return Some(command.clone());
            }
            if let Some(entry) = settings.programs.iter().find(|entry| *entry == command) {
                return Some(entry.clone());
            }
        }
        // A state file of 2.6.4 or older names the agent also after it quit; with no command it was at its prompt.
        if pane.command.is_none() && !fault("ended-agent-resumed") {
            return None;
        }
        let name = pane.agent.as_deref()?;
        let agent = settings.agents.iter().find(|agent| agent.name == name)?;
        match &agent.resume_command {
            Some(resume) => Some(resume.clone()),
            // The planted `resume-guessed` makes one up from the agent's command.
            None if fault("resume-guessed") => Some(format!("{} --continue", agent.command)),
            None => None,
        }
    }

    /// The state to keep now: the layout, names, folders, sizes and what runs in each pane. None while a pane cannot
    /// be read (its shell just ended): the next look keeps it. `shutdown` is for the last save of a server that a signal
    /// stops.
    fn state_now(&self, kept: &mut Kept, shutdown: bool) -> Option<Vec<u8>> {
        let engine = &self.engine;
        let workspace = Owner::workspace_get(engine).ok()?;
        let mut terminals = Map::new();
        for group in &workspace.groups {
            for id in group.layout.leaves() {
                let facts = engine.pane_facts(&id).ok()?;
                let ran = self.ran_now(&id, &facts, kept, shutdown);
                let cwd = facts.cwd.or_else(|| engine.call("v3.terminal_cwd", json!({"tab_id": id})).ok().and_then(|v| v["cwd"].as_str().map(str::to_owned)))?;
                let mut pane = json!({"cwd": cwd, "rows": facts.rows, "cols": facts.cols});
                if let Some(command) = ran.command {
                    pane["command"] = json!(command);
                }
                if let Some(process) = ran.process {
                    pane["process"] = json!({"pid": process.pid, "start": process.start, "boot_id": process.boot_id});
                }
                if let Some(agent) = ran.agent {
                    pane["agent"] = json!(agent);
                }
                if facts.acp {
                    pane["acp"] = json!(true);
                }
                if let Some(restore_id) = engine.pane_restore_id(&id) {
                    pane["restore_id"] = json!(restore_id);
                }
                if let Ok(mode) = engine.call("v3.pane_classic", json!({"tab_id": id}))
                    && mode["own"] == true
                {
                    pane["classic"] = mode["classic"].clone();
                }
                terminals.insert(id, pane);
            }
        }
        let mut value = json!({"version": 2, "saved_at": now_secs(), "active": workspace.active, "groups": workspace.groups, "terminals": terminals});
        // The window groups go beside the groups. The planted fault `windows-inside-groups` writes each tab's window
        // into its group, which an older server refuses.
        let windows = engine.windows_saved();
        if fault("windows-inside-groups") {
            for window in windows.as_array().into_iter().flatten() {
                for tab in window["tabs"].as_array().into_iter().flatten() {
                    for group in value["groups"].as_array_mut().into_iter().flatten() {
                        if group["focus"] == *tab || group["layout"].to_string().contains(&tab.to_string()) {
                            group["window"] = window["id"].clone();
                        }
                    }
                }
            }
        }
        value["windows"] = windows;
        let handles = engine.call("v3.session_handles", json!({})).map(|v| v["handles"].clone()).unwrap_or(Value::Null);
        if handles.as_object().is_some_and(|h| !h.is_empty()) {
            value["handles"] = handles;
        }
        serde_json::to_vec(&value).ok()
    }

    /// The state's bytes without its time, so a state that did not change is not written again.
    fn without_time(bytes: &[u8]) -> Vec<u8> {
        serde_json::from_slice::<Value>(bytes)
            .map(|mut value| {
                value["saved_at"] = Value::Null;
                serde_json::to_vec(&value).unwrap_or_default()
            })
            .unwrap_or_default()
    }

    /// Saves pane `id`'s output now; an empty pane, or one showing a full-screen program, keeps its file as it is.
    fn save_output(&self, id: &str, kept: &mut Kept) {
        let lines = kept.settings.lines;
        let text = match self.engine.agent_conversation(id, lines, OUTPUT_BYTES) {
            Ok(Some(text)) => Some(text),
            _ => self.engine.saved_output(id, lines, OUTPUT_BYTES).ok().flatten(),
        };
        let history = self.engine.history_size(id).unwrap_or(0);
        kept.saved.insert(id.to_owned(), (Instant::now(), history));
        let Some(text) = text else { return };
        if self.ensure_folder().is_ok() && write_whole(&self.file(id), text.as_bytes()).is_ok() {
            kept.files.insert(id.to_owned());
        }
    }

    /// One look, a few times a second: the layout a second after it changed; the output of panes with new output
    /// every `restore_save_seconds`, at once for output that was cleared, and when the last client leaves; a closed
    /// pane's file goes; and the starts that wait for the first client.
    pub fn tick(&self) {
        let mut kept = self.kept.lock().unwrap();
        if !kept.ready || kept.save_due {
            return;
        }
        // While an update ends the shells, or the server stops, the panes go without the user closing them: nothing
        // is written or removed then, so the files keep what the next start brings back. The output is saved once as
        // the hold begins, for what came since the last pass.
        if self.engine.layout_saves_held() {
            let begins = !kept.held;
            kept.held = true;
            if begins && kept.settings.layout && kept.settings.lines > 0 {
                for pane in self.engine.tab_ids() {
                    self.save_output(&pane, &mut kept);
                }
            }
            // Panes that end while held were not closed by the user: they keep what they saved.
            kept.panes = self.engine.tab_ids().into_iter().collect();
            return;
        }
        kept.held = false;
        // A pane gone since the last look, with nothing held, was closed: its saved AI conversation goes. This holds
        // with the layout off too.
        let open: BTreeSet<String> = self.engine.tab_ids().into_iter().collect();
        let gone: Vec<String> = kept.panes.difference(&open).cloned().collect();
        for closed in gone {
            self.engine.pane_closed(&closed);
            kept.typed.remove(&closed);
            kept.ran.remove(&closed);
            kept.agents.remove(&closed);
        }
        kept.panes = open;
        if !kept.settings.layout {
            return;
        }
        // The first client connected: what waits for it starts. The last one left: the output is saved. Counted
        // comings and goings, so a client that came and went between two looks counts too.
        let (clients, arrived, gone) = self.engine.client_comings();
        let first = arrived > kept.arrived;
        let left = gone > kept.gone && clients == 0;
        kept.arrived = arrived;
        kept.gone = gone;
        if first {
            kept.released = true;
        }
        // Once a client came, what waits starts, except in a window that is still closed (D12): that waits for it.
        if kept.released && !kept.pending.is_empty() {
            let (now, waiting): (Vec<Start>, Vec<Start>) = std::mem::take(&mut kept.pending)
                .into_iter()
                .partition(|start| self.engine.pane_window_open(&start.tab) != Some(false));
            kept.pending = waiting;
            for start in now {
                self.type_start(start, &mut kept);
            }
        }
        // The layout: written a second after it changed.
        if let Some(now) = self.state_now(&mut kept, false) {
            let changed = kept.state.as_deref().map(Self::without_time) != Some(Self::without_time(&now));
            if changed {
                match &kept.state_changed {
                    Some((since, bytes)) if Self::without_time(bytes) == Self::without_time(&now) => {
                        if since.elapsed() >= Duration::from_secs(1)
                            && self.ensure_folder().is_ok()
                            && write_whole(&self.folder.join(STATE), &now).is_ok()
                        {
                            kept.state = Some(now);
                            kept.state_changed = None;
                        }
                    }
                    _ => kept.state_changed = Some((Instant::now(), now)),
                }
            } else {
                kept.state_changed = None;
            }
        }
        let panes: BTreeSet<String> = self.engine.tab_ids().into_iter().collect();
        // A closed pane's output goes at once (the planted `files-kept` keeps it).
        if !fault("files-kept") {
            for gone in kept.files.iter().filter(|pane| !panes.contains(*pane)).cloned().collect::<Vec<_>>() {
                let _ = fs::remove_file(self.file(&gone));
                kept.files.remove(&gone);
                kept.saved.remove(&gone);
            }
        }
        if kept.settings.lines == 0 {
            return;
        }
        let every = Duration::from_secs(kept.settings.save_seconds);
        let due = kept.last_pass.elapsed() >= every || left || fault("written-on-output");
        if due {
            kept.last_pass = Instant::now();
        }
        for pane in &panes {
            let since = kept.saved.get(pane).copied();
            let output = self.engine.last_output(pane).ok();
            let new_output = match (since, output) {
                (Some((saved, _)), Some(output)) => output > saved,
                (None, Some(_)) => true,
                _ => false,
            };
            // Output that was cleared goes from its file at once.
            let cleared = since.is_some_and(|(_, history)| self.engine.history_size(pane).is_ok_and(|now| now < history));
            if cleared || (due && new_output) {
                self.save_output(pane, &mut kept);
            }
        }
    }

    /// Writes a layout without tabs, as an unheld save after the shells of an update ended would: only for the
    /// handover's planted fault `handover-no-layout-hold`.
    pub fn save_emptied_layout(&self) {
        let empty = json!({"version": 2, "saved_at": now_secs(), "groups": [], "active": 0, "terminals": {}});
        if self.ensure_folder().is_ok() {
            let _ = write_whole(&self.folder.join(STATE), empty.to_string().as_bytes());
        }
    }

    /// Saves everything now, right after a restore: the state, and with `all` every pane's output (else those with new
    /// output).
    pub fn save_now(&self, all: bool) {
        self.save(all, false);
    }

    /// The last save, as the server stops, before its panes end. When a signal stops it, an agent or program the same
    /// shutdown ended a moment earlier is kept as running; a stop the user asked for keeps only what still runs.
    pub fn save_at_stop(&self) {
        self.save(false, platform::shutdown_requested());
    }

    fn save(&self, all: bool, shutdown: bool) {
        let mut kept = self.kept.lock().unwrap();
        if !kept.ready || !kept.settings.layout {
            return;
        }
        if let Some(now) = self.state_now(&mut kept, shutdown)
            && self.ensure_folder().is_ok()
            && write_whole(&self.folder.join(STATE), &now).is_ok()
        {
            kept.state = Some(now);
            kept.state_changed = None;
        }
        if kept.settings.lines == 0 {
            return;
        }
        for pane in self.engine.tab_ids() {
            let since = kept.saved.get(&pane).map(|(at, _)| *at);
            let new_output = match (since, self.engine.last_output(&pane).ok()) {
                (Some(saved), Some(output)) => output > saved,
                _ => true,
            };
            if all || new_output {
                self.save_output(&pane, &mut kept);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_names_the_same_folder_every_time_and_another_one_another() {
        let a = socket_id(Path::new("/run/user/1000/boltty/server.sock"));
        assert_eq!(a, socket_id(Path::new("/run/user/1000/boltty/server.sock")));
        assert_ne!(a, socket_id(Path::new("/tmp/other.sock")));
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn the_restored_line_names_today() {
        let line = restored_line(now_secs());
        assert!(line.starts_with("\u{2500}\u{2500} Restored after restart \u{b7} saved today "), "{line}");
        assert!(line.ends_with(" \u{2500}\u{2500}"));
    }

    #[test]
    fn a_state_file_with_a_control_character_in_a_command_drops_it() {
        let state = json!({"version": 2, "saved_at": 1, "active": 0,
            "groups": [{"layout": {"Leaf": "t1"}, "focus": "t1", "name": null}],
            "terminals": {"t1": {"cwd": "/", "rows": 24, "cols": 80, "command": "a\u{1b}b"}}});
        let saved = parse_state(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert_eq!(saved.panes["t1"].command, None);
        // A pane the layout does not hold makes the file unreadable.
        let mut extra = state.clone();
        extra["terminals"]["t2"] = json!({"cwd": "/", "rows": 24, "cols": 80});
        assert!(parse_state(&serde_json::to_vec(&extra).unwrap()).is_err());
    }
}
