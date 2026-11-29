//! The code editor's settings (docs/config.md, "Editor"): the `editor_*` keys, the language server client's `lsp_*`
//! keys, and `language_servers`, Boltty's server command for each language with the user's entries put over them
//! language by language. A command is always a list of words, never a string a shell would split.

use std::collections::BTreeMap;

use serde_json::Value;

/// How the editor numbers its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineNumbers {
    On,
    Relative,
    Off,
}

/// What the editor does with a file that is not UTF-8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NonUtf8Setting {
    ReadOnly,
    Refuse,
}

/// The `editor_*` keys.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorSettings {
    /// None follows the terminal's font and size.
    pub font_family: Option<String>,
    pub font_size: Option<f32>,
    pub soft_wrap: bool,
    pub line_numbers: LineNumbers,
    pub tab_size: u32,
    pub insert_spaces: bool,
    pub detect_indentation: bool,
    pub auto_close: bool,
    pub undo_group_ms: u64,
    pub format_on_save: bool,
    pub format_timeout_ms: u64,
    pub trim_trailing_spaces: bool,
    pub final_newline: bool,
    pub non_utf8: NonUtf8Setting,
    pub syntax_limit_mib: u32,
    pub long_line_bytes: u32,
    pub git_marks: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_family: None,
            font_size: None,
            soft_wrap: false,
            line_numbers: LineNumbers::On,
            tab_size: 4,
            insert_spaces: true,
            detect_indentation: true,
            auto_close: true,
            undo_group_ms: 1000,
            format_on_save: true,
            format_timeout_ms: 2000,
            trim_trailing_spaces: true,
            final_newline: true,
            non_utf8: NonUtf8Setting::ReadOnly,
            syntax_limit_mib: 8,
            long_line_bytes: 20_000,
            git_marks: true,
        }
    }
}

/// The `lsp_*` keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LspSettings {
    /// A crashed server is started again this many times within `restart_minutes`, then left stopped.
    pub restarts: u32,
    pub restart_minutes: u32,
    pub completion_delay_ms: u64,
    pub hover_delay_ms: u64,
    /// A server with no open file stops after this long.
    pub idle_stop_s: u64,
}

impl Default for LspSettings {
    fn default() -> Self {
        Self { restarts: 5, restart_minutes: 3, completion_delay_ms: 50, hover_delay_ms: 500, idle_stop_s: 60 }
    }
}

/// One language's server. An empty `command` turns that language's server off.
#[derive(Clone, Debug, PartialEq)]
pub struct LanguageServer {
    pub command: Vec<String>,
    pub root_markers: Vec<String>,
    /// Passed through in `initialize`.
    pub initialization_options: Option<Value>,
    /// The answer to the server's `workspace/configuration`.
    pub settings: Option<Value>,
}

/// The whole-number keys: key, default, least and most.
pub const NUMBERS: [(&str, u64, u64, u64); 10] = [
    ("editor_tab_size", 4, 1, 16),
    ("editor_undo_group_ms", 1000, 200, 5000),
    ("editor_format_timeout_ms", 2000, 500, 10_000),
    ("editor_syntax_limit_mib", 8, 1, 64),
    ("editor_long_line_bytes", 20_000, 1000, 200_000),
    ("lsp_restarts", 5, 0, 20),
    ("lsp_restart_minutes", 3, 1, 30),
    ("lsp_completion_delay_ms", 50, 0, 1000),
    ("lsp_hover_delay_ms", 500, 100, 3000),
    ("lsp_idle_stop_s", 60, 5, 3600),
];

/// The true-or-false keys and their defaults.
pub const BOOLS: [(&str, bool); 8] = [
    ("editor_soft_wrap", false),
    ("editor_insert_spaces", true),
    ("editor_detect_indentation", true),
    ("editor_auto_close", true),
    ("editor_format_on_save", true),
    ("editor_trim_trailing_spaces", true),
    ("editor_final_newline", true),
    ("editor_git_marks", true),
];

/// The editor's font size range, in pixels.
pub const FONT_SIZE: (f64, f64) = (6.0, 72.0);

/// The keys of a `language_servers` entry.
const SERVER_KEYS: [&str; 4] = ["command", "root_markers", "initialization_options", "settings"];

/// Boltty's server for each language: the command, then the root markers. Boltty never installs one; a command not on
/// PATH leaves the language without a server.
const DEFAULT_SERVERS: &[(&str, &[&str], &[&str])] = &[
    ("bash", &["bash-language-server", "start"], &[]),
    ("c", &["clangd"], &["compile_commands.json", "CMakeLists.txt"]),
    ("cpp", &["clangd"], &["compile_commands.json", "CMakeLists.txt"]),
    ("csharp", &["csharp-ls"], &["global.json"]),
    ("css", &["vscode-css-language-server", "--stdio"], &["package.json"]),
    ("go", &["gopls"], &["go.mod"]),
    ("html", &["vscode-html-language-server", "--stdio"], &["package.json"]),
    ("java", &["jdtls"], &["pom.xml", "build.gradle", "build.gradle.kts"]),
    ("javascript", &["typescript-language-server", "--stdio"], &["package.json", "jsconfig.json"]),
    ("kotlin", &["kotlin-lsp", "--stdio"], &["build.gradle.kts", "settings.gradle.kts"]),
    ("lua", &["lua-language-server"], &[".luarc.json"]),
    ("markdown", &["marksman", "server"], &[]),
    ("php", &["intelephense", "--stdio"], &["composer.json"]),
    ("python", &["pyright-langserver", "--stdio"], &["pyproject.toml", "setup.py", "requirements.txt"]),
    ("ruby", &["ruby-lsp"], &["Gemfile"]),
    ("rust", &["rust-analyzer"], &["Cargo.toml"]),
    ("swift", &["sourcekit-lsp"], &["Package.swift"]),
    ("toml", &["taplo", "lsp", "stdio"], &[]),
    ("typescript", &["typescript-language-server", "--stdio"], &["tsconfig.json", "package.json"]),
    ("yaml", &["yaml-language-server", "--stdio"], &[]),
    ("zig", &["zls"], &["build.zig"]),
];

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_owned()).collect()
}

/// Boltty's default servers.
pub fn default_servers() -> BTreeMap<String, LanguageServer> {
    DEFAULT_SERVERS
        .iter()
        .map(|(language, command, markers)| {
            let server = LanguageServer {
                command: words(command),
                root_markers: words(markers),
                initialization_options: None,
                settings: None,
            };
            ((*language).to_owned(), server)
        })
        .collect()
}

/// Whether `key` is one of the editor's.
pub fn owns(key: &str) -> bool {
    key.starts_with("editor_") || key.starts_with("lsp_") || key == "language_servers"
}

/// Whether the key's value is true or false (for the XML form).
pub fn is_bool(key: &str) -> bool {
    BOOLS.iter().any(|(name, _)| *name == key)
}

/// Whether the key's value is a whole number (for the XML form).
pub fn is_int(key: &str) -> bool {
    NUMBERS.iter().any(|(name, ..)| *name == key)
}

/// Applies one key of a config document, or says how to fix its value.
pub fn apply(
    editor: &mut EditorSettings,
    lsp: &mut LspSettings,
    servers: &mut BTreeMap<String, LanguageServer>,
    key: &str,
    value: &Value,
) -> Result<(), String> {
    if let Some((_, _, least, most)) = NUMBERS.iter().find(|(name, ..)| *name == key) {
        let number = value
            .as_u64()
            // The planted fault `range-unchecked` takes any whole number.
            .filter(|n| (*least..=*most).contains(n) || crate::faults::planted("range-unchecked"))
            .ok_or_else(|| format!("{key} must be between {least} and {most}"))?;
        let small = u32::try_from(number).unwrap_or(u32::MAX);
        match key {
            "editor_tab_size" => editor.tab_size = small,
            "editor_undo_group_ms" => editor.undo_group_ms = number,
            "editor_format_timeout_ms" => editor.format_timeout_ms = number,
            "editor_syntax_limit_mib" => editor.syntax_limit_mib = small,
            "editor_long_line_bytes" => editor.long_line_bytes = small,
            "lsp_restarts" => lsp.restarts = small,
            "lsp_restart_minutes" => lsp.restart_minutes = small,
            "lsp_completion_delay_ms" => lsp.completion_delay_ms = number,
            "lsp_hover_delay_ms" => lsp.hover_delay_ms = number,
            _ => lsp.idle_stop_s = number,
        }
        return Ok(());
    }
    if is_bool(key) {
        let on = value.as_bool().ok_or_else(|| format!("{key} must be true or false"))?;
        match key {
            "editor_soft_wrap" => editor.soft_wrap = on,
            "editor_insert_spaces" => editor.insert_spaces = on,
            "editor_detect_indentation" => editor.detect_indentation = on,
            "editor_auto_close" => editor.auto_close = on,
            "editor_format_on_save" => editor.format_on_save = on,
            "editor_trim_trailing_spaces" => editor.trim_trailing_spaces = on,
            "editor_final_newline" => editor.final_newline = on,
            _ => editor.git_marks = on,
        }
        return Ok(());
    }
    match key {
        "editor_font_family" => {
            editor.font_family = match value {
                Value::Null => None,
                Value::String(name)
                    if !name.trim().is_empty() && name.len() <= 256 && !name.chars().any(char::is_control) =>
                {
                    Some(name.clone())
                }
                _ => {
                    return Err("editor_font_family must be a font name of 1 to 256 bytes, or null to use the \
                                terminal's font"
                        .into());
                }
            };
        }
        "editor_font_size" => {
            editor.font_size = match value {
                Value::Null => None,
                other => Some(
                    other
                        .as_f64()
                        .filter(|size| (FONT_SIZE.0..=FONT_SIZE.1).contains(size))
                        .map(|size| size as f32)
                        .ok_or("editor_font_size must be between 6 and 72, or null to use the terminal's size")?,
                ),
            };
        }
        "editor_line_numbers" => {
            editor.line_numbers = match value.as_str() {
                Some("on") => LineNumbers::On,
                Some("relative") => LineNumbers::Relative,
                Some("off") => LineNumbers::Off,
                _ => return Err(r#"editor_line_numbers must be "on", "relative" or "off""#.into()),
            };
        }
        "editor_non_utf8" => {
            editor.non_utf8 = match value.as_str() {
                Some("read-only") => NonUtf8Setting::ReadOnly,
                Some("refuse") => NonUtf8Setting::Refuse,
                _ => return Err(r#"editor_non_utf8 must be "read-only" or "refuse""#.into()),
            };
        }
        "language_servers" => apply_servers(servers, value)?,
        _ => return Err(format!("unknown config field: {key}")),
    }
    Ok(())
}

/// A language name: lower-case letters, digits, '-' and '_', 1 to 32 of them.
fn valid_language(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// The user's `language_servers`, each entry replacing Boltty's for its language.
fn apply_servers(servers: &mut BTreeMap<String, LanguageServer>, value: &Value) -> Result<(), String> {
    let entries = value.as_object().ok_or(
        r#"language_servers must be an object of languages, for example {"rust": {"command": ["rust-analyzer"]}}"#,
    )?;
    for (language, entry) in entries {
        if !valid_language(language) {
            return Err(format!(
                "language_servers: {language:?} is not a language name (lower-case letters, digits, '-' and '_')"
            ));
        }
        let fields = entry.as_object().ok_or_else(|| {
            format!(r#"language_servers.{language} must be an object, for example {{"command": ["{language}-server"]}}"#)
        })?;
        if let Some(unknown) = fields.keys().find(|key| !SERVER_KEYS.contains(&key.as_str())) {
            return Err(format!(
                "language_servers.{language} has no key {unknown:?}; its keys are {}",
                SERVER_KEYS.join(", ")
            ));
        }
        let example = |field: &str| -> String {
            let fallback = format!("{language}-server");
            let default = DEFAULT_SERVERS.iter().find(|(name, ..)| *name == language);
            let items: Vec<String> = match (field, default) {
                ("command", Some((_, command, _))) => command.iter().map(|word| format!("{word:?}")).collect(),
                ("command", None) => vec![format!("{fallback:?}")],
                (_, Some((_, _, markers))) if !markers.is_empty() => {
                    markers.iter().map(|marker| format!("{marker:?}")).collect()
                }
                _ => vec![format!("{:?}", "Cargo.toml")],
            };
            format!("[{}]", items.join(", "))
        };
        let list = |field: &str| -> Result<Vec<String>, String> {
            let wrong = || format!("language_servers.{language}.{field} must be a list of strings, for example {}", example(field));
            match fields.get(field) {
                None => Ok(Vec::new()),
                Some(Value::String(text)) if field == "command" && crate::faults::planted("command-string-split") => {
                    Ok(text.split(' ').filter(|word| !word.is_empty()).map(str::to_owned).collect())
                }
                Some(Value::Array(items)) => items
                    .iter()
                    .map(|item| item.as_str().filter(|word| !word.contains('\0')).map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
                    .ok_or_else(wrong),
                Some(_) => Err(wrong()),
            }
        };
        let command = list("command")?;
        if !fields.contains_key("command") {
            return Err(format!(
                "language_servers.{language} needs a command, for example {}; [] turns its server off",
                example("command")
            ));
        }
        let root_markers = list("root_markers")?;
        servers.insert(
            language.clone(),
            LanguageServer {
                command,
                root_markers,
                initialization_options: fields.get("initialization_options").cloned(),
                settings: fields.get("settings").cloned(),
            },
        );
    }
    Ok(())
}
