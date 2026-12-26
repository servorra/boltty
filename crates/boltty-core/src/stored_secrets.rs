//! The secrets Boltty keeps in the system keyring (the sign-ins' tokens, the models' keys), learned by the masker beside
//! the open socket. A keyring may wait for its password, or never answer: the server serves meanwhile, and the masking
//! policy is held (`masking::Policy::hold`), so nothing masked by it leaves the server until the secrets are known, the
//! keyring says that none is stored, or there is no keyring. Time never ends the hold.
//!
//! What was found is recorded by item name in `keyring.json` in Boltty's state folder (never a secret), so a keyring that
//! does not answer holds nothing where nothing is stored.
use super::*;
use std::collections::BTreeSet;
use std::future::Future;

/// How long the keyring may take to answer one look.
const ASK_LIMIT: Duration = Duration::from_secs(10);
/// How long a request of the user's own may take: it may wait for the keyring's password.
const USER_LIMIT: Duration = Duration::from_secs(120);
/// Finished commands a pane keeps for saved history and the logs while the policy is held.
pub(super) const SEALED_MAX: usize = 8 * 1024 * 1024;
const RECORD: &str = "keyring.json";

/// Runs `work` on this thread until it is done, or for `limit` at most; what it asked for is dropped then.
fn within<T>(limit: Duration, work: impl Future<Output = T>) -> Option<T> {
    struct Unpark(std::thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Unpark(std::thread::current())).into();
    let mut context = std::task::Context::from_waker(&waker);
    let mut work = std::pin::pin!(work);
    let end = Instant::now() + limit;
    loop {
        if let std::task::Poll::Ready(done) = work.as_mut().poll(&mut context) {
            return Some(done);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        std::thread::park_timeout(left);
    }
}

/// Runs a request of the user's own on the keyring; `unanswered` when it does not answer.
pub(super) fn ask<T>(unanswered: T, work: impl Future<Output = T>) -> T {
    within(USER_LIMIT, work).unwrap_or(unanswered)
}
pub(super) const NO_ANSWER: &str = "the system keyring does not answer";

/// The user's keyring, unlocked when the user lets it.
pub(super) async fn keyring() -> Result<oo7::Keyring, String> {
    // Connecting is the first answer a keyring gives, and needs no password.
    let opened = std::thread::spawn(|| within(ASK_LIMIT, oo7::Keyring::new()));
    let keyring = opened
        .join()
        .ok()
        .flatten()
        .ok_or_else(|| NO_ANSWER.to_owned())?
        .map_err(|e| e.to_string())?;
    let _ = keyring.unlock().await;
    Ok(keyring)
}

/// A secret to learn: how the keyring finds it, and what the masker calls it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Wanted {
    pub attribute: &'static str,
    pub value: String,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    ChatGpt,
    Provider(ai_signin::Provider),
    Key,
}

/// What one look at the keyring said of one wanted secret.
enum Found {
    /// The stored values: none when it is not stored.
    Values(Vec<Vec<u8>>),
    /// It is stored and locked, or the locked keyring does not say.
    Locked,
}

/// Why a look had no result.
enum Failed {
    /// There is no bus or no secret service: nothing can be stored or read.
    NoKeyring,
    Other,
}

/// The errors that say there is no keyring at all. Any other error is asked about again.
fn failure(error: &oo7::dbus::Error) -> Failed {
    let text = format!("{error:?}");
    let none = ["ServiceUnknown", "NameHasNoOwner", "Spawn", "NotFound", "ConnectionRefused", "Address("];
    if none.iter().any(|name| text.contains(name)) { Failed::NoKeyring } else { Failed::Other }
}

/// Looks every wanted secret up without unlocking anything. With `unlock`, what is locked is unlocked first, which may
/// ask the user for the password.
async fn look(wanted: &[Wanted], unlock: bool) -> Result<Vec<Found>, Failed> {
    let failed = |error: oo7::dbus::Error| failure(&error);
    let service = oo7::dbus::Service::new().await.map_err(failed)?;
    let collections = service.collections().await.map_err(failed)?;
    let mut found = Vec::new();
    for secret in wanted {
        let mut values = Vec::new();
        let mut locked = false;
        for collection in &collections {
            let items = collection.search_items(&[(secret.attribute, secret.value.as_str())]).await.map_err(failed)?;
            // The planted `keyring-always-unlock` asks for the password whatever a locked keyring lists.
            let always = crate::faults::planted("keyring-always-unlock");
            // Some keyrings list nothing of a locked collection: finding nothing there says nothing.
            if items.is_empty()
                && collection.is_locked().await.map_err(failed)?
                && (always || collection.items().await.map_err(failed)?.is_empty())
            {
                if unlock {
                    let _ = collection.unlock(None).await;
                }
                locked = true;
            }
            for item in items {
                if item.is_locked().await.map_err(failed)? {
                    if unlock {
                        let _ = item.unlock(None).await;
                    }
                    locked = true;
                    continue;
                }
                values.push(item.secret().await.map_err(failed)?.as_bytes().to_vec());
            }
        }
        found.push(if locked { Found::Locked } else { Found::Values(values) });
    }
    Ok(found)
}

/// Which items the keyring was seen to hold (true) or not to hold (false).
fn read_record() -> BTreeMap<String, bool> {
    if crate::faults::planted("record-ignored") {
        return BTreeMap::new();
    }
    std::fs::read(ai_signin::state_folder().join(RECORD))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn change_record(change: impl FnOnce(&mut BTreeMap<String, bool>)) -> std::io::Result<()> {
    use std::io::Write as _;
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let before = read_record();
    let mut record = before.clone();
    change(&mut record);
    if record == before {
        return Ok(());
    }
    let folder = ai_signin::state_folder();
    std::fs::create_dir_all(&folder)?;
    let temp = folder.join(format!(".{RECORD}.{}", std::process::id()));
    let _ = std::fs::remove_file(&temp);
    let mut file = platform::create_private_file(&temp)?;
    file.write_all(&serde_json::to_vec(&record)?)?;
    file.sync_all()?;
    std::fs::rename(&temp, folder.join(RECORD))
}

/// Records that `item` (a user name or an address, as it is looked up) is about to be stored: from here on a keyring that
/// does not answer holds the masker for it. Called before every write to the keyring.
pub fn about_to_store(item: &str) -> std::io::Result<()> {
    change_record(|record| {
        record.insert(item.to_owned(), true);
    })
}

/// The secrets being learned.
#[derive(Default)]
pub(super) struct Learning {
    state: Mutex<LearnState>,
    changed: Condvar,
}

#[derive(Default)]
struct LearnState {
    /// The secrets asked for.
    wanted: BTreeMap<Wanted, Asked>,
    asked: u64,
    running: bool,
    /// The password was asked for: once in a server's life.
    prompted: bool,
}

#[derive(Clone, Copy)]
struct Asked {
    /// The policy is held until this one is known.
    holds: bool,
    /// Which request asked last: a look that began before it does not settle it.
    at: u64,
}

impl Learning {
    fn wake(&self) {
        // Taken so that a learner about to sleep sees the change.
        drop(self.state.lock().unwrap());
        self.changed.notify_all();
    }
}

impl Engine {
    /// The stored sign-ins and every key asked for go to the masker beside the open socket; nothing masked leaves the
    /// server before it knows them. Nothing with AI features off: the keyring is not read then. A server that `took_over`
    /// has the secrets the old one knew: it is held only if the old one was.
    pub fn learn_stored_secrets(&self, took_over: bool) {
        if self.post_ai() && !crate::faults::planted("postai-reads-keyring") {
            self.stop_learning();
            return;
        }
        let known = took_over && self.0.1.policy.held().is_none();
        self.learn(Self::sign_ins(), !known);
        // The planted `keyring-before-socket` waits here for the keyring, as the server once did.
        while crate::faults::planted("keyring-before-socket") && self.0.1.policy.held().is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Learns `secrets`; the policy is held for the ones that may be stored, with `hold`.
    pub(super) fn learn(&self, secrets: Vec<Wanted>, hold: bool) {
        let record = read_record();
        let mut state = self.0.1.learning.state.lock().unwrap();
        for secret in secrets {
            let holds = hold && record.get(&secret.value) != Some(&false);
            state.asked += 1;
            let at = state.asked;
            let before = state.wanted.get(&secret).is_some_and(|asked| asked.holds);
            state.wanted.insert(secret, Asked { holds: holds || before, at });
        }
        if state.wanted.values().any(|asked| asked.holds) {
            self.0.1.policy.hold();
        } else if self.0.1.policy.release() {
            let engine = self.clone();
            std::thread::spawn(move || engine.send_held_back());
        }
        if state.running {
            drop(state);
            self.0.1.learning.changed.notify_all();
            return;
        }
        let engine = Arc::downgrade(&self.0);
        let safety = self.0.1.clone();
        state.running =
            std::thread::Builder::new().name("keyring".into()).spawn(move || learn_until_known(&engine, &safety)).is_ok();
    }

    /// AI features were turned off: agents are off and the keyring is not read, so nothing is held for it.
    pub(super) fn stop_learning(&self) {
        self.0.1.learning.state.lock().unwrap().wanted.clear();
        self.0.1.learning.changed.notify_all();
        if self.0.1.policy.release() {
            let engine = self.clone();
            // On a thread of its own: the caller holds the locks the panes' texts need.
            std::thread::spawn(move || engine.send_held_back());
        }
    }

    /// Waits at most `limit` for a keyring that answers quickly, so a request made as the server starts is not refused
    /// for the moment it takes.
    pub fn settle_secrets(&self, limit: Duration) {
        let end = Instant::now() + limit;
        while self.0.1.policy.held() == Some(masking::PENDING) && Instant::now() < end && !self.0.1.stopping() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Why masked text is held back now, for the window's notice: None when nothing is, or not for long yet.
    pub(super) fn secrets_notice(&self) -> Option<&'static str> {
        self.0.1.policy.held().filter(|reason| *reason != masking::PENDING)
    }

    /// What was held back goes on, masked by the secrets known now.
    fn send_held_back(&self) {
        let tabs: Vec<Arc<Tab>> = {
            let state = self.0.0.lock().unwrap();
            state.tabs.values().chain(state.sides.values()).cloned().collect()
        };
        let mut dropped = 0;
        for tab in tabs {
            dropped += tab.release_held();
        }
        if dropped > 0 {
            let commands = if dropped == 1 { "1 finished command".to_owned() } else { format!("{dropped} finished commands") };
            self.notice(&format!(
                "{commands} did not reach saved history or the logs: more than 8 MiB waited for the system keyring"
            ));
        }
        self.0.1.window_signal.notify();
    }

    /// One wanted secret's stored value into the masker, whatever of it is a secret.
    fn learn_value(&self, kind: Kind, value: &[u8]) {
        match kind {
            Kind::Key => {
                if let Ok(key) = std::str::from_utf8(value)
                    && !key.trim().is_empty()
                {
                    self.register_secret(key.trim());
                }
            }
            Kind::ChatGpt | Kind::Provider(_) => {
                let Ok(record) = serde_json::from_slice::<Value>(value) else { return };
                for token in ["access_token", "refresh_token", "id_token"] {
                    let token = record[token].as_str().unwrap_or_default();
                    match kind {
                        Kind::Provider(provider) => self.register_provider_secret(provider, token),
                        _ => self.register_signin_secret(token),
                    }
                }
            }
        }
    }
}

/// The learner's thread: asks until every wanted secret is known or known not to be stored.
fn learn_until_known(engine: &std::sync::Weak<Inner>, safety: &Arc<events::Safety>) {
    let mut silent = 0_u32;
    loop {
        let (wanted, asked) = {
            let mut state = safety.learning.state.lock().unwrap();
            if state.wanted.is_empty() || safety.stopping() {
                state.running = false;
                return;
            }
            (state.wanted.keys().cloned().collect::<Vec<Wanted>>(), state.asked)
        };
        let looked = within(ASK_LIMIT, look(&wanted, false));
        let Some(engine) = engine.upgrade().map(Engine) else { return };
        let mut settled = BTreeSet::new();
        let mut locked = Vec::new();
        let mut wait = Duration::from_secs(5);
        match looked {
            Some(Ok(found)) => {
                silent = 0;
                let mut seen = Vec::new();
                for (secret, found) in wanted.iter().zip(found) {
                    match found {
                        Found::Values(values) => {
                            seen.push((secret.value.clone(), !values.is_empty()));
                            for value in values {
                                engine.learn_value(secret.kind, &value);
                            }
                            settled.insert(secret.clone());
                        }
                        Found::Locked => locked.push(secret.clone()),
                    }
                }
                if let Err(error) = change_record(|record| record.extend(seen)) {
                    eprintln!("boltty: {RECORD} was not written: {error}");
                }
            }
            Some(Err(Failed::NoKeyring)) => settled.extend(wanted.iter().cloned()),
            Some(Err(Failed::Other)) | None => {
                silent += 1;
                wait = Duration::from_secs(if silent < 6 { 5 } else { 30 });
            }
        }
        let mut state = safety.learning.state.lock().unwrap();
        state.wanted.retain(|secret, last| last.at > asked || !settled.contains(secret));
        // A locked keyring is unlocked only for what may be stored in it.
        locked.retain(|secret| state.wanted.get(secret).is_some_and(|last| last.holds));
        state.wanted.retain(|_, last| last.holds || last.at > asked || silent > 0);
        safety.policy.set_locked(!locked.is_empty());
        let released = !state.wanted.values().any(|last| last.holds) && safety.policy.release();
        if !locked.is_empty() && (!std::mem::replace(&mut state.prompted, true) || crate::faults::planted("keyring-prompt-again")) {
            let safety = safety.clone();
            // The prompt waits for the user on a thread of its own; meanwhile the keyring is only looked at.
            std::thread::spawn(move || {
                let _ = futures::executor::block_on(look(&locked, true));
                if crate::faults::planted("keyring-refused-is-ready") {
                    safety.learning.state.lock().unwrap().wanted.clear();
                    safety.policy.release();
                }
                safety.learning.wake();
            });
        }
        if released {
            drop(state);
            engine.send_held_back();
            continue;
        }
        drop(engine);
        if state.wanted.is_empty() {
            continue;
        }
        // Woken by the prompt's answer, a new secret to learn, or AI features turned off.
        let _ = safety.learning.changed.wait_timeout(state, wait).unwrap();
    }
}
