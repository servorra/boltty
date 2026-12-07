//! Server-Sent Events as the two protocols send them: the body split into numbered lines, and each line read as
//! the protocol's event.

use serde_json::Value;

/// The longest line kept while it waits for its end; a longer one is unreadable.
const LINE_LIMIT: usize = 1024 * 1024;

/// What one line says.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// A blank line, a comment, an event name or an event that shows nothing.
    Nothing,
    Text(String),
    /// The protocol's end of the answer.
    End,
    /// The server's own error, mid-stream.
    Error(String),
}

/// A line that is not the protocol's.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unreadable;

/// Splits the body into lines, numbered from 1, as pieces of it arrive.
#[derive(Default)]
pub(crate) struct Lines {
    pending: Vec<u8>,
    count: usize,
}

impl Lines {
    /// The lines this piece completes. A line too long to keep comes out as an unreadable one.
    pub fn push(&mut self, piece: &[u8]) -> Vec<(usize, String)> {
        let mut out = Vec::new();
        for &byte in piece {
            if byte == b'\n' {
                self.count += 1;
                if self.pending.last() == Some(&b'\r') {
                    self.pending.pop();
                }
                let line = String::from_utf8_lossy(&self.pending).into_owned();
                out.push((self.count, line));
                self.pending.clear();
            } else if self.pending.len() < LINE_LIMIT {
                self.pending.push(byte);
            } else {
                // A NUL never comes in a line of text, so it marks the overlong line as unreadable.
                self.count += 1;
                out.push((self.count, String::from("\u{0}")));
                self.pending.clear();
            }
        }
        out
    }
}

/// The JSON after `data:`, or None for a line that carries no data.
fn data(line: &str) -> Option<&str> {
    line.strip_prefix("data:").map(str::trim_start)
}

fn json(payload: &str) -> Result<Value, Unreadable> {
    let value: Value = serde_json::from_str(payload).map_err(|_| Unreadable)?;
    if value.is_object() { Ok(value) } else { Err(Unreadable) }
}

fn error_message(value: &Value) -> String {
    value["error"]["message"].as_str().unwrap_or("no message").to_owned()
}

/// A line of an OpenAI-compatible stream: `data: {chunk}` with `choices[0].delta.content`, ended by `data: [DONE]`.
pub(crate) fn openai(line: &str) -> Result<Event, Unreadable> {
    if line.contains('\u{0}') {
        return Err(Unreadable);
    }
    let Some(payload) = data(line) else { return Ok(Event::Nothing) };
    if payload.trim() == "[DONE]" {
        return Ok(Event::End);
    }
    let value = json(payload)?;
    if value.get("error").is_some() {
        return Ok(Event::Error(error_message(&value)));
    }
    match value["choices"][0]["delta"]["content"].as_str() {
        Some(text) => Ok(Event::Text(text.to_owned())),
        None => Ok(Event::Nothing),
    }
}

/// A line of an OpenAI Responses stream: `response.output_text.delta` carries `delta`, `response.completed` ends
/// it, `response.failed` and `error` are the server's own errors.
pub(crate) fn responses(line: &str) -> Result<Event, Unreadable> {
    if line.contains('\u{0}') {
        return Err(Unreadable);
    }
    let Some(payload) = data(line) else { return Ok(Event::Nothing) };
    let value = json(payload)?;
    Ok(match value["type"].as_str() {
        Some("response.output_text.delta") => match value["delta"].as_str() {
            Some(text) => Event::Text(text.to_owned()),
            None => Event::Nothing,
        },
        Some("response.completed") => Event::End,
        Some("response.failed" | "error") => {
            let message = value["response"]["error"]["message"].as_str().or_else(|| value["message"].as_str());
            Event::Error(message.unwrap_or("the answer failed").to_owned())
        }
        _ => Event::Nothing,
    })
}

/// A line of an Anthropic Messages stream: `content_block_delta` carries `delta.text`, `message_stop` ends it.
pub(crate) fn anthropic(line: &str) -> Result<Event, Unreadable> {
    if line.contains('\u{0}') {
        return Err(Unreadable);
    }
    let Some(payload) = data(line) else { return Ok(Event::Nothing) };
    let value = json(payload)?;
    Ok(match value["type"].as_str() {
        Some("content_block_delta") => match value["delta"]["text"].as_str() {
            Some(text) => Event::Text(text.to_owned()),
            None => Event::Nothing,
        },
        Some("message_stop") => Event::End,
        Some("error") => Event::Error(error_message(&value)),
        _ => Event::Nothing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_numbered_across_pieces() {
        let mut lines = Lines::default();
        assert_eq!(lines.push(b"data: a\r\n"), vec![(1, "data: a".to_owned())]);
        assert_eq!(lines.push(b"\nda"), vec![(2, String::new())]);
        assert_eq!(lines.push(b"ta: b\n"), vec![(3, "data: b".to_owned())]);
    }

    #[test]
    fn openai_lines_read_as_their_events() {
        let chunk = r#"data: {"choices":[{"index":0,"delta":{"content":"hi"}}]}"#;
        assert_eq!(openai(chunk), Ok(Event::Text("hi".into())));
        assert_eq!(openai("data: [DONE]"), Ok(Event::End));
        assert_eq!(openai(": keep-alive"), Ok(Event::Nothing));
        assert_eq!(openai("data: {not json"), Err(Unreadable));
    }

    #[test]
    fn anthropic_lines_read_as_their_events() {
        let delta = r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hi"}}"#;
        assert_eq!(anthropic(delta), Ok(Event::Text("hi".into())));
        assert_eq!(anthropic(r#"data: {"type":"message_stop"}"#), Ok(Event::End));
        assert_eq!(anthropic("event: message_start"), Ok(Event::Nothing));
        assert_eq!(anthropic("data: {not json"), Err(Unreadable));
    }
}
