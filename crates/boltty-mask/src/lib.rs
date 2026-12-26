//! Incremental byte-stream masking, independent of terminal or environment I/O.
//! Caller-owned inputs and configuration are not erased by this crate.
mod faults;
mod secret;

use secret::{Secret, wipe};
use std::fmt;

/// Errors deliberately carry no caller data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidLabel,
    EmptyLiteral,
    PatternTooLong,
    TooManyPatterns,
    UnsafeMarker,
    Finished,
    /// A saved stream state that does not fit this masker (see [`Masker::resume`]).
    StreamState,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidLabel => "invalid masking label",
            Self::EmptyLiteral => "empty masking literal",
            Self::PatternTooLong => "masking literal exceeds limit",
            Self::TooManyPatterns => "too many masking literals",
            Self::UnsafeMarker => "unsafe masking marker",
            Self::Finished => "masking stream already finished",
            Self::StreamState => "masking stream state does not fit this masker",
        })
    }
}
impl std::error::Error for Error {}

struct Literal {
    value: Secret,
    marker: Vec<u8>,
}

#[derive(Clone, Copy)]
enum Alphabet {
    Token,
    Bearer,
    Aws,
}
impl Alphabet {
    fn contains(self, byte: u8) -> bool {
        byte.is_ascii_alphanumeric()
            || match self {
                Self::Token => matches!(byte, b'_' | b'-'),
                Self::Bearer => matches!(byte, b'-' | b'.' | b'_' | b'~' | b'+' | b'/' | b'='),
                Self::Aws => false,
            }
    }
}

#[derive(Clone, Copy)]
enum Tail {
    None,
    Run(Alphabet),
    AwsBody(usize),
    Private { end: &'static [u8], position: usize },
}

struct Builtin {
    prefix: &'static [u8],
    body: usize,
    alphabet: Alphabet,
    insensitive: bool,
    marker: &'static [u8],
    tail: Tail,
}

const TOKEN: Alphabet = Alphabet::Token;
const BUILTINS: &[Builtin] = &[
    Builtin {
        prefix: b"sk-",
        body: 6,
        alphabet: TOKEN,
        insensitive: false,
        marker: b"[masked:OPENAI]",
        tail: Tail::Run(TOKEN),
    },
    Builtin {
        prefix: b"ghp_",
        body: 12,
        alphabet: TOKEN,
        insensitive: false,
        marker: b"[masked:GITHUB]",
        tail: Tail::Run(TOKEN),
    },
    Builtin {
        prefix: b"github_pat_",
        body: 12,
        alphabet: TOKEN,
        insensitive: false,
        marker: b"[masked:GITHUB]",
        tail: Tail::Run(TOKEN),
    },
    Builtin {
        prefix: b"hf_",
        body: 12,
        alphabet: TOKEN,
        insensitive: false,
        marker: b"[masked:HUGGINGFACE]",
        tail: Tail::Run(TOKEN),
    },
    Builtin {
        prefix: b"rpa_",
        body: 12,
        alphabet: TOKEN,
        insensitive: false,
        marker: b"[masked:RUNPOD]",
        tail: Tail::Run(TOKEN),
    },
    // Boltty's own: the token each terminal's programs sign their resume reports with (OSC7577_TOKEN). It begins with
    // an x because the end of a text that may still become a secret is held back, and Slack's holds an x already.
    Builtin {
        prefix: b"xosc7577_",
        body: 12,
        alphabet: TOKEN,
        insensitive: false,
        marker: b"[masked:RESUME]",
        tail: Tail::Run(TOKEN),
    },
    Builtin {
        prefix: b"xoxb-",
        body: 12,
        alphabet: TOKEN,
        insensitive: false,
        marker: b"[masked:SLACK]",
        tail: Tail::Run(TOKEN),
    },
    Builtin {
        prefix: b"AKIA",
        body: 16,
        alphabet: Alphabet::Aws,
        insensitive: false,
        marker: b"[masked:AWS]",
        tail: Tail::None,
    },
    Builtin {
        prefix: b"Authorization: Bearer ",
        body: 1,
        alphabet: Alphabet::Bearer,
        insensitive: true,
        marker: b"[masked:BEARER]",
        tail: Tail::Run(Alphabet::Bearer),
    },
    // Assemble public PEM delimiters so secret scans do not mistake them for keys.
    private(
        concat!("-----BEGIN ", "PRIVATE KEY-----").as_bytes(),
        concat!("-----END ", "PRIVATE KEY-----").as_bytes(),
    ),
    private(
        concat!("-----BEGIN ", "RSA PRIVATE KEY-----").as_bytes(),
        concat!("-----END ", "RSA PRIVATE KEY-----").as_bytes(),
    ),
    private(
        concat!("-----BEGIN ", "EC PRIVATE KEY-----").as_bytes(),
        concat!("-----END ", "EC PRIVATE KEY-----").as_bytes(),
    ),
    private(
        concat!("-----BEGIN ", "DSA PRIVATE KEY-----").as_bytes(),
        concat!("-----END ", "DSA PRIVATE KEY-----").as_bytes(),
    ),
    private(
        concat!("-----BEGIN ", "OPENSSH PRIVATE KEY-----").as_bytes(),
        concat!("-----END ", "OPENSSH PRIVATE KEY-----").as_bytes(),
    ),
    private(
        concat!("-----BEGIN ", "ENCRYPTED PRIVATE KEY-----").as_bytes(),
        concat!("-----END ", "ENCRYPTED PRIVATE KEY-----").as_bytes(),
    ),
];

const fn private(prefix: &'static [u8], end: &'static [u8]) -> Builtin {
    Builtin {
        prefix,
        body: 0,
        alphabet: TOKEN,
        insensitive: false,
        marker: b"[masked:PRIVATE_KEY]",
        tail: Tail::Private { end, position: 0 },
    }
}

impl Builtin {
    fn len(&self) -> usize {
        self.prefix.len() + self.body
    }

    // A successful comparison means either a pending prefix or a complete
    // recognition trigger. Bytes past the trigger are deliberately irrelevant.
    fn matches(&self, bytes: &[u8]) -> bool {
        bytes.iter().take(self.len()).enumerate().all(|(i, &byte)| {
            if i < self.prefix.len() {
                // Slack accepts any ASCII letter in the fourth prefix byte.
                if self.prefix == b"xoxb-" && i == 3 {
                    byte.is_ascii_alphabetic()
                } else if self.insensitive {
                    byte.eq_ignore_ascii_case(&self.prefix[i])
                } else {
                    byte == self.prefix[i]
                }
            } else if matches!(self.alphabet, Alphabet::Aws) {
                byte.is_ascii_uppercase() || byte.is_ascii_digit()
            } else {
                self.alphabet.contains(byte)
            }
        })
    }
}

/// The format of [`StreamState`]: version, three flags, the tail's kind and two numbers, then the held bytes.
const STATE_VERSION: u8 = 1;
const STATE_HEADER: usize = 21;
/// The longest body a built-in trigger counts down (AWS keys).
const MAX_BODY: u64 = 16;

fn alphabet_code(alphabet: Alphabet) -> u64 {
    match alphabet {
        Alphabet::Token => 0,
        Alphabet::Bearer => 1,
        Alphabet::Aws => 2,
    }
}

fn alphabet_from_code(code: u64) -> Result<Alphabet, Error> {
    match code {
        0 => Ok(Alphabet::Token),
        1 => Ok(Alphabet::Bearer),
        2 => Ok(Alphabet::Aws),
        _ => Err(Error::StreamState),
    }
}

/// The built-in whose private-key tail ends with `end`.
fn private_index(end: &'static [u8]) -> usize {
    BUILTINS
        .iter()
        .position(|builtin| matches!(builtin.tail, Tail::Private { end: other, .. } if other == end))
        .unwrap_or(usize::MAX)
}

/// A stream's undecided part, from [`Masker::stream_state`]. It may hold the beginning of a secret: it is wiped
/// when dropped and has no Debug output. Keep it in memory only.
pub struct StreamState {
    bytes: Secret,
}

impl StreamState {
    /// The encoded state, for [`Masker::resume`].
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.bytes()
    }
}

/// A literal or built-in trigger that can begin with a given byte.
#[derive(Clone, Copy)]
enum Candidate {
    Literal(usize),
    Builtin(usize),
}

/// One ordered stream. No Debug implementation is provided for secret storage.
pub struct Masker {
    literals: Vec<Literal>,
    hold: Secret,
    held: usize,
    tail: Tail,
    finished: bool,
    fixed_width: bool,
    /// Bytes that can begin a literal or a built-in trigger. Any other byte, met
    /// with nothing held and no open tail, is released unchanged by drain().
    starts: [bool; 256],
    /// For each byte, the literals and built-ins that can begin with it.
    candidates: Vec<Vec<Candidate>>,
    /// Whether push() may release a byte that can begin a trigger after looking ahead in its own input
    /// (off only under the planted fault `masker-rescan`).
    look_ahead: bool,
    display_headers: bool,
}

impl Masker {
    /// Copy eligible environment values and named extra literals into wiped storage.
    /// Does not read the process environment. Invalid configuration fails closed;
    /// caller-owned input copies remain the caller's responsibility to protect.
    pub fn new(env: &[(&str, &str)], extra: &[(&str, &str)]) -> Result<Self, Error> {
        Self::configured(env, extra, false)
    }

    /// Mask recognized bytes with one ASCII star per raw byte instead of labels.
    /// Uses the same matching and stream withholding rules as `new`. Literals
    /// containing stars are rejected: replacement plus adjacent text must not
    /// manufacture another configured secret across a redaction boundary.
    /// Errors never include configuration values; callers must fail closed.
    pub fn new_fixed_width(env: &[(&str, &str)], extra: &[(&str, &str)]) -> Result<Self, Error> {
        Self::configured(env, extra, true)
    }

    /// Mask one complete snapshot for an authenticated owner's live display.
    /// Unconfirmed prefixes are shown; a complete built-in header starts masking
    /// immediately, even before its normal agent-stream minimum body length.
    /// Never use this for agent reads: new/new_fixed_width retain strict hold-back.
    pub fn mask_display(env: &[(&str, &str)], extra: &[(&str, &str)], input: &[u8]) -> Result<Vec<u8>, Error> {
        let mut masker = Self::configured(env, extra, true)?;
        masker.display_headers = true;
        let mut output = masker.push(input)?;
        output.extend(masker.finish()?);
        Ok(output)
    }

    fn configured(
        env: &[(&str, &str)],
        extra: &[(&str, &str)],
        fixed_width: bool,
    ) -> Result<Self, Error> {
        let mut literals: Vec<Literal> = Vec::new();
        for &(name, value) in env
            .iter()
            .filter(|(name, value)| environment_name(name) && value.chars().count() >= 12)
            .chain(extra.iter())
        {
            if !valid_label(name.as_bytes()) {
                return Err(Error::InvalidLabel);
            }
            if value.is_empty() {
                return Err(Error::EmptyLiteral);
            }
            if value.len() > 65_536 {
                return Err(Error::PatternTooLong);
            }
            if fixed_width && value.as_bytes().contains(&b'*') {
                return Err(Error::UnsafeMarker);
            }
            if literals
                .iter()
                .any(|literal| literal.value.bytes() == value.as_bytes())
            {
                continue;
            }
            if literals.len() == 128 {
                return Err(Error::TooManyPatterns);
            }
            // Allocate each secret exactly once, without growth or cloning.
            literals.push(Literal {
                value: Secret::copy(value.as_bytes()),
                marker: Vec::new(),
            });
        }

        if !fixed_width {
            // Validate every effective label, including aliases of duplicate values.
            // Temporary markers use wiped storage until validation establishes that
            // they do not contain configured secrets or built-in recognition triggers.
            for &(name, value) in env
                .iter()
                .filter(|(name, value)| environment_name(name) && value.chars().count() >= 12)
                .chain(extra.iter())
            {
                let label = name.as_bytes();
                if unsafe_output(label, &literals) {
                    return Err(Error::UnsafeMarker);
                }
                let mut marker = Secret::zeroed(8 + label.len() + 1);
                marker.bytes_mut()[..8].copy_from_slice(b"[masked:");
                marker.bytes_mut()[8..8 + label.len()].copy_from_slice(label);
                marker.bytes_mut()[8 + label.len()] = b']';
                if unsafe_output(marker.bytes(), &literals) {
                    return Err(Error::UnsafeMarker);
                }
                if let Some(literal) = literals
                    .iter_mut()
                    .find(|literal| literal.value.bytes() == value.as_bytes())
                    && literal.marker.is_empty()
                {
                    literal.marker = marker.bytes().to_vec();
                }
            }
            for builtin in BUILTINS {
                let label = &builtin.marker[8..builtin.marker.len() - 1];
                if unsafe_output(label, &literals) || unsafe_output(builtin.marker, &literals) {
                    return Err(Error::UnsafeMarker);
                }
            }
        }
        let limit = literals
            .iter()
            .map(|literal| literal.value.bytes().len())
            .chain(BUILTINS.iter().map(Builtin::len))
            .max()
            .unwrap_or(1);
        let mut starts = [false; 256];
        let mut candidates = vec![Vec::new(); 256];
        for (byte, (start, candidates)) in starts.iter_mut().zip(&mut candidates).enumerate() {
            let byte = byte as u8;
            candidates.extend(
                literals
                    .iter()
                    .enumerate()
                    .filter(|(_, literal)| literal.value.bytes()[0] == byte)
                    .map(|(i, _)| Candidate::Literal(i)),
            );
            candidates.extend(
                BUILTINS
                    .iter()
                    .enumerate()
                    .filter(|(_, builtin)| builtin.matches(&[byte]))
                    .map(|(i, _)| Candidate::Builtin(i)),
            );
            *start = !candidates.is_empty();
        }
        Ok(Self {
            starts,
            candidates,
            look_ahead: !faults::planted("masker-rescan"),
            literals,
            hold: Secret::zeroed(limit),
            held: 0,
            tail: Tail::None,
            finished: false,
            fixed_width,
            display_headers: false,
        })
    }

    /// Number of undecided bytes withheld from the agent at this moment.
    pub fn held_bytes(&self) -> usize {
        self.held
    }
    /// Maximum undecided suffix after a push: longest recognition trigger minus one.
    pub fn hold_limit(&self) -> usize {
        self.hold.bytes().len() - 1
    }

    /// Return only bytes safe to release; retain an undecided suffix across calls.
    /// Each command/read stream needs its own instance and ordered input chunks.
    pub fn push(&mut self, input: &[u8]) -> Result<Vec<u8>, Error> {
        if self.finished {
            return Err(Error::Finished);
        }
        let mut output = Vec::with_capacity(input.len());
        let mut index = 0;
        while index < input.len() {
            // Fast path, same result as drain(): with nothing held and no open tail, a byte is released as it is
            // when it cannot begin any trigger, or when every trigger it could begin already differs from the
            // input in hand. Without the second test a long word of such bytes (x's, base64) is held and
            // released one byte at a time, each time compared with every trigger again.
            if self.held == 0 && matches!(self.tail, Tail::None) {
                let mut end = index;
                while end < input.len()
                    && (!self.starts[usize::from(input[end])]
                        || (self.look_ahead && self.begins_nothing(&input[end..])))
                {
                    end += 1;
                }
                if end > index {
                    output.extend_from_slice(&input[index..end]);
                    index = end;
                    continue;
                }
            }
            // Fast path, same result as drain(): with nothing held, the open tail of a recognized token takes
            // every byte of its alphabet.
            if self.held == 0
                && self.look_ahead
                && let Tail::Run(alphabet) = self.tail
            {
                let run = input[index..]
                    .iter()
                    .position(|byte| !alphabet.contains(*byte))
                    .unwrap_or(input.len() - index);
                if run > 0 {
                    if self.fixed_width {
                        output.resize(output.len() + run, b'*');
                    }
                    index += run;
                    continue;
                }
            }
            // drain() always leaves fewer bytes than the buffer capacity. The fixed
            // allocation never grows, even for arbitrarily long input chunks.
            self.hold.bytes_mut()[self.held] = input[index];
            self.held += 1;
            self.drain(false, &mut output);
            index += 1;
            // The bytes still held are the last ones of this input, undecided only because drain() sees no further.
            // When the input in hand already decides the first of them, they go back to the fast path above, which
            // holds a word of trigger-starting bytes (x's) one byte at a time otherwise, from a byte left held at
            // the end of the previous input to the end of the word.
            if self.look_ahead
                && self.held > 0
                && self.held <= index
                && matches!(self.tail, Tail::None)
                && self.begins_nothing(&input[index - self.held..])
            {
                index -= self.held;
                wipe(&mut self.hold.bytes_mut()[..self.held]);
                self.held = 0;
            }
        }
        Ok(output)
    }

    /// Whether the byte at the start of `ahead` begins no trigger, judged from `ahead` alone: every literal and
    /// built-in that can begin with it differs from `ahead` within the bytes there. drain() would hold the byte
    /// until the last of them failed and then release it unchanged; a trigger `ahead` still matches, in part or
    /// whole, is left to drain().
    fn begins_nothing(&self, ahead: &[u8]) -> bool {
        self.candidates[usize::from(ahead[0])].iter().all(|candidate| match *candidate {
            Candidate::Literal(i) => {
                let value = self.literals[i].value.bytes();
                let common = value.len().min(ahead.len());
                ahead[..common] != value[..common]
            }
            Candidate::Builtin(i) => {
                let builtin = &BUILTINS[i];
                let trigger = if self.display_headers { builtin.prefix.len() } else { builtin.len() };
                !builtin.matches(&ahead[..trigger.min(ahead.len())])
            }
        })
    }

    /// The undecided part of this stream: the withheld bytes, the open tail of a recognized secret and whether
    /// the stream ended. With [`Masker::resume`] a masker built the same way in another process goes on exactly
    /// where this one stopped. The withheld bytes may begin a secret, so the state is kept in wiped storage.
    pub fn stream_state(&self) -> StreamState {
        let (tag, a, b) = match self.tail {
            Tail::None => (0u8, 0u64, 0u64),
            Tail::Run(alphabet) => (1, alphabet_code(alphabet), 0),
            Tail::AwsBody(remaining) => (2, remaining as u64, 0),
            Tail::Private { end, position } => (3, private_index(end) as u64, position as u64),
        };
        let mut bytes = Secret::zeroed(STATE_HEADER + self.held);
        let out = bytes.bytes_mut();
        out[0] = STATE_VERSION;
        out[1] = u8::from(self.fixed_width);
        out[2] = u8::from(self.display_headers);
        out[3] = u8::from(self.finished);
        out[4] = tag;
        out[5..13].copy_from_slice(&a.to_le_bytes());
        out[13..21].copy_from_slice(&b.to_le_bytes());
        out[STATE_HEADER..].copy_from_slice(&self.hold.bytes()[..self.held]);
        StreamState { bytes }
    }

    /// Takes over a stream saved with [`Masker::stream_state`]. Only a fresh masker of the same kind (labels or
    /// stars) takes a state, and only one whose withheld bytes fit its hold buffer; anything else is
    /// [`Error::StreamState`] and leaves this masker unchanged.
    pub fn resume(&mut self, state: &[u8]) -> Result<(), Error> {
        let fresh = self.held == 0 && matches!(self.tail, Tail::None) && !self.finished;
        if !fresh || state.len() < STATE_HEADER || state[0] != STATE_VERSION {
            return Err(Error::StreamState);
        }
        let flag = |byte: u8| match byte {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error::StreamState),
        };
        if flag(state[1])? != self.fixed_width || flag(state[2])? != self.display_headers {
            return Err(Error::StreamState);
        }
        let finished = flag(state[3])?;
        let word = |at: usize| {
            let mut buf = [0; 8];
            buf.copy_from_slice(&state[at..at + 8]);
            u64::from_le_bytes(buf)
        };
        let (a, b) = (word(5), word(13));
        let tail = match state[4] {
            0 => Tail::None,
            1 => Tail::Run(alphabet_from_code(a)?),
            2 if a > 0 && a <= MAX_BODY => Tail::AwsBody(a as usize),
            3 => match BUILTINS.get(usize::try_from(a).map_err(|_| Error::StreamState)?).map(|b| b.tail) {
                Some(Tail::Private { end, .. }) if b < end.len() as u64 => {
                    Tail::Private { end, position: b as usize }
                },
                _ => return Err(Error::StreamState),
            },
            _ => return Err(Error::StreamState),
        };
        let held = &state[STATE_HEADER..];
        // drain() always leaves fewer bytes than the buffer holds.
        if held.len() >= self.hold.bytes().len() {
            return Err(Error::StreamState);
        }
        self.hold.bytes_mut()[..held.len()].copy_from_slice(held);
        self.held = held.len();
        self.tail = tail;
        self.finished = finished;
        Ok(())
    }

    /// End the stream, flushing nonmatches and suppressing recognized secret tails.
    /// Calling finish or push again returns a static Finished error.
    pub fn finish(&mut self) -> Result<Vec<u8>, Error> {
        if self.finished {
            return Err(Error::Finished);
        }
        self.finished = true;
        let mut output = Vec::new();
        self.drain(true, &mut output);
        self.tail = Tail::None;
        Ok(output)
    }

    fn consume(&mut self, count: usize) {
        let remaining = self.held - count;
        self.hold.bytes_mut().copy_within(count..self.held, 0);
        wipe(&mut self.hold.bytes_mut()[remaining..self.held]);
        self.held = remaining;
    }

    fn drain(&mut self, eof: bool, output: &mut Vec<u8>) {
        while self.held != 0 {
            let byte = self.hold.bytes()[0];
            match self.tail {
                Tail::Run(alphabet) => {
                    if alphabet.contains(byte) {
                        if self.fixed_width {
                            output.push(b'*');
                        }
                        self.consume(1);
                        continue;
                    }
                    self.tail = Tail::None;
                }
                Tail::AwsBody(remaining) => {
                    if byte.is_ascii_uppercase() || byte.is_ascii_digit() {
                        output.push(b'*');
                        self.tail = if remaining == 1 { Tail::None } else { Tail::AwsBody(remaining - 1) };
                        self.consume(1);
                        continue;
                    }
                    self.tail = Tail::None;
                }
                Tail::Private { end, mut position } => {
                    // Only public delimiter positions are retained, never body
                    // bytes. Prefix fallback handles overlapping hyphen runs.
                    while position > 0 && end[position] != byte {
                        position = public_fallback(end, position);
                    }
                    if end[position] == byte {
                        position += 1;
                    }
                    self.tail = if position == end.len() {
                        Tail::None
                    } else {
                        Tail::Private { end, position }
                    };
                    if self.fixed_width {
                        output.push(b'*');
                    }
                    self.consume(1);
                    continue;
                }
                Tail::None => {}
            }
            let bytes = &self.hold.bytes()[..self.held];
            let mut pending = false;
            let mut best_len = 0;
            let mut best_literal = None;
            let mut best_builtin = None;
            for (i, literal) in self.literals.iter().enumerate() {
                let value = literal.value.bytes();
                let common = bytes.len().min(value.len());
                if bytes[..common] == value[..common] {
                    if bytes.len() < value.len() {
                        pending = true;
                    } else if value.len() > best_len {
                        best_len = value.len();
                        best_literal = Some(i);
                        best_builtin = None;
                    }
                }
            }
            for (i, builtin) in BUILTINS.iter().enumerate() {
                let trigger = if self.display_headers { builtin.prefix.len() } else { builtin.len() };
                if builtin.matches(bytes) {
                    if bytes.len() < trigger {
                        pending = true;
                    } else if trigger > best_len {
                        best_len = trigger;
                        best_builtin = Some(i);
                        best_literal = None;
                    }
                }
            }
            if pending && !eof {
                return;
            }
            if let Some(i) = best_literal {
                if self.fixed_width {
                    output.resize(output.len() + best_len, b'*');
                } else {
                    output.extend_from_slice(&self.literals[i].marker);
                }
                self.consume(best_len);
            } else if let Some(i) = best_builtin {
                if self.fixed_width {
                    output.resize(output.len() + best_len, b'*');
                } else {
                    output.extend_from_slice(BUILTINS[i].marker);
                }
                self.tail = if self.display_headers && BUILTINS[i].body > 0 && matches!(BUILTINS[i].tail, Tail::None) {
                    Tail::AwsBody(BUILTINS[i].body)
                } else { BUILTINS[i].tail };
                self.consume(best_len);
            } else {
                output.push(byte);
                self.consume(1);
            }
        }
    }
}

fn valid_label(label: &[u8]) -> bool {
    !label.is_empty()
        && label.len() <= 64
        && (label[0].is_ascii_alphabetic() || label[0] == b'_')
        && label
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
}

fn environment_name(name: &str) -> bool {
    [
        b"KEY".as_slice(),
        b"TOKEN",
        b"SECRET",
        b"PASSWORD",
        b"PASSWD",
    ]
    .iter()
    .any(|word| {
        name.as_bytes()
            .windows(word.len())
            .any(|window| window.eq_ignore_ascii_case(word))
    })
}

fn unsafe_output(bytes: &[u8], literals: &[Literal]) -> bool {
    literals.iter().any(|literal| {
        bytes
            .windows(literal.value.bytes().len())
            .any(|window| window == literal.value.bytes())
    }) || (0..bytes.len()).any(|start| {
        BUILTINS
            .iter()
            .any(|builtin| bytes.len() - start >= builtin.len() && builtin.matches(&bytes[start..]))
    })
}

// Compute fallback from public delimiter text; no secret byte is copied here.
fn public_fallback(end: &[u8], position: usize) -> usize {
    (1..position)
        .rev()
        .find(|&length| end[..length] == end[position - length..position])
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENV: &[(&str, &str)] = &[("DEPLOY_TOKEN", "abcdefghijklmnop0123")];

    /// A masker constructor: labels or stars.
    type Make = fn(&[(&str, &str)], &[(&str, &str)]) -> Result<Masker, Error>;

    /// A configured literal, two built-in tokens with runs after them, an AWS key, a bearer header and a private
    /// key block: every kind of tail and held prefix the masker keeps between pushes.
    fn stream() -> Vec<u8> {
        let mut out = b"start abcdefghijklmnop0123 then ghp_abcdefghijklmnopq-rest ".to_vec();
        out.extend_from_slice(b"AKIAABCDEFGHIJKLMNOP and Authorization: bearer abc.def~ghi ");
        out.extend_from_slice(concat!("-----BEGIN ", "PRIVATE KEY-----\nMIIBody\n-----END ", "PRIVATE KEY-----").as_bytes());
        out.extend_from_slice(b" end sk-");
        out
    }

    fn whole(make: Make) -> Vec<u8> {
        let mut masker = make(ENV, &[]).unwrap();
        let mut out = masker.push(&stream()).unwrap();
        out.extend(masker.finish().unwrap());
        out
    }

    #[test]
    fn resumed_stream_masks_exactly_like_one_stream() {
        for make in [Masker::new as Make, Masker::new_fixed_width as Make] {
            let expected = whole(make);
            let input = stream();
            for cut in 0..=input.len() {
                let mut before = make(ENV, &[]).unwrap();
                let mut out = before.push(&input[..cut]).unwrap();
                let state = before.stream_state();
                let mut after = make(ENV, &[]).unwrap();
                after.resume(state.as_bytes()).unwrap();
                out.extend(after.push(&input[cut..]).unwrap());
                out.extend(after.finish().unwrap());
                assert_eq!(out, expected, "cut at byte {cut}");
            }
        }
    }

    #[test]
    fn a_state_that_does_not_fit_is_refused() {
        let mut labels = Masker::new(ENV, &[]).unwrap();
        labels.push(b"ghp_abcdefghijklmnop").unwrap();
        let state = labels.stream_state();
        // Another kind of masker, a masker already in use, and damaged states.
        assert_eq!(Masker::new_fixed_width(ENV, &[]).unwrap().resume(state.as_bytes()), Err(Error::StreamState));
        let mut used = Masker::new(ENV, &[]).unwrap();
        used.push(b"ghp_").unwrap();
        assert_eq!(used.resume(state.as_bytes()), Err(Error::StreamState));
        for len in 0..STATE_HEADER {
            assert_eq!(Masker::new(ENV, &[]).unwrap().resume(&state.as_bytes()[..len]), Err(Error::StreamState));
        }
        let mut bad = state.as_bytes().to_vec();
        bad[4] = 9;
        assert_eq!(Masker::new(ENV, &[]).unwrap().resume(&bad), Err(Error::StreamState));
        let mut long = state.as_bytes()[..STATE_HEADER].to_vec();
        long.extend(std::iter::repeat_n(b'x', 4096));
        assert_eq!(Masker::new(ENV, &[]).unwrap().resume(&long), Err(Error::StreamState));
    }
}
