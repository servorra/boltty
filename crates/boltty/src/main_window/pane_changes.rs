//! A pane's uncommitted changes in the window: the counts on the side tabs, the chip in the input, the status line's
//! count and the Changes tool all come from one reader, `boltty_git::changes::read`, so they cannot disagree.
//!
//! Only the trees something on screen shows are read: the tabs whose rows are drawn, and the active tab. A tree is
//! read on a thread of its own at most once every two seconds, backing off up to sixty seconds after a slow read, one
//! at a time, so a huge tree never holds a frame back, and a read looks again only at what changed; while a read is under way the last count stays. Totals are
//! worked out on the reader thread, and replaced lists are dropped there too.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use boltty_git::changes::Changes;
use boltty_state::change_counts;
use gpui::{App, Context, Window};

use super::MainWindow;

/// How often the reader looks for a tree that is due.
pub(super) const TICK: Duration = Duration::from_millis(250);
/// The least time between two reads of one tree.
const EVERY: Duration = Duration::from_secs(2);
/// The most a slow tree waits between reads.
const MAX_WAIT: Duration = Duration::from_secs(60);
/// Multiplier on a read's own duration before reading the same tree again.
const SLOW_FACTOR: u32 = 10;

/// What the last read of a tree found.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Outcome {
    Changes(Arc<Changes>),
    /// The repository could not be read; the words say why.
    Unreadable(String),
}

#[derive(Default)]
struct Tree {
    /// The last read's outcome; it stays while the next read is under way.
    outcome: Option<Outcome>,
    /// Earliest instant this tree may be read again; None before its first read.
    next_due: Option<Instant>,
}

/// Wait before reading the same tree again after a read that took `took`: at least `EVERY`, ten times the read's own
/// duration, and at most `MAX_WAIT` (the planted `slow-tree-no-wait` keeps `EVERY` whatever the read took).
fn next_wait(took: Duration, faults: crate::control_record::Faults) -> Duration {
    if faults.read_every_change() {
        return Duration::from_millis(100);
    }
    if faults.is("slow-tree-no-wait") {
        return EVERY;
    }
    took.saturating_mul(SLOW_FACTOR).clamp(EVERY, MAX_WAIT)
}

/// What the window keeps of the trees it reads.
#[derive(Default)]
pub(super) struct Counts {
    trees: BTreeMap<PathBuf, Tree>,
    /// A read is under way.
    reading: bool,
    /// The most file rows a frame has drawn: the rest are written absent when fewer are drawn.
    pub(super) most_rows: std::cell::Cell<usize>,
    /// The focused pane's count for the status line, while the pane shows no input.
    pub(super) status_text: String,
    /// One focus handle for each file row of the Changes tool, kept between frames, so a row can tell it has the
    /// keyboard while it is being built.
    pub(super) row_focus: std::cell::RefCell<Vec<gpui::FocusHandle>>,
    /// The tree the Changes tool first listed (kept only under the planted `list-not-following-focus`).
    pub(super) listed: std::cell::RefCell<Option<Option<PathBuf>>>,
    /// Bumped whenever any tree's visible count outcome changes.
    rev: u64,
}

impl Counts {
    pub(super) fn outcome(&self, top: &PathBuf) -> Option<&Outcome> {
        self.trees.get(top)?.outcome.as_ref()
    }

    pub(super) fn revision(&self) -> u64 {
        self.rev
    }

    /// What shows of the counts changed for a reason other than a read.
    pub(super) fn touch(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }
}

/// The file the gates name in BOLTTY_CHANGES_LOG: one line per read, "<top folder> <milliseconds>".
fn log_read(top: &std::path::Path) {
    let Some(file) = std::env::var_os("BOLTTY_CHANGES_LOG") else {
        return;
    };
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis());
    if let Ok(mut log) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(log, "{} {ms}", top.display());
    }
}

/// One line per ended read in BOLTTY_CHANGES_LOG: "<top folder> end <end_unix_ms> dur=<dur_ms>".
pub(super) fn log_read_end(top: &std::path::Path, took: Duration) {
    let Some(file) = std::env::var_os("BOLTTY_CHANGES_LOG") else {
        return;
    };
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis());
    let dur = took.as_millis();
    if let Ok(mut log) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(log, "{} end {ms} dur={dur}", top.display());
    }
}

impl MainWindow {
    /// Whether counts show: the setting is on (the planted `counts-ignore-setting` never looks at it).
    pub(super) fn counts_on(&self) -> bool {
        self.live.change_counts || self.kit.record().faults().counts_ignore_setting()
    }

    /// The work tree pane `pane` is in, by its top folder; None outside git.
    pub(super) fn tree_of_pane(&self, pane: &str) -> Option<&PathBuf> {
        self.status.trees.get(pane)
    }

    /// What the last read of `top` found: its changes when it holds some.
    pub(super) fn tree_changes(&self, top: &PathBuf) -> Option<&Changes> {
        match self.changes.outcome(top)? {
            Outcome::Changes(changes) if !changes.files.is_empty() => Some(changes.as_ref()),
            _ => None,
        }
    }

    /// A shared handle to `top`'s changes when it holds some, without copying the file list.
    pub(super) fn tree_changes_shared(&self, top: &PathBuf) -> Option<Arc<Changes>> {
        match self.changes.outcome(top)? {
            Outcome::Changes(changes) if !changes.files.is_empty() => Some(Arc::clone(changes)),
            _ => None,
        }
    }

    /// The file and line totals of `changes`: precomputed on the reader thread, unless the planted
    /// `totals-every-frame` walks the file list again on every call.
    pub(super) fn totals_of(&self, changes: &Changes) -> (usize, usize, usize) {
        if self.kit.record().faults().is("totals-every-frame") {
            let added = changes.files.iter().map(|file| file.added).sum();
            let removed = changes.files.iter().map(|file| file.removed).sum();
            (changes.files.len(), added, removed)
        } else {
            changes.totals()
        }
    }

    /// Why `top` could not be read, while it cannot.
    pub(super) fn tree_unreadable(&self, top: &PathBuf) -> Option<&str> {
        match self.changes.outcome(top)? {
            Outcome::Unreadable(why) => Some(why),
            Outcome::Changes(_) => None,
        }
    }

    /// The focused pane of the shown tab: the pane the Changes tool and the status line speak for, whether or not the
    /// keyboard is in it (a click on the tool's own controls takes the keyboard away).
    pub(super) fn shown_pane(&self) -> Option<String> {
        self.workspace.groups.get(self.workspace.active).map(|group| group.focus.clone())
    }

    /// The side tabs' badge for the tree of pane `pane`: "+11 −8"; empty for a clean tree, a folder outside git, an
    /// unreadable repository, and while counts are off.
    pub(super) fn pane_count_text(&self, pane: &str) -> String {
        if !self.counts_on() {
            return String::new();
        }
        let Some(changes) = self.tree_of_pane(pane).and_then(|top| self.tree_changes(top)) else {
            return String::new();
        };
        let (_, added, removed) = self.totals_of(changes);
        change_counts::lines(added, removed)
    }

    /// Whether the panes of tab `tab` are in more than one work tree (a folder outside git counts as one).
    fn tab_in_several_trees(&self, tab: usize) -> bool {
        let Some(group) = self.workspace.groups.get(tab) else {
            return false;
        };
        let leaves = group.layout.leaves();
        let mut trees = leaves.iter().map(|leaf| self.tree_of_pane(leaf));
        let first = trees.next().flatten();
        trees.any(|tree| tree != first)
    }

    /// The count on tab `tab`'s row: its focused pane's, unless its panes are in different trees, when the pane rows
    /// carry them instead (the planted `pane-rows-always` has them carry them always).
    pub(super) fn tab_count_text(&self, tab: usize) -> String {
        let Some(group) = self.workspace.groups.get(tab) else {
            return String::new();
        };
        if self.tab_in_several_trees(tab) {
            return String::new();
        }
        self.pane_count_text(&group.focus)
    }

    /// The count on pane `pane`'s row of tab `tab`: only when the tab's panes are in different trees.
    pub(super) fn pane_row_count_text(&self, tab: usize, pane: &str) -> String {
        if self.tab_in_several_trees(tab) || self.kit.record().faults().pane_rows_always() {
            self.pane_count_text(pane)
        } else {
            String::new()
        }
    }

    /// The input chip's words for pane `pane`: "8 files +11 −8"; empty when there is nothing to say.
    pub(super) fn pane_chip_text(&self, pane: &str) -> String {
        if !self.counts_on() {
            return String::new();
        }
        let Some(changes) = self.tree_of_pane(pane).and_then(|top| self.tree_changes(top)) else {
            return String::new();
        };
        let (files, added, removed) = self.totals_of(changes);
        change_counts::chip(files, added, removed)
    }

    /// The trees something on screen shows: those of every tab whose row is drawn and of the active tab (the planted
    /// `read-hidden-trees` reads every tab's).
    fn trees_shown(&self, cx: &App) -> BTreeSet<PathBuf> {
        let mut tabs: BTreeSet<usize> = BTreeSet::new();
        tabs.insert(self.workspace.active);
        if self.kit.record().faults().read_hidden_trees() {
            tabs.extend(0..self.workspace.groups.len());
        } else if self.vertical() {
            tabs.extend(self.drawn_tabs(cx));
        }
        tabs.into_iter()
            .filter_map(|tab| self.workspace.groups.get(tab))
            .flat_map(|group| group.layout.leaves())
            .filter_map(|leaf| self.status.trees.get(&leaf).cloned())
            .collect()
    }

    /// The next tree to read, marked as read now; None when none is due.
    pub(super) fn changes_due(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Option<PathBuf> {
        if self.changes.reading || !self.reads_local_disk() {
            return None;
        }
        // With counts off only the Changes tool reads, and only the shown pane's tree.
        let tool_shown = self.tools_shown() && self.shown_tool() == Some(boltty_state::config::Tool::Changes);
        if !self.counts_on() && !tool_shown {
            return None;
        }
        let faults = self.kit.record().faults();
        let no_watch = faults.no_watch();
        let now = Instant::now();
        let wanted = if self.counts_on() {
            self.trees_shown(cx)
        } else {
            self.shown_pane().and_then(|pane| self.status.trees.get(&pane).cloned()).into_iter().collect()
        };
        let top = wanted
            .into_iter()
            .filter(|top| match self.changes.trees.get(top).and_then(|tree| tree.next_due) {
                None => true,
                Some(_) if no_watch => false,
                Some(due) => now >= due,
            })
            .min_by_key(|top| self.changes.trees.get(top).and_then(|tree| tree.next_due))?;
        let tree = self.changes.trees.entry(top.clone()).or_default();
        // The planted `blank-while-reading` drops the count while a read is under way.
        if faults.blank_while_reading() && tree.outcome.take().is_some() {
            self.changes.rev = self.changes.rev.wrapping_add(1);
        }
        self.changes.reading = true;
        log_read(&top);
        // The planted `read-on-draw-thread` reads here, on the window's own thread.
        if faults.read_on_draw_thread() {
            let started = Instant::now();
            let result = boltty_git::changes::read(&top)
                .map_err(|error| error.to_string());
            let took = started.elapsed();
            log_read_end(&top, took);
            let _ = self.changes_arrived(top, result, took, cx);
            return None;
        }
        Some(top)
    }

    /// Before each frame: the landmarks the counts write only while something shows them are written absent, the
    /// ones drawn later in the frame then measure themselves again; and the status line's words are worked out.
    pub(super) fn write_changes_absent(&mut self, cx: &mut Context<Self>) {
        let record = self.kit.record().clone();
        for place in 0..16 {
            record.landmark_absent("change-chip", place);
        }
        record.landmark_absent("status-changes", 0);
        record.landmark_absent("changes-head", 0);
        let focused = self.shown_pane();
        let no_input = focused
            .as_ref()
            .and_then(|pane| self.panes.get(pane))
            .is_some_and(|pane| pane.0.read(cx).input_shown().is_none_or(|shown| shown.aside.is_some()));
        self.changes.status_text = match focused {
            Some(pane) if no_input && !record.faults().status_no_changes() => self.pane_count_text(&pane),
            _ => String::new(),
        };
    }

    /// A read ended after `took`: its outcome replaces the tree's last one, and a frame is drawn when that changes what
    /// shows. Returns any replaced outcome so the reader loop drops its file list off the window's thread.
    pub(super) fn changes_arrived(
        &mut self,
        top: PathBuf,
        result: Result<Option<Arc<Changes>>, String>,
        took: Duration,
        cx: &mut Context<Self>,
    ) -> Option<Outcome> {
        self.changes.reading = false;
        let faults = self.kit.record().faults();
        let keep_old = faults.broken_keeps_old_count();
        let recompute = faults.is("totals-every-frame");
        // With the Changes tool open everything about the outcome can show; elsewhere only its totals do. The planted
        // `redraw-unseen-change` draws for any new outcome.
        let whole = self.changes_tool_open() || faults.redraw_unseen_change();
        let wait = next_wait(took, faults);
        let tree = self.changes.trees.entry(top).or_default();
        tree.next_due = Some(Instant::now() + wait);
        let outcome = match result {
            Ok(Some(changes)) => Some(Outcome::Changes(changes)),
            Ok(None) => None,
            Err(_) if keep_old && tree.outcome.is_some() => tree.outcome.clone(),
            Err(why) => Some(Outcome::Unreadable(format!("The repository could not be read: {why}"))),
        };
        let changed = seen(outcome.as_ref(), whole, recompute) != seen(tree.outcome.as_ref(), whole, recompute);
        let old = std::mem::replace(&mut tree.outcome, outcome);
        if changed {
            self.changes.rev = self.changes.rev.wrapping_add(1);
            cx.notify();
        }
        if recompute {
            drop(old);
            None
        } else {
            old
        }
    }

    /// Whether the Changes tool is on screen.
    fn changes_tool_open(&self) -> bool {
        self.tools_shown() && self.shown_tool() == Some(boltty_state::config::Tool::Changes)
    }

    /// Whether moving the panes into the work trees `trees` changes a count on screen: a pane leaves or joins a tree
    /// whose count shows, or the Changes tool is open. A pane's tree learned before its first read draws nothing.
    pub(super) fn trees_change_counts(&self, trees: &BTreeMap<String, PathBuf>) -> bool {
        let old = &self.status.trees;
        if self.changes_tool_open() {
            return old != trees;
        }
        let shows = |top: Option<&PathBuf>| top.is_some_and(|top| self.tree_changes(top).is_some());
        old.keys()
            .chain(trees.keys())
            .any(|pane| old.get(pane) != trees.get(pane) && (shows(old.get(pane)) || shows(trees.get(pane))))
    }
}

/// What the window shows of a tree's outcome: with `whole`, all of it; otherwise its totals, which a clean tree, a
/// folder outside git and an unreadable repository have none of.
#[derive(PartialEq)]
enum Seen<'a> {
    Whole(Option<&'a Outcome>),
    Totals(Option<(usize, usize, usize)>),
}

fn seen(outcome: Option<&Outcome>, whole: bool, recompute: bool) -> Seen<'_> {
    if whole {
        return Seen::Whole(outcome);
    }
    Seen::Totals(match outcome {
        Some(Outcome::Changes(changes)) if !changes.files.is_empty() => Some(if recompute {
            let added = changes.files.iter().map(|file| file.added).sum();
            let removed = changes.files.iter().map(|file| file.removed).sum();
            (changes.files.len(), added, removed)
        } else {
            changes.totals()
        }),
        _ => None,
    })
}
