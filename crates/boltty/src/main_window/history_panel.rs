//! The history panel (Ctrl+R in the input's Shell mode, or the palette's "Search history"): a search over the commands
//! run before, newest at the bottom beside the field, as mockups/history-panel.html draws it.
//!
//! The list comes from the saved history file and from the session server's memory of this window's commands, both
//! masked by the server and read on a background thread, never while drawing. Each command shows once with its
//! latest run; commands that held a secret are only counted. Enter puts the chosen command in the input (one undo
//! step), Ctrl+Enter also runs it; control characters other than tab and newline never reach the input. Alt+S moves
//! the scope (Everywhere, This folder, This repository), Alt+F hides commands whose last run failed and Alt+A adds the
//! commands agents ran; all three are kept while the window is open. Shift+Delete twice deletes every saved run of
//! the chosen command, its text overwritten in the file. The header has a button for each of these, and the last line
//! names the keys.
//!
//! Every session server saves to one history. Once the list holds commands another server ran, a row says where its
//! latest run was, and Alt+V lists this server's runs only (mockups/history-server-filter.html).
//!
//! In a window on another host the saved history is the host's, for reading and deleting: its server reads its file,
//! looks up its repositories and deletes there. This computer's history file is never opened, not even when the host's
//! server is too old to give its history or cannot be reached: the panel then says so.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use boltty_core::{
    CoreError,
    history::{self, DeleteHow, SavedRun, Store},
};
use boltty_state::{
    field_paste::{LINE, paste},
    history_panel::{self as model, HOST_FOLDER, HostBudget, Listing, ListFaults, Query, Scope},
    keys::Key,
};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Styled, Window, div, point, px,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, chord_of};
use crate::{
    clipboard_text::{self, is_paste},
    control_look::paint,
    control_record::Faults,
    controls::{Control, Group, Kind, Switcher},
    icons::Icon,
    popover::{Opener, Placement},
    request_log, tokens as t,
};

/// The panel's screen name in the control record.
pub(super) const SCREEN: &str = "history-panel";
const FIELD_ID: u32 = 1;
const HIDE_FAILED_ID: u32 = 2;
const AGENTS_ID: u32 = 3;
const THIS_SERVER_ID: u32 = 4;
const SCOPE_IDS: [u32; 3] = [5, 6, 7];
const FIRST_ROW_ID: u32 = 10;
const SCOPES: Group = Group::horizontal("history-scope");
const TITLE: &str = "History";
/// The last line's keys and what they do, as the mockup has them; Alt+V's comes after Alt+A's when it is offered.
const KEYS: [(&str, &str); 8] = [
    ("Enter", "to the input"),
    ("Ctrl+Enter", "run"),
    ("Ctrl+R", "older"),
    ("Alt+S", "scope"),
    ("Alt+F", "failed"),
    ("Alt+A", "agents"),
    ("Shift+Del", "delete"),
    ("Esc", "close"),
];
const SERVER_KEY: (&str, &str) = ("Alt+V", "this server");
const ROWS: Group = Group::vertical("history-rows");
const FIELD_LABEL: &str = "Search history";
/// How many matches the panel draws; the selection moves the window of drawn rows.
const SHOWN_ROWS: usize = 12;
/// How few it draws in a low window, and the height everything else in the panel takes, with a command of one line.
const FEWEST_ROWS: usize = 3;
const AROUND_ROWS: f32 = 300.0;
/// How long a read of the history file waits for another process's lock before it gives up.
const READ_WAIT: Duration = Duration::from_secs(2);
/// How many folders one question to a host names: at most 4,096 bytes each, they fit in one request.
const FOLDERS_ASKED: usize = 128;
/// How long reading a host's saved history may take; what came by then is listed.
const HOST_TIME: Duration = Duration::from_secs(20);
/// How many characters of a command a row draws at most, and the preview under the list.
const ROW_CHARS: usize = 1_000;
const PREVIEW_CHARS: usize = 4_000;
/// How many characters of a host's own reason the panel says at most.
const REASON_CHARS: usize = 200;
const NOT_SAVED: &str = "History is not saved, so only commands from this window are listed.";

/// What the panel keeps while the window is open, and what it holds while it is open.
#[derive(Default)]
pub(super) struct HistoryPanel {
    /// The pane whose input the panel serves.
    pane: Option<String>,
    query: String,
    scope: Option<Scope>,
    hide_failed: bool,
    agents: Option<bool>,
    /// Alt+V: this server's runs only. Kept while the window is open, and without effect while [`Self::several`] is
    /// false.
    this_server: bool,
    /// The list holds runs of another server than the window's.
    several: bool,
    folder: Option<String>,
    repository: Option<String>,
    home: Option<String>,
    runs: Arc<Vec<SavedRun>>,
    repositories: Arc<HashMap<String, Option<String>>>,
    /// Why the list holds only this window's commands, if it does.
    note: Option<String>,
    loaded: bool,
    /// Which read the panel waits for: a newer one makes an older one's answer stale.
    generation: u64,
    /// The read under way, while the panel is open: letting go of it stops the read.
    reading: Option<Reading>,
    /// The selected row: 0 is the newest match, beside the field.
    selected: usize,
    /// The delete question is up, for this many saved runs.
    asking: Option<usize>,
    /// What the last delete said, when it was refused.
    message: Option<String>,
    /// A question or a delete is with the host's server: Shift+Delete waits for its answer.
    changing: bool,
    /// Counts the keys and clicks the panel got, so a question the host answers late is not shown after another key.
    touched: u64,
    /// Ctrl+A selected the whole search: the next typed text or Backspace replaces it.
    all_selected: bool,
    cached: Option<(CacheKey, Rc<Listing>)>,
    /// The rows recorded in the last frame the panel drew, so a later frame writes those it no longer draws absent.
    recorded: Vec<usize>,
    drawn: bool,
}

/// A read's stop sign: a read from a host ends at its next page once this is dropped (the panel closed or reads again,
/// or the window went away).
struct Reading(Arc<AtomicBool>);

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

/// The read, the search, the scope, and the three switches: Alt+F, Alt+A and Alt+V.
type CacheKey = (u64, String, Scope, bool, bool, bool);

/// The three switches of the panel's header.
#[derive(Clone, Copy)]
enum Toggle {
    HideFailed,
    Agents,
    ThisServer,
}

/// What a background read found.
struct Read {
    runs: Vec<SavedRun>,
    repositories: HashMap<String, Option<String>>,
    note: Option<String>,
    /// In a remote window, where the pane is on the host.
    place: Option<Place>,
}

/// A pane's folder, its repository and the home folder, on the machine that runs the pane.
#[derive(Default)]
struct Place {
    folder: Option<String>,
    repository: Option<String>,
    home: Option<String>,
}

/// Why a host's saved history is not to be had.
enum Missing {
    /// Its server is from before the history operations.
    Older,
    /// The link is down, or no answer came.
    Lost,
    /// The host's server answered why (its file cannot be read, for example).
    Said(String),
}

impl From<CoreError> for Missing {
    fn from(error: CoreError) -> Self {
        match error.code.as_str() {
            "unknown_operation" => Self::Older,
            "history_failed" | "permission_denied" | "invalid_request" => {
                Self::Said(model::one_line(&model::start_of(&error.message, REASON_CHARS)))
            }
            _ => Self::Lost,
        }
    }
}

impl Missing {
    /// The line under the list.
    fn note(&self, host: &str) -> String {
        match self {
            Self::Older => format!("{host} runs an older Boltty: its saved history can't be shown here."),
            Self::Lost => format!("{host}'s saved history can't be reached now."),
            Self::Said(why) => format!("Saved history could not be read: {why}. Showing this window's commands."),
        }
    }

    /// What Shift+Delete says.
    fn refusal(&self, host: &str) -> String {
        match self {
            Self::Older => format!("Not deleted: {host} runs an older Boltty."),
            Self::Lost => format!("Not deleted: {host}'s saved history can't be reached."),
            Self::Said(why) => format!("Not deleted: {why}."),
        }
    }
}

/// What a background read needs to know.
struct Ask {
    client: boltty_api::Client,
    /// The window's panes, whose commands the server has in memory.
    tabs: Vec<String>,
    /// The pane the panel serves.
    pane: Option<String>,
    /// The host of a remote window.
    host: Option<String>,
    /// Set when nobody waits for the list any more.
    stopped: Arc<AtomicBool>,
    faults: Faults,
}

impl MainWindow {
    /// Opens the panel for pane `pane`, searching for `query`, and starts reading its list.
    pub(super) fn open_history_panel(
        &mut self,
        pane: &str,
        query: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let faults = self.kit.record().faults();
        let state = &mut self.history;
        state.pane = Some(pane.to_owned());
        state.query = query.chars().filter(|c| !c.is_control() || *c == '\n').collect();
        state.selected = 0;
        state.asking = None;
        state.message = None;
        state.scope.get_or_insert(if faults.history_starts_in_repository() {
            Scope::Repository
        } else {
            Scope::Everywhere
        });
        state.agents.get_or_insert(faults.history_shows_agents());
        // A remote window asks the host for these with the list, off the drawing thread: the link may be slow or down.
        let place = if self.remote.is_some() {
            Place::default()
        } else {
            local_place(folder_of(&self.client, pane))
        };
        (state.folder, state.repository, state.home) = (place.folder, place.repository, place.home);
        self.popover.open(
            SCREEN,
            Opener::point(point(px(0.0), px(0.0)), pane.to_owned()),
            Placement::Centred {
                top: t::TITLE_BAR_HEIGHT + t::SPACE_12,
            },
            window,
            cx,
        );
        self.history_read(cx);
        cx.notify();
    }

    /// Reads the panel's list again, on a background thread (the planted fault `history-reads-on-draw-thread` reads it
    /// here, on the thread that draws).
    fn history_read(&mut self, cx: &mut Context<Self>) {
        self.history.generation += 1;
        self.history.loaded = false;
        self.history.cached = None;
        let generation = self.history.generation;
        let ask = self.history_ask();
        self.history.reading = Some(Reading(ask.stopped.clone()));
        if ask.faults.history_reads_on_draw_thread() {
            let read = slow_read(&ask);
            self.history_loaded(generation, read);
            return;
        }
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { read_list(&ask) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.history_loaded(generation, read);
                cx.notify();
            });
        })
        .detach();
    }

    fn history_ask(&self) -> Ask {
        Ask {
            client: self.client.clone(),
            tabs: self.panes.keys().cloned().collect(),
            pane: self.history.pane.clone(),
            host: self.remote_host().map(str::to_owned),
            stopped: Arc::default(),
            faults: self.kit.record().faults(),
        }
    }

    fn history_loaded(&mut self, generation: u64, read: Read) {
        let state = &mut self.history;
        if generation != state.generation {
            return;
        }
        state.several = model::several_servers(&read.runs, &self.instance.name)
            || self.kit.record().faults().is("history-server-always");
        state.runs = Arc::new(read.runs);
        state.repositories = Arc::new(read.repositories);
        state.note = read.note;
        if let Some(place) = read.place {
            (state.folder, state.repository, state.home) = (place.folder, place.repository, place.home);
        }
        state.loaded = true;
        state.reading = None;
        state.cached = None;
    }

    /// The list for the panel's search, scope and switches, worked out once per change.
    fn history_listing(&mut self) -> Rc<Listing> {
        if self.kit.record().faults().history_reads_on_draw_thread() && self.history.loaded {
            // The planted fault reads and rebuilds the whole list on the drawing thread every time it is asked for,
            // which is every frame and every key while the panel is open.
            let read = slow_read(&self.history_ask());
            self.history_loaded(self.history.generation, read);
        }
        let faults = self.kit.record().faults();
        let state = &self.history;
        let scope = state.scope.unwrap_or_default();
        let agents = state.agents.unwrap_or(false);
        let here = self.history_filters_server() && !faults.is("history-server-ignored");
        let key: CacheKey = (state.generation, state.query.clone(), scope, state.hide_failed, agents, here);
        if let Some((cached, listing)) = &state.cached
            && *cached == key
        {
            return listing.clone();
        }
        let query = Query {
            server: here.then(|| self.instance.name.clone()),
            ..self.history_query()
        };
        let repositories = state.repositories.clone();
        let listing = Rc::new(model::list(&state.runs, &query, &|folder| {
            repositories.get(folder).cloned().flatten()
        }));
        self.history.cached = Some((key, listing.clone()));
        listing
    }

    /// What the panel asks its list for, whichever server the runs were made on.
    fn history_query(&self) -> Query {
        let faults = self.kit.record().faults();
        let state = &self.history;
        Query {
            text: state.query.clone(),
            scope: state.scope.unwrap_or_default(),
            hide_failed: state.hide_failed,
            agents: state.agents.unwrap_or(false),
            server: None,
            folder: state.folder.clone(),
            repository: state.repository.clone(),
            faults: ListFaults {
                lists_secrets: faults.history_lists_secrets(),
                hides_by_stars: faults.history_hides_by_stars(),
                ranks_matches: faults.history_ranks_matches(),
            },
        }
    }

    /// Whether only this server's runs are listed: Alt+V is on, and the history holds another server's.
    fn history_filters_server(&self) -> bool {
        self.history.this_server && self.history.several
    }

    /// The list is empty only because Alt+V is on: other servers' runs match.
    fn history_matches_elsewhere(&self) -> bool {
        let state = &self.history;
        self.history_filters_server()
            && !model::list(&state.runs, &self.history_query(), &|folder| {
                state.repositories.get(folder).cloned().flatten()
            })
            .rows
            .is_empty()
    }

    /// Moves the panel to `scope`; the newest match is selected.
    fn history_scope(&mut self, scope: Scope) {
        self.history.scope = Some(scope);
        self.history.selected = 0;
    }

    /// Flips one of the header's switches; the newest match is selected. Alt+V does nothing while there is no other
    /// server's run to leave out.
    fn history_toggle(&mut self, toggle: Toggle) {
        let state = &mut self.history;
        match toggle {
            Toggle::HideFailed => state.hide_failed = !state.hide_failed,
            Toggle::Agents => state.agents = Some(!state.agents.unwrap_or(false)),
            Toggle::ThisServer if state.several => state.this_server = !state.this_server,
            Toggle::ThisServer => return,
        }
        state.selected = 0;
    }

    /// A click on one of the header's buttons does `act`, as its key does: an open question or message goes, and after
    /// a click the search has the keyboard again.
    fn history_pressed(&mut self, act: impl FnOnce(&mut Self), window: &mut Window, cx: &mut Context<Self>) {
        self.history.touched += 1;
        self.history.asking = None;
        self.history.message = None;
        if !self.kit.record().faults().is("history-buttons-dead") {
            act(self);
        }
        if !window.last_input_was_keyboard() {
            self.popover.take_keyboard(window, cx);
        }
        cx.notify();
    }

    /// Every key while the panel has the keyboard is the panel's: none reaches the shell or the window.
    fn history_typed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.history.touched += 1;
        let Some(chord) = chord_of(&event.keystroke) else {
            // A key the window has no chord for types what it types.
            let typed = event.keystroke.key_char.clone().unwrap_or_default();
            self.history_type(&typed);
            return;
        };
        let (ctrl, shift, alt) = (chord.mods.ctrl, chord.mods.shift, chord.mods.alt);
        let delete = chord.key == Key::Delete && shift && !ctrl && !alt;
        // While the delete question is up, any key but Shift+Delete only takes it away.
        if self.history.asking.is_some() && !delete {
            self.history.asking = None;
            return;
        }
        self.history.message = None;
        let rows = self.history_listing().rows.len();
        match chord.key {
            _ if delete => self.history_delete(cx),
            Key::Escape => self.close_popover(window, cx),
            Key::Enter if !shift && !alt => self.history_take(ctrl, window, cx),
            Key::Up => self.history.selected = (self.history.selected + 1).min(rows.saturating_sub(1)),
            Key::Char('r') if ctrl && !shift && !alt => {
                self.history.selected = (self.history.selected + 1).min(rows.saturating_sub(1));
            }
            Key::Down => self.history.selected = self.history.selected.saturating_sub(1),
            Key::Char('s') if alt && !ctrl => {
                let state = &self.history;
                self.history_scope(state.scope.unwrap_or_default().next(state.repository.is_some()));
            }
            Key::Char('f') if alt && !ctrl => self.history_toggle(Toggle::HideFailed),
            Key::Char('a') if alt && !ctrl => self.history_toggle(Toggle::Agents),
            Key::Char('v') if alt && !ctrl => self.history_toggle(Toggle::ThisServer),
            Key::Char('a') if ctrl && !alt => self.history.all_selected = true,
            _ if is_paste(chord) => {
                let state = &mut self.history;
                match paste(&mut state.query, &mut state.all_selected, &clipboard_text::read(cx), &LINE) {
                    Ok(true) => state.selected = 0,
                    Ok(false) => {}
                    Err(why) => state.message = Some(why),
                }
            }
            Key::Backspace if !ctrl && !alt => {
                if std::mem::take(&mut self.history.all_selected) {
                    self.history.query.clear();
                } else {
                    self.history.query.pop();
                }
                self.history.selected = 0;
            }
            _ if !ctrl && !alt => {
                let typed = event.keystroke.key_char.clone().unwrap_or_default();
                self.history_type(&typed);
            }
            // Ctrl+C, Ctrl+D, Ctrl+L and every other chord stay with the panel.
            _ => {}
        }
    }

    /// Text typed into the search field (control characters left out); it replaces the whole search after Ctrl+A.
    fn history_type(&mut self, typed: &str) {
        let typed: String = typed.chars().filter(|c| !c.is_control()).collect();
        if typed.is_empty() {
            return;
        }
        if std::mem::take(&mut self.history.all_selected) {
            self.history.query.clear();
        }
        self.history.query.push_str(&typed);
        self.history.selected = 0;
    }

    /// Esc while the delete question is up only takes the question away (the window's popover would close the
    /// panel). True when it did.
    pub(super) fn history_escape(&mut self, chord: boltty_state::keys::Chord, cx: &mut Context<Self>) -> bool {
        let plain = !chord.mods.ctrl && !chord.mods.alt && !chord.mods.shift;
        if self.popover.screen() != Some(SCREEN) || chord.key != Key::Escape || !plain {
            return false;
        }
        if self.history.asking.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }

    /// Enter (or a double click) puts the selected command in the pane's input; `run` (Ctrl+Enter) also runs it.
    fn history_take(&mut self, run: bool, window: &mut Window, cx: &mut Context<Self>) {
        let listing = self.history_listing();
        let Some(row) = listing.rows.get(self.history.selected) else {
            return;
        };
        let command = row.command.clone();
        let pane = self.history.pane.clone();
        self.close_popover(window, cx);
        let Some(pane) = pane.and_then(|id| self.panes.get(&id).map(|(pane, _)| pane.clone())) else {
            return;
        };
        pane.update(cx, |pane, cx| pane.take_history_command(&command, run, cx));
    }

    /// Shift+Delete: the first press asks how many saved runs would go, the second deletes every one of them (all
    /// folders and agents), their text overwritten, and the server forgets them too.
    fn history_delete(&mut self, cx: &mut Context<Self>) {
        let listing = self.history_listing();
        let Some(row) = listing.rows.get(self.history.selected) else {
            return;
        };
        let command = row.command.clone();
        if let Some(host) = self.remote_host().map(str::to_owned)
            && !self.kit.record().faults().is("remote-history-local-delete")
        {
            let count = row.count;
            self.history_delete_on(host, command, count, cx);
            return;
        }
        let path = boltty_core::platform::history_path();
        let store = path.as_deref().map(Store::open).transpose();
        let Some(asked) = self.history.asking.take() else {
            let saved = store
                .ok()
                .flatten()
                .and_then(|store| store.count_command(&command).ok())
                .unwrap_or(0);
            self.history.asking = Some(if saved > 0 { saved } else { row.count });
            return;
        };
        let _ = asked;
        let faults = self.kit.record().faults();
        let how = if faults.history_delete_leaves_text() {
            DeleteHow::LeavingText
        } else if faults.history_delete_one_run() {
            DeleteHow::Latest
        } else {
            DeleteHow::All
        };
        let deleted = store.and_then(|store| store.map_or(Ok(0), |store| store.delete_command(&command, how)));
        match deleted {
            Ok(_) => {
                let _ = request_log::exchange(&self.client, 3, "history_forget", &json!({"command": command}));
                self.history.selected = 0;
                self.history_read(cx);
            }
            Err(error) => self.history.message = Some(format!("Not deleted: {error}.")),
        }
    }

    /// Shift+Delete in a remote window: the host's server counts its saved runs of `command`, then deletes them.
    /// `listed` is how many the list shows, asked about when the host's file holds none. A press while the answer is
    /// awaited does nothing, so a delete always follows a question that was read.
    fn history_delete_on(&mut self, host: String, command: String, listed: usize, cx: &mut Context<Self>) {
        if self.history.changing {
            return;
        }
        let delete = self.history.asking.take().is_some();
        if self.link_down() {
            self.history.message = Some(Missing::Lost.refusal(&host));
            return;
        }
        self.history.changing = true;
        let touched = self.history.touched;
        let client = self.client.clone();
        let op = if delete { "history_delete" } else { "history_count" };
        cx.spawn(async move |this, cx| {
            let answer = cx
                .background_executor()
                .spawn(async move {
                    let lane = client.fork_owner().map_err(|_| Missing::Lost)?;
                    let reply = request_log::exchange(&lane, 3, op, &json!({"command": command}))?;
                    Ok::<_, Missing>(reply["runs"].as_u64().map_or(0, |runs| runs as usize))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.history.changing = false;
                let open = this.popover.screen() == Some(SCREEN);
                match answer {
                    Ok(_) if delete => {
                        this.history.selected = 0;
                        if open {
                            this.history_read(cx);
                        }
                    }
                    Ok(saved) if open && this.history.touched == touched => {
                        this.history.asking = Some(if saved > 0 { saved } else { listed });
                    }
                    Ok(_) => {}
                    Err(why) if open => this.history.message = Some(why.refusal(&host)),
                    // The panel is closed: a delete that failed is still said.
                    Err(why) if delete => this.notice = Some(why.refusal(&host)),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Writes the panel's landmarks absent in a frame where it is not drawn, once after it closes.
    pub(super) fn history_panel_frame(&mut self) {
        if self.popover.screen() != Some(SCREEN) {
            self.history.reading = None;
        }
        if !self.history.drawn || self.popover.screen() == Some(SCREEN) {
            return;
        }
        let record = self.kit.record();
        record.landmark_absent("history-panel", 0);
        for index in std::mem::take(&mut self.history.recorded) {
            record.landmark_absent("history-row", index as u32);
        }
        self.history.drawn = false;
    }

    /// The panel's header: its name, the scope's switcher and a button for each switch, Alt+V's only when there is
    /// something to leave out. It wraps when a line has no room for them all.
    fn history_header(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = &self.colors;
        let state = &self.history;
        let scope = state.scope.unwrap_or_default();
        let segments: Vec<(u32, &str)> = SCOPE_IDS.into_iter().zip(Scope::ALL.map(Scope::label)).collect();
        // Not greyed while a host still has to say where the pane is.
        let off = [(1, "This folder is in no repository")];
        let outside = state.loaded && state.repository.is_none();
        let chosen = cx.entity();
        let switcher = Switcher {
            group: SCOPES,
            segments: &segments,
            selected: Scope::ALL.iter().position(|one| *one == scope).unwrap_or(0),
            choose: Rc::new(move |index, window, cx: &mut App| {
                chosen.update(cx, |this, cx| {
                    this.history_pressed(|this| this.history_scope(Scope::ALL[index]), window, cx);
                });
            }),
            narrow: true,
            off: if outside { &off } else { &[] },
        };
        let mut switches = vec![
            (HIDE_FAILED_ID, "Hide failed", state.hide_failed, Toggle::HideFailed),
            (AGENTS_ID, "Agents' too", state.agents.unwrap_or(false), Toggle::Agents),
        ];
        if state.several {
            switches.push((THIS_SERVER_ID, "This server only", state.this_server, Toggle::ThisServer));
        }
        let header = div()
            .flex()
            .flex_wrap()
            .items_center()
            .w_full()
            .gap(px(t::SPACE_4))
            .pb(px(t::SPACE_4))
            .border_b(px(t::hairline(window.scale_factor())))
            .border_color(paint(colors.border, 1.0))
            .child(
                div()
                    .px(px(t::SPACE_4))
                    .text_color(paint(colors.foreground, 1.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(TITLE),
            )
            .child(self.kit.segmented(SCREEN, &switcher, window, cx));
        // The switches stay together at the right, so one that wraps never looks like a row of the list.
        let mut right = div().flex().flex_wrap().justify_end().ml_auto().gap(px(t::SPACE_4));
        for (id, label, on, toggle) in switches {
            let this = cx.entity();
            let mut button = Control::new(Kind::ButtonBar, id, label).checked(on).on_click(move |window, cx| {
                this.update(cx, |this, cx| this.history_pressed(|this| this.history_toggle(toggle), window, cx));
            });
            if on {
                button = button.icon(Icon::Check);
            }
            right = right.child(self.kit.build(SCREEN, button, window, cx));
        }
        header.child(right).into_any_element()
    }

    /// The panel's last line: its keys and what each does.
    fn history_keys(&self) -> (AnyElement, Vec<String>) {
        let mut keys = KEYS.to_vec();
        if self.history.several {
            let after = keys.iter().position(|(key, _)| *key == "Alt+A").map_or(keys.len(), |place| place + 1);
            keys.insert(after, SERVER_KEY);
        }
        let colors = &self.colors;
        let mut line = div()
            .flex()
            .flex_wrap()
            .w_full()
            .gap_x(px(t::SPACE_12))
            .gap_y(px(t::SPACE_4))
            .text_size(px(t::TEXT_STATUS))
            .text_color(paint(colors.muted_foreground, 1.0));
        for (key, does) in &keys {
            line = line.child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(t::SPACE_4))
                    .child(div().text_color(paint(colors.foreground, 1.0)).child(*key))
                    .child(*does),
            );
        }
        (line.into_any_element(), keys.iter().map(|(key, does)| format!("{key} {does}")).collect())
    }

    /// The panel: its header, rows (oldest at the top, the newest beside the field), the line under the list, the field and the
    /// footer, and the keys, over a backdrop that closes it on a press outside.
    pub(super) fn history_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = self.colors.clone();
        let listing = self.history_listing();
        let state = &self.history;
        let record = self.kit.record().clone();
        let selected = state.selected.min(listing.rows.len().saturating_sub(1));
        let now = history::now_ms();
        // A low window draws fewer rows, so the search field under them stays in sight.
        let below = f32::from(window.viewport_size().height) - t::TITLE_BAR_HEIGHT - t::SPACE_12 - t::POPOVER_WINDOW_MARGIN;
        let fitting = ((below - AROUND_ROWS) / (t::MENU_ITEM_HEIGHT + t::SPACE_4)).max(0.0) as usize;
        let most = fitting.clamp(FEWEST_ROWS, SHOWN_ROWS);
        let first = selected.saturating_sub(most - 1);
        let shown: Vec<usize> = (first..listing.rows.len()).take(most).collect();
        // A window too narrow for the panel gets a narrower one, so the header's buttons stay in reach.
        let room = f32::from(window.viewport_size().width) - 2.0 * (t::POPOVER_WINDOW_MARGIN + 1.0);
        let width = (t::MENU_WIDTH * 2.0).min(room);
        let mut column = div()
            .relative()
            .flex()
            .flex_col()
            .w(px(width))
            .p(px(t::POPOVER_PADDING))
            .gap(px(t::SPACE_4))
            .text_size(px(t::TEXT_UI))
            .child(self.history_header(window, cx));
        let state = &self.history;
        let own = self.instance.name.clone();
        let names_servers = state.several && !record.faults().is("history-server-unmarked");
        let elsewhere = |run: &SavedRun| names_servers && run.instance != own;
        // Drawn bottom up: the newest match last, beside the field.
        for &index in shown.iter().rev() {
            let row = &listing.rows[index];
            let command = model::one_line(&model::start_of(&row.command, ROW_CHARS));
            let folder = model::folder_shown(row.latest.cwd.as_deref(), state.home.as_deref());
            let ago = model::ago(now, row.latest.started_at);
            let exit = row.latest.exit_code.map_or_else(|| "-".to_owned(), |code| code.to_string());
            let mut detail = format!("{exit} \u{b7} {folder} \u{b7} {ago}");
            if row.count > 1 {
                detail.push_str(&format!(" \u{b7} \u{d7}{}", row.count));
            }
            if let Some(agent) = &row.agent {
                detail.push_str(&format!(" \u{b7} {}", model::shown_text(agent)));
            }
            let server = elsewhere(&row.latest).then(|| model::server_shown(&row.latest.instance));
            if let Some(server) = &server {
                detail.push_str(&format!(" \u{b7} on {server}"));
            }
            let this = cx.entity();
            let control = Control::new(Kind::MenuItem, FIRST_ROW_ID + index as u32, command.clone())
                .group(ROWS)
                .keys(detail)
                .checked(index == selected)
                .on_click(move |_, cx| {
                    this.update(cx, |this, cx| {
                        this.history.selected = index;
                        this.history.asking = None;
                        this.history.touched += 1;
                        cx.notify();
                    });
                });
            let mut fields = Map::new();
            fields.insert("command".into(), json!(command));
            fields.insert("exit".into(), json!(row.latest.exit_code));
            fields.insert("folder".into(), json!(folder));
            fields.insert("ago".into(), json!(ago));
            fields.insert("times".into(), json!(row.count));
            fields.insert("agent".into(), json!(row.agent));
            fields.insert("server".into(), json!(server));
            fields.insert("selected".into(), json!(index == selected));
            let taker = cx.entity();
            let row_radius = t::radius(t::RADIUS_ROW, window.scale_factor());
            let mut line = div()
                .relative()
                .rounded(px(t::painted(row_radius, t::RADIUS_ROW)))
                .child(self.kit.record().surface("history-panel", row_radius))
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    if event.click_count >= 2 {
                        taker.update(cx, |this, cx| {
                            this.history.selected = index;
                            this.history_take(false, window, cx);
                            cx.notify();
                        });
                    }
                })
                .child(self.kit.build(SCREEN, control, window, cx))
                .child(record.landmark_with_fields("history-row", index as u32, fields));
            if index == selected {
                line = line.bg(paint(colors.accent, 1.0));
            }
            column = column.child(line);
        }
        let state = &self.history;
        let scope = state.scope.unwrap_or_default();
        let empty = (state.loaded && listing.rows.is_empty())
            .then(|| model::empty_text(scope, self.history_matches_elsewhere()));
        let detail = if let Some(count) = state.asking {
            let everywhere = listing.rows.get(selected).is_some_and(|row| {
                model::ran_elsewhere(&state.runs, &row.command, &own)
                    && !record.faults().is("history-server-delete-silent")
            });
            model::delete_question(count, everywhere)
        } else if let Some(message) = &state.message {
            message.clone()
        } else if let Some(row) = listing.rows.get(selected) {
            let mut last = format!(
                "Last run {} ago in {}",
                model::ago(now, row.latest.started_at),
                model::folder_shown(row.latest.cwd.as_deref(), state.home.as_deref())
            );
            if let Some(code) = row.latest.exit_code {
                last.push_str(&format!(" \u{b7} exit {code}"));
            }
            if elsewhere(&row.latest) {
                last.push_str(&format!(" \u{b7} on {}", model::one_line(&row.latest.instance)));
            }
            format!("{}\n{last}", model::shown_text(&model::start_of(&row.command, PREVIEW_CHARS)))
        } else {
            empty.clone().unwrap_or_default()
        };
        let mut footer = format!("{} found", listing.rows.len());
        if listing.hidden_secrets > 0 {
            footer.push_str(&format!(" \u{b7} {} with hidden secrets not listed", listing.hidden_secrets));
        }
        let text_block = |text: String, ink| {
            div()
                .w_full()
                .min_w_0()
                .whitespace_normal()
                .text_size(px(t::TEXT_UI))
                .text_color(paint(ink, 1.0))
                .child(text)
        };
        column = column.child(text_block(detail.clone(), colors.muted_foreground));
        let query = state.query.clone();
        let (field_shown, ink) = if query.is_empty() {
            (FIELD_LABEL.to_owned(), colors.muted_foreground)
        } else {
            (model::shown_text(&query), colors.foreground)
        };
        let line = div()
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(t::TEXT_UI))
            .text_color(paint(ink, 1.0))
            .child(field_shown);
        let field = Control::new(Kind::Field, FIELD_ID, FIELD_LABEL)
            .icon(Icon::Search)
            .field_text(query.clone())
            .content(line);
        column = column.child(self.kit.build(SCREEN, field, window, cx));
        let state = &self.history;
        let mut status = format!("{} \u{b7} {footer}", scope.label());
        if state.hide_failed {
            status.push_str(" \u{b7} last run succeeded");
        }
        if state.agents.unwrap_or(false) {
            status.push_str(" \u{b7} agents included");
        }
        if self.history_filters_server() {
            status.push_str(" \u{b7} this server only");
        }
        column = column.child(text_block(status.clone(), colors.muted_foreground));
        if let Some(note) = &state.note {
            column = column.child(text_block(note.clone(), colors.muted_foreground));
        }
        let (keys_line, keys) = self.history_keys();
        column = column.child(keys_line);
        let mut fields = Map::new();
        fields.insert("query".into(), json!(query));
        fields.insert("scope".into(), json!(scope.label()));
        fields.insert("footer".into(), json!(footer));
        fields.insert("detail".into(), json!(detail));
        fields.insert("empty".into(), empty.map_or(Value::Null, Value::from));
        fields.insert("note".into(), state.note.clone().map_or(Value::Null, Value::from));
        fields.insert("loaded".into(), json!(state.loaded));
        fields.insert("title".into(), json!(TITLE));
        fields.insert("status".into(), json!(status));
        fields.insert("keys".into(), json!(keys));
        fields.insert("hide_failed".into(), json!(state.hide_failed));
        fields.insert("agents".into(), json!(state.agents.unwrap_or(false)));
        fields.insert("servers".into(), json!(state.several));
        fields.insert("this_server".into(), json!(self.history_filters_server()));
        column = column.child(record.landmark_with_fields("history-panel", 0, fields));
        for index in std::mem::take(&mut self.history.recorded) {
            if !shown.contains(&index) {
                record.landmark_absent("history-row", index as u32);
            }
        }
        self.history.recorded = shown;
        self.history.drawn = true;
        let keys = cx.entity();
        let closer = cx.entity();
        let card = self.popover.element(
            &self.kit,
            &colors,
            column.into_any_element(),
            move |event, window, cx: &mut App| {
                keys.update(cx, |this, cx| {
                    if this.popover.takes_typing(&this.kit, FIELD_ID, window) {
                        this.history_typed(event, window, cx);
                        cx.stop_propagation();
                        cx.notify();
                    }
                });
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )?;
        let backdrop = cx.entity();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    backdrop.update(cx, |this, cx| this.close_popover(window, cx));
                })
                .child(card)
                .into_any_element(),
        )
    }
}

/// The planted fault `history-reads-on-draw-thread`'s read: as slow as a large file on a slow disk, so a read on the
/// drawing thread holds up every frame and key by a fixed 600 ms whatever the list's size.
fn slow_read(ask: &Ask) -> Read {
    std::thread::sleep(std::time::Duration::from_millis(600));
    read_list(ask)
}

/// The panel's list, read off the drawing thread: this window's commands from the server's memory, and, while history
/// is saved, the saved runs, merged so a run in both counts once (the planted fault `history-counts-twice` counts it
/// twice). The repository of every folder is looked up here too.
fn read_list(ask: &Ask) -> Read {
    // The planted fault `remote-history-local-list` reads this computer's file in a remote window too.
    if let Some(host) = &ask.host
        && !ask.faults.is("remote-history-local-list")
    {
        return read_host(ask, host);
    }
    // A connection of its own: the window's shared one can be held for up to a second by a long wait for changes.
    let lane = ask.client.fork_owner().unwrap_or_else(|_| ask.client.clone());
    let (window, saving) = window_runs(&lane, &ask.tabs).unwrap_or((Vec::new(), true));
    let (saved, note) = if !saving {
        (Vec::new(), Some(NOT_SAVED.to_owned()))
    } else {
        match local_runs() {
            Ok(saved) => (saved, None),
            Err(why) => (
                Vec::new(),
                Some(format!("Saved history could not be read: {why}. Showing this window's commands.")),
            ),
        }
    };
    let runs = model::merge(saved, window, ask.faults.history_counts_twice());
    let repositories = local_repositories(&folders_of(&runs));
    Read { runs, repositories, note, place: None }
}

/// The list of a remote window: the host's saved runs, read by its server, never this computer's file. When the host
/// cannot give them the note says why, and only what this window's panes ran is listed.
fn read_host(ask: &Ask, host: &str) -> Read {
    let mut read = Read { runs: Vec::new(), repositories: HashMap::new(), note: None, place: Some(Place::default()) };
    if let Err(why) = read_from_host(ask, &mut read) {
        let silent = match why {
            Missing::Older => ask.faults.is("remote-history-old-silent"),
            Missing::Lost => ask.faults.is("remote-history-lost-silent"),
            Missing::Said(_) => false,
        };
        read.note = (!silent).then(|| why.note(host));
        // The planted fault `remote-history-lost-local` falls back to this computer's file.
        if matches!(why, Missing::Lost) && ask.faults.is("remote-history-lost-local") {
            read.runs = local_runs().unwrap_or_default();
        }
    }
    read
}

/// Fills `read` from the host's server; what it holds when an answer is missing is this window's own. The host decides
/// what it sends, so the list has a limit in size and in time, and the note says when it was cut there. The planted
/// fault `remote-history-endless` takes all the host sends, and `remote-history-reads-on` goes on after the panel closed.
fn read_from_host(ask: &Ask, read: &mut Read) -> Result<(), Missing> {
    let host = ask.host.as_deref().unwrap_or_default();
    let endless = ask.faults.is("remote-history-endless");
    let started = Instant::now();
    let late = || !endless && started.elapsed() >= HOST_TIME;
    let stopped = || ask.stopped.load(Ordering::Acquire) && !ask.faults.is("remote-history-reads-on");
    let mut budget = HostBudget::default();
    let lane = ask.client.fork_owner().map_err(|_| Missing::Lost)?;
    let mut place = Place {
        folder: ask.pane.as_deref().and_then(|pane| folder_of(&lane, pane)).filter(|path| path.len() <= HOST_FOLDER),
        ..Place::default()
    };
    let (sent, saving) = window_runs(&lane, &ask.tabs)?;
    let mut window = Vec::new();
    let mut whole = budget.take(sent, &mut window);
    read.runs = window.clone();
    read.place = Some(Place { folder: place.folder.clone(), ..Place::default() });
    if saving {
        let mut saved = Vec::new();
        let mut before = Value::Null;
        loop {
            let reply = request_log::exchange(&lane, 3, "history_saved", &json!({"before": before}))?;
            let page = runs_in(&reply);
            let last = reply["next"].is_null() || reply["next"] == before;
            // A page with a next one always holds a run, so an empty one would go on for ever.
            let empty = page.is_empty();
            if endless {
                saved.extend(page);
            } else {
                let fits = budget.take(page, &mut saved);
                whole &= fits && (last || !empty);
            }
            if last || !endless && (!whole || empty) || stopped() {
                break;
            }
            if late() {
                whole = false;
                break;
            }
            before = reply["next"].clone();
        }
        if !whole {
            read.note = Some(format!("Only the newest {} commands saved on {host} are listed.", saved.len()));
        }
        // The pages came newest first.
        saved.reverse();
        read.runs = model::merge(saved, window, ask.faults.history_counts_twice());
    } else {
        read.note = Some(NOT_SAVED.to_owned());
    }
    let mut folders = folders_of(&read.runs);
    folders.extend(place.folder.clone());
    if ask.faults.is("remote-history-local-repository") {
        read.repositories = local_repositories(&folders);
    }
    let folders: Vec<String> = folders.into_iter().collect();
    for some in folders.chunks(FOLDERS_ASKED) {
        if stopped() {
            break;
        }
        if late() {
            let missed = format!("{host} was slow to answer, so This repository may leave out commands.");
            read.note.get_or_insert(missed);
            break;
        }
        let reply = request_log::exchange(&lane, 3, "history_folders", &json!({"folders": some}))?;
        place.home = reply["home"].as_str().filter(|path| path.len() <= HOST_FOLDER).map(str::to_owned);
        if !ask.faults.is("remote-history-local-repository") {
            // Only what was asked for is kept.
            for folder in some {
                let main = reply["repositories"][folder].as_str().filter(|path| path.len() <= HOST_FOLDER);
                read.repositories.insert(folder.clone(), main.map(str::to_owned));
            }
        }
    }
    place.repository = place.folder.as_ref().and_then(|folder| read.repositories.get(folder).cloned().flatten());
    read.place = Some(place);
    Ok(())
}

/// The commands that finished in `tabs` while the server ran, and whether it saves history.
fn window_runs(lane: &boltty_api::Client, tabs: &[String]) -> Result<(Vec<SavedRun>, bool), CoreError> {
    let reply = request_log::exchange(lane, 3, "history_runs", &json!({"tab_ids": tabs}))?;
    Ok((runs_in(&reply), reply["saving"].as_bool().unwrap_or(true)))
}

/// The runs of a history reply, in its order.
fn runs_in(reply: &Value) -> Vec<SavedRun> {
    reply["runs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|run| {
            Some(SavedRun {
                command: run["command"].as_str()?.to_owned(),
                cwd: run["cwd"].as_str().map(str::to_owned),
                actor: run["actor"].as_str().unwrap_or("you").to_owned(),
                started_at: run["started_at"].as_i64().unwrap_or(0),
                exit_code: run["exit_code"].as_i64().and_then(|code| i32::try_from(code).ok()),
                masked: run["masked"].as_bool().unwrap_or(true),
                instance: run["instance"].as_str().unwrap_or("main").to_owned(),
            })
        })
        .collect()
}

/// This computer's saved runs. Only for a window on this computer's server.
fn local_runs() -> Result<Vec<SavedRun>, String> {
    boltty_core::platform::history_path().map_or(Ok(Vec::new()), |path| history::saved_runs(&path, READ_WAIT))
}

fn folders_of(runs: &[SavedRun]) -> HashSet<String> {
    runs.iter().filter_map(|run| run.cwd.clone()).collect()
}

fn local_repositories(folders: &HashSet<String>) -> HashMap<String, Option<String>> {
    folders.iter().map(|folder| (folder.clone(), model::repository_of(folder))).collect()
}

fn local_place(folder: Option<String>) -> Place {
    Place {
        repository: folder.as_deref().and_then(model::repository_of),
        folder,
        home: boltty_core::platform::home_dir().map(|home| home.display().to_string()),
    }
}

/// The folder pane `pane` is in, as the server says it.
fn folder_of(client: &boltty_api::Client, pane: &str) -> Option<String> {
    let reply = request_log::exchange(client, 3, "terminal_cwd", &json!({"tab_id": pane})).ok()?;
    reply["cwd"].as_str().map(str::to_owned)
}
