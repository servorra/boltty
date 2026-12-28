//! What Up, Down and the grey suggestion of a command input offer: the commands this pane ran, then those of the
//! window's other panes and the saved history, newest first, each once.
//!
//! Everything is in memory: a key never waits for the server or a file. The window reads the saved commands on a
//! background thread and swaps the finished list in ([`Newest`]).
use std::{collections::HashSet, sync::Arc};

use boltty_core::history::SavedRun;

use crate::history_panel::input_text;

/// How many different commands a list keeps.
pub const MOST_COMMANDS: usize = 5_000;
/// The longest command a list keeps, as long as the input sends.
const LONGEST: usize = 64 * 1024;

/// A command as the input offers it: without the control characters that would press keys and without blanks at its
/// end. None when nothing is left or it is longer than the input sends.
fn offered(command: &str) -> Option<String> {
    let clean = input_text(command);
    let command = clean.trim_end();
    (!command.trim().is_empty() && command.len() <= LONGEST).then(|| command.to_owned())
}

/// Commands by when they last ran, oldest first, each once.
#[derive(Clone, Debug, Default)]
pub struct History {
    /// When each command last ran (Unix ms), and the command.
    entries: Vec<(i64, Arc<str>)>,
}

impl History {
    /// `command` was sent now: it is the newest, also when an entry's time is ahead of this computer's clock.
    pub fn push(&mut self, command: &str) {
        let newest = self.entries.last().map_or(0, |(at, _)| *at);
        self.push_at(command, boltty_core::history::now_ms().max(newest));
    }

    /// `command` ran at `at`; a command that is known to have run later stays where it is.
    pub fn push_at(&mut self, command: &str, at: i64) {
        let Some(command) = offered(command) else {
            return;
        };
        if let Some(known) = self.entries.iter().position(|(_, entry)| **entry == *command) {
            if self.entries[known].0 > at {
                return;
            }
            self.entries.remove(known);
        }
        let place = self.entries.partition_point(|(other, _)| *other <= at);
        self.entries.insert(place, (at, command.into()));
        if self.entries.len() > MOST_COMMANDS {
            self.entries.remove(0);
        }
    }

    /// Takes `command`, as a list of saved commands names it, out.
    pub fn forget(&mut self, command: &str) {
        if let Some(command) = offered(command) {
            self.entries.retain(|(_, entry)| **entry != *command);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The commands, newest first.
    pub fn newest(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().rev().map(|(_, command)| &**command)
    }

    fn starting<'a>(&'a self, text: &'a str) -> impl Iterator<Item = &'a (i64, Arc<str>)> {
        self.entries.iter().rev().filter(move |(_, command)| command.starts_with(text))
    }
}

/// The gate's planted faults in what is offered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecallFaults {
    /// `recall-saved-first`: the pane's own commands come after the others.
    pub own_last: bool,
    /// `recall-repeats`: a command in several lists comes once for each.
    pub repeats: bool,
    /// `recall-live-walk`: a walk under way follows what is known now.
    pub live: bool,
}

/// The lists one input recalls from: its own first, then the others as one list by time.
#[derive(Clone, Copy)]
pub struct Recall<'a> {
    own: &'a History,
    others: Option<(&'a History, &'a History)>,
    faults: RecallFaults,
}

impl<'a> Recall<'a> {
    /// One list alone: a program's own lines.
    pub fn only(own: &'a History) -> Self {
        Self { own, others: None, faults: RecallFaults::default() }
    }

    /// A pane's own commands, then the window's and the saved ones.
    pub fn pane(own: &'a History, window: &'a History, saved: &'a History, faults: RecallFaults) -> Self {
        Self { own, others: Some((window, saved)), faults }
    }

    /// Whether a walk under way takes what is known now instead of its own commands (a planted fault only).
    pub(crate) fn live(&self) -> bool {
        self.faults.live
    }

    /// Every command that starts with `text`, in the order Up shows them.
    pub fn walk(&self, text: &str) -> Vec<Arc<str>> {
        let own = self.own.starting(text).map(|(_, command)| command.clone());
        let mut others: Vec<&(i64, Arc<str>)> =
            self.others.iter().flat_map(|(window, saved)| window.starting(text).chain(saved.starting(text))).collect();
        // A stable sort: of two that ran at the same time the window's comes first.
        others.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let others = others.into_iter().map(|(_, command)| command.clone());
        let all: Vec<Arc<str>> =
            if self.faults.own_last { others.chain(own).collect() } else { own.chain(others).collect() };
        let mut seen = HashSet::new();
        all.into_iter().filter(|command| self.faults.repeats || seen.insert(command.clone())).collect()
    }

    /// The rest of the first command [`Self::walk`] gives that goes on after `text` on one line (the grey text).
    pub fn ghost(&self, text: &str) -> Option<&'a str> {
        if text.is_empty() || text.contains('\n') {
            return None;
        }
        let first = |list: &'a History| {
            list.entries
                .iter()
                .rev()
                .find(|(_, command)| command.len() > text.len() && command.starts_with(text) && !command.contains('\n'))
        };
        let own = first(self.own);
        let others = self.others.and_then(|(window, saved)| match (first(window), first(saved)) {
            (Some(window), Some(saved)) => Some(if saved.0 > window.0 { saved } else { window }),
            (window, saved) => window.or(saved),
        });
        let found = if self.faults.own_last { others.or(own) } else { own.or(others) };
        found.map(|(_, command)| &command[text.len()..])
    }
}

/// Collects the saved commands an input offers from runs that come newest first: a person's own, without the ones the
/// masker changed, which would run as stars.
#[derive(Default)]
pub struct Newest {
    seen: HashSet<Arc<str>>,
    /// Newest first.
    entries: Vec<(i64, Arc<str>)>,
    faults: NewestFaults,
}

/// The gate's planted faults in what is taken from the saved history: `recall-offers-masked`, `recall-offers-agents` and
/// `recall-repeats`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NewestFaults {
    pub masked_too: bool,
    pub agents_too: bool,
    pub repeats: bool,
}

impl Newest {
    /// An empty list.
    pub fn new(faults: NewestFaults) -> Self {
        Self { faults, ..Self::default() }
    }

    /// Takes the next older run. False once the list is full.
    pub fn take(&mut self, run: &SavedRun) -> bool {
        if self.entries.len() >= MOST_COMMANDS {
            return false;
        }
        let left_out = (run.masked && !self.faults.masked_too) || (run.actor != "you" && !self.faults.agents_too);
        if !left_out && let Some(command) = offered(&run.command) {
            let command: Arc<str> = command.into();
            if self.seen.insert(command.clone()) || self.faults.repeats {
                self.entries.push((run.started_at, command));
            }
        }
        true
    }

    pub fn into_history(self) -> History {
        let mut entries = self.entries;
        entries.reverse();
        History { entries }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(entries: &[(&str, i64)]) -> History {
        let mut history = History::default();
        for (command, at) in entries {
            history.push_at(command, *at);
        }
        history
    }

    fn texts(walk: Vec<Arc<str>>) -> Vec<String> {
        walk.iter().map(|command| command.to_string()).collect()
    }

    fn run(command: &str, at: i64, actor: &str, masked: bool) -> SavedRun {
        SavedRun {
            command: command.into(),
            cwd: None,
            actor: actor.into(),
            started_at: at,
            exit_code: Some(0),
            masked,
            instance: "main".into(),
        }
    }

    #[test]
    fn own_commands_come_first_then_the_others_by_time_each_once() {
        let own = history(&[("make", 10), ("git log", 20)]);
        let window = history(&[("make", 10), ("git log", 20), ("git diff", 40)]);
        let saved = history(&[("git push", 5), ("git log", 30), ("git pull", 35), ("git stash", 50)]);
        let recall = Recall::pane(&own, &window, &saved, RecallFaults::default());
        assert_eq!(texts(recall.walk("")), ["git log", "make", "git stash", "git diff", "git pull", "git push"]);
        assert_eq!(texts(recall.walk("git p")), ["git pull", "git push"]);
        assert_eq!(recall.ghost("git "), Some("log"));
        assert_eq!(recall.ghost("git d"), Some("iff"));
        assert_eq!(recall.ghost("git s"), Some("tash"));
        assert_eq!(recall.ghost("git log"), None);
        assert_eq!(recall.ghost(""), None);
        let wrong = Recall::pane(&own, &window, &saved, RecallFaults { own_last: true, ..RecallFaults::default() });
        assert_eq!(texts(wrong.walk(""))[0], "git stash");
        assert_eq!(Recall::only(&own).ghost("git d"), None);
    }

    #[test]
    fn a_command_keeps_its_latest_time() {
        let mut known = history(&[("a", 10), ("b", 20), ("a", 30), ("b", 5)]);
        assert_eq!(known.newest().collect::<Vec<_>>(), ["a", "b"]);
        // Times ahead of this computer's clock, as a host's can be: what is sent now is still the newest.
        known.push_at("ahead", i64::MAX);
        known.push("now");
        assert_eq!(known.newest().next(), Some("now"));
        known.forget("now ");
        assert_eq!(known.newest().next(), Some("ahead"));
    }

    #[test]
    fn saved_runs_leave_out_masked_and_agents_commands() {
        let runs = [
            run("make", 9, "Agent", false),
            run("export K=***", 8, "you", true),
            run("ls ****", 7, "you", false),
            run("printf 'a\u{1b}\u{3}b'", 6, "you", false),
            run("make", 5, "you", false),
            run("ls ****", 4, "you", false),
            run("cargo fmt", 3, "Agent", false),
            run(" \u{7}", 2, "you", false),
        ];
        let list = |masked_too, agents_too| {
            let mut newest = Newest::new(NewestFaults { masked_too, agents_too, repeats: false });
            assert!(runs.iter().all(|run| newest.take(run)));
            newest.into_history().newest().map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(list(false, false), ["ls ****", "printf 'ab'", "make"]);
        assert_eq!(list(true, false), ["export K=***", "ls ****", "printf 'ab'", "make"]);
        assert_eq!(list(false, true), ["make", "ls ****", "printf 'ab'", "cargo fmt"]);
    }

    #[test]
    fn a_list_ends_at_its_limit_with_the_newest() {
        let mut newest = Newest::default();
        let taken = (0..6_000).filter(|n| newest.take(&run(&format!("c{n}"), 10_000 - n, "you", false))).count();
        assert_eq!(taken, 5_000);
        let mut saved = newest.into_history();
        assert_eq!((saved.len(), saved.newest().next(), saved.newest().last()), (5_000, Some("c0"), Some("c4999")));
        saved.push_at("new", 20_000);
        assert_eq!((saved.len(), saved.newest().next(), saved.newest().last()), (5_000, Some("new"), Some("c4998")));
    }
}
