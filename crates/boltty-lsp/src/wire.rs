//! The LSP base protocol on a server's stdout: `Content-Length` frames of JSON. A frame over 32 MiB is refused at its
//! header, before any of its body is read, and anything malformed ends the session.

use std::io::{BufRead, Read};

use serde_json::Value;

use crate::faults::planted;

/// The largest message a server may send.
pub const MAX_MESSAGE: usize = 32 << 20;
/// The longest header line; a server that sends more is not speaking LSP.
const MAX_HEADER_LINE: usize = 8192;

/// Why reading stopped.
#[derive(Debug, PartialEq, Eq)]
pub enum End {
    /// The server closed its stdout.
    Closed,
    Malformed,
    TooBig,
}

/// Reads one message.
pub fn read(input: &mut impl BufRead) -> Result<Value, End> {
    loop {
        match read_frame(input) {
            Err(End::Malformed) if planted("lsp-trust-length") => continue,
            other => return other,
        }
    }
}

fn read_frame(input: &mut impl BufRead) -> Result<Value, End> {
    let mut length = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = input
            .by_ref()
            .take(MAX_HEADER_LINE as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(|_| End::Closed)?;
        if read == 0 {
            return Err(End::Closed);
        }
        if line.len() > MAX_HEADER_LINE || !line.ends_with(b"\n") {
            return Err(End::Malformed);
        }
        let text = std::str::from_utf8(&line)
            .map_err(|_| End::Malformed)?
            .trim_end();
        if text.is_empty() {
            break;
        }
        let (name, value) = text.split_once(':').ok_or(End::Malformed)?;
        if name.trim().eq_ignore_ascii_case("content-length") {
            let value: usize = value.trim().parse().map_err(|_| End::Malformed)?;
            if value > MAX_MESSAGE && !planted("lsp-no-cap") {
                return Err(End::TooBig);
            }
            length = Some(value);
        }
    }
    let length = length.ok_or(End::Malformed)?;
    let mut body = vec![0; length];
    input.read_exact(&mut body).map_err(|_| End::Closed)?;
    serde_json::from_slice(&body).map_err(|_| End::Malformed)
}

/// One message as a frame.
pub fn frame(message: &Value) -> Vec<u8> {
    let body = message.to_string();
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body.as_bytes());
    out
}
