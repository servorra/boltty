//! One policy captured by the server; every output stream has its own matcher.
#[path = "handover/masking.rs"]
mod handover;
use super::*;
use boltty_mask::Masker;

pub(super) struct Policy {
    environment: Vec<(String, String)>,
    invalid_environment: bool,
    extra: Mutex<Vec<(String, String)>>,
    /// Set while stored secrets are still unknown (stored_secrets.rs): every strict call fails then.
    held: Mutex<Option<Held>>,
}
/// A line with its strict mask, and how many literals were known when it was masked.
pub(super) struct MaskedLine {
    line: String,
    literals: usize,
    masked: String,
}
/// The policy waits for stored secrets.
#[derive(Clone, Copy)]
struct Held {
    since: Instant,
    locked: bool,
}
/// Nothing is wrong yet: a keyring that answers takes milliseconds.
pub(super) const PENDING: &str = "The system keyring has not answered yet. Try again in a moment.";
/// A command printed more than is kept while the policy was held.
pub(super) const OUTGREW: &str =
    "this command printed more than 8 MiB while Boltty waited for the system keyring, so its masked output is not available";
const LOCKED: &str = "The system keyring is locked. Unlock it, or turn AI features off.";
const SILENT: &str = "The system keyring does not answer. Restart it or log in again, or turn AI features off.";
/// How long the keyring may take before the reason says that something is wrong.
const PENDING_FOR: Duration = Duration::from_secs(3);
/// The marker a held server's saved literals carry, so the next build starts held too (handover/masking.rs).
const HELD_MARKER: &str = "BOLTTY_KEYRING_PENDING";
std::thread_local! {
    /// This thread serves a request of the owner's, whose window shows what it reads.
    static OWNER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// This thread writes a file: only the planted faults tell the two apart.
    static SAVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Says whether the request this thread serves is the owner's.
pub fn set_request_owner(owner: bool) {
    OWNER.with(|o| o.set(owner));
}
/// Runs `work`, which masks text for a file.
pub(super) fn saving<T>(work: impl FnOnce() -> T) -> T {
    let before = SAVING.with(|s| s.replace(true));
    let done = work();
    SAVING.with(|s| s.set(before));
    done
}
impl Policy {
    /// Holds every strict call until [`Policy::release`].
    pub(super) fn hold(&self) {
        self.held.lock().unwrap().get_or_insert_with(|| Held { since: Instant::now(), locked: false });
    }
    /// Ends the hold; whether there was one.
    pub(super) fn release(&self) -> bool {
        self.held.lock().unwrap().take().is_some()
    }
    pub(super) fn set_locked(&self, locked: bool) {
        if let Some(held) = &mut *self.held.lock().unwrap() {
            held.locked = locked;
        }
    }
    /// Why the policy is held, or None.
    pub(super) fn held(&self) -> Option<&'static str> {
        let held = self.held.lock().unwrap();
        // The planted `keyring-time-lifts` ends the hold after 30 s, whatever is known.
        let lifted = |held: &Held| crate::faults::planted("keyring-time-lifts") && held.since.elapsed() > Duration::from_secs(30);
        held.filter(|held| !lifted(held)).map(|held| match held {
            Held { since, .. } if since.elapsed() < PENDING_FOR => PENDING,
            Held { locked: true, .. } => LOCKED,
            Held { .. } => SILENT,
        })
    }
    /// Err while the policy is held. The planted `reads-before-secrets` lets every read through, `saves-before-secrets`
    /// what goes to a file.
    pub(super) fn ready(&self) -> Result<(), CoreError> {
        let passes = if SAVING.with(std::cell::Cell::get) { "saves-before-secrets" } else { "reads-before-secrets" };
        match self.held() {
            Some(reason) if !crate::faults::planted(passes) && !crate::faults::planted("keyring-no-hold") => Err(error("secrets_pending", reason)),
            _ => Ok(()),
        }
    }
    /// Text the owner's own window shows as part of its view (a title, a program's name): masked by every secret known
    /// so far while the policy is held, as the live view is. For anyone else the strict mask, and no text without it.
    pub(super) fn label(&self, text: &str) -> String {
        if OWNER.with(std::cell::Cell::get) { self.owner_label(text) } else { self.text(text, true).unwrap_or_default() }
    }
    /// As [`Policy::label`], for what only the owner's window can ask for.
    pub(super) fn owner_label(&self, text: &str) -> String {
        self.known_bytes(text.as_bytes(), true).map(|safe| String::from_utf8_lossy(&safe).into_owned()).unwrap_or_default()
    }
}
impl Policy {
    pub fn capture() -> Self {
        let mut environment = Vec::new();
        let mut invalid_environment = false;
        for (name, value) in std::env::vars_os() {
            let upper = name.to_string_lossy().to_ascii_uppercase();
            if !["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD"]
                .iter()
                .any(|word| upper.contains(word))
            {
                continue;
            }
            match (name.into_string(), value.into_string()) {
                (Ok(name), Ok(value)) => environment.push((name, value)),
                _ => invalid_environment = true,
            }
        }
        Self {
            environment,
            invalid_environment,
            extra: Mutex::new(Vec::new()),
            held: Mutex::new(None),
        }
    }
    pub fn stream(&self) -> Result<Masker, CoreError> {
        self.ready()?;
        self.known_stream()
    }
    /// A stream that hides the secrets known now, held or not.
    pub(super) fn known_stream(&self) -> Result<Masker, CoreError> {
        if self.invalid_environment {
            return Err(error("masking_unavailable", "invalid masking policy"));
        }
        let env: Vec<_> = self
            .environment
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let extra = self.extra.lock().unwrap();
        let extra: Vec<_> = extra
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        Masker::new_fixed_width(&env, &extra)
            .map_err(|_| error("masking_unavailable", "invalid masking policy"))
    }
    /// How many secrets are known besides the environment's. They only ever become more, so text masked at one count
    /// stays right for as long as the count does.
    pub(super) fn known_secrets(&self) -> usize {
        self.extra.lock().unwrap().len()
    }
    pub fn add_literal(&self, label: &str, value: &str) -> Result<(), CoreError> {
        if self.invalid_environment {
            return Err(error("masking_unavailable", "invalid masking policy"));
        }
        let env: Vec<_> = self
            .environment
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let mut extra = self.extra.lock().unwrap();
        if extra.iter().any(|(_, known)| known == value) {
            return Ok(());
        }
        let mut candidate: Vec<_> = extra
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        candidate.push((label, value));
        Masker::new_fixed_width(&env, &candidate)
            .map_err(|_| error("masking_unavailable", "invalid masking policy"))?;
        extra.push((label.into(), value.into()));
        Ok(())
    }
    /// Mask complete logical context before callers paginate or select a range.
    /// Undecided active suffixes are unavailable, never treated as end-of-stream.
    pub fn bytes(&self, bytes: &[u8], complete: bool) -> Result<Vec<u8>, CoreError> {
        self.ready()?;
        self.known_bytes(bytes, complete)
    }
    fn known_bytes(&self, bytes: &[u8], complete: bool) -> Result<Vec<u8>, CoreError> {
        let mut stream = self.known_stream()?;
        crate::mask_count::note("-", bytes.len(), "read");
        let mut safe = stream
            .push(bytes)
            .map_err(|_| error("masking_unavailable", "masking failed"))?;
        if complete {
            safe.extend(
                stream
                    .finish()
                    .map_err(|_| error("masking_unavailable", "masking failed"))?,
            );
        }
        Ok(safe)
    }
    /// Whether a known secret value holds a line break, so a match could start lines above any line that shows it:
    /// the owner's live view is then masked with the whole history (terminal.rs, `display_window`).
    pub(super) fn spans_lines(&self) -> bool {
        self.environment.iter().chain(self.extra.lock().unwrap().iter()).any(|(_, value)| value.contains(['\n', '\r']))
    }
    /// Only authenticated owner snapshots may show unconfirmed prefixes.
    pub(super) fn display_bytes(&self, bytes: &[u8]) -> Result<Vec<u8>, CoreError> {
        if self.invalid_environment { return Err(error("masking_unavailable", "invalid masking policy")); }
        let env: Vec<_> = self.environment.iter().map(|(k,v)| (k.as_str(),v.as_str())).collect();
        let extra = self.extra.lock().unwrap();
        let extra: Vec<_> = extra.iter().map(|(k,v)| (k.as_str(),v.as_str())).collect();
        Masker::mask_display(&env, &extra, bytes)
            .map_err(|_| error("masking_unavailable", "masking failed"))
    }
    pub fn text(&self, text: &str, complete: bool) -> Result<String, CoreError> {
        Ok(String::from_utf8_lossy(&self.bytes(text.as_bytes(), complete)?).into_owned())
    }
    /// As [`Policy::text`] for a whole line that is asked for again and again: `last` has the answer while the line is the
    /// same and no secret became known since. Literals are only ever added, so their number tells.
    pub(super) fn line(&self, line: &str, last: &mut Option<MaskedLine>) -> Result<String, CoreError> {
        self.ready()?;
        // Counted before the masking: one added meanwhile makes the next call mask again.
        let literals = self.extra.lock().unwrap().len();
        if let Some(last) = last.as_ref()
            && last.line == line
            && (last.literals == literals || crate::faults::planted("masked-line-kept"))
        {
            return Ok(last.masked.clone());
        }
        let masked = self.text(line, true)?;
        *last = Some(MaskedLine { line: line.to_owned(), literals, masked: masked.clone() });
        Ok(masked)
    }
    /// Strict screen/history/search context, masked before pagination or selection.
    pub fn terminal_lines(&self, terminal: &crate::terminal::Terminal) -> Result<Vec<String>, CoreError> {
        self.terminal_lines_mode(terminal, false)
    }
    /// Owner live display only; history/search/copy/agent projections stay strict.
    #[cfg(test)]
    pub fn display_lines(&self, terminal: &crate::terminal::Terminal) -> Result<Vec<String>, CoreError> {
        self.terminal_lines_mode(terminal, true)
    }
    fn terminal_lines_mode(&self, terminal: &crate::terminal::Terminal, display: bool) -> Result<Vec<String>, CoreError> {
        let (_, _, lines, wraps, truncated) = terminal.text_context();
        self.mask_text(crate::terminal::TextCopy { lines, wraps, truncated, cursor: terminal.text_cursor() }, display)
    }
    /// The owner's live display of a copy taken with `Terminal::display_copy`, masked without the terminal's lock.
    pub(crate) fn display_text(&self, text: crate::terminal::TextCopy) -> Result<Vec<String>, CoreError> {
        self.mask_text(text, true)
    }
    fn mask_text(&self, text: crate::terminal::TextCopy, display: bool) -> Result<Vec<String>, CoreError> {
        let crate::terminal::TextCopy { mut lines, wraps, truncated, cursor } = text;
        if display { self.mask_display_lines(&mut lines, &wraps, cursor)?; }
        else { self.mask_lines(&mut lines, &wraps, cursor)?; }
        if truncated {
            for (line, wrapped) in lines.iter_mut().zip(&wraps) {
                *line = "*".repeat(line.len());
                if !wrapped { break; }
            }
        }
        Ok(lines)
    }
    pub fn block(
        &self,
        block: &mut crate::terminal::Block,
        complete: bool,
    ) -> Result<(), CoreError> {
        block.output = self.text(&block.output, complete)?;
        // A block's command is held as typed; it is masked here, whole, like its output.
        if let Some(command) = &mut block.command
            && !crate::faults::command_mask_skipped()
            && !crate::faults::copy_unmasked()
        {
            *command = self.text(command, true)?;
        }
        Ok(())
    }
    pub fn value(&self, value: &Value) -> Result<Value, CoreError> {
        Ok(match value {
            Value::String(s) => Value::String(self.text(s, true)?),
            Value::Array(a) => {
                Value::Array(a.iter().map(|v| self.value(v)).collect::<Result<_, _>>()?)
            }
            Value::Object(o) => {
                let mut out = serde_json::Map::new();
                for (key, value) in o {
                    let lower = key.to_ascii_lowercase();
                    if lower.contains("token")
                        || lower.contains("capability")
                        || lower.contains("auth")
                    {
                        continue;
                    }
                    // Input payloads must be decoded before masking, not scanned as base64.
                    let value = if key == "data" {
                        if let Some(encoded) = value.as_str() {
                            match base64::engine::general_purpose::STANDARD.decode(encoded) {
                                Ok(mut bytes) => {
                                    let safe = self.bytes(&bytes, true);
                                    bytes.fill(0);
                                    std::hint::black_box(&bytes);
                                    json!(base64::engine::general_purpose::STANDARD.encode(safe?))
                                }
                                Err(_) => self.value(value)?,
                            }
                        } else {
                            self.value(value)?
                        }
                    } else {
                        self.value(value)?
                    };
                    out.insert(self.text(key, true)?, value);
                }
                Value::Object(out)
            }
            _ => value.clone(),
        })
    }
}

impl Drop for Policy {
    fn drop(&mut self) {
        for (_, value) in self
            .environment
            .iter_mut()
            .chain(self.extra.get_mut().unwrap().iter_mut())
        {
            // Best effort for the captured copy; matcher storage wipes itself.
            let mut bytes = std::mem::take(value).into_bytes();
            bytes.fill(0);
            std::hint::black_box(&bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_claude_stays_readable() {
        // Synthetic owner capability, never a machine credential. Its prefix
        // overlaps ordinary typed text; neither Claud nor Claude is a secret.
        let policy = Policy { environment: Vec::new(), invalid_environment: false, extra: Mutex::new(Vec::new()), held: Mutex::new(None) };
        policy.add_literal("BOLTTY_OWNER_TOKEN", &format!("de{}", "0".repeat(62))).unwrap();
        let mut terminal = crate::terminal::Terminal::new(2, 80);
        for expected in ["C", "Cl", "Cla", "Clau", "Claud", "Claude"] {
            terminal.feed("bash", &expected.as_bytes()[expected.len()-1..]);
            let visible = policy.display_lines(&terminal).unwrap();
            assert_eq!(visible[0].trim_end(), expected);
        }
        assert_eq!(policy.display_lines(&terminal).unwrap()[0].trim_end(), "Claude");
        assert_eq!(policy.terminal_lines(&terminal).unwrap()[0].trim_end(), "Clau**");
        assert_eq!(policy.bytes(b"Claude", false).unwrap(), b"Clau");
        // Header-complete values are hidden even below the agent trigger length.
        let mut token = crate::terminal::Terminal::new(2, 80);
        token.feed("bash", b"sk-A");
        assert!(policy.display_lines(&token).unwrap()[0].trim_end() == "****");
        assert!(policy.bytes(b"sk-A", false).unwrap().is_empty());
        let mut known = crate::terminal::Terminal::new(2, 80);
        let generated = format!("de{}", "0".repeat(62));
        known.feed("bash", generated.as_bytes());
        assert!(policy.display_lines(&known).unwrap()[0].trim_end() == "*".repeat(64));
        assert!(policy.terminal_lines(&known).unwrap()[0].trim_end() == "*".repeat(64));
    }

    #[test]
    fn a_kept_line_is_masked_again_when_a_secret_becomes_known() {
        let policy = Policy { environment: Vec::new(), invalid_environment: false, extra: Mutex::new(Vec::new()), held: Mutex::new(None) };
        let secret = format!("de{}", "3".repeat(30));
        let line = format!("login {secret} now");
        let mut last = None;
        assert_eq!(policy.line(&line, &mut last).unwrap(), line);
        assert_eq!(policy.line(&line, &mut last).unwrap(), line);
        policy.add_literal("A_KEY", &secret).unwrap();
        let hidden = format!("login {} now", "*".repeat(32));
        assert_eq!(policy.line(&line, &mut last).unwrap(), hidden);
        assert_eq!(policy.line(&line, &mut last).unwrap(), hidden);
        assert_eq!(policy.line("ls", &mut last).unwrap(), "ls");
        // While stored secrets are awaited there is no line at all, also not the kept one.
        policy.hold();
        assert_eq!(policy.line("ls", &mut last).unwrap_err().code, "secrets_pending");
    }

    #[test]
    fn secret_in_a_flood_never_reaches_a_read() {
        // A synthetic literal, never a machine credential. One thread floods the terminal with filler and the
        // secret on its own line every 37 lines; the other reads the screen the way the window's snapshot does
        // (copy under the lock, mask after it). No read may show the whole secret.
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        let secret = format!("de{}", "7".repeat(62));
        let policy = Policy { environment: Vec::new(), invalid_environment: false, extra: Mutex::new(Vec::new()), held: Mutex::new(None) };
        policy.add_literal("BOLTTY_OWNER_TOKEN", &secret).unwrap();
        let terminal = Arc::new(Mutex::new(crate::terminal::Terminal::new(24, 80)));
        let done = Arc::new(AtomicBool::new(false));
        let feeder = {
            let (terminal, done, secret) = (terminal.clone(), done.clone(), secret.clone());
            std::thread::spawn(move || {
                for line in 0..3000 {
                    let text = if line % 37 == 18 { format!("{secret}\r\n") } else { format!("{line:05} {}\r\n", "x".repeat(60)) };
                    terminal.lock().unwrap().feed("bash", text.as_bytes());
                }
                done.store(true, Ordering::Release);
            })
        };
        let screen_text = |snapshot: &crate::TerminalSnapshot| -> Vec<String> {
            snapshot.cells.chunks(snapshot.cols).map(|row| row.iter().map(|cell| cell.ch).collect()).collect()
        };
        let mut reads = 0;
        let mut masked_seen = 0;
        loop {
            let finished = done.load(Ordering::Acquire);
            let (text, screen) = terminal.lock().unwrap().display_copy();
            let rows = screen_text(&screen.masked(&policy.display_text(text).unwrap()));
            assert!(rows.iter().all(|row| !row.contains(&secret)), "read {reads} shows the secret unmasked");
            masked_seen += rows.iter().filter(|row| row.starts_with(&"*".repeat(64))).count();
            reads += 1;
            if finished { break; }
        }
        feeder.join().unwrap();
        // The reads overlapped the flood, and the secret was on screen, masked, in at least the last one.
        assert!(reads > 1, "only {reads} read during the flood");
        assert!(masked_seen > 0, "no read showed the secret's line masked");
    }
}
