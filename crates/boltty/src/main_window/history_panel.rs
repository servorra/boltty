//! The history panel (Ctrl+R in the input's Shell mode, or the palette's "Search history"): a search over the commands
//! run before, newest at the bottom beside the field, as mockups/history-panel.html draws it.
//!
//! The list comes from the saved history file and from the session server's memory of this window's commands, both
//! masked by the server and read on a background thread, never while drawing. Each command shows once with its
//! latest run; commands that held a secret are only counted. Enter puts the chosen command in the input (one undo
//! step), Ctrl+Enter also runs it; control characters other than tab and newline never reach the input. Alt+S moves
//! the scope (Everywhere, This folder, This repository), Alt+F hides commands whose last run failed and Alt+A adds the
//! commands agents ran; all three are kept while the window is open. Shift+Delete twice deletes every saved run of
//! the chosen command, its text overwritten in the file.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use boltty_core::history::{self, DeleteHow, SavedRun, Store};
use boltty_state::{
    history_panel::{self as model, Listing, ListFaults, Query, Scope},
    keys::Key,
};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Styled, Window, div, point, px,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    popover::{Opener, Placement},
    request_log, tokens as t,
};

/// The panel's screen name in the control record.
pub(super) const SCREEN: &str = "history-panel";
const FIELD_ID: u32 = 1;
const FIRST_ROW_ID: u32 = 10;
const ROWS: Group = Group::vertical("history-rows");
const FIELD_LABEL: &str = "Search history";
/// How many matches the panel draws; the selection moves the window of drawn rows.
const SHOWN_ROWS: usize = 12;
/// How long a read of the history file waits for another process's lock before it gives up.
const READ_WAIT: Duration = Duration::from_secs(2);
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
    /// The selected row: 0 is the newest match, beside the field.
    selected: usize,
    /// The delete question is up, for this many saved runs.
    asking: Option<usize>,
    /// What the last delete said, when it was refused.
    message: Option<String>,
    /// Ctrl+A selected the whole search: the next typed text or Backspace replaces it.
    all_selected: bool,
    cached: Option<(CacheKey, Rc<Listing>)>,
    /// The rows recorded in the last frame the panel drew, so a later frame writes those it no longer draws absent.
    recorded: Vec<usize>,
    drawn: bool,
}

type CacheKey = (u64, String, Scope, bool, bool);

/// What a background read found.
struct Read {
    runs: Vec<SavedRun>,
    repositories: HashMap<String, Option<String>>,
    note: Option<String>,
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
        let folder = request_log::exchange(&self.client, 3, "terminal_cwd", &json!({"tab_id": pane}))
            .ok()
            .and_then(|reply| reply["cwd"].as_str().map(str::to_owned));
        state.repository = folder.as_deref().and_then(model::repository_of);
        state.folder = folder;
        state.home = boltty_core::platform::home_dir().map(|home| home.display().to_string());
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
        let client = self.client.clone();
        let tabs: Vec<String> = self.panes.keys().cloned().collect();
        let twice = self.kit.record().faults().history_counts_twice();
        if self.kit.record().faults().history_reads_on_draw_thread() {
            let read = slow_read(&client, &tabs, twice);
            self.history_loaded(generation, read);
            return;
        }
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { read_list(&client, &tabs, twice) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.history_loaded(generation, read);
                cx.notify();
            });
        })
        .detach();
    }

    fn history_loaded(&mut self, generation: u64, read: Read) {
        let state = &mut self.history;
        if generation != state.generation {
            return;
        }
        state.runs = Arc::new(read.runs);
        state.repositories = Arc::new(read.repositories);
        state.note = read.note;
        state.loaded = true;
        state.cached = None;
    }

    /// The list for the panel's search, scope and switches, worked out once per change.
    fn history_listing(&mut self) -> Rc<Listing> {
        if self.kit.record().faults().history_reads_on_draw_thread() && self.history.loaded {
            // The planted fault reads and rebuilds the whole list on the drawing thread every time it is asked for,
            // which is every frame and every key while the panel is open.
            let tabs: Vec<String> = self.panes.keys().cloned().collect();
            let twice = self.kit.record().faults().history_counts_twice();
            let read = slow_read(&self.client, &tabs, twice);
            self.history_loaded(self.history.generation, read);
        }
        let state = &self.history;
        let scope = state.scope.unwrap_or_default();
        let agents = state.agents.unwrap_or(false);
        let key: CacheKey = (state.generation, state.query.clone(), scope, state.hide_failed, agents);
        if let Some((cached, listing)) = &state.cached
            && *cached == key
        {
            return listing.clone();
        }
        let faults = self.kit.record().faults();
        let query = Query {
            text: state.query.clone(),
            scope,
            hide_failed: state.hide_failed,
            agents,
            folder: state.folder.clone(),
            repository: state.repository.clone(),
            faults: ListFaults {
                lists_secrets: faults.history_lists_secrets(),
                hides_by_stars: faults.history_hides_by_stars(),
                ranks_matches: faults.history_ranks_matches(),
            },
        };
        let repositories = state.repositories.clone();
        let listing = Rc::new(model::list(&state.runs, &query, &|folder| {
            repositories.get(folder).cloned().flatten()
        }));
        self.history.cached = Some((key, listing.clone()));
        listing
    }

    /// Every key while the panel has the keyboard is the panel's: none reaches the shell or the window.
    fn history_typed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chord) = chord_of(&event.keystroke) else {
            // A key the window has no chord for (the space bar among them) types what it types.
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
                let state = &mut self.history;
                state.scope = Some(state.scope.unwrap_or_default().next(state.repository.is_some()));
                state.selected = 0;
            }
            Key::Char('f') if alt && !ctrl => {
                self.history.hide_failed = !self.history.hide_failed;
                self.history.selected = 0;
            }
            Key::Char('a') if alt && !ctrl => {
                let agents = self.history.agents.unwrap_or(false);
                self.history.agents = Some(!agents);
                self.history.selected = 0;
            }
            Key::Char('a') if ctrl && !alt => self.history.all_selected = true,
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

    /// Writes the panel's landmarks absent in a frame where it is not drawn, once after it closes.
    pub(super) fn history_panel_frame(&mut self) {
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

    /// The panel: rows (oldest at the top, the newest beside the field), the line under the list, the field and the
    /// footer, over a backdrop that closes it on a press outside.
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
        let first = selected.saturating_sub(SHOWN_ROWS - 1);
        let shown: Vec<usize> = (first..listing.rows.len()).take(SHOWN_ROWS).collect();
        let mut column = div()
            .relative()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH * 2.0))
            .p(px(t::POPOVER_PADDING))
            .gap(px(t::SPACE_4))
            .text_size(px(t::TEXT_UI));
        // Drawn bottom up: the newest match last, beside the field.
        for &index in shown.iter().rev() {
            let row = &listing.rows[index];
            let command = model::one_line(&row.command);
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
            let this = cx.entity();
            let control = Control::new(Kind::MenuItem, FIRST_ROW_ID + index as u32, command.clone())
                .group(ROWS)
                .keys(detail)
                .checked(index == selected)
                .on_click(move |_, cx| {
                    this.update(cx, |this, cx| {
                        this.history.selected = index;
                        this.history.asking = None;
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
        let empty = (state.loaded && listing.rows.is_empty()).then(|| match scope {
            Scope::Everywhere => "No command matches\nErase a word to see more.".to_owned(),
            Scope::Folder => "No command matches in this folder.\nAlt+S searches more widely.".to_owned(),
            Scope::Repository => "No command matches in this repository.\nAlt+S searches more widely.".to_owned(),
        });
        let detail = if let Some(count) = state.asking {
            if count == 1 {
                "Delete the 1 saved run of this command? Shift+Delete again deletes; any other key keeps it.".to_owned()
            } else {
                format!(
                    "Delete all {count} saved runs of this command? Shift+Delete again deletes; any other key keeps them."
                )
            }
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
            format!("{}\n{last}", model::shown_text(&row.command))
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
        column = column.child(text_block(status, colors.muted_foreground));
        if let Some(note) = &state.note {
            column = column.child(text_block(note.clone(), colors.muted_foreground));
        }
        let mut fields = Map::new();
        fields.insert("query".into(), json!(query));
        fields.insert("scope".into(), json!(scope.label()));
        fields.insert("footer".into(), json!(footer));
        fields.insert("detail".into(), json!(detail));
        fields.insert("empty".into(), empty.map_or(Value::Null, Value::from));
        fields.insert("note".into(), state.note.clone().map_or(Value::Null, Value::from));
        fields.insert("loaded".into(), json!(state.loaded));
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
                    if this.popover.holds_keyboard(window) {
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

/// The panel's list, read off the drawing thread: this window's commands from the server's memory (`tabs` are its
/// panes), and, while history is saved, the history file's runs, merged so a run in both counts once (`twice`: the
/// planted fault `history-counts-twice` counts it twice). The repository of every folder is looked up here too.
/// The planted fault `history-reads-on-draw-thread`'s read: as slow as a large file on a slow disk, so a read on the
/// drawing thread holds up every frame and key by a fixed 600 ms whatever the list's size.
fn slow_read(client: &boltty_api::Client, tabs: &[String], twice: bool) -> Read {
    std::thread::sleep(std::time::Duration::from_millis(600));
    read_list(client, tabs, twice)
}

fn read_list(client: &boltty_api::Client, tabs: &[String], twice: bool) -> Read {
    // A connection of its own: the window's shared one can be held for up to a second by a long wait for changes.
    let lane = client.fork_owner().unwrap_or_else(|_| client.clone());
    let reply = request_log::exchange(&lane, 3, "history_runs", &json!({"tab_ids": tabs})).unwrap_or(Value::Null);
    let saving = reply["saving"].as_bool().unwrap_or(true);
    let window: Vec<SavedRun> = reply["runs"]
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
        .collect();
    let (saved, note) = if !saving {
        (Vec::new(), Some(NOT_SAVED.to_owned()))
    } else {
        let path: Option<PathBuf> = boltty_core::platform::history_path();
        match path.map_or(Ok(Vec::new()), |path| history::saved_runs(&path, READ_WAIT)) {
            Ok(saved) => (saved, None),
            Err(error) => (
                Vec::new(),
                Some(format!("Saved history could not be read: {error}. Showing this window's commands.")),
            ),
        }
    };
    let runs = model::merge(saved, window, twice);
    let folders: HashSet<&str> = runs.iter().filter_map(|run| run.cwd.as_deref()).collect();
    let repositories = folders
        .into_iter()
        .map(|folder| (folder.to_owned(), model::repository_of(folder)))
        .collect();
    Read { runs, repositories, note }
}
