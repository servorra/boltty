//! Reads a settings file the way Boltty does and prints AI help's settings from it as one JSON object, for the
//! gates (scripts/ai-help/gate_ai_config.py and the sign-in and system prompt gates, whose docstrings hold the
//! contract). Also reads a model name, the route a name takes, the system blocks a model receives and the one-time
//! rename of old model names.
//!
//! Usage, one form per run:
//!   ai_config_probe --file F
//!       {"ok": true, "error": null, "ai": AI} or {"ok": false, "error": TEXT, "ai": null}
//!   ai_config_probe --name TEXT
//!       {"ok": true, "auth": "key"|"signin"|null, "provider": P, "model": M} or {"ok": false, "error": TEXT}
//!   ai_config_probe --file F --resolve NAME [--keys P,P] [--signins P,P]
//!       {"ok": true, "name": FULL} or {"ok": false, "error": TEXT}
//!   ai_config_probe --file F --compose ask|panel --model NAME
//!       {"ok": true, "system": [BLOCK, ...]} or {"ok": false, "error": TEXT}
//!   ai_config_probe --file F --migrate
//!       {"ok": true, "changed": BOOL, "text": TEXT}: the file's text after the rename; the file is not written

use std::{collections::HashMap, path::Path, process::ExitCode};

use boltty_state::{
    ai_config::{self, AiConfig, ModelName},
    config, config_xml,
    prompt_stack::{self, Feature},
};
use serde_json::json;

const USAGE: &str = "ai_config_probe: usage: ai_config_probe --file PATH [--resolve NAME [--keys P,..] [--signins P,..] \
                     | --compose ask|panel --model NAME | --migrate] | --name TEXT";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut flags: HashMap<&str, &str> = HashMap::new();
    let mut words = args.iter().map(String::as_str);
    while let Some(flag) = words.next() {
        match flag {
            "--migrate" => {
                flags.insert(flag, "");
            }
            "--file" | "--name" | "--resolve" | "--keys" | "--signins" | "--compose" | "--model" => {
                let Some(value) = words.next() else { return usage() };
                flags.insert(flag, value);
            }
            _ => return usage(),
        }
    }
    let out = match (flags.get("--file"), flags.get("--name")) {
        (None, Some(name)) if flags.len() == 1 => match ModelName::parse(name) {
            Ok(parsed) => json!({
                "ok": true,
                "auth": parsed.auth.map(|auth| auth.word()),
                "provider": parsed.provider,
                "model": parsed.model,
            }),
            Err(error) => json!({"ok": false, "error": error}),
        },
        (Some(path), None) => {
            let path = Path::new(path);
            if flags.contains_key("--migrate") {
                match std::fs::read_to_string(path) {
                    Ok(text) => match ai_config::full_names_in_text(&text, config::is_json_path(path)) {
                        Some(new) => json!({"ok": true, "changed": true, "text": new}),
                        None => json!({"ok": true, "changed": false, "text": text}),
                    },
                    Err(error) => json!({"ok": false, "error": format!("{}: {error}", path.display())}),
                }
            } else {
                match read(path) {
                    Err(error) => json!({"ok": false, "error": error, "ai": null}),
                    Ok(ai) => {
                        if let Some(name) = flags.get("--resolve") {
                            let listed = |flag: &str| -> Vec<String> {
                                flags.get(flag).map_or_else(Vec::new, |list| {
                                    list.split(',').map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned).collect()
                                })
                            };
                            let (keys, signins) = (listed("--keys"), listed("--signins"));
                            match AiConfig::route(name, &|p| keys.iter().any(|k| k == p), &|p| signins.iter().any(|s| s == p)) {
                                Ok(full) => json!({"ok": true, "name": full}),
                                Err(error) => json!({"ok": false, "error": error}),
                            }
                        } else if let Some(feature) = flags.get("--compose") {
                            let feature = match *feature {
                                "ask" => Feature::Ask,
                                "panel" => Feature::Panel,
                                _ => return usage(),
                            };
                            let Some(name) = flags.get("--model") else { return usage() };
                            match ai.models.iter().find(|model| model.name == *name) {
                                Some(model) => json!({"ok": true, "system": prompt_stack::system_blocks(&ai, model, feature)}),
                                None => json!({"ok": false, "error": format!("{name} is not in ai_models")}),
                            }
                        } else {
                            json!({"ok": true, "error": null, "ai": ai.to_json()})
                        }
                    }
                }
            }
        }
        _ => return usage(),
    };
    println!("{out}");
    ExitCode::SUCCESS
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}

/// AI help's settings in a file, read as Boltty reads them: config.xml, or the JSON form for a .json file.
fn read(path: &Path) -> Result<AiConfig, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let config = if config::is_json_path(path) {
        config::Config::window_from_json(&text)
    } else {
        config_xml::load(&text).map(|(config, _)| config)
    }?;
    Ok(config.ai)
}
