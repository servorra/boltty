//! `boltty-cli run`: runs a command in a runner session of the session server and waits for it, as a script would run
//! it itself: the command's output (masked) on standard output, and its exit status as this program's. A runner
//! session has no shell; each run is its pane's program in turn, so a window or `attach` can watch it.

use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

use base64::Engine as _;
use boltty_client::faults::Faults;
use serde_json::{Value, json};

use crate::sessions::{Arguments, Problem, connect, failed, said, usage};

/// What `boltty-cli run --help` prints, and what a mistake is answered with.
pub const USAGE: &str = "usage: boltty-cli run SESSION [--new] [-c DIR] [-t SECONDS] [--no-wait] -- COMMAND [ARG...]
       boltty-cli run SESSION [--new] [-c DIR] [-t SECONDS] [--no-wait] -   (a bash script on standard input)
       boltty-cli run --result SESSION
  --new: make SESSION a runner session first when there is none
  -c DIR: the folder it runs in (the current folder by default)
  -t SECONDS: stop waiting after 1 to 86400 s and exit 124; the command goes on
  --no-wait: queue it and return at once
  --result: wait for SESSION's latest run and print its output and status";

/// The longest script read from standard input.
const SCRIPT_MOST: usize = 1024 * 1024;
/// The most output printed.
const OUTPUT_MOST: usize = 8 * 1024 * 1024;
/// Room kept under `OUTPUT_MOST` for the line that says the output was cut.
const CUT_LINE_ROOM: usize = 4096;
/// One wait's longest step, below the client's 10 s deadline for one answer.
const WAIT_STEP: Duration = Duration::from_secs(8);
/// The variables a run takes from the caller; nothing else of the caller's environment reaches it.
const PASSED: [&str; 3] = ["PATH", "HOME", "LANG"];
/// The most bytes of output one page brings.
const PAGE: u64 = 1024 * 1024;

/// Runs `boltty-cli run` with the arguments after `run`.
pub fn run(args: &[String]) -> ExitCode {
    match run_inner(args) {
        Ok(code) => code,
        Err(Problem::Usage(text)) => {
            eprintln!("boltty-cli: {text}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Problem::Failed(text)) => {
            eprintln!("boltty-cli: {text}");
            ExitCode::FAILURE
        }
        Err(Problem::InPane(_)) => {
            eprintln!(
                "boltty-cli: permission_denied: run needs the session server's owner; a program in one of its panes \
                 may not run commands there"
            );
            ExitCode::FAILURE
        }
    }
}

fn run_inner(args: &[String]) -> Result<ExitCode, Problem> {
    let faults = Faults::from_environment();
    let parsed = Arguments::parse(args, &["--new", "--no-wait", "--result"], &["-c", "-t"], None)?;
    let result_only = parsed.flag("--result");
    let Some(session) = parsed.words.first().cloned() else {
        return Err(usage("say which session: boltty-cli run SESSION ..."));
    };
    if result_only {
        if parsed.words.len() != 1 || !parsed.command.is_empty() {
            return Err(usage("--result takes a session name and nothing else"));
        }
        let client = connect(&parsed.socket()?, false)?.ok_or_else(|| failed(format!("no session named {session}")))?;
        let run = wait(&client, &session, None, None)?.ok_or_else(|| failed("the run did not end"))?;
        return finished(&client, &session, &run, &faults);
    }
    let timeout = match parsed.value("-t") {
        None => None,
        Some(text) => Some(
            text.parse::<u64>()
                .ok()
                .filter(|s| (1..=86_400).contains(s))
                .ok_or_else(|| usage("-t takes a whole number of seconds from 1 to 86400"))?,
        ),
    };
    let cwd = match parsed.value("-c") {
        Some(dir) => std::path::absolute(dir).map_err(|e| usage(format!("-c {dir}: {e}")))?,
        None => std::env::current_dir().map_err(|e| failed(format!("reading the current folder: {e}")))?,
    };
    if !cwd.is_dir() {
        return Err(usage(format!("-c {}: not a folder", cwd.display())));
    }
    let argv = match (&parsed.words[1..], parsed.command.is_empty()) {
        ([dash], true) if dash == "-" => script_argv(&faults)?,
        ([], false) => parsed.command.clone(),
        ([], true) => return Err(usage("say what to run: -- COMMAND [ARG...], or - for a script on standard input")),
        _ => return Err(usage(format!("unexpected {}; put the command after --", parsed.words[1]))),
    };
    let client = connect(&parsed.socket()?, parsed.flag("--new"))?
        .ok_or_else(|| failed(format!("no session named {session}")))?;
    let started = client
        .exchange(3, "run_start", &json!({
            "session": session, "new": parsed.flag("--new"), "cwd": path_text(&cwd)?, "argv": argv, "env": environment(&faults),
        }))
        .map_err(|error| match error.code.as_str() {
            "not_runner" | "invalid_request" => usage(said(&error)),
            _ => failed(said(&error)),
        })?;
    let run_id = started["run"].as_str().unwrap_or_default().to_owned();
    if parsed.flag("--no-wait") {
        return Ok(ExitCode::SUCCESS);
    }
    let deadline = timeout.map(|seconds| Instant::now() + Duration::from_secs(seconds));
    match wait(&client, &session, Some(&run_id), deadline)? {
        Some(run) => finished(&client, &session, &run, &faults),
        None => {
            let seconds = timeout.unwrap_or_default();
            println!("[still running after {seconds} s; boltty-cli run --result {session}]");
            // The planted fault `run-timeout-kills` ends the run with the wait.
            if faults.is("run-timeout-kills")
                && let Some(tab) = started["tab_id"].as_str()
            {
                let _ = client.request("close_tab", &json!({"tab_id": tab}), true);
            }
            Ok(ExitCode::from(124))
        }
    }
}

/// `bash -c SCRIPT` for the script on standard input, with no keyboard (standard input from /dev/null). The planted
/// fault `run-has-stdin` runs it with `sh` and leaves standard input as it is.
fn script_argv(faults: &Faults) -> Result<Vec<String>, Problem> {
    let mut script = Vec::new();
    io::stdin()
        .take(SCRIPT_MOST as u64 + 1)
        .read_to_end(&mut script)
        .map_err(|e| failed(format!("reading the script on standard input: {e}")))?;
    if script.len() > SCRIPT_MOST && !faults.is("run-env-leaked") {
        return Err(usage("the script on standard input is over 1 MiB"));
    }
    let script = String::from_utf8(script).map_err(|_| usage("the script on standard input is not UTF-8"))?;
    if script.contains('\0') {
        return Err(usage("the script on standard input holds a NUL byte"));
    }
    Ok(if faults.is("run-has-stdin") {
        vec!["sh".into(), "-c".into(), script]
    } else {
        vec!["bash".into(), "-c".into(), format!("exec </dev/null\n{script}")]
    })
}

/// The caller's PATH, HOME and LANG, the only variables a run takes from it. The planted fault `run-env-leaked`
/// passes the caller's whole environment (as much as the server takes).
fn environment(faults: &Faults) -> Value {
    let mut env = serde_json::Map::new();
    if faults.is("run-env-leaked") {
        for (key, value) in std::env::vars().take(64) {
            env.insert(key, json!(value));
        }
        return Value::Object(env);
    }
    for key in PASSED {
        if let Ok(value) = std::env::var(key) {
            env.insert(key.to_owned(), json!(value));
        }
    }
    Value::Object(env)
}

fn path_text(path: &Path) -> Result<&str, Problem> {
    path.to_str().ok_or_else(|| usage(format!("{}: the folder's name is not UTF-8", path.display())))
}

/// Waits for run `run` of `session` (its latest when None) to end, until `deadline` when there is one. None when the
/// deadline came first.
fn wait(
    client: &boltty_api::Client,
    session: &str,
    run: Option<&str>,
    deadline: Option<Instant>,
) -> Result<Option<Value>, Problem> {
    loop {
        let step = deadline.map_or(WAIT_STEP, |d| d.saturating_duration_since(Instant::now()).min(WAIT_STEP));
        let mut args = json!({"session": session, "timeout_ms": step.as_millis() as u64});
        if let Some(run) = run {
            args["run"] = json!(run);
        }
        let state = client.exchange(3, "run_wait", &args).map_err(|e| failed(said(&e)))?;
        if state["done"] == true {
            return Ok(Some(state));
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return Ok(None);
        }
    }
}

/// Prints a finished run's output and answers with its exit status.
fn finished(client: &boltty_api::Client, session: &str, run: &Value, faults: &Faults) -> Result<ExitCode, Problem> {
    if let Some(why) = run["failed"].as_str() {
        return Err(failed(format!("the run did not start: {why}")));
    }
    let id = run["run"].as_str().unwrap_or_default();
    let mut output = Vec::new();
    let mut offset = 0u64;
    let mut total;
    let mut log_file = None;
    loop {
        let page = client
            .exchange(3, "run_output", &json!({"session": session, "run": id, "offset": offset, "limit": PAGE}))
            .map_err(|e| failed(said(&e)))?;
        total = page["total"].as_u64().unwrap_or(0);
        log_file = page["log_file"].as_str().map(PathBuf::from).or(log_file);
        let data = base64::engine::general_purpose::STANDARD
            .decode(page["data"].as_str().unwrap_or_default())
            .map_err(|_| failed("the server sent output that is not base64"))?;
        let from = page["offset"].as_u64().unwrap_or(offset);
        if data.is_empty() {
            break;
        }
        offset = from + data.len() as u64;
        output.extend(data);
        if offset >= total {
            break;
        }
    }
    // The pane's terminal turns each line feed into CR LF; the caller gets the line ends the program wrote.
    let output = crlf_to_lf(&output);
    let shown_most = OUTPUT_MOST - CUT_LINE_ROOM;
    let cut = !faults.is("run-env-leaked") && (total as usize > shown_most || output.len() > shown_most);
    let mut stdout = io::stdout().lock();
    if cut {
        let keep = output.len().min(shown_most);
        let _ = stdout.write_all(&output[output.len() - keep..]);
        let place = log_file.map_or_else(|| "no file: logging is off".to_owned(), |path| path.display().to_string());
        let _ = write!(stdout, "\n[output cut at 8 MiB; the whole of it is in {place}]\n");
    } else {
        let _ = stdout.write_all(&output);
    }
    let _ = stdout.flush();
    let code = run["exit_code"].as_i64().unwrap_or(1);
    // The planted fault `run-exit-lost` answers 0 whatever the command's status.
    if faults.is("run-exit-lost") {
        return Ok(ExitCode::SUCCESS);
    }
    Ok(ExitCode::from(u8::try_from(code).unwrap_or(1)))
}

/// `bytes` with every CR LF as LF.
fn crlf_to_lf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut iter = bytes.iter().peekable();
    while let Some(&byte) = iter.next() {
        if byte == b'\r' && iter.peek() == Some(&&b'\n') {
            continue;
        }
        out.push(byte);
    }
    out
}
