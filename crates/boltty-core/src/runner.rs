//! Runner sessions, for `boltty-cli run`: a session whose one pane has no shell, where each run is the pane's program
//! in turn (as the v1 `run` replaces a tab's program). Runs in one session wait their turn, in the order they came;
//! runs in different sessions do not wait for each other. A shell session is never a runner, so a shell the user works
//! in is never replaced. Each run is in the logs as `typed by run`, and the pane shows it as it happens.

use super::{Arc, Command, CoreError, Engine, Inner, Launch, Value, error, fields, invalid, json, number, string};
use crate::tab_name;
use base64::Engine as _;
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::{Condvar, Mutex, Weak},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// The runs a runner session remembers (their output and status), newest last.
const KEEP_RUNS: usize = 16;
/// The most bytes of output one `run_output` answers with.
const OUTPUT_PAGE: u64 = 1024 * 1024;
/// The longest a `run_wait` waits in one request.
const WAIT_MOST_MS: u64 = 30_000;
/// The most variables a run is given.
const ENV_MOST: usize = 64;

/// The planted fault `run-queue-global`: every run of every session waits for this one lock.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// The server's runner sessions, by their pane.
#[derive(Default)]
pub(crate) struct Runners(Mutex<BTreeMap<String, Arc<Runner>>>);

impl Runners {
    /// The runner sessions' panes as JSON, for the next build of this server (see `Engine::adopt_handed_runners`).
    pub(crate) fn handover_state(&self) -> String {
        let panes: Vec<String> = self.0.lock().unwrap().keys().cloned().collect();
        serde_json::to_string(&panes).unwrap_or_default()
    }

    fn get(&self, pane: &str) -> Option<Arc<Runner>> {
        self.0.lock().unwrap().get(pane).cloned()
    }

    fn add(&self, runner: Arc<Runner>) {
        self.0.lock().unwrap().insert(runner.pane.clone(), runner);
    }

    fn remove(&self, pane: &str) {
        self.0.lock().unwrap().remove(pane);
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
    next: u64,
    ended: bool,
}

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
    /// Why it never started, or what went wrong.
    failed: Option<String>,
    /// Its exit status (128 + N for signal N), once it ended.
    exit: Option<i32>,
    duration_ms: u64,
}

impl Run {
    fn done(&self) -> bool {
        self.exit.is_some() || self.failed.is_some()
    }
}

impl Engine {
    /// `run_start`: queues `argv` in the runner session `session` (made first with `new` when there is none), in
    /// `cwd`, with `env` added to the server's environment. Answers at once with the run's id.
    pub(super) fn run_start(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["session", "new", "cwd", "argv", "env"])?;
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
        let runner = self.runner_for(name, new)?;
        let id = {
            let mut state = runner.state.lock().unwrap();
            if state.ended {
                return Err(error("not_found", format!("the runner session {name} has ended")));
            }
            state.next += 1;
            let id = format!("r{}", state.next);
            state.queue.push_back(Queued { id: id.clone(), argv, cwd, env });
            id
        };
        runner.changed.notify_all();
        Ok(json!({"run": id, "tab_id": runner.pane}))
    }

    /// `run_wait`: waits up to `timeout_ms` for run `run` of `session` (its latest when left out) to end, and answers
    /// with its state.
    pub(super) fn run_wait(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["session", "run", "timeout_ms"])?;
        let name = string(args, "session")?;
        let timeout = if args.get("timeout_ms").is_some() { number(args, "timeout_ms", 0, WAIT_MOST_MS)? } else { 0 };
        let wanted = args.get("run").map(|_| string(args, "run")).transpose()?.map(str::to_owned);
        let runner = self.runner_named(name)?;
        let deadline = Instant::now() + Duration::from_millis(timeout);
        let mut state = runner.state.lock().unwrap();
        let id = match wanted {
            Some(id) => id,
            None => latest(&state).ok_or_else(|| error("not_found", format!("no run in session {name}")))?,
        };
        loop {
            let queued = state.queue.iter().any(|q| q.id == id);
            let run = state.runs.iter().find(|r| r.id == id);
            if !queued && run.is_none() {
                return Err(error("not_found", format!("no run {id} in session {name}")));
            }
            if let Some(run) = run
                && run.done()
            {
                return Ok(json!({"run": id, "done": true, "exit_code": run.exit, "failed": run.failed}));
            }
            let now = Instant::now();
            if now >= deadline || self.0.1.stopping() {
                return Ok(json!({"run": id, "done": false, "queued": queued}));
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
        let runner = self.runner_named(name)?;
        let command = {
            let state = runner.state.lock().unwrap();
            let run =
                state.runs.iter().find(|r| r.id == id).ok_or_else(|| error("not_found", format!("no run {id}")))?;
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
        Ok(json!({
            "data": base64::engine::general_purpose::STANDARD.encode(&bytes),
            "offset": from,
            "start": start,
            "total": s.safe_total,
            "log_file": log_file,
        }))
    }

    /// The runner session `name` is, or a new one with `new`. A session that is not a runner is refused.
    fn runner_for(&self, name: &str, new: bool) -> Result<Arc<Runner>, CoreError> {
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
        if !new {
            return Err(error("not_found", format!("no session named {name}")));
        }
        match tab_name::clean(name) {
            Some(clean) if clean == name => {}
            _ => return Err(invalid(format!("{name} cannot be a session name"))),
        }
        let pane = self.add_tab(&mut s, 24, 80, false)?;
        s.workspace.groups.last_mut().expect("the group add_tab made").name = Some(name.to_owned());
        drop(s);
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(self.add_runner(pane))
    }

    /// Makes pane `pane` a runner and starts the thread that runs its queue.
    fn add_runner(&self, pane: String) -> Arc<Runner> {
        let runner =
            Arc::new(Runner { pane: pane.clone(), state: Mutex::new(RunnerState::default()), changed: Condvar::new() });
        self.0.1.runners.add(runner.clone());
        if let Some(logs) = self.0.1.logs.get() {
            logs.runner(&pane);
        }
        let engine = Arc::downgrade(&self.0);
        let serving = runner.clone();
        let _ = thread::Builder::new().name("runner".into()).spawn(move || serve(&engine, &serving));
        runner
    }

    /// The panes of the runner sessions, as JSON, for the next build of this server (`adopt_runners`). Runs still
    /// queued are not carried: their callers lose the server with this build and are told so.
    pub fn runners_handover_state(&self) -> String {
        self.0.1.runners.handover_state()
    }

    /// Makes runners again the runner sessions an earlier build handed over (kept by the handover's restore until the
    /// server has started).
    pub fn adopt_handed_runners(&self) {
        let handed = self.0.1.runners_handed.lock().unwrap().take();
        if let Some(state) = handed {
            self.adopt_runners(&state);
        }
    }

    /// Makes the panes an earlier build of this server ran as runner sessions runners again (its
    /// `runners_handover_state`). A pane that is gone is left out.
    pub fn adopt_runners(&self, state: &str) {
        let panes: Vec<String> = serde_json::from_str(state).unwrap_or_default();
        for pane in panes {
            if self.tab(&pane, true).is_ok() && self.0.1.runners.get(&pane).is_none() {
                self.add_runner(pane);
            }
        }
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

/// A runner session's thread: starts each queued run once the one before it has ended, and logs each.
fn serve(engine: &Weak<Inner>, runner: &Arc<Runner>) {
    loop {
        let job = {
            let mut state = runner.state.lock().unwrap();
            loop {
                if let Some(job) = state.queue.pop_front() {
                    // The run is in `runs` from the moment it leaves the queue, so a wait never finds it in neither.
                    state.runs.push_back(Run {
                        id: job.id.clone(),
                        command: None,
                        started: Instant::now(),
                        failed: None,
                        exit: None,
                        duration_ms: 0,
                    });
                    while state.runs.len() > KEEP_RUNS {
                        state.runs.pop_front();
                    }
                    break Some(job);
                }
                if state.ended {
                    break None;
                }
                state = runner.changed.wait_timeout(state, Duration::from_millis(500)).unwrap().0;
                let gone = engine.upgrade().is_none_or(|inner| {
                    let engine = Engine(inner);
                    engine.0.1.stopping() || engine.tab(&runner.pane, true).is_err()
                });
                if gone {
                    state.ended = true;
                }
            }
        };
        let Some(job) = job else {
            if let Some(inner) = engine.upgrade() {
                inner.1.runners.remove(&runner.pane);
            }
            runner.changed.notify_all();
            return;
        };
        let Some(inner) = engine.upgrade() else { return };
        run_one(&Engine(inner), runner, job);
    }
}

/// Starts one run, waits for its end and logs it.
fn run_one(engine: &Engine, runner: &Arc<Runner>, job: Queued) {
    let _one = crate::faults::run_queue_global().then(|| ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()));
    let started_unix_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    finish(runner, &job.id, |run| run.started = Instant::now());
    let started = engine.tab(&runner.pane, true).and_then(|tab| {
        let lease = engine.lease(&tab);
        let id = engine.start_command(
            &tab,
            &runner.pane,
            lease,
            true,
            Launch {
                argv: job.argv.clone(),
                cwd: &job.cwd,
                logo_first: false,
                appearance: None,
                env: job.env,
                owner: false,
            },
        )?;
        let mut commands = tab.commands.lock().unwrap();
        // A runner's pane keeps only its latest runs' commands, so it never meets the tab's command limit.
        let old: Vec<String> = commands.all.keys().filter(|key| **key != id).cloned().collect();
        for key in old.iter().take(old.len().saturating_sub(KEEP_RUNS)) {
            commands.all.remove(key);
        }
        commands.all.get(&id).cloned().ok_or_else(|| error("internal", "the run's command is gone"))
    });
    let command = match started {
        Ok(command) => command,
        Err(err) => {
            finish(runner, &job.id, |run| run.failed = Some(err.message.clone()));
            return;
        }
    };
    finish(runner, &job.id, |run| run.command = Some(command.clone()));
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
    let mut duration_ms = 0;
    finish(runner, &job.id, |run| {
        duration_ms = run.started.elapsed().as_millis() as u64;
        run.duration_ms = duration_ms;
        match exit {
            Some(code) => run.exit = Some(code),
            None => run.failed = Some("the run ended without a status (the server is stopping)".into()),
        }
    });
    if let Some(logs) = engine.0.1.logs.get() {
        let text = shown(&job.argv);
        // The record is masked, so it waits for the stored secrets; the next run waits with it.
        while engine.0.1.policy.ready().is_err_and(|e| e.code == "secrets_pending") {
            if engine.0.1.stopping() {
                return;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let command_text = engine.0.1.policy.text(&text, true).unwrap_or_default();
        let output = match command.masked() {
            Ok(s) => String::from_utf8_lossy(&s.safe.iter().copied().collect::<Vec<u8>>()).into_owned(),
            Err(why) => format!("[{}]", why.message),
        };
        logs.record(crate::logs::Record {
            pane: runner.pane.clone(),
            started_unix_ms,
            cwd: Some(job.cwd.display().to_string()),
            typed_by: "run".into(),
            command: command_text,
            output,
            end: match exit {
                Some(code) => crate::logs::End::Exit { code, duration_ms },
                None => crate::logs::End::Interrupted,
            },
        });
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
