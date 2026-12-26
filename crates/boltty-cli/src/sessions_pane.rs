//! The session commands typed inside one of the server's panes, where the server refuses owner rights: they go
//! through the pane door (`pane_commands`), tied to the pane the command runs in.
//!
//! `ls`, `has`, `new -s NAME` (which also switches this pane's window to it, unless -d), `switch NAME`, `rename OLD
//! NEW` (this pane's own session only), `detach` (this pane's window) and `access` (asks the window for rights over
//! this pane's session). With those rights, `send`, `capture` and `close` take a pane id of the session other than
//! this pane. A pane may not kill a session.
//!
//! Every request goes on a connection of its own: while AI features are off the server answers a pane's program
//! once per connection.

use std::{path::Path, process::ExitCode};

use base64::Engine as _;
use boltty_api::Client;
use boltty_core::CoreError;
use serde_json::{Value, json};

use crate::sessions::{Arguments, INPUT_LOST, Problem, failed, key_bytes, said, usage, words_and_rest};

/// A pane door request on a connection of its own.
fn call(socket: &Path, op: &str, args: &Value) -> Result<Value, CoreError> {
    let client = Client::connect_agent(socket).map_err(|e| CoreError {
        code: "transport_error".into(),
        message: format!("cannot reach the session server: {e}"),
    })?;
    let reply = client.exchange(4, op, args);
    client.disconnect();
    reply
}

/// A refused request as the command line says it; `no access` becomes what to do about it.
fn refused(error: &CoreError) -> Problem {
    if error.message.contains("no access") {
        return failed("this pane has no access to that session; run boltty-cli access");
    }
    failed(said(error))
}

/// The names the pane may see, and the ids.
fn listed(socket: &Path) -> Result<Vec<(String, Option<String>)>, Problem> {
    let reply = call(socket, "session_list", &json!({})).map_err(|e| refused(&e))?;
    Ok(reply["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            (s["tab_id"].as_str().unwrap_or_default().to_owned(), s["name"].as_str().map(str::to_owned))
        })
        .collect())
}

/// Runs `command` from inside a pane of the server at `socket`.
pub(crate) fn run(command: &str, args: &[String], socket: &Path) -> Result<ExitCode, Problem> {
    let mut parsed = Arguments::parse(
        args,
        &["-d", "--json", "--exit", "--input"],
        &["-s", "--title", "-c", "--size", "--text", "--history", "--timeout"],
        Some("--keys"),
    )?;
    match command {
        "ls" => {
            let sessions = listed(socket)?;
            if parsed.flag("--json") {
                let shown: Vec<Value> = sessions.iter().map(|(id, name)| json!({"tab_id": id, "name": name})).collect();
                println!("{}", json!({"sessions": shown}));
            } else {
                for (id, name) in sessions {
                    println!("{}", name.unwrap_or_else(|| format!("({id})")));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "value" => {
            crate::sessions::value_words(&mut parsed)?;
            Err(failed("values are the owner's; a program in one of the server's own panes cannot use them"))
        }
        "has" => {
            words_and_rest(&mut parsed);
            let name = parsed.exactly(1, "a session name")?[0].clone();
            let found = listed(socket)?.into_iter().any(|(id, n)| id == name || n.as_deref() == Some(name.as_str()));
            Ok(if found { ExitCode::SUCCESS } else { ExitCode::FAILURE })
        }
        "new" => {
            let name = parsed.value("-s").ok_or_else(|| usage("new from inside a pane needs -s NAME"))?.to_owned();
            if parsed.value("--title").is_some() {
                return Err(usage("--title is the owner's; from inside a pane use -s"));
            }
            if parsed.value("--size").is_some() {
                return Err(usage("--size is the owner's; a session started from inside a pane is 80x24 until it shows"));
            }
            let cwd = match parsed.value("-c") {
                Some(dir) => std::path::absolute(dir).map_err(|e| failed(format!("{dir}: {e}")))?,
                None => std::env::current_dir().map_err(|e| failed(format!("reading the current folder: {e}")))?,
            };
            let mut request = json!({"name": name, "cwd": cwd});
            if !parsed.command.is_empty() {
                request["argv"] = json!(parsed.command);
            }
            let reply = call(socket, "session_new", &request).map_err(|e| refused(&e))?;
            println!("{}", reply["tab_id"].as_str().unwrap_or_default());
            if !parsed.flag("-d") {
                call(socket, "session_switch", &json!({"name": name})).map_err(|e| refused(&e))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        "switch" => {
            words_and_rest(&mut parsed);
            let name = parsed.exactly(1, "a session name")?[0].clone();
            call(socket, "session_switch", &json!({"name": name})).map_err(|e| refused(&e))?;
            Ok(ExitCode::SUCCESS)
        }
        "rename" => {
            if parsed.words.len() < 2 {
                parsed.words.extend(std::mem::take(&mut parsed.command));
            }
            let words = parsed.exactly(2, "the old name and the new one")?.to_vec();
            call(socket, "session_rename_own", &json!({"name": words[1], "current": words[0]}))
                .map_err(|e| refused(&e))?;
            Ok(ExitCode::SUCCESS)
        }
        "detach" => {
            if !parsed.words.is_empty() || !parsed.command.is_empty() {
                return Err(usage("from inside a pane, detach takes no name: it detaches this pane's window"));
            }
            call(socket, "session_detach_own", &json!({})).map_err(|e| refused(&e))?;
            Ok(ExitCode::SUCCESS)
        }
        "access" => {
            let reply = call(socket, "session_access", &json!({})).map_err(|e| refused(&e))?;
            if reply["granted"] == true {
                println!("granted");
                Ok(ExitCode::SUCCESS)
            } else {
                println!("refused");
                Ok(ExitCode::FAILURE)
            }
        }
        "kill" => Err(failed("a pane may not kill a session; close one pane with boltty-cli close PANE")),
        "close" => {
            words_and_rest(&mut parsed);
            let pane = parsed.exactly(1, "a pane id")?[0].clone();
            call(socket, "session_close", &json!({"tab_id": pane})).map_err(|e| refused(&e))?;
            Ok(ExitCode::SUCCESS)
        }
        "send" => {
            words_and_rest(&mut parsed);
            let pane = parsed.exactly(1, "a pane id")?[0].clone();
            let text = parsed.value("--text").map(str::to_owned);
            let keys: Vec<String> = parsed.values("--keys").into_iter().map(str::to_owned).collect();
            if text.is_none() && keys.is_empty() {
                return Err(usage("send needs --text or --keys"));
            }
            let mut bytes = text.map(String::into_bytes).unwrap_or_default();
            for key in &keys {
                bytes.extend(key_bytes(key, false).ok_or_else(|| usage(format!("unknown key {key}")))?);
            }
            let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
            // Not sent again after an update of the server: this pane's access to the other session ended with it.
            call(socket, "session_send", &json!({"tab_id": pane, "data": data})).map_err(|error| {
                if error.code == "transport_error" { failed(INPUT_LOST) } else { refused(&error) }
            })?;
            Ok(ExitCode::SUCCESS)
        }
        "capture" => {
            words_and_rest(&mut parsed);
            let pane = parsed.exactly(1, "a pane id")?[0].clone();
            let reply = call(socket, "session_screen", &json!({"tab_id": pane})).map_err(|e| refused(&e))?;
            let lines = reply["lines"].as_array().cloned().unwrap_or_default();
            if parsed.flag("--json") {
                println!("{}", json!({"history": [], "screen": lines}));
            } else {
                for line in lines {
                    println!("{}", line.as_str().unwrap_or_default());
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        "wait" => Err(failed("wait is the owner's; from inside a pane it is not offered")),
        other => Err(usage(format!("unknown command {other}"))),
    }
}
