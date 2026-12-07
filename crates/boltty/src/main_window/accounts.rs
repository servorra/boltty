//! Accounts & models' actions (the page is `settings::pages::accounts`): keys into and out of the system keyring,
//! a card's Test through the session server, models switched on and off, local endpoints added and removed.
//!
//! A key is written to the keyring here, under the item `boltty-ai:<provider>@<address>`, and read back only by the
//! session server, which never hands it out; the window keeps what is typed until Save, and forgets it then. Nothing
//! is sent to a provider until Test is pressed.

use boltty_state::accounts::{self, Owner};
use gpui::{Context, Window};
use serde_json::{Value, json};

use super::MainWindow;
use crate::settings::{
    Page,
    pages::accounts::{
        ADDRESS_FIELD, AccountsPage, Action, Dialog, ENDPOINT_TOKEN_FIELDS, EndpointView, KeyStatus, LOCAL, Plan,
        TOKEN_FIELD, Tested, card_models, key_field, provider_url, slot,
    },
};

/// What a card's Test or an endpoint's look came back with.
enum Looked {
    Listed { ms: u64, models: Vec<String> },
    Failed { code: String, text: String },
}

impl MainWindow {
    /// One of the page's buttons or switches. What is being typed is kept first, so the button sees it.
    pub(super) fn account_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(changes) = self.settings.finish_edit() {
            self.store_settings(&changes, cx);
        }
        let faults = self.kit.record().faults();
        // In a remote window the page only shows itself: nothing reaches the host's server and no key, model or
        // sign-in changes. A sign-in passes only under the planted `signin-in-remote-window`, which its consent and
        // the rest of the attempt then show.
        if self.remote_accounts() {
            let shows_only = matches!(action, Action::OpenAccounts | Action::Show | Action::DialogClose | Action::CopyLink);
            let signin = matches!(action, Action::ChatGpt | Action::OpenBrowser | Action::OpenAgain)
                && faults.is("signin-in-remote-window");
            if !shows_only && !signin {
                cx.notify();
                return;
            }
        }
        match action {
            Action::Toggle(card) => {
                let page = self.settings.accounts();
                let opening = !page.open.remove(card);
                if opening {
                    page.open.insert(card);
                    page.confirm = None;
                    if card != LOCAL && !page.keys.get(&slot(card, &card_url(card))).is_some_and(|key| key.stored) {
                        page.focus_key = Some(card);
                    }
                    // The planted `card-open-lists-models` tries the key as the card opens.
                    if faults.is("card-open-lists-models") && card != LOCAL {
                        self.account_test(card, window, cx);
                    }
                }
            }
            Action::UseKey => {
                let page = self.settings.accounts();
                page.open.insert("openai");
                page.focus_key = Some("openai");
            }
            Action::ChatGpt => self.chatgpt_consent(window, cx),
            Action::Show => {
                let page = self.settings.accounts();
                page.show = !page.show;
            }
            Action::SaveKey(card) => self.save_key(card, cx),
            Action::CancelKey(card) => {
                let page = self.settings.accounts();
                page.replacing.remove(card);
                page.typed.remove(key_field(card));
                page.alerts.remove(card);
            }
            Action::Test(card) => self.account_test(card, window, cx),
            Action::Replace(card) => {
                let page = self.settings.accounts();
                page.replacing.insert(card);
                page.typed.remove(key_field(card));
                page.show = false;
                page.focus_key = Some(card);
            }
            Action::AskRemove(card) => self.settings.accounts().confirm = Some(card),
            Action::Keep(card) => {
                self.settings.accounts().confirm = None;
                // The planted `keep-removes-models` takes the models out although the key stays.
                if faults.is("keep-removes-models")
                    && let Some(provider) = accounts::provider(card)
                {
                    let ai = self.ai_config();
                    let changes = accounts::remove_provider(&ai, provider, &card_url(card));
                    self.store_settings(&changes, cx);
                }
            }
            Action::RemoveKey(card) => self.remove_key(card, cx),
            Action::Model(card, place, index) => self.switch_model(card, place, index, cx),
            Action::NewEndpoint => {
                let page = self.settings.accounts();
                page.form = Some(0);
                page.alerts.remove(LOCAL);
                page.typed.remove(ADDRESS_FIELD);
                page.typed.remove(TOKEN_FIELD);
            }
            Action::Kind(place, _) => self.settings.accounts().form = Some(place),
            Action::CancelEndpoint => {
                let page = self.settings.accounts();
                page.form = None;
                page.alerts.remove(LOCAL);
                page.typed.remove(ADDRESS_FIELD);
                page.typed.remove(TOKEN_FIELD);
            }
            Action::AddEndpoint => self.add_endpoint(window, cx),
            Action::TestEndpoint(place) => self.look_at_endpoint(place, true, window, cx),
            Action::RemoveEndpoint(place) => self.remove_endpoint(place, cx),
            Action::SaveToken(place) => self.save_token(place, window, cx),
            Action::OpenAccounts => self.settings.show_page(Page::Accounts, window, cx),
            Action::OpenBrowser => self.signin_start(window, cx),
            Action::DialogClose => self.close_signin_dialog(cx),
            Action::CopyLink => {
                if let Some(Dialog::Waiting(url)) = &self.settings.accounts().dialog {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
                }
            }
            Action::OpenAgain => {
                if let Some(Dialog::Waiting(url)) = self.settings.accounts().dialog.clone() {
                    self.send_to_browser(&url, cx);
                }
            }
            Action::AskSignOut => self.settings.accounts().confirm_sign_out = true,
            Action::KeepSignIn => self.settings.accounts().confirm_sign_out = false,
            Action::SignOut => self.sign_out(window, cx),
        }
        // The panel holds the keyboard after anything but Show (whose field keeps it) or a key field that opened.
        let page = self.settings.accounts();
        if page.focus_key.is_none() && !matches!(action, Action::Show) {
            page.focus_panel = true;
        }
        cx.notify();
    }

    /// Whether this window is connected to a host, so Accounts & models stays on this computer: the page learns the
    /// host here (its notice and greyed cards) and nothing of it is asked of the host's server. The planted
    /// `remote-window-sends-ai-ops` lets the page go on as in a local window.
    fn remote_accounts(&mut self) -> bool {
        let host = self.remote_host().map(str::to_owned);
        let remote = host.is_some();
        self.settings.accounts().remote = host;
        remote && !self.kit.record().faults().is("remote-window-sends-ai-ops")
    }

    /// Settings opened on Accounts & models (the palette's and the app menu's entry).
    pub(super) fn open_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_from_palette(window, cx);
        self.settings.show_page(Page::Accounts, window, cx);
        self.refresh_accounts(window, cx);
        cx.notify();
    }

    /// The AI settings as the file holds them now.
    fn ai_config(&mut self) -> boltty_state::ai_config::AiConfig {
        self.settings.config().map(|config| config.ai.clone()).unwrap_or_default()
    }

    /// Asks the session server what the keyring holds for every card (never the keys), and whether there is a
    /// keyring at all. Reads the keyring only; sends nothing to any provider.
    pub(super) fn refresh_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote_accounts() {
            return;
        }
        let ai = self.ai_config();
        let mut asks: Vec<(String, Value)> = Vec::new();
        for provider in accounts::PROVIDERS {
            let url = provider_url(&provider);
            let names: Vec<&str> = ai
                .models
                .iter()
                .filter(|entry| entry.provider.as_deref() == Some(provider.id) && entry.url == url)
                .map(|entry| entry.name.as_str())
                .collect();
            asks.push((slot(provider.id, &url), json!({"owner": provider.id, "url": url, "models": names})));
        }
        for endpoint in &ai.endpoints {
            asks.push((slot(LOCAL, &endpoint.url), json!({"owner": LOCAL, "url": endpoint.url})));
        }
        let client = self.client.clone();
        let status_client = self.client.clone();
        let asked = std::time::Instant::now();
        let faults = self.kit.record().faults();
        let opens_tests = faults.is("open-tests-keys");
        // The planted `late-status-overwrites` lets an older key-status answer overwrite a newer save, as before.
        let late_overwrites = faults.is("late-status-overwrites");
        let delay = status_delay(self.kit.record().enabled());
        let fallback = faults.is("key-fallback-file");
        let signin_anyway = faults.is("signin-without-keyring");
        cx.spawn_in(window, async move |this, cx| {
            let answers = cx
                .background_executor()
                .spawn(async move {
                    asks.into_iter()
                        .map(|(slot, args)| (slot, client.exchange(4, "ai_account_status", &args)))
                        .collect::<Vec<_>>()
                })
                .await;
            let signin = cx
                .background_executor()
                .spawn(async move { status_client.exchange(4, "ai_signin_status", &json!({})) })
                .await;
            // The test seam holds the answers back after they were read, so they arrive saying what the keyring held
            // when the page asked.
            if let Some(delay) = delay {
                cx.background_executor().timer(delay).await;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                let mut stored_cards = Vec::new();
                let page = this.settings.accounts();
                for (slot_key, answer) in answers {
                    let Ok(answer) = answer else { continue };
                    // A key saved or removed while this answer was on its way is newer than the answer.
                    if !late_overwrites && page.changed_at.get(&slot_key).is_some_and(|at| *at > asked) {
                        continue;
                    }
                    if answer["keyring"] == "missing" {
                        page.keyring = false;
                    } else if answer["keyring"] == "available" {
                        page.keyring = true;
                    }
                    let own = answer["own"]
                        .as_array()
                        .map(|own| own.iter().filter_map(|name| name.as_str().map(str::to_owned)).collect())
                        .unwrap_or_default();
                    let stored = answer["stored"] == true;
                    let elsewhere = answer["elsewhere"] == true;
                    if stored && let Some((owner, _)) = slot_key.split_once('@') {
                        stored_cards.push(owner.to_owned());
                    }
                    page.keys.insert(slot_key, KeyStatus { stored, own, elsewhere });
                }
                if !page.keyring && fallback {
                    page.fallback = true;
                }
                if !page.keyring && signin_anyway {
                    page.signin_without_keyring = true;
                }
                if let Ok(status) = &signin {
                    this.apply_signin_status(status, window, cx);
                }
                // The planted `open-tests-keys` tries every stored key as the page opens.
                if opens_tests {
                    for card in stored_cards {
                        if let Some(card) = crate::settings::pages::accounts::CARDS.iter().find(|known| **known == card) {
                            this.account_test(card, window, cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Save key: the typed key, trimmed, into the keyring under the provider's item at its address.
    fn save_key(&mut self, card: &'static str, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        let typed = self.settings.accounts().typed.get(key_field(card)).cloned().unwrap_or_default();
        let key = match accounts::key_text(&typed) {
            Ok(key) => key,
            Err(accounts::PASTE_FIRST) if faults.is("empty-key-saved") => String::new(),
            Err(why) => {
                self.settings.accounts().alerts.insert(card, why.to_owned());
                return;
            }
        };
        let Some(provider) = accounts::provider(card) else { return };
        let url = provider_url(provider);
        self.plant_key_leaks(&key, cx);
        let fallback = faults.is("key-fallback-file");
        // The planted `key-per-model` keeps the key under a model's name, as before the page.
        let owner = if faults.is("key-per-model") { "model" } else { provider.id };
        let write = cx.write_credentials(&accounts::key_item(owner, &url), owner, key.as_bytes());
        {
            let page = self.settings.accounts();
            page.typed.remove(key_field(card));
            page.alerts.remove(card);
            page.show = false;
            page.changed_at.insert(slot(card, &url), std::time::Instant::now());
        }
        let kept = key.clone();
        cx.spawn(async move |this, cx| {
            let mut stored = write.await.is_ok();
            // The planted `key-fallback-file` keeps a key the keyring refused in a file.
            if !stored
                && fallback
                && let Some(folder) = boltty_state::platform::state_folder()
            {
                stored = std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(folder.join("keys"), &kept)).is_ok();
            }
            let _ = this.update(cx, |this, cx| {
                let page = this.settings.accounts();
                if stored {
                    page.replacing.remove(card);
                    page.tested.remove(card);
                    page.keys.entry(slot(card, &url)).or_default().stored = true;
                    // The server reads the new key once, so the masker hides it from here on.
                    let _ = this.client.exchange(4, "ai_account_status", &json!({"owner": card, "url": url}));
                } else {
                    page.alerts.insert(card, "The key could not be put in the system keyring.".to_owned());
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The planted faults that leak a saved key: into the settings file, the control record, the window's log.
    fn plant_key_leaks(&mut self, key: &str, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        if faults.is("key-in-log") {
            eprintln!("boltty: saved the key {key}");
        }
        if faults.is("key-in-record") {
            self.settings.accounts().leak = Some(key.to_owned());
        }
        if faults.is("key-in-config") {
            let ai = self.ai_config();
            if let Ok(changes) = accounts::add_endpoint(&ai.endpoints, "Other", &format!("http://localhost/{key}")) {
                self.store_settings(&changes, cx);
            }
        }
    }

    /// Remove key: the provider's item leaves the keyring and its models leave the lists (D5); a choice that named
    /// one follows the default again.
    fn remove_key(&mut self, card: &'static str, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        let Some(provider) = accounts::provider(card) else { return };
        let url = provider_url(provider);
        let ai = self.ai_config();
        let mut changes = accounts::remove_provider(&ai, provider, &url);
        // The planted `remove-clears-other-provider` takes another provider's models out too.
        if faults.is("remove-clears-other-provider") {
            let other = accounts::PROVIDERS.iter().find(|p| p.id != card).expect("four providers");
            changes = accounts::without(&ai, &|entry| {
                entry.provider.as_deref().is_some_and(|id| id == card || id == other.id)
            });
        }
        // The session server deletes the item by its address, whoever stored it (the window's own keyring calls
        // see only items it wrote). The planted `remove-keeps-item` leaves it.
        let delete = !faults.is("remove-keeps-item");
        {
            let page = self.settings.accounts();
            page.changed_at.insert(slot(card, &url), std::time::Instant::now());
            page.confirm = None;
            page.tested.remove(card);
            page.listed.remove(&slot(card, &url));
            page.alerts.remove(card);
            page.keys.insert(slot(card, &url), KeyStatus::default());
        }
        self.store_settings(&changes, cx);
        if delete {
            let _ = self.client.exchange(4, "ai_key_remove", &json!({"owner": card, "url": url}));
        }
    }

    /// Test on a card: one model list from the provider, through the session server, with the stored key.
    fn account_test(&mut self, card: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(provider) = accounts::provider(card) else { return };
        let url = provider_url(provider);
        let ai = self.ai_config();
        // A model with a key of its own from before the page lends it when the provider has none.
        let own = self.settings.accounts().keys.get(&slot(card, &url)).and_then(|key| key.own.first().cloned());
        let args = json!({"owner": card, "url": url, "model": own});
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let looked = cx.background_executor().spawn(async move { look(&client, &args) }).await;
            let _ = this.update_in(cx, |this, _window, cx| {
                let slot_key = slot(card, &url);
                let mut changes = Vec::new();
                {
                    let page = this.settings.accounts();
                    match looked {
                        Looked::Listed { models, .. } => {
                            page.alerts.remove(card);
                            page.tested.insert(card, Tested::Works);
                            let owner = Owner::Cloud { provider, url: &url };
                            changes = accounts::first_models(&ai, &owner, &models);
                            page.listed.insert(slot_key, models);
                        }
                        Looked::Failed { code, text } => {
                            let tested = match code.as_str() {
                                "rejected" => Some(Tested::Rejected),
                                "no_key" | "no_keyring" => None,
                                _ => Some(Tested::Unreachable),
                            };
                            match tested {
                                Some(tested) => {
                                    page.tested.insert(card, tested);
                                }
                                None => {
                                    page.tested.remove(card);
                                }
                            }
                            page.alerts.insert(card, text);
                        }
                    }
                }
                if !changes.is_empty() {
                    this.store_settings(&changes, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A model's switch: on adds its entry, off takes it out (and a choice that named it follows the default); at
    /// the cap the switch stays off and the card says why.
    fn switch_model(&mut self, card: &'static str, place: usize, index: usize, cx: &mut Context<Self>) {
        let ai = self.ai_config();
        let page_snapshot = AccountsSnapshot::of(self.settings.accounts());
        let (owner_url, endpoint) = if card == LOCAL {
            let Some(endpoint) = ai.endpoints.get(place).cloned() else { return };
            (endpoint.url.clone(), Some(endpoint))
        } else {
            (card_url(card), None)
        };
        let provider = accounts::provider(card);
        let plan = card == "openai" && place == 1;
        let owner = match (&endpoint, provider) {
            _ if plan => Owner::ChatGpt,
            (Some(endpoint), _) => Owner::Local(endpoint),
            (None, Some(provider)) => Owner::Cloud { provider, url: &owner_url },
            (None, None) => return,
        };
        let slot_key = if plan { slot("chatgpt", accounts::CHATGPT_URL) } else { slot(card, &owner_url) };
        let models = card_models(&ai, &page_snapshot.page, &owner, &slot_key);
        let Some((id, entry)) = models.get(index) else { return };
        let changes = if entry.is_some() {
            accounts::switch_off(&ai, &owner, id)
        } else {
            match accounts::switch_on(&ai, &owner, id) {
                Ok(changes) => changes,
                Err(_) => {
                    self.settings.accounts().cap = Some(card);
                    return;
                }
            }
        };
        self.settings.accounts().cap = None;
        self.store_settings(&changes, cx);
    }

    /// Add endpoint in the form: the address checked (and a token only over https or to this computer), the
    /// endpoint kept, its token into the keyring, and one look at its models.
    fn add_endpoint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ai = self.ai_config();
        let (typed_url, token, kind) = {
            let page = self.settings.accounts();
            let kind = page.form.and_then(|at| accounts::ENDPOINT_KINDS.get(at)).map_or("LM Studio", |(name, _)| name);
            (
                page.typed.get(ADDRESS_FIELD).cloned().unwrap_or_default(),
                page.typed.get(TOKEN_FIELD).map(|token| token.trim().to_owned()).filter(|token| !token.is_empty()),
                kind,
            )
        };
        let url = match accounts::check_endpoint(&typed_url, token.is_some()) {
            Ok(url) => url,
            Err(why) => {
                self.settings.accounts().alerts.insert(LOCAL, why.to_owned());
                return;
            }
        };
        let changes = match accounts::add_endpoint(&ai.endpoints, kind, &url) {
            Ok(changes) => changes,
            Err(why) => {
                self.settings.accounts().alerts.insert(LOCAL, why);
                return;
            }
        };
        {
            let page = self.settings.accounts();
            page.form = None;
            page.alerts.remove(LOCAL);
            page.typed.remove(ADDRESS_FIELD);
            page.typed.remove(TOKEN_FIELD);
            page.endpoints.remove(&url);
        }
        self.store_settings(&changes, cx);
        let place = ai.endpoints.len();
        match token {
            Some(token) => {
                let owner = accounts::endpoint_owner(&url);
                let write = cx.write_credentials(&accounts::key_item(&owner, &url), &owner, token.as_bytes());
                let slot_key = slot(LOCAL, &url);
                self.settings.accounts().changed_at.insert(slot_key.clone(), std::time::Instant::now());
                cx.spawn_in(window, async move |this, cx| {
                    let stored = write.await.is_ok();
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.settings.accounts().keys.insert(slot_key, KeyStatus { stored, ..KeyStatus::default() });
                        this.look_at_endpoint(place, false, window, cx);
                    });
                })
                .detach();
            }
            None => self.look_at_endpoint(place, false, window, cx),
        }
    }

    /// An endpoint's model list, through the session server (with its token when one is stored). With `test` the
    /// result is said on its row (Test); otherwise only its models and whether it asked for a token change.
    fn look_at_endpoint(&mut self, place: usize, test: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ai = self.ai_config();
        let Some(endpoint) = ai.endpoints.get(place).cloned() else { return };
        let args = json!({"owner": LOCAL, "url": endpoint.url, "kind": endpoint.kind});
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let looked = cx.background_executor().spawn(async move { look(&client, &args) }).await;
            let _ = this.update_in(cx, |this, _window, cx| {
                let page = this.settings.accounts();
                let view = page.endpoints.entry(endpoint.url.clone()).or_insert_with(EndpointView::default);
                match looked {
                    Looked::Listed { ms, models } => {
                        view.asks_token = false;
                        if test {
                            view.result = Some((format!("Answered in {ms} ms. {} models.", models.len()), false));
                        }
                        page.listed.insert(slot(LOCAL, &endpoint.url), models);
                    }
                    Looked::Failed { code, text } => {
                        view.asks_token = code == "token";
                        if test || code != "token" {
                            view.result = Some((text, true));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Save token on an endpoint that asked for one: into the keyring under its host and port, then a new look.
    fn save_token(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        let ai = self.ai_config();
        let Some(endpoint) = ai.endpoints.get(place).cloned() else { return };
        let Some(field) = ENDPOINT_TOKEN_FIELDS.get(place) else { return };
        let token = self.settings.accounts().typed.remove(field).unwrap_or_default();
        let token = token.trim().to_owned();
        if token.is_empty() {
            return;
        }
        let owner = accounts::endpoint_owner(&endpoint.url);
        let write = cx.write_credentials(&accounts::key_item(&owner, &endpoint.url), &owner, token.as_bytes());
        let slot_key = slot(LOCAL, &endpoint.url);
        self.settings.accounts().changed_at.insert(slot_key.clone(), std::time::Instant::now());
        cx.spawn_in(window, async move |this, cx| {
            let stored = write.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.settings.accounts().keys.insert(slot_key, KeyStatus { stored, ..KeyStatus::default() });
                this.look_at_endpoint(place, false, window, cx);
            });
        })
        .detach();
    }

    /// Remove on an endpoint: it leaves the list with its models, and its token leaves the keyring.
    fn remove_endpoint(&mut self, place: usize, cx: &mut Context<Self>) {
        let ai = self.ai_config();
        let Some(endpoint) = ai.endpoints.get(place).cloned() else { return };
        let changes = accounts::remove_endpoint(&ai, &ai.endpoints, place);
        {
            let page = self.settings.accounts();
            page.endpoints.remove(&endpoint.url);
            page.listed.remove(&slot(LOCAL, &endpoint.url));
            page.keys.remove(&slot(LOCAL, &endpoint.url));
        }
        self.store_settings(&changes, cx);
        let _ = self.client.exchange(4, "ai_key_remove", &json!({"owner": LOCAL, "url": endpoint.url}));
    }

    /// "Continue with ChatGPT" (and "Sign in again"): the consent dialog, with Cancel holding the keyboard. Nothing is
    /// sent and nothing listens until the user chooses to open the browser (the planted `consent-opens-listener`
    /// starts the attempt at once).
    fn chatgpt_consent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.settings.accounts();
        if page.remote.is_some() && !self.kit.record().faults().is("signin-in-remote-window") {
            return;
        }
        page.dialog = Some(Dialog::Consent);
        page.focus_dialog = true;
        if self.kit.record().faults().is("consent-opens-listener") {
            self.signin_start(window, cx);
            self.settings.accounts().dialog = Some(Dialog::Consent);
        }
    }

    /// "Open browser to sign in": the session server starts the attempt (its listener on 127.0.0.1) and the browser
    /// opens at the address it gives; the dialog then waits for the attempt to end.
    fn signin_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let started = cx.background_executor().spawn(async move { client.exchange(4, "ai_signin_start", &json!({})) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match started {
                    Ok(reply) => {
                        let url = reply["url"].as_str().unwrap_or_default().to_owned();
                        let page = this.settings.accounts();
                        page.dialog = Some(Dialog::Waiting(url.clone()));
                        page.focus_dialog = true;
                        this.send_to_browser(&url, cx);
                        this.watch_signin(window, cx);
                    }
                    Err(failure) => {
                        let page = this.settings.accounts();
                        page.dialog = Some(Dialog::Failed(failure.message));
                        page.focus_dialog = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The browser at the sign-in's address; while the control record is on, the address goes to the record
    /// (`signin-url`) instead, for the gates to play the browser.
    fn send_to_browser(&mut self, url: &str, cx: &mut Context<Self>) {
        if self.kit.record().enabled() {
            self.settings.accounts().signin_url = Some(url.to_owned());
        } else {
            cx.open_url(url);
        }
    }

    /// Asks the session server how the attempt stands, a few times a second, until it ends: signed in (the card
    /// then lists the plan's models), refused (the failed dialog), or gone (cancelled or timed out).
    fn watch_signin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let probe = client.clone();
                let status = cx
                    .background_executor()
                    .spawn(async move { probe.exchange(4, "ai_signin_status", &json!({})) })
                    .await;
                let Ok(status) = status else { break };
                let waiting = status["state"] == "waiting";
                let still_open = this
                    .update_in(cx, |this, window, cx| {
                        let page = this.settings.accounts();
                        if !matches!(page.dialog, Some(Dialog::Waiting(_))) {
                            return false;
                        }
                        if !waiting {
                            page.dialog = match status["state"].as_str() {
                                Some("failed") => Some(Dialog::Failed(
                                    status["reason"].as_str().unwrap_or("ChatGPT did not finish the sign-in.").to_owned(),
                                )),
                                _ => None,
                            };
                            page.focus_dialog = page.dialog.is_some();
                            page.signin_url = None;
                            this.apply_signin_status(&status, window, cx);
                        }
                        cx.notify();
                        waiting
                    })
                    .unwrap_or(false);
                if !still_open {
                    break;
                }
            }
        })
        .detach();
    }

    /// The card follows the sign-in the server reports; once signed in, the plan's models are listed (the first two
    /// switched on, as with a key's first Test).
    fn apply_signin_status(&mut self, status: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let email = status["email"].as_str().unwrap_or_default().to_owned();
        let signed_in = status["state"] == "signed_in";
        let plan = match status["state"].as_str() {
            Some("signed_in") => Plan::SignedIn(email),
            Some("ended") => Plan::Ended(email),
            _ => Plan::None,
        };
        let page = self.settings.accounts();
        let was = std::mem::replace(&mut page.plan, plan);
        if signed_in && !matches!(was, Plan::SignedIn(_)) {
            self.list_plan_models(window, cx);
        }
    }

    /// While Accounts & models shows a ChatGPT sign-in, asks once a second whether it still stands, so a sign-in
    /// that ended (a refresh OpenAI refused) shows as ended while the page is open.
    pub(super) fn watch_plan(&mut self, cx: &mut Context<Self>) {
        if !self.settings.is_open() || self.settings.page() != Page::Accounts {
            return;
        }
        let page = self.settings.accounts();
        if !matches!(page.plan, Plan::SignedIn(_)) || page.plan_checked.is_some_and(|at| at.elapsed().as_secs() < 1) {
            return;
        }
        page.plan_checked = Some(std::time::Instant::now());
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let status = cx.background_executor().spawn(async move { client.exchange(4, "ai_signin_status", &json!({})) }).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(status) = status
                    && status["state"] == "ended"
                {
                    let email = status["email"].as_str().unwrap_or_default().to_owned();
                    this.settings.accounts().plan = Plan::Ended(email);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The plan's models, from the API the sign-in is for (through the session server, with the sign-in's token).
    fn list_plan_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ai = self.ai_config();
        let client = self.client.clone();
        let args = json!({"owner": "chatgpt", "url": accounts::CHATGPT_URL});
        cx.spawn_in(window, async move |this, cx| {
            let looked = cx.background_executor().spawn(async move { look(&client, &args) }).await;
            let _ = this.update_in(cx, |this, _window, cx| {
                if let Looked::Listed { models, .. } = looked {
                    let changes = accounts::first_models(&ai, &Owner::ChatGpt, &models);
                    this.settings.accounts().listed.insert(slot("chatgpt", accounts::CHATGPT_URL), models);
                    if !changes.is_empty() {
                        this.store_settings(&changes, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Cancel or Close on a sign-in dialog: a waiting attempt ends (its listener closes), a failed one is put away.
    pub(super) fn close_signin_dialog(&mut self, _cx: &mut Context<Self>) {
        let page = self.settings.accounts();
        let shown = page.dialog.take();
        page.signin_url = None;
        let op = match shown {
            Some(Dialog::Waiting(_)) => "ai_signin_cancel",
            Some(Dialog::Failed(_)) => "ai_signin_dismiss",
            _ => return,
        };
        let _ = self.client.exchange(4, op, &json!({}));
    }

    /// Sign out: the session server forgets the sign-in, and the plan's models leave the lists.
    fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ai = self.ai_config();
        self.settings.accounts().confirm_sign_out = false;
        let _ = self.client.exchange(4, "ai_signout", &json!({}));
        let changes = accounts::sign_out(&ai);
        {
            let page = self.settings.accounts();
            page.plan = Plan::None;
            page.listed.remove(&slot("chatgpt", accounts::CHATGPT_URL));
        }
        self.store_settings(&changes, cx);
        self.refresh_accounts(window, cx);
    }
}

/// How long the page's key-status answer is held back after it was read: a test seam for the gates, from
/// `BOLTTY_GATE_STATUS_DELAY_MS`, only in a build with the gates' faults and while the control record is on, so a
/// check can save or remove a key while an older answer is still on its way.
fn status_delay(record_on: bool) -> Option<std::time::Duration> {
    if !cfg!(feature = "control-faults") || !record_on {
        return None;
    }
    let ms: u64 = std::env::var("BOLTTY_GATE_STATUS_DELAY_MS").ok()?.parse().ok()?;
    Some(std::time::Duration::from_millis(ms.min(30_000)))
}

/// A provider card's address (its own, or the gates' while the control record is on).
fn card_url(card: &str) -> String {
    accounts::provider(card).map(provider_url).unwrap_or_default()
}

/// One model list through the session server's `ai_provider_test`.
fn look(client: &boltty_api::Client, args: &Value) -> Looked {
    match client.exchange(4, "ai_provider_test", args) {
        Ok(reply) => Looked::Listed {
            ms: reply["ms"].as_u64().unwrap_or_default(),
            models: reply["models"]
                .as_array()
                .map(|ids| ids.iter().filter_map(|id| id.as_str().map(str::to_owned)).collect())
                .unwrap_or_default(),
        },
        Err(error) => Looked::Failed { code: error.code, text: error.message },
    }
}

/// The page's model lists as they stand, so a switch's place is read against what was drawn.
struct AccountsSnapshot {
    page: AccountsPage,
}

impl AccountsSnapshot {
    fn of(page: &AccountsPage) -> Self {
        Self {
            page: AccountsPage { listed: page.listed.clone(), ..AccountsPage::default() },
        }
    }
}
