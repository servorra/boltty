//! Named session server instances in the settings file: the `<instances>` list, one `<instance>` per server other
//! than `main`, each with its name, its profile and the few server settings it sets apart from the top-level ones.
//! `main` is the top-level settings themselves and never an entry. Every other setting is shared: an instance reads
//! the top-level value.
//!
//! ```xml
//! <instances>
//!   <instance name="agents" profile="light">
//!     <max_terminals>64</max_terminals>
//!     <driven_from><instance>main</instance></driven_from>
//!   </instance>
//! </instances>
//! ```
//!
//! In the settings document an entry is one object: `{"name": "agents", "profile": "light", "max_terminals": 64,
//! "driven_from": ["main"]}`.

use serde_json::{Map, Value};

use crate::{config::Config, settings::Settings};

/// How many instances there may be in all, `main` included.
pub const MAX_INSTANCES: usize = 16;
/// The longest instance name, in characters.
pub const NAME_MAX: usize = 32;
/// The name of the instance the top-level settings belong to.
pub const MAIN: &str = "main";
/// What an instance name may be, as the commands and Settings say it.
pub const NAME_RULE: &str = "an instance name has 1 to 32 lower-case letters, digits and '-', and starts with a letter";
/// The server settings an instance may set apart from the top-level ones. Reset page to defaults on Settings >
/// Servers removes these and keeps each entry's name, profile and `driven_from`.
pub const INSTANCE_KEYS: [&str; 7] = [
    "log",
    "log_folder",
    "log_file_mib",
    "max_terminals",
    "restore_layout",
    "restore_scrollback_lines",
    "keep_shells_on_upgrade",
];

/// What a server instance offers: everything, or sessions only (no AI help, no agent API, no Blocks).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    Full,
    /// The profile of a new instance (Marc, 2026-12-14, Y286 A).
    #[default]
    Light,
}

impl Profile {
    /// The name the settings file and the commands use.
    pub fn name(self) -> &'static str {
        match self {
            Profile::Full => "full",
            Profile::Light => "light",
        }
    }

    /// The profile named `name` (`full` or `light`).
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "full" => Some(Profile::Full),
            "light" => Some(Profile::Light),
            _ => None,
        }
    }
}

/// One `<instance>` of the settings file.
#[derive(Clone, Debug, PartialEq)]
pub struct InstanceEntry {
    pub name: String,
    pub profile: Profile,
    /// The instances whose panes may drive this one with session rights.
    pub driven_from: Vec<String>,
    /// The entry's other fields as written: the [`INSTANCE_KEYS`] it sets, and any field Boltty does not read, which
    /// is kept for a save and otherwise ignored.
    pub settings: Map<String, Value>,
}

/// Whether `name` may name an instance: 1 to 32 characters of `a-z`, `0-9` and `-`, starting with a letter. `main`
/// passes; whether a command or the settings file may use it is their own rule.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && name.len() <= NAME_MAX
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The entries of the settings document's `instances` value, checked: a valid name, not `main`, each once, at most
/// [`MAX_INSTANCES`] instances in all, a known profile, `driven_from` naming valid instances other than the entry
/// itself, and every [`INSTANCE_KEYS`] value valid as the top-level setting of that name. The planted fault
/// `instance-config-unchecked` takes the list as it is written.
pub(crate) fn parse(value: &Value) -> Result<Vec<InstanceEntry>, String> {
    let unchecked = crate::faults::planted("instance-config-unchecked");
    let list = value.as_array().ok_or("instances must be a list of <instance> elements")?;
    let mut entries: Vec<InstanceEntry> = Vec::with_capacity(list.len());
    for item in list {
        let object = item.as_object().ok_or("an <instance> holds its settings as elements")?;
        let name = object.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
        let profile_text = object.get("profile").and_then(Value::as_str);
        let profile = match profile_text {
            None => Profile::default(),
            Some(text) => match Profile::named(text) {
                Some(profile) => profile,
                None if unchecked => Profile::default(),
                None => return Err(format!("instance {name}: profile must be \"full\" or \"light\", not \"{text}\"")),
            },
        };
        let driven_from: Vec<String> = match object.get("driven_from") {
            None => Vec::new(),
            Some(Value::Array(names)) => names.iter().map(|n| n.as_str().unwrap_or_default().to_owned()).collect(),
            Some(_) => return Err(format!("instance {name}: driven_from holds <instance> elements")),
        };
        let settings: Map<String, Value> = object
            .iter()
            .filter(|(key, _)| !matches!(key.as_str(), "name" | "profile" | "driven_from"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        if !unchecked {
            if name.is_empty() {
                return Err("an <instance> needs a name: <instance name=\"agents\">".to_owned());
            }
            if !valid_name(&name) {
                return Err(format!("instance \"{name}\": {NAME_RULE}"));
            }
            if name == MAIN {
                return Err("<instance name=\"main\"> is not allowed: main's settings are the top-level ones".to_owned());
            }
            if entries.iter().any(|entry| entry.name == name) {
                return Err(format!("instance {name} is listed twice"));
            }
            if entries.len() + 1 >= MAX_INSTANCES && !crate::faults::planted("instances-unbounded") {
                return Err(format!("at most {MAX_INSTANCES} instances: main and {} more", MAX_INSTANCES - 1));
            }
            for driver in &driven_from {
                if driver == &name {
                    return Err(format!("instance {name} cannot list itself in driven_from"));
                }
                if !valid_name(driver) {
                    return Err(format!("instance {name}: driven_from names \"{driver}\": {NAME_RULE}"));
                }
            }
            for (key, value) in settings.iter().filter(|(key, _)| INSTANCE_KEYS.contains(&key.as_str())) {
                let single = Value::Object(std::iter::once((key.clone(), value.clone())).collect());
                if let Err(error) = Config::read_json(&single.to_string()) {
                    return Err(format!("instance {name}: {error}"));
                }
            }
        }
        entries.push(InstanceEntry { name, profile, driven_from, settings });
    }
    Ok(entries)
}

/// The document value of `entries`, as a save writes them.
fn document_of(entries: &[InstanceEntry]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|entry| {
                let mut object = Map::new();
                object.insert("name".to_owned(), Value::String(entry.name.clone()));
                object.insert("profile".to_owned(), Value::String(entry.profile.name().to_owned()));
                for (key, value) in &entry.settings {
                    object.insert(key.clone(), value.clone());
                }
                if !entry.driven_from.is_empty() {
                    let names = entry.driven_from.iter().cloned().map(Value::String).collect();
                    object.insert("driven_from".to_owned(), Value::Array(names));
                }
                Value::Object(object)
            })
            .collect(),
    )
}

impl Config {
    /// The entry of instance `name`, None for `main` and for a name the file does not list.
    pub fn instance(&self, name: &str) -> Option<&InstanceEntry> {
        self.instances.iter().find(|entry| entry.name == name)
    }

    /// Whether `name` is `main` or an instance the settings file lists.
    pub fn knows_instance(&self, name: &str) -> bool {
        name == MAIN || self.instance(name).is_some()
    }

    /// The settings instance `name` runs with: the top-level ones with the entry's [`INSTANCE_KEYS`] put over them.
    /// `main` gets the top-level settings; None for a name the file does not list.
    pub fn for_instance(&self, name: &str) -> Option<Config> {
        if name == MAIN {
            return Some(self.clone());
        }
        let entry = self.instance(name)?;
        let mut document = self.document.0.clone();
        for (key, value) in entry.settings.iter().filter(|(key, _)| INSTANCE_KEYS.contains(&key.as_str())) {
            document.insert(key.clone(), value.clone());
        }
        // The top-level settings were valid and so is each override on its own: the merge reads, but a failure
        // keeps the top-level settings rather than none.
        let mut config = Config::read_json(&Value::Object(document).to_string()).map(|(config, _)| config).ok()?;
        config.compose_words = self.compose_words.clone();
        config.instances = self.instances.clone();
        config.document = self.document.clone();
        Some(config)
    }
}

impl Settings {
    /// Adds instance `name` with `profile` to the settings file. Refused for an invalid name, `main`, a name already
    /// listed, and past [`MAX_INSTANCES`] (the planted fault `instances-unbounded` lets that one through).
    pub fn add_instance(&mut self, name: &str, profile: Profile) -> Result<(), String> {
        if !valid_name(name) {
            return Err(NAME_RULE.to_owned());
        }
        if name == MAIN {
            return Err("main is the default server and always there".to_owned());
        }
        let mut entries = self.config().instances.clone();
        if entries.iter().any(|entry| entry.name == name) {
            return Err(format!("there is already an instance named {name}"));
        }
        if entries.len() + 1 >= MAX_INSTANCES && !crate::faults::planted("instances-unbounded") {
            return Err(format!("at most {MAX_INSTANCES} instances: main and {} more", MAX_INSTANCES - 1));
        }
        entries.push(InstanceEntry { name: name.to_owned(), profile, driven_from: Vec::new(), settings: Map::new() });
        self.write_instances(&entries)
    }

    /// Removes instance `name`'s entry from the settings file. False when it was not listed.
    pub fn remove_instance(&mut self, name: &str) -> Result<bool, String> {
        let mut entries = self.config().instances.clone();
        let before = entries.len();
        entries.retain(|entry| entry.name != name);
        if entries.len() == before {
            return Ok(false);
        }
        self.write_instances(&entries)?;
        Ok(true)
    }

    /// Sets (Some) or removes (None, a row's Reset to default) one field of instance `name`: `profile` (`"full"` or
    /// `"light"`; None leaves Light, the default), `driven_from` (a list of names), or one of [`INSTANCE_KEYS`].
    pub fn set_instance(&mut self, name: &str, key: &str, value: Option<Value>) -> Result<(), String> {
        let mut entries = self.config().instances.clone();
        let entry = entries
            .iter_mut()
            .find(|entry| entry.name == name)
            .ok_or_else(|| format!("no instance named {name}: boltty-cli instance new {name}"))?;
        match (key, value) {
            ("profile", None) => entry.profile = Profile::default(),
            ("profile", Some(value)) => {
                entry.profile = value
                    .as_str()
                    .and_then(Profile::named)
                    .ok_or("profile must be \"full\" or \"light\"")?;
            }
            ("driven_from", None) => entry.driven_from.clear(),
            ("driven_from", Some(Value::Array(names))) => {
                entry.driven_from = names.iter().filter_map(Value::as_str).map(str::to_owned).collect();
            }
            ("driven_from", Some(_)) => return Err("driven_from takes a list of instance names".to_owned()),
            (key, None) if INSTANCE_KEYS.contains(&key) => {
                entry.settings.shift_remove(key);
            }
            (key, Some(value)) if INSTANCE_KEYS.contains(&key) => {
                entry.settings.insert(key.to_owned(), value);
            }
            (key, _) => return Err(format!("{key} is not a setting of its own for an instance")),
        }
        self.write_instances(&entries)
    }

    /// Reset page to defaults on Settings > Servers: every entry loses its [`INSTANCE_KEYS`] and keeps its name,
    /// profile and `driven_from`.
    pub fn reset_instances_page(&mut self) -> Result<(), String> {
        let mut entries = self.config().instances.clone();
        for entry in &mut entries {
            entry.settings.retain(|key, _| !INSTANCE_KEYS.contains(&key.as_str()));
        }
        self.write_instances(&entries)
    }

    /// Writes `entries` as the file's `instances`, or removes the key when there are none.
    fn write_instances(&mut self, entries: &[InstanceEntry]) -> Result<(), String> {
        let value = (!entries.is_empty()).then(|| document_of(entries));
        self.set_many(&[("instances", value)]).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_follow_the_rule() {
        for good in ["a", "agents", "a-1", "x234567890123456789012345678901b"] {
            assert!(valid_name(good), "{good}");
        }
        for bad in ["", "Main", "a b", "-x", "../x", "a_b", "1abc", "a\nb", "x2345678901234567890123456789012bb"] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }
}
