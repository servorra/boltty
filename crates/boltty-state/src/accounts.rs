//! Accounts & models (docs/ai-features.md): the cloud providers Settings has a card for, the local endpoints, where
//! their keys and tokens live in the system keyring, and how switching a provider's model on or off, or removing its
//! key, changes the AI settings. Nothing here reads the keyring or the network; the window and the session server do,
//! with the names and texts this module gives them.
//!
//! A provider's key is one keyring item per provider and address: url `boltty-ai:<provider>@<address>`, user name
//! the provider. A local endpoint's token is the same with the address's host and port in place of the provider. A
//! model made before the page existed keeps its own item, `boltty-ai:<model name>@<address>`, which is read and never
//! rewritten.
//!
//! A provider with a sign-in (Anthropic, OpenAI through a ChatGPT plan, xAI) and a key lists each model twice, as a
//! `key/` row and a `signin/` row, each switched on by itself; both count toward the lists' cap.

use serde_json::{Value, json};

use crate::ai_config::{AiConfig, AiModel, Kind};

/// A cloud provider the page has a card for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Provider {
    /// `anthropic`, `openai`, `xai` or `google`.
    pub id: &'static str,
    pub name: &'static str,
    /// The card's second line.
    pub sub: &'static str,
    /// The address its models are reached at.
    pub url: &'static str,
    /// `anthropic` or `openai` (the chat completions protocol).
    pub protocol: &'static str,
    /// Where the user makes a key, as the refusal names it.
    pub key_page: &'static str,
}

/// The cloud providers, in the page's order.
pub const PROVIDERS: [Provider; 4] = [
    Provider {
        id: "anthropic",
        name: "Anthropic",
        sub: "Claude models",
        url: "https://api.anthropic.com",
        protocol: "anthropic",
        key_page: "the Claude Console",
    },
    Provider {
        id: "openai",
        name: "OpenAI",
        sub: "GPT models",
        url: "https://api.openai.com/v1",
        protocol: "openai",
        key_page: "OpenAI's API dashboard",
    },
    Provider {
        id: "xai",
        name: "xAI",
        sub: "Grok models",
        url: "https://api.x.ai/v1",
        protocol: "openai",
        key_page: "the xAI console",
    },
    Provider {
        id: "google",
        name: "Google",
        sub: "Gemini models",
        url: "https://generativelanguage.googleapis.com/v1beta/openai/",
        protocol: "openai",
        key_page: "Google AI Studio",
    },
];

/// The local endpoints' card.
pub const LOCAL_NAME: &str = "Local endpoints";
pub const LOCAL_SUB: &str = "LM Studio, Ollama, others";

/// The kinds of local server an endpoint may be, in the form's order, with what their config entry calls them.
pub const ENDPOINT_KINDS: [(&str, &str); 3] = [("LM Studio", "lmstudio"), ("Ollama", "ollama"), ("Other", "other")];

/// The most models Boltty's lists hold, and what the page says when one more is switched on.
pub const MODELS_MAX: usize = 32;
pub const MODEL_CAP: &str = "Boltty's lists hold at most 32 models. Switch one off first.";
/// The most local endpoints the page keeps.
pub const ENDPOINTS_MAX: usize = 16;

/// The texts the page and the session server show (designs/gates-accounts.md section 8).
pub const NO_KEY_HERE: &str = "No key is stored for this endpoint: enter it again in Accounts & models";
pub const PASTE_FIRST: &str = "Paste the key first.";
pub const KEY_SPACES: &str = "A key has no spaces or line breaks.";
pub const ADDRESS_EMPTY: &str = "Type the address.";
pub const ADDRESS_BAD: &str = "The address must start with http:// or https:// and have no spaces.";
pub const ADDRESS_CREDENTIALS: &str = "Leave the user name and password out of the address; use the token field.";
pub const ADDRESS_TOKEN: &str =
    "A token is sent only over https, or to an address on this computer. Use https:// or remove the token.";

/// The provider with this id.
pub fn provider(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|provider| provider.id == id)
}

/// The keyring item's url for a provider's key (or a local endpoint's token, with `owner` its host and port).
pub fn key_item(owner: &str, address: &str) -> String {
    format!("boltty-ai:{owner}@{address}")
}

/// The refusal of a key, by provider: 401 or 403 with where to make a new one.
pub fn rejected_text(provider: &Provider, status: u16) -> String {
    format!("{} did not accept this key ({status}). Check it, or make a new one in {}.", provider.name, provider.key_page)
}

/// Nothing listening at a host.
pub fn refused_text(host: &str) -> String {
    format!("Could not reach {host}: nothing is listening there. Check the address, then press Test.")
}

/// No answer from a host within the connect limit.
pub fn no_answer_text(host: &str, seconds: u32) -> String {
    format!("Could not reach {host}: no answer in {seconds} seconds. Check the connection, then press Test.")
}

/// A local endpoint that asked for a token.
pub fn token_asked_text(kind: &str) -> String {
    format!("{kind} asked for a token (401). Add the token you set in {kind}.")
}

/// A local endpoint that did not answer, with the hint for its kind (the words of the model test).
pub fn endpoint_down_text(kind: &str, url: &str) -> String {
    let hint = match kind {
        "LM Studio" => "Start the server in LM Studio (Developer, then Start Server), or choose another model.",
        "Ollama" => "Start Ollama (ollama serve), or choose another model.",
        _ => "Start the model's server, or choose another model.",
    };
    format!("{kind} did not answer. Nothing is listening at {url}. {hint}")
}

/// A key as typed or pasted: spaces and line breaks around it go; any inside it, or nothing at all, is refused.
pub fn key_text(typed: &str) -> Result<String, &'static str> {
    let key = typed.trim();
    if key.is_empty() {
        return Err(PASTE_FIRST);
    }
    if key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(KEY_SPACES);
    }
    Ok(key.to_owned())
}

/// An address split into its scheme's security, its host (brackets kept for IPv6) and its port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub tls: bool,
    pub host: String,
    pub port: Option<u16>,
}

/// Reads an address the way the endpoint form checks it: http or https, no spaces, no user name or password.
pub fn address(text: &str) -> Result<Address, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Err(ADDRESS_EMPTY);
    }
    if text.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(ADDRESS_BAD);
    }
    let lower = text.to_ascii_lowercase();
    let (tls, rest) = if lower.starts_with("https://") {
        (true, &text["https://".len()..])
    } else if lower.starts_with("http://") {
        (false, &text["http://".len()..])
    } else {
        return Err(ADDRESS_BAD);
    };
    // The authority ends at the path, the query or the fragment, whichever comes first.
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.contains('@') {
        return Err(ADDRESS_CREDENTIALS);
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let close = inner.find(']').ok_or(ADDRESS_BAD)?;
        let after = &inner[close + 1..];
        let port = match after.strip_prefix(':') {
            Some(port) => Some(port.parse::<u16>().map_err(|_| ADDRESS_BAD)?),
            None if after.is_empty() => None,
            None => return Err(ADDRESS_BAD),
        };
        (format!("[{}]", &inner[..close]), port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), Some(port.parse::<u16>().map_err(|_| ADDRESS_BAD)?)),
            None => (authority.to_owned(), None),
        }
    };
    if host.is_empty() {
        return Err(ADDRESS_BAD);
    }
    Ok(Address { tls, host: host.to_ascii_lowercase(), port })
}

/// Whether a host is this computer: `localhost`, an address of 127.0.0.0/8, or ::1. Judged on the whole host, so
/// `localhost.example` and `127.0.0.1.example` are not.
pub fn on_this_computer(host: &str) -> bool {
    if crate::faults::planted("endpoint-host-by-prefix") {
        return host.starts_with("localhost") || host.starts_with("127.");
    }
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost") || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The endpoint form's check: the address as typed (trimmed), or why it is refused. A token travels only over https
/// or to this computer.
pub fn check_endpoint(text: &str, token: bool) -> Result<String, &'static str> {
    let parsed = match address(text) {
        Err(ADDRESS_CREDENTIALS) if crate::faults::planted("endpoint-credentials-accepted") => {
            return Ok(text.trim().to_owned());
        }
        other => other?,
    };
    if token && !parsed.tls && !on_this_computer(&parsed.host) && !crate::faults::planted("endpoint-token-over-http") {
        return Err(ADDRESS_TOKEN);
    }
    Ok(text.trim().to_owned())
}

/// The owner a local endpoint's token is stored under: its host and port (`localhost:1234`).
pub fn endpoint_owner(url: &str) -> String {
    match address(url) {
        Ok(parsed) => {
            let port = parsed.port.unwrap_or(if parsed.tls { 443 } else { 80 });
            format!("{}:{port}", parsed.host)
        }
        Err(_) => url.to_owned(),
    }
}

/// A local endpoint the page keeps (`ai_endpoints`): its kind as the form names it and its address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub kind: String,
    pub url: String,
}

impl Endpoint {
    pub fn to_json(&self) -> Value {
        json!({"kind": self.kind, "url": self.url})
    }

    /// The config entry's `server` for this kind.
    pub fn server(&self) -> &'static str {
        ENDPOINT_KINDS.iter().find(|(name, _)| *name == self.kind).map_or("other", |(_, server)| server)
    }
}

/// The endpoints list as the file holds it.
pub fn endpoints(value: &Value) -> Result<Vec<Endpoint>, String> {
    let list = value.as_array().ok_or("ai_endpoints must be a list of endpoints")?;
    if list.len() > ENDPOINTS_MAX {
        return Err(format!("ai_endpoints holds at most {ENDPOINTS_MAX} endpoints"));
    }
    let mut out: Vec<Endpoint> = Vec::new();
    for item in list {
        let entry = item.as_object().ok_or("each ai_endpoints entry must be an object of kind and url")?;
        if let Some(field) = entry.keys().find(|key| !["kind", "url"].contains(&key.as_str())) {
            return Err(format!("ai_endpoints: unknown field {field}; an endpoint has kind and url"));
        }
        let kind = entry.get("kind").and_then(Value::as_str).map(str::trim).unwrap_or_default();
        if !ENDPOINT_KINDS.iter().any(|(name, _)| *name == kind) {
            return Err("ai_endpoints: kind must be LM Studio, Ollama or Other".into());
        }
        let url = entry.get("url").and_then(Value::as_str).map(str::trim).unwrap_or_default();
        address(url).map_err(|_| format!("ai_endpoints: {url} is not an http or https address"))?;
        if out.iter().any(|endpoint| endpoint.url == url) {
            return Err(format!("ai_endpoints names {url} twice"));
        }
        out.push(Endpoint { kind: kind.to_owned(), url: url.to_owned() });
    }
    Ok(out)
}

/// What a change on the page writes: settings keys with their new values (None takes the key out of the file).
pub type Writes = Vec<(&'static str, Option<Value>)>;

fn models_write(models: &[AiModel]) -> (&'static str, Option<Value>) {
    ("ai_models", Some(Value::Array(models.iter().map(AiModel::to_json).collect())))
}

/// A model's name in the lists: its full name, or `<full name> (<where>)` when another model already has that name
/// (two local endpoints that serve one model).
pub fn model_name(ai: &AiConfig, full: &str, label: &str) -> String {
    if !ai.models.iter().any(|model| model.name == full) {
        return full.to_owned();
    }
    let named = format!("{full} ({label})");
    if !ai.models.iter().any(|model| model.name == named) {
        return named;
    }
    (2..).map(|n| format!("{full} ({label} {n})")).find(|name| !ai.models.iter().any(|m| &m.name == name)).unwrap_or_default()
}

/// The labels Boltty told two models of one id apart by, before full names: the providers', the endpoint kinds' and
/// the ChatGPT plan's.
pub const LABELS: [&str; 8] = ["Anthropic", "OpenAI", "xAI", "Google", "LM Studio", "Ollama", "Other", "ChatGPT plan"];

/// The provider a model's name gives: `local` for a local model, else its cloud provider when it is one of the
/// page's (a ChatGPT plan's models are OpenAI's); None for another (`openrouter`).
pub fn provider_of(entry: &AiModel) -> Option<&'static str> {
    match entry.kind {
        Kind::Local => Some("local"),
        Kind::Cloud if entry.auth.as_deref() == Some("chatgpt") => Some("openai"),
        Kind::Cloud => entry.provider.as_deref().and_then(provider).map(|provider| provider.id),
    }
}

/// The label that tells an entry apart from another of the same full name.
pub fn label_of(entry: &AiModel) -> &'static str {
    match (entry.kind, entry.auth.as_deref()) {
        (Kind::Local, _) => {
            ENDPOINT_KINDS.iter().find(|(_, server)| Some(*server) == entry.server.as_deref()).map_or("Other", |(name, _)| name)
        }
        (Kind::Cloud, Some("chatgpt")) => "ChatGPT plan",
        (Kind::Cloud, _) => entry.provider.as_deref().and_then(provider).map_or("Other", |provider| provider.name),
    }
}

/// The sign-in a provider offers: the `auth` its models carry, the protocol they speak and the address they are kept
/// under. None for a provider without one (Google).
pub fn signin_of(id: &str) -> Option<(&'static str, &'static str, &'static str)> {
    match id {
        "anthropic" => Some(("anthropic", "anthropic", PROVIDERS[0].url)),
        "openai" => Some(("chatgpt", "responses", CHATGPT_URL)),
        "xai" => Some(("xai", "responses", "https://api.x.ai/v1")),
        _ => None,
    }
}

/// Whether a model entry is this provider's (or this endpoint's) model `id`.
fn is_model(entry: &AiModel, owner: &Owner<'_>, id: &str) -> bool {
    entry.model == id && owner.owns(entry)
}

/// Whose models a change is about: a cloud provider at its address, or a local endpoint.
#[derive(Clone, Copy, Debug)]
pub enum Owner<'a> {
    Cloud { provider: &'a Provider, url: &'a str },
    Local(&'a Endpoint),
    /// The ChatGPT plan's models, reached through the sign-in.
    ChatGpt,
    /// A provider's models reached through its sign-in, by provider id (`anthropic`, `xai`; `openai` is the same as
    /// [`Owner::ChatGpt`]).
    SignIn(&'static str),
}

/// The address a ChatGPT plan's models are kept under (the API the sign-in's tokens are for; the session server
/// sends to the one its sign-in names).
pub const CHATGPT_URL: &str = "https://api.openai.com/v1";

impl Owner<'_> {
    /// Whether a model entry belongs here: a provider's entry at its address (any protocol, so ChatGPT-plan entries
    /// count too), or an endpoint's.
    pub fn owns(&self, entry: &AiModel) -> bool {
        match self {
            Owner::Cloud { provider, url } => {
                entry.kind == Kind::Cloud
                    && entry.provider.as_deref() == Some(provider.id)
                    && entry.url == *url
                    && entry.auth.is_none()
            }
            Owner::Local(endpoint) => entry.kind == Kind::Local && entry.url == endpoint.url,
            Owner::ChatGpt => entry.auth.as_deref() == Some("chatgpt"),
            Owner::SignIn(id) => signin_of(id).is_some_and(|(auth, ..)| entry.auth.as_deref() == Some(auth)),
        }
    }

    /// The entry for model `id` here.
    fn entry(&self, name: String, id: &str) -> AiModel {
        match self {
            Owner::Cloud { provider, url } => AiModel {
                name,
                kind: Kind::Cloud,
                server: None,
                provider: Some(provider.id.to_owned()),
                protocol: provider.protocol.to_owned(),
                url: (*url).to_owned(),
                model: id.to_owned(),
                auth: None,
                ..AiModel::blank()
            },
            Owner::Local(endpoint) => AiModel {
                name,
                kind: Kind::Local,
                server: Some(endpoint.server().to_owned()),
                provider: None,
                protocol: "openai".to_owned(),
                url: endpoint.url.clone(),
                model: id.to_owned(),
                auth: None,
                ..AiModel::blank()
            },
            Owner::ChatGpt => Owner::SignIn("openai").entry(name, id),
            Owner::SignIn(provider) => {
                let (auth, protocol, url) = signin_of(provider).unwrap_or(("chatgpt", "responses", CHATGPT_URL));
                AiModel {
                    name,
                    kind: Kind::Cloud,
                    server: None,
                    provider: Some((*provider).to_owned()),
                    protocol: protocol.to_owned(),
                    url: url.to_owned(),
                    model: id.to_owned(),
                    auth: Some(auth.to_owned()),
                    ..AiModel::blank()
                }
            }
        }
    }

    /// The label a second model of the same id is told apart by.
    fn label(&self) -> &str {
        match self {
            Owner::Cloud { provider, .. } => provider.name,
            Owner::Local(endpoint) => endpoint.kind.as_str(),
            Owner::ChatGpt => "ChatGPT plan",
            Owner::SignIn(id) => provider(id).map_or("Other", |provider| provider.name),
        }
    }
}

/// The entry of model `id` here, if it is on.
pub fn entry_of<'a>(ai: &'a AiConfig, owner: &Owner<'_>, id: &str) -> Option<&'a AiModel> {
    ai.models.iter().find(|entry| is_model(entry, owner, id))
}

/// Switching model `id` on: one entry more, or the cap's text when the lists are full.
pub fn switch_on(ai: &AiConfig, owner: &Owner<'_>, id: &str) -> Result<Writes, &'static str> {
    if entry_of(ai, owner, id).is_some() {
        return Ok(Vec::new());
    }
    if ai.models.len() >= MODELS_MAX && !crate::faults::planted("cap-33-accepted") {
        return Err(MODEL_CAP);
    }
    let mut models = ai.models.clone();
    let entry = owner.entry(String::new(), id);
    let full = entry.full_name().unwrap_or_else(|| id.to_owned());
    models.push(AiModel { name: model_name(ai, &full, owner.label()), ..entry });
    Ok(vec![models_write(&models)])
}

/// The writes that take the entries `gone` out of the lists: the models list without them, and each model choice
/// that named one back to "Same as default" (its key out of the file).
pub fn without(ai: &AiConfig, gone: &dyn Fn(&AiModel) -> bool) -> Writes {
    let removed: Vec<&str> = ai.models.iter().filter(|m| gone(m)).map(|m| m.name.as_str()).collect();
    if removed.is_empty() {
        return Vec::new();
    }
    let models: Vec<AiModel> = ai.models.iter().filter(|m| !gone(m)).cloned().collect();
    let mut writes = vec![models_write(&models)];
    if !crate::faults::planted("toggle-off-leaves-default") {
        for (key, chosen) in [("ai_default", &ai.default), ("ai_ask_model", &ai.ask_model), ("ai_panel_model", &ai.panel_model)] {
            if chosen.as_deref().is_some_and(|name| removed.contains(&name)) {
                writes.push((key, None));
            }
        }
    }
    writes
}

/// Switching model `id` off: its entry goes, and a choice that named it follows the default again.
pub fn switch_off(ai: &AiConfig, owner: &Owner<'_>, id: &str) -> Writes {
    let owner = *owner;
    without(ai, &move |entry| is_model(entry, &owner, id))
}

/// Remove key: every model of the provider at its address goes from the lists (D5), other entries stay.
pub fn remove_provider(ai: &AiConfig, provider: &Provider, url: &str) -> Writes {
    if crate::faults::planted("remove-keeps-entries") {
        return Vec::new();
    }
    let owner = Owner::Cloud { provider, url };
    let gone = move |entry: &AiModel| owner.owns(entry) && entry.auth.is_none();
    without(ai, &gone)
}

/// Sign out: the ChatGPT plan's models go from the lists, and a choice that named one follows the default again.
pub fn sign_out(ai: &AiConfig) -> Writes {
    without(ai, &|entry: &AiModel| Owner::ChatGpt.owns(entry))
}

/// Sign out of a provider (`anthropic`, `openai`, `xai`): its `signin/` models go from the lists, its `key/` models
/// stay, and a choice that named one follows the default again.
pub fn sign_out_of(ai: &AiConfig, id: &'static str) -> Writes {
    let owner = Owner::SignIn(id);
    without(ai, &move |entry: &AiModel| owner.owns(entry))
}

/// The names of the rows Sign out takes out of the lists, in the lists' order, for the question asked first.
pub fn sign_out_rows(ai: &AiConfig, id: &'static str) -> Vec<String> {
    let owner = Owner::SignIn(id);
    ai.models.iter().filter(|entry| owner.owns(entry)).map(|entry| entry.name.clone()).collect()
}

/// The names of the rows Remove key takes out of the lists (the provider's `key/` rows at its address), for the
/// question asked first.
pub fn remove_provider_rows(ai: &AiConfig, provider: &Provider, url: &str) -> Vec<String> {
    let owner = Owner::Cloud { provider, url };
    ai.models.iter().filter(|entry| owner.owns(entry)).map(|entry| entry.name.clone()).collect()
}

/// Removing an endpoint: it leaves the list, and its models go with it.
pub fn remove_endpoint(ai: &AiConfig, endpoints: &[Endpoint], place: usize) -> Writes {
    let Some(endpoint) = endpoints.get(place) else { return Vec::new() };
    let owner = Owner::Local(endpoint);
    let mut writes = without(ai, &move |entry: &AiModel| owner.owns(entry));
    let kept: Vec<Value> = endpoints.iter().enumerate().filter(|(at, _)| *at != place).map(|(_, e)| e.to_json()).collect();
    writes.push(("ai_endpoints", if kept.is_empty() { None } else { Some(Value::Array(kept)) }));
    writes
}

/// Adding an endpoint at the end of the list.
pub fn add_endpoint(endpoints: &[Endpoint], kind: &str, url: &str) -> Result<Writes, String> {
    if endpoints.iter().any(|endpoint| endpoint.url == url) {
        return Err(format!("{url} is already on the list."));
    }
    if endpoints.len() >= ENDPOINTS_MAX {
        return Err(format!("Boltty keeps at most {ENDPOINTS_MAX} endpoints. Remove one first."));
    }
    let mut list: Vec<Value> = endpoints.iter().map(Endpoint::to_json).collect();
    list.push(Endpoint { kind: kind.to_owned(), url: url.to_owned() }.to_json());
    Ok(vec![("ai_endpoints", Some(Value::Array(list)))])
}

/// After the first Test of a provider with none of its models on: the first two it lists go on, the rest stay off
/// (as the approved page draws it). Stops at the cap.
pub fn first_models(ai: &AiConfig, owner: &Owner<'_>, listed: &[String]) -> Writes {
    if ai.models.iter().any(|entry| owner.owns(entry)) {
        return Vec::new();
    }
    let mut ai = ai.clone();
    let mut writes = Vec::new();
    for id in listed.iter().take(2) {
        match switch_on(&ai, owner, id) {
            Ok(changes) => {
                for (key, value) in changes {
                    if key == "ai_models"
                        && let Some(value) = &value
                    {
                        ai.apply("ai_models", value).ok();
                    }
                    writes.retain(|(k, _)| *k != key);
                    writes.push((key, value));
                }
            }
            Err(_) => break,
        }
    }
    writes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_endpoint_form_judges_the_host_whole() {
        assert_eq!(check_endpoint("", false), Err(ADDRESS_EMPTY));
        for bad in ["ftp://x", "localhost:1234", "http://a b"] {
            assert_eq!(check_endpoint(bad, false), Err(ADDRESS_BAD), "{bad}");
        }
        for credentials in ["http://user:pw@localhost:1234/v1", "http://localhost@evil.example/"] {
            assert_eq!(check_endpoint(credentials, false), Err(ADDRESS_CREDENTIALS), "{credentials}");
        }
        for far in [
            "http://192.168.1.5:1234/v1",
            "http://10.0.0.2",
            "http://0.0.0.0:1234",
            "http://localhost.evil.example",
            "http://127.0.0.1.evil.example",
            "http://evil.example#@localhost",
        ] {
            assert_eq!(check_endpoint(far, true), Err(ADDRESS_TOKEN), "{far}");
        }
        for near in ["http://localhost:11434", "http://127.0.0.1:1234/v1", "http://[::1]:11434", "HTTP://LOCALHOST:1/v1", "https://gpu.example/v1"] {
            assert!(check_endpoint(near, true).is_ok(), "{near}");
        }
    }

    #[test]
    fn a_key_loses_the_spaces_around_it_only() {
        assert_eq!(key_text("  K  "), Ok("K".into()));
        assert_eq!(key_text("K\n"), Ok("K".into()));
        assert_eq!(key_text(""), Err(PASTE_FIRST));
        assert_eq!(key_text("sk ant 123"), Err(KEY_SPACES));
    }

    #[test]
    fn a_second_model_of_one_id_is_named_by_its_provider() {
        let mut ai = AiConfig::default();
        let anthropic = provider("anthropic").unwrap();
        let owner = Owner::Cloud { provider: anthropic, url: anthropic.url };
        let writes = switch_on(&ai, &owner, "m").unwrap();
        ai.apply("ai_models", writes[0].1.as_ref().unwrap()).unwrap();
        let xai = provider("xai").unwrap();
        let other = Owner::Cloud { provider: xai, url: xai.url };
        let writes = switch_on(&ai, &other, "m").unwrap();
        ai.apply("ai_models", writes[0].1.as_ref().unwrap()).unwrap();
        assert_eq!(ai.models.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["key/anthropic/m", "key/xai/m"]);
        ai.default = Some("key/anthropic/m".into());
        let off = switch_off(&ai, &owner, "m");
        assert_eq!(off.len(), 2);
        assert_eq!(off[1], ("ai_default", None));
    }
}
