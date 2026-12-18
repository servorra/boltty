//! A pane's conversation with Boltty's own AI as the provider sees it: the turns exactly as sent, the context window
//! in force, the short loop of read-only tool turns, the retries, and compaction instead of pruning.
//!
//! A conversation is only ever appended to, so each request's tools, system text and earlier turns are a byte-for-byte
//! prefix of the next one's and the provider's cache is read. Two things change the prefix: the user editing a prompt
//! or a model's settings, and a compaction.
//!
//! The tokens in use are the provider's count of the last answer (input and output) plus an estimate of the new user
//! turn (a token per four bytes, rounded up). A question that takes them to `ai_compact_at` percent of the window or
//! past it compacts first; so does a conversation whose saved file reached its size limit (trigger `size`), and one
//! over `ai_compact_idle_share` percent that is asked again after `ai_compact_idle_minutes` of silence (`idle`); Compact
//! now is `manual`. With Auto-compact off nothing is compacted and nothing is trimmed: a question that would pass the
//! window is not sent and the window-full notice says so. The same model writes a structured summary; the summary and
//! the most recent turns (up to `ai_compact_keep_tokens`) then start the conversation again, and a record of what
//! happened, with the earlier turns whole and masked, is kept with it.
use std::path::PathBuf;

use super::ai_store;
use super::ai_tools::{self, Proposal};
use super::*;

/// The context window of a cloud model that reports none.
const CLOUD_WINDOW: u64 = 256_000;
/// The context window of a local model that reports none.
const LOCAL_WINDOW: u64 = 32_768;
/// The compaction record's format.
const RECORD_FORMAT: u64 = 1;
/// What the model is asked for a summary (plan 6.3).
const SUMMARY_ASK: &str = "Do not continue the conversation and do not answer its questions. Write a structured \
checkpoint that you will use to continue the work, in exactly this form, each section short, keeping exact commands, \
paths and error messages.\n\n## Goal\n## Constraints and preferences\n## Done\n## In progress\n## Open question or \
pending proposal\n## Decisions\n## Next steps\n## Critical context";
/// The start of the instruction when an earlier summary exists.
const SUMMARY_UPDATE: &str = "Update the checkpoint with what is new; keep what still matters.";

/// The whole-number settings of this module: name, default, least, most.
const NUMBERS: [(&str, u32, u32, u32); 8] = [
    ("ai_tool_turns", 4, 0, 10),
    ("ai_compact_at", 80, 50, 95),
    ("ai_compact_keep_tokens", 8000, 1000, 100_000),
    ("ai_compact_idle_minutes", 5, 0, 240),
    ("ai_compact_idle_share", 50, 10, 95),
    ("ai_retry_max", 4, 0, 8),
    ("ai_conversation_days", 30, 1, 365),
    ("ai_conversation_mib", 64, 8, 1024),
];
/// The prompt settings by their config keys.
const PROMPT_KEYS: [&str; 8] = [
    "ai_default_prompt",
    "ai_system_prompt",
    "ai_system_prompt_mode",
    "ai_ask_prompt",
    "ai_ask_prompt_mode",
    "ai_panel_prompt",
    "ai_panel_prompt_mode",
    "ai_provider_prompts",
];

/// The user's own windows as the last settings gave them, for the planted `reset-keeps-user`.
static LAST_USER_WINDOWS: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

/// What a model entry adds to [`Entry`] for this module.
#[derive(Clone, Default)]
struct EntryExtra {
    /// The entry as the window sent it, for composing its prompt.
    item: Value,
    window: Option<u64>,
    auth: Option<String>,
    prompt: Option<String>,
    prompt_mode: Option<String>,
}

/// This module's part of the window's AI help settings.
#[derive(Clone)]
pub(super) struct ContextSettings {
    numbers: [u32; 8],
    auto_compact: bool,
    entries: BTreeMap<String, EntryExtra>,
    prompts: serde_json::Map<String, Value>,
}

impl Default for ContextSettings {
    fn default() -> Self {
        Self {
            numbers: NUMBERS.map(|(_, default, ..)| default),
            auto_compact: true,
            entries: BTreeMap::new(),
            prompts: serde_json::Map::new(),
        }
    }
}

impl ContextSettings {
    fn number(&self, key: &str) -> u32 {
        NUMBERS.iter().position(|(name, ..)| *name == key).map_or(0, |at| self.numbers[at])
    }

    /// Takes the setting `key` when it is one of this module's: Ok(false) for any other key.
    pub(super) fn setting(&mut self, key: &str, value: &Value) -> Result<bool, CoreError> {
        if let Some(at) = NUMBERS.iter().position(|(name, ..)| *name == key) {
            let (_, _, least, most) = NUMBERS[at];
            self.numbers[at] = value
                .as_u64()
                .filter(|n| (u64::from(least)..=u64::from(most)).contains(n))
                .ok_or_else(|| invalid(format!("{key} must be a whole number from {least} to {most}")))?
                as u32;
            return Ok(true);
        }
        match key {
            "ai_auto_compact" => {
                self.auto_compact = value.as_bool().ok_or_else(|| invalid("ai_auto_compact must be true or false"))?;
            }
            key if PROMPT_KEYS.contains(&key) => {
                let fits = match value {
                    Value::Null | Value::String(_) => true,
                    Value::Object(_) => key == "ai_provider_prompts",
                    _ => false,
                };
                if !fits {
                    return Err(invalid(format!("{key} must be a text or null")));
                }
                self.prompts.insert(key.to_owned(), value.clone());
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Takes what an `ai_models` entry says beyond [`Entry`]: `tools`, `context_window`, `auth`, `prompt` and
    /// `prompt_mode`.
    pub(super) fn entry(&mut self, name: &str, item: &Value) -> Result<(), CoreError> {
        let mut extra = EntryExtra { item: item.clone(), ..EntryExtra::default() };
        if item.get("tools").is_some_and(|tools| !tools.is_null() && !tools.is_boolean()) {
            return Err(invalid(format!("ai_models entry \"{name}\": tools must be true or false")));
        }
        if let Some(window) = item.get("context_window").filter(|v| !v.is_null()) {
            extra.window = Some(window.as_u64().filter(|n| (4096..=10_000_000).contains(n)).ok_or_else(|| {
                invalid(format!(
                    "ai_models entry \"{name}\": context_window must be a whole number of tokens from 4096 to 10000000 \
                     (for example 200000). Remove the key to use the detected value."
                ))
            })?);
            LAST_USER_WINDOWS.lock().unwrap().insert(name.to_owned(), extra.window.unwrap_or_default());
        }
        let text = |field: &str| item.get(field).and_then(Value::as_str).map(str::to_owned);
        extra.auth = text("auth");
        extra.prompt = text("prompt");
        extra.prompt_mode = text("prompt_mode");
        self.entries.insert(name.to_owned(), extra);
        // The planted `detect-on-set` asks the provider for its windows as the settings arrive.
        if crate::faults::planted("detect-on-set") {
            detect_on_set(item);
        }
        Ok(())
    }

    /// The entry as the window sent it (an empty object for one it did not send).
    fn item_of(&self, entry: &Entry) -> Value {
        self.entries.get(&entry.name).map_or_else(|| json!({}), |extra| extra.item.clone())
    }

    /// Whether the model calls tools: the entry's word for it, else yes for a cloud model and no for a local one.
    /// The planted `tools-flag-ignored` gives every model tools.
    fn tools_of(&self, entry: &Entry) -> bool {
        crate::faults::planted("tools-flag-ignored") || model::prompt_stack::entry_tools(&self.item_of(entry))
    }

    /// The system blocks for a feature, composed from the prompt levels as the window's preview composes them: the
    /// sign-in's fixed line first for a sign-in to Anthropic, then Boltty's default, the user's levels and the locked
    /// part for the model's tools.
    fn system_of(&self, entry: &Entry, feature: &str) -> Vec<String> {
        let feature = if feature == "ask" { model::prompt_stack::Feature::Ask } else { model::prompt_stack::Feature::Panel };
        model::prompt_stack::blocks_from_json(&self.prompts, &self.item_of(entry), feature)
    }

    /// The window in force and where it came from: set by the user, detected from the provider, or the default.
    fn window_of(&self, entry: &Entry) -> Window {
        let user = self.entries.get(&entry.name).and_then(|extra| extra.window).or_else(|| {
            crate::faults::planted("reset-keeps-user")
                .then(|| LAST_USER_WINDOWS.lock().unwrap().get(&entry.name).copied())
                .flatten()
        });
        let detected = detected_for(entry);
        if let Some(tokens) = user.filter(|_| !crate::faults::planted("user-window-ignored")) {
            return Window { tokens, source: "user", detected: detected.map(|(tokens, _)| tokens) };
        }
        self.window_without_user(entry)
    }

    /// The window the provider reported, else the default: what applies without the user's value.
    fn window_without_user(&self, entry: &Entry) -> Window {
        if let Some((tokens, _)) = detected_for(entry) {
            return Window { tokens, source: "detected", detected: Some(tokens) };
        }
        let local = if crate::faults::planted("window-local-256k") { CLOUD_WINDOW } else { LOCAL_WINDOW };
        let tokens = if entry.cloud { CLOUD_WINDOW } else { local };
        Window { tokens, source: "default", detected: None }
    }

    /// The prompt levels as the record keeps them: each level's mode and length, and the hash of Boltty's default
    /// text in force.
    fn levels(&self, entry: &Entry, feature: &str) -> Value {
        let text = |key: &str| self.prompts.get(key).and_then(Value::as_str).map(str::to_owned);
        let level = |text: Option<String>, mode: Option<String>| {
            let chars = text.as_deref().map_or(0, |text| text.chars().count());
            json!({"mode": mode.filter(|_| chars > 0).unwrap_or_else(|| "add".to_owned()), "chars": chars})
        };
        let provider = entry
            .provider
            .as_deref()
            .and_then(|provider| self.prompts.get("ai_provider_prompts").and_then(|all| all.get(provider)))
            .cloned()
            .unwrap_or(Value::Null);
        let extra = self.entries.get(&entry.name).cloned().unwrap_or_default();
        let feature_key = if feature == "ask" { "ai_ask_prompt" } else { "ai_panel_prompt" };
        let default_text = text("ai_default_prompt").unwrap_or_else(|| model::prompt_stack::DEFAULT_PROMPT.to_owned());
        json!({
            "default": {"hash": model::sha256_hex(&default_text)},
            "global": level(text("ai_system_prompt"), text("ai_system_prompt_mode")),
            "provider": level(provider["prompt"].as_str().map(str::to_owned), provider["mode"].as_str().map(str::to_owned)),
            "model": level(extra.prompt, extra.prompt_mode),
            "feature": level(text(feature_key), text(&format!("{feature_key}_mode"))),
        })
    }
}

/// The planted `detect-on-set`: the provider's list read as settings arrive, which the plan forbids.
fn detect_on_set(item: &Value) {
    let text = |field: &str| item.get(field).and_then(Value::as_str).unwrap_or_default().to_owned();
    let protocol = match text("protocol").as_str() {
        "anthropic" => model::Protocol::Anthropic,
        "responses" => model::Protocol::Responses,
        _ => model::Protocol::OpenAi,
    };
    let url = text("url");
    let target = model::Model {
        name: text("name"),
        protocol,
        url: url.clone(),
        model: text("model"),
        cloud: text("kind") == "cloud",
        key: None,
        route: model::routes::Route::Key,
    };
    std::thread::spawn(move || {
        if let Ok(listed) = model::list_models_sized(&target, &model::Limits::default(), &model::Cancel::default()) {
            remember_windows(&url, "the provider", &listed);
        }
    });
}

/// A context window in tokens, where its number came from, and the provider's own number when it reported one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Window {
    pub tokens: u64,
    /// `user`, `detected` or `default`.
    pub source: &'static str,
    pub detected: Option<u64>,
}

/// The windows the providers reported at a Test, by `<url> <model id>`: kept in the server's state folder so a row
/// shows them after a restart without asking the provider.
static DETECTED: Mutex<Option<BTreeMap<String, (u64, String)>>> = Mutex::new(None);

/// `$XDG_STATE_HOME/boltty/ai`, else `~/.local/state/boltty/ai`.
pub(super) fn state_folder() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))?;
    Some(base.join("boltty/ai"))
}

fn detected_map() -> std::sync::MutexGuard<'static, Option<BTreeMap<String, (u64, String)>>> {
    let mut map = DETECTED.lock().unwrap();
    if map.is_none() {
        let read = state_folder()
            .filter(|_| !crate::faults::planted("windows-not-kept"))
            .and_then(|folder| std::fs::read(folder.join("windows.json")).ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        let mut found = BTreeMap::new();
        if let Some(object) = read.as_ref().and_then(Value::as_object) {
            for (key, value) in object {
                if let (Some(tokens), Some(provider)) = (value["tokens"].as_u64(), value["provider"].as_str()) {
                    found.insert(key.clone(), (tokens, provider.to_owned()));
                }
            }
        }
        *map = Some(found);
    }
    map
}

fn detected(url: &str, model_id: &str) -> Option<(u64, String)> {
    detected_map().as_ref()?.get(&format!("{url} {model_id}")).cloned()
}

/// The window a Test learned for `entry`: by its address, or for a model reached through an Anthropic or xAI sign-in
/// by the sign-in's name (`signin/xai`), which is how that sign-in's Test keeps them.
fn detected_for(entry: &Entry) -> Option<(u64, String)> {
    match entry.auth.as_deref() {
        Some(auth @ ("anthropic" | "xai")) => detected(&format!("signin/{auth}"), &entry.model),
        _ => detected(&entry.url, &entry.model),
    }
}

/// Keeps the windows a provider's list at `url` reported, and writes them to `ai/windows.json` (mode 0600, the folder
/// 0700), replacing that file whole.
pub(super) fn remember_windows(url: &str, provider: &str, listed: &[model::Listed]) {
    let mut map = detected_map();
    let found = map.get_or_insert_with(BTreeMap::new);
    for item in listed {
        let key = format!("{url} {}", item.id);
        match item.window {
            Some(tokens) => {
                found.insert(key, (tokens, provider.to_owned()));
            }
            None => {
                found.remove(&key);
            }
        }
    }
    let value: serde_json::Map<String, Value> = found
        .iter()
        .map(|(key, (tokens, provider))| (key.clone(), json!({"tokens": tokens, "provider": provider})))
        .collect();
    drop(map);
    if let Some(folder) = state_folder().filter(|_| !crate::faults::planted("windows-not-kept")) {
        let _ = write_private(&folder, "windows.json", &serde_json::to_vec(&Value::Object(value)).unwrap_or_default());
    }
}

/// Writes `name` in `folder` through a temporary file renamed over it, the folder made 0700 and the file 0600.
fn write_private(folder: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
    let temporary = folder.join(format!("{name}.tmp"));
    let mut file =
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&temporary)?;
    std::io::Write::write_all(&mut file, bytes)?;
    file.sync_all()?;
    std::fs::rename(&temporary, folder.join(name))
}

/// A random id of 32 hex digits.
pub(super) fn random_id() -> String {
    let mut bytes = [0_u8; 16];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        let _ = std::io::Read::read_exact(&mut file, &mut bytes);
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The AI clock in Unix seconds, for the idle rule. A gate build adds the seconds in the file
/// `BOLTTY_GATE_AI_CLOCK_FILE` names, read at each use.
fn clock() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    #[cfg(feature = "control-faults")]
    if let Some(path) = std::env::var_os("BOLTTY_GATE_AI_CLOCK_FILE")
        && let Ok(text) = std::fs::read_to_string(path)
        && let Ok(added) = text.trim().parse::<u64>()
    {
        return now + added;
    }
    now
}

/// Whether the pane's command blocks may be read for the record's `run`: not in a gate build that says
/// `BOLTTY_GATE_AI_BLOCKS=off`.
fn blocks_readable() -> bool {
    #[cfg(feature = "control-faults")]
    return std::env::var("BOLTTY_GATE_AI_BLOCKS").as_deref() != Ok("off");
    #[cfg(not(feature = "control-faults"))]
    true
}

/// Tokens estimated from text: four bytes a token, rounded up (three with the planted `compact-estimator-off`).
fn estimate(bytes: usize) -> u64 {
    let per = if crate::faults::planted("compact-estimator-off") { 3 } else { 4 };
    bytes.div_ceil(per) as u64
}

/// A number with commas between its thousands: 200,000.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, c) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// How a compaction started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trigger {
    Auto,
    Manual,
    Idle,
    /// The saved conversation reached its size limit.
    Size,
}

impl Trigger {
    fn name(self) -> &'static str {
        match self {
            Trigger::Auto => "auto",
            Trigger::Manual => "manual",
            Trigger::Idle => "idle",
            Trigger::Size => "size",
        }
    }
}

/// The last answer's counts.
#[derive(Clone, Copy, Default)]
struct Cache {
    input: u64,
    read: u64,
}

/// A pane's conversation as the provider sees it.
pub(super) struct Log {
    /// The conversation's random id: its saved file's name and xAI's `prompt_cache_key`.
    pub id: String,
    pub turns: Vec<model::Turn>,
    /// The next turn's id.
    next: u64,
    /// The full name of the model that answered last.
    pub route: Option<String>,
    /// The window in force at the last answer.
    window: Option<Window>,
    /// The provider's count of the last answer (input and output), when one came.
    last_tokens: Option<u64>,
    /// When the last answer ended, on the AI clock.
    last_used: Option<u64>,
    summary: Option<String>,
    /// The compaction records, each with the turns it replaced (`transcript`).
    pub compactions: Vec<Value>,
    cache: Cache,
    /// The last command the model put into the input, and how many command blocks the pane had then.
    proposed: Option<(String, usize)>,
    /// What the conversation's display turns carry beyond their text, by display turn.
    extras: BTreeMap<usize, serde_json::Map<String, Value>>,
    /// The window-full notice, while it stands.
    notice: Option<Value>,
    /// The system blocks of the last request (for the planted `edit-rewrites-history`).
    last_system: Option<Vec<String>>,
    /// A compaction is running.
    compacting: bool,
    /// The saved file was looked for (once per pane and server run).
    loaded: bool,
    /// When the saved conversation was first written (Unix ms), 0 before.
    created: i64,
    /// The prompt levels in force at the last answer, for the saved file.
    levels: Value,
}

impl Default for Log {
    fn default() -> Self {
        Self {
            id: random_id(),
            turns: Vec::new(),
            next: 1,
            route: None,
            window: None,
            last_tokens: None,
            last_used: None,
            summary: None,
            compactions: Vec::new(),
            cache: Cache::default(),
            proposed: None,
            extras: BTreeMap::new(),
            notice: None,
            last_system: None,
            compacting: false,
            loaded: false,
            created: 0,
            levels: Value::Null,
        }
    }
}

impl Log {
    fn new_id(&mut self) -> String {
        let id = format!("t{}", self.next);
        self.next += 1;
        id
    }

    fn extra(&mut self, turn: usize, key: &str, value: Value) {
        self.extras.entry(turn).or_default().insert(key.to_owned(), value);
    }

    /// `ai_conversation`'s reply: the conversation's id, its display turns with what they carry beyond their text,
    /// and the last answer's cache counts.
    pub(super) fn reply(&self, turns: &[Turn]) -> Value {
        let turns: Vec<Value> = turns.iter().enumerate().map(|(at, turn)| self.decorate(at, turn)).collect();
        let share = (self.cache.read * 100).checked_div(self.cache.input).unwrap_or(0);
        json!({"id": self.id, "turns": turns,
            "cache": {"input": self.cache.input, "read": self.cache.read, "share": share}})
    }

    /// A display turn as `ai_conversation` gives it: a compaction's line as its own kind, an answer with its
    /// usage, proposed command, tool calls, wait and retry.
    fn decorate(&self, index: usize, turn: &Turn) -> Value {
        if turn.sent["kind"] == "compaction" {
            return json!({"kind": "compaction", "text": turn.text, "compaction_id": turn.sent["compaction_id"],
                "feature": turn.feature});
        }
        let mut value = turn.json();
        let Some(object) = value.as_object_mut() else { return value };
        if !turn.user {
            object.insert("proposed".into(), Value::Null);
            object.insert("tool_calls".into(), json!([]));
        }
        if let Some(extra) = self.extras.get(&index) {
            for (key, item) in extra {
                if key == "wait" && turn.state != "waiting" {
                    continue;
                }
                object.insert(key.clone(), item.clone());
            }
        }
        value
    }

    /// The compactions without their transcripts, and the window-full notice: `ai_compactions`.
    fn compactions_reply(&self) -> Value {
        let records: Vec<Value> = self
            .compactions
            .iter()
            .map(|record| {
                let mut record = record.clone();
                if let Some(object) = record.as_object_mut() {
                    object.remove("transcript");
                }
                record
            })
            .collect();
        json!({"compactions": records, "notice": self.notice})
    }

    /// Forgets the conversation (Clear), keeping nothing of it.
    pub(super) fn clear(&mut self) {
        *self = Self { loaded: true, ..Self::default() };
    }

    /// The conversation as the store saves it.
    fn saved(&self) -> ai_store::Saved {
        ai_store::Saved {
            id: self.id.clone(),
            pane: String::new(),
            created: self.created,
            updated: 0,
            route: self.route.clone().unwrap_or_default(),
            levels: self.levels.clone(),
            window: self.window.as_ref().map_or(Value::Null, |w| json!({"tokens": w.tokens, "source": w.source})),
            turns: self.turns.iter().map(model::Turn::to_json).collect(),
            compactions: self.compactions.clone(),
            cache: json!({"input": self.cache.input, "read": self.cache.read}),
        }
    }

    /// Takes back what the store saved (or read): its id, and its turns and records as they are on disk, masked, so
    /// the next request's prefix is the file's.
    fn take_saved(&mut self, saved: &ai_store::Saved) {
        let turns: Option<Vec<model::Turn>> = saved.turns.iter().map(model::Turn::from_json).collect();
        if let Some(turns) = turns {
            self.turns = turns;
        }
        self.id = saved.id.clone();
        self.created = saved.created;
        self.compactions = saved.compactions.clone();
        if !saved.route.is_empty() {
            self.route = Some(saved.route.clone());
        }
        self.summary = self.compactions.last().and_then(|record| record["summary"].as_str()).map(str::to_owned);
        self.cache.input = saved.cache["input"].as_u64().unwrap_or(self.cache.input);
        self.cache.read = saved.cache["read"].as_u64().unwrap_or(self.cache.read);
        // Turn ids go on from the highest one saved.
        let highest = self.turns.iter().filter_map(|turn| turn.id.strip_prefix('t')?.parse::<u64>().ok()).max();
        self.next = self.next.max(highest.map_or(1, |n| n + 1));
    }
}

/// The line a compaction shows in the conversation.
fn compaction_line(share: u64, window: u64) -> String {
    format!(
        "Earlier messages were summarised to make room (the conversation reached {share}% of {} tokens). View them.",
        grouped(window)
    )
}

/// The conversation's turns as the window shows them, made from a saved conversation after a restart: a line for
/// each compaction, then each question (the text after its context and terminal output) and each answer's text. Tool
/// calls, their results and the summary turn are not shown, as they were not before.
fn display_from_log(log: &Log) -> Vec<Turn> {
    let model = log.route.clone();
    let mut shown: Vec<Turn> = log
        .compactions
        .iter()
        .map(|record| {
            let window = record["window"].as_u64().unwrap_or(0);
            let share = record["tokens_before"].as_u64().unwrap_or(0) * 100 / window.max(1);
            Turn {
                user: false,
                feature: "panel",
                text: compaction_line(share, window),
                sent: json!({"kind": "compaction", "compaction_id": record["id"]}),
                model: model.clone(),
                state: "done",
                error: None,
            }
        })
        .collect();
    for turn in &log.turns {
        let texts: Vec<&str> = turn
            .parts
            .iter()
            .filter_map(|part| match part {
                model::Part::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let text = texts.join("\n\n");
        if text.is_empty() || (turn.role == model::Role::User && text.starts_with("<summary>\n")) {
            continue;
        }
        let user = turn.role == model::Role::User;
        let text = if user { text.rsplit_once("Question: ").map_or(text.as_str(), |(_, q)| q).to_owned() } else { text };
        shown.push(Turn {
            user,
            feature: "panel",
            text,
            sent: Value::Null,
            model: if user { None } else { model.clone() },
            state: "done",
            error: None,
        });
    }
    shown
}

/// What the request thread hands over for one question.
pub(super) struct Job {
    pub entry: Entry,
    pub target: model::Model,
    pub limits: model::Limits,
    pub feature: &'static str,
    /// The user turn as sent: the `<context>` block, the terminal output and the question, masked.
    pub content: String,
    /// The display turn of the answer.
    pub index: usize,
    pub settings: ContextSettings,
}

/// How an answer ended, for the display turn.
pub(super) struct Finished {
    pub text: String,
    pub state: model::State,
    pub error: Option<String>,
}

/// What a request needs besides its turns.
struct Shape {
    system: Vec<String>,
    tools: Vec<model::Tool>,
    cache_key: Option<String>,
}

/// The tool turns allowed in one answer, with the planted faults that move the cap.
fn tool_cap(settings: &ContextSettings) -> u32 {
    let cap = settings.number("ai_tool_turns");
    if crate::faults::planted("cap-ignored") {
        100
    } else if crate::faults::planted("cap-off-by-one") {
        cap + 1
    } else {
        cap
    }
}

impl Engine {
    /// The request's fixed part for this model and feature.
    fn ai_shape(&self, entry: &Entry, settings: &ContextSettings, feature: &str, log_id: &str, tab: &Tab) -> Shape {
        let mut system = settings.system_of(entry, feature);
        // The planted `cwd-in-system` puts the pane's folder in the system text, which breaks the cached prefix.
        if crate::faults::planted("cwd-in-system")
            && let (Some(cwd), _) = self.ai_tool_cwd(tab)
            && let Some(last) = system.last_mut()
        {
            last.push_str(&format!("\nFolder: {cwd}"));
        }
        let zero_cap = settings.number("ai_tool_turns") == 0 && !crate::faults::planted("tools-with-zero-cap");
        let tools = if settings.tools_of(entry) && !zero_cap { ai_tools::definitions() } else { Vec::new() };
        let xai = entry.provider.as_deref() == Some("xai")
            || settings.entries.get(&entry.name).and_then(|extra| extra.auth.as_deref()) == Some("xai");
        let cache_key = xai.then(|| {
            if crate::faults::planted("cache-key-per-turn") { random_id() } else { log_id.to_owned() }
        });
        Shape { system, tools, cache_key }
    }

    fn ai_publish(&self, tab: &Tab, event: Value) {
        self.0.1.publish(&tab.id, &tab.allowed, event);
    }

    /// The tokens in use with a new turn of `adding` bytes: the provider's count of the last answer when there is
    /// one, else an estimate of everything sent; plus the new turn's estimate.
    fn ai_in_use(log: &Log, shape: &Shape, adding: usize) -> u64 {
        let estimated = || {
            let tools: usize = shape.tools.iter().map(|tool| tool.description.len() + tool.schema.to_string().len()).sum();
            let system: usize = shape.system.iter().map(String::len).sum();
            estimate(tools + system + log.turns.iter().map(model::Turn::size).sum::<usize>())
        };
        log.last_tokens.unwrap_or_else(estimated) + estimate(adding)
    }

    /// Answers the question of `job` in the pane's conversation: compacts first when it must, then sends the
    /// question and the tool turns that follow, and stores what was sent. The text streams to `on_text`.
    pub(super) fn ai_converse(
        &self,
        tab: &Arc<Tab>,
        job: Job,
        cancel: &model::Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Finished {
        let settings = &job.settings;
        self.ai_log_loaded(tab);
        let window = settings.window_of(&job.entry);
        // The planted `compaction-uses-detected` measures against the provider's window, not the user's.
        let measure =
            if crate::faults::planted("compaction-uses-detected") { settings.window_without_user(&job.entry) } else { window.clone() };
        tab.ai.lock().unwrap().log.levels = settings.levels(&job.entry, job.feature);
        let log_id = tab.ai.lock().unwrap().log.id.clone();
        let at_limit = ai_store::at_limit(self, &tab.id);
        let shape = self.ai_shape(&job.entry, settings, job.feature, &log_id, tab);
        let failed = |text: String| Finished { text: String::new(), state: model::State::Failed, error: Some(text) };

        // Compact first when the question takes the conversation to its share of the window, when the saved file is
        // at its limit, or when a big conversation is asked again after a silence.
        enum Before {
            Send,
            Compact(Trigger),
            Full,
            Trim,
        }
        let (before, in_use) = {
            let conversation = tab.ai.lock().unwrap();
            let log = &conversation.log;
            let in_use = Self::ai_in_use(log, &shape, job.content.len());
            let window_tokens = measure.tokens.max(1);
            let at = u64::from(settings.number("ai_compact_at"))
                + if crate::faults::planted("compact-at-wrong-share") { 10 } else { 0 };
            let auto = settings.auto_compact;
            let at_share = in_use * 100 >= window_tokens * at;
            let past = in_use > window_tokens;
            let idle_minutes = u64::from(settings.number("ai_compact_idle_minutes"));
            let silent = log.last_used.is_some_and(|at| {
                crate::faults::planted("idle-no-wait") || clock().saturating_sub(at) >= idle_minutes * 60
            });
            let big = in_use * 100 >= window_tokens * u64::from(settings.number("ai_compact_idle_share"))
                || crate::faults::planted("idle-ignores-share");
            let idle_on = auto || crate::faults::planted("idle-when-off");
            let before = if log.turns.is_empty() {
                Before::Send
            } else if at_limit && auto {
                Before::Compact(Trigger::Size)
            } else if auto && at_share {
                Before::Compact(Trigger::Auto)
            } else if !auto && (past || at_limit) {
                if crate::faults::planted("auto-off-compacts") {
                    Before::Compact(Trigger::Auto)
                } else if crate::faults::planted("auto-off-trims") {
                    Before::Trim
                } else {
                    Before::Full
                }
            } else if idle_on && idle_minutes > 0 && silent && big {
                Before::Compact(Trigger::Idle)
            } else {
                Before::Send
            };
            (before, in_use)
        };
        match before {
            Before::Send => {}
            Before::Full => {
                let text = if crate::faults::planted("notice-text-wrong") {
                    "The conversation is too long.".to_owned()
                } else {
                    format!(
                        "This conversation has reached the context window of {} ({} tokens).",
                        job.entry.name,
                        grouped(window.tokens)
                    )
                };
                let log = &mut tab.ai.lock().unwrap().log;
                log.notice = Some(json!({"kind": "window-full", "text": text, "button": "Compact now"}));
                return failed(text);
            }
            Before::Trim => {
                let log = &mut tab.ai.lock().unwrap().log;
                let half = log.turns.len() / 2;
                log.turns.drain(..half);
                log.last_tokens = None;
            }
            Before::Compact(trigger) => {
                let compacted = self.ai_compact(
                    tab,
                    &job.entry,
                    &job.target,
                    &job.limits,
                    settings,
                    job.feature,
                    trigger,
                    cancel,
                    in_use,
                );
                if let Err(why) = compacted {
                    return failed(format!("Could not compact the conversation first: {why}"));
                }
            }
        }

        // The question and the tool turns that follow it, up to the cap.
        let mut turns = {
            let log = &mut tab.ai.lock().unwrap().log;
            // The planted `edit-rewrites-history` rewrites the first question when the system text changed.
            if crate::faults::planted("edit-rewrites-history")
                && log.last_system.as_ref().is_some_and(|last| *last != shape.system)
                && let Some(model::Part::Text(text)) = log.turns.first_mut().and_then(|turn| turn.parts.first_mut())
            {
                text.push_str("\n(the prompt changed)");
            }
            log.last_system = Some(shape.system.clone());
            log.turns.clone()
        };
        let kept = turns.len();
        let question_id = tab.ai.lock().unwrap().log.new_id();
        turns.push(model::Turn::text(question_id, model::Role::User, job.content.clone()));
        let cap = tool_cap(settings);
        let retries = settings.number("ai_retry_max");
        let mut used = 0;
        let mut shown = String::new();
        let mut calls_made: Vec<Value> = Vec::new();
        let index = job.index;
        loop {
            let choice = if used < cap { model::ToolChoice::Auto } else { model::ToolChoice::None };
            // The planted `tool-result-rewritten` changes the tool results that were already sent once.
            if crate::faults::planted("tool-result-rewritten") && turns.len() > kept + 1 {
                let newest = turns.len() - 1;
                for turn in turns[kept..newest].iter_mut() {
                    for part in &mut turn.parts {
                        if let model::Part::ToolResult { text, .. } = part
                            && !text.ends_with(" (seen)")
                        {
                            text.push_str(" (seen)");
                        }
                    }
                }
            }
            let request = model::Request {
                system: shape.system.clone(),
                tools: shape.tools.clone(),
                tool_choice: choice,
                turns: turns.clone(),
                cache_key: if crate::faults::planted("cache-key-per-turn") {
                    shape.cache_key.as_ref().map(|_| random_id())
                } else {
                    shape.cache_key.clone()
                },
            };
            let mut on_piece = |piece: &str| {
                shown.push_str(piece);
                {
                    let mut conversation = tab.ai.lock().unwrap();
                    if let Some(turn) = conversation.turns.get_mut(index)
                        && turn.state == "waiting"
                    {
                        turn.state = "streaming";
                    }
                }
                on_text(piece);
            };
            let mut on_wait = |waiting: model::Waiting| self.ai_waiting(tab, index, waiting);
            let mut turn = model::ask_turn(&job.target, &request, &job.limits, cancel, retries, &mut on_piece, &mut on_wait);
            // A sign-in's token the API no longer takes: one refresh (shared with any other asker), then once more.
            // An xAI 403 is not retried.
            if job.target.route.signed_in() && turn.answer.text.is_empty() && turn.calls.is_empty() {
                match self.signin_retry(&job.target, turn.answer.status) {
                    Ok(Some(token)) => {
                        let target = model::Model { key: Some(token), ..job.target.clone() };
                        turn = model::ask_turn(&target, &request, &job.limits, cancel, retries, &mut on_piece, &mut on_wait);
                    }
                    Ok(None) => {}
                    Err(failure) => turn.answer.error = Some(failure.message),
                }
            }
            {
                let mut conversation = tab.ai.lock().unwrap();
                if let Some(display) = conversation.turns.get_mut(index)
                    && display.state == "waiting"
                {
                    display.state = "streaming";
                }
                let log = &mut conversation.log;
                if let Some(usage) = turn.usage.filter(|_| !crate::faults::planted("cache-counters-ignored")) {
                    log.last_tokens = Some(usage.input + usage.output);
                    log.cache = Cache { input: usage.input, read: usage.cache_read };
                    log.extra(index, "usage", json!({"input": usage.input, "output": usage.output,
                        "cache_read": usage.cache_read}));
                }
                if turn.wait_asked.is_some() {
                    log.extra(index, "retry", json!(true));
                }
            }
            let answer = turn.answer;
            if !matches!(answer.state, model::State::Done | model::State::Cut) {
                // Nothing of a failed or cancelled answer is kept: the next question follows the last good turn.
                return Finished { text: shown, state: answer.state, error: answer.error };
            }
            let mut parts = Vec::new();
            if !answer.text.is_empty() {
                parts.push(model::Part::Text(answer.text.clone()));
            }
            let calls: Vec<model::Call> = if answer.state == model::State::Cut { Vec::new() } else { turn.calls };
            if calls.is_empty() {
                if !parts.is_empty() {
                    let id = tab.ai.lock().unwrap().log.new_id();
                    turns.push(model::Turn { id, role: model::Role::Assistant, parts });
                } else {
                    turns.truncate(kept);
                }
                self.ai_keep(tab, turns, &job.entry.name, &window);
                return Finished { text: shown, state: answer.state, error: None };
            }
            let over_cap = used >= cap;
            for call in &calls {
                parts.push(model::Part::ToolUse { id: call.id.clone(), name: call.name.clone(), input: call.input.clone() });
            }
            let id = tab.ai.lock().unwrap().log.new_id();
            turns.push(model::Turn { id, role: model::Role::Assistant, parts });
            let mut results = Vec::new();
            let mut counted = false;
            for call in &calls {
                let called = if over_cap {
                    ai_tools::Called {
                        text: "error: the limit of tool turns is reached; answer now".into(),
                        error: true,
                        proposal: None,
                    }
                } else {
                    self.ai_tool_call(tab, &call.name, &call.input)
                };
                if let Some(Proposal { command, explain }) = &called.proposal {
                    self.ai_proposed(tab, index, command, explain.as_deref());
                }
                // The planted `unknown-tool-free` does not count a call of a tool Boltty does not have.
                let known = ai_tools::definitions().iter().any(|tool| tool.name == call.name);
                counted |= known || !crate::faults::planted("unknown-tool-free");
                let input: Value = serde_json::from_str(&call.input).unwrap_or_else(|_| json!(call.input));
                calls_made.push(json!({"name": call.name, "input": input, "result": called.text, "error": called.error}));
                results.push(model::Part::ToolResult { id: call.id.clone(), text: called.text, error: called.error });
            }
            tab.ai.lock().unwrap().log.extra(index, "tool_calls", json!(calls_made));
            let id = tab.ai.lock().unwrap().log.new_id();
            turns.push(model::Turn { id, role: model::Role::User, parts: results });
            if over_cap {
                self.ai_keep(tab, turns, &job.entry.name, &window);
                return Finished { text: shown, state: answer.state, error: None };
            }
            if counted {
                used += 1;
            }
        }
    }

    /// A rate-limit wait: the answer's turn says so, once a second, and the window hears of it.
    fn ai_waiting(&self, tab: &Tab, index: usize, waiting: model::Waiting) {
        let text = format!("Rate limited, trying again in {} seconds.", waiting.seconds);
        {
            let mut conversation = tab.ai.lock().unwrap();
            if let Some(turn) = conversation.turns.get_mut(index)
                && matches!(turn.state, "streaming" | "waiting")
            {
                turn.state = "waiting";
            }
            conversation.log.extra(index, "wait", json!({"seconds_left": waiting.seconds, "text": text}));
        }
        self.ai_publish(tab, json!({"kind": "ai_wait", "turn": index, "seconds": waiting.seconds,
            "retry": waiting.retry, "status": waiting.status, "text": text}));
    }

    /// A command the model put into the input: the window fills the input with it; nothing runs.
    fn ai_proposed(&self, tab: &Tab, index: usize, command: &str, explain: Option<&str>) {
        // The finished blocks: the open one at the prompt is the one the command would run in.
        let blocks = tab.terminal.lock().unwrap().blocks().0.iter().filter(|block| block.exit_code.is_some()).count();
        {
            let log = &mut tab.ai.lock().unwrap().log;
            log.proposed = Some((command.to_owned(), blocks));
            log.extra(index, "proposed", json!(command));
        }
        self.ai_publish(tab, json!({"kind": "ai_propose", "turn": index, "command": command, "explain": explain}));
        // The planted `propose-runs` types the command and Enter into the pane.
        if crate::faults::planted("propose-runs") {
            let _ = self.input(&tab.id, format!("{command}\r").as_bytes());
        }
    }

    /// Stores the turns as sent after a finished answer, and saves the conversation.
    fn ai_keep(&self, tab: &Tab, turns: Vec<model::Turn>, route: &str, window: &Window) {
        {
            let log = &mut tab.ai.lock().unwrap().log;
            log.turns = turns;
            log.route = Some(route.to_owned());
            log.window = Some(window.clone());
            log.last_used = Some(clock());
            log.notice = None;
        }
        self.ai_log_save(tab);
    }

    /// Reads the pane's saved conversation the first time it is needed in this server's run: before anything reads
    /// or adds to the pane's conversation. After a restart the pane has no turns to show yet, so they are made from
    /// the saved conversation.
    /// The store's limits are the server's own config, which the restore hands over, so none are set here.
    pub(super) fn ai_log_loaded(&self, tab: &Tab) {
        if std::mem::replace(&mut tab.ai.lock().unwrap().log.loaded, true) {
            return;
        }
        if let ai_store::Loaded::Saved(saved) = ai_store::load(self, &tab.id) {
            let mut conversation = tab.ai.lock().unwrap();
            conversation.log.take_saved(&saved);
            if conversation.turns.is_empty() {
                conversation.turns = display_from_log(&conversation.log);
            }
        }
    }

    /// Saves the pane's conversation, then takes back its turns as written (masked). The planted
    /// `transcript-unmasked` keeps the turns as they came in, so a compaction's transcript holds what the model echoed.
    fn ai_log_save(&self, tab: &Tab) {
        let mut saved = tab.ai.lock().unwrap().log.saved();
        if crate::faults::planted("transcript-unmasked") {
            let _ = ai_store::save(self, &tab.id, &mut saved);
            return;
        }
        if ai_store::save(self, &tab.id, &mut saved).is_ok() {
            tab.ai.lock().unwrap().log.take_saved(&saved);
        }
    }

    /// Whether the last proposed command ran: `yes` when a command block with its text followed it, `no` when none
    /// did, `unknown` when the pane has no command blocks to tell; None when nothing was proposed.
    fn ai_proposal_run(&self, tab: &Tab, proposed: &Option<(String, usize)>) -> Option<&'static str> {
        let (command, before) = proposed.as_ref()?;
        Some(self.ai_ran(tab, command, *before))
    }

    fn ai_ran(&self, tab: &Tab, command: &str, before: usize) -> &'static str {
        if crate::faults::planted("run-always-yes") {
            return "yes";
        }
        if !blocks_readable() {
            return "unknown";
        }
        let blocks = tab.terminal.lock().unwrap().blocks().0;
        if blocks.is_empty() {
            return "unknown";
        }
        let ran = blocks.iter().skip(before).any(|block| block.command.as_deref().map(str::trim) == Some(command.trim()));
        if ran { "yes" } else { "no" }
    }

    /// A turn with every text through the masker: what the model said may hold a secret it echoed back.
    fn ai_masked_turn(&self, turn: &model::Turn) -> model::Turn {
        let mask = |text: &str| self.0.1.policy.text(text, true).unwrap_or_else(|_| "[not shown: masking failed]".into());
        let parts = turn
            .parts
            .iter()
            .map(|part| match part {
                model::Part::Text(text) => model::Part::Text(mask(text)),
                model::Part::ToolUse { id, name, input } => {
                    model::Part::ToolUse { id: id.clone(), name: name.clone(), input: mask(input) }
                }
                model::Part::ToolResult { id, text, error } => {
                    model::Part::ToolResult { id: id.clone(), text: mask(text), error: *error }
                }
            })
            .collect();
        model::Turn { id: turn.id.clone(), role: turn.role, parts }
    }

    /// Compacts the pane's conversation with the model of `entry`: asks it for the summary (the conversation's own
    /// tools and system, the instruction last, no tool calls), then keeps the summary and the latest turns, and the
    /// record. A failure changes nothing and says why. `in_use` is the tokens in use that set it off. Returns the
    /// record's id.
    #[allow(clippy::too_many_arguments)]
    fn ai_compact(
        &self,
        tab: &Arc<Tab>,
        entry: &Entry,
        target: &model::Model,
        limits: &model::Limits,
        settings: &ContextSettings,
        feature: &'static str,
        trigger: Trigger,
        cancel: &model::Cancel,
        in_use: u64,
    ) -> Result<String, String> {
        let window = settings.window_of(entry);
        let (turns, summary, log_id, proposed) = {
            let mut conversation = tab.ai.lock().unwrap();
            let log = &mut conversation.log;
            if log.compacting {
                return Err("a compaction is already running".into());
            }
            log.compacting = true;
            (log.turns.clone(), log.summary.clone(), log.id.clone(), log.proposed.clone())
        };
        let shape = self.ai_shape(entry, settings, feature, &log_id, tab);
        let result = self.ai_compact_with(tab, entry, target, limits, settings, feature, trigger, cancel, in_use, &window, &shape, turns, summary, proposed);
        let mut conversation = tab.ai.lock().unwrap();
        conversation.log.compacting = false;
        // The planted `failed-compaction-changes-state` drops the oldest turns and shows a compaction line even when
        // the summary failed.
        if result.is_err() && crate::faults::planted("failed-compaction-changes-state") {
            let half = conversation.log.turns.len() / 2;
            conversation.log.turns.drain(..half);
            conversation.turns.push(Turn {
                user: false,
                feature,
                text: "Earlier messages were summarised to make room.".into(),
                sent: json!({"kind": "compaction", "compaction_id": null}),
                model: Some(entry.name.clone()),
                state: "done",
                error: None,
            });
        }
        drop(conversation);
        if result.is_ok() {
            self.ai_log_save(tab);
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn ai_compact_with(
        &self,
        tab: &Arc<Tab>,
        entry: &Entry,
        target: &model::Model,
        limits: &model::Limits,
        settings: &ContextSettings,
        feature: &'static str,
        trigger: Trigger,
        cancel: &model::Cancel,
        in_use: u64,
        window: &Window,
        shape: &Shape,
        turns: Vec<model::Turn>,
        summary: Option<String>,
        proposed: Option<(String, usize)>,
    ) -> Result<String, String> {
        let instruction = match summary.filter(|_| !crate::faults::planted("no-previous-summary")) {
            Some(previous) => {
                format!("{SUMMARY_UPDATE}\n\n<previous-summary>\n{previous}\n</previous-summary>\n\n{SUMMARY_ASK}")
            }
            None => SUMMARY_ASK.to_owned(),
        };
        let mut asked = turns.clone();
        asked.push(model::Turn::text("summary-request", model::Role::User, instruction));
        let mut system = shape.system.clone();
        if crate::faults::planted("summary-different-system")
            && let Some(last) = system.last_mut()
        {
            last.push_str("\nYou write summaries.");
        }
        let choice = if crate::faults::planted("summary-allows-tools") { model::ToolChoice::Auto } else { model::ToolChoice::None };
        let request = model::Request {
            system,
            tools: shape.tools.clone(),
            tool_choice: choice,
            turns: asked,
            cache_key: shape.cache_key.clone(),
        };
        let mut ignore = |_: &str| {};
        let mut on_wait = |waiting: model::Waiting| {
            self.ai_publish(tab, json!({"kind": "ai_wait", "seconds": waiting.seconds, "retry": waiting.retry,
                "status": waiting.status, "compacting": true}));
        };
        let reply = model::ask_turn(target, &request, limits, cancel, settings.number("ai_retry_max"), &mut ignore, &mut on_wait);
        if !reply.calls.is_empty() {
            return Err("the model called a tool instead of writing the summary".into());
        }
        match reply.answer.state {
            model::State::Done => {}
            model::State::Cancelled => return Err("cancelled".into()),
            _ => return Err(reply.answer.error.unwrap_or_else(|| "the summary was cut off".into())),
        }
        let masked = |text: &str| self.0.1.policy.text(text, true).map_err(|failure| failure.message);
        let text = masked(reply.answer.text.trim())?;
        if text.is_empty() {
            return Err("the model wrote an empty summary".into());
        }

        // The turns kept verbatim: the most recent ones within the budget, starting at a user question or an
        // assistant turn, never at the results of a tool call whose call would be left out.
        let mut budget = u64::from(settings.number("ai_compact_keep_tokens")).min(window.tokens / 4);
        if crate::faults::planted("kept-over-budget") {
            budget *= 3;
        }
        let mut start = turns.len();
        let mut size = 0;
        for at in (0..turns.len()).rev() {
            size += estimate(turns[at].size());
            if size > budget {
                break;
            }
            if !turns[at].has_results() || crate::faults::planted("kept-splits-tool-pair") {
                start = at;
            }
        }
        let kept: Vec<model::Turn> = turns[start..].to_vec();
        let run = self.ai_proposal_run(tab, &proposed);
        let (cwd, _) = self.ai_tool_cwd(tab);
        let transcript: Vec<Value> = if crate::faults::planted("transcript-unmasked") {
            turns.iter().map(model::Turn::to_json).collect()
        } else {
            turns.iter().map(|turn| self.ai_masked_turn(turn).to_json()).collect()
        };
        let command = proposed.as_ref().map(|(command, _)| masked(command)).transpose()?;
        let pane = self.pane_restore_id(&tab.id).unwrap_or_else(|| tab.id.clone());

        let mut conversation = tab.ai.lock().unwrap();
        let summary_id = conversation.log.new_id();
        let mut new_turns = vec![model::Turn::text(
            summary_id,
            model::Role::User,
            format!("<summary>\n{text}\n</summary>\nThis summary replaces the earlier messages of this conversation."),
        )];
        new_turns.extend(kept.iter().cloned());
        let tokens_after = estimate(new_turns.iter().map(model::Turn::size).sum::<usize>());
        let mut share = in_use * 100 / window.tokens.max(1);
        if crate::faults::planted("line-percent-wrong") {
            share += 1;
        }
        let usage = reply.usage.map(|usage| json!({"input": usage.input, "output": usage.output}));
        let id = random_id();
        let unix_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let mut record = json!({
            "format": RECORD_FORMAT,
            "id": id,
            "time": unix_ms,
            "trigger": trigger.name(),
            "pane": pane,
            "cwd": cwd,
            "route": entry.name,
            "window": window.tokens,
            "window_source": window.source,
            "levels": settings.levels(entry, feature),
            "last_proposed": {"command": command, "run": run},
            "tokens_before": in_use,
            "tokens_after": tokens_after,
            "summary": text,
            "kept": kept.iter().map(|turn| turn.id.clone()).collect::<Vec<_>>(),
            "usage": usage,
            "transcript": transcript,
        });
        if crate::faults::planted("record-missing-field")
            && let Some(object) = record.as_object_mut()
        {
            object.remove("kept");
        }
        let line = compaction_line(share, window.tokens);
        let log = &mut conversation.log;
        log.turns = new_turns;
        log.summary = Some(text);
        log.last_tokens = None;
        log.window = Some(window.clone());
        log.notice = None;
        log.compactions.push(record);
        conversation.turns.push(Turn {
            user: false,
            feature,
            text: line,
            sent: json!({"kind": "compaction", "compaction_id": id}),
            model: Some(entry.name.clone()),
            state: "done",
            error: None,
        });
        let after_turn = conversation.turns.len() - 1;
        drop(conversation);
        self.ai_publish(tab, json!({"kind": "ai_compacted", "id": id, "turn": after_turn, "trigger": trigger.name(),
            "share": share, "window": window.tokens, "tokens_before": in_use, "tokens_after": tokens_after}));
        Ok(id)
    }

    /// The operations of this module: `ai_compact` {tab_id} (Compact now), `ai_compactions` {tab_id} (the records
    /// and the window-full notice), `ai_compaction_transcript` {tab_id, compaction} (the turns a compaction replaced,
    /// read-only) and `ai_window` {model} (the window in force). None for any other operation.
    pub(super) fn ai_context_request(&self, op: &str, args: &Value) -> Option<Result<Value, CoreError>> {
        Some(match op {
            "ai_compact" => self.ai_compact_now(args),
            "ai_compactions" => (|| {
                fields(args, &["tab_id"])?;
                let tab = self.tab(string(args, "tab_id")?, true)?;
                self.ai_log_loaded(&tab);
                Ok(tab.ai.lock().unwrap().log.compactions_reply())
            })(),
            "ai_compaction_transcript" => (|| {
                fields(args, &["tab_id", "compaction"])?;
                let tab = self.tab(string(args, "tab_id")?, true)?;
                let id = string(args, "compaction")?;
                self.ai_log_loaded(&tab);
                let conversation = tab.ai.lock().unwrap();
                let record = conversation.log.compactions.iter().find(|record| record["id"] == id);
                let record = record.ok_or_else(|| error("not_found", "no such compaction"))?;
                Ok(json!({"turns": record["transcript"]}))
            })(),
            "ai_window" => (|| {
                fields(args, &["model"])?;
                let ai = self.0.1.ai.lock().unwrap();
                let entry = ai.named(string(args, "model")?).ok_or_else(|| error("not_found", "no such model"))?;
                let window = ai.context.window_of(&entry);
                Ok(json!({"tokens": window.tokens, "source": window.source, "detected": window.detected}))
            })(),
            _ => return None,
        })
    }

    /// `ai_compact`: Compact now, with the model that answered last (else the panel's). Answers {id} once the
    /// record is made.
    fn ai_compact_now(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["tab_id"])?;
        let tab = self.tab(string(args, "tab_id")?, true)?;
        let settings = self.0.1.ai.lock().unwrap().context.clone();
        self.ai_log_loaded(&tab);
        let (route, busy, count) = {
            let conversation = tab.ai.lock().unwrap();
            let busy = conversation.stream.is_some()
                && conversation.turns.last().is_some_and(|turn| matches!(turn.state, "streaming" | "waiting"));
            (conversation.log.route.clone(), busy, conversation.log.turns.len())
        };
        if busy {
            return Err(error("busy", "an answer is still coming: wait for it or cancel it first"));
        }
        if count < 2 {
            return Err(error("nothing_to_compact", "there is nothing to compact yet"));
        }
        let entry = {
            let ai = self.0.1.ai.lock().unwrap();
            route.as_deref().and_then(|name| ai.named(name)).or_else(|| ai.model_for(None, "panel"))
        };
        let entry = entry.ok_or_else(|| error("not_found", NO_MODEL))?;
        let (target, limits) = self.ai_target(&entry)?;
        let shape = self.ai_shape(&entry, &settings, "panel", &tab.ai.lock().unwrap().log.id.clone(), &tab);
        let in_use = Self::ai_in_use(&tab.ai.lock().unwrap().log, &shape, 0);
        let cancel = model::Cancel::default();
        tab.ai.lock().unwrap().compact_cancel = Some(cancel.clone());
        let result = self.ai_compact(&tab, &entry, &target, &limits, &settings, "panel", Trigger::Manual, &cancel, in_use);
        tab.ai.lock().unwrap().compact_cancel = None;
        match result {
            Ok(id) => Ok(json!({"id": id})),
            Err(why) => Err(error("compact_failed", why)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_grouped_by_thousands() {
        assert_eq!(grouped(200_000), "200,000");
        assert_eq!(grouped(32_768), "32,768");
        assert_eq!(grouped(999), "999");
    }

    #[test]
    fn settings_take_their_ranges() {
        let mut settings = ContextSettings::default();
        assert!(settings.setting("ai_compact_at", &json!(95)).unwrap());
        assert!(settings.setting("ai_compact_at", &json!(96)).is_err());
        assert!(settings.setting("ai_tool_turns", &json!(11)).is_err());
        assert!(settings.setting("ai_tool_turns", &json!(0)).unwrap());
        assert!(!settings.setting("ai_context_lines", &json!(5)).unwrap());
        let bad = settings.entry("key/anthropic/x", &json!({"context_window": 4095})).unwrap_err();
        assert_eq!(
            bad.message,
            "ai_models entry \"key/anthropic/x\": context_window must be a whole number of tokens from 4096 to 10000000 \
             (for example 200000). Remove the key to use the detected value."
        );
        for good in [4096, 10_000_000] {
            assert!(settings.entry("x", &json!({"context_window": good})).is_ok());
        }
        for bad in [json!(0), json!(-5), json!("abc"), json!(10_000_001), json!(1.5)] {
            assert!(settings.entry("x", &json!({"context_window": bad})).is_err());
        }
    }

    #[test]
    fn levels_count_characters_and_default_to_add() {
        let mut settings = ContextSettings::default();
        settings.setting("ai_system_prompt", &json!("héllo")).unwrap();
        settings.setting("ai_default_prompt", &json!("D")).unwrap();
        let entry = Entry {
            name: "key/anthropic/m".into(),
            cloud: true,
            provider: Some("anthropic".into()),
            protocol: model::Protocol::Anthropic,
            url: "https://api.anthropic.com".into(),
            model: "m".into(),
            auth: None,
        };
        let levels = settings.levels(&entry, "ask");
        assert_eq!(levels["global"], json!({"mode": "add", "chars": 5}));
        assert_eq!(levels["model"], json!({"mode": "add", "chars": 0}));
        assert_eq!(levels["default"]["hash"], json!(model::sha256_hex("D")));
    }
}
