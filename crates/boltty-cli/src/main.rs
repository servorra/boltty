//! boltty-cli: Boltty's commands. It opens no window and links no graphics library, so an agent's hook starts fast.

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use boltty_cli::{agent_cli, colours, history_cli, hook, logo, mcp, server_command, sessions, tui, update_command};
use boltty_client::faults::Faults;
use boltty_state::config::{self, Config, StartupOverrides};

const USAGE: &str = "usage: boltty-cli COMMAND
  server status [--socket PATH]: the session server's version, pid and pane count
  server stop [--socket PATH]: stop the session server and its shells
  server restart [--socket PATH]: stop it and start a new one
  connect HOST: the session server on HOST, over ssh: its version, pid and pane count
  update-server [--end-shells] [--socket PATH]: move the session server to the installed build, keeping its shells
  new [-d] [-s NAME] [-c DIR] [-- COMMAND...]: a new session; has, ls, rename, kill, detach, send, capture, wait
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
    if os_args.first().and_then(|arg| arg.to_str()) == Some("+logo") {
        return logo::run(&os_args[1..]);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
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
        && let Some(command) = args.get(2).filter(|command| sessions::handles(command))
    {
        let rest: Vec<String> = args[..2].iter().chain(&args[3..]).cloned().collect();
        return sessions::run(command, &rest);
    }
    // The planted fault of a gate build: one of the commands is left out.
    if first == "import-colors" && Faults::from_environment().is("parity-command-missing") {
        return unknown(first);
    }
    match first.as_str() {
        "agent" => status(agent_cli::main(rest)),
        "attach" => failed("attaching is not in this version"),
        "connect" => boltty_cli::connect::run(rest),
        "edit" => tui::run(rest).map_or_else(|message| failed(&message), |()| ExitCode::SUCCESS),
        "history" => status(history_cli::main(rest)),
        "hook" => hook::run(rest),
        "import-colors" => status(colours::import_colors(rest)),
        "server" => server_command::run(rest),
        "update-server" => update_command::run(rest),
        "terminal-colors" => status(colours::terminal_colors(rest)),
        command if sessions::handles(command) => sessions::run(command, rest),
        _ => options(&args),
    }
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
                println!("{USAGE}");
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
    let socket = match socket.map_or_else(boltty_core::platform::default_socket, Ok) {
        Ok(socket) => socket,
        Err(error) => return failed(&error.to_string()),
    };
    match mcp::serve(&socket) {
        Ok(()) => ExitCode::SUCCESS,
        // The server's own refusal, with the same words and status as the local one above.
        Err(message) if message == boltty_core::POST_AI_REASON => {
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
