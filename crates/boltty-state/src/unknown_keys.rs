//! Keys in the config file that Boltty does not read. They are ignored, never a config error, and named in one
//! sentence for the window's status line and the error output, so a misspelt setting does not go unnoticed. Only
//! top-level keys count, and the fields of an `agents` entry (named `agents.<tool>.<field>`): a field Boltty does not
//! read inside an entry of `ai_models` or `language_servers` keeps that entry's error.
use std::path::Path;

/// How many keys the sentence names; the rest are counted.
const NAMED: usize = 3;
/// The longest key shown whole, in characters; a longer one shows its first 63 and "…".
const SHOWN: usize = 64;

/// A key Boltty does not read, with its line in config.xml (a JSON file's keys have none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownKey {
    pub name: String,
    pub line: Option<u32>,
}

/// Whether Boltty ignores `key`: it reads no setting of that name.
pub fn is_unknown(key: &str) -> bool {
    let single = serde_json::Value::Object(std::iter::once((key.to_owned(), serde_json::Value::Null)).collect());
    crate::config::Config::read_json(&single.to_string()).is_ok_and(|(_, ignored)| !ignored.is_empty())
}

/// The keys of a config file's text that Boltty does not read, in file order, less the ones it removed itself
/// ([`crate::retired`]). A file that does not parse names none: its parse error says what is wrong with it.
pub fn in_file(path: &Path, text: &str) -> Vec<UnknownKey> {
    // The planted fault `retired-key-named` names a removed setting like any other unknown key.
    let name_retired = crate::faults::planted("retired-key-named");
    // The planted fault `typo-silenced` ignores a key Boltty never had without a word.
    let name_others = !crate::faults::planted("typo-silenced");
    let named = |key: &str| {
        is_unknown(key) && if crate::retired::is_retired(&[key]) { name_retired } else { name_others }
    };
    let mut unknown: Vec<UnknownKey> = if crate::config::is_json_path(path) {
        let Ok(serde_json::Value::Object(object)) = serde_json::from_str(text) else {
            return Vec::new();
        };
        object
            .keys()
            .filter(|key| named(key))
            .map(|key| UnknownKey { name: key.clone(), line: None })
            .collect()
    } else {
        let Ok(entries) = crate::config_xml::parse(text) else {
            return Vec::new();
        };
        entries
            .into_iter()
            .filter(|entry| named(&entry.key))
            .map(|entry| UnknownKey { name: entry.key, line: Some(entry.line) })
            .collect()
    };
    if name_others {
        unknown.extend(agent_fields(path, text));
    }
    unknown
}

/// The fields an `agents` entry may hold.
const AGENT_FIELDS: [&str; 7] = [
    "name",
    "command",
    "acp_command",
    "resume_command",
    "resume_conversation_command",
    "conversation_file",
    "conversation_field",
];

/// The fields of the `agents` entries that Boltty does not read, in file order, each named `agents.<tool>.<field>`
/// (the tool's name, or its place from 1 when it has none). The planted fault `agents-prompt-key-ok` names none.
fn agent_fields(path: &Path, text: &str) -> Vec<UnknownKey> {
    if crate::faults::planted("agents-prompt-key-ok") {
        return Vec::new();
    }
    let name = |tool: Option<&str>, place: usize, field: &str| {
        format!("agents.{}.{field}", tool.map_or_else(|| (place + 1).to_string(), str::to_owned))
    };
    let mut out = Vec::new();
    if crate::config::is_json_path(path) {
        let Ok(serde_json::Value::Object(object)) = serde_json::from_str::<serde_json::Value>(text) else { return out };
        for (place, entry) in object.get("agents").and_then(|v| v.as_array()).into_iter().flatten().enumerate() {
            let Some(entry) = entry.as_object() else { continue };
            let tool = entry.get("name").and_then(|v| v.as_str());
            for field in entry.keys().filter(|field| !AGENT_FIELDS.contains(&field.as_str())) {
                out.push(UnknownKey { name: name(tool, place, field), line: None });
            }
        }
    } else {
        let Ok(document) = roxmltree::Document::parse(text) else { return out };
        for agents in document.root_element().children().filter(|node| node.has_tag_name("agents")) {
            for (place, entry) in agents.children().filter(roxmltree::Node::is_element).enumerate() {
                let fields: Vec<_> = entry.children().filter(roxmltree::Node::is_element).collect();
                let tool = fields.iter().find(|field| field.has_tag_name("name")).and_then(|field| field.text()).map(str::trim);
                for field in fields.iter().filter(|field| !AGENT_FIELDS.contains(&field.tag_name().name())) {
                    let line = document.text_pos_at(field.range().start).row;
                    out.push(UnknownKey { name: name(tool, place, field.tag_name().name()), line: Some(line) });
                }
            }
        }
    }
    out
}

/// The planted fault `server-unknown-key-fails`: in the session server (`--server`) a file with an unknown key is a
/// config error again.
pub(crate) fn server_rejects(path: &Path, text: &str) -> Result<(), String> {
    if crate::faults::planted("server-unknown-key-fails")
        && std::env::args_os().any(|argument| argument == "--server")
        && let Some(first) = in_file(path, text).first()
    {
        return Err(crate::config::unknown_field(&first.name));
    }
    Ok(())
}

/// The sentence that names `unknown`, or None when there is nothing to name.
pub fn notice(unknown: &[UnknownKey]) -> Option<String> {
    // The planted fault `unknown-key-silent` ignores the keys without a word.
    if unknown.is_empty() || crate::faults::planted("unknown-key-silent") {
        return None;
    }
    // The planted fault `notice-uncapped` names every key, in full.
    let uncapped = crate::faults::planted("notice-uncapped");
    let count = if uncapped { unknown.len() } else { unknown.len().min(NAMED) };
    let named: Vec<String> = unknown[..count]
        .iter()
        .map(|key| {
            let name = shown(&key.name, uncapped);
            match key.line {
                Some(line) => format!("\"{name}\" (line {line})"),
                None => format!("\"{name}\""),
            }
        })
        .collect();
    let more = unknown.len() - count;
    let listed = match (named.as_slice(), more) {
        ([only], 0) => only.clone(),
        (_, 0) => {
            let (last, rest) = named.split_last()?;
            format!("{} and {last}", rest.join(", "))
        }
        _ => format!("{} and {more} more", named.join(", ")),
    };
    Some(if unknown.len() == 1 {
        format!("Unknown setting {listed} in the config file is ignored; remove it or check its spelling")
    } else {
        format!("Unknown settings {listed} in the config file are ignored; remove them or check their spelling")
    })
}

/// The sentence for a config file's text ([`in_file`], [`notice`]).
pub fn file_notice(path: &Path, text: &str) -> Option<String> {
    notice(&in_file(path, text))
}

/// A key as the sentence shows it: control characters and the characters that reorder or break a line are replaced
/// with U+FFFD (a JSON key can hold any of them), and a long key is cut.
fn shown(name: &str, uncapped: bool) -> String {
    // The planted fault `notice-name-raw` shows the key as written.
    let raw = crate::faults::planted("notice-name-raw");
    let clean: String = name
        .chars()
        .map(|c| if !raw && unsafe_to_show(c) { '\u{fffd}' } else { c })
        .collect();
    if uncapped || clean.chars().count() <= SHOWN {
        return clean;
    }
    let mut cut: String = clean.chars().take(SHOWN - 1).collect();
    cut.push('…');
    cut
}

fn unsafe_to_show(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}')
        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod agent_field_tests {
    use super::*;

    #[test]
    fn an_agents_entry_keeps_its_tool_and_names_its_unknown_fields() {
        let json = r#"{"agents":[{"name":"Alpha","command":"alpha","system_prompt":"Be brief.","system_prompt_mode":"replace","prompt_flag":"--system-prompt"},{"name":"Beta","command":"beta"}]}"#;
        let config = crate::config::Config::window_from_json(json).expect("the file applies");
        assert_eq!(config.agents.iter().map(|a| (a.name.as_str(), a.command.as_str())).collect::<Vec<_>>(), [("Alpha", "alpha"), ("Beta", "beta")]);
        let names: Vec<String> = in_file(Path::new("config.json"), json).into_iter().map(|key| key.name).collect();
        assert_eq!(names, ["agents.Alpha.system_prompt", "agents.Alpha.system_prompt_mode", "agents.Alpha.prompt_flag"]);
        let xml = "<boltty version=\"1\">\n<agents>\n<agent><name>Alpha</name><command>alpha</command>\n<prompt_flag>-p</prompt_flag></agent>\n</agents>\n</boltty>\n";
        assert!(crate::config_xml::load(xml).is_ok());
        assert_eq!(in_file(Path::new("config.xml"), xml), [UnknownKey { name: "agents.Alpha.prompt_flag".into(), line: Some(4) }]);
        let missing = r#"{"agents":[{"name":"Alpha","system_prompt":"x"}]}"#;
        assert!(crate::config::Config::window_from_json(missing).unwrap_err().starts_with("each agents entry must have"));
    }
}
