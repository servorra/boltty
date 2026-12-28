//! The pane's compose box (docs/terminal.md, "Compose box"): its draft, kept in this window's memory only, the
//! keys it takes while it has the keyboard, spelling, and Ctrl+Enter, which does what
//! `boltty_state::compose_box::plan` says for the program the box is over. The main window draws the box from
//! [`ComposeShown`] in place of the command input, so the terminal gets shorter while it is open.
//!
//! What the box knows of the pane is asked for again at every Ctrl+Enter (the server's `input_state` and its open
//! questions), and every [`POLL`] while the box is open, so its button and note follow the program; a first
//! Ctrl+Enter after the program changed only says what changed.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use crate::spelling::{Misspelling, Spellchecker};
use boltty_state::{
    compose_box::{self, Action, Draft, Facts, Kind, Place, Plan, Program},
    config::AgentTool,
    pane_input::Target,
};
use gpui::{ClipboardItem, Context, Keystroke, Task, Window};
use serde_json::{Value, json};

use super::TerminalPane;
use crate::{
    main_window::chord_of,
    text_field::{Snapshot, TextField, Told},
};

/// How often an open box asks again what its pane runs.
const POLL: Duration = Duration::from_millis(400);
/// Text rows a box opens with.
pub const OPEN_ROWS: usize = 8;
/// The box's own heights in logical px, as in the mockup: its header, footer and spelling bar, the text's padding
/// (2 above, 8 below), the border and the margin under it.
pub const HEAD: f32 = 32.0;
pub const FOOT: f32 = 36.0;
pub const SPELL_BAR: f32 = 32.0;
pub const BODY_PAD_TOP: f32 = 2.0;
pub const BODY_PAD_BOTTOM: f32 = 8.0;
pub const BODY_PAD_X: f32 = 12.0;
pub const MARGIN: f32 = 8.0;
/// Terminal rows a pane keeps under a box.
const KEEP_ROWS: f32 = 3.0;
/// A tab is drawn to the next multiple of this many columns.
const TAB: usize = 4;

/// The window's compose settings and spelling, shared by its panes.
#[derive(Clone)]
pub struct SharedCompose {
    inner: Rc<RefCell<Settings>>,
    speller: Rc<RefCell<Speller>>,
    /// Bumped whenever the word list or the dictionary changes, so each pane checks its text again.
    generation: Rc<Cell<u64>>,
}

/// The config's compose keys and its agent list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub spell_check: bool,
    pub dictionary: String,
    pub folder: PathBuf,
    pub send_enter: bool,
    /// compose-words.txt beside the config file.
    pub words: Option<PathBuf>,
    pub agents: Vec<AgentTool>,
}

enum Speller {
    /// Not loaded yet (loading reads the dictionary, which is done once, when a box first needs it).
    Unloaded,
    /// Boxed: a loaded dictionary is far larger than the other states.
    Ready(Box<Spellchecker>),
    /// Spelling cannot run: the bar's text, which says why and how to fix it.
    Off(String),
}

impl SharedCompose {
    pub fn new(settings: Settings) -> Self {
        Self {
            inner: Rc::new(RefCell::new(settings)),
            speller: Rc::new(RefCell::new(Speller::Unloaded)),
            generation: Rc::new(Cell::new(0)),
        }
    }

    /// The config changed: a new dictionary or folder loads again at the next check.
    pub fn configure(&self, settings: Settings) {
        let mut inner = self.inner.borrow_mut();
        if inner.dictionary != settings.dictionary
            || inner.folder != settings.folder
            || inner.words != settings.words
        {
            *self.speller.borrow_mut() = Speller::Unloaded;
            self.generation.set(self.generation.get() + 1);
        }
        *inner = settings;
    }

    fn settings(&self) -> Settings {
        self.inner.borrow().clone()
    }

    /// Loads the dictionary if it is not yet; the planted `compose-claims-checked` hides why it cannot run.
    fn load(&self) {
        if !matches!(*self.speller.borrow(), Speller::Unloaded) {
            return;
        }
        let settings = self.settings();
        let (aff, dic) = (
            settings.folder.join(format!("{}.aff", settings.dictionary)),
            settings.folder.join(format!("{}.dic", settings.dictionary)),
        );
        let folder = settings.folder.display();
        let language = &settings.dictionary;
        let loaded = if !aff.exists() || !dic.exists() {
            Speller::Off(format!(
                "Spelling is off: no {language} dictionary in {folder}. Install hunspell-{}, or choose another folder.",
                language.to_lowercase()
            ))
        } else {
            match Spellchecker::load(&settings.folder, language, settings.words.clone()) {
                Ok(checker) => Speller::Ready(Box::new(checker)),
                Err(error) => Speller::Off(format!(
                    "Spelling is off: the {language} dictionary in {folder} cannot be read ({error}). Choose another \
                     folder, or install the dictionary again."
                )),
            }
        };
        *self.speller.borrow_mut() = loaded;
    }
}

/// The compose settings the config gives.
pub fn compose_settings(config: &boltty_state::config::Config) -> Settings {
    Settings {
        spell_check: config.compose_spell_check,
        dictionary: config.compose_dictionary.clone(),
        folder: config.compose_dictionary_dir.clone(),
        send_enter: config.compose_send_enter,
        words: config.compose_words.clone(),
        agents: config.agents.clone(),
    }
}

/// The suggestion list (F7 or a right click on a marked word): the word it is for, its corrections and the row the
/// keyboard is on; the last row is 'Add "word"'.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestions {
    pub word: Misspelling,
    pub words: Vec<String>,
    pub selected: usize,
}

/// One pane's box.
#[derive(Default)]
pub struct ComposeState {
    draft: Draft,
    open: bool,
    /// The box has the keyboard (while the pane has it): a click in the terminal gives it to the program.
    keyboard: bool,
    /// What the box shows now, from the last look at the pane.
    plan: Option<Plan>,
    /// The program the box last told the user about: when it opened, or when a Ctrl+Enter said it changed.
    seen: Option<Place>,
    /// A note that stays until the next edit or send (a refused insert, a held send, a change).
    note: Option<String>,
    marks: Vec<Misspelling>,
    /// The text and spelling generation the marks are for.
    marked_for: Option<(String, u64)>,
    suggestions: Option<Suggestions>,
    /// Text rows the user dragged the box to.
    rows: Option<usize>,
    /// The first visual row shown.
    top: Cell<usize>,
    /// The find field (Ctrl+F) while it is open: it takes the typed keys, and the draft keeps its text and carets.
    find: Option<Find>,
    /// The pane's height in logical px, measured by the window each frame.
    pane_height: Rc<Cell<f32>>,
    /// The text area's bounds in logical px (x, y, width, height), measured by the window each frame.
    text_bounds: Rc<Cell<Option<[f32; 4]>>>,
    poll: Option<Task<()>>,
}

/// The box's find field: what it looks for and which match is current (from 1, 0 while there is none).
#[derive(Debug, Default)]
struct Find {
    query: TextField,
    current: usize,
}

/// The find field as drawn and recorded: its text, how many matches, the current one (from 1, 0 for none).
#[derive(Clone, Debug, PartialEq)]
pub struct FindShown {
    pub(crate) query: Snapshot,
    pub matches: usize,
    pub current: usize,
}

/// The box as the window draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct ComposeShown {
    pub to: String,
    pub button: &'static str,
    pub enabled: bool,
    pub note: String,
    /// The note says why sending is held.
    pub held: bool,
    pub hint: &'static str,
    /// The spelling bar's text: "N misspelled", or why spelling is off; None without a bar.
    pub spell: Option<String>,
    /// Spelling is off: the bar has a Settings button.
    pub spell_off: bool,
    pub text: String,
    pub keyboard: bool,
    /// The visual rows shown: their text with tabs drawn as spaces.
    pub rows: Vec<String>,
    pub shown_rows: usize,
    /// The first visual row shown, and the draft's visual rows at the box's width (the whole draft, not only those
    /// shown).
    pub top: usize,
    pub wrapped_rows: usize,
    /// Each caret's shown row and column, those in view.
    pub carets: Vec<(usize, usize)>,
    /// How many carets the draft has, each caret's selected text in text order, and the first caret's line and
    /// column (from 1).
    pub cursors: usize,
    pub selected: Vec<String>,
    pub first_caret: (usize, usize),
    /// Selected cells: shown row, first column, column after the last.
    pub selection: Vec<(usize, usize, usize)>,
    /// The find field while it is open, and its matches in view: shown row, first column, column after the last,
    /// and whether it is the current match.
    pub find: Option<FindShown>,
    pub found: Vec<(usize, usize, usize, bool)>,
    /// Marked words in view: the word, its shown row and its columns (the first piece of a wrapped word).
    pub marks: Vec<(String, usize, usize, usize)>,
    /// Words were marked at all (the Suggest and Add word buttons work).
    pub any_marks: bool,
    pub suggestions: Option<(Vec<String>, usize)>,
    /// Where the suggestion list opens: the word's shown row and column.
    pub suggest_at: (usize, usize),
}

/// The text broken into visual rows `cols` cells wide: each row's byte range, without its newline.
fn wrap(text: &str, cols: usize) -> Vec<(usize, usize)> {
    let cols = cols.max(4);
    let mut rows = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let mut row_start = start;
        let mut cell = 0;
        for (index, ch) in line.char_indices() {
            let width = if ch == '\t' { TAB - cell % TAB } else { 1 };
            if cell + width > cols && cell > 0 {
                rows.push((row_start, start + index));
                row_start = start + index;
                cell = 0;
            }
            cell += if ch == '\t' { TAB - cell % TAB } else { 1 };
        }
        rows.push((row_start, start + line.len()));
        start += line.len() + 1;
    }
    rows
}

/// The cell column of byte `at` within `row` of `text`.
fn column(text: &str, row: (usize, usize), at: usize) -> usize {
    let mut cell = 0;
    for (index, ch) in text[row.0..row.1].char_indices() {
        if row.0 + index >= at {
            break;
        }
        cell += if ch == '\t' { TAB - cell % TAB } else { 1 };
    }
    cell
}

/// The byte in `row` at cell column `col` (past the end goes to the row's end).
fn byte_at(text: &str, row: (usize, usize), col: usize) -> usize {
    let mut cell = 0;
    for (index, ch) in text[row.0..row.1].char_indices() {
        let width = if ch == '\t' { TAB - cell % TAB } else { 1 };
        if col < cell + width.div_ceil(2).max(1) {
            return row.0 + index;
        }
        cell += width;
    }
    row.1
}

/// A row's text as drawn: tabs as spaces to the next stop.
fn drawn(text: &str, row: (usize, usize)) -> String {
    let mut out = String::new();
    let mut cell = 0;
    for ch in text[row.0..row.1].chars() {
        if ch == '\t' {
            let width = TAB - cell % TAB;
            out.extend(std::iter::repeat_n(' ', width));
            cell += width;
        } else {
            out.push(ch);
            cell += 1;
        }
    }
    out
}

/// The visual row holding byte `at`: the last row starting at or before it.
fn row_of(rows: &[(usize, usize)], at: usize) -> usize {
    rows.iter().rposition(|row| row.0 <= at).unwrap_or(0)
}

impl ComposeState {
    pub fn pane_height(&self) -> Rc<Cell<f32>> {
        self.pane_height.clone()
    }

    /// The box is open and keeps the keyboard flag (the pane may not have the keyboard itself).
    pub(super) fn has_keys_flag(&self) -> bool {
        self.open && self.keyboard
    }
}

impl TerminalPane {
    /// Whether the box is open and has the keyboard (the pane itself has it).
    pub(crate) fn compose_has_keys(&self, window: &Window) -> bool {
        self.compose.open && self.compose.keyboard && self.focus.is_focused(window)
    }

    /// The box is open over this pane.
    pub fn compose_open(&self) -> bool {
        self.compose.open
    }

    /// The pane's height cell the window writes each frame.
    pub fn compose_pane_height(&self) -> Rc<Cell<f32>> {
        self.compose.pane_height()
    }

    /// The text area's bounds cell the window writes each frame.
    pub fn compose_text_bounds(&self) -> Rc<Cell<Option<[f32; 4]>>> {
        self.compose.text_bounds.clone()
    }

    /// The closed box's draft, for the strip's "Compose · draft" and the input's chip: None while open or empty.
    pub fn compose_chip(&self) -> Option<String> {
        (!self.compose.open)
            .then(|| compose_box::chip(&self.compose.draft))
            .flatten()
    }

    /// What would be lost of the compose box if the pane or the window went: the draft's line count and its first
    /// line with text. None for a draft of nothing but blanks, and while the box is open over a shell's prompt,
    /// whose text is the input's own.
    pub fn compose_unsent(&self) -> Option<(usize, String)> {
        let faults = self.record.faults();
        // The planted fault `empty-draft-asks` counts a box that was opened and holds nothing.
        let empty =
            (faults.empty_draft_asks() && self.compose.seen.is_some()).then(|| (0, String::new()));
        let shell = self.compose.open
            && self
                .compose
                .plan
                .as_ref()
                .is_some_and(|plan| plan.place.kind == Kind::Shell);
        if shell {
            return empty;
        }
        let draft = &self.compose.draft;
        draft
            .text()
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(|first| (draft.lines(), first.to_owned()))
            .or(empty)
    }

    /// What was typed in the pane and not sent: the command input's text and the compose box's. Over a shell's prompt an
    /// open box holds the input's own text, so it counts as the input's.
    pub fn unsent_texts(&self) -> (String, String) {
        let draft = self.compose.draft.text().to_owned();
        let shell = self.compose.plan.as_ref().is_some_and(|plan| plan.place.kind == Kind::Shell);
        if self.compose.open && shell && self.input.is_some() {
            return (draft, String::new());
        }
        let input = self.input.as_ref().map(|input| input.model.text().to_owned()).unwrap_or_default();
        (input, draft)
    }

    /// Puts back what [`Self::unsent_texts`] gave in another window. Nothing is sent, and the box stays closed with its
    /// text waiting in it.
    pub fn resume_texts(&mut self, input: &str, compose: &str, cx: &mut Context<Self>) {
        if !input.is_empty()
            && let Some(line) = self.input.as_mut()
        {
            line.model.replace_text(input);
        }
        if !compose.is_empty() {
            self.compose.draft.set_text(compose);
            self.compose_saved();
        }
        cx.notify();
    }

    /// The text rows that fit: the box opens [`OPEN_ROWS`] high and grows with its text to half the pane, and the
    /// pane keeps three terminal rows. None when not even one text row fits.
    fn compose_fit(&self, wanted: usize, spell_bar: bool) -> Option<usize> {
        let line = self.cell_size().map_or(20.0, |(_, height)| height);
        let pane = self.compose.pane_height.get();
        if pane <= 0.0 {
            return Some(wanted.clamp(1, OPEN_ROWS));
        }
        let chrome = HEAD
            + FOOT
            + BODY_PAD_TOP
            + BODY_PAD_BOTTOM
            + 2.0
            + MARGIN
            + if spell_bar { SPELL_BAR } else { 0.0 };
        let keep = KEEP_ROWS * line + 2.0 * crate::tokens::PANE_PADDING;
        let fit = ((pane - keep - chrome) / line).floor();
        if fit < 1.0 {
            return None;
        }
        let half = ((pane / 2.0 - chrome) / line).floor().max(0.0) as usize;
        let cap = (fit as usize).min(half.max(OPEN_ROWS));
        Some(wanted.clamp(1, cap.max(1)))
    }

    /// Ctrl+Shift+Enter (and the palette, the menu, the strip's button with `give_only` false): opens the box with
    /// the keyboard, gives it the keyboard when it is open without it, and closes it when it has it. Err with the
    /// reason when the pane is too low for a box.
    pub fn compose_toggle(
        &mut self,
        close_if_keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.compose.open {
            if close_if_keys && self.compose_has_keys(window) {
                self.compose_close(window, cx);
            } else {
                self.compose.keyboard = true;
                window.focus(&self.focus, cx);
                cx.notify();
            }
            return Ok(());
        }
        if self.compose_fit(OPEN_ROWS, false).is_none() {
            return Err("This pane is too low for the compose box: it must keep three terminal rows. Make the \
                        window taller or close a split."
                .to_owned());
        }
        let facts = self.compose_facts(cx);
        let plan = compose_box::plan(&facts, self.compose.draft.text());
        // Over a shell's prompt the box and the input hold one text: the box opens with what was typed.
        if plan.place.kind == Kind::Shell && !self.record.faults().compose_two_drafts() {
            let typed = self
                .input
                .as_ref()
                .map(|input| input.model.text().to_owned())
                .unwrap_or_default();
            self.compose.draft = Draft::default();
            let _ = self.compose.draft.insert(&typed, false);
        }
        self.compose.seen = Some(plan.place.clone());
        self.compose.plan = Some(plan);
        self.compose.note = None;
        self.compose.open = true;
        self.compose.keyboard = true;
        self.compose.top.set(0);
        window.focus(&self.focus, cx);
        self.compose_poll(cx);
        cx.notify();
        Ok(())
    }

    /// Closes the box and gives the keyboard to the pane. Over a shell the text goes back into the input.
    fn compose_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shell = self
            .compose
            .plan
            .as_ref()
            .is_some_and(|plan| plan.place.kind == Kind::Shell);
        if shell && !self.record.faults().compose_two_drafts() {
            let text = self.compose.draft.text().to_owned();
            if let Some(input) = self.input.as_mut() {
                input.model.replace_text(&text);
            }
            self.compose.draft = Draft::default();
        }
        self.compose.open = false;
        self.compose.keyboard = false;
        self.compose.find = None;
        self.compose.suggestions = None;
        self.compose.note = None;
        self.compose.poll = None;
        self.compose_saved();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A click anywhere outside the box (the terminal, the question bar, another control) while it is open: the box
    /// stays and loses its keyboard ring, so the chord gives the keyboard back rather than closing it.
    pub fn compose_click_outside(&mut self) {
        if self.compose.open {
            self.compose.keyboard = false;
            self.compose.suggestions = None;
        }
    }

    /// A click in the box's text at shown row `row`, cell `col`: the box takes the keyboard and the caret goes there
    /// (`extend`, Shift held: the selection grows to there; `add`, Alt held: one more caret there).
    pub fn compose_click(
        &mut self,
        row: usize,
        col: usize,
        extend: bool,
        add: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.compose.open {
            return;
        }
        let rows = wrap(self.compose.draft.text(), self.compose_cols());
        let index = (self.compose.top.get() + row).min(rows.len().saturating_sub(1));
        if let Some(row) = rows.get(index).copied() {
            let at = byte_at(self.compose.draft.text(), row, col);
            if add {
                let moves = self.record.faults().compose_alt_click_moves();
                self.compose.draft.add_caret(at, moves);
            } else {
                self.compose.draft.move_to(at, extend);
            }
        }
        self.compose.keyboard = true;
        self.compose.suggestions = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A right click on a marked word: its suggestions.
    pub fn compose_right_click(
        &mut self,
        word: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mark) = self.compose.marks.get(word).cloned() else {
            return;
        };
        self.compose.keyboard = true;
        window.focus(&self.focus, cx);
        self.compose_suggest(Some(mark), cx);
    }

    /// The box's top edge dragged to `rows` text rows.
    pub fn compose_drag_rows(&mut self, rows: usize, cx: &mut Context<Self>) {
        self.compose.rows = Some(rows.max(1));
        cx.notify();
    }

    /// Scrolls the box's text by `lines`.
    pub fn compose_scroll(&mut self, lines: i32, cx: &mut Context<Self>) {
        let top = self.compose.top.get() as i64 + i64::from(lines);
        self.compose.top.set(top.max(0) as usize);
        cx.notify();
    }

    /// Asks again every [`POLL`] while the box is open, so the button and note follow the program.
    fn compose_poll(&mut self, cx: &mut Context<Self>) {
        self.compose.poll = Some(cx.spawn(async move |pane, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                let alive = pane.update(cx, |pane, cx| {
                    if !pane.compose.open {
                        return false;
                    }
                    let facts = pane.compose_facts(cx);
                    let plan = compose_box::plan(&facts, pane.compose.draft.text());
                    if pane.compose.plan.as_ref() != Some(&plan) {
                        pane.compose.plan = Some(plan);
                        cx.notify();
                    }
                    true
                });
                if !matches!(alive, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// What the box needs to know of the pane, asked for now: the server's `input_state` (who has the terminal,
    /// bracketed paste, a read with echo off), its open questions, the agent list and the pane's ACP agent.
    fn compose_facts(&mut self, _cx: &mut Context<Self>) -> Facts {
        let faults = self.record.faults();
        let settings = self.compose_shared.settings();
        let state = crate::request_log::exchange(
            &self.client,
            4,
            "input_state",
            &json!({"tab_id": self.tab}),
        )
        .unwrap_or(Value::Null);
        let line = state["line_read"].clone();
        let input = self.input.is_some().then(|| self.decide_with(Some(&line)));
        let foreground = state["foreground"].as_object().map(|foreground| Program {
            pid: foreground.get("pid").and_then(Value::as_i64).unwrap_or(0) as i32,
            start: foreground.get("start").and_then(Value::as_u64).unwrap_or(0),
            names: foreground
                .get("names")
                .and_then(Value::as_array)
                .map(|names| {
                    names
                        .iter()
                        .filter_map(|name| name.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        });
        let agent = foreground.as_ref().and_then(|program| {
            settings
                .agents
                .iter()
                .find(|tool| compose_box::is_agent(&program.names, &tool.name, &tool.command))
                .map(|tool| tool.name.clone())
        });
        // Asked for only under the planted fault that trusts it alone.
        let launched = if faults.compose_box().agent_launched_only {
            crate::request_log::exchange(
                &self.client,
                3,
                "terminal_info",
                &json!({"tab_id": self.tab}),
            )
            .ok()
            .and_then(|info| info["agent_tool"].as_str().map(str::to_owned))
            .filter(|_| !matches!(input, Some(Ok(_))))
        } else {
            None
        };
        let look = crate::request_log::exchange(&self.client, 3, "look_state", &json!({}))
            .unwrap_or(Value::Null);
        let question = look["questions"].as_array().is_some_and(|questions| {
            questions
                .iter()
                .any(|question| question["tab_id"] == self.tab.as_str())
        });
        let acp = self
            .agent
            .as_ref()
            .filter(|_| self.shows_agent())
            .map(super::agent::AgentState::compose_facts);
        Facts {
            acp,
            exited: state["state"] == "exited" && !matches!(input, Some(Ok(_))),
            input,
            foreground,
            agent,
            launched,
            bracketed: state["bracketed_paste"] == true,
            question,
            send_enter: settings.send_enter,
            faults: faults.compose_box(),
        }
    }

    /// Ctrl+Enter: what the plan says, after asking again what the pane runs.
    fn compose_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.compose.draft.text().to_owned();
        if text.is_empty() {
            return;
        }
        let facts = self.compose_facts(cx);
        let plan = compose_box::plan(&facts, &text);
        self.compose.plan = Some(plan.clone());
        if !self.record.faults().compose_no_recheck()
            && let Some(seen) = &self.compose.seen
            && let Some(changed) = plan.changed_from(seen)
        {
            self.compose.note = Some(changed);
            self.compose.seen = Some(plan.place.clone());
            cx.notify();
            return;
        }
        self.compose.seen = Some(plan.place.clone());
        match plan.action {
            Action::Hold => {
                self.compose.note = Some(plan.held_note());
                cx.notify();
                return;
            }
            Action::Paste { .. } | Action::Type { .. } => {
                let bytes = plan.bytes(&text).unwrap_or_default();
                self.trace.borrow_mut().key_event();
                self.send(&bytes);
            }
            Action::PutInInput | Action::Run => {
                if let Some(input) = self.input.as_mut() {
                    input.model.replace_text(&text);
                }
                if plan.action == Action::Run {
                    match plan.place.kind {
                        Kind::Served => self.submit_line(&Target::Program(plan.place.name.clone())),
                        _ => self.submit_input(),
                    }
                }
            }
            Action::Prompt => self.agent_prompt_text(text, cx),
        }
        // After a send the box is empty; one Ctrl+Z brings the sent text back.
        if !self.record.faults().compose_keeps_sent_text() {
            self.compose.draft.clear_sent();
        }
        if plan.place.kind == Kind::Shell || plan.place.kind == Kind::Served {
            // The input holds the text now; the box has no draft of its own there.
            self.compose.draft = Draft::default();
        }
        self.compose.open = false;
        self.compose.keyboard = false;
        self.compose.find = None;
        self.compose.suggestions = None;
        self.compose.note = None;
        self.compose.poll = None;
        self.compose_saved();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Text into the box (typed, the input method, a paste), or a note saying why it was refused.
    pub(super) fn compose_insert(&mut self, text: &str, cx: &mut Context<Self>) {
        let faults = self.record.faults();
        if self.compose.find.is_some() && !faults.compose_find_types_text() {
            if faults.compose_find_leaks() {
                self.send(text.as_bytes());
            }
            // The field holds one line: a line end ends what it takes.
            let line = text.split(['\n', '\r']).next().unwrap_or_default();
            let field = self.compose.find.as_ref().map(|find| find.query.clone());
            if let Some(told) = field.and_then(|field| field.act(None, Some(line), cx)) {
                self.compose_find_told(told, cx);
            }
            return;
        }
        let checked = !faults.compose_passes_controls();
        match self.compose.draft.insert(text, checked) {
            Ok(()) => self.compose_edited(),
            Err(refusal) => self.compose.note = Some(refusal.note()),
        }
        cx.notify();
    }

    fn compose_edited(&mut self) {
        self.compose.note = None;
        self.compose.suggestions = None;
        self.compose_saved();
    }

    /// The planted fault `compose-saves-draft` writes the draft beside the config; a real build never writes it.
    fn compose_saved(&self) {
        if !self.record.faults().compose_saves_draft() {
            return;
        }
        if let Some(folder) = self
            .compose_shared
            .settings()
            .words
            .as_deref()
            .and_then(std::path::Path::parent)
        {
            let _ = std::fs::write(folder.join("compose-drafts.txt"), self.compose.draft.text());
        }
    }

    /// A key while the box has the keyboard. True when the box took it (every key but typed characters, which come
    /// through the input method, and the zoom keys).
    pub(super) fn compose_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.compose_has_keys(window) {
            return false;
        }
        let m = &keystroke.modifiers;
        let key = keystroke.key.as_str();
        let (ctrl, shift, alt) = (m.control, m.shift, m.alt);
        if ctrl && !alt && !shift && matches!(key, "=" | "+" | "-" | "0") {
            return false;
        }
        // The find field has the typing and a field's keys while it is open, before the draft.
        if self.compose_find_key(keystroke, cx) {
            cx.stop_propagation();
            return true;
        }
        let typed = !ctrl
            && !alt
            && !m.platform
            && keystroke
                .key_char
                .as_deref()
                .is_some_and(|c| c != "\t" && c != "\r" && c != "\n" && !c.is_empty())
            && !matches!(key, "enter" | "tab" | "escape" | "backspace" | "delete");
        if typed {
            // The character arrives through the input method (`replace_text_in_range`), except over an ACP agent's
            // view, which has no input method of its own: there the key's text goes in here.
            if self.shows_agent()
                && let Some(text) = keystroke.key_char.clone()
            {
                cx.stop_propagation();
                self.compose_insert(&text, cx);
            }
            return true;
        }
        // An unmodified key the box has no use for (a dead key, a key remapped to type one character) may still bring
        // text through the input method: it is kept from the program but not stopped.
        let named = matches!(
            key,
            "enter"
                | "escape"
                | "tab"
                | "backspace"
                | "delete"
                | "left"
                | "right"
                | "up"
                | "down"
                | "home"
                | "end"
                | "f7"
        );
        if !ctrl && !alt && !m.platform && !named {
            return true;
        }
        cx.stop_propagation();
        let faults = self.record.faults();
        // The suggestion list has the arrows, Enter and Esc while it is open.
        if let Some(list) = self.compose.suggestions.as_mut() {
            let count = list.words.len() + 1;
            match key {
                "up" => {
                    list.selected = (list.selected + count - 1) % count;
                    cx.notify();
                    return true;
                }
                "down" => {
                    list.selected = (list.selected + 1) % count;
                    cx.notify();
                    return true;
                }
                "enter" if !ctrl => {
                    let selected = list.selected;
                    self.compose_pick(selected, cx);
                    return true;
                }
                "escape" if !faults.compose_esc_closes_first() => {
                    self.compose.suggestions = None;
                    cx.notify();
                    return true;
                }
                _ => self.compose.suggestions = None,
            }
        }
        // While the find field is open it has Enter, Shift+Enter and Esc too; the keys it leaves edit the draft.
        if self.compose.find.is_some() {
            match key {
                "enter" if !ctrl && !alt => {
                    if faults.compose_find_leaks() {
                        self.send(b"\r");
                    }
                    self.compose_find_step(!shift);
                    cx.notify();
                    return true;
                }
                "escape" if !faults.compose_esc_closes_first() => {
                    self.compose.find = None;
                    cx.notify();
                    return true;
                }
                _ => {}
            }
        }
        let draft = &mut self.compose.draft;
        match key {
            "enter" if ctrl && !shift => {
                self.compose_send(window, cx);
                return true;
            }
            "enter" if !ctrl && !alt => {
                let _ = draft.insert("\n", true);
                self.compose_edited();
            }
            // Esc closes the find field first, then leaves one caret of several, and only then closes the box.
            "escape" => {
                if faults.compose_keys_leak() {
                    self.send(b"\x1b");
                }
                if !faults.compose_esc_closes_first() && self.compose.draft.single_caret() {
                    cx.notify();
                    return true;
                }
                self.compose_close(window, cx);
                return true;
            }
            "up" | "down" if alt && !ctrl && !shift => {
                if draft.move_lines(key == "down", faults.compose_move_line_copies()) {
                    self.compose_edited();
                }
            }
            "home" if ctrl => draft.move_to(0, shift),
            "end" if ctrl => {
                let end = draft.text().len();
                draft.move_to(end, shift);
            }
            "tab" if !ctrl && !alt && !shift => {
                let _ = draft.insert("\t", true);
                self.compose_edited();
            }
            "backspace" => {
                draft.backspace();
                self.compose_edited();
            }
            "delete" => {
                draft.delete();
                self.compose_edited();
            }
            "left" => draft.left(shift),
            "right" => draft.right(shift),
            "up" => draft.vertical(false, shift),
            "down" => draft.vertical(true, shift),
            "home" => draft.home(shift),
            "end" => draft.end(shift),
            "f7" => self.compose_suggest(None, cx),
            "a" if ctrl && alt => self.compose_add_word(None, cx),
            "a" if ctrl => draft.select_all(),
            "d" if ctrl && !alt && !shift => draft.add_next_match(faults.compose_ctrl_d_single()),
            "f" if ctrl && !alt && !shift => self.compose_find_open(),
            "z" if ctrl && shift => {
                draft.redo();
            }
            "z" if ctrl => {
                if faults.compose_undo_clears() {
                    draft.set_text("");
                } else {
                    draft.undo();
                }
            }
            "y" if ctrl => {
                draft.redo();
            }
            "c" if ctrl => {
                if let Some(text) = draft.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                }
            }
            "x" if ctrl => {
                if let Some(text) = draft.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                    draft.backspace();
                    self.compose_edited();
                }
            }
            "v" if ctrl => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.compose_insert(&text, cx);
                }
            }
            // Every other key stays in the box: none reaches the program while it has the keyboard.
            _ => {}
        }
        cx.notify();
        true
    }

    /// Ctrl+F: the find field opens (or stays open) looking for the primary caret's selection when it is one line,
    /// else for what it held; the draft keeps its carets.
    fn compose_find_open(&mut self) {
        let seed = self
            .compose
            .draft
            .selected_text()
            .filter(|text| !text.contains('\n'))
            .map(str::to_owned);
        let find = self.compose.find.get_or_insert_default();
        if let Some(seed) = seed {
            find.query.set(&seed);
        }
        self.compose_find_first();
    }

    /// A key while the find field is open: true when it was the field's. The suggestion list and the box's own keys for
    /// the field (Enter, Esc) come first. The planted fault `compose-find-types-text` leaves the typing to the draft.
    fn compose_find_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = &keystroke.modifiers;
        let key = keystroke.key.as_str();
        let faults = self.record.faults();
        if self.compose.suggestions.is_some()
            || m.platform
            || matches!(key, "enter" | "escape" | "tab")
            || faults.compose_find_types_text()
        {
            return false;
        }
        let typed = keystroke.key_char.as_deref().filter(|_| !m.control && !m.alt);
        let Some(field) = self.compose.find.as_ref().map(|find| find.query.clone()) else {
            return false;
        };
        let Some(told) = field.act(chord_of(keystroke), typed, cx) else {
            return false;
        };
        if faults.compose_find_leaks() {
            self.send(if key == "backspace" { b"\x7f" } else { typed.unwrap_or_default().as_bytes() });
        }
        self.compose_find_told(told, cx);
        true
    }

    /// What was done to the find field: a changed text looks for its first match, a refused paste says why.
    pub(crate) fn compose_find_told(&mut self, told: Told, cx: &mut Context<Self>) {
        match told {
            Told::Changed => self.compose_find_first(),
            Told::Moved => {}
            Told::Refused(why) => self.compose.note = Some(why),
        }
        cx.notify();
    }

    /// After the query changed: the first match is current (0 when there is none).
    fn compose_find_first(&mut self) {
        let text = self.compose.draft.text();
        if let Some(find) = self.compose.find.as_mut() {
            find.current = usize::from(!compose_box::find_all(text, &find.query.text()).is_empty());
        }
    }

    /// Enter (`forward`) or Shift+Enter in the find field: the next or previous match becomes current, going round
    /// at either end, and the draft selects it. The planted fault `compose-find-no-wrap` stops at the last match.
    fn compose_find_step(&mut self, forward: bool) {
        let no_wrap = self.record.faults().compose_find_no_wrap();
        let Some(find) = self.compose.find.as_mut() else {
            return;
        };
        let matches = compose_box::find_all(self.compose.draft.text(), &find.query.text());
        let count = matches.len();
        if count == 0 {
            find.current = 0;
            return;
        }
        find.current = match (forward, find.current) {
            (true, current) if current >= count => {
                if no_wrap {
                    count
                } else {
                    1
                }
            }
            (true, current) => current + 1,
            (false, current) if current <= 1 => count,
            (false, current) => current - 1,
        };
        let range = matches[find.current - 1].clone();
        self.compose.draft.move_to(range.start, false);
        self.compose.draft.move_to(range.end, true);
    }

    /// The misspelling at or after the caret, else the first.
    fn compose_current_mark(&self) -> Option<Misspelling> {
        let caret = self.compose.draft.caret();
        let marks = &self.compose.marks;
        marks
            .iter()
            .find(|mark| mark.range.start <= caret && caret <= mark.range.end)
            .or_else(|| marks.iter().find(|mark| mark.range.start >= caret))
            .or_else(|| marks.first())
            .cloned()
    }

    /// F7 (or a right click): the corrections for `mark`, else for the word at or after the caret.
    fn compose_suggest(&mut self, mark: Option<Misspelling>, cx: &mut Context<Self>) {
        self.compose_spell_now();
        let Some(word) = mark.or_else(|| self.compose_current_mark()) else {
            return;
        };
        let words = match &*self.compose_shared.speller.borrow() {
            Speller::Ready(checker) => checker.suggest(&word.word).into_iter().take(8).collect(),
            _ => return,
        };
        self.compose.suggestions = Some(Suggestions {
            word,
            words,
            selected: 0,
        });
        cx.notify();
    }

    /// A row of the suggestion list: a correction replaces the word (one undo step); the last row adds the word.
    pub fn compose_pick(&mut self, index: usize, cx: &mut Context<Self>) {
        self.compose.keyboard = true;
        let Some(list) = self.compose.suggestions.take() else {
            return;
        };
        match list.words.get(index) {
            Some(word) => {
                if self.compose.draft.text().get(list.word.range.clone())
                    == Some(list.word.word.as_str())
                {
                    self.compose.draft.replace(list.word.range.clone(), word);
                    self.compose_edited();
                }
            }
            None => self.compose_add_word(Some(list.word), cx),
        }
        cx.notify();
    }

    /// Ctrl+Alt+A (or the list's last row): the word joins compose-words.txt beside the config.
    pub fn compose_add_word(&mut self, mark: Option<Misspelling>, cx: &mut Context<Self>) {
        self.compose_spell_now();
        let Some(mark) = mark.or_else(|| self.compose_current_mark()) else {
            return;
        };
        let result = match &mut *self.compose_shared.speller.borrow_mut() {
            Speller::Ready(checker) => checker.add_word(&mark.word),
            _ => return,
        };
        match result {
            Ok(()) => {
                let shared = &self.compose_shared;
                shared.generation.set(shared.generation.get() + 1);
            }
            Err(error) => self.compose.note = Some(format!("Adding the word: {error}")),
        }
        cx.notify();
    }

    /// Checks the draft's spelling again if its text or the word list changed since the last check.
    fn compose_spell_now(&mut self) {
        let settings = self.compose_shared.settings();
        let spelling =
            settings.spell_check && self.compose.plan.as_ref().is_some_and(Plan::spelling);
        if !spelling {
            self.compose.marks.clear();
            self.compose.marked_for = None;
            return;
        }
        let generation = self.compose_shared.generation.get();
        let text = self.compose.draft.text();
        if self
            .compose
            .marked_for
            .as_ref()
            .is_some_and(|(seen, at)| seen == text && *at == generation)
        {
            return;
        }
        self.compose_shared.load();
        let code_too = self.record.faults().compose_spells_code();
        self.compose.marks = match &*self.compose_shared.speller.borrow() {
            Speller::Ready(checker) if code_too => checker.flagged_including_code(text),
            Speller::Ready(checker) => checker.flagged(text),
            _ => Vec::new(),
        };
        self.compose.marked_for = Some((text.to_owned(), generation));
    }

    /// Columns of the box's text: the pane's terminal columns less the box's margins and padding.
    fn compose_cols(&self) -> usize {
        let cell = self.cell_size().map_or(8.0, |(width, _)| width);
        let pane_cols = self.size_sent.1.max(20);
        let lost = ((2.0 * MARGIN + 2.0 * BODY_PAD_X + 2.0 - 2.0 * crate::tokens::PANE_PADDING)
            / cell)
            .ceil()
            .max(0.0);
        pane_cols.saturating_sub(lost as usize).max(10)
    }

    /// The box as drawn now, or None while it is closed.
    pub fn compose_shown(&mut self, window: &Window) -> Option<ComposeShown> {
        if !self.compose.open {
            return None;
        }
        self.compose_spell_now();
        let plan = self.compose.plan.clone()?;
        let settings = self.compose_shared.settings();
        let spelling = settings.spell_check && plan.spelling();
        let claims = self.record.faults().compose_claims_checked();
        let (spell, spell_off) = if !spelling {
            (None, false)
        } else {
            match &*self.compose_shared.speller.borrow() {
                Speller::Off(_) if claims => (Some("0 misspelled".to_owned()), false),
                Speller::Off(why) => (Some(why.clone()), true),
                Speller::Ready(_) if !self.compose.marks.is_empty() => (
                    Some(format!("{} misspelled", self.compose.marks.len())),
                    false,
                ),
                _ => (None, false),
            }
        };
        let cols = self.compose_cols();
        if self.record.faults().compose_wrap_breaks() {
            // The planted fault: the soft wrap's breaks become real line ends in the draft.
            let text = self.compose.draft.text().to_owned();
            let broken = wrap(&text, cols)
                .iter()
                .map(|row| &text[row.0..row.1])
                .collect::<Vec<_>>()
                .join("\n");
            if broken != text {
                self.compose.draft.set_text(&broken);
            }
        }
        let text = self.compose.draft.text().to_owned();
        let rows = wrap(&text, cols);
        let wanted = self
            .compose
            .rows
            .unwrap_or_else(|| rows.len().max(OPEN_ROWS));
        let shown_rows = self.compose_fit(wanted, spell.is_some()).unwrap_or(1);
        // Keep the caret in view.
        let caret_row = row_of(&rows, self.compose.draft.caret());
        let mut top = self.compose.top.get().min(rows.len().saturating_sub(1));
        if caret_row < top {
            top = caret_row;
        } else if caret_row >= top + shown_rows {
            top = caret_row + 1 - shown_rows;
        }
        self.compose.top.set(top);
        let visible = top..(top + shown_rows).min(rows.len());
        let shown: Vec<String> = rows[visible.clone()]
            .iter()
            .map(|row| drawn(&text, *row))
            .collect();
        let draft = &self.compose.draft;
        let carets = draft
            .caret_positions()
            .into_iter()
            .filter_map(|at| {
                let index = row_of(&rows, at);
                visible
                    .contains(&index)
                    .then(|| (index - top, column(&text, rows[index], at)))
            })
            .collect();
        // The cells a byte range covers on the rows in view; a range going on past a row's end covers one more cell.
        let cells = |range: &std::ops::Range<usize>| {
            let mut out = Vec::new();
            for index in visible.clone() {
                let row = rows[index];
                let (start, end) = (range.start.max(row.0), range.end.min(row.1));
                if start < end || (range.start <= row.1 && range.end > row.1) {
                    let first = column(&text, row, start.min(row.1));
                    let last = column(&text, row, end.min(row.1)) + usize::from(range.end > row.1);
                    if last > first {
                        out.push((index - top, first, last));
                    }
                }
            }
            out
        };
        let selection = draft
            .ranges()
            .iter()
            .filter(|range| !range.is_empty())
            .flat_map(&cells)
            .collect();
        let (find, found) = match &self.compose.find {
            Some(find) => {
                let matches = compose_box::find_all(&text, &find.query.text());
                let found = matches
                    .iter()
                    .enumerate()
                    .flat_map(|(place, range)| {
                        cells(range).into_iter().map(move |(row, first, last)| {
                            (row, first, last, place + 1 == find.current)
                        })
                    })
                    .collect();
                (
                    Some(FindShown {
                        query: find.query.snapshot(),
                        matches: matches.len(),
                        current: find.current,
                    }),
                    found,
                )
            }
            None => (None, Vec::new()),
        };
        let marks = self
            .compose
            .marks
            .iter()
            .filter_map(|mark| {
                let index = row_of(&rows, mark.range.start);
                visible.contains(&index).then(|| {
                    let row = rows[index];
                    let end = mark.range.end.min(row.1);
                    (
                        mark.word.clone(),
                        index - top,
                        column(&text, row, mark.range.start),
                        column(&text, row, end),
                    )
                })
            })
            .collect();
        let suggest_at = self.compose.suggestions.as_ref().map_or((0, 0), |list| {
            let index = row_of(&rows, list.word.range.start);
            (
                index.saturating_sub(top).min(shown_rows.saturating_sub(1)),
                column(&text, rows[index], list.word.range.start),
            )
        });
        let note = self
            .compose
            .note
            .clone()
            .unwrap_or_else(|| plan.note.clone());
        let hint = if plan.place.kind == Kind::Shell {
            "Esc closes, text stays in the input"
        } else {
            "Esc closes, draft kept"
        };
        Some(ComposeShown {
            to: plan.to.clone(),
            button: plan.button,
            enabled: plan.enabled,
            held: !plan.enabled || self.compose.note.is_some(),
            note,
            hint,
            spell,
            spell_off,
            keyboard: self.compose_has_keys(window),
            text,
            rows: shown,
            shown_rows,
            top,
            wrapped_rows: rows.len(),
            carets,
            cursors: draft.cursors(),
            selected: draft
                .selected_texts()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            first_caret: draft.first_caret(),
            selection,
            find,
            found,
            marks,
            any_marks: !self.compose.marks.is_empty(),
            suggestions: self.compose.suggestions.as_ref().map(|list| {
                let mut labels = list.words.clone();
                labels.push(format!("Add \"{}\" to your words", list.word.word));
                (labels, list.selected)
            }),
            suggest_at,
        })
    }

    /// A press anywhere in the box gives it the keyboard back.
    pub fn compose_press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.compose.open {
            self.compose.keyboard = true;
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// The send button: Ctrl+Enter.
    pub fn compose_send_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compose.keyboard = true;
        window.focus(&self.focus, cx);
        self.compose_send(window, cx);
    }

    /// The close button: Esc.
    pub fn compose_close_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compose_close(window, cx);
    }

    /// The Suggest button: F7.
    pub fn compose_suggest_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compose.keyboard = true;
        window.focus(&self.focus, cx);
        self.compose_suggest(None, cx);
    }

    /// The Add word button: Ctrl+Alt+A.
    pub fn compose_add_clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.compose.keyboard = true;
        window.focus(&self.focus, cx);
        self.compose_add_word(None, cx);
    }

    /// The box has the keyboard: a paste or the input method's text goes into it.
    pub(super) fn compose_takes_text(&self, window: &Window) -> bool {
        self.compose_has_keys(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_wrap_at_the_column_and_tabs_go_to_the_next_stop() {
        assert_eq!(wrap("abcdef\ngh", 4), vec![(0, 4), (4, 6), (7, 9)]);
        assert_eq!(wrap("", 4), vec![(0, 0)]);
        let text = "a\tb";
        assert_eq!(column(text, (0, 3), 2), 4);
        assert_eq!(drawn(text, (0, 3)), "a   b");
        assert_eq!(byte_at(text, (0, 3), 4), 2);
        assert_eq!(byte_at(text, (0, 3), 9), 3);
    }
}
