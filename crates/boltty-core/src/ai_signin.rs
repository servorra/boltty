//! The ChatGPT sign-in in the session server (Accounts & models, `ai_signin_*`): one attempt at a time through a
//! listener on 127.0.0.1, the tokens kept in one keyring record, and one refresher.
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
        fields(args, &[])?;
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
        self.register_signin_tokens();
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
