//! One turn of a conversation with tools: the answer streamed as text, the tool calls the model asks for, and the
//! provider's token counts (with what came from its cache), for the three protocols; the retries around it; and a
//! model list that keeps the context window each model reports.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::{
    Answer, Cancel, ERROR_BODY_LIMIT, LIST_LIMIT, ListError, Limits, Model, Protocol, State, Watch,
    cache::{self, Request},
    faults,
    http::Stop,
    open, retry, sse, status_error,
};

/// A tool call the model asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub id: String,
    pub name: String,
    /// The arguments as the model wrote them (JSON text).
    pub input: String,
}

/// The provider's token counts for one answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Every input token, those read from the cache included.
    pub input: u64,
    pub output: u64,
    /// Input tokens read from the provider's cache.
    pub cache_read: u64,
    /// Input tokens written to it (Anthropic).
    pub cache_write: u64,
}

impl Usage {
    /// The share of the input that came from the cache, in whole percent.
    pub fn cache_share(&self) -> u32 {
        (self.cache_read * 100).checked_div(self.input).unwrap_or(0) as u32
    }
}

/// How one turn ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnAnswer {
    /// The text, how it ended and the times, as [`crate::ask`] gives them.
    pub answer: Answer,
    pub calls: Vec<Call>,
    pub usage: Option<Usage>,
    /// A refusal's `retry-after` header and its body (cut), for the retry verdict.
    pub retry_after: Option<String>,
    pub error_body: String,
    /// The provider asked for a wait longer than [`retry::LONGEST_WAIT`], in seconds: not waited.
    pub wait_asked: Option<u64>,
}

/// A wait between tries, for the user's line ("Rate limited, trying again in 12 s").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waiting {
    /// The whole seconds left.
    pub seconds: u64,
    /// The retry this wait is before, from 1.
    pub retry: u32,
    pub status: u16,
}

/// Streams one turn of `request`, retrying a rate limit up to `max_retries` times, with `on_wait` told each second of
/// a wait. A cancel ends a wait at once.
pub fn ask_turn(
    model: &Model,
    request: &Request,
    limits: &Limits,
    cancel: &Cancel,
    max_retries: u32,
    on_text: &mut dyn FnMut(&str),
    on_wait: &mut dyn FnMut(Waiting),
) -> TurnAnswer {
    let mut retries = 0;
    loop {
        if retries > 0 && cancel.is_cancelled() {
            let mut turn = ask_once(model, request, limits, cancel, on_text);
            turn.answer.state = State::Cancelled;
            return turn;
        }
        let mut turn = ask_once(model, request, limits, cancel, on_text);
        let Some(status) = turn.answer.status.filter(|_| turn.answer.text.is_empty() && turn.calls.is_empty()) else {
            return turn;
        };
        let verdict = retry::verdict(
            status,
            turn.retry_after.as_deref(),
            &turn.error_body,
            retries,
            max_retries,
            std::time::SystemTime::now(),
            retry::jitter(),
        );
        match verdict {
            retry::Verdict::Stop => {
                if turn.error_body.contains("enforced_spend_limit_reached") {
                    turn.answer.error = Some(format!(
                        "{} answered that the account's spend limit is reached: requests fail until its access resumes",
                        model.name
                    ));
                } else if matches!(status, 429 | 529) {
                    turn.answer.error = Some(format!(
                        "{} is rate limited ({status}): it still refused after {retries} retries. Try again later.",
                        model.name
                    ));
                }
                return turn;
            }
            retry::Verdict::TooLong(wait) => {
                let seconds = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
                turn.wait_asked = Some(seconds);
                turn.answer.error = Some(format!("{} asks to wait {seconds} seconds", model.name));
                return turn;
            }
            retry::Verdict::Retry(wait) => {
                retries += 1;
                let waited = retry::wait(wait, cancel, &mut |seconds| {
                    on_wait(Waiting { seconds, retry: retries, status });
                });
                if !waited {
                    turn.answer.state = State::Cancelled;
                    turn.answer.error = None;
                    return turn;
                }
            }
        }
    }
}

/// One try of a turn.
fn ask_once(
    model: &Model,
    request: &Request,
    limits: &Limits,
    cancel: &Cancel,
    on_text: &mut dyn FnMut(&str),
) -> TurnAnswer {
    let mut watch = Watch::new(cancel, *limits);
    let mut read = Read::default();
    let outcome = stream(model, request, limits, &mut watch, &mut read, on_text);
    let status = match &outcome {
        Err(Stop::Status(status, _)) => Some(*status),
        _ => None,
    };
    let (state, error) = match outcome {
        Ok(state) => (state, None),
        Err(Stop::Cancelled) => (State::Cancelled, None),
        Err(stop) => (State::Failed, stop.text()),
    };
    let calls = read.calls.into_values().filter(|call| !call.name.is_empty()).collect();
    TurnAnswer {
        answer: Answer {
            text: read.text,
            state,
            error,
            first_word: watch.first_word.map(|at| at - watch.start),
            elapsed: watch.start.elapsed(),
            status,
        },
        calls,
        usage: read.usage,
        retry_after: read.retry_after,
        error_body: read.error_body,
        wait_asked: None,
    }
}

/// What a stream has said so far.
#[derive(Default)]
struct Read {
    text: String,
    /// Tool calls by their place in the answer.
    calls: BTreeMap<u64, Call>,
    usage: Option<Usage>,
    retry_after: Option<String>,
    error_body: String,
}

/// What one line of a stream says.
enum Line {
    Nothing,
    Text(String),
    End,
    Error(String),
}

fn number(value: &Value) -> u64 {
    value.as_u64().unwrap_or(0)
}

impl Read {
    fn usage(&mut self) -> &mut Usage {
        self.usage.get_or_insert_with(Usage::default)
    }

    /// A line of an Anthropic Messages stream.
    fn anthropic(&mut self, value: &Value) -> Line {
        match value["type"].as_str() {
            Some("message_start") => {
                let usage = &value["message"]["usage"];
                let (read, write) = (number(&usage["cache_read_input_tokens"]), number(&usage["cache_creation_input_tokens"]));
                let counted = self.usage();
                counted.cache_read = read;
                counted.cache_write = write;
                counted.input = number(&usage["input_tokens"]) + read + write;
                counted.output = number(&usage["output_tokens"]);
                Line::Nothing
            }
            Some("content_block_start") => {
                let block = &value["content_block"];
                if block["type"] == "tool_use" {
                    self.calls.insert(
                        number(&value["index"]),
                        Call {
                            id: block["id"].as_str().unwrap_or_default().to_owned(),
                            name: block["name"].as_str().unwrap_or_default().to_owned(),
                            input: String::new(),
                        },
                    );
                }
                Line::Nothing
            }
            Some("content_block_delta") => {
                let delta = &value["delta"];
                if let Some(json) = delta["partial_json"].as_str() {
                    if let Some(call) = self.calls.get_mut(&number(&value["index"])) {
                        call.input.push_str(json);
                    }
                    return Line::Nothing;
                }
                delta["text"].as_str().map_or(Line::Nothing, |text| Line::Text(text.to_owned()))
            }
            Some("message_delta") => {
                let usage = &value["usage"];
                if let Some(output) = usage["output_tokens"].as_u64() {
                    self.usage().output = output;
                }
                Line::Nothing
            }
            Some("message_stop") => Line::End,
            Some("error") => Line::Error(value["error"]["message"].as_str().unwrap_or("no message").to_owned()),
            _ => Line::Nothing,
        }
    }

    /// A line of an OpenAI-compatible chat stream.
    fn openai(&mut self, value: &Value) -> Line {
        if value.get("error").is_some() {
            return Line::Error(value["error"]["message"].as_str().unwrap_or("no message").to_owned());
        }
        let usage = &value["usage"];
        if usage.is_object() {
            let counted = self.usage();
            counted.input = number(&usage["prompt_tokens"]);
            counted.output = number(&usage["completion_tokens"]);
            counted.cache_read = number(&usage["prompt_tokens_details"]["cached_tokens"]);
        }
        let delta = &value["choices"][0]["delta"];
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            let entry = self.calls.entry(number(&call["index"])).or_insert_with(|| Call {
                id: String::new(),
                name: String::new(),
                input: String::new(),
            });
            if let Some(id) = call["id"].as_str() {
                entry.id = id.to_owned();
            }
            if let Some(name) = call["function"]["name"].as_str() {
                entry.name.push_str(name);
            }
            if let Some(arguments) = call["function"]["arguments"].as_str() {
                entry.input.push_str(arguments);
            }
        }
        delta["content"].as_str().map_or(Line::Nothing, |text| Line::Text(text.to_owned()))
    }

    /// A line of an OpenAI Responses stream.
    fn responses(&mut self, value: &Value) -> Line {
        match value["type"].as_str() {
            Some("response.output_text.delta") => {
                value["delta"].as_str().map_or(Line::Nothing, |text| Line::Text(text.to_owned()))
            }
            Some("response.output_item.done") if value["item"]["type"] == "function_call" => {
                let item = &value["item"];
                let at = number(&value["output_index"]);
                self.calls.insert(
                    at,
                    Call {
                        id: item["call_id"].as_str().unwrap_or_default().to_owned(),
                        name: item["name"].as_str().unwrap_or_default().to_owned(),
                        input: item["arguments"].as_str().unwrap_or_default().to_owned(),
                    },
                );
                Line::Nothing
            }
            Some("response.completed") => {
                let usage = &value["response"]["usage"];
                if usage.is_object() {
                    let counted = self.usage();
                    counted.input = number(&usage["input_tokens"]);
                    counted.output = number(&usage["output_tokens"]);
                    counted.cache_read = number(&usage["input_tokens_details"]["cached_tokens"]);
                }
                Line::End
            }
            Some("response.failed" | "error") => {
                let message = value["response"]["error"]["message"].as_str().or_else(|| value["message"].as_str());
                Line::Error(message.unwrap_or("the answer failed").to_owned())
            }
            _ => Line::Nothing,
        }
    }
}

fn stream(
    model: &Model,
    request: &Request,
    limits: &Limits,
    watch: &mut Watch,
    read: &mut Read,
    on_text: &mut dyn FnMut(&str),
) -> Result<State, Stop> {
    let path = match model.protocol {
        Protocol::OpenAi => "/chat/completions",
        Protocol::Anthropic => "/v1/messages",
        Protocol::Responses => "/responses",
    };
    let body = cache::body(model, request, limits);
    let mut reply = open(model, "POST", path, Some(&body), limits, watch)?;
    if !(200..300).contains(&reply.status) {
        read.retry_after = reply.retry_after.clone();
        let body = reply.body(ERROR_BODY_LIMIT, watch)?;
        read.error_body = String::from_utf8_lossy(&body).into_owned();
        return Err(Stop::Status(reply.status, status_error(model, reply.status)));
    }
    let mut lines = sse::Lines::default();
    let cap = limits.answer_bytes;
    loop {
        let Some(piece) = reply.next(watch)? else {
            return Ok(State::Done);
        };
        for (number, line) in lines.push(&piece) {
            if line.contains('\u{0}') {
                return Err(Stop::Failed(format!("The model server sent a reply Boltty cannot read (line {number})")));
            }
            let Some(payload) = line.strip_prefix("data:").map(str::trim_start) else { continue };
            if payload.trim() == "[DONE]" {
                return Ok(State::Done);
            }
            let value: Value = serde_json::from_str(payload)
                .ok()
                .filter(Value::is_object)
                .ok_or_else(|| Stop::Failed(format!("The model server sent a reply Boltty cannot read (line {number})")))?;
            let said = match model.protocol {
                Protocol::Anthropic => read.anthropic(&value),
                Protocol::OpenAi => read.openai(&value),
                Protocol::Responses => read.responses(&value),
            };
            match said {
                Line::Nothing => {}
                Line::End => return Ok(State::Done),
                Line::Error(message) => return Err(Stop::Failed(format!("The model server failed: {message}"))),
                Line::Text(piece) => {
                    if piece.is_empty() {
                        continue;
                    }
                    watch.word();
                    let room = cap.saturating_sub(read.text.len());
                    if piece.len() > room {
                        let mut end = room;
                        while !piece.is_char_boundary(end) {
                            end -= 1;
                        }
                        read.text.push_str(&piece[..end]);
                        on_text(&piece[..end]);
                        return Ok(State::Cut);
                    }
                    read.text.push_str(&piece);
                    on_text(&piece);
                }
            }
        }
    }
}

/// A listed model and the context window its provider reports, in tokens: Anthropic's `max_input_tokens` (null for
/// none), xAI's and others' `context_length`, or `context_window`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    pub window: Option<u64>,
}

/// The models the server offers, in its order, with their windows when reported.
pub fn list_models_sized(model: &Model, limits: &Limits, cancel: &Cancel) -> Result<Vec<Listed>, ListError> {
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
            .map(|entry| {
                let id = entry["id"].as_str().ok_or_else(unreadable)?.to_owned();
                let mut window = ["max_input_tokens", "context_length", "context_window"]
                    .iter()
                    .find_map(|key| entry[*key].as_u64())
                    .filter(|tokens| *tokens > 0);
                // The planted `window-null-as-zero` reads Anthropic's null as a window of 0 tokens.
                if faults::planted("window-null-as-zero") && entry.get("max_input_tokens").is_some_and(Value::is_null) {
                    window = Some(0);
                }
                Ok(Listed { id, window })
            })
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
    use serde_json::json;

    #[test]
    fn anthropic_tool_calls_and_usage_are_read() {
        let mut read = Read::default();
        let lines = [
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 10, "cache_read_input_tokens": 80,
                "cache_creation_input_tokens": 10, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "toolu_1",
                "name": "read_block", "input": {}}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta",
                "partial_json": "{\"number\""}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": ": 2}"}}),
            json!({"type": "message_delta", "usage": {"output_tokens": 30}}),
        ];
        for line in &lines {
            read.anthropic(line);
        }
        let call = read.calls.values().next().unwrap();
        assert_eq!((call.id.as_str(), call.name.as_str(), call.input.as_str()), ("toolu_1", "read_block", "{\"number\": 2}"));
        let usage = read.usage.unwrap();
        assert_eq!((usage.input, usage.output, usage.cache_read, usage.cache_share()), (100, 30, 80, 80));
    }

    #[test]
    fn openai_and_responses_calls_and_usage_are_read() {
        let mut read = Read::default();
        read.openai(&json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "call_a",
            "function": {"name": "get_cwd", "arguments": ""}}]}}]}));
        read.openai(&json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "{}"}}]}}]}));
        read.openai(&json!({"choices": [], "usage": {"prompt_tokens": 200, "completion_tokens": 5,
            "prompt_tokens_details": {"cached_tokens": 150}}}));
        assert_eq!(read.calls[&0], Call { id: "call_a".into(), name: "get_cwd".into(), input: "{}".into() });
        assert_eq!(read.usage.unwrap().cache_share(), 75);
        let mut read = Read::default();
        read.responses(&json!({"type": "response.output_item.done", "output_index": 0, "item": {"type": "function_call",
            "call_id": "call_b", "name": "read_screen", "arguments": "{}"}}));
        assert!(matches!(read.responses(&json!({"type": "response.completed", "response": {"usage": {"input_tokens": 50,
            "output_tokens": 2, "input_tokens_details": {"cached_tokens": 25}}}})), Line::End));
        assert_eq!(read.calls[&0].id, "call_b");
        assert_eq!(read.usage.unwrap().cache_share(), 50);
    }
}
