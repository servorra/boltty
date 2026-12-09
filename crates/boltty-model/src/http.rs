//! A small HTTP/1.1 client for one request at a time: connect (with TLS for https), send, then read the reply in short
//! slices so the caller's deadlines and cancel are checked between them.
//!
//! The socket reads with a short timeout, so a request that stalls, runs too long or is cancelled ends within
//! [`POLL`] and closes the connection, which tells the server at once. Proxies, redirects and compression are not
//! supported: model servers answer directly.

use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream, ToSocketAddrs},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use rustls::{ClientConfig, ClientConnection, StreamOwned, pki_types::ServerName};

use crate::{Watch, faults};

/// How long one socket read waits before the deadlines and cancel are looked at again.
const POLL: Duration = Duration::from_millis(50);
/// The most a reply's status line and headers may take.
const HEAD_LIMIT: usize = 64 * 1024;
/// The most headers a reply may have.
const HEADER_COUNT: usize = 100;
/// The most hex digits of a chunk's size (a u64's worth).
const CHUNK_DIGITS: usize = 16;
/// The largest chunk accepted: anything from 2^63 on is no real reply.
const CHUNK_MAX: u64 = (1 << 63) - 1;
/// The longest chunk-size line, with its extensions.
const CHUNK_LINE_LIMIT: usize = 1024;

// What each limit says when the server's reply breaks it: fixed texts, so the gates know them.
const BAD_HEADERS: &str = "The model server sent a reply Boltty cannot read (bad headers)";
const NO_STATUS: &str = "The model server sent a reply Boltty cannot read (no status line)";
const BIG_HEADERS: &str = "The model server sent a reply Boltty cannot read (headers over 64 KiB)";
const MANY_HEADERS: &str = "The model server sent a reply Boltty cannot read (more than 100 headers)";
const BAD_LENGTH: &str = "The model server sent a reply Boltty cannot read (bad Content-Length)";
const LONG_CHUNK_LINE: &str = "The model server sent a reply Boltty cannot read (chunk size line too long)";
const BIG_CHUNK: &str = "The model server sent a reply Boltty cannot read (chunk too large)";
const BAD_CHUNK: &str = "The model server sent a reply Boltty cannot read (bad chunk size)";
const BAD_CHUNK_END: &str = "The model server sent a reply Boltty cannot read (bad chunk end)";
const ENDED_EARLY: &str = "The model server's reply ended early";

/// Why a request stopped before its reply ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    Cancelled,
    Failed(String),
    /// Nothing listening at the address.
    Refused(String),
    /// No answer in time: the connection, or the first word of the reply.
    NoAnswer(String),
    /// The server answered with a status that is not a success.
    Status(u16, String),
}

impl Stop {
    /// The text the user reads, for any stop but a cancel.
    pub(crate) fn text(self) -> Option<String> {
        match self {
            Stop::Cancelled => None,
            Stop::Failed(text) | Stop::Refused(text) | Stop::NoAnswer(text) | Stop::Status(_, text) => Some(text),
        }
    }
}

/// Where a model's url points.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    /// The url's path without its trailing slash: `/v1` for `http://localhost:1234/v1`, empty for a bare host.
    pub path: String,
}

/// Splits an http or https url into its parts.
pub(crate) fn endpoint(url: &str) -> Result<Endpoint, String> {
    let bad = || format!("{url} is not an http or https address");
    let (tls, rest) = if let Some(rest) = url.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = url.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err(bad());
    };
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    if authority.is_empty() || authority.contains('@') {
        return Err(bad());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.ends_with(']') || host.starts_with('[') => {
            (host, port.parse::<u16>().map_err(|_| bad())?)
        }
        _ => (authority, if tls { 443 } else { 80 }),
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() {
        return Err(bad());
    }
    Ok(Endpoint {
        tls,
        host: host.to_owned(),
        port,
        path: path.trim_end_matches('/').to_owned(),
    })
}

/// The TLS settings every https request shares: ring for the crypto, the system's certificate store for trust.
fn tls_config() -> Result<Arc<ClientConfig>, String> {
    static CONFIG: OnceLock<Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let verifier: Arc<dyn rustls::client::danger::ServerCertVerifier> =
                if faults::planted("tls-accept-any") {
                    faults::accept_any(Arc::clone(&provider))
                } else {
                    Arc::new(
                        rustls_platform_verifier::Verifier::new(Arc::clone(&provider))
                            .map_err(|error| format!("The system's certificates could not be read: {error}"))?,
                    )
                };
            let config = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|error| format!("TLS could not be set up: {error}"))?
                .dangerous()
                .with_custom_certificate_verifier(verifier)
                .with_no_client_auth();
            Ok(Arc::new(config))
        })
        .clone()
}

/// An open connection, plain or TLS.
pub(crate) enum Conn {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Conn {
    fn socket(&self) -> &TcpStream {
        match self {
            Conn::Plain(socket) => socket,
            Conn::Tls(stream) => &stream.sock,
        }
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Conn::Plain(socket) => socket.read(buf),
            Conn::Tls(stream) => stream.read(buf),
        }
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Conn::Plain(socket) => socket.write(buf),
            Conn::Tls(stream) => stream.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Conn::Plain(socket) => socket.flush(),
            Conn::Tls(stream) => stream.flush(),
        }
    }
}

impl Drop for Conn {
    fn drop(&mut self) {
        // Closing both ways at once, so the server sees the client leave even if a read is still buffered.
        let _ = self.socket().shutdown(Shutdown::Both);
    }
}

/// Opens a connection to the endpoint within `connect`. `url` is the address as the user wrote it, for the messages.
pub(crate) fn connect(endpoint: &Endpoint, url: &str, connect: Duration) -> Result<Conn, Stop> {
    let addresses: Vec<_> = (endpoint.host.as_str(), endpoint.port)
        .to_socket_addrs()
        .map_err(|error| Stop::Failed(format!("Could not find {}: {error}", endpoint.host)))?
        .collect();
    let started = Instant::now();
    let mut refused = false;
    let mut timed_out = false;
    let mut other = None;
    let mut socket = None;
    for address in addresses {
        let left = connect.saturating_sub(started.elapsed());
        if left.is_zero() {
            timed_out = true;
            break;
        }
        match TcpStream::connect_timeout(&address, left) {
            Ok(connected) => {
                socket = Some(connected);
                break;
            }
            Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => refused = true,
            Err(error) if error.kind() == io::ErrorKind::TimedOut => timed_out = true,
            Err(error) => other = Some(error),
        }
    }
    let Some(socket) = socket else {
        return Err(if refused {
            Stop::Refused(format!("Nothing is listening at {url}"))
        } else if timed_out {
            Stop::NoAnswer(format!("No answer from {url} within {} s", connect.as_secs()))
        } else {
            Stop::Failed(match other {
                Some(error) => format!("Could not reach {url}: {error}"),
                None => format!("Could not find {}", endpoint.host),
            })
        });
    };
    let failed = |error: io::Error| Stop::Failed(format!("Could not reach {url}: {error}"));
    // Blocking with the connect limit while the request goes out; short reads once the reply is awaited.
    socket.set_nodelay(true).map_err(failed)?;
    socket.set_read_timeout(Some(connect.max(POLL))).map_err(failed)?;
    socket.set_write_timeout(Some(connect.max(POLL))).map_err(failed)?;
    if !endpoint.tls {
        return Ok(Conn::Plain(socket));
    }
    let config = tls_config().map_err(Stop::Failed)?;
    let name = ServerName::try_from(endpoint.host.clone())
        .map_err(|_| Stop::Failed(format!("{} is not a host name TLS can check", endpoint.host)))?;
    let session = ClientConnection::new(config, name)
        .map_err(|error| Stop::Failed(format!("TLS could not start: {error}")))?;
    let mut stream = StreamOwned::new(session, socket);
    while stream.conn.is_handshaking() {
        stream.conn.complete_io(&mut stream.sock).map_err(|error| {
            let certificate = error
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<rustls::Error>())
                .is_some_and(|inner| matches!(inner, rustls::Error::InvalidCertificate(_)));
            Stop::Failed(if certificate {
                format!("The model server's certificate is not trusted ({url})")
            } else {
                format!("The secure connection to {url} failed: {error}")
            })
        })?;
    }
    Ok(Conn::Tls(Box::new(stream)))
}

/// Sends one request with a body (or none) and switches the socket to short reads for the reply.
pub(crate) fn send(
    conn: &mut Conn,
    endpoint: &Endpoint,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<(), Stop> {
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {}:{}\r\n", endpoint.host, endpoint.port);
    // Boltty's own user agent, unless the route names one (a sign-in that must look like its provider's client).
    if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("user-agent")) {
        head.push_str("User-Agent: boltty\r\n");
    }
    head.push_str("Connection: close\r\n");
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = body {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    let failed = |error: io::Error| Stop::Failed(format!("The request could not be sent: {error}"));
    conn.write_all(head.as_bytes()).map_err(failed)?;
    if let Some(body) = body {
        conn.write_all(body).map_err(failed)?;
    }
    conn.flush().map_err(failed)?;
    conn.socket().set_read_timeout(Some(POLL)).map_err(failed)?;
    Ok(())
}

/// How the reply's body is framed.
enum Framing {
    Length(u64),
    Chunked { left: u64, crlf: bool },
    Close,
}

/// A reply: its status and its body, read in slices.
pub(crate) struct Reply {
    pub status: u16,
    /// The `retry-after` header as the server sent it (seconds or an HTTP date), trimmed, for the retry rules.
    #[allow(dead_code)]
    pub retry_after: Option<String>,
    conn: Conn,
    buf: Vec<u8>,
    framing: Framing,
    ended: bool,
}

/// One read of at most a slice, waiting in [`POLL`] steps while the watch allows. Zero means the server closed.
fn read_some(conn: &mut Conn, out: &mut Vec<u8>, watch: &Watch) -> Result<usize, Stop> {
    let mut slice = [0_u8; 16 * 1024];
    loop {
        watch.check()?;
        match conn.read(&mut slice) {
            Ok(read) => {
                out.extend_from_slice(&slice[..read]);
                return Ok(read);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                ) => {}
            // A TLS peer that closes without close_notify: the reply ends as a plain close would.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(0),
            Err(error) => return Err(Stop::Failed(format!("The connection to the model server failed: {error}"))),
        }
    }
}

/// Reads the status line and headers, parsed by httparse, within [`HEAD_LIMIT`] bytes and [`HEADER_COUNT`] headers.
pub(crate) fn reply(mut conn: Conn, watch: &Watch) -> Result<Reply, Stop> {
    let lax = faults::planted("model-no-header-limit");
    let (head_limit, count) = if lax { (16 * HEAD_LIMIT, 4 * HEADER_COUNT) } else { (HEAD_LIMIT, HEADER_COUNT) };
    let mut buf = Vec::new();
    let (status, retry_after, framing, used) = loop {
        if buf.len() >= 5 && !buf.starts_with(b"HTTP/") {
            return Err(Stop::Failed(NO_STATUS.into()));
        }
        let mut headers = vec![httparse::EMPTY_HEADER; count];
        let mut parsed = httparse::Response::new(&mut headers);
        match parsed.parse(&buf) {
            Ok(httparse::Status::Complete(used)) => {
                let status = parsed.code.ok_or_else(|| Stop::Failed(BAD_HEADERS.into()))?;
                let retry_after = parsed
                    .headers
                    .iter()
                    .find(|header| header.name.eq_ignore_ascii_case("retry-after"))
                    .and_then(|header| std::str::from_utf8(header.value).ok())
                    .map(|value| value.trim().to_owned());
                break (status, retry_after, framing_of(parsed.headers)?, used);
            }
            Ok(httparse::Status::Partial) => {}
            Err(httparse::Error::TooManyHeaders) => return Err(Stop::Failed(MANY_HEADERS.into())),
            Err(_) => return Err(Stop::Failed(BAD_HEADERS.into())),
        }
        if buf.len() >= head_limit {
            return Err(Stop::Failed(BIG_HEADERS.into()));
        }
        if read_some(&mut conn, &mut buf, watch)? == 0 {
            return Err(Stop::Failed("The model server closed the connection without answering".into()));
        }
    };
    if used > head_limit {
        return Err(Stop::Failed(BIG_HEADERS.into()));
    }
    if matches!(framing, Framing::Close) && faults::planted("model-close-delimited-refused") {
        return Err(Stop::Failed(BAD_LENGTH.into()));
    }
    buf.drain(..used);
    Ok(Reply { status, retry_after, conn, buf, framing, ended: false })
}

/// The body's framing from the headers: chunked wins over a length, and no length means it ends with the connection.
fn framing_of(headers: &[httparse::Header]) -> Result<Framing, Stop> {
    let mut framing = Framing::Close;
    for header in headers {
        let value = std::str::from_utf8(header.value).map_err(|_| Stop::Failed(BAD_HEADERS.into()))?.trim();
        if header.name.eq_ignore_ascii_case("transfer-encoding") {
            if value.to_ascii_lowercase().split(',').any(|coding| coding.trim() == "chunked") {
                framing = Framing::Chunked { left: 0, crlf: false };
            }
        } else if header.name.eq_ignore_ascii_case("content-length") && !matches!(framing, Framing::Chunked { .. }) {
            let digits = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
            let length: u64 = if faults::planted("model-length-wraps") && digits {
                value.bytes().fold(0_u64, |n, b| n.wrapping_mul(10).wrapping_add(u64::from(b - b'0')))
            } else {
                digits.then(|| value.parse().ok()).flatten().ok_or_else(|| Stop::Failed(BAD_LENGTH.into()))?
            };
            framing = Framing::Length(length);
        }
    }
    Ok(framing)
}

/// A chunk's size from its size line: at most [`CHUNK_DIGITS`] hex digits and below 2^63, extensions after `;`
/// ignored.
fn chunk_size(line: &[u8], lax: bool) -> Result<u64, Stop> {
    let size = line.split(|&b| b == b';').next().unwrap_or_default();
    let size = std::str::from_utf8(size).map_err(|_| Stop::Failed(BAD_CHUNK.into()))?.trim();
    if size.is_empty() || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Stop::Failed(BAD_CHUNK.into()));
    }
    if lax {
        return Ok(size.bytes().fold(0_u64, |n, b| {
            n.wrapping_mul(16).wrapping_add(u64::from((b as char).to_digit(16).unwrap_or(0)))
        }));
    }
    if size.len() > CHUNK_DIGITS {
        return Err(Stop::Failed(LONG_CHUNK_LINE.into()));
    }
    match u64::from_str_radix(size, 16) {
        Ok(size) if size <= CHUNK_MAX => Ok(size),
        _ => Err(Stop::Failed(BIG_CHUNK.into())),
    }
}

impl Reply {
    fn fill(&mut self, watch: &Watch) -> Result<bool, Stop> {
        Ok(read_some(&mut self.conn, &mut self.buf, watch)? > 0)
    }

    /// The next piece of the body, or None once it has ended.
    pub fn next(&mut self, watch: &Watch) -> Result<Option<Vec<u8>>, Stop> {
        let lax = faults::planted("model-lax-chunks");
        let cut_short = || Stop::Failed(ENDED_EARLY.into());
        loop {
            if self.ended {
                return Ok(None);
            }
            match &mut self.framing {
                Framing::Length(0) => {
                    self.ended = true;
                }
                Framing::Length(_) => {
                    if self.buf.is_empty() && !self.fill(watch)? {
                        if lax {
                            self.ended = true;
                            continue;
                        }
                        return Err(cut_short());
                    }
                    let Framing::Length(left) = &mut self.framing else { unreachable!() };
                    let take = usize::try_from(*left).unwrap_or(usize::MAX).min(self.buf.len());
                    *left -= take as u64;
                    return Ok(Some(self.buf.drain(..take).collect()));
                }
                Framing::Close => {
                    if self.buf.is_empty() && !self.fill(watch)? {
                        self.ended = true;
                        continue;
                    }
                    return Ok(Some(std::mem::take(&mut self.buf)));
                }
                Framing::Chunked { left, .. } if *left > 0 => {
                    if self.buf.is_empty() && !self.fill(watch)? {
                        if lax {
                            self.ended = true;
                            continue;
                        }
                        return Err(cut_short());
                    }
                    let Framing::Chunked { left, crlf } = &mut self.framing else { unreachable!() };
                    let take = usize::try_from(*left).unwrap_or(usize::MAX).min(self.buf.len());
                    *left -= take as u64;
                    *crlf = *left == 0;
                    return Ok(Some(self.buf.drain(..take).collect()));
                }
                Framing::Chunked { crlf: true, .. } => {
                    while self.buf.len() < 2 {
                        if !self.fill(watch)? {
                            return Err(cut_short());
                        }
                    }
                    if !self.buf.starts_with(b"\r\n") && !lax {
                        return Err(Stop::Failed(BAD_CHUNK_END.into()));
                    }
                    if self.buf.starts_with(b"\r\n") {
                        self.buf.drain(..2);
                    }
                    self.framing = Framing::Chunked { left: 0, crlf: false };
                }
                Framing::Chunked { .. } => {
                    let Some(at) = self.buf.windows(2).position(|w| w == b"\r\n") else {
                        if self.buf.len() > CHUNK_LINE_LIMIT {
                            return Err(Stop::Failed(LONG_CHUNK_LINE.into()));
                        }
                        if !self.fill(watch)? {
                            if lax {
                                self.ended = true;
                                continue;
                            }
                            return Err(cut_short());
                        }
                        continue;
                    };
                    if at > CHUNK_LINE_LIMIT {
                        return Err(Stop::Failed(LONG_CHUNK_LINE.into()));
                    }
                    let size = chunk_size(&self.buf[..at], lax)?;
                    self.buf.drain(..at + 2);
                    if size == 0 {
                        self.ended = true;
                    } else {
                        self.framing = Framing::Chunked { left: size, crlf: false };
                    }
                }
            }
        }
    }

    /// The whole body, up to `limit` bytes (more is left unread).
    pub fn body(&mut self, limit: usize, watch: &Watch) -> Result<Vec<u8>, Stop> {
        let mut body = Vec::new();
        while body.len() < limit {
            match self.next(watch)? {
                Some(piece) => body.extend_from_slice(&piece),
                None => break,
            }
        }
        body.truncate(limit);
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_split_into_their_parts() {
        assert_eq!(
            endpoint("http://localhost:1234/v1/").unwrap(),
            Endpoint { tls: false, host: "localhost".into(), port: 1234, path: "/v1".into() }
        );
        assert_eq!(
            endpoint("https://api.anthropic.com").unwrap(),
            Endpoint { tls: true, host: "api.anthropic.com".into(), port: 443, path: String::new() }
        );
        assert_eq!(endpoint("http://[::1]:8080/v1").unwrap().host, "::1");
        assert!(endpoint("ftp://example.com").is_err());
        assert!(endpoint("http://user@example.com").is_err());
    }

    #[test]
    fn chunk_sizes_are_bounded() {
        assert_eq!(chunk_size(b"1a", false).unwrap(), 26);
        assert_eq!(chunk_size(b"10;name=value", false).unwrap(), 16);
        assert_eq!(chunk_size(b"7fffffffffffffff", false).unwrap(), CHUNK_MAX);
        assert_eq!(chunk_size(b"8000000000000000", false), Err(Stop::Failed(BIG_CHUNK.into())));
        assert_eq!(chunk_size(b"10000000000000000", false), Err(Stop::Failed(LONG_CHUNK_LINE.into())));
        assert!(chunk_size(b"", false).is_err());
        assert!(chunk_size(b"-1", false).is_err());
        assert!(chunk_size(b"zz", false).is_err());
    }
}
