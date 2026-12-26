//! What the programs in a pane say about how to start them again: the Program Resume Protocol, OSC 7577, revision 0.6
//! of 2026-12-01 (https://www.superlogical.com/rex/docs/build/program-resume).
//!
//! Every program that starts on a new terminal gets a random token of its own in `OSC7577_TOKEN`. A report is
//! `ESC ] 7577 ; key=value : ... : mac=HEX ST`, its `mac` the SHA-256 of everything before `:mac=`, one `:` and the
//! token, so shown text (a file, another host) cannot make one. A report with a wrong `mac`, or a `time` too far off or
//! older than the last one, is ignored. One that passes both and breaks another rule still says that the program's
//! command changed: it takes that program's record away.
//!
//! Boltty never runs a reported command. The restore (boltty-state's `restore`) compares it with the agent's own
//! command from the settings and takes one argument from it, the conversation's id.

use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use sha2::{Digest, Sha256};

use crate::faults::planted;
use crate::handover::{Reader, Result as StateResult, Writer, error, restore_string_opt, save_string_opt};

/// The variable that holds a terminal's token.
pub const TOKEN_VARIABLE: &str = "OSC7577_TOKEN";
/// What every token begins with: the masker knows it (boltty-mask), so a printed token is masked like other secrets.
const TOKEN_PREFIX: &str = "xosc7577_";
/// How far a report's time may be from the clock, in seconds.
const WINDOW: u64 = 60;
/// The longest report read, and the most arguments; the specification asks for at least 2,048 bytes and 64 arguments.
const MOST_BYTES: usize = 64 << 10;
const MOST_ARGUMENTS: usize = 1024;
/// The most programs of one terminal whose reports are kept.
const MOST_OWNERS: usize = 32;

/// What a program said last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// The command that starts it again, and where: the folder it named, else its own when it reported.
    Command { argv: Vec<String>, cwd: Option<String>, folder: Option<String> },
    /// It has nothing to come back to.
    Clear,
    /// A report that was refused: what it said before no longer holds.
    Refused,
}

/// A program that reported, and its last accepted report's time.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Owner {
    pid: u32,
    start: u64,
    time: u64,
    said: Said,
}

/// A process of the terminal: when it started and its folder.
pub struct Process {
    pub start: u64,
    pub folder: Option<String>,
}

/// One terminal's token and what its programs reported.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reports {
    token: Option<String>,
    /// The one that reported last at the end.
    owners: Vec<Owner>,
}

/// Whether a server of user `uid` takes reports: not root's, whose programs would come back with its rights.
fn accepts_reports(uid: u32) -> bool {
    uid != 0
}

/// 32 random bytes as a token; None when the system gives none, since a guessable token is worse than no reports.
fn new_token() -> Option<String> {
    use std::io::Read;
    let mut bytes = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut random| random.read_exact(&mut bytes)).ok()?;
    if planted("token-shared") {
        bytes = [7; 32];
    }
    Some(format!("{TOKEN_PREFIX}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)))
}

/// The `mac` of `body`, the bytes before `:mac=`.
fn mac(body: &[u8], token: &str) -> String {
    let digest = Sha256::new().chain_update(body).chain_update(b":").chain_update(token).finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A decimal number without a sign or a leading zero.
fn number(text: &str) -> Option<u64> {
    (text.bytes().all(|b| b.is_ascii_digit()) && !text.starts_with('0')).then(|| text.parse().ok()).flatten()
}

/// One base64 element as text: its padding may be left out but not be wrong; no control characters.
fn text(value: &str) -> Option<String> {
    let bytes = if value.contains('=') { STANDARD.decode(value) } else { STANDARD_NO_PAD.decode(value) }.ok()?;
    let text = String::from_utf8(bytes).ok()?;
    (!text.chars().any(char::is_control)).then_some(text)
}

/// What the report's keys say, or None when a rule of the specification refuses it.
fn read(pairs: &[&str]) -> Option<Said> {
    let (mut keys, mut argv, mut cwd, mut clear) = (Vec::new(), None, None, false);
    for pair in pairs {
        let (key, value) = pair.split_once('=')?;
        let good_value = |b: u8| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b);
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase()) || !value.bytes().all(good_value) || keys.contains(&key) {
            return None;
        }
        keys.push(key);
        match key {
            "argv" => {
                let words = value.split(',').map(text).collect::<Option<Vec<_>>>()?;
                let program = words.first()?;
                let bare = !program.contains('/') && !program.starts_with('-');
                let most = if planted("report-limit-too-low") { 32 } else { MOST_ARGUMENTS };
                if program.is_empty() || !(bare || program.starts_with('/')) || words.len() > most {
                    return None;
                }
                argv = Some(words);
            }
            "cwd" => cwd = Some(text(value).filter(|cwd| cwd.starts_with('/'))?),
            "clear" if value == "1" => clear = true,
            "clear" => return None,
            "need" if !value.split(',').all(|key| matches!(key, "pid" | "time" | "mac" | "argv" | "cwd" | "clear" | "need")) => {
                return None;
            }
            "pid" | "time" => _ = number(value)?,
            _ => {}
        }
    }
    match (argv, clear) {
        (Some(argv), false) => Some(Said::Command { argv, cwd, folder: None }),
        (None, true) => Some(Said::Clear),
        _ => None,
    }
}

impl Reports {
    /// For a new terminal of user `uid`: with a token, unless its reports are not taken.
    pub fn new(uid: u32) -> Self {
        // The planted `token-inherited` leaves the token of the server's own environment to the panes.
        let inherited = || std::env::var(TOKEN_VARIABLE).ok();
        let token = if planted("token-inherited") { inherited() } else { new_token() };
        Reports { token: token.filter(|_| accepts_reports(uid)), owners: Vec::new() }
    }

    /// The variable for the terminal's first program.
    pub fn variable(&self) -> Option<(String, String)> {
        Some((TOKEN_VARIABLE.to_owned(), self.token.clone()?))
    }

    /// Takes the report `body` (what follows `7577;`) at the time `now`. `process` looks up a process of this terminal.
    ///
    /// Planted faults leave out one rule each: `report-unsigned` the mac, `report-time-unchecked` the window,
    /// `older-report-wins` the order, `report-from-any-process` whose process it is, `refused-report-ignored` that a
    /// refused report takes the record away; `refused-report-clears-all` takes every program's.
    pub fn take(&mut self, body: &[u8], now: u64, process: &dyn Fn(u32) -> Option<Process>) {
        let most = if planted("report-limit-too-low") { 1024 } else { MOST_BYTES };
        let Some(token) = self.token.as_deref().filter(|_| body.len() <= most) else { return };
        let Some(at) = body.windows(5).rposition(|part| part == b":mac=") else { return };
        let (signed, given) = (&body[..at], &body[at + 5..]);
        if given != mac(signed, token).as_bytes() && !planted("report-unsigned") {
            return;
        }
        let Ok(signed) = std::str::from_utf8(signed) else { return };
        let pairs: Vec<&str> = signed.split(':').collect();
        let first = |key: &str| {
            pairs.iter().find_map(|pair| pair.split_once('=').filter(|(name, _)| *name == key)).and_then(|(_, value)| number(value))
        };
        let Some(time) = first("time") else { return };
        if now.abs_diff(time) > WINDOW && !planted("report-time-unchecked") {
            return;
        }
        let Some(pid) = first("pid").and_then(|pid| u32::try_from(pid).ok()) else { return };
        let said = read(&pairs);
        if said.is_none() && planted("refused-report-clears-all") {
            self.owners.clear();
        }
        let any = Process { start: 0, folder: None };
        let Some(owner) = process(pid).or(planted("report-from-any-process").then_some(any)) else { return };
        let before = self.owners.iter().position(|known| known.pid == pid && known.start == owner.start);
        let last = before.map_or(0, |at| self.owners[at].time);
        if time < last && !planted("older-report-wins") {
            return;
        }
        let (time, said) = match said {
            Some(Said::Command { argv, cwd, .. }) => (time, Said::Command { argv, cwd, folder: owner.folder }),
            Some(said) => (time, said),
            None if planted("refused-report-ignored") => return,
            None => (last, Said::Refused),
        };
        if let Some(at) = before {
            self.owners.remove(at);
        }
        if self.owners.len() >= MOST_OWNERS {
            self.owners.retain(|known| process(known.pid).is_some_and(|now| now.start == known.start));
        }
        if self.owners.len() < MOST_OWNERS {
            self.owners.push(Owner { pid, start: owner.start, time, said });
        }
    }

    /// Whether any program of the terminal reported.
    pub fn is_empty(&self) -> bool {
        self.owners.is_empty()
    }

    /// What the last of `processes` (pids and start times) that reported said: a parent's report before its child's.
    pub fn said(&self, processes: &[(u32, u64)]) -> Option<&Said> {
        if planted("report-from-any-process") {
            return self.owners.last().map(|owner| &owner.said);
        }
        let of = |process: &(u32, u64)| self.owners.iter().find(|owner| (owner.pid, owner.start) == *process);
        processes.iter().rev().find_map(of).map(|owner| &owner.said)
    }

    /// Forgets the reports: only the planted `record-lost-on-reset` does, when the terminal is reset.
    pub fn forget(&mut self) {
        self.owners.clear();
    }

    /// For an update of the server, whose panes' programs keep their token.
    pub(crate) fn save(&self, w: &mut Writer) {
        let Reports { token, owners } = self;
        save_string_opt(w, token.as_deref());
        w.seq(owners.iter(), |w, owner| {
            let Owner { pid, start, time, said } = owner;
            w.u64(u64::from(*pid));
            w.u64(*start);
            w.u64(*time);
            match said {
                Said::Refused => w.u64(0),
                Said::Clear => w.u64(1),
                Said::Command { argv, cwd, folder } => {
                    w.u64(2);
                    w.seq(argv.iter(), |w, word| w.str(word));
                    save_string_opt(w, cwd.as_deref());
                    save_string_opt(w, folder.as_deref());
                }
            }
        });
    }

    pub(crate) fn restore(r: &mut Reader<'_>) -> StateResult<Self> {
        let token = restore_string_opt(r)?;
        let owners = r.seq(32, |r| {
            Ok(Owner {
                pid: u32::try_from(r.u64()?).map_err(|_| error("a reporting program's pid"))?,
                start: r.u64()?,
                time: r.u64()?,
                said: match r.u64()? {
                    0 => Said::Refused,
                    1 => Said::Clear,
                    2 => Said::Command {
                        argv: r.seq(8, |r| r.string())?,
                        cwd: restore_string_opt(r)?,
                        folder: restore_string_opt(r)?,
                    },
                    _ => return Err(error("an unknown kind of report")),
                },
            })
        })?;
        if owners.len() > MOST_OWNERS {
            return Err(error("too many reporting programs"));
        }
        // The planted `token-lost-on-update` keeps the records and forgets the token.
        Ok(Reports { token: token.filter(|_| !planted("token-lost-on-update")), owners })
    }

    /// Reports of the given processes (pid, start time), each naming a conversation.
    #[cfg(test)]
    pub(crate) fn of(owners: &[(u32, u64, &str)]) -> Self {
        let owner = |&(pid, start, conversation): &(u32, u64, &str)| {
            let argv = vec!["agent".to_owned(), "--resume".to_owned(), conversation.to_owned()];
            Owner { pid, start, time: 1, said: Said::Command { argv, cwd: None, folder: None } }
        };
        Reports { token: None, owners: owners.iter().map(owner).collect() }
    }

    /// Reports as the handover's sample holds them.
    #[cfg(test)]
    pub(crate) fn sample() -> Self {
        let argv = vec!["sample-agent".to_owned(), "--resume".to_owned(), "sample-conversation".to_owned()];
        let said = Said::Command { argv, cwd: Some("/".to_owned()), folder: Some("/".to_owned()) };
        Reports { token: Some("sample-token-of-no-terminal".to_owned()), owners: vec![Owner { pid: 1, start: 1, time: 1, said }] }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "dummy-token-replace-me";
    const NOW: u64 = 1_795_543_200;

    fn reports() -> Reports {
        Reports { token: Some(TOKEN.into()), owners: Vec::new() }
    }

    fn here(_: u32) -> Option<Process> {
        Some(Process { start: 5, folder: Some("/own".into()) })
    }

    fn signed(body: &str) -> Vec<u8> {
        format!("{body}:mac={}", mac(body.as_bytes(), TOKEN)).into_bytes()
    }

    /// The specification's own valid examples, their hashes as it prints them.
    #[test]
    fn the_specifications_examples_are_taken() {
        let mut reports = reports();
        reports.take(b"pid=74877:time=1795543200:argv=bnZpbQ==,LVM=,L2hvbWUvdXNlci8ubG9jYWwvc3RhdGUvbnZpbS9zZXNzaW9ucy84ZjJjMWQudmlt:mac=9dbb99bfb856749a87563839d7ce9062818d78cf25909db93f309e0cd3b1909b", NOW, &here);
        let argv = ["nvim", "-S", "/home/user/.local/state/nvim/sessions/8f2c1d.vim"].map(str::to_owned).to_vec();
        let said = Said::Command { argv, cwd: None, folder: Some("/own".into()) };
        assert_eq!(reports.said(&[(74877, 5)]), Some(&said));
        // The same pid with another start time is another process.
        assert_eq!(reports.said(&[(74877, 6)]), None);
        reports.take(b"pid=74877:time=1795543200:clear=1:mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93", NOW, &here);
        assert_eq!(reports.said(&[(74877, 5)]), Some(&Said::Clear));
        reports.take(b"pid=74877:time=1795543200:argv=bGF6eWdpdA==:cwd=L2hvbWUvdXNlci9zcmMvcHJvamVjdA==:mac=35cb909805c380336efd3689a125acc774a9dec8422a1d21492ebec06ca758e1", NOW, &here);
        let said = Said::Command {
            argv: vec!["lazygit".into()],
            cwd: Some("/home/user/src/project".into()),
            folder: Some("/own".into()),
        };
        assert_eq!(reports.said(&[(74877, 5)]), Some(&said));
    }

    #[test]
    fn what_fails_the_mac_or_the_time_changes_nothing_and_what_breaks_a_rule_takes_the_record() {
        let good = signed(&format!("pid=7:time={NOW}:argv=YQ"));
        let after = |body: Vec<u8>, now: u64| {
            let mut reports = reports();
            reports.take(&good, NOW, &here);
            reports.take(&body, now, &here);
            reports.said(&[(7, 5)]).cloned()
        };
        let kept = after(good.clone(), NOW);
        assert!(matches!(kept, Some(Said::Command { .. })));
        assert_eq!(after(signed(&format!("pid=7:time={}:clear=1", NOW + 60)), NOW), Some(Said::Clear));
        for time in [NOW - 1, NOW + 61] {
            assert_eq!(after(signed(&format!("pid=7:time={time}:clear=1")), NOW), kept, "{time}");
        }
        assert_eq!(after(format!("pid=7:time={NOW}:clear=1:mac={}", "0".repeat(64)).into_bytes(), NOW), kept);
        assert_eq!(after(b"?".to_vec(), NOW), kept);
        for keys in ["argv=YQ:argv=YQ", "x", "argv=", "argv=YQ:clear=1", "clear=2", "argv=Li9h", "argv=LWE", "argv=YQ:cwd=YQ", "argv=YQ:need=x", "argv=YQ=", "argv=Cg"] {
            assert_eq!(after(signed(&format!("pid=7:time={NOW}:{keys}")), NOW), Some(Said::Refused), "{keys}");
        }
    }

    #[test]
    fn a_process_of_another_terminal_has_no_record_and_a_parent_speaks_first() {
        let mut reports = reports();
        reports.take(&signed(&format!("pid=7:time={NOW}:clear=1")), NOW, &|_| None);
        assert!(reports.is_empty());
        reports.take(&signed(&format!("pid=7:time={NOW}:argv=YQ")), NOW, &here);
        reports.take(&signed(&format!("pid=8:time={NOW}:clear=1")), NOW, &here);
        assert!(matches!(reports.said(&[(8, 5), (7, 5)]), Some(Said::Command { .. })));
        assert_eq!(reports.said(&[(8, 5)]), Some(&Said::Clear));
    }

    #[test]
    fn root_takes_no_reports_and_a_token_is_one_the_specification_allows() {
        assert!(!accepts_reports(0));
        assert!(accepts_reports(1000));
        assert_eq!(Reports::new(0).variable(), None);
        let (_, token) = Reports::new(1000).variable().unwrap();
        assert!((22..=64).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)));
        assert_ne!(Reports::new(1000).variable().unwrap().1, token);
    }

    #[test]
    fn reports_go_through_an_update_unchanged() {
        let mut w = Writer::new();
        Reports::sample().save(&mut w);
        let bytes = w.into_bytes();
        assert_eq!(Reports::restore(&mut Reader::new(&bytes)).unwrap(), Reports::sample());
    }
}
