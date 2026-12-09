//! The model client for Boltty's AI help: one streamed answer from a model the user configured, over the
//! OpenAI-compatible chat completions protocol (LM Studio, Ollama, OpenRouter and most providers) or Anthropic
//! Messages.
//!
//! Blocking, one request per call, on the caller's thread: no async runtime. Every limit is the caller's
//! ([`Limits`], with Boltty's defaults); a request ends when its answer does, when a limit is reached, or within
//! 50 ms of [`Cancel::cancel`], and its connection closes then, so the server stops too. Errors are the text the user
//! reads, saying what failed and how to fix it.
//!
//! A key is sent only in its protocol's header, only over https unless the server is on this machine, and never
//! appears in an error.

pub mod device;
mod cache;
mod faults;
mod http;
pub mod oauth;
pub mod prompt_stack;
mod retry;
pub mod routes;
mod sse;
mod turn;

pub use cache::{Part, Request, Tool, ToolChoice, Turn, body, sha256_hex};
pub use retry::{DEFAULT_RETRIES, LONGEST_WAIT};
pub use turn::{Call, Listed, TurnAnswer, Usage, Waiting, ask_turn, list_models_sized};

use std::{
    fmt,
    net::IpAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use http::Stop;

/// The most an error reply's body is read, for its message.
pub(crate) const ERROR_BODY_LIMIT: usize = 64 * 1024;
/// The most a model list may take.
pub(crate) const LIST_LIMIT: usize = 4 * 1024 * 1024;

/// The protocol a model's server speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    OpenAi,
    Anthropic,
    /// OpenAI's Responses API, the only one a ChatGPT plan's sign-in may use.
    Responses,
}

/// A model as the config describes it, with its key when it has one.
#[derive(Clone)]
pub struct Model {
    /// The model's name in the config, used in messages (`local-fast`).
    pub name: String,
    pub protocol: Protocol,
    /// The address as the config holds it: `http://localhost:1234/v1` (OpenAI) or `https://api.anthropic.com`.
    pub url: String,
    /// The model's id on its server (`qwen3-coder-30b-a3b`).
    pub model: String,
    /// A cloud provider's model, as opposed to a local server's: it may only be reached over https off this machine.
    pub cloud: bool,
    /// The key, or a sign-in's access token on a sign-in route.
    pub key: Option<String>,
    /// How the request carries `key`: in the protocol's key header, or as a sign-in's bearer.
    pub route: routes::Route,
}

impl fmt::Debug for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Model")
            .field("name", &self.name)
            .field("protocol", &self.protocol)
            .field("url", &self.url)
            .field("model", &self.model)
            .field("cloud", &self.cloud)
            .field("key", &self.key.as_ref().map(|_| "(set)"))
            .field("route", &self.route)
            .finish()
    }
}

/// How long and how much one answer may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub connect: Duration,
    /// From the start of the request to the answer's first word.
    pub first_word: Duration,
    /// Between one word and the next.
    pub idle: Duration,
    /// For the whole answer.
    pub answer: Duration,
    /// The longest answer, in bytes; a longer one is cut there.
    pub answer_bytes: usize,
    /// Sent to the server as `max_tokens`.
    pub max_tokens: u32,
}

impl Default for Limits {
    /// Boltty's defaults (the AI help plan's settings table).
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(5),
            first_word: Duration::from_secs(60),
            idle: Duration::from_secs(30),
            answer: Duration::from_secs(300),
            answer_bytes: 64 * 1024,
            max_tokens: 4096,
        }
    }
}

/// Who wrote a message of the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub text: String,
}

/// What the model is asked: its instructions and the conversation, the user's question last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub system: String,
    pub messages: Vec<Message>,
}

/// How an answer ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Done,
    /// Longer than [`Limits::answer_bytes`]: the text holds what fitted.
    Cut,
    Failed,
    Cancelled,
}

/// An answer as it ended: on failure or cancel, `text` holds what came before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub state: State,
    pub error: Option<String>,
    /// From the start to the first word, when one came.
    pub first_word: Option<Duration>,
    pub elapsed: Duration,
    /// The server's status when it refused the request (401 for a token it no longer takes).
    pub status: Option<u16>,
}

/// Stops a request from another thread.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// The deadlines and the cancel, looked at between reads.
pub(crate) struct Watch {
    cancel: Cancel,
    limits: Limits,
    pub(crate) start: Instant,
    pub(crate) first_word: Option<Instant>,
    last_word: Option<Instant>,
}

impl Watch {
    pub(crate) fn new(cancel: &Cancel, limits: Limits) -> Self {
        Self { cancel: cancel.clone(), limits, start: Instant::now(), first_word: None, last_word: None }
    }

    pub(crate) fn word(&mut self) {
        let now = Instant::now();
        self.first_word.get_or_insert(now);
        self.last_word = Some(now);
    }

    /// Err when the request must stop now.
    pub(crate) fn check(&self) -> Result<(), Stop> {
        if self.cancel.is_cancelled() && !faults::planted("model-cancel-noop") {
            return Err(Stop::Cancelled);
        }
        let limits = &self.limits;
        if self.start.elapsed() > limits.answer {
            return Err(Stop::Failed(format!(
                "The model took longer than {} s to answer",
                limits.answer.as_secs()
            )));
        }
        match self.last_word {
            None if self.start.elapsed() > limits.first_word => Err(Stop::NoAnswer(format!(
                "The model did not start answering within {} s",
                limits.first_word.as_secs()
            ))),
            Some(last) if last.elapsed() > limits.idle && !faults::planted("model-no-idle-timeout") => {
                Err(Stop::Failed(format!("The model stopped answering ({} s without a word)", limits.idle.as_secs())))
            }
            _ => Ok(()),
        }
    }
}

/// Whether a host is this machine, the only place a key may travel over plain http.
fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// The connection for one request to `path` under the model's url, with the protocol's headers and the key.
pub(crate) fn open(
    model: &Model,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    limits: &Limits,
    watch: &Watch,
) -> Result<http::Reply, Stop> {
    let endpoint = http::endpoint(&model.url).map_err(Stop::Failed)?;
    if (model.cloud || model.key.is_some())
        && !endpoint.tls
        && !is_loopback(&endpoint.host)
        && !faults::planted("cloud-plain-http-allowed")
    {
        return Err(Stop::Failed(format!(
            "{} sends its key only over https: change its endpoint to https:// in Accounts & models",
            model.name
        )));
    }
    let key = model.key.as_deref();
    let mut headers: Vec<(&str, &str)> = vec![("Accept", "application/json, text/event-stream")];
    if body.is_some() {
        headers.push(("Content-Type", "application/json"));
    }
    let route_headers = routes::headers(model);
    headers.extend(route_headers.iter().map(|(name, value)| (*name, value.as_str())));
    let mut path = format!("{}{path}", endpoint.path);
    // The planted `key-in-query` puts the key in the address too.
    if faults::planted("key-in-query")
        && let Some(key) = key
    {
        path.push_str(&format!("?key={key}"));
    }
    loop {
        watch.check()?;
        let attempt = http::connect(&endpoint, &model.url, limits.connect).and_then(|mut conn| {
            http::send(&mut conn, &endpoint, method, &path, &headers, body)?;
            Ok(conn)
        });
        match attempt {
            Ok(conn) => return http::reply(conn, watch),
            Err(Stop::Failed(_) | Stop::Refused(_) | Stop::NoAnswer(_)) if faults::planted("model-retry-forever") => {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(stop) => return Err(stop),
        }
    }
}

/// The message for a reply that is not a success.
pub(crate) fn status_error(model: &Model, status: u16) -> String {
    if let Some(text) = routes::status_error(model, status) {
        return text;
    }
    match status {
        401 | 403 => format!("{} refused the key ({status}): change it in Accounts & models", model.name),
        404 => format!("Model {} was not found at {}", model.model, model.url),
        _ => format!("The model server failed ({status})"),
    }
}

/// The request body for a streamed answer.
fn request_body(model: &Model, question: &Question, limits: &Limits) -> Vec<u8> {
    let role = |role: Role| match role {
        Role::User => "user",
        Role::Assistant => "assistant",
    };
    let turns = question.messages.iter().map(|m| json!({"role": role(m.role), "content": m.text}));
    let body = match model.protocol {
        Protocol::OpenAi => json!({
            "model": model.model,
            "stream": true,
            "max_tokens": limits.max_tokens,
            "messages": std::iter::once(json!({"role": "system", "content": question.system}))
                .chain(turns)
                .collect::<Vec<_>>(),
        }),
        // A key sends the system text as one string; a sign-in as text blocks, the fixed line first.
        Protocol::Anthropic => json!({
            "model": model.model,
            "stream": true,
            "max_tokens": limits.max_tokens,
            "system": if model.route.signed_in() {
                routes::system_blocks(model.route, &question.system)
                    .into_iter()
                    .map(|text| json!({"type": "text", "text": text}))
                    .collect::<Vec<_>>()
                    .into()
            } else {
                json!(question.system)
            },
            "messages": turns.collect::<Vec<_>>(),
        }),
        // A ChatGPT plan's limits: no stored response, a stream, the instructions in their own field (no system
        // item), and no max_output_tokens, temperature or top_p (the planted `responses-sends-max-tokens` sends one).
        Protocol::Responses => {
            let mut body = json!({
                "model": model.model,
                "stream": true,
                "store": false,
                "instructions": question.system,
                "input": turns.collect::<Vec<_>>(),
            });
            if faults::planted("responses-sends-max-tokens") {
                body["max_output_tokens"] = json!(limits.max_tokens);
            }
            body
        }
    };
    serde_json::to_vec(&body).expect("a JSON value serializes")
}

/// Asks the model and streams its answer: `on_text` gets each piece as it arrives, and the answer is returned when
/// it ends, however it ends.
pub fn ask(
    model: &Model,
    question: &Question,
    limits: &Limits,
    cancel: &Cancel,
    on_text: &mut dyn FnMut(&str),
) -> Answer {
    let mut watch = Watch::new(cancel, *limits);
    let mut text = String::new();
    let outcome = stream(model, question, limits, &mut watch, &mut text, on_text);
    let status = match &outcome {
        Err(Stop::Status(status, _)) => Some(*status),
        _ => None,
    };
    let (state, error) = match outcome {
        Ok(state) => (state, None),
        Err(Stop::Cancelled) => (State::Cancelled, None),
        Err(stop) => (State::Failed, stop.text()),
    };
    Answer {
        text,
        state,
        error,
        first_word: watch.first_word.map(|at| at - watch.start),
        elapsed: watch.start.elapsed(),
        status,
    }
}

fn stream(
    model: &Model,
    question: &Question,
    limits: &Limits,
    watch: &mut Watch,
    text: &mut String,
    on_text: &mut dyn FnMut(&str),
) -> Result<State, Stop> {
    let path = match model.protocol {
        Protocol::OpenAi => "/chat/completions",
        Protocol::Anthropic => "/v1/messages",
        Protocol::Responses => "/responses",
    };
    let body = request_body(model, question, limits);
    let mut reply = open(model, "POST", path, Some(&body), limits, watch)?;
    if !(200..300).contains(&reply.status) {
        let body = reply.body(ERROR_BODY_LIMIT, watch)?;
        if faults::planted("model-ignore-status") {
            text.push_str(&String::from_utf8_lossy(&body));
            return Ok(State::Done);
        }
        return Err(Stop::Status(reply.status, status_error(model, reply.status)));
    }
    let mut lines = sse::Lines::default();
    let mut held: Option<String> = None;
    let drop_last = faults::planted("model-drop-last-chunk");
    let cap = if faults::planted("model-no-cap") { usize::MAX } else { limits.answer_bytes };
    loop {
        let Some(piece) = reply.next(watch)? else {
            // The connection ended without the protocol's end mark: what came is the answer.
            return Ok(State::Done);
        };
        for (number, line) in lines.push(&piece) {
            let event = match model.protocol {
                Protocol::OpenAi => sse::openai(&line),
                Protocol::Anthropic => sse::anthropic(&line),
                Protocol::Responses => sse::responses(&line),
            };
            let event = match event {
                Ok(event) => event,
                Err(sse::Unreadable) => {
                    if faults::planted("model-panic-on-bad-sse") {
                        panic!("unreadable line {number} from the model server");
                    }
                    return Err(Stop::Failed(format!(
                        "The model server sent a reply Boltty cannot read (line {number})"
                    )));
                }
            };
            match event {
                sse::Event::Nothing => {}
                sse::Event::End => return Ok(State::Done),
                sse::Event::Error(message) => {
                    return Err(Stop::Failed(format!("The model server failed: {message}")));
                }
                sse::Event::Text(piece) => {
                    if piece.is_empty() {
                        continue;
                    }
                    watch.word();
                    let piece = if drop_last { held.replace(piece) } else { Some(piece) };
                    let Some(piece) = piece else { continue };
                    let room = cap.saturating_sub(text.len());
                    if piece.len() > room {
                        let mut end = room;
                        while !piece.is_char_boundary(end) {
                            end -= 1;
                        }
                        text.push_str(&piece[..end]);
                        on_text(&piece[..end]);
                        return Ok(State::Cut);
                    }
                    text.push_str(&piece);
                    on_text(&piece);
                }
            }
        }
    }
}

/// Why a model list could not be read, with the text the user reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListError {
    /// Nothing is listening at the address.
    Refused(String),
    /// No answer within the limit.
    NoAnswer(String),
    /// The server answered with this status.
    Status(u16, String),
    Other(String),
}

impl ListError {
    pub fn text(&self) -> &str {
        match self {
            ListError::Refused(text) | ListError::NoAnswer(text) | ListError::Status(_, text) | ListError::Other(text) => {
                text
            }
        }
    }
}

/// The model ids the server offers (`/models`), in its order.
pub fn list_models(model: &Model, limits: &Limits, cancel: &Cancel) -> Result<Vec<String>, String> {
    list_models_why(model, limits, cancel).map_err(|error| error.text().to_owned())
}

/// As [`list_models`], saying why it failed: what a provider's Test turns into its own sentence.
pub fn list_models_why(model: &Model, limits: &Limits, cancel: &Cancel) -> Result<Vec<String>, ListError> {
    let watch = Watch::new(cancel, *limits);
    let path = match model.protocol {
        Protocol::OpenAi | Protocol::Responses => "/models",
        Protocol::Anthropic => "/v1/models",
    };
    let listed = (|| {
        let mut reply = open(model, "GET", path, None, limits, &watch)?;
        if !(200..300).contains(&reply.status) {
            return Err(Stop::Status(reply.status, status_error(model, reply.status)));
        }
        let body = reply.body(LIST_LIMIT, &watch)?;
        let unreadable = || Stop::Failed("The model server sent a model list Boltty cannot read".into());
        let value: Value = serde_json::from_slice(&body).map_err(|_| unreadable())?;
        value["data"]
            .as_array()
            .ok_or_else(unreadable)?
            .iter()
            .map(|entry| entry["id"].as_str().map(str::to_owned).ok_or_else(unreadable))
            .collect()
    })();
    listed.map_err(|stop| match stop {
        Stop::Cancelled => ListError::Other("Cancelled".to_owned()),
        Stop::Failed(error) => ListError::Other(error),
        Stop::Refused(error) => ListError::Refused(error),
        Stop::NoAnswer(error) => ListError::NoAnswer(error),
        Stop::Status(status, error) => ListError::Status(status, error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_travels_over_plain_http_only_to_this_machine() {
        assert!(is_loopback("localhost"));
        assert!(is_loopback("127.0.0.1"));
        assert!(is_loopback("::1"));
        assert!(!is_loopback("10.0.0.2"));
        assert!(!is_loopback("example.com"));
    }

    #[test]
    fn a_model_debug_print_holds_no_key() {
        let model = Model {
            name: "cloud-large".into(),
            protocol: Protocol::OpenAi,
            url: "https://openrouter.ai/api/v1".into(),
            model: "m".into(),
            cloud: true,
            key: Some("fixture-key-value".into()),
            route: routes::Route::Key,
        };
        assert!(!format!("{model:?}").contains("fixture-key-value"));
    }
}
