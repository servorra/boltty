//! Accounts & models (the approved mockup `accounts.html`): one card per cloud provider and one for local endpoints.
//! A card holds the provider's key (typed here, kept in the system keyring by the window, never in the file), its Test
//! and its models, each switched on or off for Boltty's lists. Opening the page sends nothing: a key is tried only
//! when Test is pressed.
//!
//! The rows are drawn by the Settings window like any page's; what they show beside the settings (open cards, typed
//! text, test results, the keyring's state) is [`AccountsPage`], kept by the window and changed by its actions
//! (`main_window::accounts`).

use std::collections::{BTreeSet, HashMap};

use boltty_state::{
    accounts::{self, Owner, Provider, PROVIDERS},
    ai_config::{AiConfig, AiModel},
};
use serde_json::{Map, Value, json};

use crate::settings::{ButtonAction, Dot, PageContext, Row, text};

/// The text a key field keeps under: one per provider.
pub const KEY_FIELDS: [&str; 4] = ["account.key.anthropic", "account.key.openai", "account.key.xai", "account.key.google"];
/// The endpoint form's fields.
pub const ADDRESS_FIELD: &str = "account.address";
pub const TOKEN_FIELD: &str = "account.token";
/// The token field of an endpoint that asked for one, by its place.
pub const ENDPOINT_TOKEN_FIELDS: [&str; accounts::ENDPOINTS_MAX] = [
    "account.etoken.0",
    "account.etoken.1",
    "account.etoken.2",
    "account.etoken.3",
    "account.etoken.4",
    "account.etoken.5",
    "account.etoken.6",
    "account.etoken.7",
    "account.etoken.8",
    "account.etoken.9",
    "account.etoken.10",
    "account.etoken.11",
    "account.etoken.12",
    "account.etoken.13",
    "account.etoken.14",
    "account.etoken.15",
];
/// The cards in the page's order: the four providers, then the local endpoints.
pub const CARDS: [&str; 5] = ["anthropic", "openai", "xai", "google", "local"];
/// The local endpoints' card id.
pub const LOCAL: &str = "local";

const PAGE_NOTE: &str = "Opening this page sends nothing. A key is tried only when you press Test.";
const KEYRING_NOTICE: &str =
    "No system keyring was found. Cloud keys and the ChatGPT sign-in need one, so they are off. Local models work without it.";
const STORED: &str = "In the system keyring. Boltty cannot show it again.";
const REMOVE_QUESTION: &str =
    "Remove the key from the keyring? The models you switched on for this provider are taken out of Boltty's lists too.";
const MODELS_NOTE: &str =
    "Switch on the models that belong in Boltty's lists. The default is chosen on Settings > AI help.";

/// A button or switch of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Set up, Manage or Hide on a card's header: opens or closes the card.
    Toggle(&'static str),
    /// OpenAI's "Use a key" beside the sign-in: opens the card at its key.
    UseKey,
    /// "Continue with ChatGPT".
    ChatGpt,
    /// Show or Hide on a key field.
    Show,
    SaveKey(&'static str),
    /// Cancel on a Replace's key field: the stored key stays.
    CancelKey(&'static str),
    Test(&'static str),
    Replace(&'static str),
    /// Remove on a stored key: asks first.
    AskRemove(&'static str),
    /// "Remove key" in the question.
    RemoveKey(&'static str),
    /// "Keep it" in the question.
    Keep(&'static str),
    /// A model's switch: the card (a provider, or `local` with the endpoint's place) and the model's place in the
    /// card's list.
    Model(&'static str, usize, usize),
    /// "Add endpoint" while the form is closed.
    NewEndpoint,
    /// A server kind of the form, by place; whether it is the one chosen.
    Kind(usize, bool),
    /// "Add endpoint" in the form.
    AddEndpoint,
    CancelEndpoint,
    TestEndpoint(usize),
    RemoveEndpoint(usize),
    SaveToken(usize),
    /// Settings > AI help's "Accounts & models": goes to this page.
    OpenAccounts,
    /// The consent dialog's "Open browser to sign in", and the failed dialog's "Try again".
    OpenBrowser,
    /// Cancel or Close on a sign-in dialog.
    DialogClose,
    /// The waiting dialog's "Copy link" and "Open again".
    CopyLink,
    OpenAgain,
    /// Sign out on the ChatGPT row: asks first.
    AskSignOut,
    /// "Sign out" in the question.
    SignOut,
    /// "Keep it" in the sign-out question.
    KeepSignIn,
}

impl Action {
    /// The card's main button, drawn as the primary.
    pub fn primary(self) -> bool {
        matches!(
            self,
            Action::ChatGpt | Action::SaveKey(_) | Action::AddEndpoint | Action::SaveToken(_) | Action::Kind(_, true)
                | Action::OpenBrowser
        )
    }
}

/// What a provider's last Test said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tested {
    /// The key works: the models listed.
    Works,
    Rejected,
    /// Can't reach the provider (refused, no answer, or another failure on the way).
    Unreachable,
}

/// What the keyring holds for a provider at its address, as the session server said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyStatus {
    pub stored: bool,
    /// Models with a key of their own from before this page.
    pub own: Vec<String>,
    /// The keyring holds this provider's key for another address only.
    pub elsewhere: bool,
}

/// What an endpoint's last look said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EndpointView {
    /// The server answered 401: it wants a token.
    pub asks_token: bool,
    /// The Test result's words, and whether it failed.
    pub result: Option<(String, bool)>,
}

/// A sign-in dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// "Use your ChatGPT plan in Boltty?"
    Consent,
    /// "Finish signing in in your browser", with the address the browser was sent to.
    Waiting(String),
    /// "ChatGPT sign-in did not finish", and why.
    Failed(String),
}

/// The ChatGPT sign-in as the session server last said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Plan {
    #[default]
    None,
    SignedIn(String),
    Ended(String),
}

/// Accounts & models' state beside the settings.
#[derive(Debug)]
pub struct AccountsPage {
    /// What is typed in the page's fields (keys, address, tokens), by field; kept here until a button uses it.
    pub typed: HashMap<&'static str, String>,
    /// The open cards.
    pub open: BTreeSet<&'static str>,
    /// Key fields show what was typed.
    pub show: bool,
    /// Cards whose stored key is being replaced: the key field shows again.
    pub replacing: BTreeSet<&'static str>,
    /// The card whose Remove question is open.
    pub confirm: Option<&'static str>,
    /// Each card's alert (`role=alert`).
    pub alerts: HashMap<&'static str, String>,
    pub tested: HashMap<&'static str, Tested>,
    /// The key status by `<owner>@<address>`.
    pub keys: HashMap<String, KeyStatus>,
    /// The models the last Test listed, by `<owner>@<address>`.
    pub listed: HashMap<String, Vec<String>>,
    /// The endpoint form, with the place of its chosen kind.
    pub form: Option<usize>,
    /// What each endpoint's last look said, by address.
    pub endpoints: HashMap<String, EndpointView>,
    /// A Secret Service answers on the session bus.
    pub keyring: bool,
    /// The host a remote window is connected to.
    pub remote: Option<String>,
    /// The card whose model switch was refused at the cap.
    pub cap: Option<&'static str>,
    /// A key field takes the keyboard when the page next draws it.
    pub focus_key: Option<&'static str>,
    /// The panel takes the keyboard when the page next draws (a question opened, or the field that had it went).
    pub focus_panel: bool,
    /// The planted `key-fallback-file`: with no keyring the cards stay usable and a key goes to a file.
    pub fallback: bool,
    /// The planted `signin-without-keyring`: with no keyring the OpenAI card stays usable, sign-in included.
    pub signin_without_keyring: bool,
    /// The planted `key-in-record`: the last key saved, which the key row then records.
    pub leak: Option<String>,
    /// The sign-in dialog shown over the page.
    pub dialog: Option<Dialog>,
    /// The dialog's buttons' keyboard focus, made when it first draws.
    pub dialog_focus: Vec<gpui::FocusHandle>,
    /// The dialog's first button takes the keyboard when it next draws.
    pub focus_dialog: bool,
    /// The ChatGPT sign-in.
    pub plan: Plan,
    /// The sign-out question is open.
    pub confirm_sign_out: bool,
    /// When the window last asked whether the sign-in still stands.
    pub plan_checked: Option<std::time::Instant>,
    /// When a key or token was last saved or removed, by `<owner>@<address>`: a key-status answer asked for before
    /// then is older than what the page knows, and does not overwrite it.
    pub changed_at: HashMap<String, std::time::Instant>,
    /// While the control record is on: the address the browser would have been sent to (`signin-url`).
    pub signin_url: Option<String>,
}

impl Default for AccountsPage {
    fn default() -> Self {
        Self {
            typed: HashMap::new(),
            open: BTreeSet::new(),
            show: false,
            replacing: BTreeSet::new(),
            confirm: None,
            alerts: HashMap::new(),
            tested: HashMap::new(),
            keys: HashMap::new(),
            listed: HashMap::new(),
            form: None,
            endpoints: HashMap::new(),
            keyring: true,
            remote: None,
            cap: None,
            focus_key: None,
            focus_panel: false,
            fallback: false,
            signin_without_keyring: false,
            leak: None,
            dialog: None,
            dialog_focus: Vec::new(),
            focus_dialog: false,
            plan: Plan::None,
            confirm_sign_out: false,
            plan_checked: None,
            changed_at: HashMap::new(),
            signin_url: None,
        }
    }
}

/// The address a provider's card uses: its own, or, while the control record is on, the one the gates set in
/// `BOLTTY_GATE_PROVIDER_URLS` (a test seam, ignored in a normal run).
pub fn provider_url(provider: &Provider) -> String {
    if std::env::var_os("BOLTTY_CONTROL_RECORD").is_some()
        && let Ok(seam) = std::env::var("BOLTTY_GATE_PROVIDER_URLS")
        && let Ok(Value::Object(urls)) = serde_json::from_str::<Value>(&seam)
        && let Some(url) = urls.get(provider.id).and_then(Value::as_str)
    {
        return url.to_owned();
    }
    provider.url.to_owned()
}

/// The key status's and model list's index for an owner at an address.
pub fn slot(owner: &str, url: &str) -> String {
    format!("{owner}@{url}")
}

/// The record group of a card's controls.
pub fn card_group(card: &str) -> &'static str {
    match card {
        "anthropic" => "provider:anthropic",
        "openai" => "provider:openai",
        "xai" => "provider:xai",
        "google" => "provider:google",
        _ => "provider:local",
    }
}

/// The key field of a provider.
pub fn key_field(provider: &str) -> &'static str {
    let at = PROVIDERS.iter().position(|p| p.id == provider).unwrap_or(0);
    KEY_FIELDS[at]
}

/// A provider's address as its key's description names it (`api.anthropic.com`).
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())].to_owned()
}

/// Where a provider's key is made, as the key's description names it.
fn key_page(provider: &Provider) -> &'static str {
    match provider.id {
        "anthropic" => "the Claude Console (platform.claude.com)",
        "openai" => "OpenAI's API dashboard",
        "xai" => "the xAI console (console.x.ai)",
        _ => "Google AI Studio (aistudio.google.com)",
    }
}

/// Why a provider takes a key and no sign-in, under its header.
fn why_key(provider: &Provider) -> Option<&'static str> {
    match provider.id {
        "anthropic" => Some(
            "Anthropic's subscription sign-in is only for its own apps, so Boltty takes a key. Claude Code in a pane keeps its own sign-in.",
        ),
        "xai" => Some("xAI has no sign-in for apps like Boltty, so it takes a key."),
        "google" => Some("Google's sign-in needs a Cloud project of your own, so Boltty takes a key."),
        _ => None,
    }
}

/// Why a card cannot be used here, if it cannot.
fn dead(page: &AccountsPage, card: &str) -> Option<&'static str> {
    // The planted `signin-in-remote-window` keeps OpenAI's card (and its sign-in) usable in a remote window.
    if page.remote.is_some() && card == "openai" && control_fault("signin-in-remote-window") {
        return None;
    }
    if page.remote.is_some() {
        Some("Not in remote windows yet")
    } else if !page.keyring && card != LOCAL && !page.fallback && !(card == "openai" && page.signin_without_keyring) {
        Some("Needs the system keyring")
    } else {
        None
    }
}

/// A row that only says something, under a landmark carrying its text.
fn note(text: &str, landmark: &'static str, extra: Map<String, Value>) -> Row {
    let mut fields = extra;
    fields.insert("text".into(), json!(text));
    Row::buttons("", text.to_owned(), Vec::new()).landmark(landmark, 0, fields).user_data()
}

/// The models a card lists, in order: those its last Test listed, then any switched on that it did not list; each
/// with its entry when it is on.
pub fn card_models<'a>(ai: &'a AiConfig, page: &AccountsPage, owner: &Owner<'_>, slot_key: &str) -> Vec<(String, Option<&'a AiModel>)> {
    let mut ids: Vec<String> = page.listed.get(slot_key).cloned().unwrap_or_default();
    for entry in ai.models.iter().filter(|entry| owner.owns(entry)) {
        if !ids.contains(&entry.model) {
            ids.push(entry.model.clone());
        }
    }
    ids.into_iter()
        .map(|id| {
            let entry = accounts::entry_of(ai, owner, &id);
            (id, entry)
        })
        .collect()
}

/// The switches of a card's models, with the note above them and the cap's notice when it was reached.
fn model_rows(context: &PageContext<'_>, card: &'static str, place: usize, owner: &Owner<'_>, slot_key: &str, enabled: bool) -> Vec<Row> {
    let ai = &context.config.ai;
    let page = context.accounts;
    let models = card_models(ai, page, owner, slot_key);
    if models.is_empty() {
        return Vec::new();
    }
    let group = card_group(card);
    let mut rows = vec![Row::buttons("Models", MODELS_NOTE, Vec::new()).record_group(group).user_data()];
    if page.cap == Some(card) {
        let mut fields = Map::new();
        fields.insert("provider".into(), json!(card));
        rows.push(note(accounts::MODEL_CAP, "provider-alert", fields));
    }
    for (index, (id, entry)) in models.into_iter().enumerate() {
        let on = entry.is_some();
        let default = entry.is_some_and(|entry| ai.default.as_deref() == Some(entry.name.as_str()));
        let way = entry.and_then(|entry| entry.auth.as_ref()).map(|_| "ChatGPT plan");
        let mut chips = Vec::new();
        if let Some(way) = way {
            chips.push(way);
        }
        if default {
            chips.push("default");
        }
        let mut fields = Map::new();
        fields.insert("provider".into(), json!(card));
        fields.insert("model".into(), json!(id));
        fields.insert("on".into(), json!(on));
        fields.insert("default".into(), json!(default));
        fields.insert("way".into(), json!(way.unwrap_or_default()));
        let slot_own = page.keys.get(slot_key).is_some_and(|key| entry.is_some_and(|entry| key.own.contains(&entry.name)));
        fields.insert("own".into(), json!(slot_own));
        let mut row = Row::switch("", id.clone(), chips.join(" \u{b7} "), on)
            .record_group(group)
            .landmark("provider-model-row", (place * 64 + index) as u32, fields)
            .user_data();
        row.action = Some(ButtonAction::Account(Action::Model(card, place, index)));
        row.control_label = Some(format!("{id} in Boltty's model lists").into());
        row.enabled = enabled;
        rows.push(row);
    }
    rows
}

/// A cloud provider's state text and dot.
fn cloud_state(page: &AccountsPage, provider: &Provider, url: &str, listed: usize) -> (Dot, String) {
    if let Some(why) = dead(page, provider.id) {
        return (Dot::Grey, why.to_owned());
    }
    let key = page.keys.get(&slot(provider.id, url));
    let stored = key.is_some_and(|key| key.stored || !key.own.is_empty());
    if provider.id == "openai" {
        match &page.plan {
            Plan::SignedIn(email) => return (Dot::Green, format!("Signed in \u{b7} {email}")),
            Plan::Ended(_) => return (Dot::Yellow, "Sign-in ended".to_owned()),
            Plan::None => {}
        }
    }
    match page.tested.get(provider.id) {
        Some(Tested::Works) => (Dot::Green, format!("Key works \u{b7} {listed} models")),
        Some(Tested::Rejected) => (Dot::Red, "Key not accepted".to_owned()),
        Some(Tested::Unreachable) => (Dot::Yellow, format!("Can't reach {}", host(url))),
        None if stored => (Dot::Grey, "Key stored, not tested".to_owned()),
        None => (Dot::Grey, "Not set up".to_owned()),
    }
}

/// Accounts & models' rows: the notices, then each card.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let page = context.accounts;
    let faults = context.faults;
    let mut rows = Vec::new();
    if let Some(host) = &page.remote {
        let text = format!(
            "This window is connected to {host}. AI help is off in remote windows for now, so these are greyed. Keys \
             and sign-ins stay on this computer; they are never copied to a host."
        );
        rows.push(note(&text, "remote-notice", Map::new()));
    } else if !page.keyring {
        rows.push(note(KEYRING_NOTICE, "keyring-notice", Map::new()));
    }
    let mut order: Vec<&'static str> = CARDS.to_vec();
    if faults.is("cards-reordered") {
        order.swap(0, 1);
    }
    for (number, card) in order.into_iter().enumerate() {
        let mut card_rows = if card == LOCAL { local_rows(context) } else { cloud_rows(context, card) };
        if number == 0
            && let Some(first) = card_rows.first_mut()
        {
            first.group = Some("Providers");
        }
        // The card's landmark is numbered by its place on the page, so the record gives the order drawn.
        if let Some(first) = card_rows.first_mut() {
            for (name, index, _) in &mut first.landmarks {
                if *name == "provider-card" {
                    *index = number as u32;
                }
            }
        }
        rows.append(&mut card_rows);
    }
    rows.push(note(PAGE_NOTE, "page-note", Map::new()));
    // The page's fields fill their row, so a narrow window puts them on a line of their own inside the panel.
    for row in &mut rows {
        if row.key.starts_with("account.") {
            row.fill = true;
        }
    }
    rows
}

/// A card's header row: name, line, state, buttons; and its landmark.
#[allow(clippy::too_many_arguments)]
fn header(card: &'static str, name: &str, sub: &str, state: (Dot, String), buttons: Vec<(String, Action)>, open: bool, dead: Option<&str>, text: String) -> Row {
    // The planted `state-dot-only` says a state by its dot alone.
    let state = if dot_only() { (state.0, String::new()) } else { state };
    let mut fields = Map::new();
    fields.insert("provider".into(), json!(card));
    // `title`, not `name`: a landmark's fields go onto its record line, where `name` is the landmark's own.
    fields.insert("title".into(), json!(name));
    fields.insert("sub".into(), json!(sub));
    fields.insert("state".into(), json!(state.1));
    fields.insert("dot".into(), json!(state.0.word()));
    fields.insert("open".into(), json!(open));
    fields.insert("dead".into(), json!(dead.unwrap_or_default()));
    fields.insert("text".into(), json!(text));
    let place = CARDS.iter().position(|known| *known == card).unwrap_or(0) as u32;
    let mut row = Row::buttons(
        name.to_owned(),
        sub.to_owned(),
        buttons.into_iter().map(|(label, action)| (label.into(), ButtonAction::Account(action))).collect(),
    )
    .record_group(card_group(card))
    .landmark("provider-card", place, fields)
    .user_data();
    row.status = Some(state);
    row.min_height = Some(crate::tokens::ACCOUNT_CARD_HEADER_HEIGHT);
    row
}

/// Whether the planted `state-dot-only` is set (the header has no faults of its own to hand).
fn dot_only() -> bool {
    control_fault("state-dot-only")
}

/// Whether the gates planted fault `name` (only while the control record is on).
fn control_fault(name: &str) -> bool {
    std::env::var("BOLTTY_CONTROL_RECORD").is_ok() && std::env::var("BOLTTY_CONTROL_FAULT").is_ok_and(|fault| fault == name)
}

/// The words of every row of a card, for the record's `text`.
fn words(rows: &[Row]) -> String {
    rows.iter()
        .flat_map(|row| {
            let mut parts = vec![row.label.to_string(), row.description.to_string()];
            if let crate::settings::RowControl::Buttons(buttons) = &row.control {
                parts.extend(buttons.iter().map(|(label, _)| label.to_string()));
            }
            parts
        })
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A cloud provider's card.
fn cloud_rows(context: &PageContext<'_>, card: &'static str) -> Vec<Row> {
    let page = context.accounts;
    let faults = context.faults;
    let provider = accounts::provider(card).expect("a card is a provider's or the local one's");
    let url = provider_url(provider);
    let slot_key = slot(provider.id, &url);
    let owner = Owner::Cloud { provider, url: &url };
    let listed = card_models(&context.config.ai, page, &owner, &slot_key).len();
    let state = cloud_state(page, provider, &url, listed);
    let dead = dead(page, card);
    let open = page.open.contains(card) && dead.is_none();
    let key = page.keys.get(&slot_key).cloned().unwrap_or_default();
    let stored = key.stored;
    let mut buttons: Vec<(String, Action)> = Vec::new();
    if dead.is_none() {
        let chatgpt_here = card == "openai" || faults.is("chatgpt-on-every-card");
        if chatgpt_here && !stored && !open && state.1 == "Not set up" {
            buttons.push(("Continue with ChatGPT".into(), Action::ChatGpt));
            buttons.push(("Use a key".into(), Action::UseKey));
        } else {
            let label = if open {
                "Hide"
            } else if state.1 == "Not set up" {
                "Set up"
            } else {
                "Manage"
            };
            buttons.push((label.into(), Action::Toggle(card)));
        }
    }
    let mut body = Vec::new();
    if open {
        let group = card_group(card);
        if card == "openai" {
            body.extend(chatgpt_rows(context));
        } else if let Some(why) = why_key(provider) {
            body.push(Row::buttons("", why, Vec::new()).record_group(group).user_data());
        }
        body.extend(key_rows(context, provider, &url, &key));
        // A key kept for another address of this provider is not used here: the card says so (and Test sends
        // nothing).
        let elsewhere = (!key.stored && key.own.is_empty() && key.elsewhere).then_some(accounts::NO_KEY_HERE.to_owned());
        if let Some(alert) = page.alerts.get(card).cloned().or(elsewhere) {
            let mut fields = Map::new();
            fields.insert("provider".into(), json!(card));
            body.push(note(&alert, "provider-alert", fields));
        }
        body.extend(model_rows(context, card, 0, &owner, &slot_key, true));
        if card == "openai" && matches!(page.plan, Plan::SignedIn(_)) {
            body.extend(model_rows(context, card, 1, &Owner::ChatGpt, &slot("chatgpt", accounts::CHATGPT_URL), true));
        }
    }
    let mut text_rows = Vec::new();
    let head = header(card, provider.name, provider.sub, state.clone(), buttons.clone(), open, dead, String::new());
    text_rows.push(head);
    let mut all = text_rows;
    all.extend(body);
    let text = format!("{} {}", words(&all), state.1);
    let mut first = header(card, provider.name, provider.sub, state, buttons, open, dead, text);
    first.enabled = dead.is_none();
    all[0] = first;
    all
}

/// The ChatGPT sign-in's row on OpenAI's card: the offer, the signed-in account (with Sign out and its question),
/// or a sign-in that ended.
fn chatgpt_rows(context: &PageContext<'_>) -> Vec<Row> {
    let page = context.accounts;
    let group = card_group("openai");
    let note_text = "A ChatGPT sign-in can use only OpenAI's Responses API, so \u{201c}Most tokens asked for\u{201d} and \
         temperature do not apply to its models.";
    let mut fields = Map::new();
    let row = match &page.plan {
        Plan::None => {
            return vec![
                Row::buttons(
                    "Sign in with ChatGPT",
                    "Use your ChatGPT Plus or Pro plan for Ask and the help panel. It costs nothing extra in Boltty.",
                    vec![("Continue with ChatGPT".into(), ButtonAction::Account(Action::ChatGpt))],
                )
                .record_group(group)
                .user_data(),
            ];
        }
        Plan::SignedIn(email) => {
            let text = format!("{email}. Plan usage for Ask and the help panel only.");
            fields.insert("title".into(), json!("Signed in with ChatGPT"));
            fields.insert("text".into(), json!(text));
            fields.insert("note".into(), json!(if context.faults.is("plan-note-missing") { "" } else { note_text }));
            if page.confirm_sign_out {
                let question = "Sign out? Boltty forgets the sign-in on this computer. To end it on OpenAI's side \
                    too, disconnect Boltty in ChatGPT's settings.";
                let mut confirm = Map::new();
                confirm.insert("provider".into(), json!("openai"));
                confirm.insert("text".into(), json!(question));
                confirm.insert("focus".into(), json!("Keep it"));
                return vec![
                    Row::buttons(
                        "Signed in with ChatGPT",
                        question,
                        vec![
                            ("Sign out".into(), ButtonAction::Account(Action::SignOut)),
                            ("Keep it".into(), ButtonAction::Account(Action::KeepSignIn)),
                        ],
                    )
                    .record_group(group)
                    .landmark("chatgpt-row", 0, fields)
                    .landmark("provider-confirm", 0, confirm)
                    .user_data(),
                ];
            }
            let description = if context.faults.is("plan-note-missing") { text } else { format!("{text} {note_text}") };
            Row::buttons(
                "Signed in with ChatGPT",
                description,
                vec![("Sign out".into(), ButtonAction::Account(Action::AskSignOut))],
            )
        }
        Plan::Ended(_) => {
            let text = "ChatGPT no longer accepts this sign-in. Ask and the help panel will say so and offer Choose \
                model until you sign in again.";
            fields.insert("title".into(), json!("Sign-in ended"));
            fields.insert("text".into(), json!(text));
            fields.insert("note".into(), json!(""));
            Row::buttons(
                "Sign-in ended",
                text,
                vec![
                    ("Sign in again".into(), ButtonAction::Account(Action::ChatGpt)),
                    ("Sign out".into(), ButtonAction::Account(Action::AskSignOut)),
                ],
            )
        }
    };
    vec![row.record_group(group).landmark("chatgpt-row", 0, fields).user_data()]
}

/// A provider's key: the field while there is none (or while it is replaced), the stored key's buttons, or the
/// Remove question.
fn key_rows(context: &PageContext<'_>, provider: &Provider, url: &str, key: &KeyStatus) -> Vec<Row> {
    let page = context.accounts;
    let card = provider.id;
    let group = card_group(card);
    let field_key = key_field(card);
    let typed = page.typed.get(field_key).cloned().unwrap_or_default();
    let own = !key.stored && !key.own.is_empty();
    let adding = (!key.stored && !own) || page.replacing.contains(card) || context.faults.is("key-shown-after-save");
    let mut key_fields = Map::new();
    key_fields.insert("provider".into(), json!(card));
    key_fields.insert("stored".into(), json!(key.stored));
    key_fields.insert("own".into(), json!(!key.own.is_empty()));
    if page.confirm == Some(card) {
        let mut fields = Map::new();
        fields.insert("provider".into(), json!(card));
        fields.insert("text".into(), json!(REMOVE_QUESTION));
        fields.insert(
            "focus".into(),
            json!(if context.faults.is("remove-focus-on-remove") { "Remove key" } else { "Keep it" }),
        );
        return vec![
            Row::buttons(
                "API key",
                REMOVE_QUESTION,
                vec![
                    ("Remove key".into(), ButtonAction::Account(Action::RemoveKey(card))),
                    ("Keep it".into(), ButtonAction::Account(Action::Keep(card))),
                ],
            )
            .record_group(group)
            .landmark("provider-confirm", 0, fields)
            .user_data(),
        ];
    }
    if adding {
        let masked = !page.show;
        key_fields.insert("masked".into(), json!(masked && !context.faults.is("key-field-plain")));
        key_fields.insert("text".into(), json!(if masked { String::new() } else { typed.clone() }));
        let mut field = Row::field(
            field_key,
            format!("{} API key", provider.name),
            format!(
                "Get one from {}. Boltty keeps it in your system keyring, never in the config file, and sends it only to {}.",
                key_page(provider),
                host(url)
            ),
            typed,
            text,
        )
        .secret()
        .record_group(group)
        .landmark("provider-key-row", 0, key_fields)
        .user_data();
        field.secret_shown = !masked;
        let mut buttons = vec![
            (if masked { "Show" } else { "Hide" }.into(), ButtonAction::Account(Action::Show)),
            ("Save key".into(), ButtonAction::Account(Action::SaveKey(card))),
        ];
        if page.replacing.contains(card) {
            buttons.push(("Cancel".into(), ButtonAction::Account(Action::CancelKey(card))));
        }
        return vec![field, Row::buttons("", "", buttons).record_group(group).user_data()];
    }
    // A model's own key from before this page: shown as such, with Test (Replace stores the provider's key).
    if own {
        let text = "Own key: a model's key from before this page, in the system keyring. Boltty cannot show it again.";
        key_fields.insert("masked".into(), json!(true));
        key_fields.insert("text".into(), json!(text));
        return vec![
            Row::buttons(
                "API key",
                text,
                vec![
                    ("Test".into(), ButtonAction::Account(Action::Test(card))),
                    ("Replace".into(), ButtonAction::Account(Action::Replace(card))),
                ],
            )
            .record_group(group)
            .landmark("provider-key-row", 0, key_fields)
            .user_data(),
        ];
    }
    key_fields.insert("masked".into(), json!(true));
    key_fields.insert("text".into(), json!(page.leak.clone().unwrap_or_else(|| STORED.to_owned())));
    vec![
        Row::buttons(
            "API key",
            STORED,
            vec![
                ("Test".into(), ButtonAction::Account(Action::Test(card))),
                ("Replace".into(), ButtonAction::Account(Action::Replace(card))),
                ("Remove".into(), ButtonAction::Account(Action::AskRemove(card))),
            ],
        )
        .record_group(group)
        .landmark("provider-key-row", 0, key_fields)
        .user_data(),
    ]
}

/// The local endpoints' card.
fn local_rows(context: &PageContext<'_>) -> Vec<Row> {
    let page = context.accounts;
    let ai = &context.config.ai;
    let dead = dead(page, LOCAL);
    let open = page.open.contains(LOCAL) && dead.is_none();
    let count = ai.endpoints.len();
    let state = match dead {
        Some(why) => (Dot::Grey, why.to_owned()),
        None if count == 0 => (Dot::Grey, "No endpoint".to_owned()),
        None => (Dot::Green, format!("{count} endpoint{}", if count == 1 { "" } else { "s" })),
    };
    let mut buttons = Vec::new();
    if dead.is_none() {
        let label = if open {
            "Hide"
        } else if count == 0 {
            "Set up"
        } else {
            "Manage"
        };
        buttons.push((label.to_owned(), Action::Toggle(LOCAL)));
    }
    let mut body = Vec::new();
    if open {
        body.extend(endpoint_rows(context));
    }
    let head = header(LOCAL, accounts::LOCAL_NAME, accounts::LOCAL_SUB, state.clone(), buttons.clone(), open, dead, String::new());
    let mut all = vec![head];
    all.extend(body);
    let text = format!("{} {}", words(&all), state.1);
    all[0] = header(LOCAL, accounts::LOCAL_NAME, accounts::LOCAL_SUB, state, buttons, open, dead, text);
    all[0].enabled = dead.is_none();
    all
}

/// An endpoint's rows, its models, and the form.
fn endpoint_rows(context: &PageContext<'_>) -> Vec<Row> {
    let page = context.accounts;
    let ai = &context.config.ai;
    let group = card_group(LOCAL);
    let mut rows = Vec::new();
    for (place, endpoint) in ai.endpoints.iter().enumerate() {
        let view = page.endpoints.get(&endpoint.url).cloned().unwrap_or_default();
        let owner = Owner::Local(endpoint);
        let slot_key = slot(LOCAL, &endpoint.url);
        let token = page.keys.get(&slot_key).is_some_and(|key| key.stored);
        let models = card_models(ai, page, &owner, &slot_key).len();
        let state = if view.asks_token && !context.faults.is("token-row-no-401") {
            accounts::token_asked_text(&endpoint.kind)
        } else {
            format!("{models} models")
        };
        let mut line = state.clone();
        if token {
            line.push_str(" \u{b7} token in the keyring");
        }
        if let Some((result, _)) = &view.result {
            line.push_str(&format!(". {result}"));
        }
        let mut fields = Map::new();
        fields.insert("index".into(), json!(place));
        fields.insert("kind".into(), json!(endpoint.kind));
        fields.insert("url".into(), json!(endpoint.url));
        fields.insert("token".into(), json!(if token { "token in the keyring" } else { "" }));
        fields.insert("state".into(), json!(state));
        fields.insert("result".into(), json!(view.result.as_ref().map(|(text, _)| text.clone()).unwrap_or_default()));
        rows.push(
            Row::buttons(
                format!("{} \u{b7} {}", endpoint.kind, endpoint.url),
                line,
                vec![
                    ("Test".into(), ButtonAction::Account(Action::TestEndpoint(place))),
                    ("Remove".into(), ButtonAction::Account(Action::RemoveEndpoint(place))),
                ],
            )
            .record_group(group)
            .landmark("endpoint-row", place as u32, fields)
            .user_data(),
        );
        if view.asks_token && place < ENDPOINT_TOKEN_FIELDS.len() {
            let field_key = ENDPOINT_TOKEN_FIELDS[place];
            let mut field = Row::field(
                field_key,
                format!("{} token", endpoint.kind),
                format!("Token from {}", endpoint.kind),
                page.typed.get(field_key).cloned().unwrap_or_default(),
                text,
            )
            .secret()
            .record_group(group)
            .user_data();
            field.enabled = page.keyring;
            rows.push(field);
            rows.push(
                Row::buttons("", "", vec![("Save token".into(), ButtonAction::Account(Action::SaveToken(place)))])
                    .record_group(group)
                    .user_data(),
            );
        }
        rows.extend(model_rows(context, LOCAL, place, &owner, &slot_key, true));
    }
    if ai.endpoints.is_empty() {
        rows.push(
            Row::buttons("", "No endpoint yet. LM Studio and Ollama on this computer or your network work without an account.", Vec::new())
                .record_group(group)
                .user_data(),
        );
    }
    match page.form {
        Some(chosen) => {
            let kinds = accounts::ENDPOINT_KINDS
                .iter()
                .enumerate()
                .map(|(at, (name, _))| ((*name).into(), ButtonAction::Account(Action::Kind(at, at == chosen))))
                .collect();
            rows.push(Row::buttons("Add an endpoint", "Server", kinds).record_group(group).user_data());
            rows.push(
                Row::field(
                    ADDRESS_FIELD,
                    "Address",
                    if chosen == 1 { "http://localhost:11434" } else { "http://localhost:1234/v1" },
                    page.typed.get(ADDRESS_FIELD).cloned().unwrap_or_default(),
                    text,
                )
                .record_group(group)
                .user_data(),
            );
            let mut token = Row::field(
                TOKEN_FIELD,
                "Token (optional)",
                "Only if the server asks for one",
                page.typed.get(TOKEN_FIELD).cloned().unwrap_or_default(),
                text,
            )
            .secret()
            .record_group(group)
            .user_data();
            token.enabled = page.keyring;
            rows.push(token);
            if let Some(alert) = page.alerts.get(LOCAL) {
                let mut fields = Map::new();
                fields.insert("provider".into(), json!(LOCAL));
                rows.push(note(alert, "provider-alert", fields));
            }
            rows.push(
                Row::buttons(
                    "",
                    "",
                    vec![
                        ("Add endpoint".into(), ButtonAction::Account(Action::AddEndpoint)),
                        ("Cancel".into(), ButtonAction::Account(Action::CancelEndpoint)),
                    ],
                )
                .record_group(group)
                .user_data(),
            );
        }
        None => {
            if let Some(alert) = page.alerts.get(LOCAL) {
                let mut fields = Map::new();
                fields.insert("provider".into(), json!(LOCAL));
                rows.push(note(alert, "provider-alert", fields));
            }
            rows.push(
                Row::buttons(
                    "",
                    "Boltty reads a model list from the address once you press Test.",
                    vec![("Add endpoint".into(), ButtonAction::Account(Action::NewEndpoint))],
                )
                .record_group(group)
                .user_data(),
            );
        }
    }
    rows
}

/// A dialog's record name, title, list lines, text and buttons.
type DialogWords = (&'static str, &'static str, Vec<String>, String, Vec<(&'static str, Action)>);

/// The dialog's first control id in the record (clear of the page's rows and options).
const DIALOG_FIRST_ID: u32 = 95_000;
/// The most a dialog is wide, and its space to the panel's edges.
const DIALOG_WIDTH: f32 = 440.0;

/// The consent dialog's lines: what is said in bold, then the rest.
const CONSENT: [(&str, &str); 4] = [
    (
        "Ask and the help panel",
        " will send your questions to OpenAI through your ChatGPT plan, with secrets masked first.",
    ),
    (
        "Only those two.",
        " Coding agents in your panes, boltty mcp and the socket API never get the sign-in or a way to use it.",
    ),
    (
        "What OpenAI tells Boltty:",
        " your name and email. Boltty shows the email on its card and does not read your ChatGPT conversations.",
    ),
    (
        "Kept here.",
        " The sign-in is stored in this computer's keyring. It works for Plus and Pro plans, at no charge in Boltty. \
         You can sign out at any time.",
    ),
];

/// The sign-in dialog over the Settings panel, when one is open: its words, its buttons (the first has the keyboard
/// as it opens), and its landmark `account-dialog`.
#[allow(clippy::too_many_arguments)]
pub fn dialog(
    page: &mut AccountsPage,
    kit: &crate::controls::Kit,
    colors: &boltty_state::themes::Colors,
    host: &crate::settings::Host,
    faults: crate::control_record::Faults,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> Option<gpui::AnyElement> {
    use gpui::{FontWeight, InteractiveElement, IntoElement, ParentElement, Styled, div, px};

    use crate::{
        control_look::paint,
        controls::{Control, Group, Kind},
        settings::{Request, SCREEN},
        tokens as t,
    };

    let shown = page.dialog.clone()?;
    let (which, title, lines, text, buttons): DialogWords = match &shown {
        Dialog::Consent => (
            "consent",
            "Use your ChatGPT plan in Boltty?",
            CONSENT.iter().map(|(bold, rest)| format!("{bold}{rest}")).collect(),
            String::new(),
            vec![("Cancel", Action::DialogClose), ("Open browser to sign in", Action::OpenBrowser)],
        ),
        Dialog::Waiting(_) => (
            "waiting",
            "Finish signing in in your browser",
            Vec::new(),
            "Waiting for ChatGPT\u{2026} Boltty listens on this computer only (127.0.0.1) until you sign in or cancel."
                .to_owned(),
            vec![("Cancel", Action::DialogClose), ("Copy link", Action::CopyLink), ("Open again", Action::OpenAgain)],
        ),
        Dialog::Failed(why) => (
            "failed",
            "ChatGPT sign-in did not finish",
            Vec::new(),
            why.clone(),
            vec![("Close", Action::DialogClose), ("Try again", Action::OpenBrowser)],
        ),
    };
    while page.dialog_focus.len() < buttons.len() {
        page.dialog_focus.push(cx.focus_handle());
    }
    // The first button (Cancel or Close) has the keyboard as the dialog opens; the planted `consent-default-open`
    // gives it to Open browser instead.
    if std::mem::take(&mut page.focus_dialog) {
        let first = usize::from(faults.is("consent-default-open") && which == "consent");
        window.focus(&page.dialog_focus[first], cx);
    }
    let focused = buttons
        .iter()
        .zip(&page.dialog_focus)
        .find(|(_, handle)| handle.is_focused(window))
        .map_or("", |((label, _), _)| *label);
    let mut fields = serde_json::Map::new();
    fields.insert("which".into(), json!(which));
    fields.insert("title".into(), json!(title));
    fields.insert("lines".into(), json!(lines));
    fields.insert("text".into(), json!(text));
    fields.insert("focus".into(), json!(focused));
    fields.insert("images".into(), json!(0));
    let mut tray = div().flex().flex_none().justify_end().gap(px(t::SPACE_8)).mt(px(t::SPACE_16));
    for (place, (label, action)) in buttons.iter().enumerate() {
        let host = std::rc::Rc::clone(host);
        let action = *action;
        let mut button = Control::new(Kind::ButtonSmall, DIALOG_FIRST_ID + place as u32, *label)
            .group(Group::horizontal("account-dialog"))
            .focus(page.dialog_focus[place].clone())
            .on_click(move |window, cx| host(Request::Button(ButtonAction::Account(action)), window, cx));
        if action.primary() {
            button = button.primary();
        }
        tray = tray.child(kit.build(SCREEN, button, window, cx));
    }
    let body = div()
        .flex()
        .flex_col()
        .gap(px(t::SPACE_8))
        .text_size(px(t::TEXT_DESCRIPTION))
        .text_color(paint(colors.muted_foreground, 1.0))
        .children(CONSENT.iter().filter(|_| which == "consent").map(|(bold, rest)| {
            div()
                .child(div().font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM))).text_color(paint(colors.foreground, 1.0)).child(*bold))
                .child(*rest)
        }))
        .children((!text.is_empty()).then(|| div().child(text.clone())));
    let width = if faults.is("dialog-wider-than-window") { 900.0 } else { DIALOG_WIDTH };
    let card = div()
        .relative()
        .flex()
        .flex_col()
        .w(px(width));
    // A narrow panel shrinks the dialog to fit (the planted `dialog-wider-than-window` does not).
    let card = if faults.is("dialog-wider-than-window") { card } else { card.max_w_full() };
    let card = card
        .p(px(t::SPACE_16))
        .rounded(px(t::SETTINGS_PANEL_RADIUS))
        .bg(paint(colors.card, 1.0))
        .border_1()
        .border_color(paint(colors.border, 1.0))
        .child(
            div()
                .text_size(px(t::TEXT_TITLE))
                .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                .text_color(paint(colors.foreground, 1.0))
                .mb(px(t::SPACE_8))
                .child(title),
        )
        .child(body)
        .child(tray)
        .child(kit.record().landmark_with_fields("account-dialog", 0, fields))
        // While the control record is on, the address the browser would have been sent to.
        .children(page.signin_url.clone().map(|url| {
            let mut fields = serde_json::Map::new();
            fields.insert("url".into(), json!(url));
            kit.record().landmark_with_fields("signin-url", 0, fields)
        }));
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(t::SPACE_16))
            .bg(paint([0, 0, 0, 255], 0.3))
            .occlude()
            .child(card)
            .into_any_element(),
    )
}
