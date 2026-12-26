//! What the owner is told about a session beside its name (`session_list` with `facts`), and the values a program that
//! manages sessions keeps on them (`session_value`).
//!
//! A value is data: the server hands it back as it came, and never types it, runs it, logs it or puts it in a
//! program's environment. Values belong to the session, not to its name: a rename and an update of the server keep
//! them, and they go with the session's last pane.

use super::{Clients, CoreError, Engine, State, error, faults, fields, invalid, string};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// A session's values, by key.
pub(super) type Values = BTreeMap<String, String>;

/// The longest key.
const KEY_MOST: usize = 64;
/// The longest value, in bytes.
const VALUE_MOST: usize = 4096;
/// The most values one session holds.
const VALUES_MOST: usize = 32;
/// What the client id of a terminal attached with `boltty-cli` starts with (a window's starts otherwise).
const TERMINAL_CLIENT: &str = "attach-";

/// Whether `key` can name a value: 1 to 64 ASCII letters, digits, `.`, `_` and `-`, the first a letter or digit.
pub fn value_key(key: &str) -> bool {
    key.len() <= KEY_MOST
        && key.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Whether `value` can be kept: at most 4,096 bytes and no control characters.
pub fn value_text(value: &str) -> bool {
    value.len() <= VALUE_MOST && !value.chars().any(char::is_control)
}

/// Keeps `value` under `key`, or takes the key away when it is empty.
fn set(values: &mut Values, key: &str, value: &str) -> Result<(), CoreError> {
    let limits = !faults::value_unlimited();
    if limits && !value_key(key) {
        return Err(invalid("a key has 1 to 64 letters, digits, '.', '_' and '-', the first a letter or digit"));
    }
    if limits && !value_text(value) {
        return Err(invalid("a value has at most 4096 bytes and no control characters"));
    }
    if value.is_empty() {
        values.remove(key);
        return Ok(());
    }
    if limits && !values.contains_key(key) && values.len() >= VALUES_MOST {
        return Err(error("resource_limit", format!("the session already has {VALUES_MOST} values")));
    }
    values.insert(key.to_owned(), value.to_owned());
    Ok(())
}

impl Clients {
    /// The pane the values of the session holding `panes` are kept under.
    fn values_at(&self, panes: &[String]) -> Option<String> {
        panes.iter().find(|pane| self.values.contains_key(*pane)).cloned()
    }

    /// Moves what is kept under a pane that closed to `other`, another pane of its session, or drops it.
    pub(super) fn move_values(&mut self, pane: &str, other: Option<&String>) {
        if let (Some(values), Some(other)) = (self.values.remove(pane), other) {
            self.values.entry(other.clone()).or_insert(values);
        }
    }
}

impl Engine {
    /// `session_value`: the value of `key` on the session of pane `tab_id`, null when it has none; with `value`, sets it
    /// first (an empty one takes it away).
    pub(crate) fn session_value(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["tab_id", "key", "value"])?;
        let (pane, key) = (string(args, "tab_id")?, string(args, "key")?);
        let value = args.get("value").map(|_| string(args, "value")).transpose()?;
        let mut s = self.0.0.lock().unwrap();
        let index = Self::group_of(&s, pane)?;
        let panes = s.workspace.groups[index].layout.leaves();
        let at = s.clients.values_at(&panes).unwrap_or_else(|| Self::session_id(&s, index));
        if let Some(value) = value {
            let values = s.clients.values.entry(at.clone()).or_default();
            let done = set(values, key, value);
            if values.is_empty() {
                s.clients.values.remove(&at);
            }
            done?;
        }
        let kept = s.clients.values.get(&at).and_then(|values| values.get(key)).cloned();
        let focus = s.workspace.groups[index].focus.clone();
        drop(s);
        // The planted fault `value-typed` types a value into the session as it is set.
        if let Some(value) = value.filter(|_| faults::value_typed()) {
            self.type_planted(&focus, value);
        }
        Ok(json!({"value": kept}))
    }

    /// Types `text` into pane `pane`, for the planted fault `value-typed`.
    fn type_planted(&self, pane: &str, text: &str) {
        use base64::Engine as _;
        let data = base64::engine::general_purpose::STANDARD.encode(text);
        let _ = self.owner_request("input", &json!({"tab_id": pane, "data": data}));
    }

    /// Adds to each session of `list` what the owner may know of it: how many terminals are attached, the program in
    /// the foreground of its focused pane and that program's folder (null when none runs), its log's folder (null while
    /// nothing is logged) and its values.
    pub(crate) fn session_list_facts(&self, mut list: Value) -> Value {
        let logs = self.0.1.logs.get().filter(|logs| logs.enabled());
        if let Some(logs) = logs {
            logs.flush();
        }
        for entry in list["sessions"].as_array_mut().into_iter().flatten() {
            let Some(id) = entry["tab_id"].as_str().map(str::to_owned) else { continue };
            let (tab, panes, attached, values) = {
                let s = self.0.0.lock().unwrap();
                // A session that ended since the list was made keeps its name and has nothing else to say.
                let found = Self::group_of(&s, &id).ok();
                let panes = found.map(|index| s.workspace.groups[index].layout.leaves()).unwrap_or_default();
                let tab = found.and_then(|index| s.tabs.get(&s.workspace.groups[index].focus).cloned());
                let attached = found.map_or(0, |index| terminals(&s, index));
                let values = s.clients.values_at(&panes).and_then(|at| s.clients.values.get(&at).cloned());
                (tab, panes, attached, values.unwrap_or_default())
            };
            // The process is asked after the state's lock is given back, since it reads /proc.
            let (program, cwd) = tab
                .and_then(|tab| {
                    let process = tab.process.lock().unwrap();
                    let process = process.as_ref()?;
                    let program = process.foreground_program().ok()?;
                    Some((self.mask_message(&program), process.cwd()))
                })
                .map_or((None, None), |(program, cwd)| (Some(program), cwd));
            let folder = logs.and_then(|logs| panes.iter().find_map(|pane| logs.folder(pane)));
            entry["attached"] = json!(faults::attached_stays(&id, attached));
            entry["program"] = json!(program);
            entry["cwd"] = json!(cwd);
            entry["log_folder"] = json!(folder);
            entry["values"] = json!(values);
        }
        list
    }

    /// For the handover sample: keeps a value on the session of `pane`.
    #[cfg(test)]
    pub(crate) fn handover_sample_value(&self, pane: &str, key: &str, value: &str) {
        self.session_value(&json!({"tab_id": pane, "key": key, "value": value})).unwrap();
    }
}

/// How many terminals show group `index` now.
fn terminals(s: &State, index: usize) -> usize {
    s.clients.showing(&s.workspace, index).iter().filter(|client| client.starts_with(TERMINAL_CLIENT)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        for good in ["a", "7", "log.dir_1-a", &"k".repeat(64)] {
            assert!(value_key(good), "{good}");
        }
        for bad in ["", ".a", "_a", "-a", "a b", "a=b", "a/b", "a\n", "k\u{e9}y", &"k".repeat(65)] {
            assert!(!value_key(bad), "{bad:?}");
        }
    }

    #[test]
    fn values() {
        assert!(value_text("it's \"quoted\" $HOME \u{65e5}\u{672c}"));
        assert!(value_text(&"\u{e9}".repeat(2048)));
        for bad in ["two\nlines", "a\tb", "\u{1b}[31m", "del\u{7f}", "c1\u{9b}", &"v".repeat(4097), &"\u{e9}".repeat(2049)] {
            assert!(!value_text(bad), "{:?}", &bad[..2]);
        }
    }

    /// The server keeps its limits whatever a client sends.
    #[test]
    fn the_server_checks_what_it_keeps() {
        let engine = Engine::new();
        let tab = engine.request("open_tab", &json!({}), true).unwrap()["tab_id"].as_str().unwrap().to_owned();
        let ask = |key: &str, value: &str| engine.session_value(&json!({"tab_id": tab, "key": key, "value": value}));
        assert_eq!(ask("a b", "x").unwrap_err().code, "invalid_request");
        assert_eq!(ask("key", "two\nlines").unwrap_err().code, "invalid_request");
        assert_eq!(ask("key", &"v".repeat(4097)).unwrap_err().code, "invalid_request");
        for n in 0..32 {
            assert_eq!(ask(&format!("n{n}"), "x").unwrap(), json!({"value": "x"}));
        }
        let over = ask("one-more", "x").unwrap_err();
        assert_eq!((over.code.as_str(), over.message.as_str()), ("resource_limit", "the session already has 32 values"));
        assert_eq!(ask("n0", "new").unwrap(), json!({"value": "new"}));
        assert_eq!(ask("n1", "").unwrap(), json!({"value": null}));
        assert_eq!(ask("one-more", "x").unwrap(), json!({"value": "x"}));
        engine.shutdown();
    }
}
