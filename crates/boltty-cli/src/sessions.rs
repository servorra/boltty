//! `boltty-cli new|has|ls|rename|kill|detach|send|capture|wait`: named sessions from a terminal, as tmux's commands
//! do it, for the session server's owner.
//!
//! A session is found by its exact name, handle or id (the server's `session_get`), never by prefix. A command that
//! needs one pane takes the session's focused pane. Exit status: 0 done, 1 refused or not found (one line on stderr),
//! 2 bad use. `--` ends the options, so a name that starts with `-` works. `has` and `ls` never start a server; `new`
//! starts the sibling `boltty-server` when none runs, never a window.
//!
//! The token is read only after the socket's folder, the socket and the server's user have been checked
//! (`LocalStream::connect`), so nothing is sent to a server that is not this user's.

use std::{
    io,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

use base64::Engine as _;
use boltty_api::Client;
use boltty_client::{
    faults::Faults,
    lifecycle::{running, start},
};
use boltty_core::{CoreError, Workspace};
use boltty_state::config;
use serde_json::json;

use crate::run::{Link, UPDATE_WAIT};

/// What a command prints before its error lines.
const PREFIX: &str = "boltty-cli";
/// The most history lines `capture --history` takes.
const HISTORY_CAP: u64 = 100_000;
/// History lines one request reads: each request masks the whole history, so few large pages beat many small ones.
const HISTORY_PAGE: u64 = 4096;
/// The longest a server answers one wait request, in milliseconds; longer waits are made of several.
const WAIT_STEP_MS: u64 = 30_000;

/// What `boltty-cli COMMAND --help` prints for a session command, and what a mistake in one is answered with.
pub const USAGE: &str = "usage: boltty-cli COMMAND [--socket PATH] ...
  new [-d] [-s NAME] [--title TITLE] [-c DIR] [--size WxH] [-- COMMAND...]: a new session; prints its id
    --size WxH: W columns and H rows until a window or a terminal shows it (80x24 without it)
  has NAME: exit 0 when the session exists
  ls [--json]: the sessions; --json adds attached terminals, program, folder, log folder and values
  value NAME KEY [VALUE]: print a value kept on the session, or keep VALUE there (an empty one takes it away)
  rename OLD NEW: rename a session
  kill NAME: end a session's panes
  detach NAME: detach every window showing the session
  send NAME [--text TEXT] [--keys KEY...]: type into the session's focused pane
  capture NAME [--history N] [--json]: the session's screen, and N lines of history
  wait NAME (--exit | --input) [--timeout S]: wait for the command's end or for the program to wait for input
  close PANE: close a pane by its id (inside a pane, another pane of its session, with the rights access gives)
  switch NAME: inside a pane, show the session in that pane's window
  access: inside a pane, ask the window for rights over the pane's session; prints granted or refused";

/// Why a command did not do what it was asked.
pub(crate) enum Problem {
    /// Bad use: exit 2, with the usage.
    Usage(String),
    /// Refused or not found: exit 1.
    Failed(String),
    /// The server refused owner rights: the command runs inside one of its panes and goes through the pane door.
    InPane(PathBuf),
}

pub(crate) fn usage(text: impl Into<String>) -> Problem {
    Problem::Usage(text.into())
}

pub(crate) fn failed(text: impl Into<String>) -> Problem {
    Problem::Failed(text.into())
}

/// The planted faults this command reads (BOLTTY_CONTROL_FAULT, in builds with control-faults).
fn faults() -> Faults {
    Faults::from_environment()
}

/// Whether `command` is one of these commands.
pub fn handles(command: &str) -> bool {
    matches!(
        command,
        "new" | "has" | "ls" | "rename" | "kill" | "detach" | "send" | "capture" | "wait" | "switch" | "access" | "close" | "value"
    )
}

/// Runs `command` with the arguments after it.
pub fn run(command: &str, args: &[String]) -> ExitCode {
    let outcome = match run_inner(command, args) {
        Err(Problem::InPane(socket)) => crate::sessions_pane::run(command, args, &socket),
        outcome => outcome,
    };
    finish(outcome)
}

/// The exit status and stderr line of a command's outcome.
pub(crate) fn finish(outcome: Result<ExitCode, Problem>) -> ExitCode {
    match outcome {
        Ok(code) => code,
        Err(Problem::Usage(text)) => {
            eprintln!("{PREFIX}: {text}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Problem::Failed(text)) => {
            eprintln!("{PREFIX}: {text}");
            ExitCode::FAILURE
        }
        Err(Problem::InPane(_)) => {
            eprintln!("{PREFIX}: commands from inside a pane come with pane_commands");
            ExitCode::FAILURE
        }
    }
}

/// The arguments after a command's name: `--socket PATH` anywhere before `--`, the other options, and the words.
pub(crate) struct Arguments {
    socket: Option<PathBuf>,
    options: Vec<(String, Option<String>)>,
    pub(crate) words: Vec<String>,
    /// What follows `--` for `new`: the command to run.
    pub(crate) command: Vec<String>,
}

impl Arguments {
    /// Splits `args`; `valued` names the options that take a value, `listed` the one that takes the words after it.
    pub(crate) fn parse(args: &[String], flags: &[&str], valued: &[&str], listed: Option<&str>) -> Result<Self, Problem> {
        let mut parsed = Self { socket: None, options: Vec::new(), words: Vec::new(), command: Vec::new() };
        let mut items = args.iter();
        let mut listing = false;
        while let Some(item) = items.next() {
            if item == "--" {
                parsed.command = items.by_ref().cloned().collect();
                break;
            }
            if item == "--socket" {
                let path = items.next().ok_or_else(|| usage("--socket needs a path"))?;
                parsed.socket = Some(PathBuf::from(path));
                listing = false;
            } else if flags.contains(&item.as_str()) {
                parsed.options.push((item.clone(), None));
                listing = false;
            } else if valued.contains(&item.as_str()) {
                let value = items.next().ok_or_else(|| usage(format!("{item} needs a value")))?;
                parsed.options.push((item.clone(), Some(value.clone())));
                listing = false;
            } else if Some(item.as_str()) == listed {
                parsed.options.push((item.clone(), None));
                listing = true;
            } else if item.starts_with('-') && item.len() > 1 {
                let shown: String = item.chars().filter(|c| !c.is_control()).collect();
                return Err(usage(format!("unknown option {shown}")));
            } else if listing {
                parsed.options.push((listed.unwrap_or_default().to_owned(), Some(item.clone())));
            } else {
                parsed.words.push(item.clone());
            }
        }
        Ok(parsed)
    }

    pub(crate) fn flag(&self, name: &str) -> bool {
        self.options.iter().any(|(option, _)| option == name)
    }

    pub(crate) fn value(&self, name: &str) -> Option<&str> {
        self.options.iter().rev().find(|(option, _)| option == name).and_then(|(_, value)| value.as_deref())
    }

    pub(crate) fn values(&self, name: &str) -> Vec<&str> {
        self.options.iter().filter(|(option, _)| option == name).filter_map(|(_, value)| value.as_deref()).collect()
    }

    /// The words, which must be exactly `count`.
    pub(crate) fn exactly(&self, count: usize, what: &str) -> Result<&[String], Problem> {
        if self.words.len() != count {
            return Err(usage(format!("expected {what}")));
        }
        Ok(&self.words)
    }

    /// The session server's socket: --socket, else the instance given, else the one of the pane this runs in, else
    /// main ([`crate::server_socket`]).
    pub(crate) fn socket(&self) -> Result<PathBuf, Problem> {
        crate::server_socket(self.socket.clone()).map_err(failed)
    }
}

/// `--size WxH` in `parsed`, as (rows, columns), within what the session server takes for a pane. None without it. Planted
/// faults: `size-ignored` reads it and leaves it out, `size-swapped` takes the rows first, `size-not-checked` leaves a
/// bad one out.
pub(crate) fn size(parsed: &Arguments) -> Result<Option<(u64, u64)>, Problem> {
    let Some(text) = parsed.value("--size") else { return Ok(None) };
    let side = |text: &str| {
        let digits = !text.is_empty() && text.len() <= 4 && text.bytes().all(|b| b.is_ascii_digit());
        text.parse::<u64>().ok().filter(|n| digits && (1..=1000).contains(n))
    };
    let sides = text
        .split_once('x')
        .and_then(|(cols, rows)| side(cols).zip(side(rows)))
        .filter(|(cols, rows)| cols * rows <= 250_000);
    let Some((cols, rows)) = sides else {
        if faults().is("size-not-checked") {
            return Ok(None);
        }
        return Err(usage("--size takes COLUMNSxROWS, each 1 to 1000 and at most 250000 cells"));
    };
    let (cols, rows) = if faults().is("size-swapped") { (rows, cols) } else { (cols, rows) };
    Ok((!faults().is("size-ignored")).then_some((rows, cols)))
}

/// For a name given after `--` (one that starts with `-`): the words are whatever came first, then the rest.
pub(crate) fn words_and_rest(parsed: &mut Arguments) {
    if parsed.words.is_empty() {
        parsed.words = std::mem::take(&mut parsed.command);
    }
}

/// The owner's connection to the server at `socket`; None when no server runs there and `start` is false.
pub(crate) fn connect(socket: &Path, start_one: bool) -> Result<Option<Client>, Problem> {
    // The socket's folder, the socket and the server's user are checked first, and say what is wrong; nothing is
    // read from the token or sent before. The planted `cli-token-before-check` reads the token first.
    if faults().is("cli-token-before-check") {
        let mut path = socket.as_os_str().to_owned();
        path.push(".owner");
        let _ = std::fs::read(&path);
    }
    match Client::connect_agent(socket) {
        Ok(probe) => probe.disconnect(),
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => {}
        Err(error) => return Err(failed(error.to_string())),
    }
    // The server refuses owner rights to a program inside one of its panes, however it started. A program in a live
    // pane of an instance this server is driven from goes on as a driver, with the session commands only.
    if let Err(error) = Client::connect_owner(socket)
        && error.kind() == io::ErrorKind::PermissionDenied
    {
        if let Some(client) = driver(socket) {
            return Ok(Some(client));
        }
        return Err(Problem::InPane(socket.to_owned()));
    }
    let server = running(socket).map_err(failed)?;
    if let Some(server) = server {
        return Ok(Some(server.client));
    }
    if !start_one {
        return Ok(None);
    }
    // A driver may start a stopped server; it then talks to it as a driver, not as its owner.
    match start(socket, None, config::StartupOverrides::default()) {
        Ok((client, _)) => Ok(Some(client)),
        Err(message) => driver(socket).map(Some).ok_or_else(|| failed(message)),
    }
}

/// A driver's connection to the server at `socket`: this program runs in a live pane of an instance that server lists
/// under `driven_from`, so the server serves its session commands as the owner's. None for anyone else.
fn driver(socket: &Path) -> Option<Client> {
    let client = Client::connect_agent(socket).ok()?;
    let hello = client.exchange(3, "hello", &json!({})).ok()?;
    if hello["driver"] == true {
        return Some(client);
    }
    client.disconnect();
    None
}

/// The error text a refused request gives: the server's, in the lower case the command line writes.
pub(crate) fn said(error: &CoreError) -> String {
    let mut text = error.message.clone();
    if let Some(first) = text.get(..1) {
        let lower = first.to_lowercase();
        text.replace_range(..1, &lower);
    }
    text
}

/// The id of the session `name` names exactly.
pub(crate) fn find(client: &Client, name: &str) -> Result<String, Problem> {
    if faults().is("cli-prefix-lookup") {
        let listed = client.exchange(3, "session_list", &json!({})).map_err(|e| failed(said(&e)))?;
        if let Some(found) = listed["sessions"].as_array().and_then(|sessions| {
            sessions.iter().find(|s| s["name"].as_str().is_some_and(|n| !name.is_empty() && n.starts_with(name)))
        }) {
            return Ok(found["tab_id"].as_str().unwrap_or_default().to_owned());
        }
    }
    match client.exchange(3, "session_get", &json!({"name": name})) {
        Ok(reply) => reply["tab_id"].as_str().map(str::to_owned).ok_or_else(|| failed("the server sent no id")),
        Err(error) if error.code == "not_found" => Err(failed(format!("no session named {name}"))),
        Err(error) => Err(failed(said(&error))),
    }
}

/// The words of `value NAME KEY [VALUE]`, checked: bad use is refused before any server is asked.
pub(crate) fn value_words(parsed: &mut Arguments) -> Result<(String, String, Option<String>), Problem> {
    let mut words = std::mem::take(&mut parsed.words);
    words.append(&mut parsed.command);
    let mut words = words.into_iter();
    let (Some(name), Some(key), value, None) = (words.next(), words.next(), words.next(), words.next()) else {
        return Err(usage("expected a session name, a key and at most one value"));
    };
    if !faults().is("value-unlimited") {
        if !boltty_core::value_key(&key) {
            return Err(usage("a key has 1 to 64 letters, digits, '.', '_' and '-', the first a letter or digit"));
        }
        if value.as_deref().is_some_and(|value| !boltty_core::value_text(value)) {
            return Err(usage("a value has at most 4096 bytes and no control characters"));
        }
    }
    Ok((name, key, value))
}

/// `boltty-cli value NAME KEY [VALUE]`: prints what the session keeps under KEY, or sets it.
fn value(args: &[String]) -> Result<ExitCode, Problem> {
    let mut parsed = Arguments::parse(args, &[], &[], None)?;
    let (name, key, value) = value_words(&mut parsed)?;
    let client = need_server(&parsed)?;
    let mut request = json!({"tab_id": find(&client, &name)?, "key": key});
    if let Some(value) = &value {
        request["value"] = json!(value);
    }
    let reply = client.exchange(3, "session_value", &request).map_err(|e| match e.code.as_str() {
        "unknown_operation" => failed("this session server is older than value; update it first"),
        _ => failed(said(&e)),
    })?;
    if value.is_none() {
        let kept = reply["value"].as_str().ok_or_else(|| failed(format!("no value {key} in session {name}")))?;
        println!("{kept}");
    }
    Ok(ExitCode::SUCCESS)
}

/// The panes of session `id`, and its focused pane.
fn panes(client: &Client, id: &str) -> Result<(Vec<String>, String), Problem> {
    let workspace: Workspace =
        client.workspace_get().map_err(|e| failed(format!("reading the workspace: {}", said(&e))))?;
    let group = workspace
        .groups
        .iter()
        .find(|group| group.layout.contains(id))
        .ok_or_else(|| failed("the session closed"))?;
    Ok((group.layout.leaves(), group.focus.clone()))
}

fn run_inner(command: &str, args: &[String]) -> Result<ExitCode, Problem> {
    match command {
        "new" => new(args),
        "has" => {
            let mut parsed = Arguments::parse(args, &[], &[], None)?;
            words_and_rest(&mut parsed);
            let name = parsed.exactly(1, "a session name")?[0].clone();
            // The planted `cli-has-starts-server` starts a server to ask.
            let start_one = faults().is("cli-has-starts-server");
            let Some(client) = connect(&parsed.socket()?, start_one)? else {
                return Ok(ExitCode::FAILURE);
            };
            Ok(if find(&client, &name).is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE })
        }
        "ls" => {
            let parsed = Arguments::parse(args, &["--json"], &[], None)?;
            parsed.exactly(0, "no session name")?;
            let Some(client) = connect(&parsed.socket()?, false)? else {
                return Ok(ExitCode::SUCCESS);
            };
            let list = |args| client.exchange(3, "session_list", &args);
            if parsed.flag("--json") {
                // A server from before the facts refuses the field and lists the names and ids.
                let listed = match list(json!({"facts": true})) {
                    Err(error) if error.code == "invalid_request" => list(json!({})),
                    listed => listed,
                };
                println!("{}", listed.map_err(|e| failed(said(&e)))?);
                return Ok(ExitCode::SUCCESS);
            }
            let listed = list(json!({})).map_err(|e| failed(said(&e)))?;
            for session in listed["sessions"].as_array().into_iter().flatten() {
                match session["name"].as_str() {
                    Some(name) => println!("{name}"),
                    None => println!(
                        "({}) {}",
                        session["tab_id"].as_str().unwrap_or_default(),
                        session["title"].as_str().unwrap_or_default()
                    ),
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "value" => value(args),
        "rename" => {
            let mut parsed = Arguments::parse(args, &[], &[], None)?;
            if parsed.words.len() < 2 {
                parsed.words.extend(std::mem::take(&mut parsed.command));
            }
            let words = parsed.exactly(2, "the old name and the new one")?.to_vec();
            let client = need_server(&parsed)?;
            let id = find(&client, &words[0])?;
            client
                .exchange(3, "tab_rename", &json!({"tab_id": id, "name": words[1]}))
                .map_err(|e| failed(said(&e)))?;
            Ok(ExitCode::SUCCESS)
        }
        "kill" => {
            let mut parsed = Arguments::parse(args, &[], &[], None)?;
            words_and_rest(&mut parsed);
            let name = parsed.exactly(1, "a session name")?[0].clone();
            let client = need_server(&parsed)?;
            let id = find(&client, &name)?;
            let (panes, _) = panes(&client, &id)?;
            for pane in panes {
                client.request("close_tab", &json!({"tab_id": pane}), true).map_err(|e| failed(said(&e)))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        "detach" => {
            let mut parsed = Arguments::parse(args, &[], &[], None)?;
            words_and_rest(&mut parsed);
            // With no name it is the pane's own form (detach this pane's window): a caller inside a pane goes to
            // the pane door from `connect` before the owner's form asks for a name.
            if parsed.words.is_empty() {
                connect(&parsed.socket()?, false)?;
            }
            let name = parsed.exactly(1, "a session name")?[0].clone();
            let client = need_server(&parsed)?;
            let id = find(&client, &name)?;
            client.exchange(3, "session_detach", &json!({"tab_id": id})).map_err(|e| failed(said(&e)))?;
            Ok(ExitCode::SUCCESS)
        }
        "send" => send(args),
        "capture" => capture(args),
        "wait" => wait(args),
        "close" => {
            let mut parsed = Arguments::parse(args, &[], &[], None)?;
            words_and_rest(&mut parsed);
            let pane = parsed.exactly(1, "a pane id")?[0].clone();
            let client = connect(&parsed.socket()?, false)?.ok_or_else(|| failed(format!("no pane {pane}")))?;
            client.request("close_tab", &json!({"tab_id": pane}), true).map_err(|e| failed(said(&e)))?;
            Ok(ExitCode::SUCCESS)
        }
        // Both are a pane's own: a caller inside a pane goes to the pane door from `connect`.
        "switch" | "access" => {
            let parsed = Arguments::parse(args, &[], &[], None)?;
            connect(&parsed.socket()?, false)?;
            Err(usage(if command == "switch" {
                "switch moves the window of the pane it runs in; from a terminal use attach"
            } else {
                "access asks for rights from inside a pane; the owner has them"
            }))
        }
        other => Err(usage(format!("unknown command {other}"))),
    }
}

/// The owner's connection, or "no session named" when no server runs (it holds no sessions).
fn need_server(parsed: &Arguments) -> Result<Client, Problem> {
    connect(&parsed.socket()?, false)?.ok_or_else(|| {
        failed(format!("no session named {}", parsed.words.first().map_or("", String::as_str)))
    })
}

/// `new`: a session (a named tab) running COMMAND in DIR; prints its id.
fn new(args: &[String]) -> Result<ExitCode, Problem> {
    let parsed = Arguments::parse(args, &["-d"], &["-s", "--title", "-c", "--window", "--size"], None)?;
    let size = size(&parsed)?;
    // `--window ID`: the open window the session joins. A malformed id is one line and status 2, as `windows` says it.
    let window = parsed.value("--window").map(str::to_owned);
    if let Some(window) = &window
        && !crate::windows::valid_window_id(window)
    {
        eprintln!("{PREFIX}: {window:?} is not a window id: 1 to 64 printable ASCII characters, no space or /");
        return Ok(ExitCode::from(2));
    }
    if !parsed.words.is_empty() {
        return Err(usage(format!("unexpected {}; put the command after --", parsed.words[0])));
    }
    let name = parsed.value("-s");
    let title = parsed.value("--title");
    if title.is_some() && name.is_none() {
        return Err(usage("--title goes with -s, which gives the handle"));
    }
    let cwd = match parsed.value("-c") {
        Some(dir) => PathBuf::from(dir),
        None => std::env::current_dir().map_err(|e| failed(format!("reading the current folder: {e}")))?,
    };
    let cwd = std::path::absolute(&cwd).map_err(|e| failed(format!("{}: {e}", cwd.display())))?;
    if !cwd.is_dir() {
        return Err(failed(format!("{} is not a folder", cwd.display())));
    }
    let client = connect(&parsed.socket()?, true)?.ok_or_else(|| failed("no session server could start"))?;
    let argv = if parsed.command.is_empty() {
        client.exchange(3, "shell_defaults", &json!({})).map_err(|e| failed(said(&e)))?["argv"].clone()
    } else {
        json!(parsed.command)
    };
    let id = match name {
        Some(name) => {
            let mut request = json!({"cwd": cwd, "argv": argv});
            if let Some(window) = &window {
                request["window"] = json!(window);
            }
            if let Some((rows, cols)) = size {
                request["rows"] = json!(rows);
                request["cols"] = json!(cols);
            }
            match title {
                Some(title) => {
                    request["handle"] = json!(name);
                    request["title"] = json!(title);
                }
                None => request["name"] = json!(name),
            }
            let reply = client.exchange(3, "session_new", &request).map_err(|error| {
                if title.is_some() && error.message.contains("title_and_handle") {
                    usage("--title needs session_names \"title_and_handle\"")
                } else {
                    failed(said(&error))
                }
            })?;
            reply["tab_id"].as_str().unwrap_or_default().to_owned()
        }
        // No name: a tab of its own, as a window's new tab, addressed by its id.
        None => {
            // A window that is not open refuses before the tab is made.
            if let Some(window) = &window {
                let listed = client.exchange(3, "windows_list", &json!({})).map_err(|e| failed(said(&e)))?;
                let open = listed["windows"].as_array().into_iter().flatten().find(|w| w["id"] == json!(window));
                match open {
                    None => return Err(failed(format!("there is no window {window}"))),
                    Some(found) if found["state"] != "open" => {
                        return Err(failed(format!("window {window} is closed")));
                    }
                    Some(_) => {}
                }
            }
            let (rows, cols) = size.unwrap_or((24, 80));
            let tab = client
                .request("open_tab", &json!({"rows": rows, "cols": cols, "allow_agent": false}), true)
                .map_err(|e| failed(said(&e)))?;
            let id = tab["tab_id"].as_str().unwrap_or_default().to_owned();
            if let Err(error) = client.request("run", &json!({"tab_id": id, "argv": argv, "cwd": cwd}), true) {
                let _ = client.request("close_tab", &json!({"tab_id": id}), true);
                return Err(failed(said(&error)));
            }
            if let Some(window) = &window {
                client.exchange(3, "tab_move", &json!({"tab_id": id, "window": window})).map_err(|e| failed(said(&e)))?;
            }
            id
        }
    };
    println!("{id}");
    // As tmux's `new`: without -d, a terminal attaches to the new session; without a terminal there is nothing to
    // attach, and the id printed is the answer.
    // SAFETY: isatty only inspects the descriptors.
    let terminal = unsafe { libc::isatty(libc::STDIN_FILENO) == 1 && libc::isatty(libc::STDOUT_FILENO) == 1 };
    if !parsed.flag("-d") && terminal {
        let socket = parsed.socket()?;
        let args = ["--socket".to_owned(), socket.to_string_lossy().into_owned(), "--".to_owned(), id];
        return Ok(crate::attach::run(&args));
    }
    Ok(ExitCode::SUCCESS)
}

/// The bytes a key name sends; `app_cursor` is the pane's application cursor mode. None for an unknown name.
pub(crate) fn key_bytes(name: &str, app_cursor: bool) -> Option<Vec<u8>> {
    let arrow = |last: u8| if app_cursor { vec![0x1b, b'O', last] } else { vec![0x1b, b'[', last] };
    let csi = |text: &str| [b"\x1b[".as_slice(), text.as_bytes()].concat();
    Some(match name {
        "Enter" => vec![0x0d],
        "Tab" => vec![0x09],
        "Escape" => vec![0x1b],
        "Backspace" => vec![0x7f],
        "Space" => vec![0x20],
        "Up" => arrow(b'A'),
        "Down" => arrow(b'B'),
        "Right" => arrow(b'C'),
        "Left" => arrow(b'D'),
        "Home" => csi("H"),
        "End" => csi("F"),
        "PageUp" => csi("5~"),
        "PageDown" => csi("6~"),
        "Insert" => csi("2~"),
        "Delete" => csi("3~"),
        "BTab" => csi("Z"),
        "F1" => b"\x1bOP".to_vec(),
        "F2" => b"\x1bOQ".to_vec(),
        "F3" => b"\x1bOR".to_vec(),
        "F4" => b"\x1bOS".to_vec(),
        "F5" => csi("15~"),
        "F6" => csi("17~"),
        "F7" => csi("18~"),
        "F8" => csi("19~"),
        "F9" => csi("20~"),
        "F10" => csi("21~"),
        "F11" => csi("23~"),
        "F12" => csi("24~"),
        "C-Space" => vec![0x00],
        "C-\\" => vec![0x1c],
        "C-]" => vec![0x1d],
        _ => {
            if let Some(letter) = name.strip_prefix("C-").filter(|rest| rest.len() == 1)
                && let Some(byte) = letter.bytes().next().filter(u8::is_ascii_lowercase)
            {
                // The planted `cli-keys-wrong` sends the next letter's control byte.
                let shift = u8::from(faults().is("cli-keys-wrong"));
                return Some(vec![byte - b'a' + 1 + shift]);
            }
            let rest = name.strip_prefix("M-").filter(|rest| rest.len() == 1)?;
            let byte = rest.bytes().next().filter(|byte| (0x20..0x7f).contains(byte))?;
            vec![0x1b, byte]
        }
    })
}

/// What `send` says when the server ended, or did not come back from an update.
pub(crate) const INPUT_LOST: &str = "the session server went away; whether the input arrived is not known";

/// Does `step`, and again on a new connection to the same server when an update closes this one, for up to
/// [`UPDATE_WAIT`]. Input may be sent again so: a server that is replaced has answered all the input it took.
fn across_update<T>(link: &mut Link, step: impl Fn(&Client) -> Result<T, Problem>) -> Result<T, Problem> {
    let mut deadline = None;
    loop {
        let problem = match step(&link.client) {
            Err(problem) if link.client.is_closed() => problem,
            done => return done,
        };
        let until = *deadline.get_or_insert_with(|| Instant::now() + UPDATE_WAIT);
        if link.reconnect(until).is_err() {
            return Err(problem);
        }
    }
}

/// `send`: types text and keys into the session's focused pane.
fn send(args: &[String]) -> Result<ExitCode, Problem> {
    let mut parsed = Arguments::parse(args, &[], &["--text"], Some("--keys"))?;
    words_and_rest(&mut parsed);
    let name = parsed.exactly(1, "a session name")?[0].clone();
    let text = parsed.value("--text").map(str::to_owned);
    let keys: Vec<String> = parsed.values("--keys").into_iter().map(str::to_owned).collect();
    if text.is_none() && keys.is_empty() {
        return Err(usage("send needs --text or --keys"));
    }
    let mut link = Link::new(need_server(&parsed)?, parsed.socket()?, faults());
    let (pane, app_cursor) = across_update(&mut link, |client| {
        let id = find(client, &name)?;
        let (_, pane) = panes(client, &id)?;
        let app_cursor = client.snapshot(&pane).map(|snapshot| snapshot.app_cursor).unwrap_or(false);
        Ok((pane, app_cursor))
    })?;
    let mut bytes = text.map(String::into_bytes).unwrap_or_default();
    for key in &keys {
        bytes.extend(key_bytes(key, app_cursor).ok_or_else(|| usage(format!("unknown key {key}")))?);
    }
    for chunk in bytes.chunks(64 * 1024) {
        let data = base64::engine::general_purpose::STANDARD.encode(chunk);
        across_update(&mut link, |client| {
            client.exchange(3, "input", &json!({"tab_id": pane, "data": data})).map_err(|error| match error.code.as_str() {
                "not_found" => failed(format!("no program runs in {name}")),
                "transport_error" => failed(INPUT_LOST),
                _ => failed(said(&error)),
            })
        })?;
    }
    Ok(ExitCode::SUCCESS)
}

/// `capture`: the session's screen as the window shows it (masked), after N lines of its history.
fn capture(args: &[String]) -> Result<ExitCode, Problem> {
    let mut parsed = Arguments::parse(args, &["--json"], &["--history"], None)?;
    words_and_rest(&mut parsed);
    let name = parsed.exactly(1, "a session name")?[0].clone();
    let wanted = match parsed.value("--history") {
        Some(text) => text
            .parse::<u64>()
            .ok()
            .filter(|n| *n <= HISTORY_CAP)
            .ok_or_else(|| usage(format!("--history takes a number from 0 to {HISTORY_CAP}")))?,
        None => 0,
    };
    let client = need_server(&parsed)?;
    let id = find(&client, &name)?;
    let (_, pane) = panes(&client, &id)?;
    let mut history: Vec<String> = Vec::new();
    if wanted > 0 {
        let first = client
            .exchange(3, "history", &json!({"tab_id": pane, "offset": 0, "limit": 1}))
            .map_err(|e| failed(said(&e)))?;
        let total = first["total"].as_u64().unwrap_or(0);
        let mut offset = total.saturating_sub(wanted);
        while offset < total {
            let page = client
                .exchange(3, "history", &json!({"tab_id": pane, "offset": offset, "limit": HISTORY_PAGE}))
                .map_err(|e| failed(said(&e)))?;
            let lines = page["lines"].as_array().cloned().unwrap_or_default();
            if lines.is_empty() {
                break;
            }
            offset += lines.len() as u64;
            history.extend(lines.iter().filter_map(|line| line.as_str().map(str::to_owned)));
        }
    }
    let snapshot = client.snapshot(&pane).map_err(|e| failed(said(&e)))?;
    let screen: Vec<String> = snapshot
        .cells
        .chunks(snapshot.cols.max(1))
        .map(|row| row.iter().map(|cell| cell.ch).collect::<String>().trim_end().to_owned())
        .collect();
    if parsed.flag("--json") {
        println!("{}", json!({"history": history, "screen": screen}));
    } else {
        for line in history.iter().chain(&screen) {
            println!("{line}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `wait`: until the pane's command ends (printing its exit code) or its program waits for input.
fn wait(args: &[String]) -> Result<ExitCode, Problem> {
    let mut parsed = Arguments::parse(args, &["--exit", "--input"], &["--timeout"], None)?;
    words_and_rest(&mut parsed);
    let name = parsed.exactly(1, "a session name")?[0].clone();
    let (exit, input) = (parsed.flag("--exit"), parsed.flag("--input"));
    if exit == input {
        return Err(usage("wait takes --exit or --input"));
    }
    let seconds = match parsed.value("--timeout") {
        Some(text) => text
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=3600).contains(n))
            .ok_or_else(|| usage("--timeout takes seconds from 1 to 3600"))?,
        None => 30,
    };
    let client = need_server(&parsed)?;
    let id = find(&client, &name)?;
    let (_, pane) = panes(&client, &id)?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    // The planted `cli-wait-no-repeat` asks once, so a wait longer than one request ends early.
    let once = faults().is("cli-wait-no-repeat");
    let step = || {
        let left = deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
        left.min(WAIT_STEP_MS)
    };
    if input {
        loop {
            let state = client
                .exchange(4, "wait_input", &json!({"tab_id": pane, "timeout_ms": step()}))
                .map_err(|e| failed(said(&e)))?;
            if state["waiting"] == true {
                return Ok(ExitCode::SUCCESS);
            }
            if once || Instant::now() >= deadline {
                return Err(failed("timed out"));
            }
        }
    }
    let tabs = client.request("list_tabs", &json!({}), true).map_err(|e| failed(said(&e)))?;
    let command = tabs["tabs"]
        .as_array()
        .and_then(|tabs| tabs.iter().find(|tab| tab["tab_id"] == pane.as_str()))
        .and_then(|tab| tab["command_id"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| failed(format!("no command is running in {name}")))?;
    loop {
        let status = client
            .request("wait", &json!({"tab_id": pane, "command_id": command, "timeout_ms": step()}), true)
            .map_err(|e| failed(said(&e)))?;
        if status["done"] == true {
            match (status["exit_code"].as_i64(), status["signal"].as_i64()) {
                (Some(code), _) => println!("{code}"),
                (None, Some(signal)) => println!("signal {signal}"),
                (None, None) => println!("unknown"),
            }
            return Ok(ExitCode::SUCCESS);
        }
        if once || Instant::now() >= deadline {
            return Err(failed("timed out"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_send_the_bytes_of_the_contract() {
        let bytes = |name| key_bytes(name, false).unwrap();
        assert_eq!(bytes("C-a"), [0x01]);
        assert_eq!(bytes("C-z"), [0x1a]);
        assert_eq!(bytes("M-x"), [0x1b, b'x']);
        assert_eq!(bytes("F5"), b"\x1b[15~");
        assert_eq!(bytes("BTab"), b"\x1b[Z");
        assert_eq!(key_bytes("Up", true).unwrap(), b"\x1bOA");
        assert!(key_bytes("enter", false).is_none());
        assert!(key_bytes("C-A", false).is_none());
    }

    #[test]
    fn a_size_is_columns_by_rows_within_the_servers_limits() {
        let read = |text: &str| {
            let args = ["--size".to_owned(), text.to_owned()];
            size(&Arguments::parse(&args, &[], &["--size"], None).ok().unwrap()).ok().flatten()
        };
        assert_eq!(read("200x50"), Some((50, 200)));
        assert_eq!(read("1x1"), Some((1, 1)));
        assert_eq!(read("1000x250"), Some((250, 1000)));
        for bad in [
            "", "x", "200", "200x", "x50", "0x50", "200x0", "1001x10", "1000x251", "+80x24", "80X24", "80x24x1",
            "-1x5", " 80x24",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_name_after_dashes_is_a_name() {
        let args = ["--".to_owned(), "-rf".to_owned()];
        let mut parsed = Arguments::parse(&args, &[], &[], None).ok().unwrap();
        words_and_rest(&mut parsed);
        assert_eq!(parsed.words, ["-rf"]);
    }
}
