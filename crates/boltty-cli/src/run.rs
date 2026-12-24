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

use crate::sessions::{Arguments, Problem, connect, failed, said, size, usage};

/// What `boltty-cli run --help` prints, and what a mistake is answered with.
pub const USAGE: &str = "usage: boltty-cli run SESSION [--new [--size WxH]] [--tty] [-c DIR] [-t SECONDS] [--no-wait] -- COMMAND [ARG...]
       boltty-cli run SESSION [--new [--size WxH]] [--tty] [-c DIR] [-t SECONDS] [--no-wait] -   (a bash script on standard input)
       boltty-cli run --result SESSION [ID]
  --new: make SESSION a runner session first when there is none
  --size WxH: make it W columns wide and H rows high (80x24 without it); a session that exists keeps its size
  --tty: keep the full terminal (TERM=xterm-256color, the program's own pager); by default a run gets TERM=dumb and
         PAGER, GIT_PAGER, MANPAGER, SYSTEMD_PAGER and GH_PAGER set to cat, so nothing waits in a pager
  -c DIR: the folder it runs in (the current folder by default)
  -t SECONDS: stop waiting after 1 to 86400 s and exit 124; the command goes on
  --no-wait: queue it and return at once
  --result: wait for run ID of SESSION, or its latest run, and print its output and status
With --no-wait, and when -t gives up, the run's ID is printed on standard error.";

/// The longest script read from standard input.
const SCRIPT_MOST: usize = 1024 * 1024;
/// The most output printed.
const OUTPUT_MOST: usize = 8 * 1024 * 1024;
/// Room kept under `OUTPUT_MOST` for the line that says the output was cut.
const CUT_LINE_ROOM: usize = 4096;
/// One wait's longest step, below the client's 10 s deadline for one answer.
const WAIT_STEP: Duration = Duration::from_secs(8);
/// How long a run that came while the server was being updated keeps asking the new build.
const UPDATE_WAIT: Duration = Duration::from_secs(10);
/// How long a run keeps trying to reach a server that is there and closes the connection, as one does at the moment the
/// new build replaces it. Nothing has been asked of it yet.
const REACH_WAIT: Duration = Duration::from_secs(1);
/// The variables a run takes from the caller; nothing else of the caller's environment reaches it.
const PASSED: [&str; 3] = ["PATH", "HOME", "LANG"];
/// The pager variables a run gets as `cat` unless `--tty` is given: a run has no keyboard, so a pager would wait for
/// keys that never come.
const PAGERS: [&str; 5] = ["PAGER", "GIT_PAGER", "MANPAGER", "SYSTEMD_PAGER", "GH_PAGER"];
/// The longest last line the `-t` note shows, in characters.
const LAST_LINE_MOST: usize = 200;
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
    let parsed = Arguments::parse(args, &["--new", "--no-wait", "--result", "--tty"], &["-c", "-t", "--size"], None)?;
    let size = size(&parsed)?;
    let result_only = parsed.flag("--result");
    let Some(session) = parsed.words.first().cloned() else {
        return Err(usage("say which session: boltty-cli run SESSION ..."));
    };
    if result_only {
        if parsed.words.len() > 2 || !parsed.command.is_empty() {
            return Err(usage("--result takes a session name, a run's id if you want that run, and nothing else"));
        }
        if parsed.words.get(1).is_some_and(|id| !is_run_id(id)) {
            return Err(usage("that is not a run's id: run --no-wait prints one"));
        }
        // The planted fault `run-result-latest` gives the latest run whichever was asked for.
        let id = parsed.words.get(1).map(String::as_str).filter(|_| !faults.is("run-result-latest"));
        let client = connect(&parsed.socket()?, false)?.ok_or_else(|| failed(format!("no session named {session}")))?;
        let run = wait(&client, &session, id, None)?.ok_or_else(|| failed("the run did not end"))?;
        return finished(&client, &session, &run, &faults);
    }
    if parsed.value("--size").is_some() && !parsed.flag("--new") {
        return Err(usage("--size goes with --new, which makes the session"));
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
    let mut request = json!({
        "session": session, "new": parsed.flag("--new"), "cwd": path_text(&cwd)?, "argv": argv,
        "env": environment(&faults, parsed.flag("--tty")),
    });
    if let Some((rows, cols)) = size {
        request["rows"] = json!(rows);
        request["cols"] = json!(cols);
    }
    let (client, started) = start(&parsed.socket()?, &session, &request)?;
    let run_id = started["run"].as_str().unwrap_or_default().to_owned();
    // From here on the session goes by its pane, whose id a rename does not change. The planted fault
    // `run-wait-by-name` goes on asking by its name.
    let pane = started["tab_id"].as_str().filter(|_| !faults.is("run-wait-by-name")).unwrap_or(&session);
    let say_id = || {
        if !faults.is("run-id-not-printed") {
            eprintln!("{run_id}");
        }
    };
    if parsed.flag("--no-wait") {
        say_id();
        return Ok(ExitCode::SUCCESS);
    }
    let deadline = timeout.map(|seconds| Instant::now() + Duration::from_secs(seconds));
    match wait(&client, pane, Some(&run_id), deadline)? {
        Some(run) => finished(&client, pane, &run, &faults),
        None => {
            let seconds = timeout.unwrap_or_default();
            // The run's last line of output so far, so the caller sees where it is (none when it printed nothing).
            // The planted fault `run-note-no-last-line` prints the note without it, as before.
            let shown = if faults.is("run-note-no-last-line") { None } else { last_line(&client, pane, &run_id) };
            match shown {
                Some(line) => println!("[still running after {seconds} s; last line: {line}; boltty-cli run --result {session}]"),
                None => println!("[still running after {seconds} s; boltty-cli run --result {session}]"),
            }
            say_id();
            // The planted fault `run-timeout-kills` ends the run with the wait.
            if faults.is("run-timeout-kills") {
                let _ = client.request("close_tab", &json!({"tab_id": pane}), true);
            }
            Ok(ExitCode::from(124))
        }
    }
}

/// Queues the run `request` on the server at `socket`, giving the connection and the server's answer. A server that is
/// being updated starts nothing and says so: the run is asked for again until the new build takes it.
fn start(socket: &Path, session: &str, request: &Value) -> Result<(boltty_api::Client, Value), Problem> {
    let mut deadline = Instant::now() + REACH_WAIT;
    let mut refused = false;
    loop {
        let problem = match connect(socket, request["new"] == true) {
            Ok(None) => return Err(failed(format!("no session named {session}"))),
            Ok(Some(client)) => match client.exchange(3, "run_start", request) {
                Ok(started) => return Ok((client, started)),
                Err(error) if error.code == "server_updating" => {
                    if !refused {
                        refused = true;
                        deadline = Instant::now() + UPDATE_WAIT;
                    }
                    failed(said(&error))
                }
                Err(error) if request.get("rows").is_some() && error.message.contains("unknown field") => {
                    return Err(failed(
                        "this session server is older than --size for run; update it, or leave --size out",
                    ));
                }
                Err(error) if matches!(error.code.as_str(), "not_runner" | "invalid_request") => {
                    return Err(usage(said(&error)));
                }
                Err(error) => return Err(failed(said(&error))),
            },
            Err(problem @ Problem::Failed(_)) => problem,
            Err(problem) => return Err(problem),
        };
        if Instant::now() >= deadline {
            return Err(problem);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whether `text` can be a run's id, so that nothing else (escape codes) comes back in an error line.
fn is_run_id(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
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

/// The caller's PATH, HOME and LANG, the only variables a run takes from it, and unless `tty` TERM=dumb and the pager
/// variables set to `cat` (the run's TERM then overrides the pane's). The planted fault `run-env-leaked` passes the
/// caller's whole environment (as much as the server takes); `run-keeps-pager` leaves out TERM and the pagers, as
/// before; `run-tty-ignored` sets them even with `--tty`.
fn environment(faults: &Faults, tty: bool) -> Value {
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
    let plain = (!tty || faults.is("run-tty-ignored")) && !faults.is("run-keeps-pager");
    if plain {
        for key in PAGERS {
            env.insert(key.to_owned(), json!("cat"));
        }
        env.insert("TERM".to_owned(), json!("dumb"));
    }
    Value::Object(env)
}

/// The last line run `run` of `session` printed so far, as plain text: escape sequences and control characters left
/// out, at most [`LAST_LINE_MOST`] characters (the end kept). None when it printed no visible line yet or the server
/// does not say.
fn last_line(client: &boltty_api::Client, session: &str, run: &str) -> Option<String> {
    let ask = |offset: u64, limit: u64| {
        client.exchange(3, "run_output", &json!({"session": session, "run": run, "offset": offset, "limit": limit})).ok()
    };
    let total = ask(0, 1)?["total"].as_u64()?;
    let page = ask(total.saturating_sub(8192), 8192)?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(page["data"].as_str()?).ok()?;
    let text = strip_escapes(&String::from_utf8_lossy(&bytes));
    let line = text.lines().map(str::trim).rfind(|line| !line.is_empty())?;
    let kept: Vec<char> = line.chars().collect();
    let start = kept.len().saturating_sub(LAST_LINE_MOST);
    Some(kept[start..].iter().collect())
}

/// `text` as a terminal would leave its lines: ANSI escape sequences (CSI, OSC and two-byte escapes) and other control
/// characters left out, a carriage return going back to the line's first column so what follows overwrites it in
/// place, and an erase to the end of the line (`ESC [ K`) cutting the line at the cursor.
fn strip_escapes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut line: Vec<char> = Vec::new();
    let mut column = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    let mut last = None;
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            last = Some(next);
                            break;
                        }
                    }
                    if last == Some('K') {
                        line.truncate(column);
                    }
                }
                Some(']') => {
                    while let Some(next) = chars.next() {
                        if next == '\u{7}' || (next == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' => column = 0,
            '\n' => {
                out.extend(line.drain(..));
                out.push('\n');
                column = 0;
            }
            c if c.is_control() => {}
            c => {
                if column < line.len() {
                    line[column] = c;
                } else {
                    line.push(c);
                }
                column += 1;
            }
        }
    }
    out.extend(line);
    out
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

#[cfg(test)]
mod tests {
    use super::strip_escapes;

    #[test]
    fn the_last_line_is_shown_as_the_terminal_would_draw_it() {
        let text = "\u{1b}[1;32mok\u{1b}[0m 3\r\n\u{1b}]0;title\u{7}building 10%\rbuilding 40%\u{1b}[K\n";
        assert_eq!(strip_escapes(text), "ok 3\nbuilding 40%\n");
        assert_eq!(strip_escapes("abcdef\rXY"), "XYcdef");
        assert_eq!(strip_escapes("long line\rab\u{1b}[K"), "ab");
    }
}
