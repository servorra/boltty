//! Runner sessions, for `boltty-cli run`: a session whose one pane has no shell, where each run is the pane's program
//! in turn (as the v1 `run` replaces a tab's program). Runs in one session wait their turn, in the order they came;
//! runs in different sessions do not wait for each other. A shell session is never a runner, so a shell the user works
//! in is never replaced. Each run is in the logs as `typed by run`, and the pane shows it as it happens.
//!
//! An update of the server hands all of it over: the program that runs goes on in its pane, the new build waits for its
//! end and writes its record, and the queue follows. For the moment of the update nothing starts and nothing is
//! recorded, so in the saved state a run either waits or has its command, and has its record or not.

#[path = "handover/runner.rs"]
mod handover;

pub(crate) use handover::HandedRunners;

use super::{Arc, Command, CoreError, Engine, Inner, Launch, Value, error, fields, invalid, json, number, string};
use crate::tab_name;
use base64::Engine as _;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    path::PathBuf,
    sync::{Condvar, Mutex, MutexGuard, Weak},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The runs a runner session remembers (their output and status), newest last.
const KEEP_RUNS: usize = 16;
/// The most bytes of output one `run_output` answers with.
const OUTPUT_PAGE: u64 = 1024 * 1024;
/// The longest a `run_wait` waits in one request.
const WAIT_MOST_MS: u64 = 30_000;
/// The most runs that wait in one session, and the most bytes their words take, each with one more.
const QUEUE_RUNS: usize = 256;
const QUEUE_BYTES: usize = 16 * 1024 * 1024;
/// The longest key a caller gives its run, and how many of the last ones the server knows.
const KEY_MOST: usize = 64;
const KEYS_KEPT: usize = 1024;
/// The longest an update waits for a run that is just being started.
const START_WAIT: Duration = Duration::from_secs(10);
/// How long an update waits for a caller that is still reading the output of a run that ended.
const READ_WAIT: Duration = Duration::from_secs(1);
/// The most variables a run is given.
const ENV_MOST: usize = 64;

/// The planted fault `run-queue-global`: every run of every session waits for this one lock.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// The server's runner sessions, by their pane.
#[derive(Default)]
pub(crate) struct Runners {
    by_pane: Mutex<BTreeMap<String, Arc<Runner>>>,
    /// `run_start` holds this lock until its run is queued, so an update sees every run that was accepted. Taken
    /// before the engine's state and before a runner's, never after.
    door: Mutex<Door>,
    /// The door was opened again, or a run finished starting.
    door_moved: Condvar,
}

/// What a new run passes, and one that starts or is recorded.
#[derive(Default)]
struct Door {
    /// The update of the server that is on its way, which takes no new run and starts none.
    held: Option<Update>,
    /// The runs this build of the server has taken, in every session.
    taken: u64,
    /// The runs that have left their queue and have no command yet.
    starting: usize,
    /// The keys callers gave their runs, with the run and its pane, oldest first.
    keys: VecDeque<Keyed>,
}

/// What an update does with the programs in the panes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Update {
    /// They go on in the new build, which records what is not recorded yet.
    Keeps,
    /// They end with this build, which records them itself.
    Ends,
}

/// A run by the key its caller gave it.
#[derive(Clone)]
struct Keyed {
    key: String,
    run: String,
    pane: String,
}

impl Door {
    /// The next run's id. It is unique in this server, and its second half in this process image, so an id from before
    /// an update or a restart (when the finished runs are forgotten) never names a later run.
    fn next_id(&mut self) -> String {
        self.taken += 1;
        // The planted fault `run-id-reused` counts from the start again after an update.
        if crate::faults::run_id_reused() {
            return format!("r{}", self.taken);
        }
        let image = crate::handover::update::image_id();
        format!("r{}-{}", self.taken, &image[image.len().saturating_sub(6)..])
    }
}

impl Runners {
    fn all(&self) -> Vec<Arc<Runner>> {
        self.by_pane.lock().unwrap().values().cloned().collect()
    }

    /// The door once no update that `stops` this caller is on its way.
    fn door_open(&self, stops: impl Fn(Update) -> bool) -> MutexGuard<'_, Door> {
        self.door_moved.wait_while(self.door.lock().unwrap(), |door| door.held.is_some_and(&stops)).unwrap()
    }

    fn get(&self, pane: &str) -> Option<Arc<Runner>> {
        self.by_pane.lock().unwrap().get(pane).cloned()
    }

    fn add(&self, runner: Arc<Runner>) {
        self.by_pane.lock().unwrap().insert(runner.pane.clone(), runner);
    }

    fn remove(&self, pane: &str) {
        self.by_pane.lock().unwrap().remove(pane);
    }
}

pub(crate) struct Runner {
    pane: String,
    state: Mutex<RunnerState>,
    changed: Condvar,
}

#[derive(Default)]
struct RunnerState {
    queue: VecDeque<Queued>,
    runs: VecDeque<Run>,
    ended: bool,
}

impl RunnerState {
    /// Whether a caller that asked for a run that ended is still fetching its output.
    fn being_read(&self) -> bool {
        self.runs.iter().any(|run| run.done() && run.asked.is_some_and(|at| at.elapsed() < READ_WAIT))
    }
}

#[derive(Clone)]
struct Queued {
    id: String,
    argv: Vec<String>,
    cwd: PathBuf,
    env: Vec<(String, String)>,
}

struct Run {
    id: String,
    command: Option<Arc<Command>>,
    started: Instant,
    started_unix_ms: i64,
    /// Its command line and folder, for the log.
    line: String,
    cwd: String,
    /// Whether it has its record in the logs, or gets none (it never started).
    recorded: bool,
    /// Why it never started, or what went wrong.
    failed: Option<String>,
    /// Its exit status (128 + N for signal N), once it ended.
    exit: Option<i32>,
    duration_ms: u64,
    /// When a caller last asked for its state or a part of its output; None once the output was read to its end.
    asked: Option<Instant>,
}

impl Run {
    fn done(&self) -> bool {
        self.exit.is_some() || self.failed.is_some()
    }
}

impl Engine {
    /// `run_start`: queues `argv` in the runner session `session` (made first with `new` when there is none), in
    /// `cwd`, with `env` added to the server's environment; a session it makes has `rows` and `cols`. Answers at once
    /// with the run's id. A `key` the server has seen gives the run it already has, so a caller that never got the
    /// answer can ask again.
    pub(super) fn run_start(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["session", "new", "cwd", "argv", "env", "rows", "cols", "key"])?;
        let name = string(args, "session")?;
        let new = match args.get("new") {
            None => false,
            Some(value) => value.as_bool().ok_or_else(|| invalid("new must be boolean"))?,
        };
        let argv: Vec<String> = args
            .get("argv")
            .and_then(Value::as_array)
            .filter(|values| !values.is_empty())
            .ok_or_else(|| invalid("argv must be a nonempty string array"))?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .filter(|s| !s.contains('\0'))
                    .map(str::to_owned)
                    .ok_or_else(|| invalid("argv must contain NUL-free strings"))
            })
            .collect::<Result<_, _>>()?;
        if argv[0].is_empty() || argv.iter().map(|s| s.len() + 1).sum::<usize>() > 2 * 1024 * 1024 {
            return Err(invalid("invalid argv size"));
        }
        let cwd = PathBuf::from(string(args, "cwd")?);
        if !cwd.is_absolute() || !cwd.is_dir() {
            return Err(invalid("cwd must be an existing absolute directory"));
        }
        let env = run_env(args.get("env"))?;
        let key = args.get("key").map(|_| string(args, "key")).transpose()?;
        if key.is_some_and(|key| !(1..=KEY_MOST).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
            return Err(invalid("key must be 1 to 64 letters, digits or dashes"));
        }
        let size = |key: &str, default: usize| -> Result<usize, CoreError> {
            Ok(if args.get(key).is_some() { number(args, key, 1, 1000)? as usize } else { default })
        };
        let size = (size("rows", 24)?, size("cols", 80)?);
        super::dimensions(size.0, size.1)?;
        let mut door = self.0.1.runners.door.lock().unwrap();
        if door.held.is_some() && !crate::faults::run_start_during_update() {
            return Err(error("server_updating", "The session server is being updated. Nothing was started."));
        }
        if let Some(key) = key
            && let Some(known) = door.keys.iter().find(|known| known.key == key)
            && !crate::faults::run_asked_again_blindly()
        {
            return Ok(json!({"run": known.run, "tab_id": known.pane}));
        }
        let runner = self.runner_for(name, new.then_some(size))?;
        let id = {
            let mut state = runner.state.lock().unwrap();
            if state.ended {
                return Err(error("not_found", format!("the runner session {name} has ended")));
            }
            room_for(&state.queue, &argv).map_err(|why| error("resource_limit", format!("{name} {why}")))?;
            let id = door.next_id();
            state.queue.push_back(Queued { id: id.clone(), argv, cwd, env });
            id
        };
        if let Some(key) = key {
            door.keys.push_back(Keyed { key: key.to_owned(), run: id.clone(), pane: runner.pane.clone() });
            while door.keys.len() > KEYS_KEPT {
                door.keys.pop_front();
            }
        }
        drop(door);
        runner.changed.notify_all();
        Ok(json!({"run": id, "tab_id": runner.pane}))
    }

    /// Takes no new run from here on and starts none, for an update of the server; what goes on is handed over. With
    /// `ending` (an update that ends the shells) the runs end with them. A caller still reading the output of a run
    /// that ended gets a moment first: one of an older release does not ask again.
    pub(crate) fn hold_runs(&self, ending: bool) -> Result<(), CoreError> {
        let runners = &self.0.1.runners;
        if !ending && !crate::faults::update_cuts_readers() {
            let deadline = Instant::now() + READ_WAIT;
            for runner in runners.all() {
                let mut state = runner.state.lock().unwrap();
                while state.being_read() && Instant::now() < deadline {
                    state = runner.changed.wait_timeout(state, Duration::from_millis(10)).unwrap().0;
                }
            }
        }
        let mut door = runners.door.lock().unwrap();
        door.held = Some(if ending { Update::Ends } else { Update::Keeps });
        let (door, _) = runners.door_moved.wait_timeout_while(door, START_WAIT, |door| door.starting > 0).unwrap();
        if door.starting > 0 {
            return Err(error("update_refused", "A command started by run is just starting. Nothing changed. Try again."));
        }
        drop(door);
        // The planted fault `run-record-twice`: this build records the runs that go, and the next one does again.
        if !ending && crate::faults::run_record_twice() {
            for runner in runners.all() {
                let going: Vec<String> =
                    runner.state.lock().unwrap().runs.iter().filter(|run| !run.recorded).map(|run| run.id.clone()).collect();
                for id in going {
                    self.write_record(&runner, &id);
                }
            }
        }
        Ok(())
    }

    /// Takes and starts runs again, after an update that did not happen.
    pub(crate) fn release_runs(&self) {
        let runners = &self.0.1.runners;
        runners.door.lock().unwrap().held = None;
        runners.door_moved.notify_all();
    }

    /// `run_wait`: waits up to `timeout_ms` for run `run` of `session` (its latest when left out) to end, and answers
    /// with its state.
    pub(super) fn run_wait(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["session", "run", "timeout_ms"])?;
        let name = string(args, "session")?;
        let timeout = if args.get("timeout_ms").is_some() { number(args, "timeout_ms", 0, WAIT_MOST_MS)? } else { 0 };
        let wanted = args.get("run").map(|_| string(args, "run")).transpose()?.map(str::to_owned);
        let runner = self.runner_with(name, wanted.as_deref())?;
        let deadline = Instant::now() + Duration::from_millis(timeout);
        let mut state = runner.state.lock().unwrap();
        let id = match wanted {
            Some(id) => id,
            None => latest(&state).ok_or_else(|| error("not_found", format!("no run in session {name}")))?,
        };
        loop {
            let queued = state.queue.iter().any(|q| q.id == id);
            if let Some(run) = state.runs.iter_mut().find(|r| r.id == id) {
                run.asked = run.failed.is_none().then(Instant::now);
            }
            let run = state.runs.iter().find(|r| r.id == id);
            if !queued && run.is_none() {
                return Err(error("not_found", format!("no run {id} in session {name}")));
            }
            if let Some(run) = run
                && run.done()
            {
                return Ok(json!({"run": id, "tab_id": runner.pane, "done": true, "exit_code": run.exit, "failed": run.failed}));
            }
            let now = Instant::now();
            if now >= deadline || self.0.1.stopping() {
                return Ok(json!({"run": id, "tab_id": runner.pane, "done": false, "queued": queued}));
            }
            state = runner.changed.wait_timeout(state, (deadline - now).min(Duration::from_millis(200))).unwrap().0;
        }
    }

    /// `run_output`: a page of run `run`'s output as the masker passed it, base64, from `offset` in the whole output.
    /// The server keeps the last 8 MiB; `start` says where what it keeps begins, and `log_file` where all of it is.
    pub(super) fn run_output(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["session", "run", "offset", "limit"])?;
        let name = string(args, "session")?;
        let id = string(args, "run")?;
        let offset = number(args, "offset", 0, u64::MAX)?;
        let limit = number(args, "limit", 1, OUTPUT_PAGE)?;
        let runner = self.runner_with(name, Some(id))?;
        let command = {
            let state = runner.state.lock().unwrap();
            let run = state
                .runs
                .iter()
                .find(|r| r.id == id)
                .ok_or_else(|| error("not_found", format!("no run {id} in session {name}")))?;
            run.command.clone()
        };
        let log_file = self.0.1.logs.get().and_then(|logs| logs.raw_path(&runner.pane));
        let Some(command) = command else {
            return Ok(json!({"data": "", "start": 0, "total": 0, "log_file": log_file}));
        };
        let s = command.masked()?;
        let start = s.safe_total - s.safe.len() as u64;
        let from = offset.max(start);
        let skip = (from - start) as usize;
        let take = (limit as usize).min(s.safe.len().saturating_sub(skip));
        let bytes: Vec<u8> = s.safe.iter().skip(skip).take(take).copied().collect();
        let total = s.safe_total;
        drop(s);
        let read = from + bytes.len() as u64 >= total;
        if let Some(run) = runner.state.lock().unwrap().runs.iter_mut().find(|r| r.id == id) {
            run.asked = (!read).then(Instant::now);
        }
        runner.changed.notify_all();
        Ok(json!({
            "data": base64::engine::general_purpose::STANDARD.encode(&bytes),
            "offset": from,
            "start": start,
            "total": total,
            "log_file": log_file,
        }))
    }

    /// The runner session `name` is, or a new one of `new` rows and columns. A session that is not a runner is refused.
    fn runner_for(&self, name: &str, new: Option<(usize, usize)>) -> Result<Arc<Runner>, CoreError> {
        let mut s = self.0.0.lock().unwrap();
        if let Some(index) = self.find_session(&s, name) {
            let pane = s.workspace.groups[index].layout.leaves().into_iter().next().unwrap_or_default();
            if let Some(runner) = self.0.1.runners.get(&pane) {
                return Ok(runner);
            }
            // The planted fault `run-replaces-shell` makes a shell session a runner: its shell is stopped.
            if crate::faults::run_replaces_shell() {
                drop(s);
                if let Ok(tab) = self.tab(&pane, true)
                    && let Some(process) = tab.process.lock().unwrap().take()
                {
                    process.stop();
                }
                return Ok(self.add_runner(pane));
            }
            return Err(error(
                "not_runner",
                format!(
                    "{name} is a shell session; run needs a runner session (boltty-cli run {name} --new makes one)"
                ),
            ));
        }
        let Some((rows, cols)) = new else {
            return Err(error("not_found", format!("no session named {name}")));
        };
        match tab_name::clean(name) {
            Some(clean) if clean == name => {}
            _ => return Err(invalid(format!("{name} cannot be a session name"))),
        }
        let pane = self.add_tab(&mut s, rows, cols, false)?;
        s.workspace.groups.last_mut().expect("the group add_tab made").name = Some(name.to_owned());
        drop(s);
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(self.add_runner(pane))
    }

    /// Makes pane `pane` a runner and starts the thread that runs its queue.
    fn add_runner(&self, pane: String) -> Arc<Runner> {
        self.add_runner_with(pane, RunnerState::default())
    }

    /// As [`Self::add_runner`], with the runs and the queue an earlier build handed over.
    fn add_runner_with(&self, pane: String, state: RunnerState) -> Arc<Runner> {
        let runner = Arc::new(Runner { pane: pane.clone(), state: Mutex::new(state), changed: Condvar::new() });
        self.0.1.runners.add(runner.clone());
        if let Ok(tab) = self.tab(&pane, true) {
            tab.runs.store(true, std::sync::atomic::Ordering::Release);
        }
        if let Some(logs) = self.0.1.logs.get() {
            logs.runner(&pane);
        }
        let engine = Arc::downgrade(&self.0);
        let serving = runner.clone();
        let _ = thread::Builder::new().name("runner".into()).spawn(move || serve(&engine, &serving));
        runner
    }

    /// The runner session `name`, or the one whose pane `name` is when it has `run`: a caller that waits for its run
    /// asks by the pane, so neither a rename nor another session named like the pane comes between them.
    fn runner_with(&self, name: &str, run: Option<&str>) -> Result<Arc<Runner>, CoreError> {
        let has = |runner: &Arc<Runner>, id: &str| {
            let state = runner.state.lock().unwrap();
            state.queue.iter().any(|q| q.id == id) || state.runs.iter().any(|r| r.id == id)
        };
        if let Some(id) = run
            && let Some(runner) = self.0.1.runners.get(name).filter(|runner| has(runner, id))
        {
            return Ok(runner);
        }
        self.runner_named(name)
    }

    /// The runner session `name`, which must exist.
    fn runner_named(&self, name: &str) -> Result<Arc<Runner>, CoreError> {
        let s = self.0.0.lock().unwrap();
        let index =
            self.find_session(&s, name).ok_or_else(|| error("not_found", format!("no session named {name}")))?;
        let pane = s.workspace.groups[index].layout.leaves().into_iter().next().unwrap_or_default();
        drop(s);
        self.0.1.runners.get(&pane).ok_or_else(|| {
            error(
                "not_runner",
                format!(
                    "{name} is a shell session; run needs a runner session (boltty-cli run {name} --new makes one)"
                ),
            )
        })
    }
}

/// Why the queue has no room for `argv`, said after the session's name.
fn room_for(queue: &VecDeque<Queued>, argv: &[String]) -> Result<(), String> {
    let size = |argv: &[String]| argv.iter().map(|word| word.len() + 1).sum::<usize>();
    if crate::faults::runs_limit_ignored() {
        return Ok(());
    }
    if queue.len() >= QUEUE_RUNS {
        return Err(format!("already has {QUEUE_RUNS} commands waiting; nothing was queued"));
    }
    if queue.iter().map(|waiting| size(&waiting.argv)).sum::<usize>() + size(argv) > QUEUE_BYTES {
        return Err("has no room for this command: those waiting may take 16 MiB together; nothing was queued".into());
    }
    Ok(())
}

/// The id of the newest run of a session, queued or not.
fn latest(state: &RunnerState) -> Option<String> {
    state.queue.back().map(|q| q.id.clone()).or_else(|| state.runs.back().map(|r| r.id.clone()))
}

/// The variables a run gets, from the request's `env` object of strings.
fn run_env(value: Option<&Value>) -> Result<Vec<(String, String)>, CoreError> {
    let Some(value) = value else { return Ok(Vec::new()) };
    let object = value.as_object().ok_or_else(|| invalid("env must be an object of strings"))?;
    if object.len() > ENV_MOST {
        return Err(invalid(format!("env holds at most {ENV_MOST} variables")));
    }
    object
        .iter()
        .map(|(key, value)| {
            let value = value.as_str().ok_or_else(|| invalid("env must be an object of strings"))?;
            if key.is_empty() || key.contains(['=', '\0']) || value.contains('\0') {
                return Err(invalid("env names and values must be NUL-free, names without ="));
            }
            Ok((key.clone(), value.to_owned()))
        })
        .collect()
}

/// A runner session's thread: follows the run an earlier build of the server started, if one was handed over, then
/// starts each queued run once the one before it has ended, and logs each.
fn serve(engine: &Weak<Inner>, runner: &Arc<Runner>) {
    let handed: Vec<String> = {
        let state = runner.state.lock().unwrap();
        state.runs.iter().filter(|run| !run.recorded).map(|run| run.id.clone()).collect()
    };
    for id in handed {
        let Some(inner) = engine.upgrade() else { return };
        if !crate::faults::runs_not_followed() {
            follow(&Engine(inner), runner, &id);
        }
    }
    loop {
        {
            let mut state = runner.state.lock().unwrap();
            while state.queue.is_empty() && !state.ended {
                state = runner.changed.wait_timeout(state, Duration::from_millis(500)).unwrap().0;
                let gone = engine.upgrade().is_none_or(|inner| {
                    let engine = Engine(inner);
                    engine.0.1.stopping() || engine.tab(&runner.pane, true).is_err()
                });
                if gone {
                    state.ended = true;
                }
            }
            if state.queue.is_empty() {
                drop(state);
                if let Some(inner) = engine.upgrade() {
                    inner.1.runners.remove(&runner.pane);
                }
                runner.changed.notify_all();
                return;
            }
        }
        let Some(inner) = engine.upgrade() else { return };
        let engine = Engine(inner);
        let _one = crate::faults::run_queue_global().then(|| ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()));
        if let Some(id) = start_next(&engine, runner) {
            follow(&engine, runner, &id);
        }
    }
}

/// Starts the run that waits longest and gives its id; None when it could not start. During an update it stays in the
/// queue.
fn start_next(engine: &Engine, runner: &Arc<Runner>) -> Option<String> {
    let runners = &engine.0.1.runners;
    runners.door_open(|_| true).starting += 1;
    let started = launch(engine, runner);
    runners.door.lock().unwrap().starting -= 1;
    runners.door_moved.notify_all();
    started
}

fn launch(engine: &Engine, runner: &Arc<Runner>) -> Option<String> {
    let job = {
        let mut state = runner.state.lock().unwrap();
        let job = state.queue.pop_front()?;
        // The run is in `runs` from the moment it leaves the queue, so a wait never finds it in neither.
        state.runs.push_back(Run {
            id: job.id.clone(),
            command: None,
            started: Instant::now(),
            started_unix_ms: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64),
            line: shown(&job.argv),
            cwd: job.cwd.display().to_string(),
            recorded: false,
            failed: None,
            exit: None,
            duration_ms: 0,
            asked: None,
        });
        while state.runs.len() > KEEP_RUNS {
            state.runs.pop_front();
        }
        job
    };
    // The commands of the runs that can still be asked for; the pane keeps no others, so it never meets the tab's limit.
    let kept: BTreeSet<String> = {
        let state = runner.state.lock().unwrap();
        state.runs.iter().filter_map(|run| run.command.as_ref().map(|command| command.id.clone())).collect()
    };
    let started = engine.tab(&runner.pane, true).and_then(|tab| {
        let lease = engine.lease(&tab);
        let id = engine.start_command(
            &tab,
            &runner.pane,
            lease,
            true,
            Launch { argv: job.argv, cwd: &job.cwd, logo_first: false, appearance: None, env: job.env, owner: false, shell: false },
        )?;
        let mut commands = tab.commands.lock().unwrap();
        commands.all.retain(|key, _| *key == id || kept.contains(key));
        commands.all.get(&id).cloned().ok_or_else(|| error("internal", "the run's command is gone"))
    });
    match started {
        Ok(command) => {
            finish(runner, &job.id, |run| run.command = Some(command));
            Some(job.id)
        }
        Err(err) => {
            finish(runner, &job.id, |run| {
                run.failed = Some(err.message.clone());
                run.recorded = true;
            });
            None
        }
    }
}

/// Waits for the end of run `id`, which has its command, and logs it.
fn follow(engine: &Engine, runner: &Arc<Runner>, id: &str) {
    let command = runner.state.lock().unwrap().runs.iter().find(|run| run.id == id).and_then(|run| run.command.clone());
    let Some(command) = command else { return };
    let exit = {
        let mut s = command.state.lock().unwrap();
        while !s.done() {
            if engine.0.1.stopping() {
                break;
            }
            s = command.changed.wait_timeout(s, Duration::from_millis(200)).unwrap().0;
        }
        s.code.or_else(|| s.signal.map(|n| 128 + n))
    };
    finish(runner, id, |run| {
        // One handed over between its end and its record has both already.
        if run.done() {
            return;
        }
        run.duration_ms = run.started.elapsed().as_millis() as u64;
        match exit {
            Some(code) => run.exit = Some(code),
            None => run.failed = Some("the run ended without a status (the server is stopping)".into()),
        }
    });
    // The record is masked, so it waits for the stored secrets; the next run waits with it, an update does not: the run
    // is handed over without its record, and the new build waits for the secrets in its turn. A server that stops has
    // written it by itself (`record_ended_runs`).
    while engine.0.1.policy.ready().is_err_and(|e| e.code == "secrets_pending") && !engine.0.1.stopping() {
        thread::sleep(Duration::from_millis(100));
    }
    // While an update that keeps the programs is on its way the logs are already saved: the new build records the run.
    let door = engine.0.1.runners.door_open(|update| update == Update::Keeps);
    engine.record_once(runner, id);
    drop(door);
}

impl Engine {
    /// For a server that stops, while its sessions are still there to say where their logs are: writes the records of
    /// the runs that ended and wait for the stored secrets. Such a record has the exit status, but neither the command
    /// nor its output, which cannot be masked now.
    pub(super) fn record_ended_runs(&self) {
        if crate::faults::held_run_record_dropped() {
            return;
        }
        let door = self.0.1.runners.door.lock().unwrap();
        let mut any = false;
        for runner in self.0.1.runners.all() {
            let ended: Vec<String> = {
                let state = runner.state.lock().unwrap();
                state.runs.iter().filter(|run| run.done() && !run.recorded).map(|run| run.id.clone()).collect()
            };
            for id in ended {
                self.record_once(&runner, &id);
                any = true;
            }
        }
        drop(door);
        if any && let Some(logs) = self.0.1.logs.get() {
            logs.flush();
        }
    }

    /// Writes the record of run `id` unless it has one. The caller holds the door, so no two do it at once.
    fn record_once(&self, runner: &Runner, id: &str) {
        if runner.state.lock().unwrap().runs.iter().any(|run| run.id == id && !run.recorded) {
            self.write_record(runner, id);
            finish(runner, id, |run| run.recorded = true);
        }
    }

    /// Gives the logs run `id` as it is now.
    fn write_record(&self, runner: &Runner, id: &str) {
        let Some(logs) = self.0.1.logs.get() else { return };
        let (record, command) = {
            let state = runner.state.lock().unwrap();
            let Some(run) = state.runs.iter().find(|run| run.id == id) else { return };
            let record = crate::logs::Record {
                pane: runner.pane.clone(),
                started_unix_ms: run.started_unix_ms,
                cwd: Some(run.cwd.clone()),
                typed_by: "run".into(),
                command: run.line.clone(),
                output: String::new(),
                end: match run.exit {
                    Some(code) => crate::logs::End::Exit { code, duration_ms: run.duration_ms },
                    None => crate::logs::End::Interrupted,
                },
            };
            (record, run.command.clone())
        };
        let output = command.map_or_else(String::new, |command| {
            match command.masked() {
                Ok(s) => String::from_utf8_lossy(&s.safe.iter().copied().collect::<Vec<u8>>()).into_owned(),
                Err(why) => format!("[{}]", why.message),
            }
        });
        let command = self.0.1.policy.text(&record.command, true).unwrap_or_default();
        logs.record(crate::logs::Record { command, output, ..record });
    }
}

/// A run's command line as a shell would read it: plain words as they are, the others in single quotes.
fn shown(argv: &[String]) -> String {
    let plain =
        |word: &str| !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+,:@%=".contains(c));
    argv.iter()
        .map(
            |word| {
                if plain(word) {
                    word.clone()
                } else {
                    crate::shell_quote::quote(crate::shell_quote::Rules::Posix, word)
                }
            },
        )
        .collect::<Vec<_>>()
        .join(" ")
}

/// Changes run `id` and wakes everyone waiting on the session.
fn finish(runner: &Runner, id: &str, change: impl FnOnce(&mut Run)) {
    let mut state = runner.state.lock().unwrap();
    if let Some(run) = state.runs.iter_mut().find(|r| r.id == id) {
        change(run);
    }
    drop(state);
    runner.changed.notify_all();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waiting(words: &[usize]) -> Queued {
        let argv = words.iter().map(|length| "x".repeat(*length)).collect();
        Queued { id: "r1".into(), argv, cwd: "/".into(), env: Vec::new() }
    }

    #[test]
    fn a_queue_has_its_limits() {
        let mut queue: VecDeque<Queued> = (0..255).map(|_| waiting(&[1])).collect();
        assert_eq!(room_for(&queue, &["true".into()]), Ok(()));
        queue.push_back(waiting(&[1]));
        let full = room_for(&queue, &["true".into()]).unwrap_err();
        assert_eq!(full, "already has 256 commands waiting; nothing was queued");
        // 15 MiB wait, each word counted with one byte more: 1 MiB less one byte still fits.
        let queue: VecDeque<Queued> = (0..15).map(|_| waiting(&[1024 * 1024 - 1])).collect();
        assert_eq!(room_for(&queue, &["x".repeat(1024 * 1024 - 1)]), Ok(()));
        assert!(room_for(&queue, &["x".repeat(1024 * 1024)]).is_err());
    }
}
