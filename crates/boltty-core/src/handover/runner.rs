//! Handing the runner sessions to a newer build of the server; see `crate::handover`.
//!
//! Which panes are runner sessions stands near the start of the state, as JSON (from version 6 on). Their runs, their
//! queues and the callers' keys follow at its end (from version 9 on). A run names its command, which its pane carries
//! with its output and exit status. Queued commands can hold secrets in their variables, so like the rest of the state
//! they are only ever in memory.

use super::{Arc, BTreeMap, Door, Engine, KEEP_RUNS, KEYS_KEPT, Keyed, Queued, Run, Runner, RunnerState};
use crate::handover::{
    Reader, Result, Writer, error, restore_ago, restore_string_opt, save_ago, save_string_opt,
};

/// What an earlier build handed over, kept from reading the state until the server has started its logs.
#[derive(Default)]
pub(crate) struct HandedRunners {
    /// The runner sessions' panes.
    panes: Vec<String>,
    runs: BTreeMap<String, HandedRuns>,
    keys: Vec<Keyed>,
}

/// One session's runs and queue.
struct HandedRuns {
    queue: Vec<Queued>,
    /// Each run, with the id of its command.
    runs: Vec<(Run, Option<String>)>,
}

/// The runner sessions' part of a state being saved.
pub(crate) struct SavedRunners {
    /// The panes as JSON.
    pub(crate) panes: String,
    /// The bytes of the runs, the queues and the keys.
    pub(crate) runs: Vec<u8>,
}

fn save_run(w: &mut Writer, run: &Run) {
    let Run { id, command, started, started_unix_ms, line, cwd, recorded, failed, exit, duration_ms, asked: _ } = run;
    w.str(id);
    save_string_opt(w, command.as_ref().map(|command| command.id.as_str()));
    save_ago(w, *started);
    w.u64(started_unix_ms.cast_unsigned());
    w.str(line);
    w.str(cwd);
    w.bool(*recorded && !crate::faults::run_record_twice());
    save_string_opt(w, failed.as_deref());
    w.option(*exit, Writer::i32);
    w.u64(*duration_ms);
}

fn restore_run(r: &mut Reader<'_>) -> Result<(Run, Option<String>)> {
    let id = r.string()?;
    let command = restore_string_opt(r)?;
    let run = Run {
        id,
        command: None,
        started: restore_ago(r)?,
        started_unix_ms: r.u64()?.cast_signed(),
        line: r.string()?,
        cwd: r.string()?,
        recorded: r.bool()?,
        failed: restore_string_opt(r)?,
        exit: r.option(Reader::i32)?,
        duration_ms: r.u64()?,
        asked: None,
    };
    Ok((run, command))
}

fn save_queued(w: &mut Writer, queued: &Queued) {
    let Queued { id, argv, cwd, env } = queued;
    w.str(id);
    w.seq(argv.iter(), |w, word| w.str(word));
    w.str(&cwd.to_string_lossy());
    w.seq(env.iter(), |w, (key, value)| {
        w.str(key);
        w.str(value);
    });
}

fn restore_queued(r: &mut Reader<'_>) -> Result<Queued> {
    Ok(Queued {
        id: r.string()?,
        argv: r.seq(1, Reader::string)?,
        cwd: r.string()?.into(),
        env: r.seq(2, |r| Ok((r.string()?, r.string()?)))?,
    })
}

impl HandedRunners {
    /// The panes a state names, as its JSON text says; an empty one names none.
    pub(crate) fn of_panes(json: &str) -> Self {
        Self { panes: serde_json::from_str(json).unwrap_or_default(), ..Self::default() }
    }

    /// The runner sessions' panes.
    pub(crate) fn panes(&self) -> &[String] {
        &self.panes
    }

    /// Reads the runs, the queues and the keys.
    pub(crate) fn restore_runs(&mut self, r: &mut Reader<'_>) -> Result<()> {
        let sessions = r.seq(3, |r| {
            let pane = r.string()?;
            Ok((pane, HandedRuns { queue: r.seq(4, restore_queued)?, runs: r.seq(10, restore_run)? }))
        })?;
        if sessions.iter().any(|(_, handed)| handed.runs.len() > KEEP_RUNS) {
            return Err(error("a session has too many runs"));
        }
        self.runs = sessions.into_iter().collect();
        self.keys = r.seq(3, |r| Ok(Keyed { key: r.string()?, run: r.string()?, pane: r.string()? }))?;
        if self.keys.len() > KEYS_KEPT {
            return Err(error("too many keys of runs"));
        }
        Ok(())
    }
}

impl Engine {
    /// The runner sessions for the next build. Taken once no run starts or is recorded any more (`hold_runs`): a run that
    /// ends from here on has its status in its command, and the new build finds it there.
    pub(crate) fn save_runners(&self) -> SavedRunners {
        let runners = &self.0.1.runners;
        let all: Vec<Arc<Runner>> = runners.all();
        let panes: Vec<&str> = all.iter().map(|runner| runner.pane.as_str()).collect();
        let panes = serde_json::to_string(&panes).unwrap_or_default();
        let Door { held: _, taken: _, starting: _, keys } = &*runners.door.lock().unwrap();
        let mut w = Writer::new();
        w.seq(all.iter(), |w, runner| {
            let state = runner.state.lock().unwrap();
            let RunnerState { queue, runs, ended: _ } = &*state;
            let queue = queue.iter().filter(|_| !crate::faults::runs_queue_dropped()).collect::<Vec<_>>();
            w.str(&runner.pane);
            w.seq(queue.into_iter(), save_queued);
            w.seq(runs.iter(), save_run);
        });
        w.seq(keys.iter(), |w, Keyed { key, run, pane }| {
            w.str(key);
            w.str(run);
            w.str(pane);
        });
        SavedRunners { panes, runs: w.into_bytes() }
    }

    /// Makes runners again the runner sessions an earlier build handed over, each with its queue and its runs: the one
    /// that goes is followed to its end. A pane that is gone is left out. Called once the server's logs have started.
    pub fn adopt_handed_runners(&self) {
        let handed = self.0.1.runners_handed.lock().unwrap().take();
        let Some(HandedRunners { panes, mut runs, keys }) = handed else { return };
        self.0.1.runners.door.lock().unwrap().keys = keys.into();
        for pane in panes {
            let Ok(tab) = self.tab(&pane, true) else { continue };
            if self.0.1.runners.get(&pane).is_some() {
                continue;
            }
            let mut state = RunnerState::default();
            if let Some(HandedRuns { queue, runs }) = runs.remove(&pane) {
                state.queue = queue.into();
                let commands = tab.commands.lock().unwrap();
                for (mut run, command) in runs {
                    run.command = command.and_then(|id| commands.all.get(&id).cloned());
                    if run.command.is_none() && !run.done() {
                        run.failed = Some("the run's command is gone".into());
                        run.recorded = true;
                    }
                    state.runs.push_back(run);
                }
            }
            self.add_runner_with(pane, state);
        }
    }

    /// For the handover sample: makes `pane` a runner session with a run that ended and one that waits, and a key.
    #[cfg(test)]
    pub(crate) fn handover_sample_runs(&self, pane: &str) {
        let run = Run {
            id: "r1-sample".into(),
            command: None,
            started: std::time::Instant::now(),
            started_unix_ms: 1_767_225_600_000,
            line: "true".into(),
            cwd: "/".into(),
            recorded: true,
            failed: None,
            exit: Some(3),
            duration_ms: 20,
            asked: None,
        };
        let queued = Queued {
            id: "r2-sample".into(),
            argv: vec!["echo".into(), "sample run".into()],
            cwd: "/".into(),
            env: vec![("SAMPLE".into(), "1".into())],
        };
        let state = RunnerState { queue: [queued].into(), runs: [run].into(), ended: false };
        // Without its thread, which would run the queue.
        let runner = Runner { pane: pane.into(), state: state.into(), changed: std::sync::Condvar::new() };
        self.0.1.runners.add(Arc::new(runner));
        let mut door = self.0.1.runners.door.lock().unwrap();
        door.held = Some(super::Update::Keeps);
        door.keys.push_back(Keyed { key: "sample-key".into(), run: "r2-sample".into(), pane: pane.into() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn start(engine: &Engine, script: &str, key: &str) -> Value {
        let args = json!({"session": "job", "new": true, "cwd": "/", "argv": ["sh", "-c", script], "key": key});
        engine.owner_request("run_start", &args).unwrap()
    }

    fn end(engine: &Engine, run: &Value) -> (Value, String) {
        let state = engine.owner_request("run_wait", &json!({"session": "job", "run": run["run"], "timeout_ms": 10_000})).unwrap();
        let args = json!({"session": "job", "run": run["run"], "offset": 0, "limit": 1024});
        let page = engine.owner_request("run_output", &args).unwrap();
        (state["exit_code"].clone(), page["total"].to_string())
    }

    #[test]
    fn runs_go_on_in_the_next_build() {
        let old = Engine::new();
        let ended = start(&old, "printf one; exit 4", "k1");
        assert_eq!(end(&old, &ended), (json!(4), "3".into()));
        let going = start(&old, "printf ab; sleep 1; printf cd; exit 5", "k2");
        let waiting = start(&old, "printf three; exit 6", "k3");
        while old.owner_request("run_wait", &json!({"session": "job", "run": going["run"]})).unwrap()["queued"] == true {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        old.hold_runs(false).unwrap();
        let refused = old.owner_request("run_start", &json!({"session": "job", "cwd": "/", "argv": ["true"]})).unwrap_err();
        assert_eq!(refused.code, "server_updating");
        let (state, mut fds) = old.handover_save().unwrap().for_exec();
        drop(old);

        let new = Engine::handover_restore(&mut Reader::new(&state), &mut fds).unwrap();
        new.adopt_handed_runners();
        // A key from before the update still names its run.
        assert_eq!(start(&new, "exit 9", "k3"), waiting);
        assert_eq!(end(&new, &ended), (json!(4), "3".into()));
        assert_eq!(end(&new, &going), (json!(5), "4".into()));
        assert_eq!(end(&new, &waiting), (json!(6), "5".into()));
        new.shutdown();
    }

    #[test]
    fn a_record_that_waits_for_the_secrets_is_left_to_the_next_build() {
        let recorded = |engine: &Engine, pane: &str| {
            engine.0.1.runners.get(pane).unwrap().state.lock().unwrap().runs.iter().map(|run| run.recorded).collect::<Vec<_>>()
        };
        let old = Engine::new();
        old.0.1.policy.hold();
        let run = start(&old, "exit 4", "k1");
        let pane = run["tab_id"].as_str().unwrap();
        let args = json!({"session": "job", "run": run["run"], "timeout_ms": 10_000});
        assert_eq!(old.owner_request("run_wait", &args).unwrap()["exit_code"], 4);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(recorded(&old, pane), [false]);
        let asked = std::time::Instant::now();
        old.0.1.runners.get(pane).unwrap().state.lock().unwrap().runs[0].asked = None;
        old.hold_runs(false).unwrap();
        assert!(asked.elapsed() < std::time::Duration::from_millis(100));
        let (state, mut fds) = old.handover_save().unwrap().for_exec();
        drop(old);

        let new = Engine::handover_restore(&mut Reader::new(&state), &mut fds).unwrap();
        new.adopt_handed_runners();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(recorded(&new, pane), [false]);
        assert!(new.0.1.policy.release());
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(recorded(&new, pane), [true]);
        new.shutdown();
    }

    #[test]
    fn an_update_that_does_not_happen_leaves_the_queue_going() {
        let engine = Engine::new();
        let going = start(&engine, "sleep 0.3; exit 1", "k1");
        let waiting = start(&engine, "exit 2", "k2");
        engine.hold_runs(false).unwrap();
        engine.handover_save().unwrap().resume();
        std::thread::sleep(std::time::Duration::from_millis(600));
        let state = engine.owner_request("run_wait", &json!({"session": "job", "run": waiting["run"]})).unwrap();
        assert_eq!(state["queued"], true);
        engine.release_runs();
        assert_eq!(end(&engine, &going).0, json!(1));
        assert_eq!(end(&engine, &waiting).0, json!(2));
        engine.shutdown();
    }
}
