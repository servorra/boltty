//! `boltty-gpui hook ask`: the permission hook for agents that have no Agent Client Protocol (Marc, Y47 A). An agent
//! runs it from its own permission hook; it shows the question as a bar on the agent's pane and prints the answer.
//!
//! ```text
//! boltty-gpui hook ask --pane TAB_ID --text QUESTION [--options yes,no] [--timeout SECONDS]
//! ```
//!
//! It prints one word and a newline, and exits 0: `allow` after a click on "yes" (or "allow"), `deny` after a click
//! on "no" (or "deny"), and `ask` for everything else: no click before the timeout, another option, Post-AI mode, no
//! session server, or a refusal. `ask` leaves the question to the agent's own menu. It never prints `allow` without
//! a click, and it types nothing into the pane. The server is the one named by `BOLTTY_SOCKET`, which the session
//! server sets for every program it starts in a pane, else the default socket.

use std::process::ExitCode;

use serde_json::json;

use crate::control_record::Faults;

/// How long a question waits when `--timeout` is not given, and the longest it may wait.
const DEFAULT_TIMEOUT_SECONDS: u64 = 60;
const MAX_TIMEOUT_SECONDS: u64 = 600;

struct Ask {
    pane: String,
    text: String,
    options: Vec<String>,
    timeout: u64,
}

/// Runs `hook` with the arguments after it. Every outcome prints one word; the reason for `ask` goes to stderr.
pub fn run(args: &[String]) -> ExitCode {
    let word = match parse(args) {
        Ok(ask) => answer(&ask),
        Err(message) => {
            eprintln!("boltty-gpui hook: {message}");
            "ask"
        }
    };
    println!("{word}");
    ExitCode::SUCCESS
}

fn parse(args: &[String]) -> Result<Ask, String> {
    let mut args = args.iter();
    if args.next().map(String::as_str) != Some("ask") {
        return Err("usage: boltty-gpui hook ask --pane TAB_ID --text QUESTION [--options yes,no] [--timeout SECONDS]".into());
    }
    let (mut pane, mut text, mut options, mut timeout) =
        (None, None, "yes,no".to_owned(), DEFAULT_TIMEOUT_SECONDS);
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--pane" => pane = Some(value.clone()),
            "--text" => text = Some(value.clone()),
            "--options" => options = value.clone(),
            "--timeout" => {
                timeout = value
                    .parse()
                    .ok()
                    .filter(|seconds| (1..=MAX_TIMEOUT_SECONDS).contains(seconds))
                    .ok_or_else(|| {
                        format!("--timeout must be 1 to {MAX_TIMEOUT_SECONDS} seconds")
                    })?;
            }
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(Ask {
        pane: pane.ok_or("--pane is required")?,
        text: text.ok_or("--text is required")?,
        options: options
            .split(',')
            .map(|option| option.trim().to_lowercase())
            .collect(),
        timeout,
    })
}

/// The word for the person's answer: asks the session server and waits for its reply.
fn answer(ask: &Ask) -> &'static str {
    let socket = match std::env::var_os("BOLTTY_SOCKET").filter(|path| !path.is_empty()) {
        Some(path) => Ok(std::path::PathBuf::from(path)),
        None => boltty_core::platform::default_socket(),
    };
    let socket = match socket {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("boltty-gpui hook: no session server: {error}");
            return "ask";
        }
    };
    let client = match boltty_api::Client::connect_agent(&socket) {
        Ok(client) => client,
        Err(error) => {
            eprintln!("boltty-gpui hook: no session server: {error}");
            return "ask";
        }
    };
    let args = json!({"tab_id": ask.pane, "text": ask.text, "options": ask.options,
        "timeout_ms": ask.timeout * 1000});
    match client.exchange(4, "ask", &args) {
        Ok(reply) => match reply["answer"].as_str() {
            Some("yes" | "allow") => "allow",
            Some("no" | "deny") => "deny",
            Some(_) => "ask",
            // No click before the timeout. The planted fault `hook-default-allow` allows instead.
            None if Faults::from_environment().hook_default_allow() => "allow",
            None => "ask",
        },
        Err(error) => {
            eprintln!("boltty-gpui hook: {}", error.message);
            "ask"
        }
    }
}
