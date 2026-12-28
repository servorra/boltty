//! The saved history as the command inputs offer it (Up, Down and the grey suggestion).
//!
//! It is read on a background thread and swapped in when it is whole, so a key never waits for the server or a file:
//! when the window opens, after a reconnect or a delete, when a pane gets an input, and when the window gets the focus
//! and there may be something new. In a window on another host it is the host's history, read by its server; this
//! computer's file is never opened. A read that fails leaves the list as it was: Ctrl+R's panel is the one that says
//! why.

use std::{
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant, SystemTime},
};

use boltty_core::{
    CoreError,
    history::{self, Cursor, Page},
};
use boltty_state::{
    history_panel::HostBudget,
    recall::{History, Newest, NewestFaults},
};
use gpui::Context;
use serde_json::json;

use super::{
    MainWindow,
    history_panel::{HOST_TIME, READ_WAIT, Reading, runs_in},
};
use crate::{control_record::Faults, request_log};

/// How old a host's list may get before the focus reads it again: each read goes over the network.
const HOST_LIST_AGE: Duration = Duration::from_secs(600);
/// How long the server may take to follow a changed settings file: it looks four times a second.
const SETTING_FOLLOWED: Duration = Duration::from_secs(2);

/// When the history file and its log were last written, and their sizes: the same again means nothing new was saved.
type Stamp = [Option<(SystemTime, u64)>; 2];

/// What the window knows of its last read.
#[derive(Default)]
pub(super) struct SavedRecall {
    /// Which read the window waits for: an older one's answer is dropped.
    generation: u64,
    reading: Option<Reading>,
    /// When the last read ended well, and what it found the file to be.
    read_at: Option<Instant>,
    stamp: Option<Stamp>,
}

/// Why the saved commands are read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Why {
    /// They are not what the window holds, or may not be.
    Changed,
    /// The window has the focus: only when there may be something new.
    Focus,
}

/// What a read needs.
struct Ask {
    client: boltty_api::Client,
    remote: bool,
    /// The stamp of the list the window holds, when an unchanged file needs no reading.
    known: Option<Stamp>,
    stopped: Arc<std::sync::atomic::AtomicBool>,
    faults: Faults,
}

/// What a read found: the list (None when the file has not changed) and the file's stamp.
struct Found {
    list: Option<History>,
    stamp: Option<Stamp>,
}

impl MainWindow {
    /// Reads the saved commands for the inputs, unless every pane is Classic.
    pub(super) fn read_saved_recall(&mut self, why: Why, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        if faults.is("recall-saved-ignored") || !self.panes.keys().any(|id| !self.is_classic(id)) {
            return;
        }
        let remote = self.remote.is_some();
        let state = &mut self.saved_recall;
        if why == Why::Focus {
            let fresh = remote && state.read_at.is_some_and(|at| at.elapsed() < HOST_LIST_AGE);
            if state.reading.is_some() || fresh {
                return;
            }
        }
        state.generation += 1;
        let generation = state.generation;
        let stopped = Arc::default();
        state.reading = Some(Reading(Arc::clone(&stopped)));
        let known = state.stamp.filter(|_| why == Why::Focus);
        let ask = Ask { client: self.client.clone(), remote, known, stopped, faults };
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { read(&ask) }).await;
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.saved_recall;
                if state.generation != generation {
                    return;
                }
                state.reading = None;
                this.inputs.saved_read_ended();
                cx.notify();
                let Some(found) = found else { return };
                state.read_at = Some(Instant::now());
                state.stamp = found.stamp;
                if let Some(list) = found.list {
                    this.inputs.set_saved(list);
                }
            });
        })
        .detach();
    }

    /// `history` was switched in the settings: off, nothing saved is offered from now on; on, the list is read once
    /// the server has followed. A host's history follows the host's settings, not these.
    pub(super) fn saved_history_switched(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.remote.is_some() {
            return;
        }
        if !on {
            self.inputs.set_saved(History::default());
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTING_FOLLOWED).await;
            let _ = this.update(cx, |this, cx| this.read_saved_recall(Why::Changed, cx));
        })
        .detach();
    }

    /// `command` was deleted from the saved history: no input of this window offers it any more. The planted fault
    /// `recall-keeps-deleted` leaves it there.
    pub(super) fn forget_recalled(&mut self, command: &str, cx: &mut Context<Self>) {
        if self.kit.record().faults().is("recall-keeps-deleted") {
            return;
        }
        self.inputs.forget(command);
        for (pane, _) in self.panes.values() {
            pane.update(cx, |pane, cx| pane.forget_command(command, cx));
        }
        self.read_saved_recall(Why::Changed, cx);
    }
}

/// The read, off the drawing thread. None when it failed or was stopped.
fn read(ask: &Ask) -> Option<Found> {
    let lane = ask.client.fork_owner().ok()?;
    let saving = match request_log::exchange(&lane, 3, "history_runs", &json!({"tab_ids": []})) {
        Ok(reply) => reply["saving"].as_bool().unwrap_or(true),
        Err(error) if error.code == "unknown_operation" => true,
        Err(_) => return None,
    };
    if !saving {
        return Some(Found { list: Some(History::default()), stamp: None });
    }
    // The planted fault `recall-remote-local-file` reads this computer's file in a remote window too.
    if ask.remote && !ask.faults.is("recall-remote-local-file") {
        let page = |before: Option<Cursor>| {
            let reply = request_log::exchange(&lane, 3, "history_saved", &json!({"before": before}))?;
            Ok::<_, CoreError>(Page {
                runs: runs_in(&reply),
                next: serde_json::from_value(reply["next"].clone()).unwrap_or_default(),
            })
        };
        let list = newest_commands(ask, HostBudget::for_recall(), page)?;
        return Some(Found { list: Some(list), stamp: None });
    }
    let Some(path) = boltty_core::platform::history_path() else {
        return Some(Found { list: Some(History::default()), stamp: None });
    };
    // Taken before the read: what is saved during it makes the next one read again.
    let stamp = stamp_of(&path);
    if ask.known == Some(stamp) {
        return Some(Found { list: None, stamp: Some(stamp) });
    }
    let list = newest_commands(ask, HostBudget::default(), |before| history::saved_page(&path, READ_WAIT, before))?;
    Some(Found { list: Some(list), stamp: Some(stamp) })
}

/// The newest commands of a history that `page` gives page by page, until the list is full, `budget` is spent or the
/// time is up. None when a page fails or nobody waits any more.
fn newest_commands<E>(
    ask: &Ask,
    mut budget: HostBudget,
    page: impl Fn(Option<Cursor>) -> Result<Page, E>,
) -> Option<History> {
    let started = Instant::now();
    let mut newest = Newest::new(NewestFaults {
        masked_too: ask.faults.is("recall-offers-masked"),
        agents_too: ask.faults.is("recall-offers-agents"),
        repeats: ask.faults.is("recall-repeats"),
    });
    let mut before = None;
    loop {
        if ask.stopped.load(Ordering::Acquire) {
            return None;
        }
        let Page { runs, next } = page(before).ok()?;
        let empty = runs.is_empty();
        let mut fitting = Vec::new();
        let room = budget.take(runs, &mut fitting);
        let more = fitting.iter().all(|run| newest.take(run));
        // A host that names the same page again, or an empty one before another, would go on for ever.
        if !room || !more || empty || next.is_none() || next == before || started.elapsed() >= HOST_TIME {
            return Some(newest.into_history());
        }
        before = next;
    }
}

fn stamp_of(path: &Path) -> Stamp {
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    [path, Path::new(&log)].map(|file| {
        let about = std::fs::metadata(file).ok()?;
        Some((about.modified().ok()?, about.len()))
    })
}
