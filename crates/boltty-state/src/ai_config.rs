//! AI help's settings: the user's models, which one answers each feature, what is sent with a question and how long
//! an answer may take (docs/config.md, "AI help"). A model's key is never a setting: it lives in the system keyring,
//! and an entry that holds one is refused.

use serde_json::{Map, Value, json};

/// The error for a model entry that holds a key.
pub const KEY_IN_CONFIG: &str =
    "ai_models entries never hold a key; enter it in Accounts & models, which keeps it in the system keyring";
/// The most models the list may hold.
const MODELS_MAX: usize = 32;
/// An entry's fields, in the order Settings writes them.
const FIELDS: [&str; 8] = ["name", "kind", "server", "provider", "protocol", "url", "model", "auth"];
/// Field names that would hold a key.
const KEY_FIELDS: [&str; 3] = ["key", "api_key", "token"];

/// The whole-number settings: key, default, least and most.
pub const NUMBERS: [(&str, u32, u32, u32); 10] = [
    ("ai_context_lines", 50, 0, 2000),
    ("ai_block_lines", 400, 10, 5000),
    ("ai_history_turns", 20, 0, 200),
    ("ai_history_kib", 64, 4, 1024),
    ("ai_connect_timeout_s", 5, 1, 60),
    ("ai_first_word_timeout_s", 60, 5, 600),
    ("ai_idle_timeout_s", 30, 5, 600),
    ("ai_answer_timeout_s", 300, 30, 3600),
    ("ai_answer_kib", 64, 4, 1024),
    ("ai_max_tokens", 4096, 256, 65536),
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
    /// `chatgpt` for a model reached through the ChatGPT sign-in, which has no key of any kind; None otherwise.
    pub auth: Option<String>,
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
    pub numbers: [u32; 10],
    /// The local endpoints Accounts & models keeps, with or without models switched on.
    pub endpoints: Vec<crate::accounts::Endpoint>,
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
            _ => {
                let at = NUMBERS
                    .iter()
                    .position(|(name, ..)| *name == key)
                    .ok_or_else(|| crate::config::unknown_field(key))?;
                let (_, _, least, most) = NUMBERS[at];
                self.numbers[at] = value
                    .as_u64()
                    .filter(|n| (u64::from(least)..=u64::from(most)).contains(n))
                    .ok_or_else(|| format!("{key} must be a whole number from {least} to {most}"))?
                    as u32;
            }
        }
        Ok(())
    }

    /// The checks across settings, once all are read: each model choice names a model of the list.
    pub fn check(&self) -> Result<(), String> {
        if planted("config-unknown-model-ok") {
            return Ok(());
        }
        for (key, name) in [("ai_default", &self.default), ("ai_ask_model", &self.ask_model), ("ai_panel_model", &self.panel_model)] {
            if let Some(name) = name
                && !self.models.iter().any(|model| &model.name == name)
            {
                return Err(format!("{key} names {name}, which is not in ai_models"));
            }
        }
        Ok(())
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
        Value::Object(out)
    }
}

impl AiModel {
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
        Value::Object(out)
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
        if models.iter().any(|other| other.name == model.name) {
            return Err(format!("ai_models names {} twice; each model needs a name of its own", model.name));
        }
        models.push(model);
    }
    Ok(models)
}

fn entry_of(entry: &Map<String, Value>) -> Result<AiModel, String> {
    if let Some(field) = entry.keys().find(|key| !FIELDS.contains(&key.as_str()) && !KEY_FIELDS.contains(&key.as_str())) {
        return Err(format!(
            "ai_models: unknown field {field}; an entry has name, kind, server or provider, protocol, url and model"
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
    let name = needed("name", 64)?;
    let kind = match needed("kind", 16)?.as_str() {
        "local" => Kind::Local,
        "cloud" => Kind::Cloud,
        _ => return Err("ai_models: kind must be local or cloud".into()),
    };
    let protocol = needed("protocol", 16)?;
    if protocol != "openai" && protocol != "anthropic" && protocol != "responses" {
        return Err("ai_models: protocol must be openai, anthropic or responses".into());
    }
    // A ChatGPT plan's model speaks only the Responses API, through the sign-in; nothing else does.
    let auth = text("auth", 16)?;
    match (auth.as_deref(), protocol.as_str()) {
        (None, "openai" | "anthropic") | (Some("chatgpt"), "responses") => {}
        (Some("chatgpt"), _) | (None, _) => {
            return Err(format!("ai_models: {name} uses the responses protocol exactly when its auth is chatgpt"));
        }
        (Some(_), _) => return Err("ai_models: auth must be chatgpt".into()),
    }
    let url = needed("url", 2048)?;
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(format!("ai_models: url of {name} must start with http:// or https://"));
    }
    Ok(AiModel {
        name,
        kind,
        server: text("server", 64)?,
        provider: text("provider", 64)?,
        protocol,
        url,
        model: needed("model", 256)?,
        auth,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_without_the_settings_gets_the_defaults() {
        let config = AiConfig::default();
        assert_eq!(config.numbers, [50, 400, 20, 64, 5, 60, 30, 300, 64, 4096]);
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
}
