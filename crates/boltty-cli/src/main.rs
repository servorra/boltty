//! boltty-cli: Boltty's commands. It opens no window and links no graphics library, so an agent's hook starts fast.

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use boltty_cli::{
    agent_cli, attach, colours, history_cli, hook, instance_cli, logo, mcp, run, server_command, sessions, tui,
    update_command,
};
use boltty_client::faults::Faults;
use boltty_state::config::{self, Config, StartupOverrides};

const USAGE: &str = "usage: boltty-cli [--instance NAME] COMMAND
  server status [--socket PATH]: the session server's version, pid and pane count
  server start [--socket PATH]: start the session server when none runs
  server stop [--socket PATH]: stop the session server and its shells
  server restart [--socket PATH]: stop it and start a new one
  instance list|new|remove|profile|enable|disable: the session server instances (--instance NAME picks one for any command)
  windows [--json] | windows move SESSION ID|new | windows merge ID | windows end ID: the server's windows
  connect HOST [SESSION]: a window for the session server on HOST, over ssh (SESSION shown first); without a display, its version, pid and pane count, or SESSION attached in this terminal
  update-server [--end-shells] [--drop-runs] [--socket PATH]: move the session server to the installed build, keeping its shells
  attach [NAME] [-d] [--socket PATH]: show a session in this terminal (no name: the picker)
  new [-d] [-s NAME] [-c DIR] [--size WxH] [-- COMMAND...]: a new session; has, ls, value, rename, kill, detach, send, capture, wait, close, switch, access
  run SESSION [--new [--size WxH]] [-c DIR] [-t SECONDS] [--no-wait] (-- COMMAND... | -): run a command in a runner session and wait for it; --result SESSION [ID]
  history [path|list|search|show|export|delete|clear]: saved command history
  agent [--tab] NAME [DIR]: start an agent tool in a new pane (--list shows them)
  mcp [--socket PATH] [--config PATH] [--post-ai]: the agent-only MCP server
  hook ask --pane TAB_ID --text QUESTION: an agent's permission hook
  edit FILE[:LINE[:COL]] [--review FILE]: edit a file in this terminal
  import-colors [--config PATH] FILE: use another terminal's colour file
  terminal-colors import FILE.palette: print a Ptyxis palette as terminal_colors JSON
  --print-defaults: every setting's default as JSON
  +logo: Boltty's logo
  --version: the version and commit of this build";

fn main() -> ExitCode {
    // The logo comes first and takes its arguments as they are: `--then` passes a program's command line on, which
    // need not be UTF-8.
    let os_args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // The planted fault: a help flag is an ordinary argument, so each command answers it as it did before.
    if !Faults::from_environment().is("help-skipped")
        && let Some(text) = help_text(&os_args)
    {
        println!("{text}");
        return ExitCode::SUCCESS;
    }
    if os_args.first().and_then(|arg| arg.to_str()) == Some("+logo") {
        return logo::run(&os_args[1..]);
    }
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `--instance NAME` before or after the command word, for every command that talks to a server; the name is
    // checked before anything is read or started.
    match boltty_client::instance::take_instance_flag(&mut args) {
        Ok(Some(name)) => {
            if let Err(error) = boltty_client::instance::check_name(&name) {
                eprintln!("boltty-cli: {}", error.message());
                return ExitCode::from(error.code());
            }
            let end = args.iter().position(|arg| arg == "--").unwrap_or(args.len());
            if args[..end].iter().any(|arg| arg == "--socket") {
                eprintln!("boltty-cli: {}", boltty_client::instance::BOTH_FLAGS);
                return ExitCode::from(2);
            }
            boltty_cli::set_instance(Some(name));
        }
        Ok(None) => boltty_cli::set_instance(None),
        Err(error) => {
            eprintln!("boltty-cli: {}", error.message());
            return ExitCode::from(error.code());
        }
    }
    // The editor's file reading takes its planted fault from boltty-edit's own variable.
    #[cfg(feature = "control-faults")]
    if std::env::var("BOLTTY_CONTROL_FAULT").as_deref() == Ok("binary-opened") {
        // SAFETY: nothing else runs yet in this process, so no other thread reads the environment while it changes.
        unsafe { std::env::set_var("BOLTTY_EDIT_FAULT", "binary-opened") };
    }
    let Some((first, rest)) = args.split_first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    // A session command may come after `--socket PATH`, as tmux takes `-S PATH` first.
    if first == "--socket"
        && let Some(command) =
            args.get(2).filter(|command| sessions::handles(command) || matches!(command.as_str(), "attach" | "run" | "windows" | "server" | "update-server"))
    {
        let rest: Vec<String> = args[..2].iter().chain(&args[3..]).cloned().collect();
        if command == "attach" {
            return attach::run(&rest);
        }
        if command == "run" {
            return run::run(&rest);
        }
        if command == "windows" {
            return boltty_cli::windows::run(&rest);
        }
        // `server` and `update-server` read their own arguments first and `--socket PATH` after them.
        if command == "server" || command == "update-server" {
            let moved: Vec<String> = args[3..].iter().chain(&args[..2]).cloned().collect();
            if command == "server" {
                return server_command::run(&moved);
            }
            return update_command::run(&moved);
        }
        return sessions::run(command, &rest);
    }
    // The planted fault of a gate build: one of the commands is left out.
    if first == "import-colors" && Faults::from_environment().is("parity-command-missing") {
        return unknown(first);
    }
    match first.as_str() {
        "agent" => status(agent_cli::main(rest)),
        "attach" => attach::run(rest),
        "connect" => {
            // The instance named is the far side's; it was checked above, before ssh runs.
            if let Some(name) = boltty_cli::instance() {
                boltty_client::remote::set_remote_instance(name);
            }
            boltty_cli::connect::run(rest)
        }
        "edit" => tui::run(rest).map_or_else(|message| failed(&message), |()| ExitCode::SUCCESS),
        "history" => status(history_cli::main(rest)),
        "hook" => hook::run(rest),
        "instance" => instance_cli::run(rest),
        "windows" => boltty_cli::windows::run(rest),
        "run" => run::run(rest),
        "import-colors" => status(colours::import_colors(rest)),
        "server" => server_command::run(rest),
        "update-server" => update_command::run(rest),
        "terminal-colors" => status(colours::terminal_colors(rest)),
        command if sessions::handles(command) => sessions::run(command, rest),
        _ => options(&args),
    }
}

/// What `COMMAND --help` and `COMMAND -h` print: the command's own lines of the usage text, or for a session command
/// the sessions text. `server` and `terminal-colors` take a word first, so `server stop --help` asks too. Nothing is
/// asked of the program for it: no server starts and no file is read. `agent` and `history` answer a help flag
/// themselves, and the bare program prints the whole usage text through `options`.
fn help_text(args: &[OsString]) -> Option<String> {
    let faults = Faults::from_environment();
    let word = |index: usize| args.get(index).and_then(|arg| arg.to_str());
    let is_help = |text: Option<&str>| matches!(text, Some("--help" | "-h"));
    let command = word(0)?;
    let takes_word = matches!(command, "server" | "terminal-colors");
    // `connect HOST --help` asks too: the host comes first (the planted fault `connect-help-after-host` misses it).
    let connect_asks = command == "connect"
        && !faults.is("connect-help-after-host")
        && args.iter().skip(1).any(|arg| is_help(arg.to_str()));
    if !(is_help(word(1)) || takes_word && is_help(word(2)) || connect_asks) {
        return None;
    }
    let mut text = String::from("usage: boltty-cli COMMAND\n");
    match command {
        "agent" | "history" => return None,
        // The planted fault: `mcp --help` falls through to `options` and prints the whole usage text.
        "mcp" if faults.is("help-mcp-full") => return None,
        _ if sessions::handles(command) => return Some(without_pane_commands(sessions::USAGE)),
        _ => {
            let lines: Vec<&str> = USAGE
                .lines()
                .filter(|line| line.trim_start().split([' ', ':']).next() == Some(command))
                .collect();
            if lines.is_empty() {
                return None;
            }
            text.push_str(&lines.join("\n"));
        }
    }
    Some(text)
}

/// A help text as printed. The planted fault `help-sessions-omitted` leaves out `close`, `switch` and `access`: their
/// lines in the sessions text, and their names in the top-level one.
fn without_pane_commands(text: &str) -> String {
    if !Faults::from_environment().is("help-sessions-omitted") {
        return text.to_owned();
    }
    text.replace(", close, switch, access", "")
        .lines()
        .filter(|line| !matches!(line.trim_start().split([' ', ':']).next(), Some("close" | "switch" | "access")))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The commands that take Boltty's own options before or after their name.
fn options(args: &[String]) -> ExitCode {
    let (mut serve_mcp, mut socket, mut config_path) = (false, None, None);
    let mut overrides = StartupOverrides::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "mcp" => serve_mcp = true,
            "--socket" => match args.next() {
                Some(path) => socket = Some(PathBuf::from(path)),
                None => return usage("--socket needs a path"),
            },
            "--config" => match args.next() {
                Some(path) => config_path = Some(PathBuf::from(path)),
                None => return usage("--config needs a path"),
            },
            "--version" | "-V" => {
                println!("boltty-cli {}", boltty_client::BUILD_VERSION);
                return ExitCode::SUCCESS;
            }
            "--help" | "-h" => {
                println!("{}", without_pane_commands(USAGE));
                return ExitCode::SUCCESS;
            }
            // Every Settings row's default as one JSON object {key: default}, the values Reset goes back to.
            "--print-defaults" => {
                println!("{}", serde_json::Value::Object(config::defaults_json()));
                return ExitCode::SUCCESS;
            }
            flag if overrides.parse_flag(flag) => {}
            other => return unknown(other),
        }
    }
    if !serve_mcp {
        return usage("say what to do");
    }
    let mut config = match Config::load(config_path.as_deref()) {
        Ok(config) => config,
        Err(message) => return failed(&message),
    };
    overrides.apply(&mut config);
    if config.post_ai {
        eprintln!("{}", boltty_core::POST_AI_REASON);
        return ExitCode::from(2);
    }
    let socket = match boltty_cli::server_socket(socket) {
        Ok(socket) => socket,
        Err(message) => return failed(&message),
    };
    match mcp::serve(&socket) {
        Ok(()) => ExitCode::SUCCESS,
        // The server's own refusal, with the same words and status as the local one above.
        // A Light server's refusal names the server and how to change its profile.
        Err(message) if message == boltty_core::POST_AI_REASON || message.starts_with("This server is a Light instance") => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
        Err(message) => failed(&message),
    }
}

fn unknown(argument: &str) -> ExitCode {
    eprintln!("boltty-cli: unknown argument: {argument}");
    ExitCode::from(2)
}

/// A command's own exit status, as the process's.
fn status(code: i32) -> ExitCode {
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}

fn usage(message: &str) -> ExitCode {
    eprintln!("boltty-cli: {message}\n{USAGE}");
    ExitCode::from(2)
}

fn failed(message: &str) -> ExitCode {
    eprintln!("boltty-cli: {message}");
    ExitCode::FAILURE
}
