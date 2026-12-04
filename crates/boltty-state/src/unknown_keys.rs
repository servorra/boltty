//! Keys in the config file that Boltty does not read. They are ignored, never a config error, and named in one
//! sentence for the window's status line and the error output, so a misspelt setting does not go unnoticed. Only
//! top-level keys count: a field Boltty does not read inside an entry of `agents`, `ai_models` or `language_servers`
//! keeps that entry's error.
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

/// The keys of a config file's text that Boltty does not read, in file order, with a retired colour token in
/// `colors` named as `colors.TOKEN` where it stands. A file that does not parse names none: its parse error says
/// what is wrong with it.
pub fn in_file(path: &Path, text: &str) -> Vec<UnknownKey> {
    // The planted fault `old-colour-silent` ignores a retired colour without a word.
    let name_retired = !crate::faults::planted("old-colour-silent");
    if crate::config::is_json_path(path) {
        let Ok(serde_json::Value::Object(object)) = serde_json::from_str(text) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for (key, value) in &object {
            if key == "colors" && name_retired {
                let retired = value.as_object().into_iter().flat_map(|colors| colors.keys());
                found.extend(
                    retired
                        .filter(|token| crate::themes::is_retired_color(token))
                        .map(|token| UnknownKey { name: format!("colors.{token}"), line: None }),
                );
            } else if is_unknown(key) {
                found.push(UnknownKey { name: key.clone(), line: None });
            }
        }
        found
    } else {
        let Ok(entries) = crate::config_xml::parse(text) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        for entry in entries {
            if entry.key == "colors" && name_retired {
                found.extend(retired_colors_xml(text, entry.line));
            } else if is_unknown(&entry.key) {
                found.push(UnknownKey { name: entry.key, line: Some(entry.line) });
            }
        }
        found
    }
}

/// The retired colour tokens inside the `<colors>` element that starts on line `line` of config.xml text, each with
/// its own line.
fn retired_colors_xml(text: &str, line: u32) -> Vec<UnknownKey> {
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return Vec::new();
    };
    let line_of = |node: roxmltree::Node| doc.text_pos_at(node.range().start).row;
    doc.root_element()
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "colors" && line_of(*node) == line)
        .flat_map(|colors| colors.children().filter(|node| node.is_element()))
        .filter(|node| crate::themes::is_retired_color(node.tag_name().name()))
        .map(|node| UnknownKey { name: format!("colors.{}", node.tag_name().name()), line: Some(line_of(node)) })
        .collect()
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
