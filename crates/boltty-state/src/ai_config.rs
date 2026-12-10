//! AI help's settings: the user's models, which one answers each feature, what is sent with a question, how long
//! an answer may take, the system prompts, and how a conversation is compacted, retried and kept (docs/config.md, "AI
//! help"). A model's key is never a setting: it lives in the system keyring, and an entry that holds one is refused.
//!
//! A model is named `[auth]/provider/model` ([`ModelName`]): `key/anthropic/<model>`,
//! `signin/xai/grok-4`, `local/qwen/qwen3-coder`. Names Boltty wrote before that form are rewritten to it once
//! ([`AiConfig::full_names`]); a name the user wrote by hand, without a slash, stays as it is.

use serde_json::{Map, Value, json};

use crate::prompt_stack::{self, Level, Mode};

/// The error for a model entry that holds a key.
pub const KEY_IN_CONFIG: &str =
    "ai_models entries never hold a key; enter it in Accounts & models, which keeps it in the system keyring";
/// The most models the list may hold.
const MODELS_MAX: usize = 32;
/// An entry's fields, in the order Settings writes them.
const FIELDS: [&str; 12] = [
    "name",
    "kind",
    "server",
    "provider",
    "protocol",
    "url",
    "model",
    "auth",
    "tools",
    "context_window",
    "prompt",
    "prompt_mode",
];
/// The longest name an entry may have: `signin/anthropic/` and a model id of 256 bytes, with room for a suffix
/// that tells two of the same name apart.
const NAME_MAX: usize = 320;
/// The context window a model entry may set, in tokens.
pub const WINDOW_LEAST: u64 = 4096;
pub const WINDOW_MOST: u64 = 10_000_000;
/// The providers a model name may give, in Accounts & models' order, local last.
pub const NAME_PROVIDERS: [&str; 5] = ["anthropic", "openai", "xai", "google", "local"];
/// The providers that offer a sign-in, with the `auth` their entries carry.
pub const SIGNINS: [(&str, &str); 3] = [("anthropic", "anthropic"), ("openai", "chatgpt"), ("xai", "xai")];
/// The prompt settings of the two features: text key, mode key.
pub const FEATURE_PROMPTS: [(&str, &str); 2] = [("ai_ask_prompt", "ai_ask_prompt_mode"), ("ai_panel_prompt", "ai_panel_prompt_mode")];
/// Field names that would hold a key.
const KEY_FIELDS: [&str; 3] = ["key", "api_key", "token"];

/// The whole-number settings: key, default, least and most.
pub const NUMBERS: [(&str, u32, u32, u32); 16] = [
    ("ai_context_lines", 50, 0, 2000),
    ("ai_block_lines", 400, 10, 5000),
    ("ai_connect_timeout_s", 5, 1, 60),
    ("ai_first_word_timeout_s", 60, 5, 600),
    ("ai_idle_timeout_s", 30, 5, 600),
    ("ai_answer_timeout_s", 300, 30, 3600),
    ("ai_answer_kib", 64, 4, 1024),
    ("ai_max_tokens", 4096, 256, 65536),
    ("ai_tool_turns", 4, 0, 10),
    ("ai_compact_at", 80, 50, 95),
    ("ai_compact_keep_tokens", 8000, 1000, 100_000),
    ("ai_compact_idle_minutes", 5, 0, 240),
    ("ai_compact_idle_share", 50, 10, 95),
    ("ai_retry_max", 4, 0, 8),
    ("ai_conversation_days", 30, 1, 365),
    ("ai_conversation_mib", 64, 8, 1024),
];

/// Where a model runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Local,
    Cloud,
}

/// One of the user's models, as its entry gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiModel {
    pub name: String,
    pub kind: Kind,
    /// A local model's server (`lmstudio`, `ollama`, `other`).
    pub server: Option<String>,
    /// A cloud model's provider (`anthropic`, `openrouter`, `openai`, `other`).
    pub provider: Option<String>,
    /// `openai`, `anthropic`, or `responses` (OpenAI's Responses API, for a ChatGPT plan's models).
    pub protocol: String,
    pub url: String,
    pub model: String,
    /// The sign-in a model is reached through (`chatgpt`, `anthropic` or `xai`), which has no key of any kind; None
    /// for a model reached with a key, or a local one.
    pub auth: Option<String>,
    /// Whether the model is offered Boltty's tools; None is on for a cloud model and off for a local one.
    pub tools: Option<bool>,
    /// The context window the user set, in tokens; None is the detected value or the default.
    pub context_window: Option<u32>,
    /// The model's own prompt level, and its mode (None is add).
    pub prompt: Option<String>,
    pub prompt_mode: Option<Mode>,
}

/// AI help's settings, with Boltty's defaults for the ones a file leaves out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiConfig {
    pub models: Vec<AiModel>,
    pub default: Option<String>,
    /// None is "Same as default".
    pub ask_model: Option<String>,
    pub panel_model: Option<String>,
    pub send_shell_folder: bool,
    /// The whole-number settings of [`NUMBERS`], in its order.
    pub numbers: [u32; NUMBERS.len()],
    /// The local endpoints Accounts & models keeps, with or without models switched on.
    pub endpoints: Vec<crate::accounts::Endpoint>,
    /// The user's edit of Boltty's default prompt; None is Boltty's own text.
    pub default_prompt: Option<String>,
    /// The global prompt level, and each feature's.
    pub system_prompt: Level,
    pub ask_prompt: Level,
    pub panel_prompt: Level,
    /// Each provider's prompt level, by provider id, in the file's order.
    pub provider_prompts: Vec<(String, Level)>,
    /// Whether a conversation is compacted when it nears its context window.
    pub auto_compact: bool,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            models: Vec::new(),
            default: None,
            ask_model: None,
            panel_model: None,
            send_shell_folder: true,
            numbers: NUMBERS.map(|(_, default, _, _)| default),
            endpoints: Vec::new(),
            default_prompt: None,
            system_prompt: Level::default(),
            ask_prompt: Level::default(),
            panel_prompt: Level::default(),
            provider_prompts: Vec::new(),
            auto_compact: true,
        }
    }
}

fn planted(name: &str) -> bool {
    crate::faults::planted(name)
}

impl AiConfig {
    /// Whether this crate reads `key` here.
    pub fn owns(key: &str) -> bool {
        key.starts_with("ai_")
    }

    /// The number setting `key` holds now.
    pub fn number(&self, key: &str) -> Option<u32> {
        NUMBERS.iter().position(|(name, ..)| *name == key).map(|at| self.numbers[at])
    }

    /// Reads one setting of the file.
    pub fn apply(&mut self, key: &str, value: &Value) -> Result<(), String> {
        match key {
            "ai_models" => self.models = models(value)?,
            "ai_endpoints" => self.endpoints = crate::accounts::endpoints(value)?,
            "ai_default" | "ai_ask_model" | "ai_panel_model" => {
                let name = match value {
                    Value::Null => None,
                    Value::String(name) if !name.trim().is_empty() => Some(name.trim().to_owned()),
                    _ => return Err(format!("{key} must be the name of one of ai_models")),
                };
                match key {
                    "ai_default" => self.default = name,
                    "ai_ask_model" => self.ask_model = name,
                    _ => self.panel_model = name,
                }
            }
            "ai_send_shell_folder" => {
                self.send_shell_folder = value.as_bool().ok_or("ai_send_shell_folder must be true or false")?;
            }
            "ai_auto_compact" => {
                self.auto_compact = value.as_bool().ok_or("ai_auto_compact must be true or false")?;
            }
            "ai_default_prompt" => {
                // Boltty's own text, written back, is the same as no edit: a later release's wording then reaches
                // the user.
                self.default_prompt = prompt_value(key, value)?.filter(|text| text != prompt_stack::DEFAULT_PROMPT);
            }
            "ai_system_prompt" => self.system_prompt.text = prompt_value(key, value)?,
            "ai_ask_prompt" => self.ask_prompt.text = prompt_value(key, value)?,
            "ai_panel_prompt" => self.panel_prompt.text = prompt_value(key, value)?,
            "ai_system_prompt_mode" => self.system_prompt.mode = mode_value(key, value)?,
            "ai_ask_prompt_mode" => self.ask_prompt.mode = mode_value(key, value)?,
            "ai_panel_prompt_mode" => self.panel_prompt.mode = mode_value(key, value)?,
            "ai_provider_prompts" => self.provider_prompts = provider_prompts(value)?,
            _ => {
                let at = NUMBERS
                    .iter()
                    .position(|(name, ..)| *name == key)
                    .ok_or_else(|| crate::config::unknown_field(key))?;
                let (_, _, least, most) = match NUMBERS[at] {
                    ("ai_compact_at", default, ..) if planted("compact-at-unbounded") => ("ai_compact_at", default, 0, u32::MAX),
                    other => other,
                };
                self.numbers[at] = value
                    .as_u64()
                    .filter(|n| (u64::from(least)..=u64::from(most)).contains(n))
                    .ok_or_else(|| format!("{key} must be a whole number from {least} to {most}"))?
                    as u32;
            }
        }
        Ok(())
    }

    /// The checks across settings, once all are read: each model choice names a model of the list, by its name or
    /// by a full name without its auth word that one of the list's entries answers to ([`AiConfig::resolve`]).
    pub fn check(&self) -> Result<(), String> {
        if planted("config-unknown-model-ok") {
            return Ok(());
        }
        for (key, name) in [("ai_default", &self.default), ("ai_ask_model", &self.ask_model), ("ai_panel_model", &self.panel_model)] {
            if let Some(name) = name {
                self.resolve(name).map_err(|why| format!("{key} names {name}{why}"))?;
            }
        }
        Ok(())
    }

    /// The entry a model choice names: the entry of exactly that name; else, for a full name without its auth word
    /// (`anthropic/<model>`), the provider's key route when the list has it, else its sign-in route. The
    /// error is the rest of a sentence that begins with the name ("{name}{error}").
    pub fn resolve(&self, name: &str) -> Result<&AiModel, String> {
        if let Some(model) = self.models.iter().find(|model| model.name == name) {
            return Ok(model);
        }
        let not_listed = || ", which is not in ai_models".to_owned();
        let Ok(parsed) = ModelName::parse(name) else { return Err(not_listed()) };
        if parsed.auth.is_some() || parsed.provider == "local" {
            return Err(not_listed());
        }
        for auth in [Auth::Key, Auth::SignIn] {
            let full = ModelName { auth: Some(auth), ..parsed.clone() }.to_string();
            if let Some(model) = self.models.iter().find(|model| model.name == full) {
                return Ok(model);
            }
        }
        let provider = crate::accounts::provider(&parsed.provider).map_or(parsed.provider.as_str(), |p| p.name);
        Err(format!(
            ", which needs {provider} set up: add a key or sign in to {provider} in Accounts & models, then switch {} \
             on",
            parsed.model
        ))
    }

    /// The route a model choice takes when the providers set up are known (`has_key` and `signed_in` answer by
    /// provider id): a full name stays as it is; a name without its auth word takes the provider's key when it has
    /// one, else its sign-in; with neither, the error names the provider.
    pub fn route(name: &str, has_key: &dyn Fn(&str) -> bool, signed_in: &dyn Fn(&str) -> bool) -> Result<String, String> {
        let parsed = ModelName::parse(name)?;
        if parsed.auth.is_some() || parsed.provider == "local" {
            return Ok(parsed.to_string());
        }
        let key = has_key(&parsed.provider);
        let signin = signed_in(&parsed.provider) && SIGNINS.iter().any(|(id, _)| *id == parsed.provider);
        let auth = match (key, signin) {
            (true, true) if planted("bare-name-prefers-signin") => Auth::SignIn,
            (true, _) => Auth::Key,
            (false, true) => Auth::SignIn,
            (false, false) => {
                let provider = crate::accounts::provider(&parsed.provider).map_or(parsed.provider.as_str(), |p| p.name);
                let way = if SIGNINS.iter().any(|(id, _)| *id == parsed.provider) { "a key or a sign-in" } else { "a key" };
                return Err(format!("{name} needs {way} for {provider}: set one up in Accounts & models"));
            }
        };
        Ok(ModelName { auth: Some(auth), ..parsed }.to_string())
    }

    /// The prompt level of a provider (`anthropic`), empty when it has none.
    pub fn provider_prompt(&self, id: &str) -> Level {
        self.provider_prompts.iter().find(|(name, _)| name == id).map(|(_, level)| level.clone()).unwrap_or_default()
    }

    /// The names a model choice gives, rewritten where an entry was renamed (`renamed` holds old and new names).
    fn follow(&mut self, renamed: &[(String, String)]) {
        for choice in [&mut self.default, &mut self.ask_model, &mut self.panel_model] {
            if let Some(name) = choice
                && let Some((_, new)) = renamed.iter().find(|(old, _)| old == name)
            {
                *name = new.clone();
            }
        }
    }

    /// Rewrites the names Boltty wrote before full names existed (a model's id, or its id with the label that told two
    /// apart, `<model> (Anthropic)`) to the full name, with the model choices following. A name the user
    /// wrote by hand, and an entry whose provider has no full name (`openrouter`), keep theirs. Returns the old and new
    /// names; a second call finds nothing to do.
    pub fn full_names(&mut self) -> Vec<(String, String)> {
        let mut renamed = Vec::new();
        for at in 0..self.models.len() {
            let entry = &self.models[at];
            // The planted fault `rename-every-load` takes a full name for an old one, so each load renames again.
            let again = planted("rename-every-load") && entry.name.contains('/');
            if !again && (entry.name.contains('/') || !written_by_boltty(entry)) {
                continue;
            }
            let Some(full) = entry.full_name() else { continue };
            let taken =
                |name: &str| again || self.models.iter().enumerate().any(|(other, m)| other != at && m.name == name);
            let label = crate::accounts::label_of(entry);
            let name = if !taken(&full) {
                full
            } else {
                (1..)
                    .map(|n| if n == 1 { format!("{full} ({label})") } else { format!("{full} ({label} {n})") })
                    .find(|name| !taken(name))
                    .unwrap_or_default()
            };
            renamed.push((self.models[at].name.clone(), name.clone()));
            self.models[at].name = name;
        }
        self.follow(&renamed);
        renamed
    }

    /// The settings as one JSON object: what the window sends the session server (`ai_models_set`) and what the
    /// config probe prints.
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("ai_models".into(), Value::Array(self.models.iter().map(AiModel::to_json).collect()));
        out.insert("ai_default".into(), json!(self.default));
        out.insert("ai_ask_model".into(), json!(self.ask_model));
        out.insert("ai_panel_model".into(), json!(self.panel_model));
        out.insert("ai_send_shell_folder".into(), json!(self.send_shell_folder));
        out.insert(
            "ai_endpoints".into(),
            Value::Array(self.endpoints.iter().map(crate::accounts::Endpoint::to_json).collect()),
        );
        for ((key, ..), value) in NUMBERS.iter().zip(self.numbers) {
            out.insert((*key).into(), json!(value));
        }
        out.insert("ai_auto_compact".into(), json!(self.auto_compact));
        out.insert("ai_default_prompt".into(), json!(self.default_prompt));
        for (key, mode_key, level) in [
            ("ai_system_prompt", "ai_system_prompt_mode", &self.system_prompt),
            ("ai_ask_prompt", "ai_ask_prompt_mode", &self.ask_prompt),
            ("ai_panel_prompt", "ai_panel_prompt_mode", &self.panel_prompt),
        ] {
            out.insert(key.into(), json!(level.text));
            out.insert(mode_key.into(), json!(level.mode.name()));
        }
        out.insert("ai_provider_prompts".into(), provider_prompts_json(&self.provider_prompts));
        // A choice given as a full name without its auth word goes to the server as the entry it resolves to.
        for key in ["ai_default", "ai_ask_model", "ai_panel_model"] {
            if let Some(Value::String(name)) = out.get(key)
                && let Ok(model) = self.resolve(name)
            {
                let full = model.name.clone();
                out.insert(key.into(), json!(full));
            }
        }
        Value::Object(out)
    }
}

/// The provider prompts as the file holds them: `{provider: {prompt, mode}}`.
pub fn provider_prompts_json(prompts: &[(String, Level)]) -> Value {
    Value::Object(
        prompts
            .iter()
            .map(|(id, level)| (id.clone(), json!({"prompt": level.text, "mode": level.mode.name()})))
            .collect(),
    )
}

/// A prompt setting's value: text checked by [`prompt_stack::check_text`]; empty or null is no prompt.
fn prompt_value(key: &str, value: &Value) -> Result<Option<String>, String> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) => {
            prompt_stack::check_text(key, text)?;
            Ok(Some(text.clone()).filter(|text| !text.trim().is_empty()))
        }
        _ => Err(format!("{key} must be text")),
    }
}

/// A prompt's mode: `add` or `replace`.
fn mode_value(key: &str, value: &Value) -> Result<Mode, String> {
    if planted("prompt-mode-any") {
        return Ok(value.as_str().and_then(Mode::named).unwrap_or_default());
    }
    value.as_str().and_then(Mode::named).ok_or_else(|| format!("{key} must be add or replace"))
}

/// `ai_provider_prompts`: one object per provider, of `prompt` and `mode`.
fn provider_prompts(value: &Value) -> Result<Vec<(String, Level)>, String> {
    let object = value.as_object().ok_or("ai_provider_prompts must map each provider to its prompt and mode")?;
    let mut out = Vec::new();
    for (id, entry) in object {
        if !NAME_PROVIDERS.contains(&id.as_str()) {
            return Err(format!(
                "ai_provider_prompts: unknown provider {id}; the providers are anthropic, openai, xai, google and local"
            ));
        }
        let fields = entry.as_object().ok_or_else(|| format!("ai_provider_prompts: {id} must hold prompt and mode"))?;
        if let Some(field) = fields.keys().find(|field| !["prompt", "mode"].contains(&field.as_str())) {
            return Err(format!("ai_provider_prompts: unknown field {field} of {id}; a provider has prompt and mode"));
        }
        let text = match fields.get("prompt") {
            None => None,
            Some(text) => prompt_value(&format!("ai_provider_prompts: prompt of {id}"), text)?,
        };
        let mode = match fields.get("mode") {
            None => Mode::Add,
            Some(mode) => mode_value(&format!("ai_provider_prompts: mode of {id}"), mode)?,
        };
        out.push((id.clone(), Level { text, mode }));
    }
    Ok(out)
}

/// How a model is reached: with a key or through a sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auth {
    Key,
    SignIn,
}

impl Auth {
    pub fn word(self) -> &'static str {
        match self {
            Auth::Key => "key",
            Auth::SignIn => "signin",
        }
    }
}

/// A model's name, `[auth]/provider/model`: the auth word (`key` or `signin`, none for a local model or when left
/// out), the provider, and the model, which may hold slashes of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelName {
    pub auth: Option<Auth>,
    pub provider: String,
    pub model: String,
}

impl ModelName {
    /// Reads a name; the error names it and says how to write it.
    pub fn parse(name: &str) -> Result<Self, String> {
        let refuse = |why: &str| Err(format!("\"{name}\" is not a model name: {why}"));
        let (auth, rest) = match name.split_once('/') {
            Some(("key", rest)) => (Some(Auth::Key), rest),
            Some(("signin", rest)) => (Some(Auth::SignIn), rest),
            _ => (None, name),
        };
        if rest.is_empty() {
            return refuse("write [key/ or signin/]provider/model, for example local/qwen3-coder");
        }
        let Some((provider, model)) = rest.split_once('/') else {
            return if NAME_PROVIDERS.contains(&rest) {
                refuse("the model is missing after the provider")
            } else {
                refuse("write [key/ or signin/]provider/model, for example local/qwen3-coder")
            };
        };
        if !NAME_PROVIDERS.contains(&provider) {
            return refuse("the provider must be anthropic, openai, xai, google or local");
        }
        if model.is_empty() {
            return refuse("the model is missing after the provider");
        }
        match (auth, provider) {
            (Some(_), "local") if !planted("name-key-local-ok") => return refuse(&format!("a local model has no key or signin word; write local/{model}")),
            (Some(Auth::SignIn), "google") => return refuse(&format!("google has no sign-in; write key/google/{model}")),
            _ => {}
        }
        Ok(Self { auth, provider: provider.to_owned(), model: model.to_owned() })
    }
}

impl std::fmt::Display for ModelName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.auth {
            Some(auth) => write!(f, "{}/{}/{}", auth.word(), self.provider, self.model),
            None => write!(f, "{}/{}", self.provider, self.model),
        }
    }
}

/// Whether an entry's name is one Boltty gave it before full names: the model's id, or the id with the label that
/// told two of one id apart.
fn written_by_boltty(entry: &AiModel) -> bool {
    if entry.name == entry.model {
        return true;
    }
    let Some(label) = entry.name.strip_prefix(&format!("{} (", entry.model)).and_then(|rest| rest.strip_suffix(')'))
    else {
        return false;
    };
    let label = match label.rsplit_once(' ') {
        Some((label, n)) if n.parse::<u32>().is_ok() => label,
        _ => label,
    };
    crate::accounts::LABELS.contains(&label)
}

impl AiModel {
    /// An entry with every field empty, for building one field by field.
    pub fn blank() -> Self {
        Self {
            name: String::new(),
            kind: Kind::Cloud,
            server: None,
            provider: None,
            protocol: String::new(),
            url: String::new(),
            model: String::new(),
            auth: None,
            tools: None,
            context_window: None,
            prompt: None,
            prompt_mode: None,
        }
    }

    /// The entry with the fields it has, in Settings' order.
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("name".into(), json!(self.name));
        out.insert("kind".into(), json!(match self.kind {
            Kind::Local => "local",
            Kind::Cloud => "cloud",
        }));
        if let Some(server) = &self.server {
            out.insert("server".into(), json!(server));
        }
        if let Some(provider) = &self.provider {
            out.insert("provider".into(), json!(provider));
        }
        out.insert("protocol".into(), json!(self.protocol));
        out.insert("url".into(), json!(self.url));
        out.insert("model".into(), json!(self.model));
        if let Some(auth) = &self.auth {
            out.insert("auth".into(), json!(auth));
        }
        if let Some(tools) = self.tools {
            out.insert("tools".into(), json!(tools));
        }
        if let Some(window) = self.context_window {
            out.insert("context_window".into(), json!(window));
        }
        if let Some(prompt) = &self.prompt {
            out.insert("prompt".into(), json!(prompt));
        }
        if let Some(mode) = self.prompt_mode {
            out.insert("prompt_mode".into(), json!(mode.name()));
        }
        Value::Object(out)
    }

    /// The name its fields give: `local/<model>`, `key/<provider>/<model>`, or `signin/<provider>/<model>`. None
    /// for a cloud entry whose provider has no full name (`openrouter`, `other`).
    pub fn full_name(&self) -> Option<String> {
        let (auth, provider) = match self.kind {
            Kind::Local => (None, "local"),
            // A sign-in belongs to one provider, whatever the entry's provider field says.
            Kind::Cloud => match &self.auth {
                Some(auth) => (Some(Auth::SignIn), SIGNINS.iter().find(|(_, own)| own == auth)?.0),
                None => (Some(Auth::Key), crate::accounts::provider_of(self)?),
            },
        };
        Some(ModelName { auth, provider: provider.to_owned(), model: self.model.clone() }.to_string())
    }

    /// The name with its fields' check: a name in the full form must be the one the fields give (a suffix in
    /// brackets that tells two entries apart is allowed after it); a name without a slash is the user's own.
    fn name_agrees(&self) -> Result<(), String> {
        if !self.name.contains('/') || planted("name-fields-mismatch-ok") {
            return Ok(());
        }
        ModelName::parse(&self.name).map_err(|why| format!("ai_models entry {why}"))?;
        let full = self.full_name();
        let bare = match self.name.rfind(" (") {
            Some(at) if self.name.ends_with(')') && full.as_deref() != Some(self.name.as_str()) => &self.name[..at],
            _ => self.name.as_str(),
        };
        if full.as_deref() == Some(bare) {
            return Ok(());
        }
        let wants = full.unwrap_or_else(|| "no full name, so give it a name of its own without a slash".to_owned());
        Err(format!(
            "ai_models entry \"{}\": the name's auth word, provider or model does not match the entry's auth, \
             provider and model fields, which give {wants}",
            self.name
        ))
    }

}

/// The models list, each entry checked.
fn models(value: &Value) -> Result<Vec<AiModel>, String> {
    let list = value.as_array().ok_or("ai_models must be a list of models")?;
    if list.len() > MODELS_MAX {
        return Err(format!("ai_models holds at most {MODELS_MAX} models"));
    }
    let mut models: Vec<AiModel> = Vec::new();
    for item in list {
        let entry = item.as_object().ok_or("each ai_models entry must be an object of its fields")?;
        // A key is refused before anything else, so the message says where keys belong.
        if entry.keys().any(|key| KEY_FIELDS.contains(&key.to_ascii_lowercase().as_str()))
            && !planted("config-accepts-key")
        {
            return Err(KEY_IN_CONFIG.into());
        }
        let model = entry_of(entry)?;
        model.name_agrees()?;
        if models.iter().any(|other| other.name == model.name) {
            return Err(format!("ai_models names {} twice; each model needs a name of its own", model.name));
        }
        models.push(model);
    }
    Ok(models)
}

/// The protocol each sign-in's models speak.
fn signin_protocol(auth: &str) -> Option<&'static str> {
    match auth {
        "chatgpt" | "xai" => Some("responses"),
        "anthropic" => Some("anthropic"),
        _ => None,
    }
}

fn entry_of(entry: &Map<String, Value>) -> Result<AiModel, String> {
    if let Some(field) = entry.keys().find(|key| !FIELDS.contains(&key.as_str()) && !KEY_FIELDS.contains(&key.as_str())) {
        return Err(format!(
            "ai_models: unknown field {field}; an entry has name, kind, server or provider, protocol, url, model, \
             auth, tools, context_window, prompt and prompt_mode"
        ));
    }
    let text = |field: &str, most: usize| -> Result<Option<String>, String> {
        match entry.get(field) {
            None => Ok(None),
            Some(value) => value
                .as_str()
                .map(str::trim)
                .filter(|text| !text.is_empty() && text.len() <= most && !text.chars().any(char::is_control))
                .map(|text| Some(text.to_owned()))
                .ok_or_else(|| format!("ai_models: {field} must be a nonempty text of at most {most} bytes")),
        }
    };
    let needed = |field: &str, most: usize| -> Result<String, String> {
        text(field, most)?.ok_or_else(|| format!("ai_models: each entry needs {field}"))
    };
    if entry.get("name").and_then(Value::as_str).is_some_and(|name| name.trim().is_empty()) {
        return Err(format!("ai_models entry {}", ModelName::parse("").unwrap_err()));
    }
    let name = needed("name", NAME_MAX)?;
    let named = |why: String| format!("ai_models entry \"{name}\": {why}");
    let kind = match needed("kind", 16)?.as_str() {
        "local" => Kind::Local,
        "cloud" => Kind::Cloud,
        _ => return Err("ai_models: kind must be local or cloud".into()),
    };
    let protocol = needed("protocol", 16)?;
    if protocol != "openai" && protocol != "anthropic" && protocol != "responses" {
        return Err("ai_models: protocol must be openai, anthropic or responses".into());
    }
    // A sign-in's models speak that sign-in's protocol; a key's speak openai or anthropic. The Responses API is
    // reached only through a sign-in.
    let auth = text("auth", 16)?;
    match auth.as_deref() {
        None if protocol == "responses" => {
            return Err(named("the responses protocol is reached only through a sign-in (auth chatgpt or xai)".into()));
        }
        None => {}
        Some(auth) => match signin_protocol(auth) {
            None => return Err("ai_models: auth must be chatgpt, anthropic or xai".into()),
            Some(wants) if wants != protocol => return Err(named(format!("auth {auth} needs protocol {wants}"))),
            Some(_) => {
                let owner = SIGNINS.iter().find(|(_, own)| *own == auth).map_or("", |(id, _)| *id);
                if let Some(provider) = entry.get("provider").and_then(Value::as_str).map(str::trim)
                    && provider != owner
                    && !planted("name-fields-mismatch-ok")
                {
                    return Err(named(format!("auth {auth} is the sign-in of provider {owner}, not {provider}")));
                }
            }
        },
    }
    let url = needed("url", 2048)?;
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(format!("ai_models: url of {name} must start with http:// or https://"));
    }
    let tools = match entry.get("tools") {
        None => None,
        Some(Value::Bool(on)) => Some(*on),
        Some(Value::String(text)) if text.trim() == "true" => Some(true),
        Some(Value::String(text)) if text.trim() == "false" => Some(false),
        Some(_) => return Err(named("tools must be true or false".into())),
    };
    let context_window = match entry.get("context_window") {
        None => None,
        Some(value) => Some(window_value(value).ok_or_else(|| {
            named(format!(
                "context_window must be a whole number of tokens from {WINDOW_LEAST} to {WINDOW_MOST} (for example \
                 200000). Remove the key to use the detected value."
            ))
        })?),
    };
    let prompt = match entry.get("prompt") {
        None => None,
        Some(value) => prompt_value(&named("prompt".into()), value)?,
    };
    let prompt_mode = match entry.get("prompt_mode") {
        None => None,
        Some(value) => Some(mode_value(&named("prompt_mode".into()), value)?),
    };
    Ok(AiModel {
        name,
        kind,
        server: text("server", 64)?,
        provider: text("provider", 64)?,
        protocol,
        url,
        model: needed("model", 256)?,
        auth,
        tools,
        context_window,
        prompt,
        prompt_mode,
    })
}

/// A context window as the file gives it: a whole number of tokens in range, as a number or as digits (config.xml
/// holds text).
fn window_value(value: &Value) -> Option<u32> {
    let number = match value {
        Value::Number(number) => number.as_u64()?,
        Value::String(text) => {
            let text = text.trim();
            if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            text.parse::<u64>().ok()?
        }
        _ => return None,
    };
    let least = if planted("context-window-zero-ok") { 0 } else { WINDOW_LEAST };
    (least..=WINDOW_MOST).contains(&number).then_some(number as u32)
}

/// Rewrites, in the config.xml at `path`, the model names Boltty wrote before full names ([`AiConfig::full_names`]):
/// each such entry's `<name>` and each model choice that named it. Every other byte is kept. Returns the new text;
/// None, with nothing written, when there is nothing to rewrite, the file does not load, it is not a plain file the
/// user may write, it is the old JSON form, or it changes meanwhile.
pub(crate) fn full_names_in_file(path: &std::path::Path) -> Option<String> {
    let json = crate::config::is_json_path(path);
    let old = crate::settings::read_optional(path).ok()??;
    let text = std::str::from_utf8(&old).ok()?;
    let new = full_names_in_text(text, json)?;
    let loads = if json {
        crate::config::Config::window_from_json_soft(&new).is_ok()
    } else {
        crate::config_xml::load_soft(&new).is_ok()
    };
    if !loads || std::fs::OpenOptions::new().write(true).open(path).is_err() {
        return None;
    }
    crate::settings::atomic_write(path, new.as_bytes(), Some(&old)).ok()?;
    Some(new)
}

/// A settings text with the old model names rewritten: config.xml with every other byte kept, or the old JSON form
/// (`json`) written out again in its own key order. None when it holds none or does not parse.
pub fn full_names_in_text(text: &str, json: bool) -> Option<String> {
    if json {
        return full_names_in_json(text);
    }
    let entries = crate::config_xml::parse(text).ok()?;
    let list = entries.iter().find(|entry| entry.key == "ai_models")?;
    let mut ai = AiConfig { models: models(&list.value).ok()?, ..AiConfig::default() };
    let renamed = ai.full_names();
    if renamed.is_empty() {
        return None;
    }
    let document = roxmltree::Document::parse(text).ok()?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let mut rewrite = |node: roxmltree::Node| {
        let Some(child) = node.first_child().filter(|child| child.is_text() && node.children().count() == 1) else {
            return;
        };
        let current = child.text().unwrap_or_default();
        if let Some((_, new)) = renamed.iter().find(|(old, _)| old == current.trim()) {
            edits.push((child.range(), xml_text(new)));
        }
    };
    for setting in document.root_element().children().filter(roxmltree::Node::is_element) {
        match setting.tag_name().name() {
            "ai_models" => {
                for entry in setting.children().filter(roxmltree::Node::is_element) {
                    for field in entry.children().filter(|field| field.is_element() && field.has_tag_name("name")) {
                        rewrite(field);
                    }
                }
            }
            "ai_default" | "ai_ask_model" | "ai_panel_model" => rewrite(setting),
            _ => {}
        }
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(text.len());
    let mut kept_from = 0;
    for (range, new) in edits {
        out.push_str(&text[kept_from..range.start]);
        out.push_str(&new);
        kept_from = range.end;
    }
    out.push_str(&text[kept_from..]);
    Some(out)
}

/// The JSON form's text with the old model names rewritten.
fn full_names_in_json(text: &str) -> Option<String> {
    let mut doc: Value = serde_json::from_str(text).ok()?;
    let object = doc.as_object_mut()?;
    let mut ai = AiConfig { models: models(object.get("ai_models")?).ok()?, ..AiConfig::default() };
    let renamed = ai.full_names();
    if renamed.is_empty() {
        return None;
    }
    let new_name = |old: &str| renamed.iter().find(|(was, _)| was == old).map(|(_, new)| new.clone());
    for entry in object.get_mut("ai_models")?.as_array_mut()? {
        if let Some(name) = entry.get("name").and_then(Value::as_str).and_then(new_name) {
            entry["name"] = Value::String(name);
        }
    }
    for key in ["ai_default", "ai_ask_model", "ai_panel_model"] {
        if let Some(name) = object.get(key).and_then(Value::as_str).and_then(new_name) {
            object.insert(key.into(), Value::String(name));
        }
    }
    Some(format!("{}\n", serde_json::to_string_pretty(&doc).ok()?))
}

/// Text escaped for an element of config.xml.
fn xml_text(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_without_the_settings_gets_the_defaults() {
        let config = AiConfig::default();
        assert_eq!(config.numbers, [50, 400, 5, 60, 30, 300, 64, 4096, 4, 80, 8000, 5, 50, 4, 30, 64]);
        assert!(config.auto_compact);
        assert!(config.send_shell_folder);
    }

    #[test]
    fn a_number_outside_its_range_is_refused_with_the_range() {
        let mut config = AiConfig::default();
        assert_eq!(
            config.apply("ai_context_lines", &json!(2001)),
            Err("ai_context_lines must be a whole number from 0 to 2000".into())
        );
        assert_eq!(config.apply("ai_context_lines", &json!(0)), Ok(()));
    }

    fn entry(name: &str, kind: &str, provider: &str, protocol: &str, model: &str, auth: Option<&str>) -> Value {
        let mut out = json!({"name": name, "kind": kind, "protocol": protocol, "url": "https://api.example/v1", "model": model});
        let field = if kind == "local" { "server" } else { "provider" };
        out[field] = json!(provider);
        if let Some(auth) = auth {
            out["auth"] = json!(auth);
        }
        out
    }

    #[test]
    fn names_parse_to_their_parts_or_are_refused_by_name() {
        let parsed = |name: &str| ModelName::parse(name).map(|n| (n.auth, n.provider, n.model));
        assert_eq!(parsed("key/anthropic/x"), Ok((Some(Auth::Key), "anthropic".into(), "x".into())));
        assert_eq!(parsed("anthropic/x"), Ok((None, "anthropic".into(), "x".into())));
        assert_eq!(parsed("signin/xai/grok-4"), Ok((Some(Auth::SignIn), "xai".into(), "grok-4".into())));
        assert_eq!(parsed("local/qwen/qwen3-coder"), Ok((None, "local".into(), "qwen/qwen3-coder".into())));
        for bad in ["key/local/x", "signin/google/x", "foo/x", "key/anthropic", ""] {
            let error = ModelName::parse(bad).unwrap_err();
            assert!(error.starts_with(&format!("\"{bad}\" is not a model name: ")), "{error}");
        }
    }

    #[test]
    fn a_bare_name_takes_the_key_then_the_sign_in() {
        let mut ai = AiConfig::default();
        let both = json!([
            entry("signin/anthropic/x", "cloud", "anthropic", "anthropic", "x", Some("anthropic")),
            entry("key/anthropic/x", "cloud", "anthropic", "anthropic", "x", None),
        ]);
        ai.apply("ai_models", &both).unwrap();
        assert_eq!(ai.resolve("anthropic/x").map(|m| m.name.as_str()), Ok("key/anthropic/x"));
        ai.models.retain(|m| m.auth.is_some());
        assert_eq!(ai.resolve("anthropic/x").map(|m| m.name.as_str()), Ok("signin/anthropic/x"));
        ai.models.clear();
        let error = ai.resolve("anthropic/x").unwrap_err();
        assert!(error.contains("Anthropic"), "{error}");
    }

    #[test]
    fn a_name_must_agree_with_its_fields() {
        let mut ai = AiConfig::default();
        let wrong = json!([entry("signin/anthropic/x", "cloud", "anthropic", "anthropic", "x", None)]);
        let error = ai.apply("ai_models", &wrong).unwrap_err();
        assert!(error.starts_with("ai_models entry \"signin/anthropic/x\": the name's auth word"), "{error}");
        assert!(error.ends_with("which give key/anthropic/x"), "{error}");
        assert_eq!(ai.apply("ai_models", &json!([entry("fast", "cloud", "anthropic", "anthropic", "x", None)])), Ok(()));
        let other = json!([entry("signin/xai/x", "cloud", "xai", "anthropic", "x", Some("anthropic"))]);
        let error = ai.apply("ai_models", &other).unwrap_err();
        assert!(error.starts_with("ai_models entry \"signin/xai/x\": auth anthropic"), "{error}");
    }

    #[test]
    fn old_names_are_rewritten_once_with_the_choices() {
        let mut ai = AiConfig::default();
        let old = json!([
            entry("big-x", "cloud", "anthropic", "anthropic", "big-x", None),
            entry("m (xAI)", "cloud", "xai", "openai", "m", None),
            entry("cloud-large", "cloud", "openrouter", "openai", "openai/gpt-oss-120b", None),
        ]);
        ai.apply("ai_models", &old).unwrap();
        ai.apply("ai_default", &json!("big-x")).unwrap();
        ai.apply("ai_panel_model", &json!("m (xAI)")).unwrap();
        let renamed = ai.full_names();
        assert_eq!(renamed.len(), 2);
        let names: Vec<&str> = ai.models.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["key/anthropic/big-x", "key/xai/m", "cloud-large"]);
        assert_eq!(ai.default.as_deref(), Some("key/anthropic/big-x"));
        assert_eq!(ai.panel_model.as_deref(), Some("key/xai/m"));
        assert!(ai.full_names().is_empty());
    }

    #[test]
    fn the_file_keeps_every_other_byte_when_names_are_rewritten() {
        let text = "<?xml version=\"1.0\"?>\n<!-- mine -->\n<boltty version=\"1\">\n  <ai_models>\n    <ai_model><name>m</name><kind>local</kind><server>ollama</server><protocol>openai</protocol><url>http://localhost:11434/v1</url><model>m</model></ai_model>\n  </ai_models>\n  <ai_default>m</ai_default>\n</boltty>\n";
        let new = full_names_in_text(text, false).unwrap();
        assert_eq!(new, text.replace("<name>m</name>", "<name>local/m</name>").replace("<ai_default>m<", "<ai_default>local/m<"));
        assert_eq!(full_names_in_text(&new, false), None);
        let json = r#"{"ai_models":[{"name":"m (xAI)","kind":"cloud","provider":"xai","protocol":"openai","url":"https://x.example/v1","model":"m"},{"name":"mine","kind":"local","protocol":"openai","url":"http://localhost:1/v1","model":"q"}],"ai_default":"m (xAI)","ai_panel_model":"mine"}"#;
        let new: Value = serde_json::from_str(&full_names_in_text(json, true).unwrap()).unwrap();
        assert_eq!(new["ai_models"][0]["name"], "key/xai/m");
        assert_eq!(new["ai_models"][1]["name"], "mine");
        assert_eq!(new["ai_default"], "key/xai/m");
        assert_eq!(new["ai_panel_model"], "mine");
    }

    #[test]
    fn entry_fields_are_checked_with_the_entry_named() {
        let mut ai = AiConfig::default();
        let with = |field: &str, value: Value| {
            let mut one = entry("key/anthropic/x", "cloud", "anthropic", "anthropic", "x", None);
            one[field] = value;
            json!([one])
        };
        let window_error = "ai_models entry \"key/anthropic/x\": context_window must be a whole number of tokens from 4096 to 10000000 (for example 200000). Remove the key to use the detected value.";
        for bad in [json!(0), json!(-5), json!("abc"), json!(4095), json!(10_000_001), json!(1.5), json!("1.5")] {
            assert_eq!(ai.apply("ai_models", &with("context_window", bad.clone())), Err(window_error.into()), "{bad}");
        }
        for good in [json!(4096), json!(10_000_000), json!("200000")] {
            assert_eq!(ai.apply("ai_models", &with("context_window", good.clone())), Ok(()), "{good}");
        }
        assert_eq!(
            ai.apply("ai_models", &with("prompt_mode", json!("both"))),
            Err("ai_models entry \"key/anthropic/x\": prompt_mode must be add or replace".into())
        );
        assert_eq!(ai.apply("ai_models", &with("tools", json!("false"))), Ok(()));
        assert_eq!(ai.models[0].tools, Some(false));
    }

    #[test]
    fn the_prompt_settings_round_trip_through_config_xml() {
        let doc = json!({
            "ai_system_prompt": "one\ntwo & <three>",
            "ai_system_prompt_mode": "replace",
            "ai_provider_prompts": {"anthropic": {"prompt": "V", "mode": "add"}},
            "ai_auto_compact": false,
            "ai_compact_at": 90,
        });
        let text = crate::config_xml::write(&doc);
        let (config, _) = crate::config_xml::load(&text).unwrap();
        assert_eq!(config.ai.system_prompt, Level::new(Some("one\ntwo & <three>"), Mode::Replace));
        assert_eq!(config.ai.provider_prompt("anthropic"), Level::new(Some("V"), Mode::Add));
        assert!(!config.ai.auto_compact);
        assert_eq!(config.ai.number("ai_compact_at"), Some(90));
        let mut ai = AiConfig::default();
        assert_eq!(ai.apply("ai_system_prompt_mode", &json!("both")), Err("ai_system_prompt_mode must be add or replace".into()));
        assert!(ai.apply("ai_provider_prompts", &json!({"foo": {"prompt": "x"}})).unwrap_err().contains("unknown provider foo"));
        assert_eq!(ai.apply("ai_default_prompt", &json!(prompt_stack::DEFAULT_PROMPT)), Ok(()));
        assert_eq!(ai.default_prompt, None);
    }

    #[test]
    fn the_retired_history_limits_are_ignored_and_not_named() {
        let json = r#"{"ai_history_turns": 30, "ai_history_kib": 128, "ai_context_lines": 40}"#;
        let config = crate::config::Config::window_from_json(json).expect("the file applies");
        assert_eq!(config.ai.number("ai_history_turns"), None);
        assert_eq!(config.ai.number("ai_context_lines"), Some(40));
        assert!(crate::unknown_keys::in_file(std::path::Path::new("config.json"), json).is_empty());
        assert!(crate::config::default_of("ai_history_kib").is_none());
    }
}
