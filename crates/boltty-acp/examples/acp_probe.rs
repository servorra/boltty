//! Drives one agent session through `boltty_acp::Client` for the gates and prints what happened as one JSON object.
//!
//! Usage: acp_probe --agent JSON_ARRAY --cwd DIR --prompt TEXT [--answer OPTION_ID] [--answer-after-ms N]
//! [--cancel-after-ms N] [--timeout-ms N]
//!
//! It spawns the agent, prompts once, answers every permission request with `--answer` (after `--answer-after-ms`),
//! cancels after `--cancel-after-ms`, and waits until the turn ends, the agent stops or the timeout passes. The
//! output is `{"entries", "error", "cancel_called_at", "answer_result", "pending"}`; the exit status is 0 whatever
//! the agent did, 2 for bad arguments.
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use boltty_acp::Client;
use boltty_acp::transcript::{Entry, PermissionState, ToolStatus};
use serde_json::{Value, json};

struct Args {
    agent: Vec<String>,
    cwd: PathBuf,
    prompt: String,
    answer: Option<String>,
    answer_after: Duration,
    cancel_after: Option<Duration>,
    timeout: Duration,
}

fn parse() -> Result<Args, String> {
    let mut raw = std::env::args().skip(1);
    let (mut agent, mut cwd, mut prompt, mut answer) = (None, None, None, None);
    let (mut answer_after, mut cancel_after, mut timeout) = (0, None, 10_000);
    let millis = |value: Option<String>, name: &str| -> Result<u64, String> {
        value
            .and_then(|v| v.parse().ok())
            .ok_or(format!("{name} takes a number of milliseconds"))
    };
    while let Some(flag) = raw.next() {
        match flag.as_str() {
            "--agent" => {
                let text = raw.next().ok_or("--agent takes a JSON array")?;
                agent = Some(
                    serde_json::from_str::<Vec<String>>(&text)
                        .map_err(|e| format!("--agent: {e}"))?,
                );
            }
            "--cwd" => cwd = Some(PathBuf::from(raw.next().ok_or("--cwd takes a folder")?)),
            "--prompt" => prompt = Some(raw.next().ok_or("--prompt takes text")?),
            "--answer" => answer = Some(raw.next().ok_or("--answer takes an option id")?),
            "--answer-after-ms" => answer_after = millis(raw.next(), &flag)?,
            "--cancel-after-ms" => cancel_after = Some(millis(raw.next(), &flag)?),
            "--timeout-ms" => timeout = millis(raw.next(), &flag)?,
            _ => return Err(format!("unknown argument {flag}")),
        }
    }
    Ok(Args {
        agent: agent.ok_or("--agent is required")?,
        cwd: cwd.ok_or("--cwd is required")?,
        prompt: prompt.ok_or("--prompt is required")?,
        answer,
        answer_after: Duration::from_millis(answer_after),
        cancel_after: cancel_after.map(Duration::from_millis),
        timeout: Duration::from_millis(timeout),
    })
}

fn main() -> ExitCode {
    let args = match parse() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("acp_probe: {error}");
            return ExitCode::from(2);
        }
    };
    let report = match Client::spawn(&args.agent, &args.cwd) {
        Ok(client) => run(client, &args),
        Err(error) => json!({"entries": [], "error": format!("could not start the agent: {error}"),
            "cancel_called_at": null, "answer_result": null, "pending": 0}),
    };
    println!("{report}");
    ExitCode::SUCCESS
}

fn run(client: Client, args: &Args) -> Value {
    let started = Instant::now();
    let deadline = started + args.timeout;
    let mut cancel_called_at = None;
    let mut answer_result: Option<String> = None;
    // Permission requests seen, with when each is due an answer.
    let mut seen = HashSet::new();
    let mut due: Vec<(Instant, String)> = Vec::new();
    let mut generation = client.generation();
    let prompted = client.prompt(&args.prompt);
    let prompt_error = prompted.err();
    let sent_at = Instant::now();
    loop {
        let now = Instant::now();
        if let Some(after) = args.cancel_after
            && cancel_called_at.is_none()
            && now >= sent_at + after
        {
            cancel_called_at = Some(unix_now());
            client.cancel();
        }
        if let Some(option) = &args.answer {
            for entry in client.transcript() {
                if let Entry::Permission { id, .. } = entry
                    && seen.insert(id.clone())
                {
                    due.push((Instant::now() + args.answer_after, id));
                }
            }
            due.retain(|(when, id)| {
                if *when > now {
                    return true;
                }
                answer_result = Some(match client.answer(id, option) {
                    Ok(()) => "ok".to_owned(),
                    Err(error) => format!("error: {error}"),
                });
                false
            });
        }
        let ended = client.stopped() || !client.turn_running();
        let cancel_waiting = args.cancel_after.is_some() && cancel_called_at.is_none() && !ended;
        if (ended && due.is_empty() && !cancel_waiting) || now >= deadline {
            break;
        }
        let next = due
            .iter()
            .map(|(when, _)| *when)
            .min()
            .unwrap_or(deadline)
            .min(deadline);
        let wait = next
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(10));
        generation = client.wait_change(generation, wait);
    }
    let entries: Vec<Value> = client.transcript().iter().map(entry_json).collect();
    let error = client.error().or(prompt_error);
    let pending = client.pending();
    client.close();
    json!({
        "entries": entries,
        "error": error,
        "cancel_called_at": cancel_called_at,
        "answer_result": answer_result,
        "pending": pending,
    })
}

fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

fn status(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Pending => "pending",
        ToolStatus::InProgress => "running",
        ToolStatus::Completed => "done",
        ToolStatus::Failed => "failed",
    }
}

/// The serde name of a transcript enum value (`search`, `allow_once`, `end_turn`).
fn name(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn entry_json(entry: &Entry) -> Value {
    match entry {
        Entry::User { text } => json!({"kind": "user", "text": text}),
        Entry::Text { text } => json!({"kind": "text", "text": text}),
        Entry::Tool {
            id,
            tool,
            title,
            status: s,
            output,
        } => json!({"kind": "tool", "id": id, "tool_kind": name(tool),
            "title": title, "status": status(*s), "output": output}),
        Entry::Edit {
            id,
            title,
            status: s,
            path,
            added,
            removed,
            ..
        } => json!({"kind": "edit", "id": id,
            "title": title, "path": path, "added": added, "removed": removed, "status": status(*s)}),
        Entry::Permission {
            id, options, state, ..
        } => {
            let outcome = match state {
                PermissionState::Waiting => Value::Null,
                PermissionState::Answered { option } => json!(format!("selected:{option}")),
                PermissionState::Cancelled => json!("cancelled"),
                PermissionState::Withdrawn => json!("withdrawn"),
            };
            let options: Vec<Value> = options
                .iter()
                .map(|o| json!({"id": o.id, "name": o.label, "kind": name(o.kind)}))
                .collect();
            json!({"kind": "permission", "tool": id, "options": options, "outcome": outcome})
        }
        Entry::TurnEnd { stop_reason } => {
            json!({"kind": "turn_end", "stop_reason": name(stop_reason)})
        }
        Entry::Stopped { exit, .. } => {
            let text = exit.map_or("stopped".to_owned(), |code| {
                format!("stopped (exit {code})")
            });
            json!({"kind": "stopped", "text": text, "exit_code": exit})
        }
    }
}
