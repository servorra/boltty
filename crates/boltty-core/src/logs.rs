//! A server's logs (`log`, `log_folder`, `log_file_mib`, `log_keep_days`): one folder per session holding
//! `commands.log`, one record per command, and `raw/<pane>.log`, every byte the pane printed as it reached the
//! terminal. Everything written here was masked before it arrived: the raw stream is what each command's masker passed
//! (engine.rs, `Command::append`), and a record is masked with the strict policy before it is sent. Logs are the user's
//! record and are never deleted by Boltty, except whole session folders older than `log_keep_days` when that is set.
//!
//! The panes only queue copies; one thread per server writes. Raw output is dropped when the queue holds 4 MiB, with a
//! line saying how much; records are never dropped. Below 1 GiB free on the logs' disk, logging pauses and resumes
//! above 2 GiB.

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    ffi::CString,
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

/// What a server logs (`log`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Off,
    /// `commands.log` with each command's line and exit, no output and no `raw/`.
    Commands,
    /// `commands.log` with each command's output, and `raw/`.
    CommandsAndOutput,
}

impl Mode {
    /// The mode a config value names.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "off" => Some(Self::Off),
            "commands" => Some(Self::Commands),
            "commands_and_output" => Some(Self::CommandsAndOutput),
            _ => None,
        }
    }

    /// The config value of this mode.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Commands => "commands",
            Self::CommandsAndOutput => "commands_and_output",
        }
    }

    fn code(self) -> u8 {
        self as u8
    }

    fn from_code(code: u8) -> Self {
        match code {
            1 => Self::Commands,
            2 => Self::CommandsAndOutput,
            _ => Self::Off,
        }
    }
}

/// How a server logs: what, where (the instance's own folder, `<log_folder>/<instance>/`), how large a file may grow
/// before the next one starts, and after how many days a session's folder goes (0 keeps every one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub mode: Mode,
    pub root: Option<PathBuf>,
    pub file_mib: u32,
    pub keep_days: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { mode: Mode::Off, root: None, file_mib: 64, keep_days: 0 }
    }
}

/// The session a pane belongs to, as the engine knows it: all of its panes, and its name when it has one.
pub struct SessionInfo {
    pub panes: Vec<String>,
    pub name: Option<String>,
}

/// Looks a pane's session up in the engine (called on the writer thread, never while the queue is held).
pub(crate) type Resolve = Box<dyn Fn(&str) -> Option<SessionInfo> + Send>;
/// Shows a notice to the person (the server log and Recent activity).
pub(crate) type Notice = Box<dyn Fn(&str) + Send>;

/// How a record ends.
#[derive(Clone, Debug)]
pub enum End {
    /// The command ended with this status (128 + N for signal N), after this long.
    Exit { code: i32, duration_ms: u64 },
    /// The command was still running when it was sealed (the server stopped, or its pane ended).
    Interrupted,
    /// Output with no command around it, written once the pane was quiet for 2 s.
    Quiet { after_ms: u64 },
}

/// One command, masked, as `commands.log` keeps it.
#[derive(Clone, Debug)]
pub struct Record {
    pub pane: String,
    /// When it started (Unix ms).
    pub started_unix_ms: i64,
    pub cwd: Option<String>,
    /// `owner`, `agent NAME` or `run`.
    pub typed_by: String,
    pub command: String,
    pub output: String,
    pub end: End,
}

/// The most raw output the queue holds before it drops some.
const QUEUE_BYTES: usize = 4 * 1024 * 1024;
/// Output without a command is written once its pane has been quiet this long.
const QUIET: Duration = Duration::from_secs(2);
/// The most output without a command one record keeps.
const PLAIN_MOST: usize = 1024 * 1024;
/// Below this much free space logging pauses; above `RESUME_FREE` it goes on.
const PAUSE_FREE: u64 = 1 << 30;
const RESUME_FREE: u64 = 2 << 30;
/// How often free space is looked at while logging, and while paused.
const SPACE_EVERY: Duration = Duration::from_secs(1);
const SPACE_EVERY_PAUSED: Duration = Duration::from_millis(50);
/// How often the writer looks at quiet panes, renamed sessions, free space and the files' paths.
const TICK_EVERY: Duration = Duration::from_millis(50);
/// A batch of raw output smaller than this waits `BATCH_WAIT` for more before the next one is taken.
const BATCH_BYTES: usize = 64 * 1024;
const BATCH_WAIT: Duration = Duration::from_millis(10);
/// How often written lines reach the files.
const FLUSH_EVERY: Duration = Duration::from_millis(200);
/// How often sessions' names are looked at, besides each rename the engine reports.
const NAMES_EVERY: Duration = Duration::from_millis(500);
/// The longest a session's name is in its folder's name.
const NAME_BYTES: usize = 64;

enum Job {
    Raw {
        pane: String,
        bytes: Vec<u8>,
    },
    Dropped {
        pane: String,
        bytes: u64,
    },
    Record(Record),
    /// The pane's terminal has shown shell marks: its output is in records, never in output without a command.
    Marked(String),
    /// The pane runs `boltty-cli run`'s commands: each has its own record.
    Runner(String),
    /// The pane's program ended with this status (128 + N for a signal).
    Ended {
        pane: String,
        code: Option<i32>,
    },
    Closed(String),
    /// A session may have a new name.
    Names,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    raw_bytes: usize,
    settings: Option<Settings>,
    handed: Option<HandedOver>,
    stop: bool,
    flush_asked: u64,
    flush_done: u64,
}

struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    flushed: Condvar,
    mode: AtomicU8,
    paused: AtomicBool,
    /// The panes the writer was told show shell marks, so each is told once.
    marked: Mutex<BTreeSet<String>>,
    /// Each pane's raw log as the writer last opened or moved it.
    raw_paths: Mutex<BTreeMap<String, PathBuf>>,
    /// The folder each pane's session is logged in, once it is there.
    folders: Mutex<BTreeMap<String, PathBuf>>,
}

/// The server's logs. Cloning shares them.
#[derive(Clone)]
pub struct Logs(Arc<LogsInner>);

struct LogsInner {
    shared: Arc<Shared>,
    thread: Mutex<Option<thread::JoinHandle<()>>>,
}

impl Logs {
    /// Starts the writer with `settings`. `handed`, from an earlier build of this server, carries on its folders.
    pub(crate) fn start(settings: Settings, resolve: Resolve, notice: Notice, handed: Option<String>) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
            wake: Condvar::new(),
            flushed: Condvar::new(),
            mode: AtomicU8::new(settings.mode.code()),
            paused: AtomicBool::new(false),
            marked: Mutex::new(BTreeSet::new()),
            raw_paths: Mutex::new(BTreeMap::new()),
            folders: Mutex::new(BTreeMap::new()),
        });
        let handed = handed.and_then(|text| serde_json::from_str::<HandedOver>(&text).ok());
        let writer = Writer::new(settings, resolve, notice, handed);
        let thread_shared = shared.clone();
        let thread = thread::Builder::new().name("logs".into()).spawn(move || writer.run(&thread_shared)).ok();
        Self(Arc::new(LogsInner { shared, thread: Mutex::new(thread) }))
    }

    /// New settings, from a changed config file.
    pub fn configure(&self, settings: Settings) {
        self.0.shared.mode.store(settings.mode.code(), Ordering::Release);
        self.0.shared.queue.lock().unwrap().settings = Some(settings);
        self.0.shared.wake.notify_one();
    }

    /// Whether anything is logged.
    pub fn enabled(&self) -> bool {
        Mode::from_code(self.0.shared.mode.load(Ordering::Acquire)) != Mode::Off
    }

    /// Whether logging is paused for lack of disk space.
    pub fn paused(&self) -> bool {
        self.0.shared.paused.load(Ordering::Acquire)
    }

    /// Output pane `pane` printed, already masked.
    pub(crate) fn raw(&self, pane: &str, bytes: &[u8]) {
        if bytes.is_empty() || !self.enabled() {
            return;
        }
        let mut queue = self.0.shared.queue.lock().unwrap();
        let was_empty = queue.jobs.is_empty();
        if queue.raw_bytes + bytes.len() > QUEUE_BYTES {
            match queue.jobs.back_mut() {
                Some(Job::Dropped { pane: last, bytes: dropped }) if last == pane => *dropped += bytes.len() as u64,
                _ => queue.jobs.push_back(Job::Dropped { pane: pane.to_owned(), bytes: bytes.len() as u64 }),
            }
        } else {
            queue.raw_bytes += bytes.len();
            queue.jobs.push_back(Job::Raw { pane: pane.to_owned(), bytes: bytes.to_vec() });
        }
        drop(queue);
        if was_empty {
            self.0.shared.wake.notify_one();
        }
    }

    /// A command's record, already masked. Records are never dropped.
    pub(crate) fn record(&self, record: Record) {
        if self.enabled() {
            self.push(Job::Record(record));
        }
    }

    /// The pane's terminal shows shell marks (called with each chunk once it does; the writer hears it once).
    pub(crate) fn marked(&self, pane: &str) {
        if self.0.shared.marked.lock().unwrap().insert(pane.to_owned()) {
            self.push(Job::Marked(pane.to_owned()));
        }
    }

    pub(crate) fn runner(&self, pane: &str) {
        self.push(Job::Runner(pane.to_owned()));
    }

    pub(crate) fn ended(&self, pane: &str, code: Option<i32>) {
        if self.enabled() {
            self.push(Job::Ended { pane: pane.to_owned(), code });
        }
    }

    pub(crate) fn closed(&self, pane: &str) {
        self.0.shared.marked.lock().unwrap().remove(pane);
        self.push(Job::Closed(pane.to_owned()));
    }

    /// A session may have been renamed: its folder follows.
    pub(crate) fn names_changed(&self) {
        if self.enabled() {
            self.push(Job::Names);
        }
    }

    fn push(&self, job: Job) {
        self.0.shared.queue.lock().unwrap().jobs.push_back(job);
        self.0.shared.wake.notify_one();
    }

    /// The file that holds all of pane `pane`'s output, once something was written there.
    pub fn raw_path(&self, pane: &str) -> Option<PathBuf> {
        self.flush();
        self.0.shared.raw_paths.lock().unwrap().get(pane).cloned()
    }

    /// The folder pane `pane`'s session is logged in, as the last [`Self::flush`] left it; None before anything is
    /// written there.
    pub(crate) fn folder(&self, pane: &str) -> Option<PathBuf> {
        self.0.shared.folders.lock().unwrap().get(pane).cloned()
    }

    /// Writes everything queued so far to the files, waiting at most 5 s.
    pub fn flush(&self) {
        let shared = &self.0.shared;
        let mut queue = shared.queue.lock().unwrap();
        queue.flush_asked += 1;
        let asked = queue.flush_asked;
        shared.wake.notify_one();
        let deadline = Instant::now() + Duration::from_secs(5);
        while queue.flush_done < asked {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            queue = shared.flushed.wait_timeout(queue, left).unwrap().0;
        }
    }

    /// What a new build of this server needs to go on writing in the same folders (after `flush`).
    pub fn handover_state(&self) -> String {
        let shared = &self.0.shared;
        let mut queue = shared.queue.lock().unwrap();
        queue.handed = None;
        queue.flush_asked += 1;
        let asked = queue.flush_asked;
        shared.wake.notify_one();
        let deadline = Instant::now() + Duration::from_secs(5);
        while queue.flush_done < asked || queue.handed.is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            queue = shared.flushed.wait_timeout(queue, left).unwrap().0;
        }
        queue.handed.take().and_then(|state| serde_json::to_string(&state).ok()).unwrap_or_default()
    }

    /// Writes everything queued and ends the writer (the server stops).
    pub fn finish(&self) {
        self.flush();
        self.0.shared.queue.lock().unwrap().stop = true;
        self.0.shared.wake.notify_one();
        if let Some(thread) = self.0.thread.lock().unwrap().take() {
            let _ = thread.join();
        }
    }
}

/// The folders a server writes in, as it hands them to its next build.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct HandedOver {
    folders: Vec<HandedFolder>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct HandedFolder {
    path: PathBuf,
    stamp: String,
    name: String,
    panes: Vec<String>,
    marked: Vec<String>,
    runners: Vec<String>,
}

/// An open log file and how large it is.
struct LogFile {
    out: BufWriter<File>,
    path: PathBuf,
    size: u64,
}

/// A session's folder.
struct Folder {
    path: PathBuf,
    /// Its creation time, `YYYY-MM-DD-HHMM`, which stays through renames.
    stamp: String,
    /// The session's name as it stands in the folder's name.
    name: String,
    panes: BTreeSet<String>,
    /// Made (or found) on disk since logging last started or resumed.
    made: bool,
    /// Something on its path was not a folder of its own: nothing is written there.
    refused: bool,
    commands: Option<LogFile>,
}

#[derive(Default)]
struct PaneLog {
    folder: usize,
    raw: Option<LogFile>,
    /// The terminal has shown shell marks, or the pane runs `boltty-cli run`: no output without a command.
    marked: bool,
    runner: bool,
    /// Output with no command around it, as text, since it started.
    plain: String,
    plain_cut: bool,
    plain_started: Option<(i64, Instant)>,
    last_output: Option<Instant>,
    strip: Strip,
}

struct Writer {
    settings: Settings,
    resolve: Resolve,
    notice: Notice,
    folders: Vec<Folder>,
    panes: BTreeMap<String, PaneLog>,
    paused: bool,
    /// The root was found not to be a folder of its own: nothing is logged until the settings change.
    root_refused: bool,
    swept: bool,
    space_at: Option<Instant>,
    flushed_at: Instant,
    names_at: Instant,
    ticked_at: Instant,
}

impl Writer {
    fn new(settings: Settings, resolve: Resolve, notice: Notice, handed: Option<HandedOver>) -> Self {
        let mut writer = Self {
            settings,
            resolve,
            notice,
            folders: Vec::new(),
            panes: BTreeMap::new(),
            paused: false,
            root_refused: false,
            swept: false,
            space_at: None,
            flushed_at: Instant::now(),
            names_at: Instant::now(),
            ticked_at: Instant::now(),
        };
        for folder in handed.map(|h| h.folders).unwrap_or_default() {
            let index = writer.folders.len();
            for pane in &folder.panes {
                let log = writer.panes.entry(pane.clone()).or_default();
                log.folder = index;
                log.marked = folder.marked.contains(pane);
                log.runner = folder.runners.contains(pane);
            }
            writer.folders.push(Folder {
                path: folder.path,
                stamp: folder.stamp,
                name: folder.name,
                panes: folder.panes.into_iter().collect(),
                made: false,
                refused: false,
                commands: None,
            });
        }
        writer
    }

    fn run(mut self, shared: &Shared) {
        self.start(shared);
        loop {
            let (jobs, settings, stop, asked, raw_bytes) = {
                let mut queue = shared.queue.lock().unwrap();
                if queue.jobs.is_empty()
                    && !queue.stop
                    && queue.settings.is_none()
                    && queue.flush_asked == queue.flush_done
                {
                    queue = shared.wake.wait_timeout(queue, Duration::from_millis(100)).unwrap().0;
                }
                let raw_bytes = std::mem::take(&mut queue.raw_bytes);
                (std::mem::take(&mut queue.jobs), queue.settings.take(), queue.stop, queue.flush_asked, raw_bytes)
            };
            if let Some(settings) = settings {
                self.configure(settings, shared);
            }
            let batch = jobs.len();
            for job in jobs {
                self.job(job, shared);
            }
            if self.ticked_at.elapsed() >= TICK_EVERY || asked > shared.queue.lock().unwrap().flush_done {
                self.ticked_at = Instant::now();
                self.tick(shared);
            }
            let mut queue = shared.queue.lock().unwrap();
            if queue.flush_done < asked {
                drop(queue);
                self.flush_all();
                queue = shared.queue.lock().unwrap();
                queue.handed = Some(self.handover());
                queue.flush_done = asked;
                shared.flushed.notify_all();
            }
            if stop && queue.jobs.is_empty() {
                drop(queue);
                self.flush_all();
                return;
            }
            // A pane that prints without pause would wake the writer for every chunk: a small batch waits a little
            // for more, so the writer takes output in large pieces.
            let idle = queue.flush_asked == queue.flush_done && !queue.stop;
            drop(queue);
            if idle && batch > 0 && raw_bytes < BATCH_BYTES {
                thread::sleep(BATCH_WAIT);
            }
        }
    }

    /// The first look at the root: free space, and the old folders `log_keep_days` removes.
    fn start(&mut self, shared: &Shared) {
        if self.settings.mode == Mode::Off {
            return;
        }
        self.check_space(shared, true);
        self.sweep();
    }

    fn configure(&mut self, settings: Settings, shared: &Shared) {
        if settings.root != self.settings.root {
            self.close_all();
            self.folders.clear();
            self.panes.clear();
            self.root_refused = false;
            self.swept = false;
        }
        let was_off = self.settings.mode == Mode::Off;
        self.settings = settings;
        if was_off && self.settings.mode != Mode::Off {
            self.start(shared);
        }
    }

    /// Removes the session folders older than `log_keep_days` (once, as logging starts). Only folders whose name is a
    /// session folder's (`YYYY-MM-DD-HHMM-...`) are looked at, and a link is never followed.
    fn sweep(&mut self) {
        if self.swept {
            return;
        }
        self.swept = true;
        let days = self.settings.keep_days;
        let Some(root) = self.settings.root.clone() else { return };
        if days == 0 && !crate::faults::log_deletes_old() {
            return;
        }
        let Ok(entries) = fs::read_dir(&root) else { return };
        let oldest = SystemTime::now() - Duration::from_secs(u64::from(days) * 86_400);
        for entry in entries.flatten() {
            let name = entry.file_name();
            if !is_session_folder_name(&name.to_string_lossy()) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
            if !meta.is_dir() {
                continue;
            }
            if meta.modified().is_ok_and(|time| time < oldest) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }

    fn job(&mut self, job: Job, shared: &Shared) {
        if self.settings.mode == Mode::Off {
            return;
        }
        match job {
            Job::Raw { pane, bytes } => {
                self.plain(&pane, &bytes);
                if self.writing(shared) && self.settings.mode == Mode::CommandsAndOutput {
                    self.write_raw(&pane, &bytes);
                }
            }
            Job::Dropped { pane, bytes } => {
                if self.writing(shared) && self.settings.mode == Mode::CommandsAndOutput {
                    let line = format!("\r\n[boltty: {bytes} bytes not logged: the log could not keep up]\r\n");
                    self.write_raw(&pane, line.as_bytes());
                }
            }
            Job::Record(record) => {
                let pane = record.pane.clone();
                let log = self.pane(&pane);
                log.marked = true;
                log.plain.clear();
                log.plain_started = None;
                // A record is never dropped for a pause that has just ended: the space is looked at again first.
                if self.paused {
                    self.check_space(shared, true);
                }
                if self.writing(shared) {
                    self.write_record(&record);
                }
            }
            Job::Marked(pane) => {
                let log = self.pane(&pane);
                log.marked = true;
                log.plain.clear();
                log.plain_started = None;
            }
            Job::Runner(pane) => {
                let log = self.pane(&pane);
                log.runner = true;
                log.plain.clear();
                log.plain_started = None;
            }
            Job::Ended { pane, code } => {
                if let Some(record) = self.take_plain(&pane, code.map(Some), shared) {
                    self.write_record(&record);
                }
            }
            Job::Closed(pane) => {
                if let Some(record) = self.take_plain(&pane, Some(None), shared) {
                    self.write_record(&record);
                }
                if let Some(mut log) = self.panes.remove(&pane)
                    && let Some(mut raw) = log.raw.take()
                {
                    let _ = raw.out.flush();
                }
            }
            Job::Names => self.rename_folders(),
        }
    }

    /// Work that comes with time: output without a command that has gone quiet, renamed sessions, free space, and
    /// writing the buffered lines out.
    fn tick(&mut self, shared: &Shared) {
        if self.settings.mode == Mode::Off {
            return;
        }
        let quiet: Vec<String> = self
            .panes
            .iter()
            .filter(|(_, log)| !log.plain.is_empty() && log.last_output.is_some_and(|at| at.elapsed() >= QUIET))
            .map(|(pane, _)| pane.clone())
            .collect();
        for pane in quiet {
            if let Some(record) = self.take_plain(&pane, None, shared) {
                self.write_record(&record);
            }
        }
        if self.names_at.elapsed() >= NAMES_EVERY {
            self.names_at = Instant::now();
            self.rename_folders();
        }
        self.check_space(shared, false);
        if self.flushed_at.elapsed() >= FLUSH_EVERY {
            self.flush_all();
        }
        let paths: BTreeMap<String, PathBuf> = self
            .panes
            .iter()
            .filter_map(|(pane, log)| log.raw.as_ref().map(|raw| (pane.clone(), raw.path.clone())))
            .collect();
        let mut known = shared.raw_paths.lock().unwrap();
        for (pane, path) in paths {
            known.insert(pane, path);
        }
        drop(known);
        // A folder an earlier build of this server made is on disk before this one writes in it.
        let there = self.folders.iter().filter(|folder| !folder.refused && (folder.made || folder.path.is_dir()));
        let folders = there.flat_map(|folder| folder.panes.iter().map(|pane| (pane.clone(), folder.path.clone())));
        *shared.folders.lock().unwrap() = folders.collect();
    }

    /// Whether files may be written now: logging is on, the root is a folder of its own and there is room.
    fn writing(&mut self, shared: &Shared) -> bool {
        if self.settings.root.is_none() || self.root_refused {
            return false;
        }
        if self.paused {
            self.check_space(shared, false);
        }
        !self.paused
    }

    /// Pauses logging below 1 GiB free and resumes above 2 GiB, saying so each time. Nothing is removed.
    fn check_space(&mut self, shared: &Shared, now: bool) {
        let every = if self.paused { SPACE_EVERY_PAUSED } else { SPACE_EVERY };
        if !now && self.space_at.is_some_and(|at| at.elapsed() < every) {
            return;
        }
        self.space_at = Some(Instant::now());
        let Some(root) = self.settings.root.clone() else { return };
        let Some(free) = free_space(&root) else { return };
        if !self.paused && free < PAUSE_FREE && !crate::faults::log_fills_disk() {
            self.paused = true;
            shared.paused.store(true, Ordering::Release);
            self.close_all();
            (self.notice)(&format!(
                "logging paused: less than 1 GiB free for {}; the server and its shells go on",
                root.display()
            ));
        } else if self.paused && free > RESUME_FREE {
            self.paused = false;
            shared.paused.store(false, Ordering::Release);
            // The disk may be another one now (a remount): every folder is made again before it is written in.
            self.close_all();
            for folder in &mut self.folders {
                folder.made = false;
            }
            (self.notice)(&format!("logging resumed: more than 2 GiB free for {}", root.display()));
        }
    }

    /// The pane's log, giving it its session's folder the first time.
    fn pane(&mut self, pane: &str) -> &mut PaneLog {
        if !self.panes.contains_key(pane) {
            let folder = self.folder_for(pane);
            self.panes.insert(pane.to_owned(), PaneLog { folder, ..PaneLog::default() });
        }
        self.panes.get_mut(pane).unwrap()
    }

    /// The folder of the session that holds `pane`: one another pane of that session already has, else a new one.
    fn folder_for(&mut self, pane: &str) -> usize {
        let info = (self.resolve)(pane);
        let others: Vec<String> = info.as_ref().map(|i| i.panes.clone()).unwrap_or_default();
        if let Some(index) = self.folders.iter().position(|f| others.iter().any(|p| f.panes.contains(p))) {
            self.folders[index].panes.insert(pane.to_owned());
            return index;
        }
        let stamp = local_stamp(now_unix_ms(), false);
        let name = info.and_then(|i| i.name).map_or_else(|| folder_name(pane), |name| folder_name(&name));
        let path = self.free_path(&stamp, &name);
        self.folders.push(Folder {
            path,
            stamp,
            name,
            panes: BTreeSet::from([pane.to_owned()]),
            made: false,
            refused: false,
            commands: None,
        });
        self.folders.len() - 1
    }

    /// `<root>/<stamp>-<name>`, or with `-2`, `-3` and so on when that is taken.
    fn free_path(&self, stamp: &str, name: &str) -> PathBuf {
        let root = self.settings.root.clone().unwrap_or_default();
        let mut path = root.join(format!("{stamp}-{name}"));
        let mut n = 2;
        while fs::symlink_metadata(&path).is_ok() || self.folders.iter().any(|f| f.path == path) {
            path = root.join(format!("{stamp}-{name}-{n}"));
            n += 1;
        }
        path
    }

    /// Renames the folders of sessions whose name changed, and goes on writing there.
    fn rename_folders(&mut self) {
        if crate::faults::log_folder_not_renamed() {
            return;
        }
        for index in 0..self.folders.len() {
            let Some(pane) = self.folders[index].panes.iter().next().cloned() else { continue };
            let Some(name) = (self.resolve)(&pane).and_then(|i| i.name) else { continue };
            let name = folder_name(&name);
            if name == self.folders[index].name {
                continue;
            }
            let stamp = self.folders[index].stamp.clone();
            let path = self.free_path(&stamp, &name);
            let old = self.folders[index].path.clone();
            // A folder not made yet only changes its name; one on disk is renamed, with its files open as they are.
            if self.folders[index].made && fs::rename(&old, &path).is_err() {
                continue;
            }
            let folder = &mut self.folders[index];
            folder.name = name;
            folder.path = path.clone();
            if let Some(commands) = &mut folder.commands {
                commands.path = path.join("commands.log");
            }
            for log in self.panes.values_mut().filter(|log| log.folder == index) {
                if let Some(raw) = &mut log.raw
                    && let Some(file) = raw.path.file_name()
                {
                    raw.path = path.join("raw").join(file);
                }
            }
        }
    }

    /// Makes the folder (0700) if it is not there yet, refusing a path that is not a folder of its own.
    fn make_folder(&mut self, index: usize) -> bool {
        if self.root_refused {
            return false;
        }
        let Some(root) = self.settings.root.clone() else { return false };
        if !self.folders[index].made {
            if !own_folder(&root, true) {
                self.root_refused = true;
                (self.notice)(&format!(
                    "logging is off: {} is not a folder of its own (a link or a file)",
                    root.display()
                ));
                return false;
            }
            let path = self.folders[index].path.clone();
            let ok = own_folder(&path, false) && own_folder(&path.join("raw"), false);
            self.folders[index].made = true;
            self.folders[index].refused = !ok;
        }
        !self.folders[index].refused
    }

    fn write_raw(&mut self, pane: &str, bytes: &[u8]) {
        let index = self.pane(pane).folder;
        if !self.make_folder(index) {
            return;
        }
        let path = self.folders[index].path.join("raw").join(format!("{}.log", file_part(pane)));
        let cap = self.cap();
        let log = self.panes.get_mut(pane).unwrap();
        if log.raw.is_none() {
            log.raw = open_log(&path);
        }
        if let Some(file) = &mut log.raw {
            write_capped(file, bytes, cap);
        }
    }

    fn write_record(&mut self, record: &Record) {
        let index = self.pane(&record.pane).folder;
        if !self.make_folder(index) {
            return;
        }
        let mut text = format!(
            "== {} {} ({}, typed by {})\n$ {}\n",
            local_stamp(record.started_unix_ms, true),
            record.cwd.as_deref().unwrap_or("-"),
            record.pane,
            record.typed_by,
            record.command,
        );
        if self.settings.mode == Mode::CommandsAndOutput && !record.output.is_empty() {
            text.push_str(&record.output);
            if !record.output.ends_with('\n') {
                text.push('\n');
            }
        }
        text.push_str(&match record.end {
            // The planted `run-records-wrong-exit` writes a run's exit status one higher than it was.
            End::Exit { code, duration_ms } if record.typed_by == "run" && crate::faults::run_records_wrong_exit() => {
                format!("== exit {} in {} s\n", code.saturating_add(1), seconds(duration_ms))
            }
            End::Exit { code, duration_ms } => format!("== exit {code} in {} s\n", seconds(duration_ms)),
            End::Interrupted => "== interrupted\n".to_owned(),
            End::Quiet { after_ms } => format!("== quiet for 2 s after {} s\n", seconds(after_ms)),
        });
        let cap = self.cap();
        let path = self.folders[index].path.join("commands.log");
        let folder = &mut self.folders[index];
        if folder.commands.is_none() {
            folder.commands = open_log(&path);
        }
        if let Some(file) = &mut folder.commands {
            write_capped(file, text.as_bytes(), cap);
        }
    }

    /// Keeps the text of output a pane printed with no command around it (no shell marks, not a runner).
    fn plain(&mut self, pane: &str, bytes: &[u8]) {
        let log = self.pane(pane);
        if log.marked || log.runner {
            return;
        }
        log.last_output = Some(Instant::now());
        // A record that is full takes nothing more until it is written (the rest is in raw/), so a pane that prints
        // without end costs no more than its first 1 MiB here.
        if log.plain_cut {
            return;
        }
        let before = log.plain.len();
        let room = PLAIN_MOST.saturating_sub(before);
        let text = log.strip.text(bytes);
        if text.len() > room {
            log.plain_cut = true;
        }
        let mut cut = room.min(text.len());
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        log.plain.push_str(&text[..cut]);
        if log.plain_started.is_none() && !log.plain.trim().is_empty() {
            log.plain_started = Some((now_unix_ms(), Instant::now()));
        }
    }

    /// The record of a pane's output without a command, once there is some: at quiet (`end` None), at its program's
    /// end (`Some(code)`), or as the pane closes (`Some(None)`).
    fn take_plain(&mut self, pane: &str, end: Option<Option<i32>>, shared: &Shared) -> Option<Record> {
        let writing = self.writing(shared);
        let log = self.panes.get_mut(pane)?;
        if log.marked || log.runner || log.plain.trim().is_empty() {
            log.plain.clear();
            log.plain_started = None;
            return None;
        }
        let (started, at) = log.plain_started.take()?;
        let mut output = std::mem::take(&mut log.plain);
        if std::mem::take(&mut log.plain_cut) {
            output.push_str("\n[cut at 1 MiB]\n");
        }
        let elapsed = at.elapsed().as_millis() as u64;
        let end = match end {
            None => End::Quiet { after_ms: elapsed.saturating_sub(QUIET.as_millis() as u64) },
            Some(Some(code)) => End::Exit { code, duration_ms: elapsed },
            Some(None) => End::Interrupted,
        };
        writing.then(|| Record {
            pane: pane.to_owned(),
            started_unix_ms: started,
            cwd: None,
            typed_by: "owner".into(),
            command: "(output without a command)".into(),
            output,
            end,
        })
    }

    fn cap(&self) -> u64 {
        u64::from(self.settings.file_mib.max(1)) * 1024 * 1024
    }

    fn flush_all(&mut self) {
        self.flushed_at = Instant::now();
        for folder in &mut self.folders {
            if let Some(file) = &mut folder.commands {
                let _ = file.out.flush();
            }
        }
        for log in self.panes.values_mut() {
            if let Some(file) = &mut log.raw {
                let _ = file.out.flush();
            }
        }
    }

    fn close_all(&mut self) {
        self.flush_all();
        for folder in &mut self.folders {
            folder.commands = None;
        }
        for log in self.panes.values_mut() {
            log.raw = None;
        }
    }

    fn handover(&self) -> HandedOver {
        HandedOver {
            folders: self
                .folders
                .iter()
                .enumerate()
                .map(|(index, folder)| {
                    let panes: Vec<String> = folder.panes.iter().cloned().collect();
                    let of = |pick: fn(&PaneLog) -> bool| {
                        self.panes
                            .iter()
                            .filter(|(_, log)| log.folder == index && pick(log))
                            .map(|(pane, _)| pane.clone())
                            .collect()
                    };
                    HandedFolder {
                        path: folder.path.clone(),
                        stamp: folder.stamp.clone(),
                        name: folder.name.clone(),
                        panes,
                        marked: of(|log| log.marked),
                        runners: of(|log| log.runner),
                    }
                })
                .collect(),
        }
    }
}

/// Opens (or makes, 0600) a log file for appending, never through a link.
fn open_log(path: &Path) -> Option<LogFile> {
    let mut options = OpenOptions::new();
    options.create(true).append(true).mode(0o600);
    if !crate::faults::log_follows_link() {
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    let file = options.open(path).ok()?;
    let size = file.metadata().ok()?.len();
    Some(LogFile { out: BufWriter::with_capacity(64 * 1024, file), path: path.to_owned(), size })
}

/// Writes `bytes`, first moving the file to the next free `.N` when they would take it past `cap`. Nothing is deleted.
fn write_capped(file: &mut LogFile, bytes: &[u8], cap: u64) {
    if file.size > 0 && file.size + bytes.len() as u64 > cap {
        let _ = file.out.flush();
        let mut n = 1;
        let mut moved = PathBuf::from(format!("{}.{n}", file.path.display()));
        while fs::symlink_metadata(&moved).is_ok() {
            n += 1;
            moved = PathBuf::from(format!("{}.{n}", file.path.display()));
        }
        // The planted fault `log-deletes-old` keeps only the newest moved file.
        if crate::faults::log_deletes_old() && n > 1 {
            let _ = fs::remove_file(format!("{}.{}", file.path.display(), n - 1));
            moved = PathBuf::from(format!("{}.{}", file.path.display(), n - 1));
        }
        if fs::rename(&file.path, &moved).is_ok()
            && let Some(fresh) = open_log(&file.path)
        {
            *file = fresh;
        }
    }
    if crate::faults::log_sync_per_byte() {
        let _ = file.out.flush();
        let inner = file.out.get_mut();
        for byte in bytes {
            let _ = inner.write_all(std::slice::from_ref(byte));
        }
    } else {
        let _ = file.out.write_all(bytes);
    }
    file.size += bytes.len() as u64;
}

/// Whether `path` is a folder of its own (not a link, not a file), making it 0700 when it is missing. With `parents`,
/// the folders above it are made too (the user's `log_folder` may not exist yet).
fn own_folder(path: &Path, parents: bool) -> bool {
    if crate::faults::log_follows_link() {
        return fs::DirBuilder::new().recursive(true).mode(0o700).create(path).is_ok();
    }
    match fs::symlink_metadata(path) {
        Ok(meta) => meta.is_dir() && !meta.file_type().is_symlink(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if parents
                && let Some(parent) = path.parent()
                && fs::DirBuilder::new().recursive(true).mode(0o700).create(parent).is_err()
            {
                return false;
            }
            fs::DirBuilder::new().mode(0o700).create(path).is_ok()
                && fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir() && !meta.file_type().is_symlink())
        }
        Err(_) => false,
    }
}

/// Free bytes for an unprivileged user on the disk that holds `path` (or its nearest existing folder above).
fn free_space(path: &Path) -> Option<u64> {
    let mut at = path;
    while fs::symlink_metadata(at).is_err() {
        at = at.parent()?;
    }
    let c_path = CString::new(at.as_os_str().as_bytes()).ok()?;
    // SAFETY: `stat` is plain old data that statvfs fills in; the path is a NUL-terminated string.
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statvfs(c_path.as_ptr(), &raw mut stat) } == 0)
        .then(|| stat.f_bavail.saturating_mul(stat.f_frsize))
}

/// A session's name as it stands in its folder's name: letters, digits, `.`, `_` and `-`, anything else as `_`, at
/// most 64 bytes, never starting with a dot.
fn folder_name(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
        .take(NAME_BYTES)
        .collect();
    if out.starts_with('.') {
        out.replace_range(..1, "_");
    }
    if out.is_empty() { "session".into() } else { out }
}

/// A pane id as it stands in a file's name.
fn file_part(pane: &str) -> String {
    folder_name(pane)
}

/// Whether a folder's name is a session folder's: `YYYY-MM-DD-HHMM-` and more.
fn is_session_folder_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() > 16
        && bytes[..16].iter().enumerate().all(|(i, b)| match i {
            4 | 7 | 10 | 15 => *b == b'-',
            _ => b.is_ascii_digit(),
        })
}

fn now_unix_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// `unix_ms` in local time: `YYYY-MM-DD HH:MM:SS` for a record, `YYYY-MM-DD-HHMM` for a folder.
fn local_stamp(unix_ms: i64, record: bool) -> String {
    let seconds: libc::time_t = (unix_ms / 1000) as libc::time_t;
    // SAFETY: `tm` is plain old data that localtime_r fills in from a valid time.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&raw const seconds, &raw mut tm) }.is_null() {
        return if record { "0000-00-00 00:00:00".into() } else { "0000-00-00-0000".into() };
    }
    let (year, month, day) = (tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday);
    if record {
        format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
    } else {
        format!("{year:04}-{month:02}-{day:02}-{:02}{:02}", tm.tm_hour, tm.tm_min)
    }
}

/// Milliseconds as seconds with one decimal.
fn seconds(ms: u64) -> String {
    format!("{}.{}", ms / 1000, (ms % 1000) / 100)
}

/// Turns terminal output into the text it shows, roughly: escape sequences go, carriage returns go, the rest stays.
#[derive(Default, Clone, Copy)]
enum Strip {
    #[default]
    Text,
    Escape,
    Csi,
    String,
    StringEscape,
}

impl Strip {
    fn text(&mut self, bytes: &[u8]) -> String {
        let mut out = Vec::with_capacity(bytes.len());
        for &byte in bytes {
            *self = match (*self, byte) {
                (Self::Text, 0x1b) => Self::Escape,
                (Self::Text, b'\n' | b'\t') => {
                    out.push(byte);
                    Self::Text
                }
                (Self::Text, byte) if byte >= 0x20 && byte != 0x7f => {
                    out.push(byte);
                    Self::Text
                }
                (Self::Text, _) => Self::Text,
                (Self::Escape, b'[') => Self::Csi,
                (Self::Escape, b']' | b'P' | b'X' | b'^' | b'_') => Self::String,
                (Self::Escape, _) => Self::Text,
                (Self::Csi, 0x40..=0x7e) => Self::Text,
                (Self::Csi, _) => Self::Csi,
                (Self::String, 0x07) => Self::Text,
                (Self::String, 0x1b) => Self::StringEscape,
                (Self::String, _) => Self::String,
                (Self::StringEscape, b'\\') => Self::Text,
                (Self::StringEscape, _) => Self::String,
            };
        }
        String::from_utf8_lossy(&out).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_keep_only_safe_characters() {
        assert_eq!(folder_name("work"), "work");
        assert_eq!(folder_name("../x y"), "_._x_y");
        assert_eq!(folder_name(""), "session");
        assert_eq!(folder_name(&"a".repeat(80)).len(), 64);
    }

    #[test]
    fn session_folder_names_are_recognised() {
        assert!(is_session_folder_name("2020-01-01-0000-ancient"));
        assert!(!is_session_folder_name("2020-01-01-0000"));
        assert!(!is_session_folder_name("notes"));
        assert!(!is_session_folder_name("2020-01-01-00x0-a"));
    }

    #[test]
    fn strip_keeps_text_and_drops_sequences() {
        let mut strip = Strip::default();
        assert_eq!(strip.text(b"\x1b[1mone\x1b[0m\r\n\x1b]0;title\x07two\n"), "one\ntwo\n");
        // A sequence split across chunks.
        assert_eq!(strip.text(b"a\x1b["), "a");
        assert_eq!(strip.text(b"31mb"), "b");
    }

    #[test]
    fn a_full_file_moves_to_the_next_free_number() {
        let dir = std::env::temp_dir().join(format!("boltty-logs-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t1.log");
        let mut file = open_log(&path).unwrap();
        for _ in 0..5 {
            write_capped(&mut file, &[b'x'; 600], 1000);
        }
        file.out.flush().unwrap();
        let mut names: Vec<String> =
            fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["t1.log", "t1.log.1", "t1.log.2", "t1.log.3", "t1.log.4"]);
        let _ = fs::remove_dir_all(&dir);
    }
}
