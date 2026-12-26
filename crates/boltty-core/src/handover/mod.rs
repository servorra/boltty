//! Handing the session server's terminals to a newer build of itself without ending the programs in them.
//!
//! The running server writes its whole state (every pane's two terminals, commands, permissions and the
//! server's counters and rings) into anonymous memory, checks that the installed build can read it back, and then
//! replaces itself with that build in the same process, keeping the PTYs and the listening socket open. The new
//! build reads the state at startup and goes on as if nothing happened: same pid, same children, same socket.
//!
//! The state is one byte string: [`MAGIC`], the format [`VERSION`] as a little-endian u32, then the body. Each
//! type's save code lives next to the type, in a child module (`handover/terminal.rs` under `terminal`,
//! `handover/engine.rs` under `engine`, `handover/kitty.rs` under `kitty`), so it can read private fields. Every
//! struct is taken apart with no `..`: a field added later does not compile until it is saved or its omission is
//! explained where it is dropped.
//!
//! Instants cannot cross processes; they are saved as the time elapsed since them and read back as that long
//! before now.
//!
//! A build reads every format from [`OLDEST`] to [`VERSION`], so a release can take over from the one before it. An
//! update asks the new build first (`--check-state`), and the new build answers with the version it read, never its
//! own: the running server goes on only when that equals the version it wrote, which is what lets a server of an older
//! format hand over to a build that writes a newer one. Every later format step relies on this.

use std::time::{Duration, Instant};

pub use boltty_vt::vte::snapshot::{Reader, Result, Writer, error};

pub mod input_door;
pub mod update;
use serde_json::Value;

/// The first bytes of saved state.
pub const MAGIC: &[u8; 8] = b"BOLTTYHS";
/// The format this build writes and the newest it reads. Raise it whenever the body changes; each release keeps a
/// sample of its own format under `tests/handover/` that the next one must read.
pub const VERSION: u32 = 10;
/// The oldest format this build reads. Version 1 (2.1.0) has no `started_from`; version 2 adds it after the tabs;
/// version 3 drops each terminal's second escape parser (the shell-integration observer watches the grid's parse);
/// version 4 drops each pane's masked mirror terminal (blocks are masked when read); version 5 names the server's
/// instance right after the header; version 6 adds, after the name, the logs' folders and the runner sessions' panes;
/// version 7 adds the window groups after the pane door; version 8 adds the sessions' values after those;
/// version 9 adds the runs of the runner sessions, their queues and their callers' keys at the end;
/// version 10 adds each pane's resume token and reports after its other parts.
pub const OLDEST: u32 = 1;

/// The format this build writes and its hello names: [`VERSION`], or 4 under the planted fault
/// `state-format-not-bumped` (which then writes no instance name either).
pub fn written_version() -> u32 {
    if crate::faults::planted("state-format-not-bumped") { 4 } else { VERSION }
}

/// The version a saved state says it has, after checking the magic. A version this build does not read is an
/// error naming both versions.
pub fn read_header(r: &mut Reader<'_>) -> Result<u32> {
    let magic = [r.u8()?, r.u8()?, r.u8()?, r.u8()?, r.u8()?, r.u8()?, r.u8()?, r.u8()?];
    if &magic != MAGIC {
        return Err(error("not a Boltty server state"));
    }
    let version = r.u32()?;
    if version > VERSION {
        return Err(error(format!("state version {version} is newer than this build reads ({VERSION})")));
    }
    // The planted fault `v1-refused` reads only the newest format.
    let oldest = if crate::faults::planted("v1-refused") { VERSION } else { OLDEST };
    if version < oldest {
        return Err(error(format!("state version {version} is older than this build reads ({oldest})")));
    }
    Ok(version)
}

pub(crate) fn write_header(w: &mut Writer) {
    for byte in MAGIC {
        w.u8(*byte);
    }
    w.u32(written_version());
}

fn save_duration(w: &mut Writer, duration: Duration) {
    w.u64(u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX));
}

#[cfg(test)]
thread_local! {
    /// Tests that compare two saves byte for byte write every instant as "now", since time passes between them.
    pub(crate) static FROZEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// An instant, as the time since it.
pub(crate) fn save_ago(w: &mut Writer, at: Instant) {
    #[cfg(test)]
    if FROZEN.with(std::cell::Cell::get) {
        return save_duration(w, Duration::ZERO);
    }
    save_duration(w, at.elapsed());
}

/// An instant saved with [`save_ago`], as long before now as it was before the save. An instant earlier than this
/// process's clock can show is clamped to the earliest one it can.
pub(crate) fn restore_ago(r: &mut Reader<'_>) -> Result<Instant> {
    let ago = Duration::from_nanos(r.u64()?);
    let now = Instant::now();
    Ok(now.checked_sub(ago).unwrap_or_else(|| earliest(now)))
}

fn earliest(now: Instant) -> Instant {
    // Halve the distance until it fits; Instant has no public minimum.
    let mut back = Duration::from_secs(u64::from(u32::MAX));
    loop {
        if let Some(at) = now.checked_sub(back) {
            return at;
        }
        back /= 2;
    }
}

pub(crate) fn save_ago_opt(w: &mut Writer, at: Option<Instant>) {
    w.option(at, save_ago);
}

pub(crate) fn restore_ago_opt(r: &mut Reader<'_>) -> Result<Option<Instant>> {
    r.option(restore_ago)
}

pub(crate) fn save_string_opt(w: &mut Writer, value: Option<&str>) {
    w.option(value, Writer::str);
}

pub(crate) fn restore_string_opt(r: &mut Reader<'_>) -> Result<Option<String>> {
    r.option(Reader::string)
}

/// A JSON value, as its text.
pub(crate) fn save_json(w: &mut Writer, value: &Value) {
    w.str(&value.to_string());
}

pub(crate) fn restore_json(r: &mut Reader<'_>) -> Result<Value> {
    let text = r.string()?;
    serde_json::from_str(&text).map_err(|_| error("a saved JSON value does not parse"))
}

/// A value with serde support, as its JSON text.
pub(crate) fn save_serde<T: serde::Serialize>(w: &mut Writer, value: &T) {
    w.str(&serde_json::to_string(value).unwrap_or_default());
}

pub(crate) fn restore_serde<T: serde::de::DeserializeOwned>(r: &mut Reader<'_>, what: &str) -> Result<T> {
    let text = r.string()?;
    serde_json::from_str(&text).map_err(|_| error(format!("the saved {what} does not parse")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_names_both_versions() {
        let mut w = Writer::new();
        write_header(&mut w);
        let good = w.into_bytes();
        assert_eq!(read_header(&mut Reader::new(&good)), Ok(VERSION));
        let mut newer = good.clone();
        newer[8..12].copy_from_slice(&999u32.to_le_bytes());
        assert_eq!(
            read_header(&mut Reader::new(&newer)),
            Err(error(format!("state version 999 is newer than this build reads ({VERSION})")))
        );
        assert_eq!(read_header(&mut Reader::new(b"BOLTTYXX\x01\0\0\0")), Err(error("not a Boltty server state")));
        let mut older = good.clone();
        older[8..12].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(
            read_header(&mut Reader::new(&older)),
            Err(error(format!("state version 0 is older than this build reads ({OLDEST})")))
        );
        let mut first = good.clone();
        first[8..12].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(read_header(&mut Reader::new(&first)), Ok(1));
    }

    #[test]
    fn instants_keep_their_age() {
        let then = Instant::now() - Duration::from_secs(5);
        let mut w = Writer::new();
        save_ago(&mut w, then);
        let bytes = w.into_bytes();
        let back = restore_ago(&mut Reader::new(&bytes)).unwrap();
        let age = back.elapsed();
        assert!(age >= Duration::from_secs(5) && age < Duration::from_secs(6), "{age:?}");
    }
}
