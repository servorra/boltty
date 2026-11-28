//! Reads a settings file the way Boltty does and prints AI help's settings from it as one JSON object, for the
//! gate (scripts/ai-help/gate_ai_config.py, whose docstring holds the contract).

use std::{path::Path, process::ExitCode};

use boltty_state::{config, config_xml};
use serde_json::{Value, json};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [flag, path] = args.as_slice() else {
        eprintln!("ai_config_probe: usage: ai_config_probe --file PATH");
        return ExitCode::from(2);
    };
    if flag != "--file" {
        eprintln!("ai_config_probe: usage: ai_config_probe --file PATH");
        return ExitCode::from(2);
    }
    let path = Path::new(path);
    let read = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display())).and_then(|text| {
        if config::is_json_path(path) {
            config::Config::window_from_json(&text)
        } else {
            config_xml::load(&text).map(|(config, _)| config)
        }
    });
    let out = match read {
        Ok(config) => json!({"ok": true, "error": null, "ai": config.ai.to_json()}),
        Err(error) => json!({"ok": false, "error": error, "ai": Value::Null}),
    };
    println!("{out}");
    ExitCode::SUCCESS
}
