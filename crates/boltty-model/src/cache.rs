//! A conversation's request as the providers cache it: the turns in one stored shape, and the body written from them
//! the same way every time, so that what was sent before is a byte-for-byte prefix of what is sent next.
//!
//! The order of a request is tools, system, messages, which is also the order the providers cache. Nothing in a
//! body depends on the clock or on a counter, earlier turns are written from what was stored and never rewritten,
//! and the tools come in the order they are given. Anthropic gets a top-level `cache_control` (automatic caching,
//! whose breakpoint follows the conversation) and one on the last system block, so tools and system stay cached when
//! the messages change; xAI gets `prompt_cache_key`, the conversation's id; the others cache on their own.

use serde_json::{Value, json};

use crate::{Limits, Model, Protocol, Role, faults};

/// One piece of a turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Text(String),
    /// The model asks for a tool: its call id, the tool's name and the arguments as the model wrote them (JSON text).
    ToolUse { id: String, name: String, input: String },
    /// A tool's answer to the call `id`.
    ToolResult { id: String, text: String, error: bool },
}

/// One turn of a conversation, as it is stored and sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    /// The turn's own id, for the compaction record (never sent).
    pub id: String,
    pub role: Role,
    pub parts: Vec<Part>,
}

impl Turn {
    /// A turn of one text.
    pub fn text(id: impl Into<String>, role: Role, text: impl Into<String>) -> Self {
        Self { id: id.into(), role, parts: vec![Part::Text(text.into())] }
    }

    /// The turn in its stored form: `{"id", "role", "content": [...]}`, the content in Anthropic's block shape with
    /// a tool call's arguments kept as the text the model wrote.
    pub fn to_json(&self) -> Value {
        let content: Vec<Value> = self
            .parts
            .iter()
            .map(|part| match part {
                Part::Text(text) => json!({"type": "text", "text": text}),
                Part::ToolUse { id, name, input } => json!({"type": "tool_use", "id": id, "name": name, "input": input}),
                Part::ToolResult { id, text, error } => {
                    json!({"type": "tool_result", "tool_use_id": id, "content": text, "is_error": error})
                }
            })
            .collect();
        json!({"id": self.id, "role": role_name(self.role), "content": content})
    }

    /// A turn from its stored form; None for anything else.
    pub fn from_json(value: &Value) -> Option<Self> {
        let role = match value["role"].as_str()? {
            "user" => Role::User,
            "assistant" => Role::Assistant,
            _ => return None,
        };
        let text = |part: &Value, key: &str| part[key].as_str().map(str::to_owned);
        let parts = value["content"]
            .as_array()?
            .iter()
            .map(|part| match part["type"].as_str()? {
                "text" => Some(Part::Text(text(part, "text")?)),
                "tool_use" => {
                    Some(Part::ToolUse { id: text(part, "id")?, name: text(part, "name")?, input: text(part, "input")? })
                }
                "tool_result" => Some(Part::ToolResult {
                    id: text(part, "tool_use_id")?,
                    text: text(part, "content")?,
                    error: part["is_error"].as_bool().unwrap_or(false),
                }),
                _ => None,
            })
            .collect::<Option<Vec<Part>>>()?;
        Some(Self { id: value["id"].as_str()?.to_owned(), role, parts })
    }

    /// The tool calls the turn asks for.
    pub fn calls(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.parts.iter().filter_map(|part| match part {
            Part::ToolUse { id, name, input } => Some((id.as_str(), name.as_str(), input.as_str())),
            _ => None,
        })
    }

    /// Whether the turn answers tool calls (a user turn of tool results).
    pub fn has_results(&self) -> bool {
        self.parts.iter().any(|part| matches!(part, Part::ToolResult { .. }))
    }

    /// The turn's bytes of text, for estimating its tokens.
    pub fn size(&self) -> usize {
        self.parts
            .iter()
            .map(|part| match part {
                Part::Text(text) => text.len(),
                Part::ToolUse { name, input, .. } => name.len() + input.len() + 16,
                Part::ToolResult { text, .. } => text.len() + 16,
            })
            .sum()
    }
}

/// The SHA-256 of a text in lower-case hex: how the compaction record names Boltty's default prompt.
pub fn sha256_hex(text: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// A tool the model may call: its name, what it does and the JSON Schema of its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

/// Whether the model may call a tool in this answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolChoice {
    Auto,
    /// The model must answer in text (after the cap of tool turns, and for a summary).
    None,
}

/// One request of a conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The system text as blocks: the composed prompt, after the sign-in's fixed line when the route has one.
    pub system: Vec<String>,
    /// The tools, in the order they are offered; none sends no `tools` field.
    pub tools: Vec<Tool>,
    pub tool_choice: ToolChoice,
    pub turns: Vec<Turn>,
    /// xAI's `prompt_cache_key`: the conversation's id.
    pub cache_key: Option<String>,
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

/// The texts of a turn's text parts, joined by a blank line: the content of a message in the protocols whose
/// messages hold one text.
fn joined_text(turn: &Turn) -> Option<String> {
    let texts: Vec<&str> = turn
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    (!texts.is_empty()).then(|| texts.join("\n\n"))
}

/// Arguments as the model wrote them, as a JSON value for Anthropic (which takes an object): an object stays itself,
/// anything else (an empty text while a call streamed) becomes `{}`.
fn input_object(input: &str) -> Value {
    serde_json::from_str::<Value>(input).ok().filter(Value::is_object).unwrap_or_else(|| json!({}))
}

/// The turns a body is written from, with the planted fault `earlier-turn-trimmed` dropping the oldest of a long
/// conversation (which breaks the cached prefix).
fn turns_sent(request: &Request) -> &[Turn] {
    if faults::planted("earlier-turn-trimmed") && request.turns.len() > 2 {
        return &request.turns[1..];
    }
    &request.turns
}

/// The system blocks as sent, with the planted fault `timestamp-in-prefix` adding the time to the first, and
/// `identity-missing` leaving out a sign-in's fixed line.
fn system_sent(model: &Model, request: &Request) -> Vec<String> {
    let mut blocks = request.system.clone();
    if model.route == crate::routes::Route::AnthropicSignIn
        && faults::planted("identity-missing")
        && blocks.len() > 1
        && blocks[0] == crate::prompt_stack::SIGNIN_ANTHROPIC_LINE
    {
        blocks.remove(0);
    }
    if faults::planted("timestamp-in-prefix")
        && let Some(first) = blocks.first_mut()
    {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        first.push_str(&format!("\nTime: {}", now.as_millis()));
    }
    blocks
}

/// The request body for a streamed answer, the same bytes for the same request every time.
pub fn body(model: &Model, request: &Request, limits: &Limits) -> Vec<u8> {
    let system = system_sent(model, request);
    let turns = turns_sent(request);
    // The planted `tools-reordered` sends the tools in another order after the first request.
    let mut reordered = request.tools.clone();
    if faults::planted("tools-reordered") && request.turns.len() > 1 {
        reordered.reverse();
    }
    let tools = &reordered;
    // The planted `cache-control-too-many` marks every tool and message too, past the four breakpoints Anthropic
    // allows.
    let too_many = faults::planted("cache-control-too-many");
    // The top-level fields are written in this order whatever serde_json's map keeps, so the messages come last
    // and an earlier body is a prefix of a later one, byte for byte.
    let mut body = Fields::default();
    body.insert("model", json!(model.model));
    body.insert("stream", json!(true));
    match model.protocol {
        Protocol::Anthropic => {
            body.insert("max_tokens", json!(limits.max_tokens));
            if !faults::planted("cache-control-missing") {
                body.insert("cache_control", json!({"type": "ephemeral"}));
            }
            if !tools.is_empty() {
                let list: Vec<Value> = tools
                    .iter()
                    .map(|tool| {
                        let mut tool = json!({"name": tool.name, "description": tool.description, "input_schema": tool.schema});
                        if too_many {
                            tool["cache_control"] = json!({"type": "ephemeral"});
                        }
                        tool
                    })
                    .collect();
                body.insert("tools", json!(list));
                let choice = match request.tool_choice {
                    ToolChoice::Auto => "auto",
                    ToolChoice::None => "none",
                };
                body.insert("tool_choice", json!({"type": choice}));
            }
            let count = system.len();
            let blocks: Vec<Value> = system
                .iter()
                .enumerate()
                .map(|(at, text)| {
                    let mut block = json!({"type": "text", "text": text});
                    if at + 1 == count && !faults::planted("cache-control-missing") {
                        block["cache_control"] = json!({"type": "ephemeral"});
                    }
                    block
                })
                .collect();
            body.insert("system", json!(blocks));
            let messages: Vec<Value> = turns
                .iter()
                .map(|turn| {
                    let content: Vec<Value> = turn
                        .parts
                        .iter()
                        .map(|part| match part {
                            Part::Text(text) => json!({"type": "text", "text": text}),
                            Part::ToolUse { id, name, input } => {
                                json!({"type": "tool_use", "id": id, "name": name, "input": input_object(input)})
                            }
                            Part::ToolResult { id, text, error } => {
                                let mut block = json!({"type": "tool_result", "tool_use_id": id, "content": text});
                                if *error {
                                    block["is_error"] = json!(true);
                                }
                                block
                            }
                        })
                        .collect();
                    let mut content = content;
                    if too_many && let Some(last) = content.last_mut() {
                        last["cache_control"] = json!({"type": "ephemeral"});
                    }
                    json!({"role": role_name(turn.role), "content": content})
                })
                .collect();
            body.insert("messages", json!(messages));
        }
        Protocol::OpenAi => {
            body.insert("max_tokens", json!(limits.max_tokens));
            body.insert("stream_options", json!({"include_usage": true}));
            if let Some(key) = &request.cache_key {
                body.insert("prompt_cache_key", json!(key));
            }
            if !tools.is_empty() {
                let list: Vec<Value> = tools
                    .iter()
                    .map(|tool| {
                        json!({"type": "function", "function": {"name": tool.name, "description": tool.description,
                            "parameters": tool.schema}})
                    })
                    .collect();
                body.insert("tools", json!(list));
                let choice = match request.tool_choice {
                    ToolChoice::Auto => "auto",
                    ToolChoice::None => "none",
                };
                body.insert("tool_choice", json!(choice));
            }
            let mut messages = vec![json!({"role": "system", "content": system.join("\n\n")})];
            for turn in turns {
                let calls: Vec<Value> = turn
                    .calls()
                    .map(|(id, name, input)| json!({"id": id, "type": "function", "function": {"name": name, "arguments": input}}))
                    .collect();
                if turn.role == Role::Assistant {
                    let mut message = json!({"role": "assistant", "content": joined_text(turn)});
                    if !calls.is_empty() {
                        message["tool_calls"] = json!(calls);
                    }
                    messages.push(message);
                    continue;
                }
                for part in &turn.parts {
                    if let Part::ToolResult { id, text, .. } = part {
                        messages.push(json!({"role": "tool", "tool_call_id": id, "content": text}));
                    }
                }
                if let Some(text) = joined_text(turn) {
                    messages.push(json!({"role": "user", "content": text}));
                }
            }
            body.insert("messages", json!(messages));
        }
        // A ChatGPT plan's and xAI's sign-in: no stored response, the instructions in their own field, and no
        // max_output_tokens (the plan's limits).
        Protocol::Responses => {
            body.insert("store", json!(false));
            if faults::planted("responses-sends-max-tokens") {
                body.insert("max_output_tokens", json!(limits.max_tokens));
            }
            if let Some(key) = &request.cache_key {
                body.insert("prompt_cache_key", json!(key));
            }
            if !tools.is_empty() {
                let list: Vec<Value> = tools
                    .iter()
                    .map(|tool| {
                        json!({"type": "function", "name": tool.name, "description": tool.description,
                            "parameters": tool.schema})
                    })
                    .collect();
                body.insert("tools", json!(list));
                let choice = match request.tool_choice {
                    ToolChoice::Auto => "auto",
                    ToolChoice::None => "none",
                };
                body.insert("tool_choice", json!(choice));
            }
            body.insert("instructions", json!(system.join("\n\n")));
            let mut input = Vec::new();
            for turn in turns {
                for part in &turn.parts {
                    match part {
                        Part::Text(text) => input.push(json!({"role": role_name(turn.role), "content": text})),
                        Part::ToolUse { id, name, input: arguments } => input.push(
                            json!({"type": "function_call", "call_id": id, "name": name, "arguments": arguments}),
                        ),
                        Part::ToolResult { id, text, .. } => {
                            input.push(json!({"type": "function_call_output", "call_id": id, "output": text}));
                        }
                    }
                }
            }
            body.insert("input", json!(input));
        }
    }
    body.bytes()
}

/// A JSON object's fields in the order they are inserted.
#[derive(Default)]
struct Fields(Vec<(&'static str, Value)>);

impl Fields {
    fn insert(&mut self, key: &'static str, value: Value) {
        self.0.push((key, value));
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = vec![b'{'];
        for (at, (key, value)) in self.0.iter().enumerate() {
            if at > 0 {
                out.push(b',');
            }
            out.extend(serde_json::to_vec(key).expect("a string serializes"));
            out.push(b':');
            out.extend(serde_json::to_vec(value).expect("a JSON value serializes"));
        }
        out.push(b'}');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(protocol: Protocol) -> Model {
        Model {
            name: "m".into(),
            protocol,
            url: "http://127.0.0.1:9/v1".into(),
            model: "m-1".into(),
            cloud: false,
            key: None,
            route: crate::routes::Route::Key,
        }
    }

    fn tool() -> Tool {
        Tool { name: "get_cwd".into(), description: "d".into(), schema: json!({"type": "object", "properties": {}}) }
    }

    fn request(turns: Vec<Turn>) -> Request {
        Request {
            system: vec!["S".into()],
            tools: vec![tool()],
            tool_choice: ToolChoice::Auto,
            turns,
            cache_key: Some("c1".into()),
        }
    }

    fn conversation() -> Vec<Turn> {
        vec![
            Turn::text("t1", Role::User, "where am I"),
            Turn {
                id: "t2".into(),
                role: Role::Assistant,
                parts: vec![Part::ToolUse { id: "call_1".into(), name: "get_cwd".into(), input: "{}".into() }],
            },
            Turn {
                id: "t3".into(),
                role: Role::User,
                parts: vec![Part::ToolResult { id: "call_1".into(), text: "{\"cwd\":\"/x\"}".into(), error: false }],
            },
            Turn::text("t4", Role::Assistant, "In /x."),
        ]
    }

    /// The body up to the end of the messages before the last `n` turns is a prefix of the body with them.
    fn prefix_holds(protocol: Protocol) {
        let all = conversation();
        let model = model(protocol);
        let limits = Limits::default();
        let shorter = String::from_utf8(body(&model, &request(all[..2].to_vec()), &limits)).unwrap();
        let longer = String::from_utf8(body(&model, &request(all.clone()), &limits)).unwrap();
        // Everything but the closing brackets of the messages list is shared.
        let cut = shorter.rfind(']').unwrap();
        assert!(longer.starts_with(&shorter[..cut]), "{protocol:?}:\n{shorter}\n{longer}");
        assert_eq!(body(&model, &request(all.clone()), &limits), body(&model, &request(all), &limits));
    }

    #[test]
    fn each_protocol_only_appends() {
        prefix_holds(Protocol::Anthropic);
        prefix_holds(Protocol::OpenAi);
        prefix_holds(Protocol::Responses);
    }

    #[test]
    fn anthropic_marks_its_cache_and_tool_turns() {
        let mut ask = request(conversation());
        ask.system = vec!["F".into(), "S".into()];
        let value: Value = serde_json::from_slice(&body(&model(Protocol::Anthropic), &ask, &Limits::default())).unwrap();
        assert_eq!(value["cache_control"], json!({"type": "ephemeral"}));
        assert_eq!(value["system"][0], json!({"type": "text", "text": "F"}));
        assert_eq!(value["system"][1]["cache_control"], json!({"type": "ephemeral"}));
        assert_eq!(value["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(value["tool_choice"], json!({"type": "auto"}));
        assert_eq!(value["messages"][1]["content"][0]["input"], json!({}));
        assert_eq!(value["messages"][2]["content"][0]["tool_use_id"], "call_1");
        assert!(value.get("prompt_cache_key").is_none());
        ask.tools.clear();
        let value: Value = serde_json::from_slice(&body(&model(Protocol::Anthropic), &ask, &Limits::default())).unwrap();
        assert!(value.get("tools").is_none() && value.get("tool_choice").is_none());
    }

    #[test]
    fn openai_and_responses_carry_the_cache_key_and_calls() {
        let mut ask = request(conversation());
        ask.tool_choice = ToolChoice::None;
        let chat: Value = serde_json::from_slice(&body(&model(Protocol::OpenAi), &ask, &Limits::default())).unwrap();
        assert_eq!(chat["prompt_cache_key"], "c1");
        assert_eq!(chat["tool_choice"], "none");
        assert_eq!(chat["messages"][0], json!({"role": "system", "content": "S"}));
        assert_eq!(chat["messages"][2]["tool_calls"][0]["function"]["arguments"], "{}");
        assert_eq!(chat["messages"][2]["content"], Value::Null);
        assert_eq!(chat["messages"][3], json!({"role": "tool", "tool_call_id": "call_1", "content": "{\"cwd\":\"/x\"}"}));
        let responses: Value = serde_json::from_slice(&body(&model(Protocol::Responses), &ask, &Limits::default())).unwrap();
        assert_eq!(responses["instructions"], "S");
        assert_eq!(responses["prompt_cache_key"], "c1");
        assert_eq!(responses["input"][1]["type"], "function_call");
        assert_eq!(responses["input"][2]["type"], "function_call_output");
        assert!(responses.get("max_output_tokens").is_none());
    }

    #[test]
    fn a_turn_survives_its_stored_form() {
        for turn in conversation() {
            assert_eq!(Turn::from_json(&turn.to_json()), Some(turn));
        }
        assert_eq!(Turn::from_json(&json!({"id": "x", "role": "system", "content": []})), None);
    }
}
