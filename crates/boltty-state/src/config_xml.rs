//! config.xml: one root `<boltty version="1">`, one element per setting (docs/config.md).
//!
//! Boltty keeps a setting document as an ordered JSON object in memory (the shape `Config::from_json`
//! validates); this module reads config.xml into that document, with the line of every setting, and
//! writes the document back as XML. It also moves an old config.json to config.xml.
use serde_json::{Map, Number, Value};
use std::{fs, io::Write, path::Path};

/// Settings whose element text is true or false.
const BOOL: [&str; 23] =["ai_auto_compact", "window_copy_mode", "extended_keys", "change_counts", "session_menu_entries", "attach_forward_clipboard", "first_start_logo", "post_ai", "ai_features_asked", "compose_spell_check", "compose_send_enter",
    "osc52_write", "osc52_read", "restore_layout", "animations", "smooth_scrolling", "rails", "history", "ai_send_shell_folder", "font_ligatures",
    "ask_before_closing", "keep_shells_on_upgrade", "reopen_windows"];
/// Settings written as whole numbers.
const INT: [&str; 32] = ["columns", "rows", "max_terminals", "scrollback_lines", "shell_output_mib", "finished_output_mib", "restore_scrollback_lines", "restore_save_seconds", "notify_after_seconds", "history_days", "history_output_kib", "log_file_mib", "log_keep_days",
    "cursor_blink_time_ms", "cursor_blink_timeout_s", "new_window_panes", "ai_context_lines", "ai_block_lines",
    "ai_connect_timeout_s", "ai_first_word_timeout_s", "ai_idle_timeout_s",
    "ai_answer_timeout_s", "ai_answer_kib", "ai_max_tokens", "ai_tool_turns", "ai_compact_at", "ai_compact_keep_tokens",
    "ai_compact_idle_minutes", "ai_compact_idle_share", "ai_retry_max", "ai_conversation_days", "ai_conversation_mib"];
/// Settings written as decimal numbers (stored as f32, written as the shortest decimal that reads back).
const NUM: [&str; 5] = ["font_size", "font_size_pt", "opacity", "cell_width_scale", "cell_height_scale"];

pub fn is_bool(key: &str) -> bool { BOOL.contains(&key) || crate::editor_config::is_bool(key) }
pub fn is_int(key: &str) -> bool { INT.contains(&key) || crate::editor_config::is_int(key) }
pub fn is_number(key: &str) -> bool { NUM.contains(&key) || key == "editor_font_size" }

/// One setting as read from the file, with its 1-based line.
#[derive(Clone, Debug)]
pub struct Entry { pub key: String, pub value: Value, pub line: u32 }

/// An element Boltty does not read is held in the document as `{"#xml": its text}`, so a save writes it back as the
/// user wrote it, whatever it holds. "#xml" is not an element name, so no config.xml gives this value to a setting.
const RAW_XML: &str = "#xml";

fn raw_element(value: &Value) -> Option<&str> {
    value.as_object().filter(|object| object.len() == 1)?.get(RAW_XML)?.as_str()
}

/// The document value of an unknown element whose text is `raw`: null, which `write` leaves out, when the text does
/// not stand on its own (it uses a namespace declared outside it).
fn unknown_value(raw: &str) -> Value {
    if roxmltree::Document::parse(&format!("<boltty>{raw}</boltty>")).is_err() {
        return Value::Null;
    }
    Value::Object(std::iter::once((RAW_XML.to_owned(), Value::String(raw.to_owned()))).collect())
}

/// The settings of a config.xml text, in file order. Errors read "line N: ...".
pub fn parse(text: &str) -> Result<Vec<Entry>, String> {
    let doc = roxmltree::Document::parse(text)
        .map_err(|e| cut_short(text, &e).unwrap_or_else(|| format!("line {}: {}", e.pos().row, plain(&e.to_string()))))?;
    let line = |node: roxmltree::Node| doc.text_pos_at(node.range().start).row;
    let root = doc.root_element();
    if root.tag_name().name() != "boltty" {
        return Err(format!("line {}: the root element must be <boltty>, not <{}>", line(root), root.tag_name().name()));
    }
    if let Some(version) = root.attribute("version") && version.trim() != "1" {
        return Err(format!("line {}: version {version} is newer than this Boltty reads (1)", line(root)));
    }
    let mut out: Vec<Entry> = Vec::new();
    for node in root.children() {
        if node.is_text() {
            if node.text().is_some_and(|t| !t.trim().is_empty()) { return Err(format!("line {}: text outside a setting", line(node))); }
            continue;
        }
        if !node.is_element() { continue; }
        let key = node.tag_name().name().to_owned();
        let unknown = crate::unknown_keys::is_unknown(&key);
        if let Some(earlier) = out.iter_mut().find(|e| e.key == key) {
            // An unknown element written twice is still only ignored; both are kept for a save.
            if unknown && let Some(first) = raw_element(&earlier.value) {
                earlier.value = unknown_value(&format!("{first}\n  {}", &text[node.range()]));
                continue;
            }
            return Err(format!("line {}: {key} is set twice", line(node)));
        }
        let value = if unknown {
            unknown_value(&text[node.range()])
        } else {
            element_value(&key, node).map_err(|e| format!("line {}: {e}", line(node)))?
        };
        out.push(Entry { key, value, line: line(node) });
    }
    Ok(out)
}

/// How many places a file that ends too early is tried at for its last whole setting.
const CUT_TRIES: usize = 256;

/// The error of a file that ends in the middle, as one does whose writing was broken off: the line its unfinished part
/// begins on, the setting it ends in and the last whole one before it. None for any other file.
fn cut_short(text: &str, error: &roxmltree::Error) -> Option<String> {
    let text = text.trim_end();
    let at_end = matches!(error, roxmltree::Error::UnclosedRootNode | roxmltree::Error::UnexpectedEndOfStream)
        || error.pos().row as usize == text.lines().count();
    if !at_end || text.ends_with("</boltty>") {
        return None;
    }
    // The longest start of the file that is well-formed once <boltty> is closed after it.
    let (end, last) = text.rmatch_indices('>').take(CUT_TRIES).find_map(|(at, _)| {
        let whole = format!("{}</boltty>", &text[..=at]);
        let doc = roxmltree::Document::parse(&whole).ok()?;
        let last = doc.root_element().children().rfind(|node| node.is_element());
        Some((at + 1, last.map(|node| node.tag_name().name().to_owned())))
    })?;
    let rest = text[end..].trim_start();
    let line = text[..text.len() - rest.len()].matches('\n').count() + 1;
    let name: String = rest.strip_prefix('<').unwrap_or_default().chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    let place = if name.is_empty() { "before </boltty>".to_owned() } else { format!("inside {name}") };
    let read = last.map_or("no setting could be read".to_owned(), |key| format!("the last setting that could be read is {key}"));
    Some(format!("line {line}: the file is not complete: it ends {place}, and {read}"))
}

/// roxmltree ends its messages with " at ROW:COL"; the line is given in front instead.
fn plain(message: &str) -> String {
    match message.rsplit_once(" at ") {
        Some((head, tail)) if tail.split(':').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) => head.to_owned(),
        _ => message.to_owned(),
    }
}

fn text_of(node: roxmltree::Node) -> Result<String, String> {
    let mut text = String::new();
    for child in node.children() {
        if child.is_element() { return Err(format!("<{}> holds text, not <{}>", node.tag_name().name(), child.tag_name().name())); }
        if let Some(t) = child.text() && child.is_text() { text.push_str(t); }
    }
    Ok(text.trim().to_owned())
}

fn elements<'a, 'i>(node: roxmltree::Node<'a, 'i>) -> Result<Vec<roxmltree::Node<'a, 'i>>, String> {
    let mut out = Vec::new();
    for child in node.children() {
        if child.is_element() { out.push(child); }
        else if child.is_text() && child.text().is_some_and(|t| !t.trim().is_empty()) {
            return Err(format!("<{}> holds elements, not text", node.tag_name().name()));
        }
    }
    Ok(out)
}

fn element_value(key: &str, node: roxmltree::Node) -> Result<Value, String> {
    let named = |n: roxmltree::Node, want: &str| -> Result<String, String> {
        if n.tag_name().name() != want { return Err(format!("<{key}> holds <{want}> elements, not <{}>", n.tag_name().name())); }
        text_of(n)
    };
    Ok(match key {
        "tools" => Value::Array(elements(node)?.into_iter().map(|n| named(n, "tool").map(Value::String)).collect::<Result<_, _>>()?),
        "close_without_asking" | "restore_programs" => Value::Array(elements(node)?.into_iter().map(|n| named(n, "program").map(Value::String)).collect::<Result<_, _>>()?),
        "colors" => Value::Object(elements(node)?.into_iter().map(|n| Ok((n.tag_name().name().to_owned(), Value::String(text_of(n)?)))).collect::<Result<_, String>>()?),
        "terminal_colors" => {
            let mut object = Map::new();
            for n in elements(node)? {
                let name = n.tag_name().name();
                let value = if name == "ansi" {
                    Value::Array(elements(n)?.into_iter().map(|c| named(c, "color").map(Value::String)).collect::<Result<_, _>>()?)
                } else { Value::String(text_of(n)?) };
                object.insert(name.to_owned(), value);
            }
            Value::Object(object)
        }
        "agents" | "ai_models" | "ai_endpoints" => Value::Array(elements(node)?.into_iter().map(|agent| {
            let item = match key { "agents" => "agent", "ai_models" => "ai_model", _ => "ai_endpoint" };
            if agent.tag_name().name() != item { return Err(format!("<{key}> holds <{item}> elements, not <{}>", agent.tag_name().name())); }
            let mut object = Map::new();
            for field in elements(agent)? { object.insert(field.tag_name().name().to_owned(), Value::String(text_of(field)?)); }
            Ok(Value::Object(object))
        }).collect::<Result<_, String>>()?),
        "language_servers" => language_servers(node)?,
        "instances" => instances(node)?,
        // One element per provider, holding <prompt> and <mode>; Config names a wrong provider or field.
        "ai_provider_prompts" => Value::Object(elements(node)?.into_iter().map(|provider| {
            let fields = elements(provider)?.into_iter().map(|field| Ok((field.tag_name().name().to_owned(), Value::String(text_of(field)?))))
                .collect::<Result<Map<_, _>, String>>()?;
            Ok((provider.tag_name().name().to_owned(), Value::Object(fields)))
        }).collect::<Result<_, String>>()?),
        _ => scalar(key, &text_of(node)?),
    })
}

/// `<instances>`: one `<instance name="NAME" profile="PROFILE">` per server instance, holding its own settings as
/// elements and `<driven_from>` as a list of `<instance>` names (crate::instances).
fn instances(node: roxmltree::Node) -> Result<Value, String> {
    let mut list = Vec::new();
    for instance in elements(node)? {
        if instance.tag_name().name() != "instance" {
            return Err(format!("<instances> holds <instance> elements, not <{}>", instance.tag_name().name()));
        }
        let mut object = Map::new();
        for attribute in instance.attributes() {
            match attribute.name() {
                "name" | "profile" => { object.insert(attribute.name().to_owned(), Value::String(attribute.value().to_owned())); }
                other => return Err(format!("<instance> takes the attributes name and profile, not {other}")),
            }
        }
        for field in elements(instance)? {
            let key = field.tag_name().name();
            let value = if key == "driven_from" {
                Value::Array(elements(field)?.into_iter().map(|n| {
                    if n.tag_name().name() != "instance" {
                        return Err(format!("<driven_from> holds <instance> elements, not <{}>", n.tag_name().name()));
                    }
                    text_of(n).map(Value::String)
                }).collect::<Result<_, _>>()?)
            } else { scalar(key, &text_of(field)?) };
            object.insert(key.to_owned(), value);
        }
        list.push(Value::Object(object));
    }
    Ok(Value::Array(list))
}

/// `<language_servers>`: one element per language holding `<command>` of `<arg>`s, `<root_markers>` of `<marker>`s,
/// and `<initialization_options>` and `<settings>` as JSON text. Other elements are kept as text, so Config names
/// them in its error.
fn language_servers(node: roxmltree::Node) -> Result<Value, String> {
    let mut languages = Map::new();
    for language in elements(node)? {
        let name = language.tag_name().name();
        let mut entry = Map::new();
        for field in elements(language)? {
            let key = field.tag_name().name();
            let list = |item: &str| -> Result<Value, String> {
                let mut words = Vec::new();
                for word in elements(field)? {
                    if word.tag_name().name() != item {
                        return Err(format!("<{key}> of <{name}> holds <{item}> elements, not <{}>", word.tag_name().name()));
                    }
                    words.push(Value::String(text_of(word)?));
                }
                Ok(Value::Array(words))
            };
            let value = match key {
                "command" => list("arg")?,
                "root_markers" => list("marker")?,
                "initialization_options" | "settings" => {
                    let text = text_of(field)?;
                    serde_json::from_str(&text)
                        .map_err(|_| format!("<{key}> of <{name}> must hold JSON, for example {{\"check\": true}}"))?
                }
                _ => Value::String(text_of(field)?),
            };
            entry.insert(key.to_owned(), value);
        }
        languages.insert(name.to_owned(), Value::Object(entry));
    }
    Ok(Value::Object(languages))
}

/// A scalar's JSON value: booleans and numbers by the setting's type; anything else stays text,
/// so Config's own checks name the setting and the kind of value it needs.
pub fn scalar(key: &str, text: &str) -> Value {
    if is_bool(key) {
        return match text { "true" => Value::Bool(true), "false" => Value::Bool(false), _ => Value::String(text.into()) };
    }
    if is_int(key) || is_number(key) {
        if let Ok(n) = text.parse::<u64>() { return Value::Number(n.into()); }
        if let Ok(n) = text.parse::<i64>() { return Value::Number(n.into()); }
        if let Some(n) = text.parse::<f64>().ok().and_then(Number::from_f64) { return Value::Number(n); }
    }
    Value::String(text.into())
}

pub fn document(entries: &[Entry]) -> Value {
    Value::Object(entries.iter().map(|e| (e.key.clone(), e.value.clone())).collect())
}

/// Validates a config.xml text: the window's Config, and the document it came from. A bad value's
/// error names its line ("line 3: opacity must be ...").
pub fn load(text: &str) -> Result<(crate::config::Config, Value), String> {
    load_entries(&parse(text)?)
}

/// Whether a bad value of this setting falls back to its default on its own, the other settings kept: three of the
/// window's (`tools_panel_side` falls back to Auto, where the panel has always been), the editor's and the language servers' (editor-plan.md 13.1, a range error names the key and keeps the
/// rest of the file), and `editor_project_servers`, which is not a setting at all.
pub(crate) fn is_soft(key: &str) -> bool {
    matches!(key, "new_window_panes" | "tab_groups" | "tools_panel_side" | crate::config::PROJECT_SERVERS_KEY)
        || crate::editor_config::owns(key)
}

/// As `load`, except that a bad value of a soft setting ([`is_soft`], and only that) is left out: the Config and
/// document hold the other settings, and the third item is the bad values' errors ("line 3: ...",
/// joined with "; " when there are several).
pub fn load_soft(text: &str) -> Result<(crate::config::Config, Value, Option<String>), String> {
    let entries = parse(text)?;
    let error = match load_entries(&entries) { Ok((config, doc)) => return Ok((config, doc, None)), Err(error) => error };
    let own_error = |entry: &Entry| {
        let single = Value::Object(std::iter::once((entry.key.clone(), entry.value.clone())).collect());
        crate::config::Config::from_json(&single.to_string()).err()
    };
    let bad: Vec<(&Entry, String)> = entries.iter()
        .filter(|entry| is_soft(&entry.key))
        .filter_map(|entry| own_error(entry).map(|own| (entry, own)))
        .collect();
    if bad.is_empty() { return Err(error); }
    let rest: Vec<Entry> = entries.iter().filter(|entry| !bad.iter().any(|(b, _)| b.key == entry.key)).cloned().collect();
    let soft = load_entries(&rest).map_err(|_| error.clone())?;
    let message = bad.iter().map(|(entry, own)| format!("line {}: {own}", entry.line)).collect::<Vec<_>>().join("; ");
    Ok((soft.0, soft.1, Some(message)))
}

fn load_entries(entries: &[Entry]) -> Result<(crate::config::Config, Value), String> {
    let doc = document(entries);
    match crate::config::Config::window_from_json(&doc.to_string()) {
        Ok(config) => Ok((config, doc)),
        Err(error) => {
            for entry in entries {
                let single = Value::Object(std::iter::once((entry.key.clone(), entry.value.clone())).collect());
                if let Err(own) = crate::config::Config::from_json(&single.to_string()) {
                    return Err(format!("line {}: {own}", entry.line));
                }
            }
            Err(error)
        }
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c { '&' => out.push_str("&amp;"), '<' => out.push_str("&lt;"), '>' => out.push_str("&gt;"), _ => out.push(c) }
    }
    out
}

/// The text of a scalar: true | false, whole numbers in decimal, decimal settings as the shortest
/// decimal that reads back as the same f32 (0.85, 1.25, 18), strings escaped.
pub fn scalar_text(key: &str, value: &Value) -> String {
    match value {
        Value::Bool(b) => b.to_string(),
        Value::Number(n) if is_number(key) => match n.as_f64() { Some(f) if f.is_finite() => format!("{}", f as f32), _ => n.to_string() },
        Value::Number(n) => n.to_string(),
        Value::String(s) => escape(s),
        other => escape(&other.to_string()),
    }
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        && !name.to_ascii_lowercase().starts_with("xml")
}

/// The document as config.xml, in its own key order.
pub fn write(doc: &Value) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- Boltty settings. Settings (Ctrl+,) changes and saves them; docs/config.md describes each one. -->\n<boltty version=\"1\">\n");
    let empty = Map::new();
    // The planted fault `save-drops-unknown` leaves unknown elements out of a save.
    let drop_unknown = crate::faults::planted("save-drops-unknown");
    for (key, value) in doc.as_object().unwrap_or(&empty) {
        if let Some(raw) = raw_element(value) {
            if !drop_unknown { out.push_str(&format!("  {raw}\n")); }
            continue;
        }
        if !valid_name(key) { continue; }
        match (key.as_str(), value) {
            ("close_without_asking" | "restore_programs", Value::Array(list)) => {
                out.push_str(&format!("  <{key}>"));
                for program in list { out.push_str(&format!("<program>{}</program>", scalar_text("program", program))); }
                out.push_str(&format!("</{key}>\n"));
            }
            ("tools", Value::Array(list)) => {
                out.push_str("  <tools>");
                for tool in list { out.push_str(&format!("<tool>{}</tool>", scalar_text("tool", tool))); }
                out.push_str("</tools>\n");
            }
            ("colors", Value::Object(colors)) => {
                if colors.is_empty() { continue; }
                out.push_str("  <colors>\n");
                for (token, color) in colors.iter().filter(|(t, _)| valid_name(t)) { out.push_str(&format!("    <{token}>{}</{token}>\n", scalar_text(token, color))); }
                out.push_str("  </colors>\n");
            }
            ("terminal_colors", Value::Object(colors)) => {
                out.push_str("  <terminal_colors>\n");
                for (name, color) in colors.iter().filter(|(n, _)| valid_name(n)) {
                    match color {
                        Value::Array(list) => {
                            out.push_str(&format!("    <{name}>\n"));
                            for c in list { out.push_str(&format!("      <color>{}</color>\n", scalar_text("color", c))); }
                            out.push_str(&format!("    </{name}>\n"));
                        }
                        c => out.push_str(&format!("    <{name}>{}</{name}>\n", scalar_text(name, c))),
                    }
                }
                out.push_str("  </terminal_colors>\n");
            }
            ("agents" | "ai_models" | "ai_endpoints", Value::Array(list)) => {
                let item = match key.as_str() { "agents" => "agent", "ai_models" => "ai_model", _ => "ai_endpoint" };
                out.push_str(&format!("  <{key}>\n"));
                for agent in list {
                    out.push_str(&format!("    <{item}>"));
                    for (field, text) in agent.as_object().unwrap_or(&empty).iter().filter(|(f, _)| valid_name(f)) {
                        out.push_str(&format!("<{field}>{}</{field}>", scalar_text(field, text)));
                    }
                    out.push_str(&format!("</{item}>\n"));
                }
                out.push_str(&format!("  </{key}>\n"));
            }
            ("ai_provider_prompts", Value::Object(providers)) => {
                if providers.is_empty() { continue; }
                out.push_str("  <ai_provider_prompts>\n");
                for (provider, fields) in providers.iter().filter(|(p, _)| valid_name(p)) {
                    out.push_str(&format!("    <{provider}>"));
                    for (field, value) in fields.as_object().unwrap_or(&empty).iter().filter(|(f, v)| valid_name(f) && !v.is_null()) {
                        out.push_str(&format!("<{field}>{}</{field}>", scalar_text(field, value)));
                    }
                    out.push_str(&format!("</{provider}>\n"));
                }
                out.push_str("  </ai_provider_prompts>\n");
            }
            ("instances", Value::Array(list)) => {
                if list.is_empty() { continue; }
                out.push_str("  <instances>\n");
                for entry in list {
                    let object = entry.as_object().unwrap_or(&empty);
                    let attribute = |name: &str| object.get(name).and_then(Value::as_str).map(|v| format!(" {name}=\"{}\"", escape(v).replace('"', "&quot;"))).unwrap_or_default();
                    out.push_str(&format!("    <instance{}{}>", attribute("name"), attribute("profile")));
                    let fields: Vec<(&String, &Value)> = object.iter().filter(|(f, _)| !matches!(f.as_str(), "name" | "profile") && valid_name(f)).collect();
                    if fields.is_empty() { out.push_str("</instance>\n"); continue; }
                    out.push('\n');
                    for (field, value) in fields {
                        match value {
                            Value::Array(names) => {
                                out.push_str(&format!("      <{field}>"));
                                for name in names { out.push_str(&format!("<instance>{}</instance>", scalar_text("instance", name))); }
                                out.push_str(&format!("</{field}>\n"));
                            }
                            other => out.push_str(&format!("      <{field}>{}</{field}>\n", scalar_text(field, other))),
                        }
                    }
                    out.push_str("    </instance>\n");
                }
                out.push_str("  </instances>\n");
            }
            ("language_servers", Value::Object(languages)) => {
                out.push_str("  <language_servers>\n");
                for (language, entry) in languages.iter().filter(|(l, _)| valid_name(l)) {
                    out.push_str(&format!("    <{language}>"));
                    for (field, value) in entry.as_object().unwrap_or(&empty).iter().filter(|(f, _)| valid_name(f)) {
                        let item = if field == "command" { "arg" } else { "marker" };
                        match (field.as_str(), value) {
                            ("command" | "root_markers", Value::Array(words)) => {
                                out.push_str(&format!("<{field}>"));
                                for word in words { out.push_str(&format!("<{item}>{}</{item}>", scalar_text(item, word))); }
                                out.push_str(&format!("</{field}>"));
                            }
                            ("initialization_options" | "settings", json) => {
                                out.push_str(&format!("<{field}>{}</{field}>", escape(&json.to_string())));
                            }
                            (_, other) => out.push_str(&format!("<{field}>{}</{field}>", scalar_text(field, other))),
                        }
                    }
                    out.push_str(&format!("</{language}>\n"));
                }
                out.push_str("  </language_servers>\n");
            }
            (_, Value::Array(_) | Value::Object(_) | Value::Null) => {}
            (_, scalar) => out.push_str(&format!("  <{key}>{}</{key}>\n", scalar_text(key, scalar))),
        }
    }
    out.push_str("</boltty>\n");
    out
}

/// The old config.json's document in its modern form: font_size_pt P becomes font_size P x 4/3 and
/// rails becomes tools_panel "on" | "off", unless the modern key is there too (it wins).
pub fn modernize(doc: &Value) -> Value {
    let Some(object) = doc.as_object() else { return doc.clone(); };
    let mut out = Map::new();
    for (key, value) in object {
        match key.as_str() {
            "font_size_pt" if value.is_number() => {
                if !object.contains_key("font_size") {
                    let px = value.as_f64().unwrap_or(12.0) * 4.0 / 3.0;
                    let px = (px * 1e6).round() / 1e6;
                    out.insert("font_size".into(), Number::from_f64(px).map(Value::Number).unwrap_or(Value::Null));
                }
            }
            "rails" if value.is_boolean() => {
                if !object.contains_key("tools_panel") {
                    out.insert("tools_panel".into(), Value::String(if value.as_bool() == Some(true) { "on" } else { "off" }.into()));
                }
            }
            // A JSON file's value shaped like a kept XML element would be written as raw XML; leave it out.
            _ if raw_element(value).is_some() => {}
            _ => { out.insert(key.clone(), value.clone()); }
        }
    }
    Value::Object(out)
}

/// On a start with config.json and no config.xml beside it: writes config.xml with the same values
/// (modernized) and renames config.json to config.json.migrated. Returns whether it migrated.
pub fn migrate(xml_path: &Path) -> Result<bool, String> {
    let json_path = xml_path.with_file_name("config.json");
    if fs::symlink_metadata(xml_path).is_ok() || !json_path.is_file() { return Ok(false); }
    let bytes = fs::read(&json_path).map_err(|e| format!("{}: {e}", json_path.display()))?;
    let doc: Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("{}: invalid JSON, not migrated: {e}", json_path.display()))?;
    if !doc.is_object() { return Err(format!("{}: not a JSON object, not migrated", json_path.display())); }
    let text = write(&modernize(&doc));
    let parent = xml_path.parent().unwrap_or(Path::new("."));
    let temp = parent.join(format!(".boltty-migrate-{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    crate::platform::private_file(&mut options);
    let result = (|| {
        let mut file = options.open(&temp).map_err(|e| e.to_string())?;
        file.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        // A link never replaces a config.xml another process wrote meanwhile.
        match fs::hard_link(&temp, xml_path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e.to_string()),
        }
    })();
    let _ = fs::remove_file(&temp);
    let migrated = result.map_err(|e| format!("{}: {e}", xml_path.display()))?;
    if migrated {
        fs::rename(&json_path, json_path.with_file_name("config.json.migrated")).map_err(|e| format!("{}: {e}", json_path.display()))?;
    }
    Ok(migrated)
}

/// Sets one scalar setting in the config.xml at `path` and keeps every other setting as it was. A
/// missing file is created holding only that setting. Nothing is written when the value is not valid
/// for its setting, the file does not parse, or the path is not a plain file (a link is never
/// replaced by a file). The new file is written beside the old one, private to the user, and renamed
/// over it, so a reader sees the old file or the new one, never half of one.
pub fn set_scalar(path: &Path, key: &str, text: &str) -> Result<(), String> {
    let value = scalar(key, text);
    let single = Value::Object(std::iter::once((key.to_owned(), value.clone())).collect());
    if !crate::config::Config::read_json(&single.to_string())?.1.is_empty() {
        return Err(crate::config::unknown_field(key));
    }
    let mut doc = match fs::symlink_metadata(path) {
        Ok(meta) if !meta.file_type().is_file() => return Err(format!("{} is not a plain file", path.display())),
        Ok(_) => {
            let old = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            document(&parse(&old).map_err(|e| format!("{}: {e}", path.display()))?)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Object(Map::new()),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    if let Value::Object(map) = &mut doc {
        map.insert(key.to_owned(), value);
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let temp = parent.join(format!(".boltty-config-{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    crate::platform::private_file(&mut options);
    let result = (|| {
        let mut file = options.open(&temp)?;
        file.write_all(write(&doc).as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lines_and_round_trip() {
        let bad = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <tab_style>vertical</tab_style>\n  <font_size>16</font_sizee>\n</boltty>\n";
        assert!(parse(bad).unwrap_err().starts_with("line 4:"), "{}", parse(bad).unwrap_err());
        let value = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <opacity>0.3</opacity>\n</boltty>\n";
        let error = load(value).unwrap_err();
        assert!(error.starts_with("line 3: opacity"), "{error}");
        let doc = serde_json::json!({"opacity":0.85,"font_size":18,"cell_height_scale":1.25,"post_ai":true,"columns":100,
            "font_family":"A & <B>","tools":["files","agents"],"colors":{"accent":"#3a7bd5"},
            "terminal_colors":{"background":"#000000","ansi":vec!["#010101";16]},"agents":[{"name":"Pi","command":"pi --x"}]});
        let text = write(&doc);
        assert!(text.contains("<opacity>0.85</opacity>") && text.contains("<font_size>18</font_size>") && text.contains("<cell_height_scale>1.25</cell_height_scale>"), "{text}");
        let (_, back) = load(&text).unwrap();
        assert_eq!(back["font_family"], "A & <B>");
        assert_eq!(back["agents"][0]["command"], "pi --x");
        assert_eq!(back["terminal_colors"]["ansi"].as_array().unwrap().len(), 16);
        assert_eq!(write(&back), text);
        let old = modernize(&serde_json::json!({"font_size_pt":12,"rails":false,"columns":90}));
        assert_eq!(old, serde_json::json!({"font_size":16.0,"tools_panel":"off","columns":90}));
    }

    #[test]
    fn a_file_that_ends_too_early_says_so() {
        let start = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n";
        let said = |rest: &str| parse(&format!("{start}{rest}")).unwrap_err();
        let whole = "  <tools_panel>on</tools_panel>\n";
        assert_eq!(said(&format!("{whole}  <command_input>edi")),
            "line 4: the file is not complete: it ends inside command_input, and the last setting that could be read is tools_panel");
        assert_eq!(said(&format!("{whole}  <command_input>editor</command_in")),
            "line 4: the file is not complete: it ends inside command_input, and the last setting that could be read is tools_panel");
        assert_eq!(said(whole),
            "line 3: the file is not complete: it ends before </boltty>, and the last setting that could be read is tools_panel");
        assert_eq!(said("  <agents>\n    <agent><name>Pi</name>\n"),
            "line 3: the file is not complete: it ends inside agents, and no setting could be read");
        // A wrong tag in a whole file is that tag's error.
        assert!(!said("  <font_size>16</font_sizee>\n</boltty>\n").contains("not complete"));
    }

    #[test]
    fn a_bad_tab_groups_value_is_reported_and_groups_by_project() {
        use crate::config::{TabGroups, TabStyle};
        let text = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <tab_style>vertical</tab_style>\n  <tab_groups>maybe</tab_groups>\n</boltty>\n";
        let (config, doc, soft) = load_soft(text).expect("a bad tab_groups never stops the window");
        assert_eq!(soft.as_deref(), Some("line 4: tab_groups must be \"project\" or \"none\""));
        assert_eq!((config.tab_style, config.tab_groups), (TabStyle::Vertical, TabGroups::Project));
        assert!(doc.get("tab_groups").is_none(), "{doc}");
        let none = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <tab_groups>none</tab_groups>\n</boltty>\n";
        assert_eq!(load(none).expect("none is valid").0.tab_groups, TabGroups::Flat);
        let both = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <new_window_panes>7</new_window_panes>\n  <tab_groups>x</tab_groups>\n</boltty>\n";
        let (_, _, soft) = load_soft(both).expect("two soft values fall back together");
        assert_eq!(soft.as_deref(), Some("line 3: new_window_panes must be 1 or 2; line 4: tab_groups must be \"project\" or \"none\""));
        let json = r#"{"tab_style":"vertical","tab_groups":"maybe"}"#;
        let (config, soft) = crate::config::Config::window_from_json_soft(json).expect("the old JSON format falls back too");
        assert_eq!(soft.as_deref(), Some("tab_groups must be \"project\" or \"none\""));
        assert_eq!((config.tab_style, config.tab_groups), (TabStyle::Vertical, TabGroups::Project));
    }

    /// A scratch folder for one test, removed first if an earlier run left it.
    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("boltty-config-xml-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn setting_one_value_keeps_every_other_setting() {
        let root = scratch("keep");
        let path = root.join("config.xml");
        fs::write(&path, "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <font_size>18</font_size>\n  <tab_groups>none</tab_groups>\n  <agents>\n    <agent><name>Pi</name><command>pi</command></agent>\n  </agents>\n</boltty>\n").unwrap();
        set_scalar(&path, "tab_style", "vertical").unwrap();
        let (config, doc) = load(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(config.tab_style, crate::config::TabStyle::Vertical);
        assert_eq!(doc["font_size"], 18);
        assert_eq!(doc["tab_groups"], "none");
        assert_eq!(doc["agents"][0]["command"], "pi");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        set_scalar(&path, "tab_style", "horizontal").unwrap();
        assert_eq!(load(&fs::read_to_string(&path).unwrap()).unwrap().0.tab_style, crate::config::TabStyle::Horizontal);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1, "no temporary file is left behind");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_file_is_created_with_the_one_setting() {
        let root = scratch("missing");
        let path = root.join("boltty").join("config.xml");
        set_scalar(&path, "tab_style", "vertical").unwrap();
        let (_, doc) = load(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(doc, serde_json::json!({"tab_style": "vertical"}));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_bad_value_a_broken_file_or_a_link_is_never_written() {
        let root = scratch("refuse");
        let path = root.join("config.xml");
        let good = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <font_size>18</font_size>\n</boltty>\n";
        fs::write(&path, good).unwrap();
        assert!(set_scalar(&path, "tab_style", "sideways").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), good);
        let broken = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <font_size>18</font_sizee>\n</boltty>\n";
        fs::write(&path, broken).unwrap();
        assert!(set_scalar(&path, "tab_style", "vertical").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        let link = root.join("link.xml");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(set_scalar(&link, "tab_style", "vertical").is_err());
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_agent_tool_may_carry_an_acp_command() {
        let text = "<?xml version=\"1.0\"?>\n<boltty version=\"1\">\n  <agents>\n    <agent><name>Claude Code</name><command>claude</command><acp_command>claude-agent-acp --verbose</acp_command></agent>\n    <agent><name>Pi</name><command>pi</command></agent>\n  </agents>\n</boltty>\n";
        let (config, _) = load(text).unwrap();
        let acp: Vec<_> = config.agents.iter().map(|tool| tool.acp_command.as_deref()).collect();
        assert_eq!(acp, [Some("claude-agent-acp --verbose"), None]);
        // A misspelt field is ignored and named in the unknown-keys notice (Y86 A); the tool applies without it.
        let wrong = text.replace("acp_command>", "acp>");
        let (config, _) = load(&wrong).unwrap();
        assert_eq!(config.agents[0].acp_command, None);
        let named = crate::unknown_keys::in_file(Path::new("config.xml"), &wrong);
        assert_eq!(named.iter().map(|key| key.name.as_str()).collect::<Vec<_>>(), ["agents.Claude Code.acp"]);
    }
}
