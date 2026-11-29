//! Settings > Editor's "Language servers" group: one row per language, with the command Boltty would start, where
//! PATH finds it, and the server's state. The page only looks the program up; it never starts a server, and Boltty
//! never installs one.

use std::{
    cell::RefCell,
    collections::HashMap,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde_json::{Map, json};

use crate::settings::{ButtonAction, PageContext, Row};

/// A lookup is redone when the page draws more than this long after the last one, so reopening the page (or
/// installing a server while it shows) is seen at once without looking PATH up every frame.
const FRESH_FOR: Duration = Duration::from_millis(500);

/// The rows, by language name.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let found = lookups(context);
    let mut rows = Vec::new();
    for (place, (language, server)) in context.config.language_servers.iter().enumerate() {
        let name = display_name(language);
        let command = server.command.join(" ");
        let path = found.get(language).cloned().flatten();
        let state = match (&path, server.command.is_empty()) {
            (_, true) => "off".to_owned(),
            (Some(_), false) => format!("found, starts with the first {name} file"),
            (None, false) => "not found".to_owned(),
        };
        let description = match (&path, server.command.is_empty()) {
            (_, true) => "Turned off: no server starts for these files.".to_owned(),
            (Some(path), false) => format!("{command} · {}", path.display()),
            (None, false) => format!("{command} · not on PATH"),
        };
        let mut fields = Map::new();
        fields.insert("language".into(), json!(name));
        fields.insert("command".into(), json!(command));
        fields.insert(
            "found".into(),
            json!(path.as_ref().map(|path| path.display().to_string())),
        );
        fields.insert("state".into(), json!(state));
        let button = if path.is_some() {
            "Edit"
        } else {
            "Set command"
        };
        let mut row = Row::buttons(
            name.clone(),
            format!("{description}. {state}."),
            vec![(button.into(), ButtonAction::OpenFile)],
        )
        .record_group(group(language))
        .keyed(key(language))
        .landmark("settings-lsp-row", place as u32, fields)
        .user_data();
        if place == 0 {
            row = row.in_group("Language servers");
        }
        rows.push(row);
    }
    rows
}

/// "Rust", "Cpp" -> "C++" and the like: the language as people write it.
fn display_name(language: &str) -> String {
    match language {
        "cpp" => "C++".into(),
        "csharp" => "C#".into(),
        "css" => "CSS".into(),
        "html" => "HTML".into(),
        "javascript" => "JavaScript".into(),
        "php" => "PHP".into(),
        "toml" => "TOML".into(),
        "typescript" => "TypeScript".into(),
        "yaml" => "YAML".into(),
        other => {
            let mut chars = other.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

/// The record group of a language's row button: `row:language_servers.<language>`.
fn group(language: &str) -> &'static str {
    thread_local! {
        static NAMES: RefCell<HashMap<String, &'static str>> = RefCell::default();
    }
    NAMES.with(|names| {
        *names
            .borrow_mut()
            .entry(language.to_owned())
            .or_insert_with(|| {
                Box::leak(format!("row:language_servers.{language}").into_boxed_str())
            })
    })
}

/// The row's key, `language_servers.<language>`, which a per-language reset removes.
fn key(language: &str) -> &'static str {
    thread_local! {
        static KEYS: RefCell<HashMap<String, &'static str>> = RefCell::default();
    }
    KEYS.with(|keys| {
        *keys
            .borrow_mut()
            .entry(language.to_owned())
            .or_insert_with(|| Box::leak(format!("language_servers.{language}").into_boxed_str()))
    })
}

trait Keyed {
    fn keyed(self, key: &'static str) -> Self;
}

impl Keyed for Row {
    /// Gives a row of buttons the config key it shows.
    fn keyed(mut self, key: &'static str) -> Self {
        self.key = key;
        self
    }
}

/// Where PATH finds each language's program, looked up again when the last lookup is older than [`FRESH_FOR`].
fn lookups(context: &PageContext<'_>) -> HashMap<String, Option<PathBuf>> {
    thread_local! {
        static LAST: RefCell<Option<(Instant, HashMap<String, Option<PathBuf>>)>> = const { RefCell::new(None) };
    }
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        let stale = last.as_ref().is_none_or(|(at, _)| at.elapsed() > FRESH_FOR);
        if stale {
            let found = context
                .config
                .language_servers
                .iter()
                .map(|(language, server)| {
                    let found = server
                        .command
                        .first()
                        .and_then(|program| on_path(program, context.faults.settings_row_lies()));
                    (language.clone(), found)
                })
                .collect();
            *last = Some((Instant::now(), found));
        }
        last.as_ref()
            .map(|(_, found)| found.clone())
            .unwrap_or_default()
    })
}

/// The program as PATH finds it (an executable file), or as given when it names a path.
fn on_path(program: &str, lies: bool) -> Option<PathBuf> {
    let runnable = |path: &Path| {
        path.metadata()
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        let path = PathBuf::from(program);
        return (path.is_absolute() && runnable(&path)).then_some(path);
    }
    // The planted fault `settings-row-lies`: every program counts as found.
    if lies {
        return Some(PathBuf::from(format!("/usr/bin/{program}")));
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|folder| folder.join(program))
        .find(|candidate| runnable(candidate))
}
