//! `boltty-cli run`: runs a command in a runner session of the session server and waits for it, as a script would run
//! it itself: the command's output (masked) on standard output, and its exit status as this program's. A runner
//! session has no shell; each run is its pane's program in turn, so a window or `attach` can watch it.

use std::{
    hash::{BuildHasher, Hasher, RandomState},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

use base64::Engine as _;
use boltty_api::Client;
use boltty_client::faults::Faults;
use boltty_core::CoreError;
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
/// How long `run` tries to reach the new build of a server that is being updated.
pub(crate) const UPDATE_WAIT: Duration = Duration::from_secs(10);
/// How long a run keeps trying to reach a server that is there and closes the connection, as one does at the moment the
/// new build replaces it. Nothing has been asked of it yet.
const REACH_WAIT: Duration = Duration::from_secs(1);
/// The pause between two tries.
const RETRY: Duration = Duration::from_millis(50);
/// Said when the server ended while a run was asked about.
const GONE: &str = "the session server went away; whether the command ended is not known";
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
        let run = parsed.words.get(1).filter(|_| !faults.is("run-result-latest")).cloned();
        let socket = parsed.socket()?;
        let client = connect(&socket, false)?.ok_or_else(|| failed(format!("no session named {session}")))?;
        let mut link = Link::new(client, socket, faults);
        let mut which = Which { session, run };
        let run = wait(&mut link, &mut which, None)?.ok_or_else(|| failed("the run did not end"))?;
        return finished(&mut link, &which.session, &run);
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
    let (mut link, started) = start(&parsed.socket()?, &session, &mut request, &faults)?;
    let run_id = started["run"].as_str().unwrap_or_default().to_owned();
    // From here on the session goes by its pane, whose id a rename does not change. The planted fault
    // `run-wait-by-name` goes on asking by its name.
    let pane = started["tab_id"].as_str().filter(|_| !faults.is("run-wait-by-name")).unwrap_or(&session).to_owned();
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
    let mut which = Which { session: pane, run: Some(run_id.clone()) };
    match wait(&mut link, &mut which, deadline)? {
        Some(run) => finished(&mut link, &which.session, &run),
        None => {
            let seconds = timeout.unwrap_or_default();
            // The run's last line of output so far, so the caller sees where it is (none when it printed nothing).
            // The planted fault `run-note-no-last-line` prints the note without it, as before.
            let shown = if faults.is("run-note-no-last-line") { None } else { last_line(&mut link, &which.session, &run_id) };
            match shown {
                Some(line) => println!("[still running after {seconds} s; last line: {line}; boltty-cli run --result {session}]"),
                None => println!("[still running after {seconds} s; boltty-cli run --result {session}]"),
            }
            say_id();
            // The planted fault `run-timeout-kills` ends the run with the wait.
            if faults.is("run-timeout-kills") {
                let _ = link.client.request("close_tab", &json!({"tab_id": which.session}), true);
            }
            Ok(ExitCode::from(124))
        }
    }
}

/// The connection to the session server, made again when an update of the server closes it. Only the same process is
/// taken again: another one has none of these runs.
pub(crate) struct Link {
    pub(crate) client: Client,
    socket: PathBuf,
    /// The server's process and image; an update keeps the first and changes the second. None when it does not say.
    server: Option<(u32, Value)>,
    /// Whether the connection was made again.
    came_back: bool,
    faults: Faults,
}

impl Link {
    /// The link over `client`, once the server has said which one it is. A connection that an update closes at that
    /// question is made again for up to [`UPDATE_WAIT`]: nothing was asked for yet, so nothing can start twice.
    pub(crate) fn new(mut client: Client, socket: PathBuf, faults: Faults) -> Self {
        let deadline = Instant::now() + UPDATE_WAIT;
        let hello = loop {
            match client.exchange(3, "hello", &json!({})) {
                // The planted fault `run-hello-once` gives up, as if the server had not said who it is.
                Err(error)
                    if error.code == "transport_error" && Instant::now() < deadline && !faults.is("run-hello-once") =>
                {
                    std::thread::sleep(RETRY);
                    if let Ok(Some(again)) = connect(&socket, false) {
                        client = again;
                    }
                }
                answer => break answer.ok(),
            }
        };
        let server = hello.and_then(|hello| {
            Some((u32::try_from(hello["server_pid"].as_u64()?).ok()?, hello["image"].clone()))
        });
        Self { client, socket, server, came_back: false, faults }
    }

    /// The server's answer to `op`, asked again on a new connection for up to [`UPDATE_WAIT`] when the connection
    /// closes. For what may be asked twice.
    fn ask(&mut self, op: &str, args: &Value) -> Result<Value, CoreError> {
        let mut deadline = None;
        loop {
            match self.client.exchange(3, op, args) {
                Err(error) if error.code == "transport_error" => {
                    let until = *deadline.get_or_insert_with(|| Instant::now() + UPDATE_WAIT);
                    self.reconnect(until).map_err(|()| CoreError { code: error.code, message: GONE.into() })?;
                }
                answer => return answer,
            }
        }
    }

    /// Connects to the same server again, until `deadline`. Err when it ended, or an update ended its shells.
    pub(crate) fn reconnect(&mut self, deadline: Instant) -> Result<(), ()> {
        // The planted fault `run-follows-any-server` takes whichever server answers.
        let any = self.faults.is("run-follows-any-server");
        let (pid, image) = match &self.server {
            Some(server) => server.clone(),
            None if any => (0, Value::Null),
            None => return Err(()),
        };
        while Instant::now() < deadline {
            if !any && !boltty_core::platform::process_running(pid) {
                return Err(());
            }
            if let Ok(Some(client)) = connect(&self.socket, false)
                && let Ok(hello) = client.exchange(3, "hello", &json!({}))
            {
                if !any && hello["server_pid"].as_u64() != Some(u64::from(pid)) {
                    return Err(());
                }
                if !any && hello["image"] != image && hello["shells_ended"] == true {
                    return Err(());
                }
                self.server = Some((pid, hello["image"].clone()));
                self.client = client;
                self.came_back = true;
                return Ok(());
            }
            std::thread::sleep(RETRY);
        }
        Err(())
    }
}

/// Queues the run `request` on the server at `socket`, giving the connection and the server's answer. A server that is
/// being updated starts nothing and says so: the run is asked for again until the new build takes it. The request has a
/// key of its own, so one whose answer was lost is asked for again without starting the command twice.
fn start(socket: &Path, session: &str, request: &mut Value, faults: &Faults) -> Result<(Link, Value), Problem> {
    let mut deadline = Instant::now() + REACH_WAIT;
    let mut refused = false;
    request["key"] = json!(new_key());
    loop {
        let problem = match connect(socket, request["new"] == true) {
            Ok(None) => return Err(failed(format!("no session named {session}"))),
            Ok(Some(client)) => {
                let mut link = Link::new(client, socket.to_owned(), *faults);
                match queue(&mut link, request) {
                    Ok(started) => return Ok((link, started)),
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
                }
            }
            Err(problem @ Problem::Failed(_)) => problem,
            Err(problem) => return Err(problem),
        };
        if Instant::now() >= deadline {
            return Err(problem);
        }
        std::thread::sleep(RETRY);
    }
}

/// Asks for the run once, or with its key again when the connection closes before the answer. A server of an earlier
/// release takes no key; there a lost answer stays lost, since asking again could start the command twice.
fn queue(link: &mut Link, request: &mut Value) -> Result<Value, CoreError> {
    if request.get("key").is_some() {
        match link.ask("run_start", request) {
            Err(error) if error.message == "unknown field key" => {
                request.as_object_mut().map(|fields| fields.remove("key"));
            }
            answer => return answer,
        }
    }
    link.client.exchange(3, "run_start", request).map_err(|error| {
        let lost = error.code == "transport_error";
        CoreError { message: if lost { GONE.into() } else { error.message }, code: error.code }
    })
}

/// A key no other run has: 128 random bits as hexadecimal digits.
fn new_key() -> String {
    let random = || RandomState::new().build_hasher().finish();
    format!("{:016x}{:016x}", random(), random())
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
fn last_line(link: &mut Link, session: &str, run: &str) -> Option<String> {
    let mut ask = |offset: u64, limit: u64| {
        link.ask("run_output", &json!({"session": session, "run": run, "offset": offset, "limit": limit})).ok()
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

/// Which run is meant: the session it is in, by its name or its pane, and its id, None for the latest one.
struct Which {
    session: String,
    run: Option<String>,
}

/// Waits for the run `which` names to end, until `deadline` when there is one. None when the deadline came first. From
/// the first answer on `which` names that very run by its pane, which a rename does not change.
fn wait(link: &mut Link, which: &mut Which, deadline: Option<Instant>) -> Result<Option<Value>, Problem> {
    loop {
        let step = deadline.map_or(WAIT_STEP, |d| d.saturating_duration_since(Instant::now()).min(WAIT_STEP));
        let mut args = json!({"session": which.session, "timeout_ms": step.as_millis() as u64});
        if let Some(run) = &which.run {
            args["run"] = json!(run);
        }
        let state = link.ask("run_wait", &args).map_err(|e| failed(said(&e)))?;
        if let Some(run) = state["run"].as_str() {
            which.run = Some(run.to_owned());
        }
        if let Some(pane) = state["tab_id"].as_str().filter(|_| !link.faults.is("run-wait-by-name")) {
            pane.clone_into(&mut which.session);
        }
        if state["done"] == true {
            return Ok(Some(state));
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return Ok(None);
        }
    }
}

/// Prints a finished run's output and answers with its exit status.
fn finished(link: &mut Link, session: &str, run: &Value) -> Result<ExitCode, Problem> {
    if let Some(why) = run["failed"].as_str() {
        return Err(failed(format!("the run did not start: {why}")));
    }
    let id = run["run"].as_str().unwrap_or_default();
    let mut output = Vec::new();
    let mut offset = 0u64;
    let mut total;
    let mut log_file = None;
    loop {
        let page = link
            .ask("run_output", &json!({"session": session, "run": id, "offset": offset, "limit": PAGE}))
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
    let faults = &link.faults;
    // The planted fault `run-output-from-start` gives a caller that came back the output from its start once more.
    if link.came_back && faults.is("run-output-from-start") {
        output.extend_from_within(..);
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
