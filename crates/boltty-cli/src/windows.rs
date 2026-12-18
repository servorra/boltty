//! `boltty-cli windows`: the session server's window groups.
//!
//! - `windows [--json]`: one row per window, open ones first, `ID  STATE  TITLE  N tabs` (`1 tab`); `--json` prints
//!   the server's `windows_list` answer as it is.
//! - `windows move SESSION ID|new`: moves the session's tab to window ID, or to a new window that waits for a window
//!   to open on it.
//! - `windows merge ID`: every other open window's tabs go to window ID.
//! - `windows end ID`: ends the shells of closed window ID, without asking (as `kill` does).
//!
//! Every error is one line starting with `boltty-cli: `. Exit status: 0 done, 1 refused or failed, 2 bad use.

use std::{path::PathBuf, process::ExitCode};

use boltty_api::Client;
use boltty_client::lifecycle::{NONE_RUNNING, running};
use serde_json::{Value, json};

/// Whether `id` may name a window (as the server checks it): 1 to 64 printable ASCII characters other than space
/// and `/`.
pub(crate) fn valid_window_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| (0x21..=0x7e).contains(&b) && b != b'/')
}

enum Problem {
    Usage(String),
    Failed(String),
}

/// Runs `boltty-cli windows ...`, given the arguments after `windows`.
pub fn run(args: &[String]) -> ExitCode {
    match run_inner(args) {
        Ok(code) => code,
        Err(Problem::Usage(message)) => {
            eprintln!("boltty-cli: {message}");
            ExitCode::from(2)
        }
        Err(Problem::Failed(message)) => {
            eprintln!("boltty-cli: {message}");
            ExitCode::FAILURE
        }
    }
}

/// A window id argument, checked.
fn window_id(id: &str) -> Result<&str, Problem> {
    if !valid_window_id(id) && !unchecked() {
        return Err(Problem::Usage(format!(
            "{id:?} is not a window id: 1 to 64 printable ASCII characters, no space or /"
        )));
    }
    Ok(id)
}

fn unchecked() -> bool {
    boltty_client::faults::Faults::from_environment().is("cli-windows-no-usage-check")
}

fn run_inner(args: &[String]) -> Result<ExitCode, Problem> {
    let mut socket: Option<PathBuf> = None;
    let mut json_out = false;
    let mut words: Vec<&str> = Vec::new();
    let mut items = args.iter();
    while let Some(item) = items.next() {
        match item.as_str() {
            "--socket" => {
                let path = items.next().ok_or_else(|| Problem::Usage("--socket needs a path".to_owned()))?;
                socket = Some(PathBuf::from(path));
            }
            "--json" => json_out = true,
            other if other.starts_with('-') && other.len() > 1 && other != "-" => {
                return Err(Problem::Usage(format!("unknown option {other}")));
            }
            other => words.push(other),
        }
    }
    let (verb, rest) = match words.split_first() {
        None => ("list", &[][..]),
        Some((first, rest)) => (*first, rest),
    };
    // The request this command sends, checked before anything is asked of the server.
    let request: (&str, Value) = match (verb, rest) {
        ("list", []) => ("windows_list", json!({})),
        ("move", [session, target]) => {
            let target = if *target == "new" { "new" } else { window_id(target)? };
            ("tab_move", json!({"session": session, "window": target}))
        }
        ("merge", [id]) => ("windows_merge", json!({"into": window_id(id)?})),
        ("end", [id]) => ("window_end", json!({"window": window_id(id)?})),
        ("move", _) if !unchecked() => return Err(Problem::Usage("windows move takes a session and a window id or new".to_owned())),
        ("merge" | "end", _) if !unchecked() => {
            return Err(Problem::Usage(format!("windows {verb} takes one window id")));
        }
        ("move", _) => ("tab_move", json!({"session": rest.first(), "window": rest.get(1)})),
        ("merge", _) => ("windows_merge", json!({"into": rest.first()})),
        ("end", _) => ("window_end", json!({"window": rest.first()})),
        _ => return Err(Problem::Usage(format!("unknown windows command {verb}: list, move, merge or end"))),
    };
    let socket = crate::server_socket(socket).map_err(Problem::Failed)?;
    let Some(server) = running(&socket).map_err(Problem::Failed)? else {
        if request.0 == "windows_list" {
            return Ok(ExitCode::SUCCESS);
        }
        return Err(Problem::Failed(NONE_RUNNING.to_owned()));
    };
    let client = &server.client;
    let ask = |op: &str, args: &Value| -> Result<Value, Problem> {
        client.exchange(3, op, args).map_err(|e| Problem::Failed(crate::sessions::said(&e)))
    };
    let (op, mut args) = request;
    if op == "tab_move" {
        // The session, as `kill` and `send` name it, is the tab to move.
        let session = args["session"].clone();
        let found = ask("session_get", &json!({"name": session}))?;
        args = json!({"tab_id": found["tab_id"], "window": args["window"]});
    }
    let answer = ask(op, &args)?;
    match op {
        "windows_list" if json_out => println!("{answer}"),
        "windows_list" => print_rows(&answer),
        "tab_move" => println!("Moved to window {}.", answer["window"].as_str().unwrap_or_default()),
        "windows_merge" => println!(
            "Merged {} windows into {}: {}.",
            answer["merged_windows"].as_u64().unwrap_or(0),
            answer["window"].as_str().unwrap_or_default(),
            tabs(answer["tabs"].as_u64().unwrap_or(0))
        ),
        _ => println!("Ended {}.", shells(answer["ended"].as_u64().unwrap_or(0))),
    }
    client_done(client);
    Ok(ExitCode::SUCCESS)
}

fn client_done(client: &Client) {
    client.disconnect();
}

/// "1 tab", "3 tabs".
fn tabs(count: u64) -> String {
    format!("{count} tab{}", if count == 1 { "" } else { "s" })
}

/// What `end` says it ended: "the shells of 1 tab", "the shells of 3 tabs".
fn shells(count: u64) -> String {
    format!("the shells of {}", tabs(count))
}

/// The rows of `windows`: id, state and title in aligned columns, then the tab count.
fn print_rows(answer: &Value) {
    let rows: Vec<(String, String, String, String)> = answer["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|window| {
            (
                window["id"].as_str().unwrap_or_default().to_owned(),
                window["state"].as_str().unwrap_or_default().to_owned(),
                window["title"].as_str().unwrap_or_default().to_owned(),
                tabs(window["tabs"].as_array().map_or(0, |t| t.len() as u64)),
            )
        })
        .collect();
    let width = |pick: fn(&(String, String, String, String)) -> usize| rows.iter().map(pick).max().unwrap_or(0);
    let (id_w, state_w, title_w) =
        (width(|r| r.0.chars().count()), width(|r| r.1.chars().count()), width(|r| r.2.chars().count()));
    for (id, state, title, count) in &rows {
        println!("{id:<id_w$}  {state:<state_w$}  {title:<title_w$}  {count}");
    }
}
