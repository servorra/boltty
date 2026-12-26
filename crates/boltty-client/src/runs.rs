//! The commands `boltty-cli run` started that an update of the server would lose.
//!
//! A server from before the runs were part of its saved state neither hands them over nor refuses: the command that goes
//! would lose its result, its log record and its caller, and those that wait would never start. So the side that asks for
//! the update looks first, with `run_wait`, which those servers have. One without it has no runs.

use std::path::Path;

use boltty_api::Client;
use boltty_core::CoreError;
use serde_json::{Value, json};

/// The first state format that carries the runs.
const CARRIES_RUNS: u64 = 9;

/// One session's runs that have not ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Unfinished {
    running: usize,
    waiting: usize,
}

/// Why the server at `socket` should not be updated now: the runs an update would lose, by session. None when there are
/// none or the server hands them over. Err when it could not be asked. It asks over a connection of its own, since a
/// window's connection sees that window's tabs only. The planted fault `update-loses-old-runs` never looks.
pub fn lost_by_update(socket: &Path) -> Result<Option<String>, String> {
    let client = Client::connect_owner(socket).map_err(|error| unknown(&error.to_string()))?;
    let lost = lost_on(&client).map_err(|error| unknown(&error.message));
    client.disconnect();
    lost
}

fn unknown(why: &str) -> String {
    format!("Boltty could not see whether commands started by run have ended ({why}). Nothing changed. Try again.")
}

fn lost_on(client: &Client) -> Result<Option<String>, CoreError> {
    let hello = client.exchange(3, "hello", &json!({}))?;
    if hello["state_format"].as_u64().is_some_and(|format| format >= CARRIES_RUNS)
        || crate::faults::Faults::from_environment().is("update-loses-old-runs")
    {
        return Ok(None);
    }
    let sessions: Vec<(String, Unfinished)> = client
        .workspace_get()?
        .groups
        .iter()
        .filter_map(|group| {
            let pane = group.layout.leaves().into_iter().next()?;
            let ask = |run: Option<&str>| {
                let mut args = json!({"session": pane});
                if let Some(run) = run {
                    args["run"] = json!(run);
                }
                client.exchange(3, "run_wait", &args).ok()
            };
            let unfinished = unfinished(ask);
            (unfinished != Unfinished::default()).then(|| (group.name.clone().unwrap_or(pane), unfinished))
        })
        .collect();
    // A session that is not a runner answers with an error too; only a lost connection leaves the count open.
    if client.is_closed() {
        return Err(CoreError { code: "transport_error".into(), message: "Connection closed".into() });
    }
    Ok((!sessions.is_empty()).then(|| refusal(&sessions)))
}

/// What to add to [`lost_by_update`]'s reason: how `command` (a whole command line) goes ahead.
pub fn go_ahead(command: &str) -> String {
    format!(
        "To go ahead anyway: {command} --drop-runs. A command that runs goes on without its result and its log record; \
         those that wait never start."
    )
}

/// Counts one session's runs with `ask`, which gives `run_wait`'s answer for a run (the latest for None). Runs of a
/// session go one after another, so going back from the latest ends at the first that has left the queue.
fn unfinished(ask: impl Fn(Option<&str>) -> Option<Value>) -> Unfinished {
    let mut count = Unfinished::default();
    let Some(latest) = ask(None) else { return count };
    let mut run = latest["run"].as_str().map(str::to_owned);
    let mut answer = Some(latest);
    loop {
        match &answer {
            Some(state) if state["done"] == true => return count,
            Some(state) if state["queued"] == true => count.waiting += 1,
            Some(_) => {
                count.running = 1;
                return count;
            }
            // Another session's run, where all sessions share one count.
            None => {}
        }
        run = run.as_deref().and_then(before);
        let Some(run) = &run else { return count };
        answer = ask(Some(run));
    }
}

/// The id of the run queued before `run`: ids are `r` and a number that counts up, with an ending on some servers.
fn before(run: &str) -> Option<String> {
    let rest = run.strip_prefix('r')?;
    let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let number = rest[..digits].parse::<u64>().ok()?.checked_sub(1)?;
    (number > 0).then(|| format!("r{number}{}", &rest[digits..]))
}

/// The sentence for `sessions`, each with at least one unfinished run.
fn refusal(sessions: &[(String, Unfinished)]) -> String {
    let count: usize = sessions.iter().map(|(_, runs)| runs.running + runs.waiting).sum();
    let (commands, them) =
        if count == 1 { ("command started by run has", "it") } else { ("commands started by run have", "them") };
    let each: Vec<String> = sessions
        .iter()
        .map(|(name, runs)| {
            let states: Vec<String> = [(runs.running, "running"), (runs.waiting, "waiting")]
                .iter()
                .filter(|(count, _)| *count > 0)
                .map(|(count, state)| format!("{count} {state}"))
                .collect();
            format!("{name}: {}", states.join(", "))
        })
        .collect();
    format!(
        "{count} {commands} not ended ({}). Nothing changed. Wait for {them} or interrupt {them}, then try again.",
        each.join("; ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A session's `run_wait`: `runs` as (id, state), the latest last.
    fn server(runs: &[(&'static str, &'static str)]) -> impl Fn(Option<&str>) -> Option<Value> {
        let runs = runs.to_vec();
        move |asked| {
            let (id, state) = match asked {
                Some(id) => runs.iter().find(|(run, _)| *run == id)?,
                None => runs.last()?,
            };
            Some(json!({"run": id, "done": *state == "done", "queued": *state == "queued"}))
        }
    }

    #[test]
    fn unfinished_runs_are_counted_back_from_the_latest() {
        let count = |runs: &[(&'static str, &'static str)]| {
            let found = unfinished(server(runs));
            (found.running, found.waiting)
        };
        assert_eq!(count(&[]), (0, 0));
        assert_eq!(count(&[("r1", "done"), ("r2", "done")]), (0, 0));
        assert_eq!(count(&[("r1", "running")]), (1, 0));
        assert_eq!(count(&[("r8", "done"), ("r9", "running"), ("r10", "queued"), ("r11", "queued")]), (1, 2));
        // Between two runs none goes for a moment.
        assert_eq!(count(&[("r1", "done"), ("r2", "queued")]), (0, 1));
        // The numbers between are other sessions' runs.
        assert_eq!(count(&[("r2-ab", "running"), ("r5-ab", "queued")]), (1, 1));
    }

    #[test]
    fn the_reason_names_the_sessions() {
        let build = ("build".to_owned(), Unfinished { running: 1, waiting: 1 });
        let main = ("main".to_owned(), Unfinished { running: 1, waiting: 0 });
        assert_eq!(
            refusal(&[build, main.clone()]),
            "3 commands started by run have not ended (build: 1 running, 1 waiting; main: 1 running). Nothing changed. \
             Wait for them or interrupt them, then try again."
        );
        assert_eq!(
            refusal(&[main]),
            "1 command started by run has not ended (main: 1 running). Nothing changed. Wait for it or interrupt it, \
             then try again."
        );
    }
}
