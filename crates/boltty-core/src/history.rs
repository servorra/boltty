//! Saved command history: one SQLite file the person can open, search, export and edit.
//!
//! The server owns the only writer, a thread fed by a channel, so the PTY and render
//! paths never wait on SQLite. Everything sent here is already masked; raw terminal
//! text never reaches this module. The command line reads the file directly.
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, params};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// `PRAGMA user_version` written by this build. A larger value means a newer Boltty.
pub const SCHEMA_VERSION: i64 = 3;
/// A run of this many '*' in a command saved before the `masked` column existed (schema 1) marks it as masked: the
/// masker replaces every byte of a secret with '*'. Used only when migrating such a file and when reading one that
/// has not been migrated yet; newer rows carry the flag the server set when the masker changed the text.
const OLD_MASK_RUN: &str = "********";
const DAY_MS: i64 = 86_400_000;
const RETENTION_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// JSON keys of one row, in order (also the CSV header).
pub const ROW_KEYS: [&str; 12] = ["id", "session_id", "started_at", "cwd", "actor", "command", "exit_code",
    "duration_ms", "complete", "output", "output_truncated", "instance"];

const SCHEMA: &str = "
CREATE TABLE sessions (
  id INTEGER PRIMARY KEY,
  started_at INTEGER NOT NULL,
  ended_at INTEGER,
  host TEXT NOT NULL,
  version TEXT NOT NULL
);
CREATE TABLE commands (
  id INTEGER PRIMARY KEY,
  session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  tab_id TEXT NOT NULL,
  started_at INTEGER NOT NULL,
  cwd TEXT,
  actor TEXT NOT NULL,
  command TEXT,
  -- 1 when the masker changed the command: it held a secret, so lists of commands leave it out.
  masked INTEGER NOT NULL DEFAULT 0,
  exit_code INTEGER,
  duration_ms INTEGER,
  complete INTEGER NOT NULL,
  output TEXT NOT NULL,
  output_truncated INTEGER NOT NULL,
  -- The session server instance that ran it; one file holds every instance's commands.
  instance TEXT NOT NULL DEFAULT 'main'
);
CREATE TABLE agent_events (
  id INTEGER PRIMARY KEY,
  session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  at INTEGER NOT NULL,
  agent TEXT NOT NULL,
  tab_id TEXT,
  action TEXT NOT NULL,
  detail TEXT NOT NULL,
  result TEXT,                      -- ok or the error code
  -- The command these actions led to; deleting the command deletes them (their text
  -- can hold the command itself).
  command_id INTEGER REFERENCES commands(id) ON DELETE CASCADE
);
CREATE INDEX commands_started ON commands(started_at);
CREATE INDEX commands_session ON commands(session_id);
CREATE INDEX agent_events_at ON agent_events(at);
CREATE INDEX agent_events_command ON agent_events(command_id);
CREATE INDEX agent_events_open ON agent_events(session_id, tab_id) WHERE command_id IS NULL;
CREATE VIRTUAL TABLE commands_fts USING fts5(command, output, content='commands', content_rowid='id');
CREATE TRIGGER commands_fts_insert AFTER INSERT ON commands BEGIN
  INSERT INTO commands_fts(rowid, command, output) VALUES (new.id, new.command, new.output);
END;
CREATE TRIGGER commands_fts_delete AFTER DELETE ON commands BEGIN
  INSERT INTO commands_fts(commands_fts, rowid, command, output) VALUES ('delete', old.id, old.command, old.output);
END;
CREATE TRIGGER commands_fts_update AFTER UPDATE OF command, output ON commands BEGIN
  INSERT INTO commands_fts(commands_fts, rowid, command, output) VALUES ('delete', old.id, old.command, old.output);
  INSERT INTO commands_fts(rowid, command, output) VALUES (new.id, new.command, new.output);
END;
";

/// The three config keys, as the server last read them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    /// 0 keeps everything.
    pub days: u32,
    pub output_kib: u32,
}
impl Default for Settings {
    fn default() -> Self { Self { enabled: true, days: 90, output_kib: 256 } }
}

/// One sealed command block, masked and capped before it is sent.
pub struct Record {
    pub tab_id: String,
    pub started_at: i64,
    pub cwd: Option<String>,
    pub actor: String,
    pub command: Option<String>,
    /// The masker changed `command`: it held a secret.
    pub masked: bool,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub complete: bool,
    pub output: String,
    pub output_truncated: bool,
}

/// One audited agent request, its arguments already masked.
pub struct AgentEvent {
    pub at: i64,
    pub agent: String,
    pub tab_id: Option<String>,
    pub action: String,
    pub detail: String,
    pub result: String,
}

enum Message {
    Command(Record),
    Event(AgentEvent),
    Settings(Settings),
    Finish,
}

struct Shared {
    sender: Mutex<Option<Sender<Message>>>,
    writer: Mutex<Option<JoinHandle<()>>>,
    enabled: AtomicBool,
    cap: AtomicUsize,
    /// The commands finished while this server runs, masked, whether or not history is saved: the history panel
    /// lists a window's own commands from here, also with history off. Newest last, at most SESSION_RUNS.
    session: Mutex<std::collections::VecDeque<SessionRun>>,
}

/// How many finished commands the server keeps in memory for the history panel.
const SESSION_RUNS: usize = 10_000;

/// One command finished in a tab of this server, masked, with the tab it ran in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRun {
    pub tab_id: String,
    pub run: SavedRun,
}

/// The server's handle to the writer thread. Cheap to clone; sends never block.
#[derive(Clone)]
pub struct History(Arc<Shared>);

impl History {
    /// Start the writer. `path` None (no data directory) records nothing.
    /// `notice` receives at most one line per problem the person should know about.
    pub fn start(path: Option<PathBuf>, settings: Settings, notice: Box<dyn Fn(String) + Send>) -> Self {
        let (sender, receiver) = mpsc::channel();
        let shared = Arc::new(Shared {
            sender: Mutex::new(Some(sender)),
            writer: Mutex::new(None),
            enabled: AtomicBool::new(settings.enabled && path.is_some()),
            cap: AtomicUsize::new(settings.output_kib as usize * 1024),
            session: Mutex::new(std::collections::VecDeque::new()),
        });
        let handle = thread::Builder::new().name("boltty-history".into())
            .spawn(move || Writer::new(path, settings, notice).run(receiver))
            .ok();
        *shared.writer.lock().unwrap() = handle;
        Self(shared)
    }
    /// False when history is off; callers then skip masking work entirely.
    pub fn enabled(&self) -> bool { self.0.enabled.load(Ordering::Acquire) }
    /// Stored output bytes per command.
    pub fn output_cap(&self) -> usize { self.0.cap.load(Ordering::Acquire) }
    pub fn configure(&self, settings: Settings) {
        self.0.cap.store(settings.output_kib as usize * 1024, Ordering::Release);
        self.0.enabled.store(settings.enabled, Ordering::Release);
        self.send(Message::Settings(settings));
    }
    pub fn command(&self, record: Record) {
        if self.enabled() { self.send(Message::Command(record)); }
    }
    /// Keeps a finished command (already masked) for this server's run, saved or not.
    pub fn remember(&self, run: SessionRun) {
        if run.run.command.trim().is_empty() { return; }
        let mut session = self.0.session.lock().unwrap();
        if session.len() >= SESSION_RUNS { session.pop_front(); }
        session.push_back(run);
    }
    /// The commands finished in the tabs `tabs` while this server ran, oldest first.
    pub fn session_runs(&self, tabs: &[String]) -> Vec<SessionRun> {
        self.0.session.lock().unwrap().iter().filter(|run| tabs.contains(&run.tab_id)).cloned().collect()
    }
    /// Forgets every kept run of exactly `command` (the panel deleted it from the file too).
    pub fn forget(&self, command: &str) {
        self.0.session.lock().unwrap().retain(|run| run.run.command != command);
    }
    pub fn agent_event(&self, event: AgentEvent) {
        if self.enabled() { self.send(Message::Event(event)); }
    }
    /// Write everything sent so far, end the session and checkpoint the WAL.
    /// Later sends are dropped.
    pub fn finish(&self) {
        self.0.enabled.store(false, Ordering::Release);
        if let Some(sender) = self.0.sender.lock().unwrap().take() {
            let _ = sender.send(Message::Finish);
        }
        if let Some(handle) = self.0.writer.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
    fn send(&self, message: Message) {
        if let Some(sender) = &*self.0.sender.lock().unwrap() {
            let _ = sender.send(message);
        }
    }
}

/// Cut masked output to `cap` bytes on a UTF-8 boundary; true when anything was cut.
pub fn cap_output(output: &mut String, cap: usize) -> bool {
    if output.len() <= cap { return false; }
    let mut end = cap;
    while !output.is_char_boundary(end) { end -= 1; }
    output.truncate(end);
    true
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64)
}

enum State {
    Closed,
    Open { connection: Connection, session: i64 },
    /// Not writable this run (a newer file, or a file that could not be opened).
    Unusable,
}

struct Writer {
    path: Option<PathBuf>,
    settings: Settings,
    notice: Box<dyn Fn(String) + Send>,
    state: State,
    next_retention: Instant,
}

impl Writer {
    fn new(path: Option<PathBuf>, settings: Settings, notice: Box<dyn Fn(String) + Send>) -> Self {
        Self { path, settings, notice, state: State::Closed, next_retention: Instant::now() }
    }
    fn run(mut self, receiver: Receiver<Message>) {
        if self.settings.enabled { self.open(); }
        loop {
            let wait = self.next_retention.saturating_duration_since(Instant::now());
            let first = match receiver.recv_timeout(wait) {
                Ok(message) => message,
                Err(RecvTimeoutError::Timeout) => { self.retention(); continue; }
                Err(RecvTimeoutError::Disconnected) => break,
            };
            // One transaction per burst: hundreds of short commands cost one commit.
            let mut batch = vec![first];
            while batch.len() < 4096 {
                match receiver.try_recv() { Ok(message) => batch.push(message), Err(_) => break }
            }
            let finish = self.write(batch);
            if finish { break; }
            if Instant::now() >= self.next_retention { self.retention(); }
        }
        self.close();
    }
    /// Returns true after a Finish message.
    fn write(&mut self, batch: Vec<Message>) -> bool {
        let mut finish = false;
        let mut pending = Vec::new();
        for message in batch {
            match message {
                Message::Settings(settings) => {
                    self.flush(&mut pending);
                    self.apply(settings);
                }
                Message::Finish => { finish = true; break; }
                other => pending.push(other),
            }
        }
        self.flush(&mut pending);
        finish
    }
    fn flush(&mut self, pending: &mut Vec<Message>) {
        if pending.is_empty() { return; }
        let messages = std::mem::take(pending);
        let State::Open { connection, session } = &mut self.state else { return; };
        let session = *session;
        let result = (|| -> rusqlite::Result<()> {
            let tx = connection.transaction()?;
            for message in messages {
                match message {
                    Message::Command(r) => {
                        tx.prepare_cached("INSERT INTO commands (session_id, tab_id, started_at, cwd, actor, command, masked, exit_code,
                            duration_ms, complete, output, output_truncated, instance) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)")?
                            .execute(params![session, r.tab_id, r.started_at, r.cwd, r.actor, r.command, r.masked, r.exit_code,
                                r.duration_ms.map(|d| d.min(i64::MAX as u64) as i64), r.complete, r.output, r.output_truncated,
                                saved_instance()])?;
                        let id = tx.last_insert_rowid();
                        tx.prepare_cached("UPDATE agent_events SET command_id = ?1
                            WHERE session_id = ?2 AND tab_id = ?3 AND command_id IS NULL")?
                            .execute(params![id, session, r.tab_id])?;
                    }
                    Message::Event(e) => {
                        tx.prepare_cached("INSERT INTO agent_events (session_id, at, agent, tab_id, action, detail, result)
                            VALUES (?1,?2,?3,?4,?5,?6,?7)")?
                            .execute(params![session, e.at, e.agent, e.tab_id, e.action, e.detail, e.result])?;
                    }
                    Message::Settings(_) | Message::Finish => (),
                }
            }
            tx.commit()
        })();
        if let Err(error) = result {
            eprintln!("boltty: saved history write failed: {error}");
        }
    }
    fn apply(&mut self, settings: Settings) {
        let old = std::mem::replace(&mut self.settings, settings);
        match (old.enabled, settings.enabled) {
            (true, false) => self.close(),
            (false, true) => self.open(),
            _ if old.days != settings.days => self.retention(),
            _ => (),
        }
    }
    fn open(&mut self) {
        if !matches!(self.state, State::Closed) { return; }
        let Some(path) = self.path.clone() else { return; };
        self.state = match open_writer(&path) {
            Ok(Opened::Ready(connection)) => {
                let session = connection.execute("INSERT INTO sessions (started_at, host, version) VALUES (?1, ?2, ?3)",
                    params![now_ms(), crate::platform::host_name(), env!("CARGO_PKG_VERSION")])
                    .map(|_| connection.last_insert_rowid());
                match session {
                    Ok(session) => State::Open { connection, session },
                    Err(error) => { (self.notice)(format!("Saved history is off for this run: {error}")); State::Unusable }
                }
            }
            Ok(Opened::Newer) => {
                (self.notice)("Saved history was written by a newer Boltty; this run leaves it untouched and saves nothing.".into());
                State::Unusable
            }
            Ok(Opened::Replaced(kept)) => {
                (self.notice)(format!("Saved history was unreadable; it was kept as {} and a new file was started.",
                    kept.file_name().map_or_else(|| kept.display().to_string(), |n| n.to_string_lossy().into_owned())));
                // The fresh file needs its session too.
                self.state = State::Closed;
                return self.open();
            }
            Err(error) => {
                (self.notice)(format!("Saved history is off for this run: {error}"));
                State::Unusable
            }
        };
        self.next_retention = Instant::now();
        self.retention();
    }
    fn close(&mut self) {
        if let State::Open { connection, session } = std::mem::replace(&mut self.state, State::Closed) {
            let _ = connection.execute("UPDATE sessions SET ended_at = ?1 WHERE id = ?2", params![now_ms(), session]);
            let _ = checkpoint(&connection);
        }
    }
    fn retention(&mut self) {
        self.next_retention = Instant::now() + RETENTION_EVERY;
        let State::Open { connection, .. } = &self.state else { return; };
        if self.settings.days == 0 { return; }
        let before = now_ms().saturating_sub(i64::from(self.settings.days) * DAY_MS);
        if let Err(error) = delete_before(connection, before) {
            eprintln!("boltty: saved history retention failed: {error}");
        }
    }
}

enum Opened {
    Ready(Connection),
    Newer,
    /// The unreadable file was renamed to this path; open again.
    Replaced(PathBuf),
}

fn open_writer(path: &Path) -> Result<Opened, String> {
    crate::platform::prepare_history_file(path).map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    // Read-only first: a newer or broken file must not be changed by looking at it.
    let version = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .and_then(|c| {
            c.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
            c.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
        });
    let version = match version {
        Ok(version) => version,
        Err(rusqlite::Error::SqliteFailure(e, _)) if matches!(e.code, ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => {
            let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let mut kept = path.as_os_str().to_owned();
            kept.push(format!(".broken-{secs}"));
            let kept = PathBuf::from(kept);
            std::fs::rename(path, &kept).map_err(|e| format!("cannot set aside the unreadable file: {e}"))?;
            return Ok(Opened::Replaced(kept));
        }
        Err(e) => return Err(e.to_string()),
    };
    if version > SCHEMA_VERSION { return Ok(Opened::Newer); }
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|e| e.to_string())?;
    configure(&connection).map_err(|e| e.to_string())?;
    if version < SCHEMA_VERSION {
        let tx = connection.unchecked_transaction().map_err(|e| e.to_string())?;
        if version == 0 {
            tx.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
        } else {
            migrate(&tx, version).map_err(|e| e.to_string())?;
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
    }
    Ok(Opened::Ready(connection))
}

/// Brings a file of schema `from` (at least 1) up to SCHEMA_VERSION, inside the caller's transaction.
fn migrate(connection: &Connection, from: i64) -> rusqlite::Result<()> {
    if from < 2 {
        // Rows saved before the flag existed: the only place the run-of-stars rule decides.
        connection.execute_batch("ALTER TABLE commands ADD COLUMN masked INTEGER NOT NULL DEFAULT 0;")?;
        connection.execute("UPDATE commands SET masked = 1 WHERE instr(command, ?1) > 0", [OLD_MASK_RUN])?;
    }
    // Every row saved before instances ran on the one server there was. The column is added only when the file lacks
    // it, so a file that already has it under an older version number (one a newer build wrote and an older one
    // rolled back) still opens.
    if from < 3 && !has_column(connection, "commands", "instance")? {
        connection.execute_batch("ALTER TABLE commands ADD COLUMN instance TEXT NOT NULL DEFAULT 'main';")?;
    }
    Ok(())
}

/// Whether `table` has a column named `column`.
fn has_column(connection: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut statement = connection.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = statement.query_map([], |row| row.get::<_, String>(1))?;
    for name in names {
        if name? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The instance name a command is saved with: this server's. The planted fault `history-instance-dropped` saves
/// every command as main's.
fn saved_instance() -> &'static str {
    if crate::faults::planted("history-instance-dropped") { crate::instance::MAIN } else { crate::instance::name() }
}

/// The column list of a row (ROW_KEYS) for a file of schema `version`: a file the server has not migrated yet has no
/// `instance` column, and its rows are main's.
fn row_columns(version: i64) -> String {
    ROW_KEYS.iter().map(|key| if *key == "instance" && version < 3 { "'main' AS instance".to_owned() } else { (*key).to_owned() })
        .collect::<Vec<_>>().join(", ")
}

fn configure(connection: &Connection) -> rusqlite::Result<()> {
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.pragma_update_and_check(None, "journal_mode", "WAL", |_| Ok(()))?;
    connection.pragma_update(None, "secure_delete", "ON")?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    Ok(())
}

/// Delete rows started before `before` (Unix ms) and the agent actions and finished
/// sessions from before then. Deleted text is overwritten and the WAL emptied.
fn delete_before(connection: &Connection, before: i64) -> rusqlite::Result<usize> {
    let tx = connection.unchecked_transaction()?;
    let removed = tx.execute("DELETE FROM commands WHERE started_at < ?1", [before])?;
    tx.execute("DELETE FROM agent_events WHERE at < ?1", [before])?;
    tx.execute("DELETE FROM sessions WHERE ended_at IS NOT NULL AND ended_at < ?1
        AND NOT EXISTS (SELECT 1 FROM commands WHERE session_id = sessions.id)", [before])?;
    tx.commit()?;
    if removed > 0 { purge(connection)?; }
    Ok(removed)
}

/// Rewrite the search index without deleted rows, then empty the WAL, so deleted
/// text is left neither in the index pages nor in the log.
fn purge(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute("INSERT INTO commands_fts(commands_fts) VALUES ('optimize')", [])?;
    checkpoint(connection)
}

fn checkpoint(connection: &Connection) -> rusqlite::Result<()> {
    connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
}

/// The newest `limit` distinct commands a person ran (actor "you"), oldest first, read without
/// writing (the window's command input suggests and recalls them). A missing file reads as empty.
pub fn recent_commands(path: &Path, limit: usize) -> Result<Vec<String>, String> {
    if !path.exists() { return Ok(Vec::new()); }
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    connection.busy_timeout(Duration::from_secs(2)).map_err(|e| e.to_string())?;
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(|e| e.to_string())?;
    if version == 0 { return Ok(Vec::new()); }
    let mut statement = connection.prepare("SELECT command, max(started_at) m FROM commands WHERE command IS NOT NULL
        AND actor = 'you' GROUP BY command ORDER BY m DESC LIMIT ?1").map_err(|e| e.to_string())?;
    let rows = statement.query_map([limit.min(i64::MAX as usize) as i64], |row| row.get::<_, String>(0)).map_err(|e| e.to_string())?;
    let mut out: Vec<String> = rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    out.reverse();
    Ok(out)
}

/// One saved run of a command, as the history panel lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedRun {
    pub command: String,
    pub cwd: Option<String>,
    /// "you", or the name of the agent that ran it.
    pub actor: String,
    pub started_at: i64,
    pub exit_code: Option<i32>,
    /// The masker changed the command: it held a secret, and the panel only counts it.
    pub masked: bool,
    /// The session server instance that ran it (`main` for every run saved before instances).
    pub instance: String,
}

/// Every saved run with a command, oldest first, read without writing and never on a drawing thread (the history
/// panel reads it on a background thread). A missing or empty file reads as no runs. A file of schema 1, which the
/// server has not migrated yet, gets the masked flag from the run-of-stars rule, as the migration would give it.
/// A file held by another process's lock answers its error ("database is locked") after `wait`.
pub fn saved_runs(path: &Path, wait: Duration) -> Result<Vec<SavedRun>, String> {
    let mut runs = read_runs(path, wait, None, usize::MAX, usize::MAX)?.runs;
    runs.reverse();
    Ok(runs)
}

/// Where a page of saved runs ends: its last run's start time and row id.
pub type Cursor = (i64, i64);

/// Saved runs, newest first, and where the next page starts; None after the last one.
#[derive(Debug)]
pub struct Page {
    pub runs: Vec<SavedRun>,
    pub next: Option<Cursor>,
}

/// How many runs a page holds at most.
const PAGE_RUNS: usize = 5_000;
/// How many bytes of commands and folders a page holds at most, unless its first run alone is longer.
const PAGE_BYTES: usize = 1024 * 1024;

/// One page of what [`saved_runs`] reads, newest first: the runs older than `before`, or the newest ones. A window on
/// another machine reads the whole file this way, so no reply is large however long the history is.
pub fn saved_page(path: &Path, wait: Duration, before: Option<Cursor>) -> Result<Page, String> {
    read_runs(path, wait, before, PAGE_RUNS, PAGE_BYTES)
}

fn read_runs(path: &Path, wait: Duration, before: Option<Cursor>, most: usize, most_bytes: usize) -> Result<Page, String> {
    let mut page = Page { runs: Vec::new(), next: None };
    if !path.exists() { return Ok(page); }
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|e| e.to_string())?;
    connection.busy_timeout(wait).map_err(|e| e.to_string())?;
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(|e| e.to_string())?;
    if version == 0 { return Ok(page); }
    // A newer Boltty's file is read as this build reads its own (never written to); a read that fails says why.
    let masked = if version >= 2 { "masked".to_owned() } else { format!("instr(command, '{OLD_MASK_RUN}') > 0") };
    let instance = if version >= 3 { "instance" } else { "'main'" };
    let older = if before.is_some() { "AND (started_at, id) < (?1, ?2)" } else { "" };
    let sql = format!("SELECT command, cwd, actor, started_at, exit_code, {masked}, {instance}, id FROM commands
        WHERE command IS NOT NULL AND command != '' {older} ORDER BY started_at DESC, id DESC");
    let mut statement = connection.prepare(&sql).map_err(|e| e.to_string())?;
    let mut rows = match before {
        Some((at, id)) => statement.query([at, id]),
        None => statement.query([]),
    }
    .map_err(|e| e.to_string())?;
    let mut last = (0, 0);
    let mut bytes = 0;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let (run, id) = saved_run(row).map_err(|e| e.to_string())?;
        bytes += run.command.len() + run.cwd.as_ref().map_or(0, String::len);
        if page.runs.len() >= most || (bytes > most_bytes && !page.runs.is_empty()) {
            page.next = Some(last);
            break;
        }
        last = (run.started_at, id);
        page.runs.push(run);
    }
    Ok(page)
}

fn saved_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<(SavedRun, i64)> {
    let run = SavedRun {
        command: row.get(0)?,
        cwd: row.get(1)?,
        actor: row.get(2)?,
        started_at: row.get(3)?,
        exit_code: row.get::<_, Option<i64>>(4)?.and_then(|code| i32::try_from(code).ok()),
        masked: row.get::<_, i64>(5)? != 0,
        instance: row.get(6)?,
    };
    Ok((run, row.get(7)?))
}

/// How `Store::delete_command` deletes: every run with its text overwritten, as Boltty does; or, for the history
/// panel gate's planted faults, every row without overwriting its text, or only the latest run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteHow {
    All,
    LeavingText,
    Latest,
}

/// Direct file access for `boltty history`; no server needed.
pub struct Store {
    connection: Option<Connection>,
    /// The file's schema, which decides how a row is read.
    version: i64,
    /// Only this instance's rows are listed, searched and exported (`boltty-cli history --instance`).
    instance: Option<String>,
}

impl Store {
    /// A missing file reads as empty and is not created.
    pub fn open(path: &Path) -> Result<Self, String> {
        if !path.exists() { return Ok(Self { connection: None, version: 0, instance: None }); }
        let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        connection.busy_timeout(Duration::from_secs(5)).map_err(|e| e.to_string())?;
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(|e| format!("{} is not a readable history file: {e}", path.display()))?;
        if version == 0 { return Ok(Self { connection: None, version, instance: None }); }
        Ok(Self { connection: Some(connection), version, instance: None })
    }
    /// The same store, listing, searching and exporting only instance `name`'s rows. The planted fault
    /// `history-instance-dropped` leaves the rows unfiltered.
    pub fn only_instance(mut self, name: &str) -> Self {
        if !crate::faults::planted("history-instance-dropped") {
            self.instance = Some(name.to_owned());
        }
        self
    }
    fn writable(&self) -> Result<Option<&Connection>, String> {
        let Some(connection) = &self.connection else { return Ok(None) };
        let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0)).map_err(|e| e.to_string())?;
        if version > SCHEMA_VERSION {
            return Err("this history file was written by a newer Boltty; it is not changed".into());
        }
        connection.pragma_update(None, "secure_delete", "ON").map_err(|e| e.to_string())?;
        connection.pragma_update(None, "foreign_keys", "ON").map_err(|e| e.to_string())?;
        Ok(Some(connection))
    }
    /// Newest `limit` rows (all when None), returned oldest first.
    pub fn list(&self, limit: Option<u64>) -> Result<Vec<Value>, String> {
        self.rows("", &[], limit)
    }
    /// Full-text match on command and output, as one phrase.
    pub fn search(&self, text: &str, limit: Option<u64>) -> Result<Vec<Value>, String> {
        let phrase = format!("\"{}\"", text.replace('"', "\"\""));
        self.rows("WHERE id IN (SELECT rowid FROM commands_fts WHERE commands_fts MATCH ?)", &[&phrase], limit)
    }
    pub fn show(&self, id: i64) -> Result<Option<Value>, String> {
        let Some(connection) = &self.connection else { return Ok(None) };
        connection.query_row(&format!("SELECT {} FROM commands WHERE id = ?1", row_columns(self.version)), [id], row_value)
            .optional().map_err(|e| e.to_string())
    }
    fn rows(&self, filter: &str, args: &[&dyn rusqlite::ToSql], limit: Option<u64>) -> Result<Vec<Value>, String> {
        let Some(connection) = &self.connection else { return Ok(Vec::new()) };
        let limit = limit.map_or(-1, |n| n.min(i64::MAX as u64) as i64);
        // An instance filter: on a file not migrated yet every row is main's.
        let mut args: Vec<&dyn rusqlite::ToSql> = args.to_vec();
        let filter = match &self.instance {
            None => filter.to_owned(),
            Some(name) if self.version < 3 => {
                if name == crate::instance::MAIN { filter.to_owned() } else { return Ok(Vec::new()) }
            }
            Some(name) => {
                args.push(name);
                if filter.is_empty() { "WHERE instance = ?".to_owned() } else { format!("{filter} AND instance = ?") }
            }
        };
        let sql = format!("SELECT * FROM (SELECT {} FROM commands {filter} ORDER BY started_at DESC, id DESC LIMIT {limit})
            ORDER BY started_at, id", row_columns(self.version));
        let mut statement = connection.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = statement.query_map(args.as_slice(), row_value).map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }
    /// Returns how many of `ids` existed.
    pub fn delete(&self, ids: &[i64]) -> Result<usize, String> {
        let Some(connection) = self.writable()? else { return Ok(0) };
        let tx = connection.unchecked_transaction().map_err(|e| e.to_string())?;
        let mut removed = 0;
        for id in ids {
            removed += tx.execute("DELETE FROM commands WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        purge(connection).map_err(|e| e.to_string())?;
        Ok(removed)
    }
    /// Every saved run of exactly `command`, whatever its folder or actor; returns how many there were. Their text
    /// is overwritten in the file, its search index and its log, as `delete` does.
    pub fn delete_command(&self, command: &str, how: DeleteHow) -> Result<usize, String> {
        let Some(connection) = self.writable()? else { return Ok(0) };
        if how == DeleteHow::LeavingText {
            connection.pragma_update(None, "secure_delete", "OFF").map_err(|e| e.to_string())?;
        }
        let tx = connection.unchecked_transaction().map_err(|e| e.to_string())?;
        let sql = if how == DeleteHow::Latest {
            "DELETE FROM commands WHERE id = (SELECT id FROM commands WHERE command = ?1 ORDER BY started_at DESC, id DESC LIMIT 1)"
        } else {
            "DELETE FROM commands WHERE command = ?1"
        };
        let removed = tx.execute(sql, [command]).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        if how != DeleteHow::LeavingText {
            purge(connection).map_err(|e| e.to_string())?;
        }
        Ok(removed)
    }
    /// How many saved runs of exactly `command` there are, whatever their folder or actor.
    pub fn count_command(&self, command: &str) -> Result<usize, String> {
        let Some(connection) = &self.connection else { return Ok(0) };
        connection.query_row("SELECT count(*) FROM commands WHERE command = ?1", [command], |row| row.get::<_, i64>(0))
            .map(|n| n.max(0) as usize).map_err(|e| e.to_string())
    }
    /// Everything, or what started before `before` (Unix ms).
    pub fn clear(&self, before: Option<i64>) -> Result<usize, String> {
        let Some(connection) = self.writable()? else { return Ok(0) };
        let removed = delete_before(connection, before.unwrap_or(i64::MAX)).map_err(|e| e.to_string())?;
        purge(connection).map_err(|e| e.to_string())?;
        Ok(removed)
    }
}

fn row_value(row: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(json!({
        "id": row.get::<_, i64>(0)?,
        "session_id": row.get::<_, i64>(1)?,
        "started_at": row.get::<_, i64>(2)?,
        "cwd": row.get::<_, Option<String>>(3)?,
        "actor": row.get::<_, String>(4)?,
        "command": row.get::<_, Option<String>>(5)?,
        "exit_code": row.get::<_, Option<i64>>(6)?,
        "duration_ms": row.get::<_, Option<i64>>(7)?,
        "complete": row.get::<_, i64>(8)? != 0,
        "output": row.get::<_, String>(9)?,
        "output_truncated": row.get::<_, i64>(10)? != 0,
        "instance": row.get::<_, String>(11)?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pages give every run once, newest first, also where runs share a start time and where a page ends on its size.
    #[test]
    fn pages_hold_every_run_once() {
        let folder = std::env::temp_dir().join(format!("boltty-history-pages-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("history.sqlite3");
        let _ = std::fs::remove_file(&path);
        assert!(matches!(open_writer(&path), Ok(Opened::Ready(_))));
        let file = Connection::open(&path).unwrap();
        file.execute("INSERT INTO sessions (started_at, host, version) VALUES (1, 'h', 'v')", []).unwrap();
        for (at, command) in [(1, "one"), (2, "two"), (2, "three"), (2, "four"), (3, "a-long-one")] {
            file.execute("INSERT INTO commands (session_id, tab_id, started_at, actor, command, complete, output,
                output_truncated) VALUES (1, 't', ?1, 'you', ?2, 1, '', 0)", params![at, command]).unwrap();
        }
        let wait = Duration::from_secs(1);
        let pages = |most: usize, most_bytes: usize| {
            let (mut pages, mut before) = (Vec::new(), None);
            loop {
                let page = read_runs(&path, wait, before, most, most_bytes).unwrap();
                pages.push(page.runs.into_iter().map(|run| run.command).collect::<Vec<_>>());
                before = page.next;
                if before.is_none() { return pages; }
            }
        };
        assert_eq!(pages(2, 100), [vec!["a-long-one", "four"], vec!["three", "two"], vec!["one"]]);
        assert_eq!(pages(100, 8), [vec!["a-long-one"], vec!["four"], vec!["three", "two"], vec!["one"]]);
        let all: Vec<String> = saved_runs(&path, wait).unwrap().into_iter().map(|run| run.command).collect();
        assert_eq!(all, ["one", "two", "three", "four", "a-long-one"]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A file of schema 1 (no masked column) gets the column on opening for writing, set by the run-of-stars rule
    /// for the rows it already holds; a reader of an unmigrated file sees the same flags.
    #[test]
    fn schema_one_is_migrated_with_masked_flags() {
        let folder = std::env::temp_dir().join(format!("boltty-history-migrate-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("history.sqlite3");
        let _ = std::fs::remove_file(&path);
        {
            let old = Connection::open(&path).unwrap();
            old.execute_batch(SCHEMA).unwrap();
            old.execute_batch("ALTER TABLE commands DROP COLUMN masked; PRAGMA user_version = 1;").unwrap();
            old.execute("INSERT INTO sessions (started_at, host, version) VALUES (1, 'h', 'v')", []).unwrap();
            for (at, command) in [(1, "export T=********"), (2, "ls **/*.rs"), (3, "make")] {
                old.execute("INSERT INTO commands (session_id, tab_id, started_at, actor, command, complete, output,
                    output_truncated) VALUES (1, 't', ?1, 'you', ?2, 1, '', 0)", params![at, command]).unwrap();
            }
        }
        let flags = |runs: Vec<SavedRun>| runs.into_iter().map(|run| run.masked).collect::<Vec<_>>();
        assert_eq!(flags(saved_runs(&path, Duration::from_secs(1)).unwrap()), [true, false, false]);
        assert!(matches!(open_writer(&path), Ok(Opened::Ready(_))));
        let version: i64 = Connection::open(&path).unwrap().query_row("PRAGMA user_version", [], |row| row.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(flags(saved_runs(&path, Duration::from_secs(1)).unwrap()), [true, false, false]);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
