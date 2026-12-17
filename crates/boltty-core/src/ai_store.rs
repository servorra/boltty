//! Saved AI conversations: each pane's conversation with Ask and the help panel, and its compaction records, kept on
//! disk so they come back after a server restart or a reboot (designs/signin-prompts-plan.md section 7).
//!
//! Where: `$XDG_STATE_HOME/boltty/ai/` (else `~/.local/state/boltty/ai/`), the folder 0700, one file per conversation,
//! `conversation-<id>.json`, 0600. The pane is named inside by its restore id (`restore_support`), which survives a
//! restart, so a restored pane finds its conversation again.
//!
//! How: every write goes to `conversation-<id>.json.tmp` (0600 from the start), is synced, renamed over the file and
//! the folder synced, so a crash leaves the last good file; a `.tmp` found at start is removed. Every text is masked
//! before it is written, once: a turn or record already on disk is written again as it is, so a secret learned later
//! never changes the prefix the provider has cached. The caller takes the masked turns back, so what it sends next is
//! what the file holds, byte for byte.
//!
//! Limits: conversations unused for `ai_conversation_days` go, and the oldest go while all of them hold more than
//! `ai_conversation_mib`, never one in use; both when a file is written and when the server starts. One conversation
//! at 4 MiB is at its limit and compacts at its next question. A pane that closes takes its file with it. With AI
//! features off nothing here reads or writes the folder.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use serde_json::Value;

use super::super::Engine;

/// The format this build writes and reads; a file with a higher one is left alone.
pub(crate) const FORMAT: u64 = 1;
/// One conversation at this size is at its limit: it compacts at its next question.
pub(crate) const ONE_LIMIT: u64 = 4 << 20;
/// The most a conversation file may hold to be read (its last turn may take it past the limit).
const READ_MAX: u64 = 2 * ONE_LIMIT;
const PREFIX: &str = "conversation-";
const SUFFIX: &str = ".json";
const TEMP: &str = ".json.tmp";
/// How much of a file's start names its format and pane (the store writes them first).
const HEAD: usize = 256;

pub(crate) const NEWER_FORMAT: &str = "This pane's saved AI conversation was written by a newer Boltty and is left as \
     it is. A new conversation starts here.";
pub(crate) const UNREADABLE: &str =
    "This pane's saved AI conversation could not be read. A new conversation starts here.";

/// The fields of a turn's content items that are text, and so masked: everything else (ids, types, roles, names) is
/// written as it is.
const TURN_TEXT: [&str; 3] = ["text", "input", "content"];
/// The text fields of a compaction record besides its `transcript` and the proposed command in `last_proposed`.
const RECORD_TEXT: [&str; 2] = ["summary", "cwd"];

/// One saved conversation, `conversation-<id>.json`. The levels, window, turns, compaction records and cache counters
/// are the conversation's own JSON (`ai_context`); the store only masks their text.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Saved {
    /// Random, 32 lowercase hex digits ([`new_id`]).
    pub id: String,
    /// The pane's restore id; the store sets it on every write.
    pub pane: String,
    /// Unix milliseconds; `updated` is set on every write.
    pub created: i64,
    pub updated: i64,
    /// The full model name, `[auth]/provider/model`.
    pub route: String,
    pub levels: Value,
    pub window: Value,
    /// The turns as the conversation sends them: `{"id", "role", "content": [...]}`.
    pub turns: Vec<Value>,
    pub compactions: Vec<Value>,
    pub cache: Value,
}

/// The file as written: the format first, then the pane, so both can be read from a file cut short.
#[derive(Serialize)]
struct OnDisk<'a> {
    format: u64,
    id: &'a str,
    pane: &'a str,
    created: i64,
    updated: i64,
    route: &'a str,
    levels: &'a Value,
    window: &'a Value,
    turns: &'a [Value],
    compactions: &'a [Value],
    cache: &'a Value,
}

/// What [`load`] found for a pane.
#[derive(Debug)]
pub(crate) enum Loaded {
    /// The pane's conversation, as it was last written.
    Saved(Box<Saved>),
    /// Nothing is saved for the pane (or AI features are off).
    Nothing,
    /// The pane's file has a higher format or could not be read: the notice was given, the file stays, and the pane
    /// starts a new conversation.
    Refused,
}

/// A conversation written or read in this server's run.
struct Live {
    id: String,
    /// The hashes of the turns and records as they are on disk: these are never masked again.
    written: HashSet<u64>,
    size: u64,
}

/// How a file found at start stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Good,
    Newer,
    Unreadable,
}

/// A conversation file found at start, by its pane.
struct Found {
    id: String,
    modified: SystemTime,
    kind: Kind,
}

struct Store {
    days: u32,
    mib: u32,
    /// The start's pass (old temporary files, the index, the limits) has run.
    swept: bool,
    /// The files found at start that no pane has taken yet, by pane.
    index: BTreeMap<String, Vec<Found>>,
    /// The conversations of this run, by pane.
    live: BTreeMap<String, Live>,
}

static STORE: Mutex<Store> =
    Mutex::new(Store { days: 30, mib: 64, swept: false, index: BTreeMap::new(), live: BTreeMap::new() });

/// Whether the planted fault `name` is set for this server.
fn fault(name: &str) -> bool {
    crate::faults::planted(name)
}

/// `$XDG_STATE_HOME/boltty/ai`, else `~/.local/state/boltty/ai`: main's conversations, and the parent of every other
/// instance's folder.
fn top_folder() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
            Some(PathBuf::from(home).join(".local/state"))
        })?;
    Some(base.join("boltty").join("ai"))
}

/// The folder this server's conversations are kept in: [`top_folder`] for `main`, its subfolder `NAME` for instance
/// NAME, so one instance's size limit never evicts another's conversations. The planted fault `ai-folder-shared`
/// keeps every instance's in the top folder.
fn folder() -> Option<PathBuf> {
    let top = top_folder()?;
    if crate::instance::is_main() || fault("ai-folder-shared") {
        return Some(top);
    }
    Some(top.join(crate::instance::name()))
}

/// The folder, created with its parents, private (0700) even when it existed before. Neither it nor the top folder
/// above an instance's is followed when it is a link: the folder is refused.
fn ensure_folder() -> Result<PathBuf, String> {
    let top = top_folder().ok_or("no state folder")?;
    let folder = folder().ok_or("no state folder")?;
    let parent = top.parent().ok_or("no state folder")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mode = if fault("ai-store-world-readable") { 0o755 } else { 0o700 };
    let mut made = vec![top.clone()];
    if folder != top {
        made.push(folder.clone());
    }
    for path in made {
        crate::platform::create_private_directory(&path).map_err(|e| e.to_string())?;
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())?;
    }
    Ok(folder)
}

fn file(folder: &Path, id: &str) -> PathBuf {
    folder.join(format!("{PREFIX}{id}{SUFFIX}"))
}

/// A new conversation id: 16 random bytes as 32 lowercase hex digits.
pub(crate) fn new_id() -> String {
    let mut bytes = [0u8; 16];
    let read = fs::File::open("/dev/urandom").and_then(|mut random| random.read_exact(&mut bytes));
    if read.is_err() {
        // The clock and the process id, only when the system gives no random bytes.
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        bytes = (nanos ^ (u128::from(std::process::id()) << 96)).to_le_bytes();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Whether `id` is one this store or the restore made: 32 lowercase hex digits.
pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// FNV-1a over a value's JSON bytes.
fn hash(value: &Value) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in serde_json::to_vec(value).unwrap_or_default() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Masks every text of a turn's content in place: the strings named in [`TURN_TEXT`], wherever they are.
fn mask_turn(turn: &mut Value, mask: &dyn Fn(&str) -> Result<String, String>) -> Result<(), String> {
    match turn {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                match value {
                    Value::String(text) if TURN_TEXT.contains(&key.as_str()) => *text = mask(text)?,
                    Value::Array(_) | Value::Object(_) => mask_turn(value, mask)?,
                    _ => {}
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                mask_turn(item, mask)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Masks a compaction record's texts in place: its summary, folder, last proposed command (`last_proposed.command`) and
/// every turn of its transcript.
fn mask_record(record: &mut Value, mask: &dyn Fn(&str) -> Result<String, String>) -> Result<(), String> {
    let Value::Object(map) = record else { return Ok(()) };
    for key in RECORD_TEXT {
        if let Some(Value::String(text)) = map.get_mut(key) {
            *text = mask(text)?;
        }
    }
    let proposed = map.get_mut("last_proposed").and_then(|proposed| proposed.get_mut("command"));
    if let Some(Value::String(command)) = proposed {
        *command = mask(command)?;
    }
    if let Some(transcript) = map.get_mut("transcript") {
        mask_turn(transcript, mask)?;
    }
    Ok(())
}

/// Writes `bytes` as conversation `id`'s file: the temporary file first, synced, renamed over the file, the folder
/// synced. The planted `ai-store-in-place` writes the file itself, so a crash halfway leaves it cut.
fn write_whole(folder: &Path, id: &str, bytes: &[u8]) -> Result<(), String> {
    let path = file(folder, id);
    let mode = if fault("ai-store-world-readable") { 0o644 } else { 0o600 };
    if fault("ai-store-in-place") {
        let _ = fs::remove_file(&path);
        let mut out = crate::platform::create_private_file(&path).map_err(|e| e.to_string())?;
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())?;
        return out.write_all(bytes).and_then(|()| out.sync_all()).map_err(|e| e.to_string());
    }
    let temp = folder.join(format!("{PREFIX}{id}{TEMP}"));
    // A temporary file left by a crash is not this write's: it goes first.
    let _ = fs::remove_file(&temp);
    let result = (|| {
        let mut out = crate::platform::create_private_file(&temp).map_err(|e| e.to_string())?;
        if mode != 0o600 {
            fs::set_permissions(&temp, fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())?;
        }
        out.write_all(bytes).map_err(|e| e.to_string())?;
        out.sync_all().map_err(|e| e.to_string())?;
        // A gate watches the temporary file's mode while it exists (BOLTTY_GATE_AI_STORE_PAUSE_MS).
        if let Some(pause) = gate_pause() {
            std::thread::sleep(pause);
        }
        fs::rename(&temp, &path).map_err(|e| e.to_string())?;
        fs::File::open(folder).and_then(|dir| dir.sync_all()).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// How long a write holds its temporary file before the rename, for the gates only (the `control-faults` build).
fn gate_pause() -> Option<Duration> {
    if !cfg!(feature = "control-faults") {
        return None;
    }
    let ms: u64 = std::env::var("BOLTTY_GATE_AI_STORE_PAUSE_MS").ok()?.parse().ok()?;
    Some(Duration::from_millis(ms.min(10_000)))
}

/// The format and pane a file's start names, as the store writes it: `{"format":N,"id":"...","pane":"...",`.
fn head_of(bytes: &[u8]) -> Option<(u64, String)> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(HEAD)]).into_owned();
    let rest = head.strip_prefix("{\"format\":")?;
    let end = rest.find(|c: char| !c.is_ascii_digit())?;
    let format = rest[..end].parse().ok()?;
    let pane_at = rest.find("\"pane\":\"")? + "\"pane\":\"".len();
    let pane = &rest[pane_at..];
    let pane = &pane[..pane.find('"')?];
    valid_id(pane).then(|| (format, pane.to_owned()))
}

/// Reads a conversation file of at most [`READ_MAX`] bytes.
fn read_file(path: &Path) -> Option<Vec<u8>> {
    let mut opened = crate::platform::read_private_file(path).ok()?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut opened).take(READ_MAX + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= READ_MAX).then_some(bytes)
}

/// A file's conversation, when it is whole and of this format.
fn parse(bytes: &[u8]) -> Option<Saved> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    // The planted `ai-store-format-ignored` reads a higher format as if it were this one.
    let format = value["format"].as_u64()?;
    if format != FORMAT && !(format > FORMAT && fault("ai-store-format-ignored")) {
        return None;
    }
    let text = |key: &str| value[key].as_str().map(str::to_owned);
    let array = |key: &str| value[key].as_array().cloned();
    let saved = Saved {
        id: text("id").filter(|id| valid_id(id))?,
        pane: text("pane").filter(|pane| valid_id(pane))?,
        created: value["created"].as_i64()?,
        updated: value["updated"].as_i64()?,
        route: text("route")?,
        levels: value["levels"].clone(),
        window: value["window"].clone(),
        turns: array("turns")?,
        compactions: array("compactions")?,
        cache: value["cache"].clone(),
    };
    Some(saved)
}

/// The conversation files in the folder, with their ids, sizes and when each was last written.
fn files(folder: &Path) -> Vec<(String, u64, SystemTime)> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            let id = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?.to_owned();
            let meta = entry.metadata().ok().filter(fs::Metadata::is_file)?;
            Some((id, meta.len(), meta.modified().unwrap_or(UNIX_EPOCH)))
        })
        .filter(|(id, ..)| valid_id(id))
        .collect()
}

impl Store {
    /// Once, before the folder is first used with AI features on: old temporary files go, the files are indexed by
    /// pane, and the limits are applied.
    fn sweep(&mut self) -> Result<PathBuf, String> {
        let folder = ensure_folder()?;
        if self.swept {
            return Ok(folder);
        }
        self.swept = true;
        if !fault("ai-store-tmp-kept")
            && let Ok(entries) = fs::read_dir(&folder)
        {
            for entry in entries.flatten() {
                if entry.file_name().to_str().is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(TEMP)) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        for (id, _, modified) in files(&folder) {
            let path = file(&folder, &id);
            let Some(bytes) = read_file(&path) else { continue };
            let Some((format, pane)) = head_of(&bytes) else { continue };
            let kind = if format > FORMAT && !fault("ai-store-format-ignored") {
                Kind::Newer
            } else if parse(&bytes).is_some() {
                Kind::Good
            } else {
                Kind::Unreadable
            };
            self.index.entry(pane).or_default().push(Found { id, modified, kind });
        }
        self.enforce(&folder);
        Ok(folder)
    }

    /// The age limit, then the total limit, oldest first; never a conversation in use: one written or read in this
    /// run, or one of a pane open now that has not read it yet (a restored pane, right after the server starts).
    fn enforce(&mut self, folder: &Path) {
        let open = super::super::restore_support::bound_restore_ids();
        let in_use: HashSet<&str> = self
            .live
            .values()
            .map(|live| live.id.as_str())
            .chain(
                self.index
                    .iter()
                    .filter(|(pane, _)| open.contains(*pane))
                    .flat_map(|(_, found)| found.iter().map(|found| found.id.as_str())),
            )
            .collect();
        let mut all = files(folder);
        let oldest = SystemTime::now().checked_sub(Duration::from_secs(u64::from(self.days) * 86_400));
        let mut gone = Vec::new();
        all.retain(|(id, _, modified)| {
            let old = oldest.is_some_and(|oldest| *modified < oldest) && !in_use.contains(id.as_str());
            if old {
                gone.push(id.clone());
            }
            !old
        });
        all.sort_by_key(|(_, _, modified)| *modified);
        if fault("ai-store-newest-first") {
            all.reverse();
        }
        let most = u64::from(self.mib) << 20;
        let mut total: u64 = all.iter().map(|(_, size, _)| size).sum();
        for (id, size, _) in &all {
            if total <= most {
                break;
            }
            if !in_use.contains(id.as_str()) {
                gone.push(id.clone());
                total -= size;
            }
        }
        for id in gone {
            let _ = fs::remove_file(file(folder, &id));
            for found in self.index.values_mut() {
                found.retain(|found| found.id != id);
            }
        }
        self.index.retain(|_, found| !found.is_empty());
    }
}

/// Whether the store may touch the folder: AI features are on (the planted `ai-store-when-off` ignores the switch).
fn enabled(engine: &Engine) -> bool {
    !engine.post_ai() || fault("ai-store-when-off")
}

/// Takes the limits from the server's config: days unused (1 to 365) and MiB in all (8 to 1024).
pub(crate) fn configure(days: u32, mib: u32) {
    let mut store = STORE.lock().unwrap();
    store.days = days.clamp(1, 365);
    store.mib = mib.clamp(8, 1024);
}

/// The server started: with AI features on, old temporary files go and the limits apply now.
pub(crate) fn at_start(engine: &Engine) {
    if enabled(engine) {
        let _ = STORE.lock().unwrap().sweep();
    }
}

/// Pane `tab_id`'s saved conversation, read once when the pane's conversation is first needed. A file with a higher
/// format, or one that cannot be read, is left where it is: its notice is given once and the pane starts anew.
pub(crate) fn load(engine: &Engine, tab_id: &str) -> Loaded {
    if !enabled(engine) || fault("ai-store-not-loaded") {
        return Loaded::Nothing;
    }
    let Some(pane) = engine.pane_restore_id(tab_id) else { return Loaded::Nothing };
    let mut store = STORE.lock().unwrap();
    let Ok(folder) = store.sweep() else { return Loaded::Nothing };
    let Some(mut found) = store.index.remove(&pane) else { return Loaded::Nothing };
    // The newest file of the pane decides: a newer conversation written after a refused one wins.
    found.sort_by_key(|found| found.modified);
    let Some(newest) = found.pop() else { return Loaded::Nothing };
    let path = file(&folder, &newest.id);
    let saved = match newest.kind {
        Kind::Good => read_file(&path).and_then(|bytes| parse(&bytes).map(|saved| (saved, bytes.len() as u64))),
        _ => None,
    };
    match saved {
        Some((saved, size)) if saved.pane == pane => {
            let written = saved.turns.iter().chain(&saved.compactions).map(hash).collect();
            store.live.insert(pane, Live { id: saved.id.clone(), written, size });
            Loaded::Saved(Box::new(saved))
        }
        _ => {
            drop(store);
            if !(newest.kind == Kind::Unreadable && fault("ai-store-cut-silent")) {
                engine.notice(if newest.kind == Kind::Newer { NEWER_FORMAT } else { UNREADABLE });
            }
            Loaded::Refused
        }
    }
}

/// Writes pane `tab_id`'s conversation, after every finished turn and every compaction. Every turn and record not
/// written before is masked in place first, so the caller holds what the file holds. Nothing is written with AI
/// features off, and nothing unmasked: a masking failure writes nothing.
pub(crate) fn save(engine: &Engine, tab_id: &str, saved: &mut Saved) -> Result<(), String> {
    if !enabled(engine) {
        return Ok(());
    }
    let pane = engine.pane_restore_id(tab_id).ok_or("the pane is gone")?;
    let mut store = STORE.lock().unwrap();
    let folder = store.sweep()?;
    if !valid_id(&saved.id) {
        saved.id = new_id();
    }
    saved.pane = pane.clone();
    let now = now_ms();
    if saved.created == 0 {
        saved.created = now;
    }
    saved.updated = now;
    let mut written = match store.live.get(&pane) {
        Some(live) if live.id == saved.id => live.written.clone(),
        _ => HashSet::new(),
    };
    let unmasked = fault("ai-store-unmasked");
    let mask = |text: &str| engine.0.1.policy.text(text, true).map_err(|e| e.message);
    let remask = fault("ai-store-remasked");
    for turn in &mut saved.turns {
        if !unmasked && (remask || !written.contains(&hash(turn))) {
            mask_turn(turn, &mask)?;
        }
    }
    for record in &mut saved.compactions {
        if !unmasked && (remask || !written.contains(&hash(record))) {
            mask_record(record, &mask)?;
        }
    }
    let disk = OnDisk {
        format: FORMAT,
        id: &saved.id,
        pane: &saved.pane,
        created: saved.created,
        updated: saved.updated,
        route: &saved.route,
        levels: &saved.levels,
        window: &saved.window,
        turns: &saved.turns,
        compactions: &saved.compactions,
        cache: &saved.cache,
    };
    let bytes = serde_json::to_vec(&disk).map_err(|e| e.to_string())?;
    write_whole(&folder, &saved.id, &bytes)?;
    written.clear();
    written.extend(saved.turns.iter().chain(&saved.compactions).map(hash));
    store.live.insert(pane, Live { id: saved.id.clone(), written, size: bytes.len() as u64 });
    store.enforce(&folder);
    Ok(())
}

/// Whether pane `tab_id`'s conversation has reached 4 MiB on disk: it compacts at its next question.
pub(crate) fn at_limit(engine: &Engine, tab_id: &str) -> bool {
    let Some(pane) = engine.pane_restore_id(tab_id) else { return false };
    STORE.lock().unwrap().live.get(&pane).is_some_and(|live| live.size >= ONE_LIMIT)
}

/// The pane with restore id `pane` was closed: its conversation cannot come back, so its file goes (the planted
/// `ai-store-kept-on-close` keeps it). A pane closed with AI features off leaves the folder alone.
pub(crate) fn closed(engine: &Engine, pane: &str) {
    let mut store = STORE.lock().unwrap();
    let live = store.live.remove(pane);
    let found = store.index.remove(pane);
    if !enabled(engine) || fault("ai-store-kept-on-close") {
        return;
    }
    let Some(folder) = folder() else { return };
    let ids = live.map(|live| live.id).into_iter().chain(found.into_iter().flatten().map(|found| found.id));
    for id in ids.collect::<BTreeSet<_>>() {
        let _ = fs::remove_file(file(&folder, &id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_files_start_names_its_format_and_pane_even_when_cut() {
        let pane = "0123456789abcdef0123456789abcdef";
        let whole = format!("{{\"format\":1,\"id\":\"{pane}\",\"pane\":\"{pane}\",\"created\":1,\"updated\":2}}");
        assert_eq!(head_of(whole.as_bytes()), Some((1, pane.to_owned())));
        assert_eq!(head_of(&whole.as_bytes()[..95]), Some((1, pane.to_owned())));
        assert_eq!(head_of(b"{\"format\":2,\"id\":\"x\",\"pane\":\"nothex\""), None);
        assert!(parse(&whole.as_bytes()[..95]).is_none());
    }

    #[test]
    fn only_texts_are_masked_never_ids_or_roles() {
        let mask = |text: &str| Ok(format!("<{text}>"));
        let mut turn = json!({"id": "t1", "role": "assistant", "content": [
            {"type": "text", "text": "hi"},
            {"type": "tool_use", "id": "toolu_1", "name": "read_screen", "input": "{}"},
            {"type": "tool_result", "tool_use_id": "toolu_1", "content": "out", "is_error": false}]});
        mask_turn(&mut turn, &mask).unwrap();
        assert_eq!(turn, json!({"id": "t1", "role": "assistant", "content": [
            {"type": "text", "text": "<hi>"},
            {"type": "tool_use", "id": "toolu_1", "name": "read_screen", "input": "<{}>"},
            {"type": "tool_result", "tool_use_id": "toolu_1", "content": "<out>", "is_error": false}]}));
        let mut record = json!({"format": 1, "id": "c1", "summary": "s", "cwd": "/w",
            "last_proposed": {"command": "ls", "run": "yes"},
            "default_hash": "ab", "kept": ["t1"], "transcript": [{"id": "t0", "role": "user",
            "content": [{"type": "text", "text": "q"}]}]});
        mask_record(&mut record, &mask).unwrap();
        assert_eq!(record["summary"], "<s>");
        assert_eq!(record["cwd"], "</w>");
        assert_eq!(record["last_proposed"], json!({"command": "<ls>", "run": "yes"}));
        assert_eq!(record["transcript"][0]["content"][0]["text"], "<q>");
        assert_eq!((record["id"].clone(), record["default_hash"].clone()), (json!("c1"), json!("ab")));
    }

    #[test]
    fn ids_are_32_hex_digits() {
        let id = new_id();
        assert!(valid_id(&id), "{id}");
        assert_ne!(id, new_id());
        assert!(!valid_id("../../etc/passwd0000000000000000"));
    }
}
