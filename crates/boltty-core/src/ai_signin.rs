//! The sign-ins in the session server (Accounts & models, `ai_signin_*`). ChatGPT: one attempt at a time through a
//! listener on 127.0.0.1, the tokens kept in one keyring record, and one refresher. Anthropic: the same with its own
//! listener, address and JSON token requests, and a pasted code as the other way back. xAI: a device code the user
//! enters on xAI's page while the server polls. Each provider has its own record and refresher.
//!
//! The record is the only place the tokens live: they are read from it for each request, refreshed in it, and never
//! written anywhere else or returned by an operation. Every `ai_*` operation is the owner's, so agents in panes,
//! `boltty mcp` and the socket API cannot reach the sign-in (OpenAI's terms: the plan serves only Ask and the help
//! panel). The tokens go to the masker too, so a pane that prints one shows it masked to agents.
use super::*;
use boltty_model::oauth::{self, Attempt, Endpoints};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use std::sync::atomic::AtomicBool;

/// How long a sign-in waits for its browser before it gives up.
const ATTEMPT_LIMIT: Duration = Duration::from_secs(600);
/// The keyring record's user name.
const RECORD_USER: &str = "chatgpt";
/// The label the record carries in the keyring.
const RECORD_LABEL: &str = "Boltty: ChatGPT sign-in";
/// What Ask and the panel say once the sign-in stopped working.
pub(super) const ENDED: &str = "ChatGPT no longer accepts this sign-in. Sign in again on Accounts & models, or choose \
     another model.";
/// The page the browser shows after the callback.
const DONE_PAGE: &str = "<!doctype html><title>Boltty</title><p>You can close this tab and go back to Boltty.</p>";

/// Whether the planted fault `name` is set in this server.
fn planted(name: &str) -> bool {
    crate::faults::planted(name)
}

/// Where the sign-in's parts are: OpenAI's, or in a gate build the ones `BOLTTY_GATE_OPENAI_BASE` names (a test
/// seam: honoured only in a build with the gates' faults).
fn endpoints() -> Endpoints {
    #[cfg(feature = "control-faults")]
    if let Ok(seam) = std::env::var("BOLTTY_GATE_OPENAI_BASE")
        && let Ok(Value::Object(seam)) = serde_json::from_str::<Value>(&seam)
    {
        let mut endpoints = Endpoints::default();
        let take = |key: &str, into: &mut String| {
            if let Some(url) = seam.get(key).and_then(Value::as_str) {
                url.clone_into(into);
            }
        };
        take("authorize", &mut endpoints.authorize);
        take("token", &mut endpoints.token);
        take("api", &mut endpoints.api);
        take("jwks", &mut endpoints.jwks);
        take("issuer", &mut endpoints.issuer);
        return endpoints;
    }
    Endpoints::default()
}

/// The keyring record's url: `boltty-ai:chatgpt@<issuer>`.
fn record_url(endpoints: &Endpoints) -> String {
    format!("boltty-ai:{RECORD_USER}@{}", endpoints.issuer)
}

/// The record as the keyring holds it; None when there is none. Err when there is no keyring. Found by its user
/// name, `chatgpt`, whatever address it was kept under.
fn read_record(_endpoints: &Endpoints) -> Result<Option<Value>, ()> {
    use futures::executor::block_on;
    block_on(async {
        let keyring = oo7::Keyring::new().await.map_err(drop)?;
        let _ = keyring.unlock().await;
        let items = keyring.search_items(&[("username", RECORD_USER)]).await.map_err(drop)?;
        for item in items {
            let _ = item.unlock().await;
            if let Ok(secret) = item.secret().await
                && let Ok(record) = serde_json::from_slice::<Value>(secret.as_bytes())
            {
                return Ok(Some(record));
            }
        }
        Ok(None)
    })
}

/// Writes the record (replacing the one there, under whatever address the older one was kept).
fn write_record(endpoints: &Endpoints, record: &Value) -> Result<(), String> {
    let _ = delete_other_records(endpoints);
    use futures::executor::block_on;
    let url = record_url(endpoints);
    let secret = record.to_string().into_bytes();
    block_on(async {
        let keyring = oo7::Keyring::new().await.map_err(|e| e.to_string())?;
        let _ = keyring.unlock().await;
        keyring
            .create_item(RECORD_LABEL, &vec![("url", url.as_str()), ("username", RECORD_USER)], secret, true)
            .await
            .map_err(|e| e.to_string())
    })?;
    // The planted `token-copy-in-state` keeps a copy beside the server's other state.
    if planted("token-copy-in-state") {
        let _ = std::fs::write(state_folder().join("chatgpt-record.json"), record.to_string());
    }
    Ok(())
}

/// Deletes records kept under another address than this one, so only one record exists.
fn delete_other_records(endpoints: &Endpoints) -> Result<(), String> {
    use futures::executor::block_on;
    let url = record_url(endpoints);
    block_on(async {
        let keyring = oo7::Keyring::new().await.map_err(|e| e.to_string())?;
        let _ = keyring.unlock().await;
        for item in keyring.search_items(&[("username", RECORD_USER)]).await.map_err(|e| e.to_string())? {
            let here = item.attributes().await.ok().and_then(|a| a.get("url").cloned()).is_some_and(|u| u == url);
            if !here {
                item.delete().await.map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })
}

/// Deletes the record (every item of user name `chatgpt`).
fn delete_record(_endpoints: &Endpoints) -> Result<(), String> {
    use futures::executor::block_on;
    block_on(async {
        let keyring = oo7::Keyring::new().await.map_err(|e| e.to_string())?;
        let _ = keyring.unlock().await;
        let items = keyring.search_items(&[("username", RECORD_USER)]).await.map_err(|e| e.to_string())?;
        for item in items {
            item.delete().await.map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

/// Boltty's state folder (`$XDG_STATE_HOME/boltty`, else `~/.local/state/boltty`), where the install's host id lives.
fn state_folder() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("boltty")
}

/// The install's `ext_agent_host_id`: made once, kept in the state folder (not secret, not in the keyring).
fn host_id() -> Result<String, String> {
    let folder = state_folder();
    let path = folder.join("chatgpt-host-id");
    if let Ok(id) = std::fs::read_to_string(&path)
        && !id.trim().is_empty()
    {
        return Ok(id.trim().to_owned());
    }
    let id = format!("boltty-{}", oauth::random_text(18)?);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    std::fs::write(&path, &id).map_err(|e| e.to_string())?;
    Ok(id)
}

/// The client id OpenAI issued to this install and the account's email, kept in the state folder (not secret) so a
/// sign-in after a sign-out reuses the registration: one registration per install.
fn saved_client() -> Option<(String, String)> {
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(state_folder().join("chatgpt-client.json")).ok()?).ok()?;
    Some((saved["client_id"].as_str()?.to_owned(), saved["email"].as_str().unwrap_or_default().to_owned()))
}

fn save_client(client_id: &str, email: &str) {
    let folder = state_folder();
    if std::fs::create_dir_all(&folder).is_ok() {
        let _ = std::fs::write(folder.join("chatgpt-client.json"), json!({"client_id": client_id, "email": email}).to_string());
    }
}

/// How the current attempt stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    None,
    Waiting,
    /// The attempt ended without a sign-in: why, in the user's words.
    Failed(String),
}

/// The attempt that waits for its callback, if any.
#[derive(Default)]
pub(super) struct SignIn {
    phase: Phase,
    /// Set to end the attempt's listener.
    stop: Option<Arc<AtomicBool>>,
}

/// The sign-in's state, one per server.
static SIGN_IN: Mutex<SignIn> = Mutex::new(SignIn { phase: Phase::None, stop: None });
/// Held while the tokens are refreshed: one refresher at a time, so an old refresh token is never sent twice.
static REFRESHING: Mutex<()> = Mutex::new(());

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Engine {
    /// The `ai_signin_*` operations.
    pub(super) fn ai_signin_request(&self, op: &str, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["provider", "code"])?;
        let provider = match args.get("provider") {
            None => None,
            Some(Value::String(name)) if name == "chatgpt" => None,
            Some(Value::String(name)) if name == "anthropic" => Some(Provider::Anthropic),
            Some(Value::String(name)) if name == "xai" => Some(Provider::Xai),
            Some(_) => return Err(invalid("provider must be chatgpt, anthropic or xai")),
        };
        if let Some(provider) = provider {
            return self.provider_signin_request(provider, op, args);
        }
        if op == "ai_signin_code" || args.get("code").is_some() {
            return Err(invalid("a pasted code is for the Anthropic sign-in"));
        }
        let endpoints = endpoints();
        match op {
            "ai_signin_start" => self.signin_start(&endpoints),
            "ai_signin_status" => {
                self.register_signin_tokens();
                Ok(signin_status(&endpoints))
            }
            "ai_signin_cancel" => {
                let mut sign_in = SIGN_IN.lock().unwrap();
                if let Some(stop) = sign_in.stop.take()
                    && !planted("cancel-keeps-listener")
                {
                    stop.store(true, Ordering::Release);
                }
                sign_in.phase = Phase::None;
                Ok(json!({}))
            }
            "ai_signin_dismiss" => {
                let mut sign_in = SIGN_IN.lock().unwrap();
                if matches!(sign_in.phase, Phase::Failed(_)) {
                    sign_in.phase = Phase::None;
                }
                Ok(json!({}))
            }
            "ai_signout" => {
                if !planted("sign-out-keeps-record") {
                    delete_record(&endpoints).map_err(|e| error("keyring_failed", e))?;
                }
                Ok(json!({}))
            }
            _ => Err(error("unknown_operation", "unknown operation")),
        }
    }

    /// Starts an attempt: a listener on 127.0.0.1 and the browser's address for it.
    fn signin_start(&self, endpoints: &Endpoints) -> Result<Value, CoreError> {
        let record = match read_record(endpoints) {
            Ok(record) => record,
            Err(()) if !planted("signin-without-keyring") => {
                return Err(error("no_keyring", "The ChatGPT sign-in needs the system keyring"));
            }
            Err(()) => None,
        };
        let mut sign_in = SIGN_IN.lock().unwrap();
        if let Some(stop) = sign_in.stop.take() {
            stop.store(true, Ordering::Release);
        }
        let address = if planted("listener-any-address") { "0.0.0.0:0" } else { "127.0.0.1:0" };
        let listener = TcpListener::bind(address).map_err(|e| error("listen_failed", e.to_string()))?;
        listener.set_nonblocking(true).map_err(|e| error("listen_failed", e.to_string()))?;
        let port = listener.local_addr().map_err(|e| error("listen_failed", e.to_string()))?.port();
        let fail = |e: String| error("signin_failed", e);
        let (verifier, challenge) = oauth::pkce().map_err(fail)?;
        let state = if planted("state-fixed") { "fixed-state-value-0000".to_owned() } else { oauth::random_text(24).map_err(fail)? };
        // A returning account names its issued client and hints at itself (with its ID token while the record has
        // one, else its email); a first sign-in on this install registers.
        let previous = record.as_ref().filter(|record| record["client_id"].as_str().is_some());
        let saved = saved_client();
        let client_id = previous
            .and_then(|r| r["client_id"].as_str().map(str::to_owned))
            .or_else(|| saved.as_ref().map(|(id, _)| id.clone()))
            .filter(|_| !planted("registers-again"))
            .unwrap_or_else(|| oauth::FIRST_CLIENT.to_owned());
        let attempt = Attempt {
            client_id,
            redirect_uri: format!("http://127.0.0.1:{port}/auth/callback"),
            state,
            nonce: oauth::random_text(24).map_err(fail)?,
            verifier,
            challenge: if planted("no-pkce") { String::new() } else { challenge },
        };
        let hint = previous
            .map(|r| (r["id_token"].as_str().unwrap_or_default().to_owned(), r["email"].as_str().unwrap_or_default().to_owned()))
            .or_else(|| saved.map(|(_, email)| (String::new(), email)));
        let url = oauth::authorize_url(endpoints, &attempt, &host_id().map_err(fail)?, hint.as_ref().map(|(t, e)| (t.as_str(), e.as_str())));
        let stop = Arc::new(AtomicBool::new(false));
        sign_in.stop = Some(stop.clone());
        sign_in.phase = Phase::Waiting;
        drop(sign_in);
        let engine = self.clone();
        let endpoints = endpoints.clone();
        std::thread::Builder::new()
            .name("chatgpt-sign-in".into())
            .spawn(move || engine.signin_listen(listener, attempt, endpoints, stop))
            .map_err(|e| error("spawn_failed", e.to_string()))?;
        Ok(json!({"url": url, "port": port}))
    }

    /// Waits for the callback until the attempt is cancelled, succeeds, fails or times out; then the listener closes.
    fn signin_listen(&self, listener: TcpListener, attempt: Attempt, endpoints: Endpoints, stop: Arc<AtomicBool>) {
        let started = Instant::now();
        let mut done = false;
        while !stop.load(Ordering::Acquire) && started.elapsed() < ATTEMPT_LIMIT {
            match listener.accept() {
                Ok((stream, _)) => {
                    let finished = self.signin_callback(stream, &attempt, &endpoints, done);
                    if finished {
                        done = true;
                        // The planted `code-twice` keeps listening after the sign-in.
                        if !planted("code-twice") {
                            break;
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
        let mut sign_in = SIGN_IN.lock().unwrap();
        if sign_in.stop.as_ref().is_some_and(|mine| Arc::ptr_eq(mine, &stop)) {
            sign_in.stop = None;
            if sign_in.phase == Phase::Waiting {
                sign_in.phase = Phase::None;
            }
        }
    }

    /// One request to the listener. True when it ended the attempt (signed in, or refused by the user).
    fn signin_callback(&self, mut stream: TcpStream, attempt: &Attempt, endpoints: &Endpoints, done: bool) -> bool {
        use std::io::{BufRead, BufReader, Read, Write};
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut line = String::new();
        let _ = BufReader::new(&stream).take(8192).read_line(&mut line);
        let answer = |stream: &mut TcpStream, status: &str| {
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{DONE_PAGE}",
                DONE_PAGE.len()
            );
        };
        let target = line.split_whitespace().nth(1).unwrap_or_default();
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != "/auth/callback" || done && !planted("code-twice") {
            answer(&mut stream, "404 Not Found");
            return false;
        }
        let pairs: std::collections::HashMap<String, String> = oauth::query_pairs(query).into_iter().collect();
        if pairs.get("state") != Some(&attempt.state) && !planted("state-not-checked") {
            answer(&mut stream, "400 Bad Request");
            return false;
        }
        if pairs.contains_key("error") {
            answer(&mut stream, "200 OK");
            let why = if pairs.get("error").map(String::as_str) == Some("access_denied") {
                "You did not allow Boltty to use your ChatGPT plan, so requests could not run. Nothing was saved."
            } else {
                "ChatGPT did not finish the sign-in. Nothing was saved."
            };
            SIGN_IN.lock().unwrap().phase = Phase::Failed(why.to_owned());
            return true;
        }
        let Some(code) = pairs.get("code") else {
            answer(&mut stream, "400 Bad Request");
            return false;
        };
        // A first registration's callback names the client id OpenAI issued; a later one keeps the attempt's.
        let mut attempt = attempt.clone();
        if attempt.client_id == oauth::FIRST_CLIENT {
            match pairs.get("client_id") {
                Some(issued) if issued != oauth::FIRST_CLIENT => issued.clone_into(&mut attempt.client_id),
                _ => {
                    answer(&mut stream, "200 OK");
                    SIGN_IN.lock().unwrap().phase =
                        Phase::Failed("ChatGPT did not finish registering Boltty. Nothing was saved.".to_owned());
                    return true;
                }
            }
        } else if pairs.get("client_id").is_some_and(|named| *named != attempt.client_id) {
            answer(&mut stream, "400 Bad Request");
            return false;
        }
        answer(&mut stream, "200 OK");
        if planted("verifier-not-sent") {
            attempt.verifier.clear();
        }
        let result = oauth::exchange(endpoints, &attempt, code)
            .map_err(|e| e.text)
            .and_then(|tokens| {
                let identity = oauth::verify_id_token(endpoints, &tokens.id_token, &attempt.client_id, Some(&attempt.nonce))?;
                if !tokens.scope.split_whitespace().any(|scope| scope == oauth::PLAN_SCOPE) {
                    return Err("You did not allow Boltty to use your ChatGPT plan, so requests could not run. Nothing \
                         was saved."
                        .to_owned());
                }
                Ok((tokens, identity))
            });
        match result {
            Ok((tokens, identity)) => {
                for token in [&tokens.access_token, &tokens.refresh_token, &tokens.id_token] {
                    self.register_signin_secret(token);
                }
                if planted("token-in-log") {
                    let line = format!("signed in, access token {}\n", tokens.access_token);
                    eprintln!("boltty: {}", line.trim_end());
                    let _ = std::fs::create_dir_all(state_folder());
                    let _ = std::fs::write(state_folder().join("server.log"), line);
                }
                save_client(&attempt.client_id, &identity.email);
                match write_record(endpoints, &oauth::record(&attempt.client_id, &identity, &tokens)) {
                    Ok(()) => SIGN_IN.lock().unwrap().phase = Phase::None,
                    Err(e) => SIGN_IN.lock().unwrap().phase = Phase::Failed(format!("The sign-in could not be kept: {e}")),
                }
            }
            Err(why) => SIGN_IN.lock().unwrap().phase = Phase::Failed(why),
        }
        true
    }

    /// A token into the masker, as a key is.
    fn register_signin_secret(&self, secret: &str) {
        if secret.is_empty() || planted("token-not-masked") {
            return;
        }
        let _ = self.0.1.policy.add_literal("BOLTTY_CHATGPT_TOKEN", secret);
    }

    /// The access token to send for a ChatGPT plan's model: the record's, refreshed first when it is about to
    /// expire, or after the API refused `refused` (the token that was sent). One refresher at a time; a second asker
    /// waits and then uses what the first got.
    pub(super) fn chatgpt_token(&self, refused: Option<&str>) -> Result<(String, String), CoreError> {
        let endpoints = endpoints();
        let ended = || error("sign_in_ended", ENDED);
        let read = || -> Result<Value, CoreError> {
            match read_record(&endpoints) {
                Ok(Some(record)) if record["ended"] == true => Err(ended()),
                Ok(Some(record)) => Ok(record),
                Ok(None) => Err(error("no_key", "Not signed in with ChatGPT: sign in on Accounts & models")),
                Err(()) => Err(error("no_keyring", "The ChatGPT sign-in needs the system keyring")),
            }
        };
        let record = read()?;
        let access = record["access_token"].as_str().unwrap_or_default().to_owned();
        let fresh = record["expires_at"].as_u64().is_some_and(|at| at > now() + 60);
        if fresh && refused.is_none_or(|sent| sent != access) {
            for token in ["access_token", "refresh_token", "id_token"] {
                self.register_signin_secret(record[token].as_str().unwrap_or_default());
            }
            return Ok((access, endpoints.api.clone()));
        }
        let _one = if planted("two-refreshers") { None } else { Some(REFRESHING.lock().unwrap()) };
        // Another asker may have refreshed while this one waited.
        let record = read()?;
        let current = record["access_token"].as_str().unwrap_or_default();
        if current != access && record["expires_at"].as_u64().is_some_and(|at| at > now() + 60) {
            return Ok((current.to_owned(), endpoints.api.clone()));
        }
        let client_id = record["client_id"].as_str().unwrap_or_default();
        match oauth::refresh(&endpoints, client_id, record["refresh_token"].as_str().unwrap_or_default()) {
            Ok(tokens) => {
                for token in [&tokens.access_token, &tokens.refresh_token, &tokens.id_token] {
                    self.register_signin_secret(token);
                }
                let mut updated = record.clone();
                updated["access_token"] = json!(tokens.access_token);
                updated["refresh_token"] = json!(tokens.refresh_token);
                if !tokens.id_token.is_empty() {
                    updated["id_token"] = json!(tokens.id_token);
                }
                if !tokens.scope.is_empty() {
                    updated["scope"] = json!(tokens.scope);
                }
                updated["expires_at"] = json!(tokens.expires_at);
                write_record(&endpoints, &updated).map_err(|e| error("keyring_failed", e))?;
                Ok((tokens.access_token, endpoints.api.clone()))
            }
            Err(failure) if oauth::sign_in_ended(&failure) => {
                // The tokens are unusable: they leave the record, which keeps who signed in (the card says the
                // sign-in ended). The planted `ended-not-shown` leaves the record as it was.
                if !planted("ended-not-shown") {
                    let kept = json!({
                        "client_id": record["client_id"], "issuer": record["issuer"], "subject": record["subject"],
                        "email": record["email"], "ended": true,
                    });
                    write_record(&endpoints, &kept).map_err(|e| error("keyring_failed", e))?;
                }
                Err(ended())
            }
            Err(failure) => Err(error("model_failed", failure.text)),
        }
    }
}

impl Engine {
    /// At start: the stored sign-in's tokens go to the masker before any pane runs, so a pane that prints one shows it
    /// masked to agents whether or not a window ever sends its settings. Nothing with AI features off: the keyring is
    /// not read then.
    pub fn learn_stored_secrets(&self) {
        if self.post_ai() && !planted("postai-reads-keyring") {
            return;
        }
        self.register_all_signin_tokens();
    }

    /// The stored sign-in's tokens into the masker, so a pane that prints one shows it masked to agents even before
    /// the server has used it.
    pub(super) fn register_signin_tokens(&self) {
        if let Ok(Some(record)) = read_record(&endpoints()) {
            for token in ["access_token", "refresh_token", "id_token"] {
                self.register_signin_secret(record[token].as_str().unwrap_or_default());
            }
        }
    }
}

/// `ai_signin_status`: the attempt's phase, or what the record says (never a token).
fn signin_status(endpoints: &Endpoints) -> Value {
    let phase = SIGN_IN.lock().unwrap().phase.clone();
    match phase {
        Phase::Waiting => return json!({"state": "waiting"}),
        Phase::Failed(why) => return json!({"state": "failed", "reason": why}),
        Phase::None => {}
    }
    match read_record(endpoints) {
        Ok(Some(record)) => {
            let email = record["email"].clone();
            if record["ended"] == true {
                json!({"state": "ended", "email": email})
            } else {
                json!({"state": "signed_in", "email": email})
            }
        }
        Ok(None) => json!({"state": "none", "keyring": "available"}),
        Err(()) => json!({"state": "none", "keyring": "missing"}),
    }
}

/// The sign-ins besides ChatGPT's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Provider {
    Anthropic,
    Xai,
}

impl Provider {
    fn index(self) -> usize {
        self as usize
    }

    /// The provider's name in messages.
    fn name(self) -> &'static str {
        match self {
            Provider::Anthropic => "Anthropic",
            Provider::Xai => "xAI",
        }
    }

    /// The keyring record's user name; the record is found by it, wherever it was kept.
    fn record_user(self) -> &'static str {
        match self {
            Provider::Anthropic => "signin:anthropic",
            Provider::Xai => "signin:xai",
        }
    }

    /// The keyring record's url: fixed, whatever endpoints a gate build points at.
    fn record_url(self) -> &'static str {
        match self {
            Provider::Anthropic => "boltty-ai:anthropic@platform.claude.com",
            Provider::Xai => "boltty-ai:xai@auth.x.ai",
        }
    }

    fn record_label(self) -> &'static str {
        match self {
            Provider::Anthropic => "Boltty: Anthropic sign-in",
            Provider::Xai => "Boltty: xAI sign-in",
        }
    }

    /// The masker's name for this provider's tokens.
    fn secret_name(self) -> &'static str {
        match self {
            Provider::Anthropic => "BOLTTY_ANTHROPIC_TOKEN",
            Provider::Xai => "BOLTTY_XAI_TOKEN",
        }
    }

    fn route(self) -> boltty_model::routes::Route {
        match self {
            Provider::Anthropic => boltty_model::routes::Route::AnthropicSignIn,
            Provider::Xai => boltty_model::routes::Route::XaiSignIn,
        }
    }

    /// The API the provider's tokens are for.
    fn api(self) -> String {
        match self {
            Provider::Anthropic => anthropic_endpoints().api,
            Provider::Xai => xai_endpoints().api,
        }
    }

    /// What Ask and the panel say once the provider stopped taking the sign-in.
    fn ended(self) -> String {
        format!(
            "{} no longer accepts this sign-in. Sign in again on Accounts & models, or choose another model.",
            self.name()
        )
    }

    fn no_keyring(self) -> String {
        format!("The {} sign-in needs the system keyring", self.name())
    }
}

/// What the user reads when they refused xAI's page.
const XAI_DENIED: &str = "You did not allow Boltty to use your xAI account. Nothing was saved.";
/// What the user reads when the device code ran out first.
const XAI_EXPIRED: &str = "The code expired before the sign-in finished. Start again.";
/// The empty paste.
const NO_CODE: &str = "Paste the code or the address first.";

/// A gate build's seam for a provider's endpoints: a JSON object naming the urls to use instead.
fn seam(_name: &str) -> Option<serde_json::Map<String, Value>> {
    #[cfg(feature = "control-faults")]
    if let Ok(seam) = std::env::var(_name)
        && let Ok(Value::Object(seam)) = serde_json::from_str::<Value>(&seam)
    {
        return Some(seam);
    }
    None
}

fn take_url(seam: &serde_json::Map<String, Value>, key: &str, into: &mut String) {
    if let Some(url) = seam.get(key).and_then(Value::as_str) {
        url.clone_into(into);
    }
}

/// Anthropic's endpoints, or in a gate build the ones `BOLTTY_GATE_ANTHROPIC_BASE` names.
fn anthropic_endpoints() -> oauth::AnthropicEndpoints {
    let mut endpoints = oauth::AnthropicEndpoints::default();
    if let Some(seam) = seam("BOLTTY_GATE_ANTHROPIC_BASE") {
        take_url(&seam, "authorize", &mut endpoints.authorize);
        take_url(&seam, "token", &mut endpoints.token);
        take_url(&seam, "api", &mut endpoints.api);
    }
    endpoints
}

/// xAI's endpoints, or in a gate build the ones `BOLTTY_GATE_XAI_BASE` names.
fn xai_endpoints() -> boltty_model::device::XaiEndpoints {
    let mut endpoints = boltty_model::device::XaiEndpoints::default();
    if let Some(seam) = seam("BOLTTY_GATE_XAI_BASE") {
        take_url(&seam, "device", &mut endpoints.device);
        take_url(&seam, "token", &mut endpoints.token);
        take_url(&seam, "api", &mut endpoints.api);
    }
    endpoints
}

/// The port the Anthropic redirect tries first: Anthropic's, or in a gate build `BOLTTY_GATE_ANTHROPIC_PORT`.
fn anthropic_port() -> u16 {
    #[cfg(feature = "control-faults")]
    if let Some(port) = std::env::var("BOLTTY_GATE_ANTHROPIC_PORT").ok().and_then(|port| port.parse().ok()) {
        return port;
    }
    oauth::ANTHROPIC_PORT
}

/// A provider's record as the keyring holds it; None when there is none, Err when there is no keyring.
fn read_provider_record(provider: Provider) -> Result<Option<Value>, ()> {
    use futures::executor::block_on;
    block_on(async {
        let keyring = oo7::Keyring::new().await.map_err(drop)?;
        let _ = keyring.unlock().await;
        let items = keyring.search_items(&[("username", provider.record_user())]).await.map_err(drop)?;
        for item in items {
            let _ = item.unlock().await;
            if let Ok(secret) = item.secret().await
                && let Ok(record) = serde_json::from_slice::<Value>(secret.as_bytes())
            {
                return Ok(Some(record));
            }
        }
        Ok(None)
    })
}

/// Writes a provider's record, replacing every earlier one of that provider.
fn write_provider_record(provider: Provider, record: &Value) -> Result<(), String> {
    delete_provider_record(provider)?;
    use futures::executor::block_on;
    let secret = record.to_string().into_bytes();
    block_on(async {
        let keyring = oo7::Keyring::new().await.map_err(|e| e.to_string())?;
        let _ = keyring.unlock().await;
        keyring
            .create_item(
                provider.record_label(),
                &vec![("url", provider.record_url()), ("username", provider.record_user())],
                secret,
                true,
            )
            .await
            .map_err(|e| e.to_string())
    })?;
    if planted("token-copy-in-state") {
        let _ = std::fs::write(state_folder().join(format!("{}-record.json", provider.record_user())), record.to_string());
    }
    Ok(())
}

/// Deletes a provider's record.
fn delete_provider_record(provider: Provider) -> Result<(), String> {
    use futures::executor::block_on;
    block_on(async {
        let keyring = oo7::Keyring::new().await.map_err(|e| e.to_string())?;
        let _ = keyring.unlock().await;
        for item in keyring.search_items(&[("username", provider.record_user())]).await.map_err(|e| e.to_string())? {
            item.delete().await.map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

/// The record a sign-in keeps: its tokens, when a refresh is due, and the email when the provider named one.
fn provider_record(tokens: &oauth::SignInTokens, old_refresh: Option<&str>, email: Option<&str>) -> Value {
    json!({
        "access_token": tokens.access_token,
        "refresh_token": tokens.refresh_token.as_deref().or(old_refresh).unwrap_or_default(),
        "expires_at": tokens.expires_at,
        "email": tokens.email.as_deref().or(email),
    })
}

/// An Anthropic attempt waiting for its code.
struct AnthropicAttempt {
    verifier: String,
    redirect_uri: String,
}

/// The attempt of one provider.
#[derive(Default)]
struct ProviderSignIn {
    phase: Phase,
    /// Set to end the attempt's listener or poller.
    stop: Option<Arc<AtomicBool>>,
    /// Anthropic's verifier and redirect, until a code is exchanged.
    anthropic: Option<AnthropicAttempt>,
    /// xAI's code and pages while the poller waits.
    device: Option<Value>,
    /// xAI refused a request with 403 since the sign-in: an account xAI does not let use it.
    refused: bool,
}

const NO_SIGN_IN: ProviderSignIn =
    ProviderSignIn { phase: Phase::None, stop: None, anthropic: None, device: None, refused: false };
/// The two providers' attempts, by [`Provider::index`].
static PROVIDER_SIGN_IN: Mutex<[ProviderSignIn; 2]> = Mutex::new([NO_SIGN_IN, NO_SIGN_IN]);
/// One refresher per provider.
static PROVIDER_REFRESHING: [Mutex<()>; 2] = [Mutex::new(()), Mutex::new(())];

impl Engine {
    /// The `ai_signin_*` operations for Anthropic and xAI.
    fn provider_signin_request(&self, provider: Provider, op: &str, args: &Value) -> Result<Value, CoreError> {
        if op != "ai_signin_code" && args.get("code").is_some() {
            return Err(invalid("code is only for ai_signin_code"));
        }
        match op {
            "ai_signin_start" => match provider {
                Provider::Anthropic => self.anthropic_start(),
                Provider::Xai => self.xai_start(),
            },
            "ai_signin_code" => {
                if provider != Provider::Anthropic {
                    return Err(invalid("a pasted code is for the Anthropic sign-in"));
                }
                let code = args.get("code").and_then(Value::as_str).unwrap_or_default();
                self.anthropic_paste(code)
            }
            "ai_signin_status" => {
                self.register_provider_tokens(provider);
                Ok(provider_status(provider))
            }
            "ai_signin_cancel" => {
                let mut all = PROVIDER_SIGN_IN.lock().unwrap();
                let sign_in = &mut all[provider.index()];
                if let Some(stop) = sign_in.stop.take()
                    && !planted("cancel-keeps-listener")
                {
                    stop.store(true, Ordering::Release);
                }
                sign_in.phase = Phase::None;
                sign_in.anthropic = None;
                sign_in.device = None;
                Ok(json!({}))
            }
            "ai_signin_dismiss" => {
                let mut all = PROVIDER_SIGN_IN.lock().unwrap();
                let sign_in = &mut all[provider.index()];
                if matches!(sign_in.phase, Phase::Failed(_)) {
                    sign_in.phase = Phase::None;
                }
                Ok(json!({}))
            }
            "ai_signout" => {
                if !planted("sign-out-keeps-record") {
                    delete_provider_record(provider).map_err(|e| error("keyring_failed", e))?;
                }
                PROVIDER_SIGN_IN.lock().unwrap()[provider.index()].refused = false;
                Ok(json!({}))
            }
            _ => Err(error("unknown_operation", "unknown operation")),
        }
    }

    /// Err when the provider's sign-in cannot be kept: there is no keyring.
    fn keyring_for(provider: Provider) -> Result<(), CoreError> {
        match read_provider_record(provider) {
            Err(()) if !planted("signin-without-keyring") => Err(error("no_keyring", provider.no_keyring())),
            _ => Ok(()),
        }
    }

    /// Starts an Anthropic attempt: a listener on 127.0.0.1 (Anthropic's port when free) and the browser's address.
    fn anthropic_start(&self) -> Result<Value, CoreError> {
        Self::keyring_for(Provider::Anthropic)?;
        let host = if planted("anthropic-listener-any-address") { "0.0.0.0" } else { "127.0.0.1" };
        let listener = TcpListener::bind((host, anthropic_port()))
            .or_else(|_| TcpListener::bind((host, 0)))
            .map_err(|e| error("listen_failed", e.to_string()))?;
        listener.set_nonblocking(true).map_err(|e| error("listen_failed", e.to_string()))?;
        let port = listener.local_addr().map_err(|e| error("listen_failed", e.to_string()))?.port();
        let (verifier, challenge) = oauth::anthropic_pkce().map_err(|e| error("signin_failed", e))?;
        let redirect_uri = format!("http://localhost:{port}/callback");
        let endpoints = anthropic_endpoints();
        // Anthropic's flow sends the verifier as the state, as its own client does.
        let url = oauth::anthropic_authorize_url(&endpoints, &redirect_uri, &challenge, &verifier);
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut all = PROVIDER_SIGN_IN.lock().unwrap();
            let sign_in = &mut all[Provider::Anthropic.index()];
            if let Some(old) = sign_in.stop.replace(stop.clone()) {
                old.store(true, Ordering::Release);
            }
            sign_in.phase = Phase::Waiting;
            sign_in.anthropic = Some(AnthropicAttempt { verifier, redirect_uri: redirect_uri.clone() });
            sign_in.device = None;
        }
        let engine = self.clone();
        std::thread::Builder::new()
            .name("anthropic-sign-in".into())
            .spawn(move || engine.anthropic_listen(listener, stop))
            .map_err(|e| error("spawn_failed", e.to_string()))?;
        Ok(json!({"url": url, "port": port, "redirect": redirect_uri}))
    }

    /// Waits for the browser's callback until the attempt ends; then the listener closes.
    fn anthropic_listen(&self, listener: TcpListener, stop: Arc<AtomicBool>) {
        let started = Instant::now();
        while !stop.load(Ordering::Acquire) && started.elapsed() < ATTEMPT_LIMIT {
            match listener.accept() {
                Ok((stream, _)) => {
                    if self.anthropic_callback(stream) {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break,
            }
        }
        let mut all = PROVIDER_SIGN_IN.lock().unwrap();
        let sign_in = &mut all[Provider::Anthropic.index()];
        if sign_in.stop.as_ref().is_some_and(|mine| Arc::ptr_eq(mine, &stop)) {
            sign_in.stop = None;
            sign_in.anthropic = None;
            if sign_in.phase == Phase::Waiting {
                sign_in.phase = Phase::None;
            }
        }
    }

    /// One request to the Anthropic listener. True when it ended the attempt.
    fn anthropic_callback(&self, mut stream: TcpStream) -> bool {
        use std::io::{BufRead, BufReader, Read, Write};
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut line = String::new();
        let _ = BufReader::new(&stream).take(8192).read_line(&mut line);
        let answer = |stream: &mut TcpStream, status: &str| {
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{DONE_PAGE}",
                DONE_PAGE.len()
            );
        };
        let target = line.split_whitespace().nth(1).unwrap_or_default();
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != "/callback" {
            answer(&mut stream, "404 Not Found");
            return false;
        }
        let pairs: std::collections::HashMap<String, String> = oauth::query_pairs(query).into_iter().collect();
        if pairs.contains_key("error") {
            answer(&mut stream, "200 OK");
            let mut all = PROVIDER_SIGN_IN.lock().unwrap();
            let sign_in = &mut all[Provider::Anthropic.index()];
            sign_in.anthropic = None;
            sign_in.phase = Phase::Failed("Anthropic did not finish the sign-in. Nothing was saved.".to_owned());
            return true;
        }
        let Some(code) = pairs.get("code") else {
            answer(&mut stream, "400 Bad Request");
            return false;
        };
        match self.anthropic_finish(code, pairs.get("state").map(String::as_str)) {
            Ok(()) => {
                answer(&mut stream, "200 OK");
                true
            }
            // A wrong state signs nothing in and the attempt goes on: the right callback may still come.
            Err(failure) if failure.code == "wrong_state" => {
                answer(&mut stream, "400 Bad Request");
                false
            }
            Err(_) => {
                answer(&mut stream, "200 OK");
                true
            }
        }
    }

    /// `ai_signin_code`: the code or address the user pasted, exchanged as the callback would be.
    fn anthropic_paste(&self, pasted: &str) -> Result<Value, CoreError> {
        let read = oauth::read_pasted(pasted);
        let (code, state) = match read {
            Some(read) => read,
            // The planted `empty-paste-posted` sends the empty code to the token endpoint anyway.
            None if planted("empty-paste-posted")
                && PROVIDER_SIGN_IN.lock().unwrap()[Provider::Anthropic.index()].anthropic.is_some() =>
            {
                (String::new(), None)
            }
            None => return Err(error("no_code", NO_CODE)),
        };
        let result = self.anthropic_finish(&code, state.as_deref());
        // The exchange was tried: the listener has nothing left to wait for. A refused paste leaves it waiting.
        if result.as_ref().is_ok() || result.as_ref().is_err_and(|failure| failure.code == "signin_failed") {
            let stop = PROVIDER_SIGN_IN.lock().unwrap()[Provider::Anthropic.index()].stop.take();
            if let Some(stop) = stop {
                stop.store(true, Ordering::Release);
            }
        }
        result.map(|()| json!({}))
    }

    /// Exchanges a code for the waiting attempt and keeps the tokens. A state that is not the attempt's posts nothing.
    fn anthropic_finish(&self, code: &str, state: Option<&str>) -> Result<(), CoreError> {
        let attempt = {
            let mut all = PROVIDER_SIGN_IN.lock().unwrap();
            let sign_in = &mut all[Provider::Anthropic.index()];
            let Some(attempt) = &sign_in.anthropic else {
                return Err(error("no_attempt", "Start the sign-in first."));
            };
            if state.is_some_and(|state| state != attempt.verifier) && !planted("anthropic-state-not-checked") {
                return Err(error("wrong_state", "This code belongs to another sign-in. Start again."));
            }
            sign_in.anthropic.take().expect("the attempt was just seen")
        };
        let endpoints = anthropic_endpoints();
        let result = oauth::anthropic_exchange(&endpoints, code, &attempt.verifier, &attempt.verifier, &attempt.redirect_uri)
            .map_err(|failure| failure.text)
            .and_then(|tokens| {
                self.register_provider_secrets(Provider::Anthropic, &tokens);
                self.token_in_log(&tokens.access_token);
                write_provider_record(Provider::Anthropic, &provider_record(&tokens, None, None))
                    .map_err(|e| format!("The sign-in could not be kept: {e}"))
            });
        let mut all = PROVIDER_SIGN_IN.lock().unwrap();
        let sign_in = &mut all[Provider::Anthropic.index()];
        match result {
            Ok(()) => {
                sign_in.phase = Phase::None;
                sign_in.refused = false;
                Ok(())
            }
            Err(why) => {
                sign_in.phase = Phase::Failed(why.clone());
                Err(error("signin_failed", why))
            }
        }
    }

    /// Starts an xAI attempt: asks for a device code, then polls on a thread of its own.
    fn xai_start(&self) -> Result<Value, CoreError> {
        Self::keyring_for(Provider::Xai)?;
        let endpoints = xai_endpoints();
        let code = boltty_model::device::start(&endpoints).map_err(|failure| error("signin_failed", failure.text))?;
        let shown = json!({
            "user_code": code.user_code,
            "verification_uri": code.verification_uri,
            "verification_uri_complete": code.verification_uri_complete,
            "expires_in": code.expires_in,
            "interval": code.interval,
        });
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut all = PROVIDER_SIGN_IN.lock().unwrap();
            let sign_in = &mut all[Provider::Xai.index()];
            if let Some(old) = sign_in.stop.replace(stop.clone()) {
                old.store(true, Ordering::Release);
            }
            sign_in.phase = Phase::Waiting;
            sign_in.device = Some(shown.clone());
            sign_in.anthropic = None;
        }
        let engine = self.clone();
        std::thread::Builder::new()
            .name("xai-sign-in".into())
            .spawn(move || engine.xai_poll(endpoints, code, stop))
            .map_err(|e| error("spawn_failed", e.to_string()))?;
        Ok(shown)
    }

    /// Polls xAI until the user allows or refuses, the code expires, or the attempt is cancelled.
    fn xai_poll(&self, endpoints: boltty_model::device::XaiEndpoints, code: boltty_model::device::DeviceCode, stop: Arc<AtomicBool>) {
        use boltty_model::device::{Poll, SLOW_DOWN_STEP};
        let deadline = Instant::now() + Duration::from_secs(code.expires_in);
        let mut interval = code.interval;
        let outcome = loop {
            // The wait, in short steps so a cancel ends it at once, without another poll.
            let until = Instant::now() + Duration::from_secs(interval);
            while Instant::now() < until && !stop.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(50));
            }
            if stop.load(Ordering::Acquire) {
                return;
            }
            if Instant::now() >= deadline {
                break Err(XAI_EXPIRED.to_owned());
            }
            match boltty_model::device::poll(&endpoints, &code.device_code) {
                Poll::Pending => {}
                Poll::SlowDown => {
                    if !planted("slow-down-ignored") {
                        interval += SLOW_DOWN_STEP;
                    }
                }
                Poll::Denied => break Err(XAI_DENIED.to_owned()),
                Poll::Expired => break Err(XAI_EXPIRED.to_owned()),
                Poll::Failed(why) => break Err(why),
                Poll::Tokens(tokens) => {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    self.register_provider_secrets(Provider::Xai, &tokens);
                    self.token_in_log(&tokens.access_token);
                    break write_provider_record(Provider::Xai, &provider_record(&tokens, None, None))
                        .map_err(|e| format!("The sign-in could not be kept: {e}"));
                }
            }
        };
        let mut all = PROVIDER_SIGN_IN.lock().unwrap();
        let sign_in = &mut all[Provider::Xai.index()];
        if sign_in.stop.as_ref().is_some_and(|mine| Arc::ptr_eq(mine, &stop)) {
            sign_in.stop = None;
            sign_in.device = None;
            match outcome {
                Ok(()) => {
                    sign_in.phase = Phase::None;
                    sign_in.refused = false;
                }
                Err(why) => sign_in.phase = Phase::Failed(why),
            }
        }
    }

    /// The planted `token-in-log` writes a new token where the server's log goes.
    fn token_in_log(&self, token: &str) {
        if planted("token-in-log") {
            let line = format!("signed in, access token {token}\n");
            eprintln!("boltty: {}", line.trim_end());
            let _ = std::fs::create_dir_all(state_folder());
            let _ = std::fs::write(state_folder().join("server.log"), line);
        }
    }

    /// A sign-in's new tokens into the masker.
    fn register_provider_secrets(&self, provider: Provider, tokens: &oauth::SignInTokens) {
        self.register_provider_secret(provider, &tokens.access_token);
        if let Some(refresh) = &tokens.refresh_token {
            self.register_provider_secret(provider, refresh);
        }
    }

    fn register_provider_secret(&self, provider: Provider, secret: &str) {
        if secret.is_empty() || planted("token-not-masked") {
            return;
        }
        let _ = self.0.1.policy.add_literal(provider.secret_name(), secret);
    }

    /// A provider's stored tokens into the masker.
    fn register_provider_tokens(&self, provider: Provider) {
        if let Ok(Some(record)) = read_provider_record(provider) {
            for token in ["access_token", "refresh_token"] {
                self.register_provider_secret(provider, record[token].as_str().unwrap_or_default());
            }
        }
    }

    /// The access token to send through a provider's sign-in and the API it is for: the record's, refreshed first
    /// once a refresh is due, or after the API refused `refused` (the token that was sent). One refresher per provider
    /// at a time; a second asker waits and then uses what the first got.
    pub(super) fn provider_token(&self, provider: Provider, refused: Option<&str>) -> Result<(String, String), CoreError> {
        let ended = || error("sign_in_ended", provider.ended());
        let read = || -> Result<Value, CoreError> {
            match read_provider_record(provider) {
                Ok(Some(record)) if record["ended"] == true => Err(ended()),
                Ok(Some(record)) => Ok(record),
                Ok(None) => Err(error(
                    "no_key",
                    format!("Not signed in with {}: sign in on Accounts & models", provider.name()),
                )),
                Err(()) => Err(error("no_keyring", provider.no_keyring())),
            }
        };
        let due = |record: &Value| record["expires_at"].as_u64().is_none_or(|at| now() >= at);
        let record = read()?;
        let access = record["access_token"].as_str().unwrap_or_default().to_owned();
        if !due(&record) && refused.is_none_or(|sent| sent != access) {
            for token in ["access_token", "refresh_token"] {
                self.register_provider_secret(provider, record[token].as_str().unwrap_or_default());
            }
            return Ok((access, provider.api()));
        }
        let _one = if planted("two-refreshers") { None } else { Some(PROVIDER_REFRESHING[provider.index()].lock().unwrap()) };
        // Another asker may have refreshed while this one waited.
        let record = read()?;
        let current = record["access_token"].as_str().unwrap_or_default();
        if current != access && !due(&record) {
            return Ok((current.to_owned(), provider.api()));
        }
        let old_refresh = record["refresh_token"].as_str().unwrap_or_default();
        let refreshed = match provider {
            Provider::Anthropic => oauth::anthropic_refresh(&anthropic_endpoints(), old_refresh),
            Provider::Xai => boltty_model::device::refresh(&xai_endpoints(), old_refresh),
        };
        match refreshed {
            Ok(tokens) => {
                self.register_provider_secrets(provider, &tokens);
                let updated = provider_record(&tokens, Some(old_refresh), record["email"].as_str());
                write_provider_record(provider, &updated).map_err(|e| error("keyring_failed", e))?;
                Ok((tokens.access_token, provider.api()))
            }
            Err(failure) if oauth::sign_in_ended(&failure) => {
                // The tokens are unusable: they leave the record, which keeps the email (the card says the sign-in
                // ended). The planted `ended-not-shown` leaves the record as it was.
                if !planted("ended-not-shown") {
                    let kept = json!({"email": record["email"], "ended": true});
                    write_provider_record(provider, &kept).map_err(|e| error("keyring_failed", e))?;
                }
                Err(ended())
            }
            Err(failure) => Err(error("model_failed", failure.text)),
        }
    }

    /// The model to ask for an entry reached through a sign-in (`auth` `anthropic` or `xai`): the entry's model id at the
    /// provider's API, with the sign-in's token. None for any other entry.
    pub(super) fn signin_target(&self, auth: Option<&str>, name: &str, model_id: &str, protocol: boltty_model::Protocol) -> Result<Option<boltty_model::Model>, CoreError> {
        let provider = match auth {
            Some("anthropic") => Provider::Anthropic,
            Some("xai") => Provider::Xai,
            _ => return Ok(None),
        };
        let (token, api) = self.provider_token(provider, None)?;
        Ok(Some(boltty_model::Model {
            name: name.to_owned(),
            protocol,
            url: api,
            model: model_id.to_owned(),
            cloud: true,
            key: Some(token),
            route: provider.route(),
        }))
    }

    /// After a sign-in's request was refused with `status`: for 401, a fresh token to ask once more with (one refresh,
    /// shared with any other asker); None when the answer stands. An xAI 403 marks the sign-in as refused, with no
    /// retry.
    pub(super) fn signin_retry(&self, target: &boltty_model::Model, status: Option<u16>) -> Result<Option<String>, CoreError> {
        use boltty_model::routes::Route;
        match (target.route, status) {
            (Route::XaiSignIn, Some(403)) => {
                PROVIDER_SIGN_IN.lock().unwrap()[Provider::Xai.index()].refused = true;
                if planted("xai-403-retried") {
                    return Ok(target.key.clone());
                }
                Ok(None)
            }
            (Route::ChatGpt, Some(401)) => self.chatgpt_token(target.key.as_deref()).map(|(token, _)| Some(token)),
            (Route::AnthropicSignIn, Some(401)) => {
                self.provider_token(Provider::Anthropic, target.key.as_deref()).map(|(token, _)| Some(token))
            }
            (Route::XaiSignIn, Some(401)) => {
                self.provider_token(Provider::Xai, target.key.as_deref()).map(|(token, _)| Some(token))
            }
            _ => Ok(None),
        }
    }

    /// `ai_provider_test` for a sign-in's card (`owner` `signin/anthropic` or `signin/xai`): the model list with the
    /// sign-in's token. None for any other owner.
    pub(super) fn signin_provider_test(
        &self,
        owner: &str,
        limits: &boltty_model::Limits,
    ) -> Result<Option<(Value, Vec<boltty_model::Listed>)>, CoreError> {
        let (provider, protocol) = match owner {
            "signin/anthropic" => (Provider::Anthropic, boltty_model::Protocol::Anthropic),
            "signin/xai" => (Provider::Xai, boltty_model::Protocol::Responses),
            _ => return Ok(None),
        };
        let (token, api) = self.provider_token(provider, None)?;
        let target = boltty_model::Model {
            name: provider.name().to_owned(),
            protocol,
            url: api,
            model: String::new(),
            cloud: true,
            key: Some(token),
            route: provider.route(),
        };
        let started = Instant::now();
        // The one list a Test reads, with each model's context window, which the caller keeps: nothing asks the
        // provider again for them.
        let listed = boltty_model::list_models_sized(&target, limits, &boltty_model::Cancel::default())
            .map_err(|e| error("failed", e.text()))?;
        let models: Vec<&str> = listed.iter().map(|item| item.id.as_str()).collect();
        let answer = json!({"ms": started.elapsed().as_millis() as u64, "models": models});
        Ok(Some((answer, listed)))
    }

    /// Every sign-in's stored tokens into the masker.
    pub(super) fn register_all_signin_tokens(&self) {
        self.register_signin_tokens();
        self.register_provider_tokens(Provider::Anthropic);
        self.register_provider_tokens(Provider::Xai);
    }
}

/// `ai_signin_status` for Anthropic or xAI: the attempt's phase, or what the record says (never a token).
fn provider_status(provider: Provider) -> Value {
    let (phase, device, refused) = {
        let all = PROVIDER_SIGN_IN.lock().unwrap();
        let sign_in = &all[provider.index()];
        (sign_in.phase.clone(), sign_in.device.clone(), sign_in.refused)
    };
    match phase {
        Phase::Waiting => {
            let mut status = json!({"state": "waiting"});
            if let Some(Value::Object(device)) = device {
                for key in ["user_code", "verification_uri", "verification_uri_complete"] {
                    status[key] = device.get(key).cloned().unwrap_or(Value::Null);
                }
            }
            return status;
        }
        Phase::Failed(why) => return json!({"state": "failed", "reason": why}),
        Phase::None => {}
    }
    match read_provider_record(provider) {
        Ok(Some(record)) if record["ended"] == true => json!({"state": "ended", "email": record["email"]}),
        Ok(Some(_)) if refused => json!({"state": "refused", "reason": boltty_model::routes::XAI_NOT_ELIGIBLE}),
        Ok(Some(record)) => json!({"state": "signed_in", "email": record["email"]}),
        Ok(None) => json!({"state": "none", "keyring": "available"}),
        Err(()) => json!({"state": "none", "keyring": "missing"}),
    }
}
