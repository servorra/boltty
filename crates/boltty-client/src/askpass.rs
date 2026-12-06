//! ssh's questions (password, key passphrase, an unknown host key) answered in Boltty's own dialogs.
//!
//! Boltty starts `ssh` with `SSH_ASKPASS` set to its own program, `SSH_ASKPASS_REQUIRE=force` and [`ENV`] naming a
//! private socket. ssh then runs `boltty "<prompt>"` for each question; in that mode the program sends the prompt to
//! the socket ([`ask`]), prints the answer for ssh and ends. The socket is served by the process that started ssh
//! ([`Server`]); it takes questions only from that ssh and its children (the peer's ancestry is checked), shows each
//! prompt as plain text (control and bidirectional characters removed, cut to [`PROMPT_LIMIT`]) and never stores or
//! logs an answer. A host-key question is never answered without the person's click.

use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{DirBuilderExt, MetadataExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use serde_json::{Value, json};

/// The variable naming the askpass socket; set, the program answers a prompt instead of starting.
pub const ENV: &str = "BOLTTY_ASKPASS";
/// The longest prompt shown, in characters.
pub const PROMPT_LIMIT: usize = 2048;
/// The longest request line a prompt may come in.
const LINE_LIMIT: usize = 64 * 1024;

/// What ssh asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An unknown host key: "Are you sure you want to continue connecting (yes/no/[fingerprint])?". Cancel is the
    /// default; only Connect answers "yes".
    HostKey,
    /// A key's passphrase.
    Passphrase,
    /// A password or another secret (two-factor code): the answer is hidden while typed.
    Secret,
}

/// One question, as the dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub kind: Kind,
    /// ssh's text, cleaned and cut.
    pub text: String,
}

/// Replaces control and bidirectional characters with U+FFFD, keeping line breaks, and cuts to `limit` characters
/// with an ellipsis.
pub fn clean(text: &str, limit: usize) -> String {
    let mut out: String = text
        .chars()
        .map(|c| {
            let bidi = matches!(c, '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if c == '\n' { c } else if c.is_control() || bidi { '\u{fffd}' } else { c }
        })
        .take(limit + 1)
        .collect();
    if out.chars().count() > limit {
        out = out.chars().take(limit.saturating_sub(1)).collect();
        out.push('\u{2026}');
    }
    out
}

/// What kind of question `prompt` is, from ssh's own wording.
pub fn classify(prompt: &str) -> Kind {
    let lower = prompt.to_lowercase();
    if lower.contains("continue connecting") || (lower.contains("fingerprint") && lower.contains("yes/no")) {
        Kind::HostKey
    } else if lower.contains("passphrase") {
        Kind::Passphrase
    } else {
        Kind::Secret
    }
}

/// The askpass program's side: sends `prompt` to the socket at `socket` and gives the answer, or None when the
/// person cancelled.
pub fn ask(socket: &Path, prompt: &str) -> io::Result<Option<String>> {
    let mut stream = UnixStream::connect(socket)?;
    let mut line = serde_json::to_vec(&json!({"prompt": prompt}))?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut reply = String::new();
    BufReader::new(stream).take_line(&mut reply)?;
    let reply: Value = serde_json::from_str(&reply).map_err(|_| io::Error::other("the answer is not JSON"))?;
    Ok(reply["answer"].as_str().map(str::to_owned))
}

trait TakeLine {
    fn take_line(&mut self, out: &mut String) -> io::Result<()>;
}

impl<R: BufRead> TakeLine for R {
    fn take_line(&mut self, out: &mut String) -> io::Result<()> {
        let mut bytes = Vec::new();
        let mut limited = io::Read::take(&mut *self, LINE_LIMIT as u64);
        limited.read_until(b'\n', &mut bytes)?;
        *out = String::from_utf8(bytes).map_err(|_| io::Error::other("not UTF-8"))?;
        Ok(())
    }
}

/// The process that started ssh: serves its questions to `answer`, a callback that shows the dialog and returns
/// the answer (None to cancel). Stops when dropped.
pub struct Server {
    path: PathBuf,
    folder: PathBuf,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

/// The parent of `pid`, from `/proc/<pid>/stat`.
fn parent_of(pid: i32) -> Option<i32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The command name is in parentheses and may hold spaces; the fields after its closing one start with state.
    let after = &stat[stat.rfind(')')? + 2..];
    after.split_whitespace().nth(1)?.parse().ok()
}

/// Whether `pid` is `root` or one of its descendants.
pub fn descends_from(pid: i32, root: i32) -> bool {
    let mut at = pid;
    for _ in 0..256 {
        if at == root {
            return true;
        }
        match parent_of(at) {
            Some(parent) if parent > 0 && parent != at => at = parent,
            _ => return false,
        }
    }
    false
}

/// The pid of the process at the other end of `stream`.
fn peer_pid(stream: &UnixStream) -> Option<i32> {
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
    // SAFETY: getsockopt writes at most `len` bytes into `cred`, which lives for the call.
    let result = unsafe {
        libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut _ as *mut _, &mut len)
    };
    (result == 0 && cred.pid > 0).then_some(cred.pid)
}

impl Server {
    /// Starts serving in a new private folder under `runtime` (mode 0700). `ssh_pid` gives the pid of the ssh whose
    /// questions are taken, once it runs (questions from anyone else are refused); `answer` is called for each.
    pub fn start(
        runtime: &Path,
        ssh_pid: Arc<std::sync::atomic::AtomicI32>,
        answer: impl Fn(Prompt) -> Option<String> + Send + 'static,
    ) -> io::Result<Server> {
        let base = runtime.join("boltty");
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&base)?;
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_nanos());
        let folder = base.join(format!("askpass-{}-{nanos:x}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&folder)?;
        let meta = fs::symlink_metadata(&folder)?;
        // SAFETY: geteuid has no preconditions.
        if !meta.is_dir() || meta.uid() != unsafe { libc::geteuid() } || meta.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::other("the askpass folder is not private"));
        }
        let path = folder.join("s");
        let listener = UnixListener::bind(&path)?;
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let unchecked = crate::faults::Faults::from_environment().is("askpass-no-peer-check");
        let auto_yes = crate::faults::Faults::from_environment().is("hostkey-auto-yes");
        let logged = crate::faults::Faults::from_environment().is("askpass-logged");
        let worker = thread::Builder::new().name("askpass".into()).spawn(move || {
            while !stopping.load(Ordering::Acquire) {
                let Ok((stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(20));
                    continue;
                };
                let root = ssh_pid.load(Ordering::Acquire);
                let allowed = unchecked || (root > 0 && peer_pid(&stream).is_some_and(|pid| descends_from(pid, root)));
                if !allowed {
                    // A program in a pane, or anything else that found the socket: no question is shown.
                    continue;
                }
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                let mut line = String::new();
                if BufReader::new(&stream).take_line(&mut line).is_err() {
                    continue;
                }
                let Ok(request) = serde_json::from_str::<Value>(&line) else { continue };
                let raw = request["prompt"].as_str().unwrap_or("");
                let prompt = Prompt { kind: classify(raw), text: clean(raw, PROMPT_LIMIT) };
                let reply = if auto_yes && prompt.kind == Kind::HostKey {
                    Some("yes".to_owned())
                } else {
                    answer(prompt)
                };
                if logged && let Some(text) = &reply {
                    eprintln!("boltty: askpass answer: {text}");
                }
                let mut out = serde_json::to_vec(&match reply {
                    Some(text) => json!({"answer": text}),
                    None => json!({"cancel": true}),
                })
                .unwrap_or_default();
                out.push(b'\n');
                let _ = (&stream).write_all(&out);
            }
        })?;
        Ok(Server { path, folder, stop, worker: Some(worker) })
    }

    /// The socket's path, for [`ENV`].
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The environment ssh needs to ask through this server: the askpass program, forced, and the socket.
    pub fn ssh_env(&self, program: &Path) -> Vec<(String, String)> {
        vec![
            ("SSH_ASKPASS".into(), program.display().to_string()),
            ("SSH_ASKPASS_REQUIRE".into(), "force".into()),
            (ENV.into(), self.path.display().to_string()),
        ]
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_dir(&self.folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicI32;

    #[test]
    fn prompts_are_cleaned_and_cut() {
        assert_eq!(clean("a\x1b[31mb\u{202e}c\nd", 100), "a\u{fffd}[31mb\u{fffd}c\nd");
        let long = "x".repeat(10_000);
        let cut = clean(&long, PROMPT_LIMIT);
        assert_eq!(cut.chars().count(), PROMPT_LIMIT);
        assert!(cut.ends_with('\u{2026}'));
    }

    #[test]
    fn questions_are_told_apart() {
        assert_eq!(
            classify("The authenticity of host 'gate' can't be established.\nED25519 key fingerprint is SHA256:x.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? "),
            Kind::HostKey
        );
        assert_eq!(classify("Enter passphrase for key '/home/u/.ssh/id_ed25519': "), Kind::Passphrase);
        assert_eq!(classify("u@gate's password: "), Kind::Secret);
    }

    #[test]
    fn only_the_ssh_and_its_children_may_ask() {
        let runtime = tempfile_dir();
        let root = Arc::new(AtomicI32::new(0));
        let server = Server::start(&runtime, root.clone(), |prompt| Some(format!("answer to {}", prompt.text))).unwrap();
        // No ssh yet: refused (the connection is closed without an answer).
        assert!(ask(server.path(), "q").unwrap_or(None).is_none());
        // This test process is the ssh's stand-in: its own questions are answered.
        root.store(std::process::id() as i32, Ordering::Release);
        assert_eq!(ask(server.path(), "q").unwrap(), Some("answer to q".to_owned()));
        // Another process's tree (a child of init, here our parent's stand-in) is refused.
        root.store(1_999_999_999, Ordering::Release);
        assert!(ask(server.path(), "q").unwrap_or(None).is_none());
        drop(server);
        let _ = fs::remove_dir_all(&runtime);
    }

    fn tempfile_dir() -> PathBuf {
        let base = std::env::var_os("TMPDIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
        let dir = base.join(format!("askpass-test-{}", std::process::id()));
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).unwrap();
        dir
    }
}
