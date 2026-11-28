//! Drives boltty-state's `ai_help_view` for the gate (scripts/ai-help/gate_ai_view.py, whose docstring holds the
//! contract): `parse` reads an answer on stdin, `visible --post-ai true|false` prints what AI help shows.

use std::{io::Read, process::ExitCode};

use boltty_state::ai_help_view::{Parsed, parse_ask, visible};
use serde_json::{Value, json};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["parse"] => {
            let mut answer = String::new();
            if std::io::stdin().read_to_string(&mut answer).is_err() {
                eprintln!("ai_view_probe: the answer on stdin is not UTF-8");
                return ExitCode::from(2);
            }
            let parsed = parse_ask(&answer);
            let message = parsed.message();
            let (kind, command, explain, reason) = match parsed {
                Parsed::Command { command, explain } => ("command", json!(command), json!(explain), Value::Null),
                Parsed::Coding { reason } => ("coding", Value::Null, Value::Null, json!(reason)),
                Parsed::NoCommand => ("none", Value::Null, Value::Null, Value::Null),
                Parsed::Several => ("several", Value::Null, Value::Null, Value::Null),
                Parsed::Control => ("control", Value::Null, Value::Null, Value::Null),
                Parsed::Long => ("long", Value::Null, Value::Null, Value::Null),
            };
            json!({"kind": kind, "command": command, "explain": explain, "reason": reason, "message": message})
        }
        ["visible", "--post-ai", flag @ ("true" | "false")] => {
            let shown = visible(*flag == "true");
            json!({"switch_segments": shown.switch_segments, "chip": shown.chip, "panel_rows": shown.panel_rows,
                   "ask_about_this": shown.ask_about_this})
        }
        _ => {
            eprintln!("ai_view_probe: usage: ai_view_probe parse | visible --post-ai true|false");
            return ExitCode::from(2);
        }
    };
    println!("{out}");
    ExitCode::SUCCESS
}
