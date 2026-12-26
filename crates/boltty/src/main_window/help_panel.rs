//! The help panel (AI help): a column of its own between the panes and the tools panel that shows the focused pane's
//! conversation with the model, shared with Ask, and a composer for questions.
//!
//! Answers are text. Commands in them become cards with Put in input and Copy, never Run: Put in input puts the
//! command into the pane's input, where only Enter runs it. Control bytes in an answer are drawn as their pictures
//! (␛, ␇) and never reach a terminal. "Ask about this" on a block opens the panel with that block attached. Post-AI
//! mode shows none of it.
//!
//! The panel can also leave its column for a window of its own (help_window.rs): the same panel, drawn by this file
//! into that window, with the same conversation and the same rules.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use boltty_state::field_paste::{QUESTION, paste};
use boltty_state::keys::Key;
use boltty_state::themes::Colors;
use gpui::{
    AnyElement, App, ClipboardItem, Context, Entity, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::{Value, json};

use super::{MainWindow, SCREEN, chord_of, help_window::HELP_SCREEN, paint};
use crate::control_record::{ControlRecord, RoundedSurface};
use crate::{
    clipboard_text::{self, is_paste},
    controls::{Control, Group, Kind, Kit, interface_font},
    icons::Icon,
    pane::ask::Outcome,
    tokens as t,
};

/// Control ids of the panel: its header's buttons, the composer, then three per card.
const HELP_IDS: u32 = 8000;
const NEW_ID: u32 = HELP_IDS;
const CLOSE_ID: u32 = HELP_IDS + 1;
const COMPOSER_ID: u32 = HELP_IDS + 2;
const COMPACT_ID: u32 = HELP_IDS + 3;
const OPEN_WINDOW_ID: u32 = HELP_IDS + 4;
const PUT_BACK_ID: u32 = HELP_IDS + 5;
/// The header's button and the palette's row that move the panel into a window of its own.
pub(super) const OPEN_WINDOW: &str = "Open in its own window";
const CARD_IDS: u32 = HELP_IDS + 10;
/// Cancel on the wait line, then the buttons under answers (one per turn), then "View them" (one per compaction).
const WAIT_CANCEL_ID: u32 = HELP_IDS + 350;
const NOTICE_IDS: u32 = HELP_IDS + 360;
const VIEW_IDS: u32 = HELP_IDS + 440;
/// The title bar's button.
pub(super) const HELP_BUTTON_ID: u32 = HELP_IDS + 499;
/// What Enter with nothing typed asks about an attached block.
const WHY_FAILED: &str = "Why did this fail?";
const WHAT_MEANS: &str = "What does this output mean?";
/// Each card's group for the record and the arrows; cards past the last share its group.
const CARD_GROUPS: [&str; 32] = [
    "help-card:0",
    "help-card:1",
    "help-card:2",
    "help-card:3",
    "help-card:4",
    "help-card:5",
    "help-card:6",
    "help-card:7",
    "help-card:8",
    "help-card:9",
    "help-card:10",
    "help-card:11",
    "help-card:12",
    "help-card:13",
    "help-card:14",
    "help-card:15",
    "help-card:16",
    "help-card:17",
    "help-card:18",
    "help-card:19",
    "help-card:20",
    "help-card:21",
    "help-card:22",
    "help-card:23",
    "help-card:24",
    "help-card:25",
    "help-card:26",
    "help-card:27",
    "help-card:28",
    "help-card:29",
    "help-card:30",
    "help-card:31",
];
/// How often an answer that is still coming in is looked at.
const POLL_MS: u64 = 150;

/// A block "Ask about this" attached to the next question.
#[derive(Clone, Debug)]
struct Attached {
    pane: String,
    block: String,
    command: String,
    exit: Option<i64>,
}

/// The panel's state in the window.
#[derive(Default)]
pub(super) struct HelpPanel {
    pub(super) open: bool,
    composer: String,
    pub(super) field: Option<FocusHandle>,
    attached: Option<Attached>,
    /// Each pane's conversation as last fetched from the session server (shared with the panel's look, so a look that
    /// did not change compares equal without comparing the turns).
    pub(super) threads: HashMap<String, Rc<Vec<Value>>>,
    /// The pane whose conversation the panel shows.
    pub(super) shown: Option<String>,
    /// How many row and card landmarks the last frame wrote, so fewer can be written absent.
    pub(super) drawn: (u32, u32),
    /// The same for the notices under answers and the compaction lines.
    pub(super) drawn_lines: (u32, u32),
    /// The cache counters of each pane's last answer, as the conversation reports them.
    caches: HashMap<String, Value>,
    /// The window-full notice of each pane's conversation, when it has one.
    notices: HashMap<String, Value>,
    /// What each compaction wrote in place of the messages, by pane and id.
    summaries: HashMap<String, String>,
    /// Seconds left of the rate-limit wait a pane's Ask question is in.
    pub(super) ask_waits: HashMap<String, u64>,
    /// The panes whose conversation is being compacted now.
    pub(super) compacting: HashSet<String>,
    /// The compaction line under Ask's input: the compaction's id and the line's text, for the panes whose
    /// conversation holds one after its last question.
    pub(super) ask_compacted: HashMap<String, (Value, String, String)>,
    /// The compaction whose replaced messages the panel shows: the pane and its id.
    viewing: Option<(String, Value)>,
    /// The messages "View them" fetched, by pane and id.
    records: HashMap<String, Vec<Value>>,
    /// The panel's own window while the panel is in it (help_window.rs).
    pub(super) window: Option<super::help_window::Undocked>,
    /// The help window is being opened (its window does not exist yet).
    pub(super) opening: bool,
    /// The main window, which a command put in from the help window goes back to.
    pub(super) main_handle: Option<gpui::AnyWindowHandle>,
    /// The pane the help window opened on (the planted `helpwin-not-following` keeps it).
    pub(super) window_pane: Option<String>,
    /// The help window's size, as last left (and kept in the state folder across restarts).
    pub(super) window_size: Option<(f32, f32)>,
}

/// The wait line: what the server said about the pause before a rate-limited answer is tried again.
pub(super) fn wait_text(seconds: u64) -> String {
    format!("Rate limited, trying again in {seconds} s")
}

/// Whether an answer is still coming: streaming, or waiting out a rate limit.
pub(super) fn coming(turn: &Value) -> bool {
    matches!(turn["state"].as_str(), Some("streaming" | "waiting"))
}

/// The line a compaction left in a conversation, when it came after the last question: its id, its text and the
/// feature of the question that made it (`ask` or `panel`).
fn compaction_after_question(turns: &[Value]) -> Option<(Value, String, String)> {
    let asked = turns.iter().rposition(|turn| turn["role"] == "user")?;
    turns[asked..].iter().rev().find(|turn| turn["kind"] == "compaction").map(|turn| {
        (
            turn["compaction_id"].clone(),
            turn["text"].as_str().unwrap_or_default().to_owned(),
            turn["feature"].as_str().unwrap_or("panel").to_owned(),
        )
    })
}

/// The planted `line-text-wrong`: the first percent in `text` moved by five points.
fn other_percent(text: &str) -> String {
    let Some(at) = text.find('%') else {
        return text.to_owned();
    };
    let digits = text[..at].chars().rev().take_while(char::is_ascii_digit).count();
    let (start, number) = (at - digits, &text[at - digits..at]);
    match number.parse::<u32>() {
        Ok(value) => format!("{}{}{}", &text[..start], (value + 5) % 100, &text[at..]),
        Err(_) => text.to_owned(),
    }
}

/// An answer's text as the panel draws it: control bytes as their pictures, so none can act on a terminal.
fn pictured(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' => '\n',
            '\u{7f}' => '\u{2421}',
            c if (c as u32) < 0x20 => char::from_u32(0x2400 + c as u32).unwrap_or('\u{fffd}'),
            c => c,
        })
        .collect()
}

/// One stretch of an answer as the panel draws it: prose, or a fenced block's command, drawn as a card.
#[derive(Debug, PartialEq, Eq)]
enum Segment {
    Prose(String),
    Command(String),
}

/// An answer split into its prose and its fenced blocks, in order. The fence lines themselves are not drawn: each
/// block becomes a card where it stood. An empty block is dropped, and a fence that never closes runs to the end of
/// the answer, as in CommonMark (a model's answer often ends without its closing fence).
fn segments_of(text: &str) -> Vec<Segment> {
    fn push(segments: &mut Vec<Segment>, lines: &[&str], make: fn(String) -> Segment) {
        let text = lines.join("\n").trim().to_owned();
        if !text.is_empty() {
            segments.push(make(text));
        }
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut segments = Vec::new();
    let mut prose_from = 0;
    let mut open: Option<usize> = None;
    for (at, line) in lines.iter().enumerate() {
        if !line.trim_start().starts_with("```") {
            continue;
        }
        match open.take() {
            Some(start) => {
                push(&mut segments, &lines[start + 1..at], Segment::Command);
                prose_from = at + 1;
            }
            None => {
                push(&mut segments, &lines[prose_from..at], Segment::Prose);
                open = Some(at);
            }
        }
    }
    match open {
        Some(start) => push(&mut segments, &lines[start + 1..], Segment::Command),
        None => push(&mut segments, &lines[prose_from..], Segment::Prose),
    }
    segments
}

impl MainWindow {
    /// Whether the panel may show: not in Post-AI mode (the planted fault `postai-shows-help` shows it there).
    pub(super) fn help_offered(&self) -> bool {
        self.ai_controls_drawn() || self.kit.record().faults().postai_shows_help()
    }

    /// The panel's width while it is open, for the panes' room; 0 while closed.
    pub(super) fn help_width(&self) -> f32 {
        if !(self.help.open && self.help_offered()) {
            return 0.0;
        }
        // In its own window the panel gives the column back (the planted `helpwin-stays-docked` keeps it).
        if self.help.window.is_some() && !self.kit.record().faults().is("helpwin-stays-docked") {
            return 0.0;
        }
        if self.kit.record().faults().help_panel_260() {
            260.0
        } else {
            t::HELP_PANEL_WIDTH
        }
    }

    /// Ctrl+Shift+H and the title bar's button: the panel opens with the keyboard in its composer, or closes and
    /// gives the keyboard back to the pane. While the panel is in its own window, that window comes to the front with
    /// the keyboard in its composer (the planted `helpwin-hotkey-docks` docks the panel instead).
    pub(super) fn toggle_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.help_offered() || self.remote.is_some() || self.light_reason().is_some() {
            return;
        }
        if self.help.window.is_some() {
            if !self.kit.record().faults().is("helpwin-hotkey-docks") {
                self.bring_help_window(cx);
                return;
            }
            self.close_help_window(cx);
            self.help.open = false;
        }
        self.help.open = !self.help.open;
        if self.help.open {
            self.focus_composer(window, cx);
        } else if let Some(id) = self.focused_pane(window, cx)
            && let Some((pane, ..)) = self.panes.get(&id)
        {
            let handle = pane.read(cx).focus_handle().clone();
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    /// Opens the panel without moving the keyboard (an Ask answer that holds several commands).
    pub(super) fn open_help(&mut self, cx: &mut Context<Self>) {
        // The panel in its own window shows the pane's conversation already.
        if self.help.window.is_some() {
            cx.notify();
            return;
        }
        if self.help_offered() {
            self.help.open = true;
            self.help.shown = None;
            cx.notify();
        }
    }

    /// "Ask about this" on a block: the panel opens with the block attached and the keyboard in the composer.
    pub(super) fn ask_about(
        &mut self,
        pane: &str,
        block: String,
        command: String,
        exit: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.help_offered() {
            return;
        }
        self.help.attached = Some(Attached {
            pane: pane.to_owned(),
            block,
            command,
            exit,
        });
        // The panel in its own window: that window comes to the front with the block attached.
        if self.help.window.is_some() {
            self.bring_help_window(cx);
            cx.notify();
            return;
        }
        self.help.open = true;
        self.focus_composer(window, cx);
        cx.notify();
    }

    /// Whether the composer has the keyboard.
    pub(super) fn help_focused(&self, window: &Window) -> bool {
        self.help
            .field
            .as_ref()
            .is_some_and(|field| field.is_focused(window))
    }

    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self
            .help
            .field
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        window.focus(&field, cx);
    }

    /// The title bar's button for the panel; none in Post-AI mode.
    pub(super) fn help_button(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.help_offered() {
            return None;
        }
        let this = cx.entity();
        let mut button = Control::new(Kind::IconButton, HELP_BUTTON_ID, "Help panel")
            .icon(Icon::Message)
            .checked(self.help.open)
            .on_click(move |window, cx| this.update(cx, |this, cx| this.toggle_help(window, cx)));
        if let Some(reason) = self.light_reason() {
            button = button.enabled(false).tooltip(reason);
        } else if let Some(reason) = self.remote_refuses_action(boltty_state::keys::Action::ToggleHelp) {
            button = button.enabled(false).tooltip(reason);
        }
        Some(self.kit.build(SCREEN, button, window, cx))
    }

    /// The pane the panel follows: the focused one (the planted fault `panel-window-wide` keeps the first it showed).
    fn help_pane(&self, window: &Window, cx: &gpui::App) -> Option<String> {
        if self.help.window.is_some() {
            return self.help_window_pane();
        }
        if self.kit.record().faults().panel_window_wide()
            && let Some(shown) = &self.help.shown
        {
            return Some(shown.clone());
        }
        self.focused_pane(window, cx)
    }

    /// The pane the help window follows: the main window's focused pane, read from the workspace, which needs no
    /// window (the planted `helpwin-not-following` keeps the pane it opened on).
    fn help_window_pane(&self) -> Option<String> {
        if self.kit.record().faults().is("helpwin-not-following")
            && let Some(pane) = &self.help.window_pane
        {
            return Some(pane.clone());
        }
        self.workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.focus.clone())
    }

    /// Fetches a pane's conversation, its cache counters and its window-full notice; again shortly while an answer is
    /// still coming in or waiting out a rate limit, and not otherwise.
    pub(super) fn help_fetch(&mut self, pane: String, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let background = cx.background_executor().clone();
            loop {
                let (pane_id, client) = (pane.clone(), client.clone());
                let (reply, compactions) = background
                    .spawn(async move {
                        let reply = client.exchange(4, "ai_conversation", &json!({"tab_id": pane_id}));
                        let compactions = client.exchange(4, "ai_compactions", &json!({"tab_id": pane_id}));
                        (reply, compactions)
                    })
                    .await;
                let reply = reply.ok();
                let turns: Vec<Value> = reply
                    .as_ref()
                    .and_then(|reply| reply["turns"].as_array().cloned())
                    .unwrap_or_default();
                let cache = reply.as_ref().map_or(Value::Null, |reply| reply["cache"].clone());
                let streaming = turns.last().is_some_and(coming);
                let keep = this
                    .update(cx, |this, cx| {
                        this.note_conversation(&pane, turns, cache, compactions.ok());
                        cx.notify();
                        (this.help.open || this.help.window.is_some()) && streaming
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
                background
                    .timer(std::time::Duration::from_millis(POLL_MS))
                    .await;
            }
        })
        .detach();
    }

    /// Keeps what a fetch of a pane's conversation found.
    pub(super) fn note_conversation(
        &mut self,
        pane: &str,
        turns: Vec<Value>,
        cache: Value,
        compactions: Option<Value>,
    ) {
        match compaction_after_question(&turns) {
            Some(line) => {
                self.help.ask_compacted.insert(pane.to_owned(), line);
            }
            None => {
                self.help.ask_compacted.remove(pane);
            }
        }
        self.help.threads.insert(pane.to_owned(), Rc::new(turns));
        self.help.caches.insert(pane.to_owned(), cache);
        if let Some(compactions) = compactions {
            match compactions["notice"].as_object() {
                Some(_) => self.help.notices.insert(pane.to_owned(), compactions["notice"].clone()),
                None => self.help.notices.remove(pane),
            };
            for record in compactions["compactions"].as_array().into_iter().flatten() {
                if let Some(summary) = record["summary"].as_str() {
                    self.help.summaries.insert(format!("{pane}:{}", record["id"]), summary.to_owned());
                }
            }
        }
    }

    /// Compact now: the pane's conversation is summarised, with the model that answered last. The session server
    /// answers when the summary is written.
    pub(super) fn compact_now(&mut self, pane: String, cx: &mut Context<Self>) {
        if self.remote.is_some() || self.help.compacting.contains(&pane) {
            return;
        }
        self.help.compacting.insert(pane.clone());
        let client = self.client.clone();
        let tab = pane.clone();
        cx.spawn(async move |this, cx| {
            let asked = cx
                .background_executor()
                .spawn(async move { client.exchange(4, "ai_compact", &json!({"tab_id": tab})) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.help.compacting.remove(&pane);
                if let Err(error) = asked {
                    this.notice = Some(format!("AI help: {}", error.message));
                }
                this.help_fetch(pane, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The palette's "Compact the conversation": for the pane that has the keyboard.
    pub(super) fn compact_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.focused_pane(window, cx) {
            self.compact_now(pane, cx);
        }
    }

    /// "View them": the messages a compaction replaced are shown under its line in the panel (the panel opens for
    /// Ask's line); a second press puts them away.
    pub(super) fn view_compaction(&mut self, pane: String, id: Value, cx: &mut Context<Self>) {
        let key = format!("{pane}:{id}");
        if self.help.viewing.as_ref() == Some(&(pane.clone(), id.clone())) && self.help.open {
            self.help.viewing = None;
            cx.notify();
            return;
        }
        self.help.viewing = Some((pane.clone(), id.clone()));
        if !self.help.open {
            self.open_help(cx);
        }
        if self.help.records.contains_key(&key) {
            cx.notify();
            return;
        }
        let client = self.client.clone();
        let args = json!({"tab_id": pane, "compaction": id});
        cx.spawn(async move |this, cx| {
            let reply = cx
                .background_executor()
                .spawn(async move { client.exchange(4, "ai_compaction_transcript", &args) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match reply {
                    Ok(reply) => {
                        let turns = reply["turns"].as_array().cloned().unwrap_or_default();
                        this.help.records.insert(key, turns);
                    }
                    Err(error) => this.notice = Some(format!("AI help: {}", error.message)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Enter in the composer: the question (or, with a block attached and nothing typed, the block's own question)
    /// goes to the session server for the pane the panel follows.
    fn help_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.help_pane(window, cx) else {
            return;
        };
        let attached = self
            .help
            .attached
            .take()
            .filter(|attached| attached.pane == pane);
        let typed = std::mem::take(&mut self.help.composer).trim().to_owned();
        let question = match (&attached, typed.is_empty()) {
            (_, false) => typed,
            (Some(block), true) if block.exit.unwrap_or(0) != 0 => WHY_FAILED.to_owned(),
            (Some(_), true) => WHAT_MEANS.to_owned(),
            (None, true) => return,
        };
        let attach = attached
            .filter(|_| !self.kit.record().faults().ask_about_unattached())
            .map(|attached| attached.block);
        let client = self.client.clone();
        let tab = pane.clone();
        cx.spawn_in(window, async move |this, cx| {
            let asked = cx
                .background_executor()
                .spawn(async move {
                    client.exchange(
                        4,
                        "ai_ask",
                        &json!({"tab_id": tab, "feature": "panel", "text": question, "attach": attach,
                                "branch": null, "model": null}),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = asked {
                    this.notice = Some(format!("AI help: {}", error.message));
                }
                this.help_fetch(pane, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// A key while the composer has the keyboard: typed text, Backspace, Enter sends, Esc gives the keyboard back.
    fn help_typed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.help.field.clone() else {
            return;
        };
        if !field.is_focused(window) {
            return;
        }
        // A key the key table never names types its character when it has one.
        let Some(chord) = chord_of(&event.keystroke) else {
            let modifiers = &event.keystroke.modifiers;
            match event.keystroke.key_char.clone().filter(|_| !modifiers.control && !modifiers.alt) {
                Some(text) => self.help.composer.push_str(&text),
                None => return,
            }
            cx.stop_propagation();
            cx.notify();
            return;
        };
        let plain = !chord.mods.ctrl && !chord.mods.alt;
        match chord.key {
            _ if is_paste(chord) => {
                let outcome = paste(&mut self.help.composer, &mut false, &clipboard_text::read(cx), &QUESTION);
                self.paste_outcome(outcome, cx);
            }
            Key::Enter if plain && !chord.mods.shift => self.help_send(window, cx),
            Key::Escape => {
                if let Some(id) = self.focused_pane(window, cx)
                    && let Some((pane, ..)) = self.panes.get(&id)
                {
                    let handle = pane.read(cx).focus_handle().clone();
                    window.focus(&handle, cx);
                }
            }
            Key::Backspace => {
                self.help.composer.pop();
            }
            _ => match event.keystroke.key_char.clone().filter(|_| plain) {
                Some(text) => self.help.composer.push_str(&text),
                None => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The panel's column, or None while it is closed (its landmarks written absent then).
    pub(super) fn help_column(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let width = self.help_width();
        if width == 0.0 {
            // A panel that went away with the keyboard in its composer (Post-AI mode came on) gives it to the pane.
            if self
                .help
                .field
                .as_ref()
                .is_some_and(|field| field.is_focused(window))
                && let Some(id) = self.focused_pane(window, cx)
                && let Some((pane, ..)) = self.panes.get(&id)
            {
                let handle = pane.read(cx).focus_handle().clone();
                window.focus(&handle, cx);
            }
            write_gone(self.kit.record(), &mut self.help.drawn, &mut self.help.drawn_lines);
            return None;
        }
        let pane = self.help_pane(window, cx);
        self.follow_pane(pane.clone(), cx);
        let look = self.help_look(false, width, pane);
        let field = self
            .help
            .field
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let main = cx.entity();
        Some(look.draw(
            &self.kit,
            field,
            (&mut self.help.drawn, &mut self.help.drawn_lines),
            main,
            window,
            cx,
        ))
    }

    /// The pane the panel shows changed: its conversation is fetched.
    fn follow_pane(&mut self, pane: Option<String>, cx: &mut Context<Self>) {
        if pane.is_some() && pane != self.help.shown {
            self.help.shown = pane.clone();
            if let Some(pane) = pane {
                self.help_fetch(pane, cx);
            }
        }
    }

    /// What the help window draws now, or None while there is none. Read after every change of the main window,
    /// outside any frame, so the help window draws again only when this changes (help_window.rs).
    pub(super) fn help_window_look(&mut self, cx: &mut Context<Self>) -> Option<HelpLook> {
        self.help.window.as_ref()?;
        let pane = self.help_window_pane();
        self.follow_pane(pane.clone(), cx);
        Some(self.help_look(true, 0.0, pane))
    }

    /// Everything the panel draws, taken from the main window: the column beside the pane (`in_window` false, at
    /// `width`) or the help window.
    fn help_look(&self, in_window: bool, width: f32, pane: Option<String>) -> HelpLook {
        let faults = self.kit.record().faults();
        // The planted `helpwin-new-thread` starts the help window on an empty conversation of its own.
        let turns = pane
            .as_ref()
            .filter(|_| !(in_window && faults.is("helpwin-new-thread")))
            .and_then(|pane| self.help.threads.get(pane))
            .cloned()
            .unwrap_or_default();
        let ai = self
            .settings
            .config()
            .map(|config| config.ai.clone())
            .unwrap_or_default();
        // The model's full name, as `[auth]/provider/model`, so the panel says whose answers these are.
        let model = ai
            .panel_model
            .clone()
            .or(ai.default.clone())
            .map(|name| ai.resolve(&name).ok().and_then(|entry| entry.full_name()).unwrap_or(name))
            .unwrap_or_default();
        let key = |pane: &String, id: &Value| format!("{pane}:{id}");
        let viewing = pane.as_ref().and_then(|pane| {
            self.help
                .viewing
                .as_ref()
                .filter(|(viewed, _)| viewed == pane && self.help.open)
                .map(|(_, id)| {
                    let records = self.help.records.get(&key(pane, id)).cloned();
                    let summary = self.help.summaries.get(&key(pane, id)).cloned();
                    (id.clone(), records.map(|turns| (summary, turns)))
                })
        });
        HelpLook {
            in_window,
            offered: self.help_offered(),
            width,
            turns,
            compacting: pane.as_ref().is_some_and(|pane| self.help.compacting.contains(pane)),
            notice: pane.as_ref().and_then(|pane| self.help.notices.get(pane)).cloned(),
            cache: pane.as_ref().and_then(|pane| self.help.caches.get(pane)).cloned(),
            attached: self
                .help
                .attached
                .as_ref()
                .filter(|attached| Some(&attached.pane) == pane.as_ref())
                .map(|attached| attached.command.clone()),
            composer: self.help.composer.clone(),
            viewing,
            model,
            context_lines: ai.number("ai_context_lines").unwrap_or(50),
            remote: self.remote.is_some(),
            colors: self.colors.clone(),
            mono: self.text.family.clone(),
            motion: self.kit.motion(),
            corners: t::corners(),
            pane,
        }
    }

    /// Retry on a turn the provider asked a long wait for: the same question again.
    pub(super) fn help_retry(&mut self, pane: String, question: String, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let tab = pane.clone();
        cx.spawn(async move |this, cx| {
            let asked = cx
                .background_executor()
                .spawn(async move {
                    client.exchange(
                        4,
                        "ai_ask",
                        &json!({"tab_id": tab, "feature": "panel", "text": question, "attach": null,
                                "branch": null, "model": null}),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = asked {
                    this.notice = Some(format!("AI help: {}", error.message));
                }
                this.help_fetch(pane, cx);
            });
        })
        .detach();
    }

    /// The line where a conversation was compacted, as Ask shows it under the input (`feature` "ask"); the panel
    /// draws the same line in its thread (`HelpLook::compaction_line`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn compaction_line(
        &self,
        pane: Option<String>,
        at: u32,
        id: Value,
        text: String,
        feature: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let main = cx.entity();
        self.help_look(false, 0.0, pane)
            .compaction_line(&self.kit, &main, at, id, text, feature, window, cx)
    }

    /// Put in input: the command goes into the pane's input in Shell mode, where Enter runs it. The planted faults
    /// `put-in-input-runs` and `panel-runs-card` (`run`) send it to the shell at once.
    fn put_in_input(
        &mut self,
        pane: Option<String>,
        command: String,
        run: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = pane else { return };
        let Some(entity) = self.panes.get(&id).map(|(entity, ..)| entity.clone()) else {
            return;
        };
        // From the help window the command goes to the main window's input, and the main window comes to the front
        // with the keyboard in that pane (the planted `helpwin-put-lost` drops it).
        let main = self.help.main_handle.filter(|main| *main != window.window_handle());
        if main.is_some() && self.kit.record().faults().is("helpwin-put-lost") {
            return;
        }
        entity.update(cx, |pane, cx| {
            pane.ask_done(
                Outcome::Command {
                    command: command.clone(),
                    explain: None,
                },
                cx,
            )
        });
        if run {
            let _ = self.client.input(&id, format!("{command}\r").as_bytes());
        }
        let handle = entity.read(cx).focus_handle().clone();
        match main {
            Some(main) => cx.defer(move |cx| {
                let _ = main.update(cx, |_, window, cx| {
                    window.activate();
                    window.focus(&handle, cx);
                });
            }),
            None => window.focus(&handle, cx),
        }
    }
}

/// Writes the panel's landmarks absent: the panel is closed, or AI features went off.
pub(super) fn write_gone(record: &ControlRecord, drawn: &mut (u32, u32), drawn_lines: &mut (u32, u32)) {
    record.landmark_absent("help-panel", 0);
    record.landmark_absent("help-header", 0);
    record.landmark_absent("help-model", 0);
    record.landmark_absent("help-composer", 0);
    for index in 0..drawn.0 {
        record.landmark_absent("help-row", index);
    }
    for index in 0..drawn.1 {
        record.landmark_absent("help-card", index);
    }
    *drawn = (0, 0);
    for index in 0..drawn_lines.0 {
        record.landmark_absent("ai-notice", index);
    }
    for index in 0..drawn_lines.1 {
        record.landmark_absent("ai-compaction-line", index);
    }
    record.landmark_absent("ai-wait", 0);
    record.landmark_absent("ai-cache-share", 0);
    *drawn_lines = (0, 0);
}

/// A compaction's replaced messages once fetched: its summary and the messages.
type Replaced = (Option<String>, Vec<Value>);

/// Everything the panel draws, taken from the main window (`MainWindow::help_look`). The column beside the pane draws
/// it in the main window's frame; the help window keeps the last one and draws again only when a new one differs, so
/// a change in the main window that the panel does not show draws no frame there.
#[derive(Clone, PartialEq)]
pub(super) struct HelpLook {
    /// Drawn in the help window rather than beside the pane.
    in_window: bool,
    /// AI features are on (the panel shows nothing otherwise).
    pub(super) offered: bool,
    /// The column's width beside the pane.
    width: f32,
    /// The pane whose conversation is shown.
    pane: Option<String>,
    turns: Rc<Vec<Value>>,
    compacting: bool,
    notice: Option<Value>,
    cache: Option<Value>,
    /// The command of the block attached to the next question.
    attached: Option<String>,
    composer: String,
    /// The compaction whose replaced messages are shown: its id, and its summary and messages once fetched.
    viewing: Option<(Value, Option<Replaced>)>,
    model: String,
    context_lines: u32,
    remote: bool,
    pub(super) colors: Colors,
    /// The terminal font, which command cards use.
    mono: SharedString,
    /// Animations on.
    pub(super) motion: bool,
    /// The Corner roundness step every control is drawn at.
    corners: t::Corners,
}

impl HelpLook {
    /// The screen the panel's controls belong to.
    fn screen(&self) -> &'static str {
        if self.in_window { HELP_SCREEN } else { SCREEN }
    }

    /// The panel, drawn with `kit` (the window's own controls and record), its composer's `field`, and the counts of
    /// row, card and line landmarks the last frame of this window wrote. Its buttons act on `main`, the main window,
    /// when pressed; drawing reads nothing of it. None while AI features are off (the landmarks written absent then).
    pub(super) fn draw(
        &self,
        kit: &Kit,
        field: FocusHandle,
        (drawn, drawn_lines): (&mut (u32, u32), &mut (u32, u32)),
        main: Entity<MainWindow>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let record = kit.record().clone();
        let in_window = self.in_window;
        let pane = self.pane.clone();
        let faults = record.faults();
        let colors = &self.colors;
        let turns: &[Value] = &self.turns;
        let screen = self.screen();

        // The header: the panel's name and model, a new conversation, Open in its own window and Close; in its own
        // window, Put back in place of the last two (the window has its own close).
        let (clear_this, close_this) = (main.clone(), main.clone());
        let clear_pane = pane.clone();
        let new = Control::new(Kind::IconButton, NEW_ID, "New conversation for this pane")
            .icon(Icon::Reset)
            .group(Group::horizontal("help-panel"))
            .on_click(move |_, cx| {
                let pane = clear_pane.clone();
                clear_this.update(cx, |this, cx| {
                    if let Some(pane) = pane {
                        let _ = this
                            .client
                            .exchange(4, "ai_clear", &json!({"tab_id": pane}));
                        this.help_fetch(pane, cx);
                    }
                });
            });
        let close = Control::new(Kind::IconButton, CLOSE_ID, "Close (Ctrl+Shift+H)")
            .icon(Icon::Close)
            .group(Group::horizontal("help-panel"))
            .on_click(move |window, cx| {
                close_this.update(cx, |this, cx| this.toggle_help(window, cx))
            });
        let compacting = self.compacting;
        let compact_this = main.clone();
        let compact_pane = pane.clone();
        let compact = Control::new(
            Kind::ButtonSmall,
            COMPACT_ID,
            if compacting { "Compacting\u{2026}" } else { "Compact now" },
        )
        .group(Group::horizontal("help-panel"))
        .enabled(!turns.is_empty() && !compacting)
        .on_click(move |_, cx| {
            let pane = compact_pane.clone();
            compact_this.update(cx, |this, cx| {
                if let Some(pane) = pane {
                    this.compact_now(pane, cx);
                }
            });
        });
        let open_this = main.clone();
        let open = Control::new(Kind::IconButton, OPEN_WINDOW_ID, OPEN_WINDOW)
            .icon(Icon::ExternalLink)
            .group(Group::horizontal("help-panel"))
            .on_click(move |window, cx| {
                open_this.update(cx, |this, cx| this.open_help_window(window, cx))
            });
        let back_this = main.clone();
        let put_back = Control::new(Kind::ButtonSmall, PUT_BACK_ID, "Put back")
            .group(Group::horizontal("help-panel"))
            .on_click(move |window, cx| back_this.update(cx, |this, cx| this.put_back(window, cx)));
        let mut header = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(t::SPACE_6))
            .h(px(t::TITLE_BAR_HEIGHT))
            .px(px(t::SPACE_8))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Help"))
            .child({
                // The model's name on one line: whole when it fits, else cut with an ellipsis and whole in its
                // tooltip (the planted `help-model-wraps` lets it wrap inside the header, as before).
                let wraps = faults.is("help-model-wraps");
                let mut fields = serde_json::Map::new();
                fields.insert(
                    "text_width".into(),
                    json!(crate::settings::shaped_width(window, &self.model, t::TEXT_UI, t::WEIGHT_REGULAR)),
                );
                record.set_landmark_text("help-model", 0, self.model.clone());
                let name = div()
                    .id("help-model")
                    .relative()
                    .min_w_0()
                    .overflow_hidden()
                    .text_size(px(t::TEXT_UI))
                    .line_height(px(t::TEXT_UI * t::INTER_LINE_SPAN))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(self.model.clone())
                    .child(record.landmark_with_fields("help-model", 0, fields))
                    .child(record.landmark_lines_field("help-model", 0, "lines", t::TEXT_UI * t::INTER_LINE_SPAN));
                if wraps {
                    name
                } else {
                    name.whitespace_nowrap()
                        .text_ellipsis()
                        .tooltip(crate::controls::tip_for(self.model.clone().into(), colors, record.clone()))
                }
            })
            .child(div().flex_1())
            .child(kit.build(screen, compact, window, cx))
            .child(kit.build(screen, new, window, cx));
        if in_window {
            header = header.child(kit.build(screen, put_back, window, cx));
        } else {
            // The planted `helpwin-no-button` leaves the button out.
            if !self.remote && !faults.is("helpwin-no-button") {
                header = header.child(kit.build(screen, open, window, cx));
            }
            header = header.child(kit.build(screen, close, window, cx));
        }
        let header = header.child(record.landmark("help-header", 0));

        let mut panel_fields = serde_json::Map::new();
        panel_fields.insert("model".into(), json!(self.model));
        // The thread: each message, what went with a question, and the cards of an answer.
        let context_lines = self.context_lines;
        let mut thread = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(t::SPACE_8))
            .p(px(t::SPACE_8));
        let mut card_index = 0u32;
        let mut rows_drawn = 0u32;
        let mut lines_drawn = 0u32;
        for (index, turn) in turns.iter().enumerate() {
            // A compaction is a line of its own, with "View them", where the conversation was compacted.
            if turn["kind"] == "compaction" {
                let text = turn["text"].as_str().unwrap_or_default().to_owned();
                thread = thread.child(self.compaction_line(
                    kit,
                    &main,
                    lines_drawn,
                    turn["compaction_id"].clone(),
                    text,
                    turn["feature"].as_str().unwrap_or("panel"),
                    window,
                    cx,
                ));
                lines_drawn += 1;
                continue;
            }
            let row_no = rows_drawn;
            rows_drawn += 1;
            let user = turn["role"] == "user";
            let raw = turn["text"].as_str().unwrap_or_default().to_owned();
            let shown = |text: &str| {
                if faults.help_raw_control_bytes() {
                    text.to_owned()
                } else {
                    pictured(text)
                }
            };
            // An answer draws as its prose with a card in place of each fenced block; the planted
            // `help-fence-lines` draws the raw answer, fences and commands included, above the cards, and
            // `cards-after-prose` draws all the prose first, then all the cards.
            let mut segments: Vec<Segment> = if user {
                Vec::new()
            } else if faults.help_fence_lines() {
                std::iter::once(Segment::Prose(shown(&raw)))
                    .chain(
                        segments_of(&raw)
                            .into_iter()
                            .filter(|segment| matches!(segment, Segment::Command(_))),
                    )
                    .collect()
            } else {
                segments_of(&raw)
                    .into_iter()
                    .map(|segment| match segment {
                        Segment::Prose(prose) => Segment::Prose(shown(&prose)),
                        command => command,
                    })
                    .collect()
            };
            let text = if user {
                raw.clone()
            } else {
                segments
                    .iter()
                    .filter_map(|segment| match segment {
                        Segment::Prose(prose) => Some(prose.as_str()),
                        Segment::Command(_) => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n")
            };
            if faults.cards_after_prose() {
                segments.sort_by_key(|segment| matches!(segment, Segment::Command(_)));
            }
            // The answer's pieces in drawn order, top to bottom: each prose stretch, and each card by its index.
            let mut next_card = card_index;
            let parts: Vec<Value> = segments
                .iter()
                .map(|segment| match segment {
                    Segment::Prose(prose) => json!({"kind": "prose", "text": prose}),
                    Segment::Command(_) => {
                        next_card += 1;
                        json!({"kind": "card", "index": next_card - 1})
                    }
                })
                .collect();
            let mut fields = serde_json::Map::new();
            if !user {
                fields.insert("parts".into(), json!(parts));
            }
            fields.insert(
                "role".into(),
                json!(if user { "user" } else { "assistant" }),
            );
            fields.insert("text".into(), json!(text));
            fields.insert("model".into(), turn["model"].clone());
            // A question draws as typed; an answer draws as its prose and cards (below), then any error.
            let mut lines = if user { vec![text.clone()] } else { Vec::new() };
            if user {
                let sent = &turn["sent"];
                let mut what = if sent["block"].is_string() {
                    format!(
                        "Output of {}",
                        sent["block_command"].as_str().unwrap_or("a block")
                    )
                } else if sent["lines"].as_u64().unwrap_or(0) > 0 {
                    format!("Last {context_lines} lines of this pane")
                } else {
                    String::new()
                };
                if faults.sent_line_missing() {
                    what.clear();
                }
                let hidden = match sent["secrets_hidden"].as_u64().unwrap_or(0) {
                    0 => String::new(),
                    1 => "1 secret hidden from the model".to_owned(),
                    n => format!("{n} secrets hidden from the model"),
                };
                lines.extend(
                    [what.clone(), hidden.clone()]
                        .into_iter()
                        .filter(|line| !line.is_empty()),
                );
                fields.insert("sent".into(), json!(what));
                fields.insert("hidden".into(), json!(hidden));
            } else if let Some(error) = turn["error"].as_str() {
                lines.push(error.to_owned());
            }
            let mut row = div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(t::SPACE_2))
                .p(px(t::SPACE_8))
                .rounded_surface(kit.record(), "help-card", t::RADIUS_MEDIUM)
                .border(px(t::BORDER_WIDTH))
                .border_color(paint(colors.border, 1.0))
                .text_size(px(t::TEXT_UI))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(record.landmark_with_fields("help-row", row_no, fields)),
                );
            for segment in segments {
                row = match segment {
                    Segment::Prose(prose) => row.child(div().child(prose)),
                    Segment::Command(command) => {
                        let card = self.help_card(kit, &main, card_index, command, window, cx);
                        card_index += 1;
                        row.child(card)
                    }
                };
            }
            let mut row = row.children(lines.into_iter().map(|line| div().child(line)));
            // An answer the provider asked a long wait for (over 60 s, not waited) carries Retry: the same question again.
            if !user && turn["retry"] == true {
                let (button_this, button_pane) = (main.clone(), pane.clone());
                let question = turns[..index]
                    .iter()
                    .rev()
                    .find(|turn| turn["role"] == "user")
                    .and_then(|turn| turn["text"].as_str())
                    .unwrap_or_default()
                    .to_owned();
                let button = Control::new(Kind::ButtonSmall, NOTICE_IDS + (index as u32).min(79), "Retry")
                    .group(Group::horizontal("help-notice"))
                    .on_click(move |_, cx| {
                        let (pane, question) = (button_pane.clone(), question.clone());
                        button_this.update(cx, |this, cx| {
                            if let Some(pane) = pane {
                                this.help_retry(pane, question, cx);
                            }
                        });
                    });
                row = row.child(div().flex().child(kit.build(screen, button, window, cx)));
            }
            thread = thread.child(row);
        }
        // A rate-limited answer waits, and says so in one line that updates, with Cancel.
        let waiting = turns
            .last()
            .filter(|turn| turn["state"] == "waiting")
            .map(|turn| (turn["wait"]["seconds_left"].as_u64().unwrap_or(0),));
        if let Some((seconds,)) = waiting {
            let text = wait_text(seconds);
            let (cancel_this, cancel_pane) = (main.clone(), pane.clone());
            let cancel = Control::new(Kind::ButtonSmall, WAIT_CANCEL_ID, "Cancel")
                .group(Group::horizontal("help-wait"))
                .on_click(move |_, cx| {
                    let pane = cancel_pane.clone();
                    cancel_this.update(cx, |this, cx| {
                        if let Some(pane) = pane {
                            let _ = this.client.exchange(4, "ai_cancel", &json!({"tab_id": pane}));
                            this.help_fetch(pane, cx);
                        }
                    });
                });
            let mut fields = serde_json::Map::new();
            fields.insert("text".into(), json!(text));
            fields.insert("seconds".into(), json!(seconds));
            fields.insert("feature".into(), json!("panel"));
            thread = thread.child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(t::SPACE_8))
                    .text_size(px(t::TEXT_UI))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(div().child(text))
                    .child(kit.build(screen, cancel, window, cx))
                    .child(div().absolute().inset_0().child(record.landmark_with_fields("ai-wait", 0, fields))),
            );
        } else {
            record.landmark_absent("ai-wait", 0);
        }
        // The conversation reached the context window with Auto-compact off: the notice, with Compact now.
        let notice = self.notice.clone();
        if let Some(notice) = &notice {
            let text = notice["text"].as_str().unwrap_or_default().to_owned();
            // The planted `notice-no-button` draws the notice with no button words.
            let label = if faults.is("notice-no-button") {
                String::new()
            } else {
                notice["button"].as_str().unwrap_or("Compact now").to_owned()
            };
            let dead = faults.is("compact-now-dead");
            let auto = faults.is("notice-sends-question");
            let (button_this, button_pane) = (main.clone(), pane.clone());
            // The planted `notice-sends-question` acts for the person: the notice's own work starts at once.
            if auto
                && let Some(pane) = pane.clone()
                && !compacting
            {
                let auto_this = main.clone();
                cx.defer(move |cx| auto_this.update(cx, |this, cx| this.compact_now(pane, cx)));
            }
            let button = Control::new(Kind::ButtonSmall, NOTICE_IDS + 79, label.clone())
                .group(Group::horizontal("help-notice"))
                .on_click(move |_, cx| {
                    if dead {
                        return;
                    }
                    let pane = button_pane.clone();
                    button_this.update(cx, |this, cx| {
                        if let Some(pane) = pane {
                            this.compact_now(pane, cx);
                        }
                    });
                });
            let mut fields = serde_json::Map::new();
            fields.insert("text".into(), json!(text));
            fields.insert("button".into(), json!(label));
            fields.insert("feature".into(), json!("panel"));
            thread = thread.child(
                div()
                    .relative()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(t::SPACE_8))
                    .text_size(px(t::TEXT_UI))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(div().min_w_0().child(text))
                    .child(kit.build(screen, button, window, cx))
                    .child(div().absolute().inset_0().child(record.landmark_with_fields("ai-notice", 0, fields))),
            );
        } else {
            record.landmark_absent("ai-notice", 0);
        }
        for index in rows_drawn..drawn.0 {
            record.landmark_absent("help-row", index);
        }
        for index in card_index..drawn.1 {
            record.landmark_absent("help-card", index);
        }
        *drawn = (rows_drawn, card_index);
        for index in lines_drawn..drawn_lines.1 {
            record.landmark_absent("ai-compaction-line", index);
        }
        *drawn_lines = (u32::from(notice.is_some()), lines_drawn);

        // The footer's line on what the last answer took from the provider's cache; none before an answer has
        // counters.
        // The planted `share-without-counters` draws the line before any answer has counters, and `share-wrong`
        // adds one point to the share.
        let cache = self
            .cache
            .as_ref()
            .filter(|cache| faults.is("share-without-counters") || cache["input"].as_u64().is_some_and(|input| input > 0))
            .cloned()
            .or_else(|| faults.is("share-without-counters").then(|| json!({"input": 0, "share": 0})))
            .map(|mut cache| {
                if faults.is("share-wrong") {
                    cache["share"] = json!(cache["share"].as_u64().unwrap_or(0) + 1);
                }
                cache
            });
        let cache_line = cache.as_ref().map(|cache| {
            let share = cache["share"].as_u64().unwrap_or(0);
            format!("{share}% of the last answer's input came from the cache")
        });
        let cache_row = cache_line.map(|text| {
            let mut fields = serde_json::Map::new();
            fields.insert("text".into(), json!(text));
            fields.insert("share".into(), cache.as_ref().map_or(Value::Null, |c| c["share"].clone()));
            div()
                .relative()
                .flex_none()
                .px(px(t::SPACE_8))
                .text_size(px(t::TEXT_STATUS))
                .text_color(paint(colors.muted_foreground, 1.0))
                .child(text)
                .child(div().absolute().inset_0().child(record.landmark_with_fields("ai-cache-share", 0, fields)))
        });
        if cache_row.is_none() {
            record.landmark_absent("ai-cache-share", 0);
        }

        // The composer: a field that takes the panel's questions.
        let focused = field.is_focused(window);
        let shown = if self.composer.is_empty() {
            "Ask a follow-up".to_owned()
        } else {
            self.composer.clone()
        };
        let composer_field = Control::new(Kind::Field, COMPOSER_ID, self.composer.clone())
            .focus(field)
            .field_text(self.composer.clone())
            .content(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(shown),
            );
        let mut composer_fields = serde_json::Map::new();
        composer_fields.insert("focused".into(), json!(focused));
        let typer = main.clone();
        let composer = div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(t::SPACE_6))
            .p(px(t::SPACE_8))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                typer.update(cx, |this, cx| this.help_typed(event, window, cx));
            })
            .children(self.attached.as_ref().map(|command| {
                div()
                    .text_size(px(t::TEXT_STATUS))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(format!("Output of {command}"))
            }))
            .child(kit.build(screen, composer_field, window, cx))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(record.landmark_with_fields("help-composer", 0, composer_fields)),
            );

        let column = div().relative().flex().flex_col().flex_none();
        let column = if in_window { column.size_full() } else { column.w(px(self.width)).h_full() };
        column
            .min_h_0()
            .overflow_hidden()
            .font_family(interface_font())
            .child(header)
            .child(thread)
            .children(cache_row)
            .child(composer)
            .child(record.landmark_with_fields("help-panel", 0, panel_fields))
            .into_any_element()
    }

    /// The line where a conversation was compacted, with "View them"; when they are viewed, the summary and the
    /// replaced messages follow, read-only. `text` is the server's line, which ends in "View them.": the words are
    /// drawn without it and the button takes its place.
    #[allow(clippy::too_many_arguments)]
    fn compaction_line(
        &self,
        kit: &Kit,
        main: &Entity<MainWindow>,
        at: u32,
        id: Value,
        text: String,
        feature: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let record = kit.record().clone();
        // The planted `line-text-wrong` says another percent; `line-missing` draws no line at all.
        let text = if record.faults().is("line-text-wrong") { other_percent(&text) } else { text };
        if record.faults().is("line-missing") {
            record.landmark_absent("ai-compaction-line", at);
            return div().into_any_element();
        }
        let viewed = self.viewing.as_ref().filter(|(viewed, _)| *viewed == id);
        let (this, view_pane, view_id) = (main.clone(), self.pane.clone(), id.clone());
        let view = Control::new(
            Kind::ButtonSmall,
            VIEW_IDS + at.min(19),
            if viewed.is_some() { "Hide them" } else { "View them" },
        )
        .group(Group::horizontal("help-compaction"))
        .on_click(move |_, cx| {
            let (pane, id) = (view_pane.clone(), view_id.clone());
            this.update(cx, |this, cx| {
                if let Some(pane) = pane {
                    this.view_compaction(pane, id, cx);
                }
            });
        });
        let mut fields = serde_json::Map::new();
        fields.insert("feature".into(), json!(feature));
        fields.insert("text".into(), json!(text));
        let muted = paint(self.colors.muted_foreground, 1.0);
        let mut line = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_4))
            .text_size(px(t::TEXT_UI))
            .text_color(muted)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(t::SPACE_8))
                    .child(div().min_w_0().child(text.trim_end_matches(" View them.").to_owned()))
                    .child(kit.build(self.screen(), view, window, cx)),
            )
            .child(div().absolute().inset_0().child(record.landmark_with_fields("ai-compaction-line", at, fields)));
        if let Some((_, Some((summary, turns)))) = viewed {
            line = line.child(compaction_record(&self.colors, summary.clone(), turns));
        }
        line.into_any_element()
    }

    /// A command card: the command, Put in input and Copy (never Run).
    fn help_card(
        &self,
        kit: &Kit,
        main: &Entity<MainWindow>,
        index: u32,
        command: String,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let faults = kit.record().faults();
        let screen = self.screen();
        let group = Group::horizontal(CARD_GROUPS[(index as usize).min(CARD_GROUPS.len() - 1)]);
        let (put_this, copy_text) = (main.clone(), command.clone());
        let put_command = command.clone();
        let put_pane = self.pane.clone();
        let runs = faults.put_in_input_runs() || faults.panel_runs_card();
        let mut put = Control::new(Kind::ButtonSmall, CARD_IDS + 3 * index, "Put in input")
            .group(group)
            .on_click(move |window, cx| {
                let (pane, command) = (put_pane.clone(), put_command.clone());
                put_this.update(cx, |this, cx| {
                    this.put_in_input(pane, command, runs, window, cx)
                });
            });
        let mut copy = Control::new(Kind::ButtonSmall, CARD_IDS + 3 * index + 1, "Copy")
            .group(group)
            .on_click(move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()))
            });
        if faults.help_card_out_of_tab_order() {
            put = put.inside(false);
            copy = copy.inside(false);
        }
        let mut buttons = div()
            .flex()
            .gap(px(t::SPACE_6))
            .child(kit.build(screen, put, window, cx))
            .child(kit.build(screen, copy, window, cx));
        if faults.help_run_button() {
            let (run_this, run_pane, run_command) = (main.clone(), self.pane.clone(), command.clone());
            let run = Control::new(Kind::ButtonSmall, CARD_IDS + 3 * index + 2, "Run")
                .group(group)
                .on_click(move |window, cx| {
                    let (pane, command) = (run_pane.clone(), run_command.clone());
                    run_this.update(cx, |this, cx| {
                        this.put_in_input(pane, command, true, window, cx)
                    });
                });
            buttons = buttons.child(kit.build(screen, run, window, cx));
        }
        let mut fields = serde_json::Map::new();
        fields.insert("command".into(), json!(command));
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_6))
            .p(px(t::SPACE_6))
            .rounded_surface(kit.record(), "help-card", t::RADIUS_MEDIUM)
            .bg(paint(self.colors.card, 1.0))
            .child(
                div()
                    .font_family(self.mono.clone())
                    .text_size(px(t::TEXT_UI))
                    .child(pictured(&command)),
            )
            .child(buttons)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(kit.record().landmark_with_fields("help-card", index, fields)),
            )
            .into_any_element()
    }
}

/// A compaction's record: what the model wrote in place of the messages, then the messages themselves.
fn compaction_record(colors: &Colors, summary: Option<String>, turns: &[Value]) -> AnyElement {
    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(t::SPACE_4))
        .p(px(t::SPACE_8))
        .rounded(px(t::RADIUS_MEDIUM))
        .border(px(t::BORDER_WIDTH))
        .border_color(paint(colors.border, 1.0))
        .text_color(paint(colors.foreground, 1.0));
    if let Some(summary) = summary {
        body = body
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Summary"))
            .child(div().child(pictured(&summary)));
    }
    for turn in turns {
        let role = turn["role"].as_str().unwrap_or("");
        // A turn is its text, or the parts of its content: text, and a word for a tool call or result.
        let text = match turn["text"].as_str() {
            Some(text) => text.to_owned(),
            None => turn["content"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|part| match part["type"].as_str() {
                    Some("tool_use") => format!("[tool call: {}]", part["name"].as_str().unwrap_or("")),
                    Some("tool_result") => "[tool result]".to_owned(),
                    _ => part["text"].as_str().unwrap_or_default().to_owned(),
                })
                .collect::<Vec<_>>()
                .join("\n"),
        };
        body = body.child(div().child(format!("{role}: {}", pictured(&text))));
    }
    body.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_bytes_are_drawn_as_their_pictures() {
        assert_eq!(
            pictured("a\u{1b}[31mb\u{7}c\nd"),
            "a\u{241b}[31mb\u{2407}c\nd"
        );
    }

    #[test]
    fn each_fenced_block_is_a_card_in_place_of_its_fences() {
        let answer = "Install it:\n\n```bash\nsudo pacman -S --needed openssl\n```\n\nThen:\n\n```bash\ncargo build -j 8\n```\n\n```\n```\nDone.\n```sh\nunclosed";
        assert_eq!(
            segments_of(answer),
            vec![
                Segment::Prose("Install it:".into()),
                Segment::Command("sudo pacman -S --needed openssl".into()),
                Segment::Prose("Then:".into()),
                Segment::Command("cargo build -j 8".into()),
                Segment::Prose("Done.".into()),
                Segment::Command("unclosed".into()),
            ]
        );
    }
}
