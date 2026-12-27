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
    field_paste::SECRET,
    line_field::LineField,
    prompt_stack::{self, Mode},
};
use serde_json::{Map, Value, json};

use crate::{
    settings::{ButtonAction, Dot, PageContext, Row, text},
    text_field::{Look, Tell, TextField, Told},
};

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
/// The most models Boltty's lists hold: each has a context window, a prompt and its mode under these keys, by its place
/// in `ai_models`. (Fixed names, since a field's key is a static string.)
pub const MODEL_WINDOW_FIELDS: [&str; 32] = [
    "ai_model_window.0",
    "ai_model_window.1",
    "ai_model_window.2",
    "ai_model_window.3",
    "ai_model_window.4",
    "ai_model_window.5",
    "ai_model_window.6",
    "ai_model_window.7",
    "ai_model_window.8",
    "ai_model_window.9",
    "ai_model_window.10",
    "ai_model_window.11",
    "ai_model_window.12",
    "ai_model_window.13",
    "ai_model_window.14",
    "ai_model_window.15",
    "ai_model_window.16",
    "ai_model_window.17",
    "ai_model_window.18",
    "ai_model_window.19",
    "ai_model_window.20",
    "ai_model_window.21",
    "ai_model_window.22",
    "ai_model_window.23",
    "ai_model_window.24",
    "ai_model_window.25",
    "ai_model_window.26",
    "ai_model_window.27",
    "ai_model_window.28",
    "ai_model_window.29",
    "ai_model_window.30",
    "ai_model_window.31",
];
pub const MODEL_PROMPT_FIELDS: [&str; 32] = [
    "ai_model_prompt.0",
    "ai_model_prompt.1",
    "ai_model_prompt.2",
    "ai_model_prompt.3",
    "ai_model_prompt.4",
    "ai_model_prompt.5",
    "ai_model_prompt.6",
    "ai_model_prompt.7",
    "ai_model_prompt.8",
    "ai_model_prompt.9",
    "ai_model_prompt.10",
    "ai_model_prompt.11",
    "ai_model_prompt.12",
    "ai_model_prompt.13",
    "ai_model_prompt.14",
    "ai_model_prompt.15",
    "ai_model_prompt.16",
    "ai_model_prompt.17",
    "ai_model_prompt.18",
    "ai_model_prompt.19",
    "ai_model_prompt.20",
    "ai_model_prompt.21",
    "ai_model_prompt.22",
    "ai_model_prompt.23",
    "ai_model_prompt.24",
    "ai_model_prompt.25",
    "ai_model_prompt.26",
    "ai_model_prompt.27",
    "ai_model_prompt.28",
    "ai_model_prompt.29",
    "ai_model_prompt.30",
    "ai_model_prompt.31",
];
pub const MODEL_MODE_FIELDS: [&str; 32] = [
    "ai_model_prompt_mode.0",
    "ai_model_prompt_mode.1",
    "ai_model_prompt_mode.2",
    "ai_model_prompt_mode.3",
    "ai_model_prompt_mode.4",
    "ai_model_prompt_mode.5",
    "ai_model_prompt_mode.6",
    "ai_model_prompt_mode.7",
    "ai_model_prompt_mode.8",
    "ai_model_prompt_mode.9",
    "ai_model_prompt_mode.10",
    "ai_model_prompt_mode.11",
    "ai_model_prompt_mode.12",
    "ai_model_prompt_mode.13",
    "ai_model_prompt_mode.14",
    "ai_model_prompt_mode.15",
    "ai_model_prompt_mode.16",
    "ai_model_prompt_mode.17",
    "ai_model_prompt_mode.18",
    "ai_model_prompt_mode.19",
    "ai_model_prompt_mode.20",
    "ai_model_prompt_mode.21",
    "ai_model_prompt_mode.22",
    "ai_model_prompt_mode.23",
    "ai_model_prompt_mode.24",
    "ai_model_prompt_mode.25",
    "ai_model_prompt_mode.26",
    "ai_model_prompt_mode.27",
    "ai_model_prompt_mode.28",
    "ai_model_prompt_mode.29",
    "ai_model_prompt_mode.30",
    "ai_model_prompt_mode.31",
];
/// A provider card's prompt and mode, by the card's place in [`CARDS`] (the local endpoints' included).
pub const PROVIDER_PROMPT_FIELDS: [&str; 5] = [
    "ai_provider_prompt.anthropic",
    "ai_provider_prompt.openai",
    "ai_provider_prompt.xai",
    "ai_provider_prompt.google",
    "ai_provider_prompt.local",
];
pub const PROVIDER_MODE_FIELDS: [&str; 5] = [
    "ai_provider_prompt_mode.anthropic",
    "ai_provider_prompt_mode.openai",
    "ai_provider_prompt_mode.xai",
    "ai_provider_prompt_mode.google",
    "ai_provider_prompt_mode.local",
];
/// The context window a model has when the user set none and the provider reported none: for an API or sign-in model,
/// and for a local one.
pub const WINDOW_DEFAULT: u64 = 256_000;
pub const WINDOW_LOCAL: u64 = 32_768;
/// The cards in the page's order: the four providers, then the local endpoints.
pub const CARDS: [&str; 5] = ["anthropic", "openai", "xai", "google", "local"];
/// The local endpoints' card id.
pub const LOCAL: &str = "local";

const PAGE_NOTE: &str = "Opening this page sends nothing. A key is tried only when you press Test.";
const KEYRING_NOTICE: &str = "No system keyring was found. Cloud keys and the Anthropic, ChatGPT and xAI sign-ins need \
     one, so they are off. Local models work without it.";
/// The notice as it read when only ChatGPT signed in, for the planted fault `keyring-notice-chatgpt-only`.
const KEYRING_NOTICE_CHATGPT_ONLY: &str =
    "No system keyring was found. Cloud keys and the ChatGPT sign-in need one, so they are off. Local models work without it.";
const STORED: &str = "In the system keyring. Boltty cannot show it again.";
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
    /// "Sign in" on an Anthropic or xAI card: the consent dialog of that provider.
    SignIn(&'static str),
    /// The Anthropic waiting dialog's "Use this code": the pasted code or address goes to the server.
    UseCode,
    /// The xAI dialog's "Copy code" and "Open page".
    CopyCode,
    OpenPage,
    /// Sign out on a provider's row: asks first.
    AskSignOutOf(&'static str),
    /// A model's "Prompt" button: opens or closes its prompt box, by the model's place in the lists.
    ModelPrompt(usize),
    /// Preview of the prompt a model gets (the place in the lists), a provider's models get, or Ask's or the panel's.
    PreviewModel(usize),
    PreviewProvider(&'static str),
    PreviewGlobal,
    PreviewAsk,
    PreviewPanel,
    /// The preview dialog's switch between Ask's text and the help panel's: whether it is the panel's.
    PreviewFor(bool),
    /// The preview dialog's Close.
    ClosePreview,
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
            Action::ChatGpt | Action::SignIn(_) | Action::SaveKey(_) | Action::AddEndpoint | Action::SaveToken(_)
                | Action::Kind(_, true)
                | Action::OpenBrowser
                | Action::UseCode
                | Action::OpenPage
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
    /// "Use your ChatGPT plan in Boltty?" (or Claude plan, or xAI account): the provider's id.
    Consent(&'static str),
    /// "Finish signing in in your browser", with the provider and the address the browser was sent to.
    Waiting(&'static str, String),
    /// xAI's "Enter this code at xAI": the code, and the page it is entered at (the one with the code in it when xAI
    /// gave one).
    Device { code: String, page: String },
    /// "<Provider> sign-in did not finish", and why.
    Failed(&'static str, String),
}

impl Dialog {
    /// The provider the dialog is about.
    pub fn provider(&self) -> &'static str {
        match self {
            Dialog::Consent(id) | Dialog::Waiting(id, _) | Dialog::Failed(id, _) => id,
            Dialog::Device { .. } => "xai",
        }
    }
}

/// The ChatGPT sign-in as the session server last said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Plan {
    #[default]
    None,
    SignedIn(String),
    Ended(String),
    /// xAI answered 403 to a request made with the sign-in: its words (the sign-in is kept, to sign out of).
    Refused(String),
}

/// What the prompt preview shows the prompt of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    /// A model's: its place in the lists.
    Model(usize),
    /// A provider's, with the first of its models in the lists (or none).
    Provider(&'static str),
    /// The global prompt, Ask's or the help panel's, with the model that feature uses.
    Global,
    Ask,
    Panel,
}

impl AccountsPage {
    /// A provider's sign-in as last said.
    pub fn plan_of(&self, id: &str) -> &Plan {
        static NONE: Plan = Plan::None;
        self.plans.get(id).unwrap_or(&NONE)
    }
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
    /// What the last rejected entry in a field said, by the field's key, until that field takes a good one.
    pub row_errors: HashMap<&'static str, String>,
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
    /// Each model's context window as the server last said (`ai_windows`), by full name: tokens, where the number
    /// came from (`user`, `detected` or `default`) and the provider that reported it.
    pub windows: HashMap<String, (u64, String, String)>,
    /// Each provider's sign-in as the session server last said (ChatGPT's is `openai`).
    pub plans: HashMap<&'static str, Plan>,
    /// The sign-out question is open, for this provider.
    pub confirm_sign_out: bool,
    pub sign_out_provider: &'static str,
    /// The pasted code or address of an Anthropic sign-in, its focus, and whether Enter asked for it to be used.
    pub paste_focus: Option<gpui::FocusHandle>,
    /// The code or address pasted there.
    pub paste_line: TextField,
    pub submit_paste: bool,
    pub paste_error: Option<String>,
    /// The models whose prompt box is open, by name.
    pub prompt_open: BTreeSet<String>,
    /// The prompt preview shown over the page, if any, and the model it is for.
    pub preview: Option<Preview>,
    /// The preview shows the help panel's text rather than Ask's.
    pub preview_panel: bool,
    /// When the window last asked whether the sign-in still stands.
    pub plan_checked: Option<std::time::Instant>,
    /// When a key or token was last saved or removed, by `<owner>@<address>`: a key-status answer asked for before
    /// then is older than what the page knows, and does not overwrite it.
    pub changed_at: HashMap<String, std::time::Instant>,
    /// While the control record is on: the address the browser would have been sent to (`signin-url`).
    pub signin_url: Option<String>,
}

impl AccountsPage {
    /// What was done to the pasted code: a refused paste is the dialog's error, until the text changes.
    pub fn paste_told(&mut self, told: Told) {
        match told {
            Told::Changed => self.paste_error = None,
            Told::Moved => {}
            Told::Refused(why) => self.paste_error = Some(why),
        }
    }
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
            row_errors: HashMap::new(),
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
            windows: HashMap::new(),
            plans: HashMap::new(),
            confirm_sign_out: false,
            sign_out_provider: "openai",
            paste_focus: None,
            paste_line: TextField::new(LineField::new(SECRET)),
            submit_paste: false,
            paste_error: None,
            prompt_open: BTreeSet::new(),
            preview: None,
            preview_panel: false,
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
    // The planted `signin-remote-enabled` does the same for every provider with a sign-in.
    if page.remote.is_some() && accounts::signin_of(card).is_some() && control_fault("signin-remote-enabled") {
        return None;
    }
    // The planted `signin-card-alive-without-keyring` keeps the Anthropic and xAI cards usable with no keyring.
    if !page.keyring && accounts::signin_of(card).is_some() && control_fault("signin-card-alive-without-keyring") {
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

/// A model's full name as the lists show it: the entry's own name when it is on, else the name it would get.
fn shown_name(entry: Option<&AiModel>, owner: &Owner<'_>, id: &str) -> String {
    if let Some(entry) = entry {
        return entry.name.clone();
    }
    match owner {
        Owner::Cloud { provider, .. } => format!("key/{}/{id}", provider.id),
        Owner::SignIn(provider) => format!("signin/{provider}/{id}"),
        Owner::ChatGpt => format!("signin/openai/{id}"),
        Owner::Local(_) => format!("local/{id}"),
    }
}

/// The slot a provider's sign-in model list is kept under (OpenAI's is the ChatGPT plan's, as before).
pub fn signin_slot(card: &str) -> String {
    match accounts::signin_of(card) {
        Some((_, _, url)) if card == "openai" => slot("chatgpt", url),
        Some((_, _, url)) => slot(&format!("signin:{card}"), url),
        None => slot(card, ""),
    }
}

/// The switches of a card's models, with the note above them and the cap's notice when it was reached. Each model that
/// is on has its context window under it, and its prompt (shown by its Prompt button).
fn model_rows(context: &PageContext<'_>, card: &'static str, place: usize, owner: &Owner<'_>, slot_key: &str, enabled: bool) -> Vec<Row> {
    let ai = &context.config.ai;
    let page = context.accounts;
    let models = card_models(ai, page, owner, slot_key);
    if models.is_empty() {
        return Vec::new();
    }
    let group = card_group(card);
    let mut rows = Vec::new();
    // The note and the cap's notice start the card's list once, not again for its second route.
    if place == 0 || card == LOCAL {
        rows.push(Row::buttons("Models", MODELS_NOTE, Vec::new()).record_group(group).user_data());
    }
    if page.cap == Some(card) && place == 0 {
        let mut fields = Map::new();
        fields.insert("provider".into(), json!(card));
        rows.push(note(accounts::MODEL_CAP, "provider-alert", fields));
    }
    for (index, (id, entry)) in models.into_iter().enumerate() {
        let on = entry.is_some();
        let default = entry.is_some_and(|entry| ai.default.as_deref() == Some(entry.name.as_str()));
        let name = shown_name(entry, owner, &id);
        let mut chips = Vec::new();
        if default {
            chips.push("default");
        }
        let mut fields = Map::new();
        fields.insert("provider".into(), json!(card));
        // `model` is the full name (`key/anthropic/claude-sonnet-5-5`); the provider's own id is `id`.
        fields.insert("model".into(), json!(name));
        fields.insert("id".into(), json!(id));
        fields.insert("way".into(), json!(if matches!(owner, Owner::SignIn(_) | Owner::ChatGpt) { "signin" } else { "key" }));
        fields.insert("on".into(), json!(on));
        fields.insert("default".into(), json!(default));
        let slot_own = page.keys.get(slot_key).is_some_and(|key| entry.is_some_and(|entry| key.own.contains(&entry.name)));
        fields.insert("own".into(), json!(slot_own));
        let mut row = Row::switch("", name.clone(), chips.join(" \u{b7} "), on)
            .record_group(group)
            .landmark("provider-model-row", (place * 64 + index) as u32, fields)
            .user_data();
        row.action = Some(ButtonAction::Account(Action::Model(card, place, index)));
        row.control_label = Some(format!("{name} in Boltty's model lists").into());
        row.enabled = enabled;
        rows.push(row);
        if let Some(entry) = entry
            && let Some(at) = ai.models.iter().position(|model| model.name == entry.name)
            && at < MODEL_WINDOW_FIELDS.len()
        {
            // The planted `window-row-missing` leaves a local model without its context window row.
            if !(entry.kind == boltty_state::ai_config::Kind::Local && context.faults.is("window-row-missing")) {
                rows.extend(window_row(context, at, entry, group));
            }
            rows.extend(model_prompt_rows(context, at, entry, group));
        }
    }
    rows
}

/// A model entry's context window row: the number in force, where it came from, and Reset when the user set it.
fn window_row(context: &PageContext<'_>, at: usize, entry: &AiModel, group: &'static str) -> Vec<Row> {
    let ai = &context.config.ai;
    let local = entry.kind == boltty_state::ai_config::Kind::Local;
    let default = if local { WINDOW_LOCAL } else { WINDOW_DEFAULT };
    let (tokens, source, word) = match (entry.context_window, context.accounts.windows.get(&entry.name)) {
        (Some(set), _) => (u64::from(set), "set by you".to_owned(), "user"),
        (None, Some((tokens, source, provider))) if source == "detected" => {
            (*tokens, format!("detected from {provider}"), "detected")
        }
        (None, _) if local => (default, "default for local models: the server did not report one".to_owned(), "default"),
        (None, _) => (default, "default: the provider did not report one".to_owned(), "default"),
    };
    let models = ai.models.clone();
    let reset = {
        let mut models = models.clone();
        models[at].context_window = None;
        vec![models_write(&models)]
    };
    let error = context.accounts.row_errors.get(MODEL_WINDOW_FIELDS[at]).cloned().unwrap_or_default();
    let row = Row::field(
        MODEL_WINDOW_FIELDS[at],
        "Context window",
        if error.is_empty() { format!("Tokens \u{b7} {source}") } else { error.clone() },
        group_number(tokens),
        window_text,
    )
    .own_reset(entry.context_window.is_some(), group_number(default), reset)
    .writes(move |value| {
        let mut models = models.clone();
        models[at].context_window = value.as_u64().and_then(|tokens| u32::try_from(tokens).ok());
        vec![models_write(&models)]
    })
    .record_group(group)
    .user_data();
    let mut row = row;
    row.field_width = Some(160.0);
    row.control_label = Some(format!("Context window of {}, in tokens", entry.name).into());
    let mut fields = Map::new();
    fields.insert("model".into(), json!(entry.name));
    fields.insert("value".into(), json!(tokens));
    // The planted `window-source-wrong` says a detected value was set by the person.
    let word = if word == "detected" && context.faults.is("window-source-wrong") { "user" } else { word };
    fields.insert("source".into(), json!(word));
    fields.insert("error".into(), json!(error));
    vec![row.landmark("model-window-row", at as u32, fields)]
}

/// The models list as the config file holds it, for a write.
pub fn models_write(models: &[AiModel]) -> (&'static str, Option<Value>) {
    ("ai_models", Some(Value::Array(models.iter().map(AiModel::to_json).collect())))
}

/// A number with commas between its thousands (`256,000`).
pub fn group_number(number: u64) -> String {
    crate::settings::group_digits(number as usize)
}

/// A context window as typed: a whole number of tokens from 4,096 to 10,000,000, commas and spaces allowed.
pub fn window_text(typed: &str) -> Result<Value, String> {
    let bare: String = typed.chars().filter(|c| !matches!(c, ',' | ' ' | '\u{a0}' | '_')).collect();
    // The planted `field-accepts-bad` takes 4,095 and `field-rejects-edge` refuses 4,096.
    let least = if control_fault("field-accepts-bad") {
        boltty_state::ai_config::WINDOW_LEAST - 1
    } else if control_fault("field-rejects-edge") {
        boltty_state::ai_config::WINDOW_LEAST + 1
    } else {
        boltty_state::ai_config::WINDOW_LEAST
    };
    match bare.parse::<u64>() {
        Ok(tokens) if (least..=boltty_state::ai_config::WINDOW_MOST).contains(&tokens) => Ok(json!(tokens)),
        _ => Err("A whole number of tokens from 4,096 to 10,000,000, for example 200,000.".to_owned()),
    }
}

/// A prompt as typed: at most 4,000 characters, line breaks allowed, no other control character.
pub fn prompt_text(typed: &str) -> Result<Value, String> {
    prompt_stack::check_text("Prompt", typed)?;
    Ok(json!(typed))
}

/// What a prompt box writes for its text and its mode.
pub type PromptApply = std::rc::Rc<dyn Fn(Option<String>, Mode) -> Vec<(&'static str, Option<Value>)>>;

/// One prompt: its text area, its Add to or Replace, its count (the area draws it), Preview and Reset.
pub struct PromptBox {
    pub key: &'static str,
    /// None for Boltty's default prompt, which has no mode.
    pub mode_key: Option<&'static str>,
    pub label: String,
    pub description: String,
    pub text: String,
    pub mode: Mode,
    pub group: &'static str,
    /// The words of the Reset button's tip: "Reset" or "Reset to default".
    pub apply: PromptApply,
    pub preview: Option<Action>,
    /// What the area holds when nothing is changed from Boltty's own (only the default prompt has one).
    pub default: Option<String>,
    /// Reset page to defaults takes this prompt too, listing it by this name (the default and global prompts, which
    /// are settings with defaults of their own; the other levels are the user's data and are left alone).
    pub page_name: Option<&'static str>,
}

/// What an empty prompt box says goes there.
const PROMPT_PLACEHOLDER: &str =
    "Instructions for the model, such as how short its answers should be or which tools you use.";

/// The rows of a prompt box.
pub fn prompt_rows(prompt: PromptBox) -> Vec<Row> {
    let PromptBox { key, mode_key, label, description, text, mode, group, apply, preview, default, page_name } = prompt;
    let changed = match &default {
        Some(default) => &text != default,
        None => !text.is_empty() || mode == Mode::Replace,
    };
    let reset = apply(None, Mode::Add);
    let write_text = {
        let apply = std::rc::Rc::clone(&apply);
        move |value: &Value| {
            let text = value.as_str().map(str::to_owned).filter(|text| !text.is_empty());
            apply(text, mode)
        }
    };
    let mut area = Row::field(key, label, description, text.clone(), prompt_text)
        .text_area(prompt_stack::PROMPT_MAX)
        .own_reset(changed, default.map_or_else(|| "empty".to_owned(), |_| "Boltty's own text".to_owned()), reset)
        .writes(write_text)
        .record_group(group)
        .placeholder(PROMPT_PLACEHOLDER)
        .user_data();
    if let Some(name) = page_name {
        area = area.reset_with_page(name, if text.is_empty() { "empty".to_owned() } else { "changed".to_owned() });
    }
    let mut rows = vec![area];
    if let Some(mode_key) = mode_key {
        let write_mode = {
            let apply = std::rc::Rc::clone(&apply);
            let text = Some(text.clone()).filter(|text| !text.is_empty());
            move |value: &Value| apply(text.clone(), value.as_str().and_then(Mode::named).unwrap_or_default())
        };
        rows.push(
            Row::segments(
                mode_key,
                "How it combines",
                "Add to keeps everything above it. Replace drops Boltty's default prompt and every level above it; the locked part always stays.",
                &[("Add to", json!("add")), ("Replace", json!("replace"))],
                &json!(mode.name()),
            )
            .writes(write_mode)
            .record_group(group)
            .user_data(),
        );
    }
    if let Some(preview) = preview {
        rows.push(
            Row::buttons(
                "Preview the prompt",
                "Exactly the system text Boltty sends, with this level's text in place.",
                vec![("Preview".into(), ButtonAction::Account(preview))],
            )
                .record_group(group)
                .user_data(),
        );
    }
    rows
}

/// A model's Prompt button, and its prompt box when open.
fn model_prompt_rows(context: &PageContext<'_>, at: usize, entry: &AiModel, group: &'static str) -> Vec<Row> {
    let ai = &context.config.ai;
    let open = context.accounts.prompt_open.contains(&entry.name);
    let mut rows = vec![
        Row::buttons(
            "Prompt for this model",
            match entry.prompt.as_deref().map(|text| text.chars().count()).filter(|&count| count > 0) {
                Some(count) if entry.prompt_mode == Some(Mode::Replace) => {
                    format!("Replaces Boltty's default, {} characters", crate::settings::group_digits(count))
                }
                Some(count) => format!("Adds {} characters", crate::settings::group_digits(count)),
                None => "Adds nothing".to_owned(),
            },
            vec![
                (if open { "Hide prompt".into() } else { "Prompt".into() }, ButtonAction::Account(Action::ModelPrompt(at))),
                ("Preview".into(), ButtonAction::Account(Action::PreviewModel(at))),
            ],
        )
        .record_group(group)
        .user_data(),
    ];
    if open && at < MODEL_PROMPT_FIELDS.len() {
        let models = ai.models.clone();
        let apply: PromptApply = std::rc::Rc::new(move |text, mode| {
            let mut models = models.clone();
            models[at].prompt = text;
            models[at].prompt_mode = (mode == Mode::Replace).then_some(mode);
            vec![models_write(&models)]
        });
        let reset_all = context.faults.is("page-reset-clears-prompts");
        let made = prompt_rows(PromptBox {
            key: MODEL_PROMPT_FIELDS[at],
            mode_key: Some(MODEL_MODE_FIELDS[at]),
            label: format!("System prompt for {}", entry.name),
            description: "Added for this model only.".into(),
            text: entry.prompt.clone().unwrap_or_default(),
            mode: entry.prompt_mode.unwrap_or_default(),
            group,
            apply,
            preview: None,
            default: None,
            page_name: None,
        });
        rows.extend(with_page_reset(made, reset_all, MODEL_PROMPT_FIELDS[at]));
    }
    rows
}

/// The planted `page-reset-clears-prompts` makes Reset page to defaults take a model's or provider's own prompt too,
/// which it must leave alone (they are the user's data).
fn with_page_reset(rows: Vec<Row>, planted: bool, name: &'static str) -> Vec<Row> {
    if !planted {
        return rows;
    }
    rows.into_iter().map(|row| if row.own_reset.is_some() { row.reset_with_page(name, "") } else { row }).collect()
}

/// A provider card's own prompt, under its models.
fn provider_prompt_rows(context: &PageContext<'_>, card: &'static str) -> Vec<Row> {
    let ai = &context.config.ai;
    let Some(place) = CARDS.iter().position(|known| *known == card) else { return Vec::new() };
    let level = ai.provider_prompt(card);
    let name = accounts::provider(card).map_or(accounts::LOCAL_NAME, |provider| provider.name);
    let id = card;
    let prompts = ai.provider_prompts.clone();
    let apply: PromptApply = std::rc::Rc::new(move |text, mode| {
        let mut prompts = prompts.clone();
        prompts.retain(|(known, _)| known != id);
        if text.is_some() || mode == Mode::Replace {
            prompts.push((id.to_owned(), prompt_stack::Level { text, mode }));
        }
        vec![(
            "ai_provider_prompts",
            (!prompts.is_empty()).then(|| boltty_state::ai_config::provider_prompts_json(&prompts)),
        )]
    });
    let made = prompt_rows(PromptBox {
        key: PROVIDER_PROMPT_FIELDS[place],
        mode_key: Some(PROVIDER_MODE_FIELDS[place]),
        label: format!("System prompt for {name}"),
        description: format!("Added for every {name} model that answers Ask or the help panel."),
        text: level.text.unwrap_or_default(),
        mode: level.mode,
        group: card_group(card),
        apply,
        preview: Some(Action::PreviewProvider(card)),
        default: None,
        page_name: None,
    });
    with_page_reset(made, context.faults.is("page-reset-clears-prompts"), PROVIDER_PROMPT_FIELDS[place.min(PROVIDER_PROMPT_FIELDS.len() - 1)])
}

/// A cloud provider's state text and dot.
fn cloud_state(page: &AccountsPage, provider: &Provider, url: &str, listed: usize) -> (Dot, String) {
    if let Some(why) = dead(page, provider.id) {
        return (Dot::Grey, why.to_owned());
    }
    let key = page.keys.get(&slot(provider.id, url));
    let stored = key.is_some_and(|key| key.stored || !key.own.is_empty());
    if accounts::signin_of(provider.id).is_some() {
        match page.plan_of(provider.id) {
            Plan::SignedIn(email) if email.is_empty() => return (Dot::Green, "Signed in".to_owned()),
            Plan::SignedIn(email) => return (Dot::Green, format!("Signed in \u{b7} {email}")),
            Plan::Ended(_) => return (Dot::Yellow, "Sign-in ended".to_owned()),
            Plan::Refused(_) => return (Dot::Red, "Sign-in refused (403)".to_owned()),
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
        let notice = if control_fault("keyring-notice-chatgpt-only") {
            KEYRING_NOTICE_CHATGPT_ONLY
        } else {
            KEYRING_NOTICE
        };
        rows.push(note(notice, "keyring-notice", Map::new()));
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
pub(super) fn control_fault(name: &str) -> bool {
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
            parts.extend(row.field_buttons.iter().map(|(label, _)| label.to_string()));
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
        } else if let Some(label) = toggle_label(open, state.1 == "Not set up", faults.is("card-hide-button")) {
            buttons.push((label.into(), Action::Toggle(card)));
        }
    }
    let mut body = Vec::new();
    if open {
        let group = card_group(card);
        if card == "openai" {
            body.extend(chatgpt_rows(context));
        } else if accounts::signin_of(card).is_some() {
            body.extend(oauth_rows(context, card));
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
        // A provider with a sign-in lists each model again for it, as its own row with its own switch.
        if accounts::signin_of(card).is_some() {
            let listed_in = matches!(page.plan_of(card), Plan::SignedIn(_))
                || context.config.ai.models.iter().any(|entry| Owner::SignIn(card_static(card)).owns(entry));
            if listed_in && !context.faults.is("model-rows-merged") {
                body.extend(model_rows(context, card, 1, &Owner::SignIn(card_static(card)), &signin_slot(card), true));
            }
        }
        body.extend(provider_prompt_rows(context, card));
    }
    let mut text_rows = Vec::new();
    let head = header(card, provider.name, provider.sub, state.clone(), buttons.clone(), open, dead, String::new());
    text_rows.push(head);
    let mut all = text_rows;
    all.extend(body);
    let text = format!("{} {}", words(&all), state.1);
    let mut first = header(card, provider.name, provider.sub, state, buttons, open, dead, text);
    first.enabled = dead.is_none();
    all[0] = with_fold(first, card, provider.name, open, dead.is_none() && !faults.is("card-hide-button"));
    all
}

/// The header's button that opens and closes a card: Set up or Manage while it is folded, none while it is open
/// (the fold chevron closes it). The planted `card-hide-button` brings back the "Hide" an open card had in 2.3.0.
fn toggle_label(open: bool, not_set_up: bool, hide_button: bool) -> Option<&'static str> {
    if open {
        hide_button.then_some("Hide")
    } else if not_set_up {
        Some("Set up")
    } else {
        Some("Manage")
    }
}

/// A card header with its fold chevron at the right end, "Fold <name>" while the card is open and "Unfold <name>"
/// while it is folded, as the side tabs' headers fold; none on a card that cannot open (`shown` false).
fn with_fold(header: Row, card: &'static str, name: &str, open: bool, shown: bool) -> Row {
    if !shown {
        return header;
    }
    let label = if open { format!("Fold {name}") } else { format!("Unfold {name}") };
    header.chevron(label, open, ButtonAction::Account(Action::Toggle(card)))
}

/// The card's id as a static string (the cards are the page's fixed ones).
pub fn card_static(card: &str) -> &'static str {
    CARDS.iter().find(|known| **known == card).copied().unwrap_or(LOCAL)
}

/// The question that opens when Remove is pressed on a key: what leaves Boltty's lists with it.
fn remove_question(ai: &AiConfig, provider: &Provider, url: &str) -> String {
    let rows = accounts::remove_provider_rows(ai, provider, url);
    if rows.is_empty() {
        return "Remove the key from the keyring?".to_owned();
    }
    format!("Remove the key from the keyring? These rows leave Boltty's lists: {}.", rows.join(", "))
}

/// The sign-in row of an Anthropic or xAI card: the offer, the signed-in account with Sign out and its question, a
/// sign-in that ended, or one the provider does not accept.
fn oauth_rows(context: &PageContext<'_>, id: &'static str) -> Vec<Row> {
    let page = context.accounts;
    let ai = &context.config.ai;
    let group = card_group(id);
    let provider_name = accounts::provider(id).map_or(id, |provider| provider.name);
    // The sign-in is named for the plan: Claude, not the company.
    let name = if id == "anthropic" { "Claude" } else { provider_name };
    let (what, how) = if id == "anthropic" {
        ("your Claude plan", "You sign in in your browser")
    } else {
        ("your xAI account", "You sign in with a code you enter on xAI's page")
    };
    let mut fields = Map::new();
    fields.insert("provider".into(), json!(id));
    if page.confirm_sign_out && page.sign_out_provider == id {
        let leaving = accounts::sign_out_rows(ai, id);
        let mut question = format!(
            "Sign out? Boltty forgets the sign-in on this computer. To end it at {provider_name} too, disconnect Boltty \
             in your {provider_name} account."
        );
        if !leaving.is_empty() {
            question.push_str(&format!(" These rows leave Boltty's lists: {}.", leaving.join(", ")));
        }
        let mut confirm = Map::new();
        confirm.insert("provider".into(), json!(id));
        confirm.insert("text".into(), json!(question));
        confirm.insert("focus".into(), json!("Keep it"));
        confirm.insert("removes".into(), json!(leaving));
        return vec![
            Row::buttons(
                format!("Signed in with {name}"),
                question,
                vec![
                    ("Sign out".into(), ButtonAction::Account(Action::SignOut)),
                    ("Keep it".into(), ButtonAction::Account(Action::KeepSignIn)),
                ],
            )
            .record_group(group)
            .landmark("provider-confirm", 0, confirm)
            .user_data(),
        ];
    }
    let (title, text, buttons): (String, String, Vec<(&str, Action)>) = match page.plan_of(id) {
        Plan::SignedIn(email) => (
            format!("Signed in with {name}"),
            if email.is_empty() {
                "For Ask and the help panel only.".to_owned()
            } else {
                format!("{email}. For Ask and the help panel only.")
            },
            vec![("Sign out", Action::AskSignOutOf(id))],
        ),
        Plan::Ended(_) => (
            "Sign-in ended".to_owned(),
            format!("{provider_name} no longer accepts this sign-in. Sign in again, or choose another model."),
            vec![("Sign in again", Action::SignIn(id)), ("Sign out", Action::AskSignOutOf(id))],
        ),
        Plan::Refused(why) => (
            format!("{provider_name} did not accept this account"),
            why.clone(),
            vec![("Sign out", Action::AskSignOutOf(id))],
        ),
        Plan::None => (
            format!("Sign in with {name}"),
            format!(
                "Use {what} for Ask and the help panel. {how}; the sign-in is kept in your system keyring."
            ),
            vec![("Sign in", Action::SignIn(id))],
        ),
    };
    fields.insert("title".into(), json!(title));
    fields.insert("text".into(), json!(text));
    vec![
        Row::buttons(
            title,
            text,
            buttons.into_iter().map(|(label, action)| (label.into(), ButtonAction::Account(action))).collect(),
        )
        .record_group(group)
        .landmark("signin-row", if id == "anthropic" { 0 } else { 1 }, fields)
        .user_data(),
    ]
}

/// The ChatGPT sign-in's row on OpenAI's card: the offer, the signed-in account (with Sign out and its question),
/// or a sign-in that ended.
fn chatgpt_rows(context: &PageContext<'_>) -> Vec<Row> {
    let page = context.accounts;
    let group = card_group("openai");
    let note_text = "A ChatGPT sign-in can use only OpenAI's Responses API, so \u{201c}Most tokens asked for\u{201d} and \
         temperature do not apply to its models.";
    let mut fields = Map::new();
    let row = match page.plan_of("openai") {
        Plan::None | Plan::Refused(_) => {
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
                confirm.insert("removes".into(), json!(accounts::sign_out_rows(&context.config.ai, "openai")));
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
        let question = remove_question(&context.config.ai, provider, url);
        let mut fields = Map::new();
        fields.insert("provider".into(), json!(card));
        fields.insert("text".into(), json!(question));
        fields.insert("removes".into(), json!(accounts::remove_provider_rows(&context.config.ai, provider, url)));
        fields.insert(
            "focus".into(),
            json!(if context.faults.is("remove-focus-on-remove") { "Remove key" } else { "Keep it" }),
        );
        return vec![
            Row::buttons(
                "API key",
                question,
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
        // The planted `key-field-beside-text`: the field beside its words, with its buttons on a row of their own.
        if context.faults.is("key-field-beside-text") {
            return vec![
                field,
                Row::buttons("Store the key", "The key goes to your system keyring, not to the config file.", buttons)
                    .record_group(group)
                    .user_data(),
            ];
        }
        // The field sits under its words, with Show and Save key at its end.
        return vec![field.field_buttons(buttons)];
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
    let hide_button = context.faults.is("card-hide-button");
    if dead.is_none()
        && let Some(label) = toggle_label(open, count == 0, hide_button)
    {
        buttons.push((label.to_owned(), Action::Toggle(LOCAL)));
    }
    let mut body = Vec::new();
    if open {
        body.extend(endpoint_rows(context));
        body.extend(provider_prompt_rows(context, LOCAL));
    }
    let head = header(LOCAL, accounts::LOCAL_NAME, accounts::LOCAL_SUB, state.clone(), buttons.clone(), open, dead, String::new());
    let mut all = vec![head];
    all.extend(body);
    let text = format!("{} {}", words(&all), state.1);
    let mut first = header(LOCAL, accounts::LOCAL_NAME, accounts::LOCAL_SUB, state, buttons, open, dead, text);
    first.enabled = dead.is_none();
    all[0] = with_fold(first, LOCAL, accounts::LOCAL_NAME, open, dead.is_none() && !hide_button);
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
                Row::buttons(
                    "Store the token",
                    "The token goes to your system keyring, not to the config file.",
                    vec![("Save token".into(), ButtonAction::Account(Action::SaveToken(place)))],
                )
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
                    "Add the endpoint",
                    "Boltty reads a model list from the address once you press Test.",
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
                    "Endpoint",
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
type DialogWords = (&'static str, String, Vec<String>, String, Vec<(&'static str, Action)>);

/// The dialog's first control id in the record (clear of the page's rows and options).
const DIALOG_FIRST_ID: u32 = 95_000;
/// The paste field's control id, after the buttons'.
const PASTE_ID: u32 = 95_050;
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

/// The consent dialog's lines for a provider: bold words, then the rest.
fn consent_lines(id: &str) -> Vec<(String, String)> {
    if id == "openai" {
        return CONSENT.iter().map(|(bold, rest)| ((*bold).to_owned(), (*rest).to_owned())).collect();
    }
    let name = accounts::provider(id).map_or(id, |provider| provider.name);
    let mut lines = vec![
        (
            "Ask and the help panel".to_owned(),
            format!(" will send your questions to {name} through your plan, with secrets masked first."),
        ),
        (
            "Boltty signs you in itself.".to_owned(),
            format!(
                " {}. Boltty never sees your password. The tokens are kept in this computer's keyring.",
                if id == "xai" { "It shows a code and xAI's page, and you approve there" } else { "It opens your browser at claude.ai" }
            ),
        ),
    ];
    if id == "anthropic" {
        lines.push((
            "What Anthropic requires.".to_owned(),
            " Requests made with a plan sign-in carry Claude Code's identity headers and start with a fixed system line. Boltty sends them.".to_owned(),
        ));
    }
    lines.push((
        "Only those two.".to_owned(),
        " Coding agents in your panes, boltty mcp and the socket API never get the sign-in or a way to use it, and Boltty changes nothing about them.".to_owned(),
    ));
    lines.push(("Your plan's limits count.".to_owned(), " You can sign out at any time.".to_owned()));
    lines
}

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
    let name_of = |id: &str| accounts::provider(id).map_or("ChatGPT", |provider| provider.name);
    let (which, title, lines, text, buttons): DialogWords = match &shown {
        Dialog::Consent(id) => (
            "consent",
            match *id {
                "openai" => "Use your ChatGPT plan in Boltty?".to_owned(),
                "anthropic" => "Use your Claude plan in Boltty?".to_owned(),
                _ => "Use your xAI account in Boltty?".to_owned(),
            },
            consent_lines(id).into_iter().map(|(bold, rest)| format!("{bold}{rest}")).collect(),
            String::new(),
            vec![
                ("Cancel", Action::DialogClose),
                (
                    match *id {
                        "xai" => "Get a code",
                        _ => "Open browser to sign in",
                    },
                    Action::OpenBrowser,
                ),
            ],
        ),
        Dialog::Waiting(id, _) => (
            "waiting",
            "Finish signing in in your browser".to_owned(),
            Vec::new(),
            format!(
                "Waiting for {}\u{2026} Boltty listens on this computer only (127.0.0.1) until you sign in or cancel.",
                if *id == "openai" { "ChatGPT" } else { name_of(id) }
            ),
            if *id == "anthropic" {
                vec![
                    ("Cancel", Action::DialogClose),
                    ("Copy link", Action::CopyLink),
                    ("Open again", Action::OpenAgain),
                    ("Continue", Action::UseCode),
                ]
            } else {
                vec![("Cancel", Action::DialogClose), ("Copy link", Action::CopyLink), ("Open again", Action::OpenAgain)]
            },
        ),
        Dialog::Device { page: address, .. } => (
            "device",
            "Enter this code at xAI".to_owned(),
            Vec::new(),
            format!(
                "Open {} (xAI shows the exact address), sign in and enter the code. Nothing is needed on this computer. \
                 Waiting for you to approve at xAI\u{2026} Boltty asks xAI every few seconds, until the code expires.",
                address.split_once("://").map_or(address.as_str(), |(_, rest)| rest)
            ),
            vec![("Cancel", Action::DialogClose), ("Copy code", Action::CopyCode), ("Open the page", Action::OpenPage)],
        ),
        Dialog::Failed(id, why) => (
            "failed",
            format!("{} sign-in did not finish", if *id == "openai" { "ChatGPT" } else { name_of(id) }),
            Vec::new(),
            why.clone(),
            vec![("Close", Action::DialogClose), ("Try again", Action::OpenBrowser)],
        ),
    };
    while page.dialog_focus.len() < buttons.len() {
        page.dialog_focus.push(cx.focus_handle());
    }
    let paste_field = matches!(&shown, Dialog::Waiting("anthropic", _));
    if paste_field && page.paste_focus.is_none() {
        page.paste_focus = Some(cx.focus_handle());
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
    fields.insert("provider".into(), json!(shown.provider()));
    // The alert text of the paste field, else nothing.
    fields.insert("error".into(), json!(page.paste_error.clone().unwrap_or_default()));
    if let Dialog::Device { code, page: address } = &shown {
        fields.insert("code".into(), json!(code));
        fields.insert("address".into(), json!(address));
    }
    let mut tray = div().flex().flex_none().flex_wrap().justify_end().gap(px(t::SPACE_8)).mt(px(t::SPACE_16));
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
    let bold_lines: Vec<(String, String)> = match &shown {
        Dialog::Consent(id) => consent_lines(id),
        _ => Vec::new(),
    };
    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(t::SPACE_8))
        .text_size(px(t::TEXT_DESCRIPTION))
        .text_color(paint(colors.muted_foreground, 1.0))
        .children(bold_lines.into_iter().map(|(bold, rest)| {
            div()
                .child(div().font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM))).text_color(paint(colors.foreground, 1.0)).child(bold))
                .child(rest)
        }));
    // xAI's code, large, before the words about it.
    if let Dialog::Device { code, .. } = &shown {
        body = body.child(
            div()
                .font_family(t::TERMINAL_FONT_FAMILY)
                .text_size(px(t::TEXT_TITLE * 1.6))
                .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                .text_color(paint(colors.foreground, 1.0))
                .child(code.clone()),
        );
    }
    body = body.children((!text.is_empty()).then(|| div().child(text.clone())));
    // Anthropic's paste field, for a browser on another computer.
    if paste_field && let Some(handle) = page.paste_focus.clone() {
        let click_handle = handle.clone();
        let look = Look {
            caret: (t::hairline(window.scale_factor()), t::CARET_HEIGHT),
            ..Look::new("signin", SCREEN, Some(PASTE_ID), colors, kit.record())
        }
        .typed_with(Some(handle.clone()));
        let told_host = std::rc::Rc::clone(host);
        let tell: Tell = std::rc::Rc::new(move |told, window, cx| told_host(Request::Pasted(told), window, cx));
        let field = Control::new(Kind::Field, PASTE_ID, "Paste the code or the address you land on").focus(handle);
        let field = page
            .paste_line
            .clone()
            .into_control(field, look, tell)
            .group(Group::horizontal("account-dialog"))
            .on_click(move |window, cx| window.focus(&click_handle, cx));
        body = body
            .child(div().child("Browser on another computer?"))
            .child(kit.build(SCREEN, field, window, cx));
        if let Some(error) = &page.paste_error {
            body = body.child(div().text_color(paint(colors.err, 1.0)).child(error.clone()));
        }
    }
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
