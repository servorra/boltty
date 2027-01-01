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
//! A folder that others can write to, or that cannot be read or written (a full disk, a read-only file system), is said
//! in a notice. Nothing in it is changed until it is right. Tabs a start could not bring back because of it come back
//! then, beside those opened meanwhile, and only after that is anything saved again. What a start brought back stays on
//! the disk as it was until all of it could be written anew. A state file that is damaged, and output that cannot be
//! read, are kept in a folder `damaged-<unix time>` beside the new ones.
//!
//! What comes back when a server starts with nothing open: the tabs and splits, each pane in its folder (in the home
//! folder when the folder is gone), with its saved output dimmed above the restored line. Programs start again only
//! from `restore_programs`, in a pane whose running command was exactly an entry, typing the entry from the settings;
//! agents only through their own `resume_command`, those that `restore_agents` allows. An agent is one the pane was opened
//! for, or one whose command the user typed: the line the shell reported decides, so a script that starts an agent is a
//! program of its own. A pane that ran an agent follows that setting, never `restore_programs`, and says why when
//! nothing starts. When the agent says which conversation it has open, in a report of its own (boltty-core's
//! `program_resume`) or in a file (`conversation_source`), the pane gets
//! that one back through `resume_conversation_command`: its new shell holds the id in BOLTTY_CONVERSATION and the typed
//! line only names the variable. A conversation is resumed in one pane, and a folder's latest one in the pane of that
//! folder that was used last. A pane whose folder is gone starts nothing. They start when the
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

use boltty_core::{
    CoreError,
    program_resume::Said,
    restore_support::{CONVERSATION_VARIABLE, RunningLine},
};

use crate::config::{
    AgentTool, CONVERSATION, Config, RESTORE_PROGRAM_BYTES, RESTORE_PROGRAMS_MOST, RestoreAgents, RestoreWhen, shell_words,
};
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
/// How often a running program that is no agent is looked into for one it started, and how often while it is new.
const INSIDE_LOOK: Duration = Duration::from_secs(5);
const NEW_LOOK: Duration = Duration::from_secs(1);
/// How long a program counts as new: until then it may still be starting what it runs.
const NEW: Duration = Duration::from_secs(10);
/// How often the restore's folder is looked at: whether it may be used.
const FOLDER_LOOK: Duration = Duration::from_secs(1);
/// How often a folder in which a file could not be read or written is tried again.
const TRY_AGAIN: Duration = Duration::from_secs(3);
/// The folders that keep what could not be read.
const DAMAGED: &str = "damaged-";
/// How often a workspace that changes under the tabs brought back beside others is tried again.
const WORKSPACE_TRIES: usize = 5;
/// How often the file in which a running agent names its conversation is read, and the most it may hold.
const CONVERSATION_LOOK: Duration = Duration::from_secs(5);
const CONVERSATION_FILE_BYTES: u64 = 64 << 10;

/// The settings the restore follows, from the config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub layout: bool,
    pub lines: usize,
    pub save_seconds: u64,
    pub programs: Vec<String>,
    pub which_agents: RestoreAgents,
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
            which_agents: config.restore_agents,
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

/// Writes `bytes` to `path` whole: a private temporary file in the same folder, synced, then renamed over it.
fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temp = write_beside(path, bytes)?;
    fs::rename(&temp, path).map_err(|e| {
        let _ = fs::remove_file(&temp);
        e.to_string()
    })
}

/// Writes `bytes` to a private temporary file beside `path`, synced, and gives its path. The planted `world-readable`
/// leaves the file readable by everyone.
fn write_beside(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = path.parent().ok_or("invalid restore path")?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    let temp = dir.join(format!(".{}-{}-{stamp}.tmp", path.file_name().and_then(|n| n.to_str()).unwrap_or("file"), std::process::id()));
    let result = (|| {
        let mut file = platform::create_private_file(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if fault("world-readable") {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temp, fs::Permissions::from_mode(0o644))?;
        }
        Ok::<(), std::io::Error>(())
    })();
    match result {
        Ok(()) => Ok(temp),
        Err(error) => {
            let _ = fs::remove_file(&temp);
            Err(error.to_string())
        }
    }
}

/// Why a saved file was not read.
#[derive(Debug, PartialEq, Eq)]
enum Unread {
    Gone,
    TooLarge,
    /// The file and what the system says.
    Failed(String),
}

/// Reads a private file of at most `most` bytes.
fn read_capped(path: &Path, most: u64) -> Result<Vec<u8>, Unread> {
    let failed = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::NotFound => Unread::Gone,
        // Refused for what the file is, not by the system.
        std::io::ErrorKind::PermissionDenied if error.raw_os_error().is_none() => {
            let shown = path.display();
            Unread::Failed(format!("{shown} must be a file of yours that nobody else can open: chmod 600 {shown}"))
        }
        _ => Unread::Failed(format!("{}: {error}", path.display())),
    };
    let mut file = platform::read_private_file(path).map_err(failed)?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file).take(most + 1).read_to_end(&mut bytes).map_err(failed)?;
    if bytes.len() as u64 > most {
        return Err(Unread::TooLarge);
    }
    Ok(bytes)
}

/// A file in the restore's folder that could not be read or written: why, how much was to be written, and when that was
/// last tried.
struct Failed {
    why: String,
    size: usize,
    at: Instant,
}

/// One pane as the state file keeps it.
#[derive(Clone, Debug, Default)]
struct Pane {
    cwd: String,
    rows: usize,
    cols: usize,
    command: Option<String>,
    agent: Option<AgentRun>,
    /// `agent_run` was there: written only while the agent runs, also when its command line could not be kept.
    known_run: bool,
    /// The command was no agent's, but it had started one.
    agent_inside: bool,
    /// The agent it had started, when the line was more than one program's own.
    agent_behind: Option<String>,
    /// Its start still waited: kept only under the planted `started-twice`.
    waiting: bool,
    /// The pane's place among the agents' panes by when it was last used, the last one highest.
    used: u64,
    /// The process that ran the command.
    process: Option<Running>,
    acp: bool,
    /// The pane's restore id: 32 lowercase hex digits.
    restore_id: Option<String>,
    /// The pane's own mode, when it has one: true for a window's Classic pane (the shell's own prompt), false for an
    /// editor pane while every pane is classic.
    classic: Option<bool>,
}

/// An agent as the state file names it: its name in the settings, whether the user typed it into a shell or it was
/// started from Boltty, and the conversation it had open, when that is known.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AgentRun {
    name: String,
    typed: bool,
    conversation: Option<String>,
    /// Why it has none to bring back, when the agent said so itself: nothing is resumed then.
    without: Option<Without>,
    /// The folder the agent's own report names or came from.
    folder: Option<Folder>,
}

/// What an agent's own report says that leaves nothing to resume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Without {
    /// It has no conversation open.
    Cleared,
    /// It runs with other options than the command in the settings, which would start it differently.
    OtherOptions,
}

/// Where an agent worked: the folder its report named (`named`), else the one its process was in when it reported.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Folder {
    path: String,
    named: bool,
}

impl AgentRun {
    /// From a pane's entry in the state file. A state file of 2.6 has only the name, and only for an agent started
    /// from Boltty; `agent_run` that cannot be read counts as missing.
    fn read(pane: &Value) -> Option<Self> {
        let run = &pane["agent_run"];
        let typed = match run["from"].as_str() {
            Some("typed") => Some(true),
            Some("boltty") => Some(false),
            _ => None,
        };
        if let (Some(name), Some(typed)) = (saved_text(&run["name"], 256), typed) {
            let without = match () {
                () if run["none"] == true => Some(Without::Cleared),
                () if run["other_options"] == true => Some(Without::OtherOptions),
                () => None,
            };
            let folder = saved_text(&run["folder"], 4096)
                .filter(|path| Path::new(path).is_absolute())
                .map(|path| Folder { path, named: run["folder_named"] == true });
            return Some(Self { conversation: conversation_id(&run["conversation"]), without, folder, ..Self::new(name, typed) });
        }
        saved_text(&pane["agent"], 256).map(|name| Self::new(name, false))
    }

    fn new(name: String, typed: bool) -> Self {
        Self { name, typed, conversation: None, without: None, folder: None }
    }

    fn write(&self) -> Value {
        let mut run = json!({"name": self.name, "from": if self.typed { "typed" } else { "boltty" }});
        if let Some(conversation) = &self.conversation {
            run["conversation"] = json!(conversation);
        }
        match self.without {
            Some(Without::Cleared) => run["none"] = json!(true),
            Some(Without::OtherOptions) => run["other_options"] = json!(true),
            None => {}
        }
        if let Some(folder) = &self.folder {
            run["folder"] = json!(folder.path);
            run["folder_named"] = json!(folder.named);
        }
        run
    }
}

/// A conversation's id: 1 to 128 letters, digits, `.`, `_` and `-`, the first a letter or digit, so it can be neither an
/// option nor shell text. Anything else counts as unknown (the planted `conversation-unchecked` takes any text).
fn conversation_id(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let plain = |id: &str| {
        id.len() <= 128
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            && id.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
    };
    (plain(text) || (fault("conversation-unchecked") && !text.is_empty())).then(|| text.to_owned())
}

/// The conversation a report's arguments name: they must be the words of `own`, the agent's command in the settings, with
/// one argument in the place of `{conversation}` (the program compared by its file name). Err when they are not: the
/// agent runs with other options.
fn reported_conversation(own: &str, argv: &[String]) -> Result<String, ()> {
    let words = shell_words(own).ok_or(())?;
    // The planted `report-options-dropped` takes the last argument that is no option, whatever the others are.
    if fault("report-options-dropped") {
        return argv.iter().rev().find(|word| !word.starts_with('-')).cloned().ok_or(());
    }
    let file_name = |word: &str| word.rsplit('/').next().map(str::to_owned);
    if words.len() != argv.len() || file_name(&words[0]) != file_name(&argv[0]) {
        return Err(());
    }
    let mut conversation = None;
    for (own, said) in words.iter().zip(argv).skip(1) {
        if own == CONVERSATION {
            conversation = Some(said.clone());
        } else if own != said {
            return Err(());
        }
    }
    conversation.ok_or(())
}

/// What a look into an agent's file gave.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Told {
    Conversation(String),
    /// No file of this process.
    NoFile,
    /// A file that names no conversation: half written, of another form, or one Boltty does not read.
    Unreadable,
}

/// The conversation that the file `source` (its path, with the process's pid in the place of `{pid}`, and the field)
/// names for the first of `processes` that has one, and that file as it was before it was read.
fn told_by_file(source: (&str, &str), processes: &[(u32, u64)]) -> (Told, Option<(PathBuf, platform::FileStamp)>) {
    let (file, field) = source;
    for (pid, start) in processes {
        let named = file.replace("{pid}", &pid.to_string());
        let path = match named.strip_prefix("~/") {
            Some(rest) => match platform::home_dir() {
                Some(home) => home.join(rest),
                None => return (Told::NoFile, None),
            },
            None => PathBuf::from(named),
        };
        let stamp = platform::file_stamp(&path);
        let bytes = match platform::read_process_file(&path, CONVERSATION_FILE_BYTES, *start) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return (Told::Unreadable, None),
        };
        if fault("session-file-rewritten") {
            let _ = fs::write(&path, &bytes);
        }
        let Ok(value) = serde_json::from_slice::<Value>(&bytes) else { return (Told::Unreadable, None) };
        // The planted `conversation-from-folder` takes what the folder's newest file names instead.
        let newest = || {
            let files = fs::read_dir(path.parent()?).ok()?.flatten();
            let newest = files.max_by_key(|file| file.metadata().and_then(|about| about.modified()).ok())?;
            serde_json::from_slice::<Value>(&fs::read(newest.path()).ok()?).ok()
        };
        let value = if fault("conversation-from-folder") { newest().unwrap_or(value) } else { value };
        if fault("session-file-kept") {
            eprintln!("boltty: {}: {value}", path.display());
        }
        return match conversation_id(&value[field]) {
            Some(conversation) => (Told::Conversation(conversation), stamp.map(|stamp| (path, stamp))),
            None => (Told::Unreadable, None),
        };
    }
    (Told::NoFile, None)
}

/// The conversation of an agent's process as last looked up.
struct Known {
    /// When this process was first looked up, and last.
    first: Instant,
    at: Instant,
    process: Running,
    conversation: Option<String>,
    /// The file that named it, as it was then: while it stays so there is nothing new to read.
    file: Option<(PathBuf, platform::FileStamp)>,
    /// It is what the agent was started with, and no file of this process has said anything yet.
    given: bool,
    /// Since when looks have found nothing: after a few seconds of that the conversation is unknown.
    missed: Option<Instant>,
}

/// A text of the state file: None when it is empty, longer than `most` bytes or holds a control character.
fn saved_text(value: &Value, most: usize) -> Option<String> {
    value.as_str().filter(|t| !t.is_empty() && t.len() <= most && !t.chars().any(char::is_control)).map(str::to_owned)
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

    fn is_this_boots(&self) -> bool {
        platform::boot_id().as_ref() == Some(&self.boot_id)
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
            || (self.is_this_boots()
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

/// The version of the state file. New keys do not raise it: an older server ignores them.
fn state_version() -> u32 {
    if fault("state-version-raised") { 3 } else { 2 }
}

fn parse_state(bytes: &[u8]) -> Result<Saved, String> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| format!("invalid saved state: {e}"))?;
    // The planted `state-version-raised` writes a version of its own.
    if value["version"] != 2 && value["version"] != state_version() {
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
    let mut panes = BTreeMap::new();
    for (id, pane) in terminals {
        let cwd = pane["cwd"].as_str().filter(|cwd| Path::new(cwd).is_absolute() && !cwd.contains('\0')).ok_or("invalid saved folder")?;
        let rows = pane["rows"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("invalid saved rows")?;
        let cols = pane["cols"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("invalid saved columns")?;
        if rows == 0 || cols == 0 || rows > 1000 || cols > 1000 || rows * cols > 250_000 {
            return Err("invalid saved size".into());
        }
        if fault("old-state-refused") && pane.get("agent").is_some() && pane.get("agent_run").is_none() {
            return Err("a saved agent without its run".into());
        }
        panes.insert(id.clone(), Pane {
            cwd: cwd.to_owned(),
            rows,
            cols,
            command: saved_text(&pane["command"], 4096),
            agent: AgentRun::read(pane),
            known_run: pane["agent_run"].is_object(),
            agent_inside: pane["agent_inside"] == true,
            agent_behind: saved_text(&pane["agent_behind"], 256),
            waiting: pane["waiting"] == true,
            used: pane["used"].as_u64().unwrap_or(0),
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
    /// It already waited when the last server ended: read only by the planted `started-twice`.
    waited: bool,
}

/// What ran in a pane, as the state file keeps it: its command, the process, and its agent while that is the agent's
/// command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Ran {
    command: Option<String>,
    process: Option<Running>,
    agent: Option<AgentRun>,
    /// The command is no agent's, but it started one.
    agent_inside: bool,
    /// The agent it started, when the line is more than one program's own: a compound line, or one that only runs
    /// what follows its first word.
    agent_behind: Option<String>,
}

/// What a restored pane starts, and what it says when it starts nothing although something ran there.
#[derive(Debug, Default, PartialEq, Eq)]
struct Again {
    start: Option<String>,
    /// The conversation `start` opens, for the pane's shell to hold.
    conversation: Option<String>,
    /// `start` opens the latest conversation of the pane's folder.
    latest: bool,
    /// The folder to start in, when the agent worked in another than the pane's.
    folder: Option<String>,
    says: Option<String>,
}

impl Again {
    fn starts(text: String) -> Self {
        Again { start: Some(text), ..Again::default() }
    }

    fn says(text: String) -> Self {
        Again { says: Some(text), ..Again::default() }
    }
}

/// Leaves each conversation to one pane, the one used last: a conversation Boltty knows, and in each folder an agent's
/// latest one. That one may be what another pane of the folder had open, so it goes only to the folder's pane used last.
/// `panes` are those whose agents would start, with what they start.
fn one_pane_each(panes: Vec<(&Pane, &mut Again)>) {
    let mut panes = panes;
    panes.sort_by_key(|(pane, _)| std::cmp::Reverse(pane.used));
    let (mut open, mut folders) = (BTreeSet::new(), BTreeSet::new());
    for (pane, again) in panes {
        let Some(agent) = &pane.agent else { continue };
        let first_here = folders.insert((agent.name.clone(), pane.cwd.clone()));
        if let Some(conversation) = &again.conversation {
            if !open.insert(conversation.clone()) && !fault("conversation-in-every-pane") {
                *again = Again::says("Not resumed: this conversation came back in another pane.".into());
            }
        } else if again.latest && !first_here && !fault("latest-in-every-pane") {
            *again = Again::says("Not resumed: another pane here takes this folder's latest conversation.".into());
        }
    }
}

/// What the state is read for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Save {
    /// One of the looks a few times a second.
    Look,
    /// A save now.
    Now,
    /// The last save of a server that a signal stops.
    Shutdown,
}

/// What a pane was last seen running.
struct Seen {
    at: Instant,
    ran: Ran,
    /// The command as it is: only in memory.
    line: Option<String>,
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
    let (Some(command), Some(own)) = (&facts.line, program(line)) else { return false };
    if facts.programs.is_empty() { program(command) == Some(own) } else { facts.programs.iter().any(|name| name == own) }
}

/// The agent of `agents` whose command starts the program that runs in the pane. The typed line decides when the shell
/// reported it: its first word is the first word of the agent's command, by file name. Of several such agents the one
/// that shares the most words with the line's beginning wins, then the one with the fewest words the line does not
/// have, then the first. Without the line, the names of the program that has the terminal decide.
fn typed_agent<'a>(facts: &PaneFacts, agents: &'a [AgentTool]) -> Option<&'a AgentTool> {
    let command = facts.line.as_deref()?;
    if !facts.programs.is_empty() {
        return named_agent(&facts.programs, agents);
    }
    // The planted `agent-by-any-word` takes an agent's name anywhere in the line.
    if fault("agent-by-any-word")
        && let Some(found) =
            agents.iter().find(|agent| command.split_whitespace().any(|word| program(word) == program(&agent.command)))
    {
        return Some(found);
    }
    agents
        .iter()
        .filter(|agent| program(&agent.command).is_some_and(|own| program(command) == Some(own)))
        .min_by_key(|agent| {
            let words = agent.command.split_whitespace().skip(1);
            let shared = words.clone().zip(command.split_whitespace().skip(1)).take_while(|(own, typed)| own == typed).count();
            (std::cmp::Reverse(shared), words.count() - shared)
        })
}

/// The first agent of `agents` whose command starts a program with one of `names`.
fn named_agent<'a>(names: &[String], agents: &'a [AgentTool]) -> Option<&'a AgentTool> {
    agents.iter().find(|agent| program(&agent.command).is_some_and(|own| names.iter().any(|name| name == own)))
}

/// A program's arguments as the line that would start it again, when there is only one way to write it: the state keeps
/// at most 8 arguments of 256 bytes, and none may be empty or hold a character a shell reads as more than itself.
fn line_of(arguments: &[String]) -> Option<String> {
    let plain = |arg: &String| {
        !arg.is_empty() && arg.len() <= 256 && arg.chars().all(|c| c.is_alphanumeric() || "_-./:,@%+=".contains(c))
    };
    (arguments.len() <= 8 && arguments.iter().all(plain)).then(|| arguments.join(" "))
}

/// Why `line` cannot go on `restore_programs`, as the reason's code: its form, then a secret in it (`masked` is the line
/// as it would be kept). The state file keeps the masked line, which would never equal an entry with the secret.
fn refused(line: &str, masked: &str) -> Option<&'static str> {
    if line.contains(['\n', '\r']) {
        Some("several_lines")
    } else if line.chars().any(char::is_control) {
        Some("control_character")
    } else if line.len() > RESTORE_PROGRAM_BYTES {
        Some("too_long")
    } else {
        (line != masked).then_some("secret")
    }
}

/// Whether the line `command` is a program's own, so that an agent's entry could name it: not a compound line, and not a
/// word that only runs what follows it, as a shell runs a script.
fn names_a_program(command: &str) -> bool {
    const RUNS_ANOTHER: [&str; 18] = [
        "bash", "cd", "command", "dash", "doas", "env", "exec", "fish", "ksh", "nice", "nohup", "setsid", "sh", "stdbuf",
        "sudo", "time", "timeout", "zsh",
    ];
    program(command).is_some_and(|word| !word.contains('=') && !RUNS_ANOTHER.contains(&word))
        && !command.trim().contains([';', '|', '&', '(', '{', '<', '>', '\n'])
}

/// What the pane was running, by name and without arguments: its agent, else its program.
fn running_name(pane: &Pane) -> Option<String> {
    let agent = pane.agent.as_ref().map(|agent| agent.name.clone());
    agent.or_else(|| program(pane.command.as_deref()?).map(str::to_owned))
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

/// A look into a program for an agent it started.
struct Inside {
    process: Option<Running>,
    /// When that process was first looked into, and last.
    first: Instant,
    last: Instant,
    /// That agent's name in the settings.
    found: Option<String>,
}

/// How long after a look the next one is due, for a program first seen at `first`.
fn look_again(first: Instant, usual: Duration) -> Duration {
    if first.elapsed() < NEW { NEW_LOOK } else { usual }
}

/// What the server's restore keeps between its looks.
struct Kept {
    settings: Settings,
    /// The state as last written, without its time, so an unchanged state is not written again.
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
    /// The resume command typed into a restored pane and its agent: that line is this agent's, whatever it starts.
    resumed: HashMap<String, (String, AgentRun)>,
    /// The `restore_programs` entry typed into a restored pane, and the command the state file held for it.
    listed: HashMap<String, (String, Option<String>)>,
    /// Each pane's command looked into for an agent it started.
    inside: HashMap<String, Inside>,
    /// What is known of each agent pane's conversation.
    known: HashMap<String, Known>,
    /// Each agent pane's place by when it was last used.
    used: HashMap<String, u64>,
    /// Panes whose agents go unnoticed: only for planted faults.
    unnoticed: BTreeSet<String>,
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
    /// Why nothing can be saved, as last said, until something is saved again; and when the folder was last looked at
    /// and whether it could be used then.
    refused: Option<String>,
    looked: Option<Instant>,
    usable: bool,
    /// The last read or write that failed, until trying it again works.
    failed: Option<Failed>,
    /// The start could not bring back what the folder holds: nothing in it is written or removed until then.
    owed: bool,
    /// What the folder holds was brought back, and is replaced as a whole once all of it could be written anew.
    replaces: bool,
    /// Output brought back while the stored secrets were not known, by its new pane: what is saved of it until then.
    carried: HashMap<String, String>,
    /// The old panes whose saved output could not be read: their files are set aside, not removed.
    unread: BTreeSet<String>,
    /// Bringing it back later failed. It is not tried again, and stays for the next start.
    stuck: bool,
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
                resumed: HashMap::new(),
                listed: HashMap::new(),
                inside: HashMap::new(),
                known: HashMap::new(),
                used: HashMap::new(),
                unnoticed: BTreeSet::new(),
                released: false,
                ready: false,
                held: false,
                save_due: false,
                panes: BTreeSet::new(),
                refused: None,
                looked: None,
                usable: true,
                failed: None,
                owed: false,
                replaces: false,
                carried: HashMap::new(),
                unread: BTreeSet::new(),
                stuck: false,
            }),
        })
    }

    /// The folder, created private (0700) with its parents in the state folder.
    fn ensure_folder(&self) -> Result<(), String> {
        let restore = self.folder.parent().ok_or("invalid restore folder")?;
        let base = restore.parent().ok_or("invalid restore folder")?;
        fs::create_dir_all(base.parent().ok_or("invalid restore folder")?).map_err(|e| e.to_string())?;
        for folder in [base, restore, &self.folder] {
            platform::create_private_directory(folder).map_err(|e| {
                let (shown, why) = (folder.display().to_string(), e.to_string());
                if why.contains(&shown) { why } else { format!("{shown}: {why}") }
            })?;
        }
        Ok(())
    }

    /// Whether the folder can be used now. A new reason why not is said in a notice (the planted
    /// `open-state-folder-unsaid` does not say it), and `say_saved_again` says that it is over.
    fn look_at_folder(&self, kept: &mut Kept) -> bool {
        kept.looked = Some(Instant::now());
        let refused = self.ensure_folder().err().or_else(|| self.still_failing(kept));
        kept.usable = refused.is_none();
        if let Some(why) = refused
            && kept.refused.as_ref() != Some(&why)
        {
            let holds = kept.owed && self.holds_state();
            if holds {
                self.engine.set_tabs_held(Some(why.clone()));
            }
            if !fault("open-state-folder-unsaid") {
                let said = if holds {
                    format!("The saved tabs did not come back, and nothing is saved: {why}")
                } else {
                    format!("Tabs and output are not saved for a restart: {why}")
                };
                self.engine.notice(&said);
                self.engine.set_saving_problem(Some(said));
            }
            kept.refused = Some(why);
        }
        kept.usable
    }

    /// Why the read or write that failed last still does; None once it works. It is tried every few seconds, a write with
    /// a file as large as what is to be written.
    fn still_failing(&self, kept: &mut Kept) -> Option<String> {
        let owed = kept.owed;
        let failed = kept.failed.as_mut()?;
        if failed.at.elapsed() < TRY_AGAIN {
            return Some(failed.why.clone());
        }
        failed.at = Instant::now();
        let room = self.folder.join(".room");
        let written = write_whole(&room, &vec![b'.'; failed.size]);
        let _ = fs::remove_file(&room);
        let why = match written {
            Err(why) => Some(self.named(&why)),
            Ok(()) if owed => match read_capped(&self.folder.join(STATE), STATE_BYTES) {
                Err(Unread::Failed(why)) => Some(why),
                _ => None,
            },
            Ok(()) => None,
        };
        match why {
            Some(why) => failed.why = why,
            None => kept.failed = None,
        }
        kept.failed.as_ref().map(|failed| failed.why.clone())
    }

    /// What the system says about a file of the folder, with the folder's name.
    fn named(&self, why: &str) -> String {
        format!("{}: {why}", self.folder.display())
    }

    /// Notes that `size` bytes could not be written, or a file not read, and why: nothing is written until it works again.
    fn note_failure(&self, kept: &mut Kept, why: String, size: usize) {
        eprintln!("boltty: restore: {why}");
        kept.failed = Some(Failed { why, size, at: Instant::now() });
        kept.usable = false;
    }

    /// Writes a file of the folder whole; false, with the reason noted, when that fails.
    fn store(&self, kept: &mut Kept, path: &Path, bytes: &[u8]) -> bool {
        // Why the folder is refused is said by the next look at it.
        if self.ensure_folder().is_err() {
            kept.usable = false;
            return false;
        }
        match write_whole(path, bytes) {
            Ok(()) => true,
            Err(why) => {
                self.note_failure(kept, self.named(&why), bytes.len());
                false
            }
        }
    }

    /// Says that saving goes on, when the last notice said that it does not.
    fn say_saved_again(&self, kept: &mut Kept, said: &str) {
        if kept.refused.take().is_some() && !fault("open-state-folder-unsaid") {
            self.engine.notice(said);
        }
        self.engine.set_saving_problem(None);
    }

    /// Whether there is a state file, also one that cannot be opened.
    fn holds_state(&self) -> bool {
        !matches!(fs::symlink_metadata(self.folder.join(STATE)), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    }

    /// How many bytes the folder's files hold, with room for the state as it will be.
    fn size_on_disk(&self) -> usize {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let sizes = files.filter_map(|file| file.metadata().ok()).filter(fs::Metadata::is_file).map(|about| about.len());
        usize::try_from(sizes.sum::<u64>()).unwrap_or(usize::MAX).min(64 << 20) + 4096
    }

    /// Moves the output of `panes` into a new folder beside the other files, and with `state` the state file too. Gives
    /// that folder.
    fn set_aside(&self, panes: &BTreeSet<String>, state: bool) -> Result<PathBuf, String> {
        let mut place = self.folder.join(format!("{DAMAGED}{}", now_secs()));
        for more in 2.. {
            if fs::symlink_metadata(&place).is_err() {
                break;
            }
            place = self.folder.join(format!("{DAMAGED}{}-{more}", now_secs()));
        }
        platform::create_private_directory(&place).map_err(|e| self.named(&e.to_string()))?;
        let files = panes.iter().map(|pane| format!("{pane}{SCROLLBACK}")).chain(state.then(|| STATE.to_owned()));
        for name in files {
            match fs::rename(self.folder.join(&name), place.join(&name)) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(self.named(&error.to_string())),
                _ => {}
            }
        }
        Ok(place)
    }

    /// Sets a state file aside that cannot be brought back, with all saved output, and says so. The planted
    /// `damaged-state-dropped` leaves them to be replaced.
    fn start_fresh(&self, why: &str) -> Result<(), String> {
        let place = if fault("damaged-state-dropped") { None } else { Some(self.set_aside(&self.files_on_disk(), true)?) };
        eprintln!("boltty: restore: {why}");
        self.engine.notice("The saved tabs could not be read. Boltty started fresh.");
        if let Some(place) = place {
            self.engine.notice(&format!("The damaged file and the saved output are kept in {}.", place.display()));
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
        kept.carried.clear();
        kept.unread.clear();
        // What was set aside goes by the same settings.
        for place in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let aside = place.file_name().to_string_lossy().starts_with(DAMAGED);
            if !aside || !place.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            for file in fs::read_dir(place.path()).into_iter().flatten().flatten() {
                if !kept.settings.layout || file.file_name().to_string_lossy().ends_with(SCROLLBACK) {
                    let _ = fs::remove_file(file.path());
                }
            }
            // Only an empty one goes.
            let _ = fs::remove_dir(place.path());
        }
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
        // The agents may name other files now.
        kept.known.clear();
        if !kept.settings.layout || kept.settings.lines == 0 {
            self.remove_all(&mut kept);
        }
        // With the layout off nothing is kept, so there is nothing to bring back or to say.
        if !kept.settings.layout {
            kept.owed = false;
            kept.replaces = false;
            kept.stuck = false;
            kept.failed = None;
            kept.refused = None;
            self.engine.set_saving_problem(None);
            self.engine.set_tabs_held(None);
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
        // A folder that is refused is left as it is: what it holds comes back once it is right (`tick`). The planted
        // `open-state-files-removed` goes on as if it held nothing.
        let removes = fault("open-state-files-removed");
        let took_over = !self.engine.tab_ids().is_empty();
        let usable = {
            let mut kept = self.kept.lock().unwrap();
            let layout = kept.settings.layout;
            kept.owed = !removes && layout && !took_over;
            let usable = !layout || self.look_at_folder(&mut kept);
            if kept.owed && !usable {
                kept.ready = true;
                return;
            }
            kept.owed = false;
            usable || removes
        };
        // So is one that cannot be read or written. The planted `failed-restore-goes-on` goes on.
        if let Err(why) = self.restore_inner() {
            let size = self.size_on_disk();
            let mut kept = self.kept.lock().unwrap();
            self.note_failure(&mut kept, why, size);
            if !removes && !fault("failed-restore-goes-on") {
                kept.owed = true;
                self.look_at_folder(&mut kept);
                kept.ready = true;
                return;
            }
            kept.failed = None;
            kept.usable = true;
        }
        self.engine.conversations_at_start();
        let mut kept = self.kept.lock().unwrap();
        kept.ready = true;
        kept.panes = self.engine.tab_ids().into_iter().collect();
        if took_over {
            // A file with no pane is left from something else: it goes (the planted `files-kept` keeps it).
            if !fault("files-kept") && usable {
                for pane in self.files_on_disk().difference(&kept.panes) {
                    let _ = fs::remove_file(self.file(pane));
                }
            }
        } else {
            // The restored panes are kept at once under their new ids, in the place of the old ones.
            kept.replaces = kept.settings.layout;
        }
        kept.save_due = defer_save;
        drop(kept);
        if !defer_save {
            self.save_now(true);
        }
    }

    /// Brings back what the folder holds. Err when it cannot be read or written now: then nothing was opened or changed.
    fn restore_inner(&self) -> Result<(), String> {
        let settings = self.kept.lock().unwrap().settings.clone();
        // A server that took over a running one (a handover) keeps its live panes and reads none of this. The planted
        // `handover-as-restart` restores on top of them.
        if !self.engine.tab_ids().is_empty() && !fault("handover-as-restart") {
            self.keep_after_takeover();
            return Ok(());
        }
        if !settings.layout {
            let mut kept = self.kept.lock().unwrap();
            self.remove_all(&mut kept);
            return Ok(());
        }
        self.ensure_folder()?;
        self.bring_back_saved(&settings, false).map(drop)
    }

    /// Reads the state file and opens what it holds, `beside` the tabs that are open or on a server with nothing open.
    /// Whether any tab came back; Err as for `restore_inner`.
    fn bring_back_saved(&self, settings: &Settings, beside: bool) -> Result<bool, String> {
        if !self.holds_state() {
            if !beside && let Err(why) = self.migrate() {
                eprintln!("boltty: restore: {why}");
            }
            return Ok(false);
        }
        let saved = match read_capped(&self.folder.join(STATE), STATE_BYTES) {
            Ok(bytes) => parse_state(&bytes),
            Err(Unread::Gone) => return Ok(false),
            Err(Unread::TooLarge) => Err("the state file is too large".to_owned()),
            Err(Unread::Failed(why)) => return Err(why),
        };
        let saved = match saved {
            Ok(saved) if saved.groups.is_empty() => return Ok(false),
            Ok(saved) => saved,
            Err(why) => return self.start_fresh(&why).map(|()| false),
        };
        let restoring = self.folder.join(RESTORING);
        let interrupted = restoring.exists() && !fault("programs-restarted");
        write_whole(&restoring, b"restoring\n").map_err(|why| self.named(&why))?;
        let result = self.bring_back(&saved, settings, interrupted, beside);
        let _ = fs::remove_file(&restoring);
        if interrupted {
            self.engine.notice(
                "Tabs and output are back; no program was started. The server stopped while restoring last time.",
            );
        }
        match result {
            Ok(()) => Ok(true),
            Err(why) if beside => {
                eprintln!("boltty: restore: {why}");
                let said = "The saved tabs could not be brought back beside the open ones. They stay saved for the \
                            next start of the session server, and nothing else is saved until then.";
                self.engine.notice(said);
                self.engine.set_saving_problem(Some(said.to_owned()));
                self.engine.set_tabs_held(Some(why));
                self.kept.lock().unwrap().stuck = true;
                Ok(false)
            }
            Err(why) => self.start_fresh(&why).map(|()| false),
        }
    }

    /// Brings back what a start had to leave because the folder could not be used, beside the tabs opened since, and
    /// saves from then on. If it cannot come back it stays as it is, and nothing is saved over it.
    fn bring_back_late(&self) {
        let settings = self.kept.lock().unwrap().settings.clone();
        let result = self.bring_back_saved(&settings, !self.engine.tab_ids().is_empty());
        let size = self.size_on_disk();
        let mut kept = self.kept.lock().unwrap();
        let back = match result {
            Ok(back) => back,
            Err(why) => return self.note_failure(&mut kept, why, size),
        };
        if kept.stuck {
            return;
        }
        self.engine.conversations_at_start();
        kept.owed = false;
        kept.replaces = true;
        let saved = self.save_all(&mut kept, true, Save::Now);
        if saved {
            self.say_saved_again(&mut kept, if back {
                "The saved tabs are back, and tabs and output are saved again."
            } else {
                "Tabs and output are saved again."
            });
        } else if back {
            // What keeps them from being saved is said by the next look at the folder.
            self.engine.notice("The saved tabs are back.");
            kept.refused = Some(String::new());
        }
    }

    /// After a handover the panes are the same panes: each takes its restore id back from the state file, and what runs
    /// on in it is still what the last server knew it to be. The planted `agent-lost-on-update` notices no agent in
    /// them again.
    fn keep_after_takeover(&self) {
        let mut kept = self.kept.lock().unwrap();
        if fault("agent-lost-on-update") {
            kept.unnoticed = self.engine.tab_ids().into_iter().collect();
        }
        let Ok(bytes) = read_capped(&self.folder.join(STATE), STATE_BYTES) else { return };
        let Ok(saved) = parse_state(&bytes) else { return };
        for (id, pane) in &saved.panes {
            if let Some(restore_id) = &pane.restore_id {
                self.engine.set_pane_restore_id(id, restore_id);
            }
            let ran = Ran {
                command: pane.command.clone(),
                process: pane.process.clone(),
                agent: pane.agent.clone(),
                agent_inside: pane.agent_inside,
                agent_behind: pane.agent_behind.clone(),
            };
            kept.used.insert(id.clone(), pane.used);
            // The line Boltty typed for a conversation, and that conversation, go on being the pane's.
            if let (Some(command), Some(agent)) = (&ran.command, &ran.agent)
                && command.contains(CONVERSATION_VARIABLE)
            {
                kept.resumed.insert(id.clone(), (command.clone(), agent.clone()));
            }
            if fault("agent-lost-on-update") {
                continue;
            }
            if ran.process.as_ref().is_some_and(|process| process.is_this_boots() && process.runs()) {
                if ran.agent.is_some() {
                    kept.agents.insert(id.clone(), ran.clone());
                }
                // Without its line (kept by a server that did not know the stored secrets) the pane's own says it.
                if ran.command.is_some() {
                    let seen = Seen { at: Instant::now(), line: ran.command.clone(), ran, programs: Vec::new() };
                    kept.ran.insert(id.clone(), seen);
                }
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
        // One that could not be read stays.
        if result.is_ok() {
            let _ = fs::remove_file(&old);
        }
        result.map(drop)
    }

    /// Opens the saved panes, shows each one's output and line, sets the layout, and starts what was listed. `beside`
    /// other tabs, these stay as they are, the one in front too, and the saved ones join the window used last.
    fn bring_back(&self, saved: &Saved, settings: &Settings, interrupted: bool, beside: bool) -> Result<(), String> {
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
        let shell = defaults["argv"][0].as_str().and_then(program).unwrap_or_default();
        let mut again: BTreeMap<&String, Again> =
            saved.panes.iter().map(|(old, pane)| (old, self.start_for(pane, settings, shell))).collect();
        one_pane_each(
            saved
                .panes
                .values()
                .zip(again.values_mut())
                .filter(|(pane, again)| {
                    again.start.is_some() && Path::new(again.folder.as_ref().unwrap_or(&pane.cwd)).is_dir()
                })
                .collect(),
        );
        let name_of = |old: &str| {
            saved.groups.iter().find(|g| g.layout.contains(old)).and_then(|g| g.name.clone()).unwrap_or_else(|| {
                let cwd = saved.panes.get(old).map(|p| p.cwd.as_str()).unwrap_or_default();
                Path::new(cwd).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| old.to_owned())
            })
        };
        let result = (|| {
            let front = Owner::workspace_get(engine)?;
            let front = front.groups.get(front.active).map(|group| group.focus.clone()).filter(|_| beside);
            // Each pane's saved output: skipped, and named in the notice, when it is too large or unreadable. All of it is
            // read before any pane opens: a new pane may have the id of an old one, whose file it then writes.
            let mut texts = BTreeMap::new();
            for old in saved.groups.iter().flat_map(|group| group.layout.leaves()).filter(|_| settings.lines > 0) {
                match read_capped(&self.file(&old), OUTPUT_BYTES as u64) {
                    Ok(bytes) => {
                        texts.insert(old, String::from_utf8_lossy(&bytes).into_owned());
                    }
                    Err(Unread::Gone) => {}
                    Err(Unread::TooLarge) if all_or_nothing => return Err("a saved output is too large".to_owned()),
                    Err(unread) => {
                        let why = if unread == Unread::TooLarge { "larger than 1 MiB" } else { "could not be read" };
                        skipped.push((name_of(&old), why));
                        self.kept.lock().unwrap().unread.insert(old);
                    }
                }
            }
            for group in &saved.groups {
                for old in group.layout.leaves() {
                    let pane = saved.panes.get(&old).ok_or("missing saved pane")?;
                    let tab = engine.call("open_tab", json!({"rows": pane.rows, "cols": pane.cols, "allow_agent": false}))?;
                    let id = tab["tab_id"].as_str().ok_or("missing new pane id")?.to_owned();
                    created.push(id.clone());
                    let text = texts.remove(&old).unwrap_or_default();
                    let Again { start, conversation, folder, says, .. } = again.remove(&old).unwrap_or_default();
                    let folder = folder.as_ref().unwrap_or(&pane.cwd);
                    let gone = !Path::new(folder).is_dir();
                    if gone && all_or_nothing {
                        return Err("a saved folder is gone".to_owned());
                    }
                    // The planted `restored-pane-in-home` opens every pane in the home folder.
                    let cwd = if gone || fault("restored-pane-in-home") { home.clone() } else { folder.clone() };
                    let mut after = Vec::new();
                    if gone {
                        after.push(format!("{} is gone: this pane opened in your home folder.", short(folder)));
                        if let Some(start) = &start {
                            after.push(format!("Not started here: {start}"));
                        }
                    }
                    let gone = gone && !fault("gone-folder-started");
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
                    // What is said beside a start holds only when it starts.
                    after.extend(says.filter(|_| start.is_none() || (starts_here && !survives)));
                    if survives && let Some(name) = running_name(pane) {
                        after.push(format!("Not started here: {name} is still running from before."));
                    }
                    engine.show_restored(&id, &text, &line, &after).map_err(|e| e.message)?;
                    // Nothing of the pane can be saved until the stored secrets are known, and its old file goes: what
                    // was saved, masked then, is saved under the pane's new name.
                    if engine.secrets_held() && !text.is_empty() {
                        self.kept.lock().unwrap().carried.insert(id.clone(), text);
                    }
                    // A pane's own mode comes back before its shell starts, so the first prompt already follows it.
                    if let Some(classic) = pane.classic {
                        engine.call("v3.pane_classic", json!({"tab_id": id, "classic": classic}))?;
                    }
                    if let Some(conversation) = conversation.filter(|_| starts_here && !survives) {
                        engine.give_conversation(&id, &conversation);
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
                            && !agent.typed
                            && !fault("agent-lost-on-second-restart")
                        {
                            // A name the server refuses leaves the pane without one; the restore goes on.
                            let _ = engine.call("v3.agent_tool_set", json!({"tab_id": id, "name": agent.name}));
                        }
                        if fault("agent-lost-on-second-restart") {
                            self.kept.lock().unwrap().unnoticed.insert(id.clone());
                        }
                        let ran = Ran {
                            command: pane.command.clone(),
                            process: pane.process.clone(),
                            agent: pane.agent.clone(),
                            ..Ran::default()
                        };
                        self.kept.lock().unwrap().used.insert(id.clone(), pane.used);
                        starts.push(Start { tab: id.clone(), text: start, ran, waited: pane.waiting });
                    }
                    ids.insert(old, id);
                }
            }
            let groups = saved
                .groups
                .iter()
                .map(|g| {
                    Ok(WorkspaceGroup {
                        layout: layout_store::remap(&g.layout, &ids)?,
                        focus: ids.get(&g.focus).ok_or("missing focus")?.clone(),
                        // The planted fault `tab-name-lost-on-move` brings the tab back without its name.
                        name: if fault("tab-name-lost-on-move") { None } else { g.name.clone() },
                        place: if fault("place-lost-on-restart") { None } else { g.place.clone() },
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            for tried in 1.. {
                let workspace = Owner::workspace_get(engine)?;
                // Beside other tabs these come first; each new pane has had a tab of its own until now.
                let mut all = workspace.groups;
                all.retain(|group| beside && !group.layout.leaves().iter().any(|pane| created.contains(pane)));
                let place = front.as_ref().and_then(|front| all.iter().position(|group| group.layout.contains(front)));
                let active = place.unwrap_or(all.len() + saved.active);
                all.extend(groups.iter().cloned());
                match Owner::workspace_set(engine, &Workspace { revision: workspace.revision, groups: all, active }) {
                    Ok(_) => break,
                    // A window changed its tabs in between.
                    Err(_) if beside && tried < WORKSPACE_TRIES => {}
                    Err(why) => return Err(why),
                }
            }
            for (old, handle) in &saved.handles {
                if let Some(id) = ids.get(old) {
                    let _ = engine.call("v3.tab_rename", json!({"tab_id": id, "handle": handle}));
                }
            }
            // The window groups, each with the panes of its tabs as they are now. The planted fault
            // `restore-forgets-windows` leaves them out. Tabs that come back beside others are in a window already.
            if !beside && !fault("restore-forgets-windows") {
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
            let mut kept = self.kept.lock().unwrap();
            kept.carried.clear();
            kept.unread.clear();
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
        // The planted `started-twice` starts what waited (for a client, or when the last server ended) twice.
        let again = fault("started-twice") && (start.waited || kept.settings.when == RestoreWhen::Connect);
        let line = if again { format!("{0} & {0}", start.text) } else { start.text.clone() };
        self.engine.type_at_prompt(&start.tab, line, PROMPT_WAIT);
        if let Some(agent) = &start.ran.agent {
            kept.resumed.insert(start.tab.clone(), (start.text.clone(), agent.clone()));
        } else {
            kept.listed.insert(start.tab.clone(), (start.text.clone(), start.ran.command.clone()));
        }
        kept.typed.insert(start.tab.clone(), (Instant::now(), start));
    }

    /// What pane `id` runs, as the state keeps it. A start that has not run yet counts, and with `shutdown` so does
    /// what ended in the last few seconds.
    fn ran_now(&self, id: &str, facts: &PaneFacts, kept: &mut Kept, save: Save) -> Ran {
        let mut facts = facts.clone();
        // The planted `held-line-is-nothing` takes a line that cannot be masked yet for no line.
        if fault("held-line-is-nothing") && facts.command.is_none() {
            facts.line = None;
        }
        // The planted `waiting-start-forgotten` keeps only what runs already.
        if !fault("waiting-start-forgotten") {
            if let Some(start) = kept.pending.iter().find(|start| start.tab == id) {
                return start.ran.clone();
            }
            if let Some((since, start)) = kept.typed.get(id) {
                // Without a masked line, what runs is sure to be the start only once the shell has reported its line and
                // the program is there: the shell reports it a moment before.
                let unsure = facts.command.is_none() && (!facts.programs.is_empty() || facts.process.is_none());
                if since.elapsed() < START_WAIT && (!runs(&facts, &start.text) || unsure) {
                    return start.ran.clone();
                }
                kept.typed.remove(id);
            }
        }
        // While the stored secrets are not known a line cannot be masked, so it cannot be kept. The one Boltty typed is
        // an entry of the settings, and the state file held it already, so it needs no masking, whenever it is seen.
        if facts.command.is_none()
            && let Some((line, command)) = kept.listed.get(id)
            && facts.line.as_ref() == Some(line)
        {
            facts.command = command.clone();
        }
        let believes_marks = fault("prompt-mark-ends-agent");
        let process = facts.process.and_then(|(pid, start)| Running::now(pid, start));
        // The shell's marks say what runs and when it ended, but any text a program shows can hold them. So the command
        // the shell first reported for a process stays that process's while it has the terminal (the planted
        // `prompt-mark-ends-agent` believes every mark). One read from the process itself follows it.
        if let Some(seen) = kept.ran.get(id).filter(|seen| !believes_marks && process.is_some() && seen.ran.process == process)
            && (facts.line.is_none() || seen.programs.is_empty())
        {
            // One seen while the stored secrets were not known has its masked form only now.
            if facts.line != seen.line || facts.command.is_none() {
                facts.command = seen.ran.command.clone();
            }
            facts.line = seen.line.clone();
            facts.programs = seen.programs.clone();
        }
        let mut now = Ran {
            agent: self.agent_now(id, &facts, kept),
            process: process.filter(|_| facts.line.is_some()),
            command: facts.command.clone(),
            ..Ran::default()
        };
        // Once noted, a stopped agent's own command is not looked into.
        if now.agent.is_none()
            && let Some(line) = facts.line.as_ref().filter(|_| facts.programs.is_empty())
        {
            let inside = self.agent_inside(id, &now.process, kept);
            now.agent_inside = inside.is_some();
            now.agent_behind = inside.filter(|_| !names_a_program(line));
        }
        // An agent is the pane's until its process has ended, also while it is stopped behind the shell's prompt.
        if now.agent.is_some() && now.process.is_some() {
            now = self.with_conversation(id, now, facts.line.as_ref(), kept, save);
            kept.agents.insert(id.to_owned(), now.clone());
        } else if let Some(seen) = kept.agents.get(id)
            && !believes_marks
            && now.agent.is_none()
            && seen.agent.as_ref().is_some_and(|agent| agent.typed || facts.agent.as_ref() == Some(&agent.name))
            && seen.process.as_ref().is_some_and(Running::runs)
        {
            let (seen, line) = (seen.clone(), kept.ran.get(id).and_then(|seen| seen.line.clone()));
            let seen = self.with_conversation(id, seen, line.as_ref(), kept, save);
            kept.agents.insert(id.to_owned(), seen.clone());
            now = if facts.line.is_none() { seen } else { Ran { agent: seen.agent, agent_inside: false, agent_behind: None, ..now } };
        }
        if facts.line.is_some() {
            kept.ran.insert(id.to_owned(), Seen { at: Instant::now(), ran: now.clone(), line: facts.line, programs: facts.programs });
        } else if save == Save::Shutdown
            && !fault("stopping-agent-forgotten")
            && let Some(seen) = kept.ran.get(id)
            && seen.at.elapsed() <= ENDED_BY_SHUTDOWN
        {
            return seen.ran.clone();
        }
        now
    }

    /// `ran`, an agent's run in pane `id`, with the conversation it has open: what its last report says (one that was
    /// refused says nothing), else what its file says, looked up every few seconds and at every save, and until one of
    /// them says something the one Boltty started it with. A file that is gone
    /// or cannot be read keeps the last answer for a few seconds: the agent may be ending, or writing it. Not looked up
    /// for an agent without a command to resume a conversation with.
    fn with_conversation(&self, id: &str, mut ran: Ran, typed_line: Option<&String>, kept: &mut Kept, save: Save) -> Ran {
        let Some((agent, process)) = ran.agent.as_mut().zip(ran.process.as_ref()) else { return ran };
        *agent = AgentRun::new(agent.name.clone(), agent.typed);
        let Some(tool) = kept.settings.agents.iter().find(|tool| tool.name == agent.name) else { return ran };
        let own = tool.resume_conversation_command.as_ref();
        let leader = (process.pid, process.start);
        let processes = || {
            let chain = self.engine.foreground_chain(id);
            if chain.contains(&leader) { chain } else { vec![leader] }
        };
        let source = own.and_then(|_| tool.conversation_source());
        // A parent's report counts before its child's, so the leader's own settles it without a look at the others, which
        // reads their files at every look.
        let said = self.engine.has_reports(id).then(|| {
            self.engine.reported(id, &[leader]).or_else(|| self.engine.reported(id, &processes()))
        });
        let said = said.flatten();
        // The planted `file-before-report` believes the file first.
        let filed = || source.is_some_and(|source| matches!(told_by_file(source, &processes()).0, Told::Conversation(_)));
        let said = said.filter(|_| !(fault("file-before-report") && filed()));
        match (&said, own) {
            // The planted `clear-ignored` goes on with what was open before, `file-after-clear` with the file.
            (Some(Said::Clear), _) if fault("clear-ignored") => {
                *agent = kept.agents.get(id).and_then(|ran| ran.agent.clone()).unwrap_or_else(|| agent.clone());
                return ran;
            }
            (Some(Said::Clear), _) if !(fault("file-after-clear") && filed()) => {
                agent.without = Some(Without::Cleared);
                return ran;
            }
            (Some(Said::Command { argv, cwd, folder }), Some(own)) => match reported_conversation(own, argv) {
                Err(()) => {
                    agent.without = Some(Without::OtherOptions);
                    return ran;
                }
                // An id Boltty does not take is a refused report.
                Ok(named) => {
                    if let Some(conversation) = conversation_id(&json!(named)) {
                        agent.conversation = Some(conversation);
                        let named = cwd.is_some();
                        agent.folder = cwd.clone().or_else(|| folder.clone()).map(|path| Folder { path, named });
                        return ran;
                    }
                }
            },
            _ => {}
        }
        if own.is_none() {
            return ran;
        }
        let last = kept.known.remove(id).filter(|known| known.process == *process);
        if let Some(known) = last.as_ref()
            && ((save == Save::Look && known.at.elapsed() < look_again(known.first, CONVERSATION_LOOK))
                || (fault("half-file-final") && known.conversation.is_none() && known.missed.is_some()))
        {
            agent.conversation = known.conversation.clone();
            if known.given {
                agent.folder = self.started_in(id, kept);
            }
            kept.known.extend(last.map(|known| (id.to_owned(), known)));
            return ran;
        }
        // The planted `half-file-final` never looks again after a file it could not read.
        let unchanged = last.as_ref().and_then(|known| {
            let (path, stamp) = known.file.as_ref().filter(|_| known.missed.is_none())?;
            (platform::file_stamp(path) == Some(*stamp)).then(|| known.conversation.clone()).flatten()
        });
        let (told, file) = match unchanged {
            Some(conversation) => (Told::Conversation(conversation), last.as_ref().and_then(|known| known.file.clone())),
            None => source.map_or((Told::NoFile, None), |source| told_by_file(source, &processes())),
        };
        // Not once the agent reported something else, even if that was refused. The planted
        // `conversation-lost-on-second-restart` forgets it.
        let started_with = || {
            if said.is_some() || fault("conversation-lost-on-second-restart") {
                return None;
            }
            let (line, agent) = kept.resumed.get(id)?;
            (typed_line == Some(line)).then(|| agent.conversation.clone()).flatten()
        };
        let first = last.as_ref().map_or_else(Instant::now, |known| known.first);
        let (conversation, given, missed) = match (told, last) {
            (Told::Conversation(found), _) => (Some(found), false, None),
            (Told::NoFile, None) => (started_with(), true, None),
            (Told::NoFile, Some(known)) if known.given && said.is_none() => (known.conversation, true, None),
            (Told::Unreadable, None) => (None, false, Some(Instant::now())),
            (_, Some(known)) => {
                let since = known.missed.unwrap_or_else(Instant::now);
                (known.conversation.filter(|_| since.elapsed() <= ENDED_BY_SHUTDOWN), false, Some(since))
            }
        };
        agent.conversation = conversation.clone();
        if given {
            agent.folder = self.started_in(id, kept);
        }
        let known = Known { first, at: Instant::now(), process: process.clone(), conversation, file, given, missed };
        kept.known.insert(id.to_owned(), known);
        ran
    }

    /// The folder of the report that named the conversation Boltty started pane `id`'s agent with.
    fn started_in(&self, id: &str, kept: &Kept) -> Option<Folder> {
        kept.resumed.get(id).and_then(|(_, agent)| agent.folder.clone())
    }

    /// The agent that runs in pane `id`: the one the pane was opened for while its command runs, the one whose resume
    /// command Boltty typed, or one the user typed. The planted `typed-agent-ignored` finds only the first, and
    /// `wrapper-as-agent` also takes the agent that another program started.
    fn agent_now(&self, id: &str, facts: &PaneFacts, kept: &Kept) -> Option<AgentRun> {
        if kept.unnoticed.contains(id) {
            return None;
        }
        let agents = &kept.settings.agents;
        if let Some(name) = facts.agent.as_ref().filter(|_| agent_runs(facts, agents)) {
            return Some(AgentRun::new(name.clone(), false));
        }
        if fault("typed-agent-ignored") {
            return None;
        }
        if let Some((line, agent)) = kept.resumed.get(id)
            && facts.line.as_ref() == Some(line)
        {
            return Some(agent.clone());
        }
        let found = typed_agent(facts, agents).map(|agent| agent.name.clone()).or_else(|| {
            let look = fault("wrapper-as-agent") && facts.line.is_some();
            look.then(|| named_agent(&self.engine.foreground_names(id), agents).map(|agent| agent.name.clone())).flatten()
        });
        found.map(|name| AgentRun::new(name, true))
    }

    /// The agent that the program that runs in pane `id`, itself no agent, started: looked for anew for a new process
    /// and every few seconds, since it may start it later. Once found it stays so for that process.
    fn agent_inside(&self, id: &str, process: &Option<Running>, kept: &mut Kept) -> Option<String> {
        let before = kept.inside.get(id).filter(|inside| inside.process == *process);
        if let Some(inside) = before
            && (inside.found.is_some() || inside.last.elapsed() < look_again(inside.first, INSIDE_LOOK))
        {
            return inside.found.clone();
        }
        let first = before.map_or_else(Instant::now, |inside| inside.first);
        let found = named_agent(&self.engine.foreground_names(id), &kept.settings.agents).map(|agent| agent.name.clone());
        let inside = Inside { process: process.clone(), first, last: Instant::now(), found: found.clone() };
        kept.inside.insert(id.to_owned(), inside);
        found
    }

    /// What the pane menu asks before it offers to start pane `id`'s running command again after a restart: the command
    /// as `restore_programs` would hold it, and why it cannot (the first reason that applies), null when it can. One
    /// that is on the list already has no reason, so it can always be taken off. The planted `unsafe-program-added`
    /// refuses nothing.
    pub fn program_check(&self, id: &str) -> Result<Value, CoreError> {
        let facts = self.engine.pane_facts(id, true)?;
        let mut kept = self.kept.lock().unwrap();
        let ran = self.ran_now(id, &facts, &mut kept, Save::Look);
        let answer = |command: Option<&str>, reason: Option<&str>| {
            Ok(json!({"command": command, "reason": reason.filter(|_| !fault("unsafe-program-added"))}))
        };
        let line = match self.engine.running_line(id) {
            _ if facts.acp => return answer(None, Some("agent")),
            None => return answer(None, Some("nothing_running")),
            Some(_) if facts.line.is_none() && ran.command.is_none() => return answer(None, Some("nothing_running")),
            Some(RunningLine::Typed(line)) => Some(line),
            Some(RunningLine::Arguments(arguments)) => line_of(&arguments),
        };
        if let Some(line) = &line
            && kept.settings.programs.contains(line)
        {
            return answer(Some(line), None);
        }
        if ran.agent.is_some() {
            return answer(line.map(|line| self.engine.mask_message(&line)).as_deref(), Some("agent"));
        }
        let Some(line) = line else { return answer(None, Some("line_unknown")) };
        // Until the stored secrets are known nobody can say whether the line holds one.
        if self.engine.secrets_held() {
            return answer(None, Some("line_unknown"));
        }
        let masked = self.engine.mask_message(&line);
        let full = kept.settings.programs.len() >= RESTORE_PROGRAMS_MOST;
        // A prompt mark in shown text can make another line look like the running one; what the restore keeps decides.
        let known = masked != line || line.chars().any(char::is_control) || ran.command.as_ref() == Some(&line);
        let reason = refused(&line, &masked).or((!known).then_some("line_unknown")).or(full.then_some("list_full"));
        // Only a line that may go on the list leaves the server as it was typed.
        answer(Some(if reason.is_some() { &masked } else { &line }), reason)
    }

    /// What starts again in a restored pane, or what it says instead. An agent's pane gets that agent's
    /// command for the conversation it had open, else its `resume_command`, when `restore_agents` allows it; any other pane the `restore_programs` entry its running command
    /// was exactly, typed as the settings hold it. Nothing for an agent shown in Blocks.
    fn start_for(&self, pane: &Pane, settings: &Settings, shell: &str) -> Again {
        let nothing = Again::default();
        let (starts, says) = (Again::starts, Again::says);
        if pane.acp {
            return nothing;
        }
        if let Some(command) = &pane.command {
            // The planted `any-command-run` starts whatever ran, `unlisted-program-started` what ran and was no agent;
            // `state-line-typed` types the state file's line when it starts with an entry.
            if fault("any-command-run") || (fault("unlisted-program-started") && pane.agent.is_none()) {
                return starts(command.clone());
            }
            if fault("state-line-typed") && pane.agent.is_none() && settings.programs.iter().any(|entry| command.starts_with(entry.as_str())) {
                return starts(command.clone());
            }
        }
        // With AI features off no agent comes back. The planted `agent-resumed-without-ai` resumes them, and
        // `agent-mode-ignored` resumes every agent whatever the setting.
        let which = if fault("agent-mode-ignored") { RestoreAgents::Typed } else { settings.which_agents };
        let ai_off = self.engine.ai_features_refused() && !fault("agent-resumed-without-ai");
        let allowed = |typed: bool| match which {
            RestoreAgents::Off => false,
            RestoreAgents::Boltty => !ai_off && !typed,
            RestoreAgents::Typed => !ai_off && !(typed && fault("typed-agent-ignored")),
        };
        if let Some(run) = &pane.agent {
            // A state file of 2.6.4 or older names the agent also after it quit; with no command it was at its prompt.
            if (pane.command.is_none() && !pane.known_run && !fault("ended-agent-resumed")) || !allowed(run.typed) {
                return nothing;
            }
            let name = &run.name;
            let Some(agent) = settings.agents.iter().find(|agent| agent.name == *name) else {
                return says(format!("Not started here: {name} is not in Settings > Agents."));
            };
            match run.without {
                Some(Without::Cleared) => return says(format!("Not started here: {name} had no conversation open.")),
                Some(Without::OtherOptions) => {
                    return says(format!(
                        "Not started here: {name} was started with other options than its resume command."
                    ));
                }
                None => {}
            }
            let own = agent.resume_conversation_command.as_ref();
            if let Some((own, conversation)) = own.zip(run.conversation.as_ref()) {
                // Only these read the typed line alike. The planted `conversation-typed-in-any-shell` types it anyway.
                if !matches!(shell, "bash" | "zsh" | "fish") && !fault("conversation-typed-in-any-shell") {
                    return says(format!(
                        "Not started here: {name}'s conversation can be resumed only in bash, zsh or fish."
                    ));
                }
                // A folder the agent named itself must be there; the one its process was in is only the better guess.
                let folder = run.folder.as_ref().filter(|_| !fault("report-folder-ignored"));
                let there = folder.is_none_or(|folder| Path::new(&folder.path).is_dir());
                if !there && folder.is_some_and(|folder| folder.named) {
                    return says(format!("Not started here: the folder {name} was working in is gone."));
                }
                // The planted `conversation-in-typed-line` types the id itself.
                let named = if fault("conversation-in-typed-line") {
                    conversation.clone()
                } else {
                    format!("\"${CONVERSATION_VARIABLE}\"")
                };
                return Again {
                    conversation: Some(conversation.clone()),
                    folder: folder.filter(|_| there).map(|folder| folder.path.clone()),
                    ..starts(own.replace(CONVERSATION, &named))
                };
            }
            // The planted `placeholder-typed` types the command without a conversation to put into it.
            if let Some(own) = own.filter(|_| fault("placeholder-typed")) {
                return starts(own.clone());
            }
            return match &agent.resume_command {
                Some(resume) => Again {
                    latest: true,
                    says: Some("Which conversation this pane had is not known: resuming the latest in this folder.".into()),
                    ..starts(resume.clone())
                },
                // The planted `resume-guessed` makes one up from the agent's command.
                None if fault("resume-guessed") => starts(format!("{} --continue", agent.command)),
                None if own.is_some() => {
                    says(format!("Not started here: Boltty could not tell which {name} conversation was open."))
                }
                None => says(format!(
                    "{name} was running here. It has no Resume command, so it was not started (Settings > Agents)."
                )),
            };
        }
        if let Some(entry) = settings.programs.iter().find(|entry| Some(*entry) == pane.command.as_ref()) {
            // The planted `entry-respaced` squeezes the entry's blanks.
            return starts(if fault("entry-respaced") {
                entry.split_whitespace().collect::<Vec<_>>().join(" ")
            } else {
                entry.clone()
            });
        }
        // Nothing says which part of a longer line to type again, so it says why the agent is not there. The planted
        // `longer-command-unsaid` says nothing, and `longer-command-started` types the agent's Resume command.
        if let Some(name) = pane.agent_behind.as_ref().filter(|_| allowed(true) && !fault("longer-command-unsaid")) {
            let agent = settings.agents.iter().find(|agent| agent.name == *name);
            if let Some(resume) = agent.and_then(|agent| agent.resume_command.as_ref())
                && fault("longer-command-started")
            {
                return starts(resume.clone());
            }
            return says(format!("Not started here: {name} was started as part of a longer command."));
        }
        let Some(command) = &pane.command else { return nothing };
        // The program alone, never its arguments: they may hold a task or a secret.
        match program(command) {
            Some(name) if pane.agent_inside && allowed(true) && names_a_program(command) => {
                says(format!("Not started here: {name} is not in Settings > Agents."))
            }
            _ => nothing,
        }
    }

    /// The state to keep now: the layout, names, folders, sizes and what runs in each pane. None while a pane cannot
    /// be read (its shell just ended): the next look keeps it. `save` says what it is for.
    fn state_now(&self, kept: &mut Kept, save: Save) -> Option<Vec<u8>> {
        let engine = &self.engine;
        let workspace = Owner::workspace_get(engine).ok()?;
        let mut terminals = Map::new();
        let mut agents = Vec::new();
        for group in &workspace.groups {
            for id in group.layout.leaves() {
                let facts = engine.pane_facts(&id, save != Save::Look).ok()?;
                let ran = self.ran_now(&id, &facts, kept, save);
                let cwd = facts.cwd?;
                let mut pane = json!({"cwd": cwd, "rows": facts.rows, "cols": facts.cols});
                if let Some(command) = ran.command {
                    pane["command"] = json!(command);
                }
                if let Some(process) = ran.process {
                    pane["process"] = json!({"pid": process.pid, "start": process.start, "boot_id": process.boot_id});
                }
                if let Some(agent) = ran.agent {
                    // An older server knows only `agent`, for an agent started from Boltty.
                    if !agent.typed {
                        pane["agent"] = json!(agent.name);
                    }
                    pane["agent_run"] = agent.write();
                    let place = kept.used.get(&id).copied().unwrap_or(0);
                    agents.push((engine.last_input(&id), place, id.clone()));
                }
                if ran.agent_inside {
                    pane["agent_inside"] = json!(true);
                }
                if let Some(name) = ran.agent_behind {
                    pane["agent_behind"] = json!(name);
                }
                if fault("token-saved") {
                    pane["token"] = json!(engine.planted_token(&id));
                }
                if fault("started-twice") && (kept.typed.contains_key(&id) || kept.pending.iter().any(|start| start.tab == id)) {
                    pane["waiting"] = json!(true);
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
        // Places rather than times: they change only when another pane is used, not with every key.
        agents.sort();
        for (place, (_, _, id)) in (1u64..).zip(agents) {
            terminals[&id]["used"] = json!(place);
            kept.used.insert(id, place);
        }
        let mut value = json!({"version": state_version(), "saved_at": null, "active": workspace.active, "groups": workspace.groups, "terminals": terminals});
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

    /// The state `undated`, as `state_now` gives it, with the time it is written. States are compared without it, a few
    /// times a second, so it goes in only here.
    fn dated(undated: &[u8]) -> Vec<u8> {
        const NONE: &[u8] = b"\"saved_at\":null";
        // No text in the state can look like it: there its quotes are escaped.
        let Some(at) = undated.windows(NONE.len()).position(|part| part == NONE) else { return undated.to_vec() };
        let mut dated = undated[..at].to_vec();
        dated.extend_from_slice(format!("\"saved_at\":{}", now_secs()).as_bytes());
        dated.extend_from_slice(&undated[at + NONE.len()..]);
        dated
    }

    /// Saves pane `id`'s output now; an empty pane, or one showing a full-screen program, keeps its file as it is.
    /// The time noted for the save is from before the text is read, so output that arrives meanwhile counts as new.
    /// The planted `saved-time-after-text` notes the time afterwards, and `unsaved-output-forgotten` counts output whose
    /// file could not be written as saved.
    fn save_output(&self, id: &str, kept: &mut Kept) {
        // The text is held back until the stored secrets are known: the file stays, and the pane is still due.
        let Some((text, (saved_at, history))) = self.output_now(id, kept.settings.lines) else { return };
        if let Some(text) = text {
            if self.store(kept, &self.file(id), text.as_bytes()) {
                kept.files.insert(id.to_owned());
            } else if !fault("unsaved-output-forgotten") {
                // What could not be written is still due, at the next pass.
                if let Some((_, known)) = kept.saved.get_mut(id) {
                    *known = history;
                }
                return;
            }
        }
        kept.saved.insert(id.to_owned(), (saved_at, history));
    }

    /// Pane `id`'s output to save, with what `Kept::saved` notes of it: no text for an empty pane or one showing a
    /// full-screen program. None while it is held back.
    fn output_now(&self, id: &str, lines: usize) -> Option<(Option<String>, (Instant, usize))> {
        let begun = Instant::now();
        let text = match self.engine.agent_conversation(id, lines, OUTPUT_BYTES) {
            Ok(Some(text)) => Some(text),
            _ => self.engine.saved_output(id, lines, OUTPUT_BYTES).ok()?,
        };
        let history = self.engine.history_size(id).unwrap_or(0);
        Some((text, (if fault("saved-time-after-text") { Instant::now() } else { begun }, history)))
    }

    /// Replaces what the last server kept, now that it is brought back, with what this one has: every new file is
    /// written beside the old ones first, so that nothing is lost when that fails. True once it is done.
    fn replace(&self, kept: &mut Kept, save: Save) -> bool {
        let Some(now) = self.state_now(kept, save) else { return false };
        if self.ensure_folder().is_err() {
            return false;
        }
        let lines = kept.settings.lines;
        let (mut files, mut notes) = (Vec::new(), Vec::new());
        for pane in self.engine.tab_ids().into_iter().filter(|_| lines > 0) {
            let (text, note) = self.output_now(&pane, lines).unzip();
            notes.extend(note.map(|note| (pane.clone(), note)));
            if let Some(text) = text.flatten().or_else(|| kept.carried.get(&pane).cloned()) {
                files.push((pane, text));
            }
        }
        let state = Self::dated(&now);
        let mut written = Vec::new();
        let result = files
            .iter()
            .map(|(pane, text)| (self.file(pane), text.as_bytes()))
            .chain([(self.folder.join(STATE), state.as_slice())])
            .try_for_each(|(path, bytes)| write_beside(&path, bytes).map(|temp| written.push((temp, path))))
            .map_err(|why| self.named(&why))
            .and_then(|()| if kept.unread.is_empty() { Ok(()) } else { self.set_aside(&kept.unread, false).map(drop) });
        if let Err(why) = result {
            for (temp, _) in written {
                let _ = fs::remove_file(temp);
            }
            self.engine.set_tabs_held(Some(why.clone()));
            let size = files.iter().map(|(_, text)| text.len()).sum::<usize>() + state.len();
            self.note_failure(kept, why, size);
            return false;
        }
        kept.unread.clear();
        // From here on no room is needed. The state goes last.
        let mut failed = None;
        for (temp, path) in written {
            if let Err(error) = fs::rename(&temp, &path) {
                let _ = fs::remove_file(&temp);
                failed = Some(self.named(&error.to_string()));
            }
        }
        if let Some(why) = failed {
            self.note_failure(kept, why, state.len());
            return false;
        }
        kept.files = files.into_iter().map(|(pane, _)| pane).collect();
        // The old panes' files are read, and a file with no pane is left from something else: they go (the planted
        // `files-kept` keeps them).
        if !fault("files-kept") {
            for pane in self.files_on_disk().difference(&kept.files) {
                let _ = fs::remove_file(self.file(pane));
            }
        }
        kept.saved.extend(notes);
        kept.state = Some(now);
        kept.state_changed = None;
        kept.carried.clear();
        kept.replaces = false;
        self.engine.set_tabs_held(None);
        true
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
            if begins && kept.replaces {
                self.replace(&mut kept, Save::Now);
            } else if begins && kept.settings.layout && kept.settings.lines > 0 && !kept.owed {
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
            kept.resumed.remove(&closed);
            kept.listed.remove(&closed);
            kept.inside.remove(&closed);
            kept.known.remove(&closed);
            kept.used.remove(&closed);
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
        if kept.looked.is_none_or(|at| at.elapsed() >= FOLDER_LOOK) {
            self.look_at_folder(&mut kept);
        }
        if kept.owed {
            // The planted `held-tabs-wait-for-restart` leaves them for the next start.
            let comes_back = kept.usable && !kept.stuck && !fault("held-tabs-wait-for-restart");
            drop(kept);
            if comes_back {
                self.bring_back_late();
            }
            return;
        }
        if !kept.usable && !fault("unsaved-output-forgotten") {
            return;
        }
        // After a time without saves everything unsaved is written at once.
        if kept.usable && (kept.replaces || kept.refused.is_some()) {
            if self.save_all(&mut kept, false, Save::Now) {
                self.say_saved_again(&mut kept, "Tabs and output are saved again.");
            }
            return;
        }
        // The layout: written a second after it changed.
        if let Some(now) = self.state_now(&mut kept, Save::Look) {
            let changed = kept.state.as_ref() != Some(&now);
            if changed {
                match &kept.state_changed {
                    Some((since, bytes)) if *bytes == now => {
                        if since.elapsed() >= Duration::from_secs(1)
                            && self.store(&mut kept, &self.folder.join(STATE), &Self::dated(&now))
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
        if !kept.ready || !kept.settings.layout || kept.owed {
            return;
        }
        self.save_all(&mut kept, all, if shutdown { Save::Shutdown } else { Save::Now });
    }

    /// Writes the state, and with `all` every pane's output (else those with new output). False when something could not
    /// be written. The planted `saved-files-swapped-singly` writes over what a restart brought back file by file.
    fn save_all(&self, kept: &mut Kept, all: bool, save: Save) -> bool {
        if kept.replaces && !fault("saved-files-swapped-singly") {
            return self.replace(kept, save);
        }
        let Some(now) = self.state_now(kept, save) else { return false };
        if !self.store(kept, &self.folder.join(STATE), &Self::dated(&now)) {
            return false;
        }
        kept.state = Some(now);
        kept.state_changed = None;
        for pane in self.engine.tab_ids().into_iter().filter(|_| kept.settings.lines > 0).collect::<Vec<_>>() {
            let since = kept.saved.get(&pane).map(|(at, _)| *at);
            let new_output = match (since, self.engine.last_output(&pane).ok()) {
                (Some(saved), Some(output)) => output > saved,
                _ => true,
            };
            if all || new_output {
                self.save_output(&pane, kept);
            }
            if !kept.usable {
                return false;
            }
        }
        kept.replaces = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_goes_into_the_state_as_it_is_written() {
        let state = json!({"version": 2, "saved_at": null, "active": 0, "groups": [{"name": "\"saved_at\":null"}], "terminals": {"t1": {"command": "\"saved_at\":null"}}});
        let written = Restore::dated(&serde_json::to_vec(&state).unwrap());
        let read: Value = serde_json::from_slice(&written).unwrap();
        assert!(read["saved_at"].as_i64().is_some_and(|at| (now_secs() - at).abs() <= 1));
        assert_eq!(read["groups"], state["groups"]);
        assert_eq!(read["terminals"], state["terminals"]);
    }

    /// A restore in a folder of its own, which the test removes.
    fn in_folder(name: &str) -> Restore {
        let top = std::env::temp_dir().join(format!("boltty-restore-{name}-{}", std::process::id()));
        fs::create_dir_all(&top).unwrap();
        let settings = Settings::of(&Config::default());
        let restore = Restore::new(Engine::new(), &top.join("s.sock"), settings).unwrap();
        Restore { folder: top.join("state/restore/x"), ..restore }
    }

    #[test]
    fn a_damaged_state_file_is_kept_aside_with_its_output() {
        let restore = in_folder("damaged");
        restore.ensure_folder().unwrap();
        fs::write(restore.folder.join(STATE), "{").unwrap();
        fs::write(restore.file("t1"), "text").unwrap();
        let first = restore.set_aside(&restore.files_on_disk(), true).unwrap();
        assert_eq!(fs::read(first.join(STATE)).unwrap(), b"{");
        assert_eq!(fs::read(first.join("t1.scrollback")).unwrap(), b"text");
        assert!(!restore.holds_state() && restore.files_on_disk().is_empty());
        // Another one goes into a folder of its own.
        fs::write(restore.file("t1"), "later").unwrap();
        assert_ne!(restore.set_aside(&restore.files_on_disk(), true).unwrap(), first);
        assert_eq!(fs::read(first.join("t1.scrollback")).unwrap(), b"text");
        fs::remove_dir_all(restore.socket.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_says_why_it_was_not_read() {
        let restore = in_folder("unread");
        restore.ensure_folder().unwrap();
        let path = restore.folder.join(STATE);
        assert_eq!(read_capped(&path, 4), Err(Unread::Gone));
        write_whole(&path, b"12345").unwrap();
        assert_eq!(read_capped(&path, 5), Ok(b"12345".to_vec()));
        assert_eq!(read_capped(&path, 4), Err(Unread::TooLarge));
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(matches!(read_capped(&path, 4), Err(Unread::Failed(why)) if why.starts_with(&path.display().to_string())));
        fs::remove_dir_all(restore.socket.parent().unwrap()).unwrap();
    }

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
    fn a_report_names_a_conversation_only_in_the_agents_own_command() {
        let said = |argv: &[&str]| {
            let argv: Vec<String> = argv.iter().map(|word| (*word).to_owned()).collect();
            reported_conversation("/opt/tool --fast --open {conversation}", &argv)
        };
        assert_eq!(said(&["tool", "--fast", "--open", "c 1"]), Ok("c 1".into()));
        assert_eq!(said(&["/usr/bin/tool", "--fast", "--open", "c"]), Ok("c".into()));
        for other in [&["tool", "--open", "c"][..], &["tool", "--slow", "--open", "c"], &["tool", "--fast", "--open", "c", "x"], &["other", "--fast", "--open", "c"]] {
            assert_eq!(said(other), Err(()), "{other:?}");
        }
    }

    fn tool(command: &str) -> AgentTool {
        AgentTool { name: command.into(), command: command.into(), ..AgentTool::default() }
    }

    #[test]
    fn the_typed_line_names_the_agent() {
        let agents = ["tool --all", "tool", "tool --fast --deep", "other"].map(tool);
        let typed = |line: &str| {
            let facts = PaneFacts { line: Some(line.into()), ..PaneFacts::default() };
            typed_agent(&facts, &agents).map(|agent| agent.name.clone())
        };
        assert_eq!(typed("tool").as_deref(), Some("tool"));
        assert_eq!(typed("/opt/bin/tool \"a b\"").as_deref(), Some("tool"));
        assert_eq!(typed("tool --all x").as_deref(), Some("tool --all"));
        assert_eq!(typed("tool --fast --deep").as_deref(), Some("tool --fast --deep"));
        assert_eq!(typed("echo tool"), None);
        assert_eq!(typed("tools"), None);
        // Without the typed line the running program's names decide, the first entry first.
        let facts = PaneFacts { line: Some("node x".into()), programs: vec!["node".into(), "other".into()], ..PaneFacts::default() };
        assert_eq!(typed_agent(&facts, &agents).map(|agent| agent.name.as_str()), Some("other"));
    }

    #[test]
    fn a_line_is_refused_for_its_form_before_anything_else() {
        let longest = "x".repeat(256);
        assert_eq!(refused("make  -k \"a b\"", "make  -k \"a b\""), None);
        assert_eq!(refused(&longest, &longest), None);
        assert_eq!(refused("a\nb", "a\nb"), Some("several_lines"));
        assert_eq!(refused("a\tb", "a\tb"), Some("control_character"));
        assert_eq!(refused(&format!("{longest}x"), &longest), Some("too_long"));
        assert_eq!(refused("a key", "a ***"), Some("secret"));
        let line = |arguments: &[&str]| line_of(&arguments.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>());
        assert_eq!(line(&["make", "-k", "--jobs=2"]).as_deref(), Some("make -k --jobs=2"));
        for other in [&["a b"][..], &["a", "$HOME"], &["it's"], &["a", ""], &["a;b"], &["1"; 9]] {
            assert_eq!(line(other), None, "{other:?}");
        }
    }

    #[test]
    fn only_a_line_that_is_one_program_is_named() {
        assert!(names_a_program("wrap --private x"));
        assert!(names_a_program(" ./run.sh x\n"));
        let longer = [
            "cd x && tool", "env A=1 tool", "A=1 tool", "sudo tool", "(tool)", "a | tool", "", "a\ntool", "sh run.sh",
            "/bin/bash -c tool", "for i in 1 2; do tool; done", "while true; do tool; done",
        ];
        for line in longer {
            assert!(!names_a_program(line), "{line}");
        }
    }

    #[test]
    fn an_agent_behind_a_longer_command_is_named_and_not_started() {
        let restore = in_folder("behind");
        let read = |pane: Value| {
            let mut pane = pane;
            pane["cwd"] = json!("/");
            pane["rows"] = json!(24);
            pane["cols"] = json!(80);
            let state = json!({"version": 2, "saved_at": 1, "active": 0,
                "groups": [{"layout": {"Leaf": "t1"}, "focus": "t1", "name": null}], "terminals": {"t1": pane}});
            parse_state(&serde_json::to_vec(&state).unwrap()).unwrap().panes["t1"].clone()
        };
        let mut settings = Settings::of(&Config::default());
        settings.which_agents = RestoreAgents::Typed;
        settings.agents = vec![AgentTool { name: "Tool One".into(), resume_command: Some("tool -c".into()), ..tool("tool") }];
        settings.programs = vec!["cd y && tool".into()];
        let line = "Not started here: Tool One was started as part of a longer command.";
        let behind = |command: &str| {
            read(json!({"command": command, "agent_inside": true, "agent_behind": "Tool One"}))
        };
        assert_eq!(restore.start_for(&behind("cd x && tool"), &settings, "bash"), Again::says(line.into()));
        // The state file has no command that holds several lines, or one seen before the stored secrets were known.
        let held = read(json!({"agent_inside": true, "agent_behind": "Tool One"}));
        assert_eq!(restore.start_for(&held, &settings, "bash"), Again::says(line.into()));
        // A line on the list is typed again whole.
        assert_eq!(restore.start_for(&behind("cd y && tool"), &settings, "bash"), Again::starts("cd y && tool".into()));
        // A state file of 2.7 does not name the agent.
        let older = read(json!({"command": "cd x && tool", "agent_inside": true}));
        assert_eq!(restore.start_for(&older, &settings, "bash"), Again::default());
        for which in [RestoreAgents::Off, RestoreAgents::Boltty] {
            settings.which_agents = which;
            assert_eq!(restore.start_for(&behind("cd x && tool"), &settings, "bash"), Again::default());
        }
        fs::remove_dir_all(restore.socket.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_conversation_id_is_never_an_option_or_shell_text() {
        let longest = "i".repeat(128);
        for good in ["5a-0.b_C", "7", longest.as_str()] {
            assert_eq!(conversation_id(&json!(good)).as_deref(), Some(good));
        }
        let long = "i".repeat(129);
        for bad in ["", "-x", ".x", "a b", "a;b", "$(a)", "a\nb", "a/b", "\u{e9}", long.as_str()] {
            assert_eq!(conversation_id(&json!(bad)), None, "{bad:?}");
        }
        assert_eq!(conversation_id(&json!(7)), None);
    }

    #[test]
    fn a_conversation_goes_to_the_pane_used_last() {
        let pane = |used, name: &str, cwd: &str| Pane {
            used,
            cwd: cwd.into(),
            agent: Some(AgentRun::new(name.into(), true)),
            ..Pane::default()
        };
        let own = |id: &str| Again { conversation: Some(id.into()), ..Again::starts("own".into()) };
        let latest = || Again { latest: true, ..Again::starts("latest".into()) };
        let started = |rows: Vec<(Pane, Again)>| {
            let mut rows = rows;
            one_pane_each(rows.iter_mut().map(|(pane, again)| (&*pane, again)).collect());
            rows.into_iter().map(|(_, again)| again.start.is_some()).collect::<Vec<_>>()
        };
        assert_eq!(started(vec![(pane(1, "A", "/x"), own("c")), (pane(2, "A", "/y"), own("c"))]), [false, true]);
        assert_eq!(started(vec![(pane(2, "A", "/x"), latest()), (pane(1, "A", "/x"), latest())]), [true, false]);
        // Other folders and other agents each have a latest of their own.
        assert_eq!(started(vec![(pane(1, "A", "/x"), latest()), (pane(2, "A", "/y"), latest())]), [true, true]);
        assert_eq!(started(vec![(pane(1, "A", "/x"), latest()), (pane(2, "B", "/x"), latest())]), [true, true]);
        // The latest may be the conversation of the pane used after it.
        assert_eq!(started(vec![(pane(1, "A", "/x"), latest()), (pane(2, "A", "/x"), own("c"))]), [false, true]);
        assert_eq!(started(vec![(pane(2, "A", "/x"), latest()), (pane(1, "A", "/x"), own("c"))]), [true, true]);
    }

    #[test]
    fn an_agent_whose_line_could_not_be_kept_was_running() {
        let state = |pane: Value| {
            let mut pane = pane;
            pane["cwd"] = json!("/");
            pane["rows"] = json!(24);
            pane["cols"] = json!(80);
            let state = json!({"version": 2, "saved_at": 1, "active": 0,
                "groups": [{"layout": {"Leaf": "t1"}, "focus": "t1", "name": null}], "terminals": {"t1": pane}});
            parse_state(&serde_json::to_vec(&state).unwrap()).unwrap().panes["t1"].known_run
        };
        assert!(state(json!({"agent_run": {"name": "A", "from": "typed"}})));
        // A state file of 2.6 names an agent also after it quit.
        assert!(!state(json!({"agent": "A"})));
    }

    #[test]
    fn a_bad_agent_run_falls_back_to_the_older_key() {
        let read = |pane: Value| AgentRun::read(&pane).map(|run| (run.name, run.typed));
        assert_eq!(read(json!({"agent_run": {"name": "A", "from": "typed"}})), Some(("A".into(), true)));
        assert_eq!(read(json!({"agent": "A", "agent_run": {"name": "B", "from": "elsewhere"}})), Some(("A".into(), false)));
        assert_eq!(read(json!({"agent_run": {"name": "a\u{1b}", "from": "typed"}})), None);
        assert_eq!(read(json!({"agent_run": 7})), None);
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
