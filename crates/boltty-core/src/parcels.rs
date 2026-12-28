//! Parcels: text one window hands another through this server's memory (the open files and unsent input that go along
//! when a project moves to another window).
//!
//! A parcel holds unsaved text, so it stays in this process: it is written to no file, log, event or snapshot, it is
//! not part of the state an update hands over, and only an owner connection outside a pane reads it. It is put together
//! in pieces, since a request line holds at most 1 MiB, read in pieces, and let go as soon as the receiver says it has
//! it, or a minute after it was last touched.
//!
//! Parcels have a lock of their own, so copying megabytes never holds up the engine's state. Where both are needed the
//! state's lock is taken first.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{CoreError, Engine, error, invalid, number, string, window_groups::random_token};
use crate::faults;

/// The most bytes of text one `parcel_put` adds and one `parcel_get` gives.
pub const PARCEL_PIECE: usize = 512 * 1024;
/// The most bytes of text in one parcel.
pub const PARCEL_MOST: usize = 64 * 1024 * 1024;
/// The most bytes a piece takes with its JSON escapes, so that its line stays under the 1 MiB a line may have.
const PIECE_ESCAPED: usize = 1024 * 1024 - 4096;
/// The most parcels with text at once.
const PARCELS: usize = 8;
/// The most parcels whose end is remembered.
const TAKEN: usize = 256;

/// How many bytes of `text` go in its next piece: at most [`PARCEL_PIECE`], cut at a character, and few enough that the
/// piece written as a JSON string keeps its request or answer under 1 MiB. Zero only for an empty text.
pub fn parcel_piece(text: &str) -> usize {
    let mut escaped = 0;
    for (at, c) in text.char_indices() {
        escaped += match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            '\0'..='\u{1f}' => 6,
            _ => c.len_utf8(),
        };
        if at + c.len_utf8() > PARCEL_PIECE || escaped > PIECE_ESCAPED {
            return at;
        }
    }
    text.len()
}

/// How long a parcel lasts after it was last touched, and how long one that was received is remembered: 60 s. A gate
/// build takes another length, in ms, from BOLTTY_GATE_PARCEL_MS.
fn life() -> Duration {
    #[cfg(feature = "control-faults")]
    if let Some(ms) = std::env::var("BOLTTY_GATE_PARCEL_MS").ok().and_then(|ms| ms.parse::<u64>().ok()) {
        return Duration::from_millis(ms);
    }
    Duration::from_secs(60)
}

/// One parcel. It has no `Debug`, so its text cannot end up in a message.
struct Parcel {
    /// Its text; None once the receiver has it.
    text: Option<String>,
    /// All of its text is in.
    finished: bool,
    /// The receiver has it.
    taken: bool,
    /// The window it waits for, with its place among all parcels ever bound.
    bound: Option<(String, u64)>,
    /// When it runs out.
    until: Instant,
}

impl Parcel {
    fn state(&self) -> &'static str {
        match self {
            Self { taken: true, .. } => "taken",
            Self { bound: Some(_), .. } => "bound",
            Self { finished: true, .. } => "ready",
            _ => "open",
        }
    }
}

/// The parcels of this server, by their ids.
#[derive(Default)]
pub(super) struct Parcels {
    all: BTreeMap<String, Parcel>,
    /// How many times a parcel was bound to a window.
    bindings: u64,
    /// A thread lets go of parcels as they run out.
    swept: bool,
}

/// The refusal for a parcel that is unknown, ran out or was received.
fn no_parcel() -> CoreError {
    error("not_found", "no such parcel")
}

/// Whether `id` has the form of a parcel's id: 32 lower-case hex digits.
fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A parcel's id from request field `key`, checked for its form.
pub(super) fn parcel_id<'a>(args: &'a Value, key: &str) -> Result<&'a str, CoreError> {
    let id = string(args, key)?;
    if valid_id(id) { Ok(id) } else { Err(invalid(format!("{key} must be a parcel's id: 32 hex digits"))) }
}

impl Parcels {
    /// Forgets the parcels that ran out by `now`. The planted fault `parcel-never-runs-out` keeps them.
    fn sweep(&mut self, now: Instant) {
        if !faults::planted("parcel-never-runs-out") {
            self.all.retain(|_, parcel| parcel.until > now);
        }
    }

    /// Adds `data` to parcel `id`, or starts one named `new`. Gives the parcel's id. The planted fault `parcel-
    /// no-limit`
    /// takes any number of parcels of any size.
    fn put(
        &mut self,
        id: Option<&str>,
        new: String,
        data: &str,
        last: bool,
        now: Instant,
    ) -> Result<String, CoreError> {
        self.sweep(now);
        let limited = !faults::planted("parcel-no-limit");
        let id = match id {
            Some(id) => id.to_owned(),
            None => {
                if limited && self.all.values().filter(|parcel| !parcel.taken).count() >= PARCELS {
                    return Err(error("resource_limit", format!("at most {PARCELS} parcels at once")));
                }
                let parcel = Parcel {
                    text: Some(String::new()),
                    finished: false,
                    taken: false,
                    bound: None,
                    until: now + life(),
                };
                self.all.insert(new.clone(), parcel);
                new
            }
        };
        let parcel = self.all.get_mut(&id).ok_or_else(no_parcel)?;
        let Some(text) = parcel.text.as_mut().filter(|_| !parcel.finished) else {
            return Err(invalid("the parcel is finished and takes no more"));
        };
        if limited && text.len() + data.len() > PARCEL_MOST {
            self.all.remove(&id);
            return Err(error("resource_limit", format!("a parcel holds at most {} MiB", PARCEL_MOST / 1024 / 1024)));
        }
        text.push_str(data);
        parcel.finished = last;
        parcel.until = now + life();
        Ok(id)
    }

    /// The parcel bound to `window` that has waited longest. The planted fault `parcel-newest-first` gives the
    /// one bound
    /// last.
    fn bound_to(&self, window: &str) -> Option<String> {
        let waiting = self.all.iter().filter(|(_, parcel)| parcel.text.is_some()).filter_map(|(id, parcel)| {
            parcel.bound.as_ref().filter(|(to, _)| to == window).map(|(_, turn)| (turn, id))
        });
        let given = if faults::planted("parcel-newest-first") { waiting.max() } else { waiting.min() };
        given.map(|(_, id)| id.clone())
    }

    /// The text of parcel `id` from byte `at`, as much as [`parcel_piece`] says, and where the next piece begins. The
    /// planted fault `parcel-cut-loses` goes on behind a character of several bytes that the cut fell before.
    fn get(&mut self, id: &str, at: usize, now: Instant) -> Result<(String, Option<usize>), CoreError> {
        let parcel = self.all.get_mut(id).ok_or_else(no_parcel)?;
        let text = parcel.text.as_ref().ok_or_else(no_parcel)?;
        if !parcel.finished {
            return Err(invalid("the parcel is not finished"));
        }
        let rest = text.get(at..).ok_or_else(|| invalid("at must be the beginning of a character of the parcel"))?;
        let piece = &rest[..parcel_piece(rest)];
        parcel.until = now + life();
        let lost = match rest[piece.len()..].chars().next() {
            Some(cut) if cut.len_utf8() > 1 && faults::planted("parcel-cut-loses") => cut.len_utf8(),
            _ => 0,
        };
        let next = (piece.len() < rest.len()).then_some(at + piece.len() + lost);
        Ok((piece.to_owned(), next))
    }

    /// The receiver has parcel `id`: its text goes, its end is remembered. The planted fault `parcel-kept` keeps the
    /// text.
    fn done(&mut self, id: &str, now: Instant) -> Result<(), CoreError> {
        let parcel = self.all.get_mut(id).ok_or_else(no_parcel)?;
        if parcel.taken {
            return Ok(());
        }
        parcel.taken = true;
        parcel.until = now + life();
        if !faults::planted("parcel-kept") {
            parcel.text = None;
        }
        while self.all.values().filter(|parcel| parcel.taken).count() > TAKEN {
            let oldest =
                self.all.iter().filter(|(_, p)| p.taken).min_by_key(|(_, p)| p.until).map(|(id, _)| id.clone());
            let Some(oldest) = oldest else { break };
            self.all.remove(&oldest);
        }
        Ok(())
    }

    /// Checks that parcel `id` can be handed on: known, finished and not received yet.
    pub(super) fn check(&mut self, id: &str, now: Instant) -> Result<(), CoreError> {
        self.sweep(now);
        match self.all.get(id) {
            Some(parcel) if parcel.taken => Err(no_parcel()),
            Some(parcel) if !parcel.finished => Err(invalid("the parcel is not finished")),
            Some(_) => Ok(()),
            None => Err(no_parcel()),
        }
    }

    /// Parcel `id` waits for `window` from now on.
    pub(super) fn bind(&mut self, id: &str, window: &str, now: Instant) {
        if let Some(parcel) = self.all.get_mut(id) {
            self.bindings += 1;
            parcel.bound = Some((window.to_owned(), self.bindings));
            parcel.until = now + life();
        }
    }
}

/// Lets go of parcels as they run out, also when no request comes. The thread ends with the last parcel, and with the
/// engine.
fn keep_swept(parcels: &Arc<Mutex<Parcels>>) {
    let mut held = parcels.lock().unwrap();
    if held.swept || held.all.is_empty() {
        return;
    }
    let weak: Weak<Mutex<Parcels>> = Arc::downgrade(parcels);
    let sweeping = std::thread::Builder::new().name("parcels".into()).spawn(move || {
        while let Some(parcels) = weak.upgrade() {
            let mut held = parcels.lock().unwrap();
            let now = Instant::now();
            held.sweep(now);
            let Some(next) = held.all.values().map(|parcel| parcel.until).min() else {
                held.swept = false;
                return;
            };
            drop(held);
            drop(parcels);
            std::thread::sleep(
                next.saturating_duration_since(now).clamp(Duration::from_millis(10), Duration::from_secs(1)),
            );
        }
    });
    // Without the thread a parcel that ran out goes at the next request about parcels.
    held.swept = sweeping.is_ok();
}

impl Engine {
    /// The parcels, for a request that does not need the state's lock while it copies text.
    fn parcels(&self) -> Arc<Mutex<Parcels>> {
        self.0.0.lock().unwrap().windows.parcels.clone()
    }

    /// `parcel_put`: starts a parcel, or adds to one that is not finished.
    pub(super) fn parcel_put(&self, args: &Value) -> Result<Value, CoreError> {
        let id = args.get("parcel").is_some().then(|| parcel_id(args, "parcel")).transpose()?;
        let data = string(args, "data")?;
        if data.len() > PARCEL_PIECE && !faults::planted("parcel-no-limit") {
            return Err(invalid(format!("data is at most {} KiB", PARCEL_PIECE / 1024)));
        }
        let last = args.get("last").and_then(Value::as_bool).ok_or_else(|| invalid("last must be boolean"))?;
        faults::parcel_in_log(data);
        let new = random_token()?;
        let parcels = self.parcels();
        let id = parcels.lock().unwrap().put(id, new, data, last, Instant::now())?;
        keep_swept(&parcels);
        Ok(json!({"id": id}))
    }

    /// `parcel_get`: a piece of the parcel named by a drag token (which stays unspent), by the window it waits
    /// for, or by
    /// its id.
    pub(super) fn parcel_get(&self, args: &Value) -> Result<Value, CoreError> {
        let at = usize::try_from(number(args, "at", 0, PARCEL_MOST as u64)?).unwrap_or(usize::MAX);
        let given = |key: &str| args.get(key).is_some();
        let now = Instant::now();
        let (parcels, id) = match (given("token"), given("window"), given("parcel")) {
            (true, false, false) => {
                let token = string(args, "token")?;
                let s = self.0.0.lock().unwrap();
                (s.windows.parcels.clone(), Some(s.windows.token_parcel(token, now).ok_or_else(no_parcel)?))
            }
            (false, true, false) => {
                string(args, "window")?;
                (self.parcels(), None)
            }
            (false, false, true) => (self.parcels(), Some(parcel_id(args, "parcel")?.to_owned())),
            _ => return Err(invalid("parcel_get takes one of token, window and parcel")),
        };
        let mut held = parcels.lock().unwrap();
        held.sweep(now);
        let id = match id {
            Some(id) => id,
            None => held.bound_to(string(args, "window")?).ok_or_else(no_parcel)?,
        };
        let (data, next) = held.get(&id, at, now)?;
        Ok(json!({"data": data, "next": next, "id": id}))
    }

    /// `parcel_state`: how far a parcel is, "gone" for one that is unknown or ran out.
    pub(super) fn parcel_state(&self, args: &Value) -> Result<Value, CoreError> {
        let id = parcel_id(args, "parcel")?;
        let parcels = self.parcels();
        let mut held = parcels.lock().unwrap();
        held.sweep(Instant::now());
        Ok(json!({"state": held.all.get(id).map_or("gone", Parcel::state)}))
    }

    /// `parcel_done`: the receiver has the parcel, or its sender takes it back; its text is let go.
    pub(super) fn parcel_done(&self, args: &Value) -> Result<Value, CoreError> {
        let id = parcel_id(args, "parcel")?;
        let parcels = self.parcels();
        let mut held = parcels.lock().unwrap();
        let now = Instant::now();
        held.sweep(now);
        held.done(id, now)?;
        Ok(json!({"state": "taken"}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: usize) -> String {
        format!("{n:032x}")
    }

    fn code<T>(result: Result<T, CoreError>) -> String {
        result.err().map(|e| e.code).unwrap_or_default()
    }

    #[test]
    fn a_piece_fits_its_line_and_ends_at_a_character() {
        assert_eq!(parcel_piece(""), 0);
        assert_eq!(parcel_piece("abc"), 3);
        // Plain text: 512 KiB. Three-byte characters: 174,762 of them, 524,286 bytes.
        assert_eq!(parcel_piece(&"a".repeat(PARCEL_PIECE + 1)), 524_288);
        assert_eq!(parcel_piece(&"\u{20ac}".repeat(200_000)), 524_286);
        // A control character takes six bytes in JSON: 1,044,480 / 6 = 174,080 of them.
        let controls = "\u{1}".repeat(PARCEL_PIECE);
        assert_eq!(parcel_piece(&controls), 174_080);
        assert_eq!(serde_json::to_string(&controls[..174_080]).unwrap().len(), 1_044_482);
        // Quotes take two: 522,240 of them.
        assert_eq!(parcel_piece(&"\"".repeat(PARCEL_PIECE)), 522_240);
    }

    #[test]
    fn a_parcel_goes_from_open_to_taken_and_lets_go_of_its_text() {
        let now = Instant::now();
        let mut parcels = Parcels::default();
        let state = |parcels: &Parcels| parcels.all.get(&id(1)).map_or("gone", Parcel::state);
        assert_eq!(parcels.put(None, id(1), "one ", false, now).unwrap(), id(1));
        assert_eq!(state(&parcels), "open");
        assert_eq!(code(parcels.get(&id(1), 0, now)), "invalid_request");
        assert_eq!(code(parcels.check(&id(1), now)), "invalid_request");
        assert_eq!(parcels.put(Some(&id(1)), id(2), "tw\u{f6}", true, now).unwrap(), id(1));
        assert_eq!(state(&parcels), "ready");
        assert_eq!(code(parcels.put(Some(&id(1)), id(2), "more", true, now)), "invalid_request");
        assert_eq!(parcels.get(&id(1), 4, now).unwrap(), ("tw\u{f6}".to_owned(), None));
        assert_eq!(parcels.get(&id(1), 8, now).unwrap(), (String::new(), None));
        // Byte 7 is inside the last character, byte 9 past the end.
        assert_eq!(code(parcels.get(&id(1), 7, now)), "invalid_request");
        assert_eq!(code(parcels.get(&id(1), 9, now)), "invalid_request");
        parcels.bind(&id(1), "w2", now);
        assert_eq!(state(&parcels), "bound");
        assert_eq!(parcels.bound_to("w2"), Some(id(1)));
        assert_eq!(parcels.bound_to("w1"), None);
        parcels.done(&id(1), now).unwrap();
        assert_eq!(state(&parcels), "taken");
        assert!(parcels.all[&id(1)].text.is_none());
        assert_eq!(code(parcels.get(&id(1), 0, now)), "not_found");
        assert_eq!(code(parcels.check(&id(1), now)), "not_found");
        assert_eq!(parcels.bound_to("w2"), None);
        assert_eq!(code(parcels.done(&id(3), now)), "not_found");
    }

    #[test]
    fn a_window_gets_the_parcel_that_has_waited_longest() {
        let now = Instant::now();
        let mut parcels = Parcels::default();
        for n in 1..=3 {
            parcels.put(None, id(n), "x", true, now).unwrap();
        }
        parcels.bind(&id(3), "w1", now);
        parcels.bind(&id(1), "w1", now);
        parcels.bind(&id(2), "w2", now);
        assert_eq!(parcels.bound_to("w1"), Some(id(3)));
        parcels.done(&id(3), now).unwrap();
        assert_eq!(parcels.bound_to("w1"), Some(id(1)));
    }

    #[test]
    fn a_parcel_runs_out_60_s_after_it_was_last_touched() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let mut parcels = Parcels::default();
        parcels.put(None, id(1), "x", true, start).unwrap();
        parcels.sweep(after(59));
        parcels.get(&id(1), 0, after(59)).unwrap();
        parcels.sweep(after(118));
        parcels.bind(&id(1), "w1", after(118));
        parcels.sweep(after(177));
        assert!(parcels.all.contains_key(&id(1)));
        // Its end is remembered as long, and asking again does not make that longer.
        parcels.done(&id(1), after(177)).unwrap();
        parcels.done(&id(1), after(200)).unwrap();
        parcels.sweep(after(236));
        assert!(parcels.all.contains_key(&id(1)));
        parcels.sweep(after(237));
        assert!(parcels.all.is_empty());
    }

    #[test]
    fn parcels_are_limited_in_number_and_size() {
        let now = Instant::now();
        let mut parcels = Parcels::default();
        for n in 1..=8 {
            parcels.put(None, id(n), "", false, now).unwrap();
        }
        assert_eq!(code(parcels.put(None, id(9), "", false, now)), "resource_limit");
        // One that was received makes room.
        parcels.done(&id(8), now).unwrap();
        parcels.put(None, id(9), "", false, now).unwrap();
        // 128 pieces of 512 KiB are 64 MiB; one byte more and the parcel is gone.
        let piece = "a".repeat(PARCEL_PIECE);
        for _ in 0..128 {
            parcels.put(Some(&id(1)), id(10), &piece, false, now).unwrap();
        }
        assert_eq!(code(parcels.put(Some(&id(1)), id(10), "a", true, now)), "resource_limit");
        assert!(!parcels.all.contains_key(&id(1)));
        assert_eq!(code(parcels.put(Some(&id(1)), id(10), "a", true, now)), "not_found");
    }
}
