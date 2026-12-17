//! The agent view's Blocks side (Marc, Y41 C, Y45 A, Y48 A; mockups/agent-view.html): while the session server runs
//! an agent for the pane over the Agent Client Protocol, the pane draws the agent's turn as rows instead of the
//! terminal grid, with a prompt box under them. The strip over the pane (its name and the Blocks/Terminal switch) is
//! the window's, in `main_window/agent_blocks.rs`.
//!
//! - Rows, 10 apart: what you sent, what the agent wrote, a 30 high row for each tool it ran (it opens to show the
//!   output), a card for each file edit with its diff, and a card for a permission request that waits, with one
//!   button per option the agent offers. An answered, cancelled or withdrawn request is one line.
//! - Only a click on a card's button, or Enter or Space on the button that has the keyboard, answers the agent. A
//!   card never takes the keyboard: the prompt box keeps it when a card comes, and Enter there sends the prompt.
//! - The prompt box holds several lines: Shift+Enter starts a new one, Enter sends.
//! - The Terminal side shows the whole transcript as plain text.
//!
//! In Post-AI mode the pane shows its terminal again and nothing of the agent.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::atomic::{AtomicU32, Ordering},
};

use boltty_api::agent::{Entry, OptionKind, PermissionState, ToolKind, ToolStatus};
use boltty_state::{
    agent_view::{AgentView, Applied, Row},
    command_input::LineEdit,
};
use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Window, div, px, svg,
};
use serde_json::json;

use super::TerminalPane;
use crate::control_record::{Part, RoundedSurface};
use crate::{
    agent_link::AgentUpdate,
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    grid_element::colour,
    icons::Icon,
    tokens as t,
};

/// The window's screen in the control record; the agent view's controls are the main window's.
const SCREEN: &str = "main-window";
const TURN_GROUP: Group = Group::vertical("agent-turn");
const ASK_GROUP: Group = Group::horizontal("agent-ask");
pub const STRIP_GROUP: Group = Group::horizontal("agent-strip");
const TERMINAL_GROUP: Group = Group::horizontal("agent-terminal");
/// Control ids: each agent pane takes a block of its own, so two agent panes never share one.
const IDS_PER_PANE: u32 = 1000;
static NEXT_IDS: AtomicU32 = AtomicU32::new(30_000);
const FIELD_ID: u32 = 0;
const FIRST_TOOL_ID: u32 = 1;
const FIRST_OPTION_ID: u32 = 900;
pub const BLOCKS_ID: u32 = 990;
pub const TERMINAL_ID: u32 = 991;
const COPY_ALL_ID: u32 = 992;
/// The most lines of an agent's message or a tool's output a row draws: the newest ones. A longer text says how many
/// lines above it are left out, so a streaming flood stays cheap to draw.
const ROW_LINES: usize = 200;

/// Which side of the switch shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Blocks,
    Terminal,
}

/// The pane's agent, while the server runs one for it.
pub struct AgentState {
    view: AgentView,
    /// The agent tool's name, as the pane's tool is set ("claude").
    name: String,
    running: bool,
    side: Side,
    prompt: LineEdit,
    scroll: ScrollHandle,
    /// The first control id of this pane's block.
    ids: u32,
    /// Row and card landmark indices the last frame wrote, to write absent the ones a later frame drops.
    rows_written: u32,
    cards_written: u32,
    /// Permission requests already answered by the planted faults, so each is answered once.
    auto_answered: BTreeSet<String>,
    /// What the planted `always-allow-prefix-match` fault remembers: the start of each command allowed always.
    allowed_prefixes: Vec<String>,
    /// A waiting card came; under the planted `card-steals-focus` fault it takes the keyboard at the next frame.
    card_came: bool,
    /// The view's landmarks were written and stand until written absent.
    marked: bool,
    /// A card stopped waiting (answered, cancelled or withdrawn); the keyboard its button had comes back to the
    /// prompt box at the next frame.
    card_went: bool,
    /// The card went because the editor's review answered it: the keyboard stays in the editor.
    answered_in_review: bool,
    /// The agent runs a turn: from a prompt until the turn's end (or the agent's), one turn at a time as ACP has it.
    turn: bool,
    /// Prompts typed during a turn, sent together as one prompt when it ends.
    queued: Vec<String>,
    /// Tool-output landmark indices the last frame wrote (one per tool row), to write absent the ones it drops.
    tools_written: u32,
    /// Each tool's output as the agent sent it, kept only for the planted `tool-output-raw` fault.
    raw_outputs: BTreeMap<String, String>,
    /// The Terminal side's text area: its scroll, its lines as last drawn, and its line height and column width
    /// (logical px), which map the pointer to a line and a column.
    terminal_scroll: ScrollHandle,
    terminal_lines: Vec<String>,
    terminal_metrics: (f32, f32),
    /// The Terminal side's selection, from where the drag started to where it is now, as (line, column) in
    /// characters; `selecting` while the button is down.
    selection: Option<(Spot, Spot)>,
    selecting: bool,
    /// The transcript as it stands, for the editor's review of the agent's edits.
    entries: Vec<Entry>,
    /// Edits whose review the person finished (every hunk decided), by tool-call id.
    reviewed: BTreeSet<String>,
}

/// A place in the Terminal side's text: its line and the column in characters.
type Spot = (usize, usize);

impl AgentState {
    /// The text typed into the prompt box and not sent, if any.
    pub fn unsent_prompt(&self) -> Option<String> {
        let text = self.prompt.text();
        (!text.trim().is_empty()).then(|| text.to_owned())
    }

    fn new(name: String) -> Self {
        AgentState {
            view: AgentView::default(),
            name,
            running: true,
            side: Side::Blocks,
            prompt: LineEdit::default(),
            scroll: ScrollHandle::new(),
            ids: NEXT_IDS.fetch_add(IDS_PER_PANE, Ordering::Relaxed),
            rows_written: 0,
            cards_written: 0,
            auto_answered: BTreeSet::new(),
            allowed_prefixes: Vec::new(),
            card_came: false,
            marked: false,
            card_went: false,
            answered_in_review: false,
            turn: false,
            queued: Vec::new(),
            tools_written: 0,
            raw_outputs: BTreeMap::new(),
            terminal_scroll: ScrollHandle::new(),
            terminal_lines: Vec::new(),
            terminal_metrics: (t::AGENT_PROMPT_LINE, t::TEXT_UI),
            selection: None,
            selecting: false,
            entries: Vec::new(),
            reviewed: BTreeSet::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn ids(&self) -> u32 {
        self.ids
    }

    /// What the compose box needs of the agent: its name, whether it runs, whether a turn runs and whether a
    /// permission card waits.
    pub(super) fn compose_facts(&self) -> boltty_state::compose_box::Acp {
        boltty_state::compose_box::Acp {
            name: self.name.clone(),
            running: self.running,
            turn: self.turn,
            card: self.state_label() == "Needs you",
        }
    }

    /// The state the strip shows: needs you while a request waits, working while the agent runs a turn, else done,
    /// or stopped once its process ended.
    pub fn state_label(&self) -> &'static str {
        if !self.running {
            return "Stopped";
        }
        let rows = self.view.rows();
        if rows.iter().any(|row| {
            matches!(
                row,
                Row::Ask {
                    state: PermissionState::Waiting,
                    ..
                }
            )
        }) {
            "Needs you"
        } else if rows.iter().any(|row| {
            matches!(
                row,
                Row::Tool {
                    status: ToolStatus::Pending | ToolStatus::InProgress,
                    ..
                }
            )
        }) {
            "Working"
        } else {
            ""
        }
    }
}

impl TerminalPane {
    /// Whether the pane shows the agent view now: its server tab has an agent and Post-AI mode is off.
    pub fn shows_agent(&self) -> bool {
        self.agent.is_some() && !self.post_ai
    }

    /// The pane's agent while it shows, for the window's strip.
    pub fn agent(&self) -> Option<&AgentState> {
        self.agent.as_ref().filter(|_| !self.post_ai)
    }

    /// The pane's agent in Post-AI mode too, for the planted `postai-shows-agent-strip` fault.
    pub fn agent_even_in_post_ai(&self) -> Option<&AgentState> {
        self.agent.as_ref()
    }

    /// The Blocks/Terminal switch.
    pub fn set_agent_side(&mut self, side: Side, cx: &mut Context<Self>) {
        if let Some(agent) = &mut self.agent {
            agent.side = side;
            cx.notify();
        }
    }

    /// An update from the agent link.
    pub(super) fn agent_update(&mut self, update: AgentUpdate, cx: &mut Context<Self>) {
        if self.record.faults().tool_output_raw()
            && let Some(agent) = &mut self.agent
        {
            let entries: Vec<&Entry> = match &update {
                AgentUpdate::Transcript(entries, ..) => entries.iter().collect(),
                AgentUpdate::Changed(changes) => changes.iter().map(|(_, entry)| entry).collect(),
                AgentUpdate::Gone => Vec::new(),
            };
            for entry in entries {
                if let Entry::Tool { id, output, .. } = entry {
                    agent.raw_outputs.insert(id.clone(), output.clone());
                }
            }
        }
        match update {
            AgentUpdate::Transcript(entries, running, name) => {
                let agent = self
                    .agent
                    .get_or_insert_with(|| AgentState::new(name.clone()));
                agent.name = name;
                agent.running = running;
                agent.turn = running && turn_runs(&entries);
                agent.view.reset(&entries);
                agent.entries = entries;
                agent.scroll.scroll_to_bottom();
                self.agent_answer_faults(cx);
                self.agent_send_queued(cx);
            }
            AgentUpdate::Changed(changes) => {
                let Some(agent) = &mut self.agent else {
                    return;
                };
                for (index, entry) in &changes {
                    match agent.entries.len().cmp(index) {
                        std::cmp::Ordering::Greater => agent.entries[*index] = entry.clone(),
                        std::cmp::Ordering::Equal => agent.entries.push(entry.clone()),
                        std::cmp::Ordering::Less => {}
                    }
                    match entry {
                        Entry::Stopped { .. } => {
                            agent.running = false;
                            agent.turn = false;
                        }
                        Entry::TurnEnd { .. } => agent.turn = false,
                        Entry::User { .. } => agent.turn = true,
                        _ => {}
                    }
                    if matches!(
                        entry,
                        Entry::Permission {
                            state: PermissionState::Waiting,
                            ..
                        }
                    ) {
                        agent.card_came = true;
                    }
                    if matches!(
                        entry,
                        Entry::Permission {
                            state: PermissionState::Answered { .. }
                                | PermissionState::Cancelled
                                | PermissionState::Withdrawn,
                            ..
                        }
                    ) {
                        agent.card_went = true;
                    }
                    if agent.view.apply(*index, entry) == Applied::Missed {
                        // The link reads the transcript again when it misses events; until then the rows stand.
                        break;
                    }
                }
                agent.scroll.scroll_to_bottom();
                self.agent_answer_faults(cx);
                self.agent_send_queued(cx);
            }
            // The planted `postai-shows-agent-strip` fault keeps the agent's view (and so its strip) once Post-AI mode
            // ended the agent.
            AgentUpdate::Gone
                if self.post_ai && self.record.faults().postai_shows_agent_strip() => {}
            AgentUpdate::Gone => {
                self.agent_landmarks_absent();
                self.agent = None;
            }
        }
        cx.notify();
    }

    /// Sends the agent the answer `option` to its permission request `permission`.
    fn agent_answer(&self, permission: &str, option: &str, cx: &mut Context<Self>) {
        let (client, tab) = (self.client.clone(), self.tab.clone());
        let (permission, option) = (permission.to_owned(), option.to_owned());
        cx.background_executor()
            .spawn(async move {
                let _ = crate::request_log::exchange(
                    &client,
                    4,
                    "agent_answer",
                    &json!({"tab_id": tab, "permission_id": permission, "option_id": option}),
                );
            })
            .detach();
    }

    /// The planted `always-allow-prefix-match` fault: Boltty answers by itself a request whose command starts as one
    /// the person allowed always. Boltty keeps no such list; only the agent decides what its own option covers.
    fn agent_answer_faults(&mut self, cx: &mut Context<Self>) {
        if !self.record.faults().always_allow_prefix_match() {
            return;
        }
        let Some(agent) = &mut self.agent else {
            return;
        };
        let mut answers = Vec::new();
        for row in agent.view.rows() {
            if let Row::Ask {
                id,
                title,
                options,
                state: PermissionState::Waiting,
            } = row
                && !agent.auto_answered.contains(id)
                && agent
                    .allowed_prefixes
                    .iter()
                    .any(|prefix| title.starts_with(prefix))
                && let Some(option) = options.iter().find(|o| o.kind == OptionKind::AllowAlways)
            {
                answers.push((id.clone(), option.id.clone()));
            }
        }
        for (id, option) in answers {
            if let Some(agent) = &mut self.agent {
                agent.auto_answered.insert(id.clone());
            }
            self.agent_answer(&id, &option, cx);
        }
    }

    /// A person's answer from a card's button.
    fn agent_chose(&mut self, permission: &str, option: &str, cx: &mut Context<Self>) {
        if let Some(agent) = &mut self.agent
            && let Some(Row::Ask { title, options, .. }) = agent
                .view
                .rows()
                .iter()
                .find(|row| matches!(row, Row::Ask { id, .. } if id == permission))
            && options
                .iter()
                .any(|o| o.id == option && o.kind == OptionKind::AllowAlways)
        {
            let prefix: Vec<&str> = title.split_whitespace().take(2).collect();
            agent.allowed_prefixes.push(prefix.join(" "));
        }
        self.agent_answer(permission, option, cx);
    }

    /// Sends the prompt box's text to the agent and empties the box. During a turn the text waits in the queue
    /// and goes when the turn ends: the agent takes one prompt at a time.
    /// Text typed into the agent's prompt box from outside the pane (only the planted fault `card-types-key` does).
    pub fn type_into_agent_prompt(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(agent) = &mut self.agent {
            agent.prompt.insert(text);
            cx.notify();
        }
    }

    fn agent_send(&mut self, cx: &mut Context<Self>) {
        let at_once = self.record.faults().queued_prompt_sent_at_once();
        let Some(agent) = &mut self.agent else {
            return;
        };
        let text = agent.prompt.text().to_owned();
        if text.trim().is_empty() {
            return;
        }
        agent.prompt.clear();
        if agent.turn && !at_once {
            agent.queued.push(text);
            agent.scroll.scroll_to_bottom();
            return;
        }
        agent.turn = true;
        self.agent_prompt_now(text, cx);
    }

    /// Text put into the agent's prompt box for the person to send (the side shell's Send to agent); nothing is
    /// sent. With `submit` (the planted `side-shell-acp-submits`) it is sent as a prompt at once.
    pub(crate) fn agent_prompt_insert(
        &mut self,
        text: String,
        submit: bool,
        cx: &mut Context<Self>,
    ) {
        if submit {
            self.agent_prompt_text(text, cx);
            return;
        }
        let Some(agent) = &mut self.agent else {
            return;
        };
        if !agent.prompt.text().is_empty() {
            agent.prompt.insert("\n");
        }
        agent.prompt.insert(&text);
        cx.notify();
    }

    /// A prompt from the compose box: sent now, or queued while a turn runs, as from the prompt box.
    pub(super) fn agent_prompt_text(&mut self, text: String, cx: &mut Context<Self>) {
        let at_once = self.record.faults().queued_prompt_sent_at_once();
        let Some(agent) = &mut self.agent else {
            return;
        };
        if agent.turn && !at_once {
            agent.queued.push(text);
            agent.scroll.scroll_to_bottom();
            cx.notify();
            return;
        }
        agent.turn = true;
        self.agent_prompt_now(text, cx);
    }

    /// The queued prompts, as one, once the turn they waited for has ended and the agent still runs.
    fn agent_send_queued(&mut self, cx: &mut Context<Self>) {
        let Some(agent) = &mut self.agent else {
            return;
        };
        if agent.turn || !agent.running || agent.queued.is_empty() {
            return;
        }
        let text = std::mem::take(&mut agent.queued).join("\n\n");
        agent.turn = true;
        self.agent_prompt_now(text, cx);
    }

    /// Sends `text` to the agent as its next prompt.
    fn agent_prompt_now(&self, text: String, cx: &mut Context<Self>) {
        let (client, tab) = (self.client.clone(), self.tab.clone());
        cx.background_executor()
            .spawn(async move {
                let _ = crate::request_log::exchange(
                    &client,
                    4,
                    "agent_prompt",
                    &json!({"tab_id": tab, "text": text}),
                );
            })
            .detach();
    }

    /// A key while the pane shows the agent view. Typing edits the prompt box while it has the keyboard (the pane's
    /// own focus is the box's); keys for a card's buttons are the controls'. False for the zoom keys, which the pane
    /// handles as always.
    pub(super) fn agent_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let keystroke = &event.keystroke;
        let m = &keystroke.modifiers;
        let key = keystroke.key.as_str();
        if m.control && !m.alt && !m.shift && matches!(key, "=" | "+" | "-" | "0") {
            return false;
        }
        if !self.focus.is_focused(window) {
            return true;
        }
        let shift_enter_sends = self.record.faults().shift_enter_sends();
        let Some(agent) = &mut self.agent else {
            return true;
        };
        if agent.side == Side::Terminal {
            if m.control
                && m.shift
                && !m.alt
                && key == "c"
                && let Some(selection) = agent.selection
            {
                let text = selected_text(&agent.terminal_lines, selection);
                self.agent_clip(text, cx);
            }
            return true;
        }
        let edit = &mut agent.prompt;
        match key {
            "enter" if m.shift && !shift_enter_sends => edit.insert("\n"),
            "enter" if !m.control && !m.alt => {
                self.agent_send(cx);
            }
            "c" if m.control && !m.shift && !m.alt => {
                let (client, tab) = (self.client.clone(), self.tab.clone());
                cx.background_executor()
                    .spawn(async move {
                        let _ = crate::request_log::exchange(
                            &client,
                            4,
                            "agent_cancel",
                            &json!({"tab_id": tab}),
                        );
                    })
                    .detach();
            }
            "v" if m.control && m.shift => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    edit.insert(&text);
                }
            }
            "backspace" => edit.backspace(),
            "delete" => edit.delete(),
            "left" => edit.left(m.shift),
            "right" => edit.right(m.shift),
            "home" => edit.home(m.shift),
            "end" => edit.end(m.shift),
            "up" => {
                edit.vertical(false, m.shift);
            }
            "down" => {
                edit.vertical(true, m.shift);
            }
            _ => {
                if let Some(text) = keystroke
                    .key_char
                    .as_deref()
                    .filter(|_| !m.control && !m.alt && !m.platform)
                {
                    edit.insert(text);
                } else {
                    return true;
                }
            }
        }
        cx.notify();
        true
    }

    /// Writes absent every landmark of the agent view the last frames wrote: the pane stops showing it (Post-AI mode
    /// switched on, or the agent went away).
    pub(super) fn agent_landmarks_absent(&mut self) {
        let Some(agent) = &mut self.agent else {
            return;
        };
        if !agent.marked {
            return;
        }
        for index in 0..agent.rows_written {
            self.record.landmark_absent("agent-row", index);
        }
        for index in 0..agent.cards_written {
            self.record.landmark_absent("agent-card", index);
            self.record.landmark_absent("agent-card-header", index);
        }
        for index in 0..agent.tools_written {
            self.record.landmark_absent("agent-tool-output", index);
        }
        self.record.landmark_absent("agent-prompt", 0);
        self.record.landmark_absent("agent-terminal", 0);
        agent.rows_written = 0;
        agent.cards_written = 0;
        agent.tools_written = 0;
        agent.marked = false;
    }

    /// The agent view, in place of the grid and the command input.
    pub(super) fn agent_element(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let faults = self.record.faults();
        // Under the planted `card-steals-focus` fault a card that comes takes the keyboard from the prompt box.
        if let Some(agent) = &mut self.agent
            && std::mem::take(&mut agent.card_came)
            && faults.card_steals_focus()
        {
            let kit = self.kit.clone();
            window.defer(cx, move |window, cx| {
                kit.focus_first(SCREEN, ASK_GROUP, window, cx)
            });
        }
        // A card's button that had the keyboard goes with its card once answered: the keyboard comes back to the
        // prompt box (Y48 A) rather than staying nowhere. A card answered from the editor's review leaves the
        // keyboard in the editor.
        if let Some(agent) = &mut self.agent
            && std::mem::take(&mut agent.card_went)
            && !std::mem::take(&mut agent.answered_in_review)
            && self.primary
            && !self.focus.is_focused(window)
        {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        if let Some(agent) = &mut self.agent {
            agent.marked = self.primary;
        }
        let side = self.agent.as_ref().map_or(Side::Blocks, |agent| agent.side);
        let body = match side {
            Side::Blocks => self.agent_blocks(window, cx),
            Side::Terminal => self.agent_terminal(window, cx),
        };
        div()
            .id(SharedString::from(format!("agent-{}", self.tab)))
            .size_full()
            .flex()
            .flex_col()
            .key_context("Terminal")
            .on_key_down(cx.listener(Self::on_key_down))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .text_color(paint(self.colors.foreground, 1.0))
            .child(body)
            .into_any_element()
    }

    /// The rows and the prompt box.
    fn agent_blocks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let record = self.record.clone();
        let primary = self.primary;
        let takes_keys = self.focus.is_focused(window);
        let faults = record.faults();
        let Some(agent) = self.agent.as_ref() else {
            return div().into_any_element();
        };
        let ids = agent.ids;
        let name = agent.name.clone();
        let rows: Vec<Row> = agent.view.rows().to_vec();
        let scroll = agent.scroll.clone();
        let viewport = scroll.bounds();
        let mut list = div()
            .id(SharedString::from(format!("agent-rows-{}", self.tab)))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(t::AGENT_ROW_GAP))
            .px(px(t::AGENT_PROMPT_INSET))
            .py(px(t::AGENT_PROMPT_INSET))
            .overflow_y_scroll()
            .track_scroll(&scroll);
        let mut card_index = 0u32;
        let mut tool_place = 0u32;
        let mut option_place = 0u32;
        let mut shown_rows = 0u32;
        for (index, row) in rows.iter().enumerate() {
            let in_view = scroll
                .bounds_for_item(index)
                .is_none_or(|item| viewport.size.height <= px(0.0) || item.intersects(&viewport));
            let (element, card) = self.agent_row(
                row,
                &name,
                ids,
                (&mut tool_place, &mut option_place, card_index, index),
                window,
                cx,
            );
            let mut holder = div().relative().flex_none().child(element);
            if primary {
                let kind = row_kind(row);
                let (first, last) = first_and_last(&row_text(row, &name));
                let mut fields = serde_json::Map::new();
                fields.insert("kind".into(), json!(kind));
                fields.insert("text".into(), json!(first));
                fields.insert("tail".into(), json!(last));
                if in_view {
                    holder = holder.child(record.landmark_with_fields(
                        "agent-row",
                        index as u32,
                        fields,
                    ));
                } else {
                    record.set_landmark_fields("agent-row", index as u32, fields);
                    record.landmark_absent("agent-row", index as u32);
                }
                if card {
                    let card_kind = if matches!(row, Row::Edit { .. }) {
                        "edit"
                    } else {
                        "ask"
                    };
                    let mut fields = serde_json::Map::new();
                    fields.insert("kind".into(), json!(card_kind));
                    if in_view {
                        holder = holder.child(record.landmark_with_fields(
                            "agent-card",
                            card_index,
                            fields,
                        ));
                    } else {
                        record.landmark_absent("agent-card", card_index);
                        record.landmark_absent("agent-card-header", card_index);
                    }
                    card_index += 1;
                }
            }
            shown_rows = index as u32 + 1;
            list = list.child(holder);
        }
        // Prompts waiting for the turn to end, after its rows.
        let queued = self
            .agent
            .as_ref()
            .map(|agent| agent.queued.clone())
            .unwrap_or_default();
        for text in &queued {
            let index = shown_rows;
            let mut holder = div().relative().flex_none().child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(t::SPACE_2))
                    .px(px(t::SPACE_12))
                    .py(px(t::SPACE_8))
                    .rounded_surface(&self.record, "agent-view-card", t::RADIUS_LARGE)
                    .border(px(t::hairline(window.scale_factor())))
                    .border_color(paint(self.colors.border, 1.0))
                    .child(
                        div()
                            .text_size(px(t::TEXT_META))
                            .text_color(paint(self.colors.muted_foreground, 1.0))
                            .child(format!("Queued: sent when {name}'s turn ends")),
                    )
                    .child(text_lines(text, false)),
            );
            if primary {
                let (first, last) = first_and_last(text);
                let mut fields = serde_json::Map::new();
                fields.insert("kind".into(), json!("queued"));
                fields.insert("text".into(), json!(first));
                fields.insert("tail".into(), json!(last));
                holder = holder.child(record.landmark_with_fields("agent-row", index, fields));
            }
            list = list.child(holder);
            shown_rows += 1;
        }
        if primary && let Some(agent) = &mut self.agent {
            for index in shown_rows..agent.rows_written {
                record.landmark_absent("agent-row", index);
            }
            for index in card_index..agent.cards_written {
                record.landmark_absent("agent-card", index);
                record.landmark_absent("agent-card-header", index);
            }
            for index in tool_place..agent.tools_written {
                record.landmark_absent("agent-tool-output", index);
            }
            agent.rows_written = shown_rows;
            agent.cards_written = card_index;
            agent.tools_written = tool_place;
            record.landmark_absent("agent-terminal", 0);
        }
        // The planted `approval-on-focus` fault answers a waiting card as soon as one of its buttons has the keyboard.
        // Which control has it is known once the frame is drawn, so the look comes after it.
        if faults.approval_on_focus() {
            let (kit, this) = (self.kit.clone(), cx.entity());
            window.defer(cx, move |window, cx| {
                let on_card = kit.focused_control(window).is_some_and(|(screen, id, _)| {
                    screen == SCREEN && (ids + FIRST_OPTION_ID..ids + BLOCKS_ID).contains(&id)
                });
                if on_card {
                    this.update(cx, |pane, cx| {
                        if let Some((permission, option)) = pane.waiting_first_option()
                            && pane
                                .agent
                                .as_mut()
                                .is_some_and(|agent| agent.auto_answered.insert(permission.clone()))
                        {
                            pane.agent_answer(&permission, &option, cx);
                        }
                    });
                }
            });
        }
        // While the compose box is open under the pane it is the one input: it sends to the same agent, so the
        // message field steps aside until it closes. The planted `message-field-with-compose` keeps both.
        let prompt = if self.compose_open() && !faults.is("message-field-with-compose") {
            if primary {
                record.landmark_absent("agent-prompt", 0);
            }
            None
        } else {
            Some(self.agent_prompt(takes_keys, window, cx))
        };
        let review = self.review_button(ids, window, cx);
        // The message field holds the pane's focus on the Blocks side; while it steps aside the column holds it, so the
        // pane's keys (the compose box's typing among them) still have an element to reach.
        let mut column = div().size_full().flex().flex_col();
        if prompt.is_none() {
            column = column.track_focus(&self.focus);
        }
        column
            .child(list)
            .children(review)
            .children(prompt)
            .into_any_element()
    }

    /// The agent's edits waiting for review in the editor (none in Post-AI mode).
    pub fn review_edits(&self) -> Vec<boltty_state::agent_review::ReviewEdit> {
        // The planted `postai-review` keeps the review in Post-AI mode.
        let shown = !self.post_ai || self.record.faults().postai_review();
        match self.agent.as_ref().filter(|_| shown) {
            Some(agent) => {
                boltty_state::agent_review::under_review(&agent.entries, &agent.reviewed)
            }
            None => Vec::new(),
        }
    }

    /// The person decided every hunk of edit `id`: it leaves the review.
    pub fn review_done(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(agent) = &mut self.agent {
            agent.reviewed.insert(id.to_owned());
            cx.notify();
        }
    }

    /// Answers the permission of a reviewed edit, as its card's button would.
    pub fn review_answer(&mut self, permission: &str, option: &str, cx: &mut Context<Self>) {
        if let Some(agent) = &mut self.agent {
            agent.answered_in_review = true;
        }
        self.agent_answer(permission, option, cx);
    }

    /// "Review N changes" above the prompt box while the agent has edits under review; a click opens the first in
    /// the editor beside the pane. The planted fault `review-not-offered` never shows it.
    fn review_button(
        &self,
        ids: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.record.faults().review_not_offered() {
            return None;
        }
        let count: usize = self
            .review_edits()
            .iter()
            .map(|edit| edit.hunks.len())
            .sum();
        if count == 0 {
            return None;
        }
        let this = cx.entity();
        let button = Control::new(
            Kind::Button,
            ids + IDS_PER_PANE - 1,
            boltty_state::agent_review::review_label(count),
        )
        .on_click(move |_, cx| this.update(cx, |_, cx| cx.emit(super::PaneEvent::Review)));
        Some(
            div()
                .flex()
                .flex_none()
                .px(px(t::AGENT_PROMPT_INSET))
                .pt(px(t::SPACE_8))
                // The rows' own gap below it, so its border never meets the prompt box's corner.
                .pb(px(t::AGENT_ROW_GAP))
                .child(self.kit.build(SCREEN, button, window, cx))
                .into_any_element(),
        )
    }

    /// The waiting request and its first option, for the planted `approval-on-focus` fault.
    fn waiting_first_option(&self) -> Option<(String, String)> {
        self.agent
            .as_ref()?
            .view
            .rows()
            .iter()
            .find_map(|row| match row {
                Row::Ask {
                    id,
                    options,
                    state: PermissionState::Waiting,
                    ..
                } => Some((id.clone(), options.first()?.id.clone())),
                _ => None,
            })
    }

    /// One row, and whether it is drawn as a card.
    fn agent_row(
        &mut self,
        row: &Row,
        name: &str,
        ids: u32,
        places: (&mut u32, &mut u32, u32, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, bool) {
        let (tool_place, option_place, card_index, row_index) = places;
        let colors = self.colors.clone();
        let muted = paint(colors.muted_foreground, 1.0);
        let hair = t::hairline(window.scale_factor());
        let uncapped = self.record.faults().agent_redraw_all_rows();
        match row {
            Row::You { text } => (
                div()
                    .flex()
                    .flex_col()
                    .gap(px(t::SPACE_2))
                    .px(px(t::SPACE_12))
                    .py(px(t::SPACE_8))
                    .rounded_surface(&self.record, "agent-view-card", t::RADIUS_LARGE)
                    .bg(paint(colors.card, 1.0))
                    .child(
                        div()
                            .text_size(px(t::TEXT_META))
                            .text_color(muted)
                            .child("You"),
                    )
                    .child(text_lines(text, uncapped))
                    .into_any_element(),
                false,
            ),
            Row::Say { text } => (text_lines(text, uncapped), false),
            Row::Tool {
                id,
                tool,
                title,
                status,
                output,
                open,
            } => {
                let place = *tool_place;
                *tool_place += 1;
                let this = cx.entity();
                let toggle = id.clone();
                let label = format!("{} {}", tool_verb(*tool), title);
                let state = match status {
                    ToolStatus::Pending | ToolStatus::InProgress => "running",
                    ToolStatus::Completed => "",
                    ToolStatus::Failed => "failed",
                };
                let id_of_row = ids + FIRST_TOOL_ID + place;
                let mut control = Control::new(Kind::AgentRow, id_of_row, label).group(TURN_GROUP);
                // A quiet row: the kind's icon, the verb muted, the target in the terminal's face, and a hairline
                // under it instead of a box. The planted `tool-rows-boxed` keeps the bordered box with its plain label.
                let boxed = self.record.faults().is("tool-rows-boxed");
                if !boxed {
                    let (icon, icon_name) = tool_icon(*tool);
                    let family = self.text.family.clone();
                    let mut fields = serde_json::Map::new();
                    fields.insert("tool_kind".into(), json!(tool_kind_name(*tool)));
                    fields.insert("icon_name".into(), json!(icon_name));
                    fields.insert("verb".into(), json!(tool_verb(*tool)));
                    fields.insert("target".into(), json!(title));
                    fields.insert("target_family".into(), json!(family.to_string()));
                    let line = t::AGENT_TOOL_ROW_HEIGHT;
                    let content = div()
                        .flex()
                        .items_center()
                        .gap(px(t::SPACE_6))
                        .min_w_0()
                        .h(px(line))
                        .line_height(px(line))
                        .whitespace_nowrap()
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .size(px(t::ICON_SIZE_BAR))
                                .child(
                                    svg()
                                        .data(icon.svg())
                                        .size(px(t::ICON_SIZE_BAR))
                                        .text_color(muted),
                                )
                                .child(self.record.part(SCREEN, id_of_row, Part::Icon)),
                        )
                        .child(
                            div()
                                .relative()
                                .flex_none()
                                .text_color(muted)
                                .child(tool_verb(*tool))
                                .child(self.record.part(
                                    SCREEN,
                                    id_of_row,
                                    Part::Named("verb_box"),
                                )),
                        )
                        .child(
                            div()
                                .relative()
                                .min_w_0()
                                .overflow_hidden()
                                .text_ellipsis()
                                .font_family(family)
                                .text_color(paint(colors.foreground, 1.0))
                                .child(title.clone())
                                .child(self.record.part(
                                    SCREEN,
                                    id_of_row,
                                    Part::Named("target_box"),
                                )),
                        );
                    control = control.content(content).fields(fields);
                }
                let control = control
                    .checked(*open)
                    .trailing(
                        div()
                            .text_size(px(t::TEXT_META))
                            .text_color(muted)
                            .child(state),
                    )
                    .on_click(move |_, cx| {
                        let id = toggle.clone();
                        this.update(cx, |pane, cx| {
                            if let Some(agent) = &mut pane.agent {
                                agent.view.toggle_tool(&id);
                                cx.notify();
                            }
                        });
                    });
                let mut built = div()
                    .relative()
                    .child(self.kit.build(SCREEN, control, window, cx));
                if !boxed {
                    built = built.child(rule(hair, colors.border));
                }
                let mut holder = div().flex().flex_col().child(built);
                let output = if *open && !output.is_empty() {
                    self.tool_output(row, id, row_index, place, window)
                } else {
                    None
                };
                match output {
                    Some(output) => holder = holder.child(output),
                    None if self.primary => self.record.landmark_absent("agent-tool-output", place),
                    None => {}
                }
                (holder.into_any_element(), false)
            }
            Row::Edit {
                title,
                added,
                removed,
                ..
            } => {
                let header = div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(t::SPACE_8))
                    .h(px(t::AGENT_CARD_HEADER_HEIGHT))
                    .px(px(t::SPACE_12))
                    .rounded_t(px((t::painted_now(t::RADIUS_LARGE) - hair).max(0.0)))
                    .bg(paint(colors.card, 1.0))
                    .child(rule(hair, colors.border))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Edit"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_family(self.text.family.clone())
                            .child(title.clone()),
                    )
                    .child(
                        div()
                            .text_color(paint(colors.ok, 1.0))
                            .child(format!("+{added}")),
                    )
                    .child(
                        div()
                            .text_color(paint(colors.err, 1.0))
                            .child(format!("\u{2212}{removed}")),
                    );
                let lines = row.shown_lines().to_vec();
                let mut diff = div()
                    .flex()
                    .flex_col()
                    .py(px(t::SPACE_6))
                    .font_family(self.text.family.clone())
                    .text_size(px(t::TEXT_UI));
                for line in &lines {
                    let ink = match line.chars().next() {
                        Some('+') => colors.ok,
                        Some('-') => colors.err,
                        _ => colors.foreground,
                    };
                    diff = diff.child(
                        div()
                            .px(px(t::SPACE_12))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_color(paint(ink, 1.0))
                            .child(line.clone()),
                    );
                }
                if let Some(more) = row.more() {
                    diff = diff.child(
                        div()
                            .px(px(t::SPACE_12))
                            .pt(px(t::SPACE_4))
                            .font_family(interface_font())
                            .text_color(muted)
                            .child(more),
                    );
                }
                (
                    self.card(header, diff.into_any_element(), hair, card_index),
                    true,
                )
            }
            Row::Ask {
                id,
                title,
                options,
                state,
            } => {
                let keeps_card = self.record.faults().crash_keeps_card()
                    && matches!(state, PermissionState::Withdrawn);
                if !matches!(state, PermissionState::Waiting) && !keeps_card {
                    let outcome = match state {
                        PermissionState::Answered { option } => options
                            .iter()
                            .find(|o| &o.id == option)
                            .map_or_else(|| "Answered".to_owned(), |o| o.label.clone()),
                        PermissionState::Cancelled => "Cancelled".to_owned(),
                        _ => "No answer: the agent stopped".to_owned(),
                    };
                    return (
                        div()
                            .flex()
                            .gap(px(t::SPACE_8))
                            .text_color(muted)
                            .child(div().flex_none().child(outcome))
                            .child(div().min_w_0().overflow_hidden().child(title.clone()))
                            .into_any_element(),
                        false,
                    );
                }
                let header = div()
                    .relative()
                    .flex()
                    .items_center()
                    .h(px(t::AGENT_CARD_HEADER_HEIGHT))
                    .px(px(t::SPACE_12))
                    .rounded_t(px((t::painted_now(t::RADIUS_LARGE) - hair).max(0.0)))
                    .bg(paint(colors.card, 1.0))
                    .child(rule(hair, colors.border))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{name} asks")),
                    );
                let out_of_order = self.record.faults().agent_card_out_of_tab_order();
                let mut buttons = div().flex().flex_wrap().gap(px(t::SPACE_8));
                for (place, option) in options.iter().enumerate() {
                    let at = *option_place;
                    *option_place += 1;
                    let this = cx.entity();
                    let (permission, chosen) = (id.clone(), option.id.clone());
                    let mut button = Control::new(
                        Kind::ButtonSmall,
                        ids + FIRST_OPTION_ID + at,
                        option.label.clone(),
                    )
                    .group(ASK_GROUP)
                    .on_click(move |_, cx| {
                        let (permission, chosen) = (permission.clone(), chosen.clone());
                        this.update(cx, |pane, cx| pane.agent_chose(&permission, &chosen, cx));
                    });
                    if place == 0 {
                        button = button.primary();
                    }
                    if out_of_order {
                        button = button.inside(false);
                    }
                    buttons = buttons.child(self.kit.build(SCREEN, button, window, cx));
                }
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(t::SPACE_8))
                    .px(px(t::SPACE_12))
                    .py(px(t::SPACE_8))
                    .child(
                        div()
                            .font_family(self.text.family.clone())
                            .child(title.clone()),
                    )
                    .child(buttons);
                (
                    self.card(header, body.into_any_element(), hair, card_index),
                    true,
                )
            }
            Row::Stopped { .. } => (
                div()
                    .text_color(paint(colors.err, 1.0))
                    .child(stopped_text(row, name))
                    .into_any_element(),
                false,
            ),
        }
    }

    /// An open tool row's output under its control: the first `DIFF_ROWS` lines (masked by the view, control bytes as
    /// pictures) in the terminal's font and colour on the pane's own ground, and a row for the rest, as a long diff is
    /// cut. Under the planted `tool-output-raw` fault the output as the agent sent it, whole.
    fn tool_output(
        &self,
        row: &Row,
        id: &str,
        row_index: usize,
        place: u32,
        window: &mut Window,
    ) -> Option<AnyElement> {
        let (lines, more): (Vec<String>, Option<String>) = if self.record.faults().tool_output_raw()
        {
            let raw = self.agent.as_ref()?.raw_outputs.get(id)?;
            let raw = raw.strip_suffix('\n').unwrap_or(raw);
            (raw.split('\n').map(str::to_owned).collect(), None)
        } else {
            let lines = row.output_lines().into_iter().map(str::to_owned).collect();
            (lines, row.more())
        };
        if lines.is_empty() {
            return None;
        }
        let line = t::AGENT_PROMPT_LINE;
        let mut area = div()
            .relative()
            .flex()
            .flex_col()
            .py(px(t::SPACE_6))
            .font_family(self.text.family.clone())
            .text_size(px(t::TEXT_UI))
            .line_height(px(line))
            .text_color(colour(self.palette.foreground));
        for text in &lines {
            area = area.child(
                div()
                    .flex_none()
                    .h(px(line))
                    .px(px(t::SPACE_12))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(text.clone()),
            );
        }
        if let Some(more) = &more {
            area = area.child(
                div()
                    .flex_none()
                    .h(px(line))
                    .px(px(t::SPACE_12))
                    .font_family(interface_font())
                    .text_color(paint(self.colors.muted_foreground, 1.0))
                    .child(more.clone()),
            );
        }
        if !self.primary {
            return Some(area.into_any_element());
        }
        // The lines in view: where the row was laid out last frame, against the list's viewport. Before the first
        // layout every line counts as in view.
        let scroll = &self.agent.as_ref()?.scroll;
        let viewport = scroll.bounds();
        let area_top = scroll
            .bounds_for_item(row_index)
            .filter(|_| viewport.size.height > px(0.0))
            .map(|item| f32::from(item.origin.y) + t::AGENT_TOOL_ROW_HEIGHT);
        let scale = window.scale_factor();
        let row_tops: Vec<i64> = (0..lines.len())
            .filter_map(|i| {
                let top = t::SPACE_6 + i as f32 * line;
                let shown = area_top.is_none_or(|area_top| {
                    let y = area_top + top;
                    y + line > f32::from(viewport.origin.y)
                        && y < f32::from(viewport.origin.y + viewport.size.height)
                });
                shown.then(|| (top * scale).round() as i64)
            })
            .collect();
        let mut fields = serde_json::Map::new();
        fields.insert("lines".into(), json!(lines));
        fields.insert("more".into(), json!(more.unwrap_or_default()));
        fields.insert("row_tops".into(), json!(row_tops));
        Some(
            area.child(
                self.record
                    .landmark_with_fields("agent-tool-output", place, fields),
            )
            .into_any_element(),
        )
    }

    /// Puts `text` on the clipboard from the Terminal side; the planted `terminal-copy-wrong` fault leaves out its
    /// last line.
    fn agent_clip(&self, text: String, cx: &mut Context<Self>) {
        let text = if self.record.faults().terminal_copy_wrong() {
            without_last_line(&text)
        } else {
            text
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    /// The Terminal side's line and column under the pointer at `position`, clamped to the text.
    fn terminal_spot(&self, position: Point<Pixels>) -> Option<Spot> {
        let agent = self.agent.as_ref()?;
        let (line, advance) = agent.terminal_metrics;
        let bounds = agent.terminal_scroll.bounds();
        let offset = agent.terminal_scroll.offset();
        let y = f32::from(position.y - bounds.origin.y - offset.y) - t::PANE_PADDING;
        let x = f32::from(position.x - bounds.origin.x - offset.x) - t::PANE_PADDING;
        let last = agent.terminal_lines.len().checked_sub(1)?;
        let row = ((y / line).floor().max(0.0) as usize).min(last);
        let length = agent.terminal_lines[row].chars().count();
        let column = ((x / advance.max(1.0)).round().max(0.0) as usize).min(length);
        Some((row, column))
    }

    /// A press on the Terminal side's text: the pane takes the keyboard (for Ctrl+Shift+C) and a selection starts.
    fn terminal_press(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let spot = self.terminal_spot(position);
        if let Some(agent) = &mut self.agent {
            agent.selection = spot.map(|spot| (spot, spot));
            agent.selecting = spot.is_some();
        }
        cx.notify();
    }

    /// The pointer moved with the button down, or let go: the selection's end follows it.
    fn terminal_drag(&mut self, position: Point<Pixels>, done: bool, cx: &mut Context<Self>) {
        let spot = self.terminal_spot(position);
        let Some(agent) = &mut self.agent else {
            return;
        };
        if !agent.selecting {
            return;
        }
        if let (Some(spot), Some((anchor, _))) = (spot, agent.selection) {
            agent.selection = Some((anchor, spot));
        }
        if done {
            agent.selecting = false;
        }
        cx.notify();
    }

    /// A card: its header band (the `agent-card-header` landmark of the card's index, set by the caller's holder)
    /// and its body, framed with the large radius.
    fn card(&self, header: gpui::Div, body: AnyElement, hair: f32, index: u32) -> AnyElement {
        let header = if self.primary {
            header.child(self.record.landmark("agent-card-header", index))
        } else {
            header
        };
        div()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_surface(&self.record, "agent-view-card", t::RADIUS_LARGE)
            .border(px(hair))
            .border_color(paint(self.colors.border, 1.0))
            .bg(paint(self.colors.card, 1.0))
            .child(header)
            .child(body)
            .into_any_element()
    }

    /// The prompt box: a field of as many lines as its text, 12 in from the pane's sides and bottom.
    fn agent_prompt(
        &mut self,
        takes_keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(agent) = self.agent.as_ref() else {
            return div().into_any_element();
        };
        let colors = self.colors.clone();
        let text = agent.prompt.text().to_owned();
        let caret_at = agent.prompt.cursor();
        let name = agent.name.clone();
        let ids = agent.ids;
        let lines = text.split('\n').count().max(1);
        let height = t::FIELD_HEIGHT + (lines - 1) as f32 * t::AGENT_PROMPT_LINE;
        let caret = |window: &Window| {
            div()
                .flex_none()
                .w(px(t::hairline(window.scale_factor())))
                .h(px(t::CARET_HEIGHT))
                .bg(paint(colors.foreground, 1.0))
        };
        let mut content = div().flex().flex_col().w_full().py(px(t::SPACE_6));
        if text.is_empty() {
            content = content.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(t::AGENT_PROMPT_LINE))
                    .children(takes_keys.then(|| caret(window)))
                    .child(
                        div()
                            .text_color(paint(colors.muted_foreground, 1.0))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .child(format!(
                                "Message {name} \u{b7} Enter sends, Shift+Enter starts a new line"
                            )),
                    ),
            );
        } else {
            let mut start = 0;
            for line in text.split('\n') {
                let end = start + line.len();
                let mut row = div()
                    .flex()
                    .items_center()
                    .h(px(t::AGENT_PROMPT_LINE))
                    .whitespace_nowrap();
                if takes_keys && (start..=end).contains(&caret_at) {
                    let split = caret_at - start;
                    row = row
                        .child(line[..split].to_owned())
                        .child(caret(window))
                        .child(line[split..].to_owned());
                } else {
                    row = row.child(line.to_owned());
                }
                content = content.child(row);
                start = end + 1;
            }
        }
        let field = Control::new(Kind::Field, ids + FIELD_ID, format!("Message {name}"))
            .focus(self.focus.clone())
            .field_text(text.clone())
            .height(height)
            .content(content);
        let mut fields = serde_json::Map::new();
        fields.insert("text".into(), json!(text));
        fields.insert("takes_keys".into(), json!(takes_keys));
        // The field is the prompt's only frame: the box around it keeps its place and size but draws nothing. The
        // planted `message-field-double-ring` draws the box's own plate and ring around the field again.
        let mut boxed = div()
            .relative()
            .flex_none()
            .mx(px(t::AGENT_PROMPT_INSET))
            .mb(px(t::AGENT_PROMPT_INSET))
            .p(px(t::SPACE_4))
            .rounded_surface(&self.record, "agent-prompt", t::RADIUS_LARGE)
            .child(self.kit.build(SCREEN, field, window, cx));
        if self.record.faults().is("message-field-double-ring") {
            boxed = boxed.bg(paint(colors.card, 1.0)).child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(t::painted_now(t::RADIUS_LARGE)))
                    .border(px(t::hairline(window.scale_factor())))
                    .border_color(paint(colors.input, 1.0)),
            );
        }
        if self.primary {
            boxed = boxed.child(self.record.landmark_with_fields("agent-prompt", 0, fields));
        }
        boxed.into_any_element()
    }

    /// The Terminal side: the whole transcript as plain text (Y45 A), one line per row in the terminal's font, with a
    /// "Copy all" button over it. A drag over the text selects it and Ctrl+Shift+C copies the selection.
    fn agent_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let empty = self.record.faults().terminal_side_empty();
        let scale = window.scale_factor();
        // The grid's line height, whole device px, and the font's advance of 'm', as the grid measures its cells.
        let line = (self.text.size * self.text.line_height * scale)
            .round()
            .max(1.0)
            / scale;
        let mut font = gpui::font(self.text.family.clone());
        font.features = gpui::FontFeatures::disable_ligatures();
        let font_id = window.text_system().resolve_font(&font);
        let advance = window
            .text_system()
            .advance(font_id, px(self.text.size), 'm')
            .map_or(self.text.size, |advance| f32::from(advance.width));
        let primary = self.primary;
        let record = self.record.clone();
        let Some(agent) = self.agent.as_mut() else {
            return div().into_any_element();
        };
        let text = if empty {
            String::new()
        } else {
            let mut text = transcript_text(agent.view.rows(), &agent.name);
            for queued in &agent.queued {
                text.push_str(&format!("Queued: {queued}\n"));
            }
            text
        };
        if primary {
            for index in 0..agent.rows_written {
                record.landmark_absent("agent-row", index);
            }
            for index in 0..agent.cards_written {
                record.landmark_absent("agent-card", index);
                record.landmark_absent("agent-card-header", index);
            }
            for index in 0..agent.tools_written {
                record.landmark_absent("agent-tool-output", index);
            }
            agent.rows_written = 0;
            agent.cards_written = 0;
            agent.tools_written = 0;
            record.landmark_absent("agent-prompt", 0);
        }
        let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        if agent.terminal_lines != lines {
            agent.selection = None;
            agent.selecting = false;
        }
        agent.terminal_lines = lines.clone();
        agent.terminal_metrics = (line, advance);
        let selection = agent
            .selection
            .map(|(a, b)| if b < a { (b, a) } else { (a, b) });
        let scroll = agent.terminal_scroll.clone();
        let ids = agent.ids;
        let highlight = colour(self.palette.selection);
        let mut column = div().flex().flex_col();
        for (index, text) in lines.iter().enumerate() {
            let mut row = div()
                .relative()
                .flex_none()
                .h(px(line))
                .line_height(px(line))
                .whitespace_nowrap();
            if let Some((start, end)) = selection
                && (start.0..=end.0).contains(&index)
            {
                let from = if index == start.0 { start.1 } else { 0 };
                let to = if index == end.0 {
                    end.1
                } else {
                    text.chars().count()
                };
                if to > from {
                    row = row.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left(px(from as f32 * advance))
                            .w(px((to - from) as f32 * advance))
                            .bg(highlight),
                    );
                }
            }
            column = column.child(row.child(div().relative().child(text.clone())));
        }
        let area = div()
            .id(SharedString::from(format!("agent-terminal-{}", self.tab)))
            // The prompt box holds the pane's focus on the Blocks side; here the text does, so its keys (Ctrl+Shift+C,
            // and the window's own shortcuts) have an element to reach.
            .track_focus(&self.focus)
            .size_full()
            .p(px(t::PANE_PADDING))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .font(font)
            .text_size(px(self.text.size))
            .text_color(colour(self.palette.foreground))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|pane, event: &MouseDownEvent, window, cx| {
                    pane.terminal_press(event.position, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(|pane, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    pane.terminal_drag(event.position, false, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|pane, event: &MouseUpEvent, _, cx| {
                    pane.terminal_drag(event.position, true, cx);
                }),
            )
            .child(column);
        let this = cx.entity();
        let copy_all = Control::new(Kind::ButtonSmall, ids + COPY_ALL_ID, "Copy all")
            .group(TERMINAL_GROUP)
            .on_click(move |_, cx| {
                this.update(cx, |pane, cx| {
                    if let Some(agent) = &pane.agent {
                        let text = agent.terminal_lines.join("\n");
                        pane.agent_clip(text, cx);
                    }
                });
            });
        let bar = div()
            .flex_none()
            .flex()
            .justify_end()
            .px(px(t::PANE_PADDING))
            .pt(px(t::SPACE_8))
            .child(self.kit.build(SCREEN, copy_all, window, cx));
        let mut holder = div().relative().flex_1().min_h_0().child(area);
        if primary {
            // Where each line in view is: the area's layout of the last frame, its scroll and the line height. Until
            // the area has been laid out once, one more frame is asked for.
            let bounds = scroll.bounds();
            let height = f32::from(bounds.size.height);
            if height <= 0.0 {
                window.request_animation_frame();
            }
            let top = t::PANE_PADDING + f32::from(scroll.offset().y);
            let mut first = None;
            let mut row_tops = Vec::new();
            for index in 0..lines.len() {
                let y = top + index as f32 * line;
                if height <= 0.0 || (y >= 0.0 && y + line <= height + 0.5) {
                    first.get_or_insert(index);
                    row_tops.push((y * scale).round() as i64);
                }
            }
            let mut fields = serde_json::Map::new();
            fields.insert("row_tops".into(), json!(row_tops));
            fields.insert("first".into(), json!(first.unwrap_or(0)));
            fields.insert(
                "left".into(),
                json!(((f32::from(bounds.origin.x) + t::PANE_PADDING) * scale).round() as i64),
            );
            record.set_landmark_fields("agent-terminal", 0, fields);
            holder = holder.child(record.landmark_with_text("agent-terminal", 0, text));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .child(holder)
            .into_any_element()
    }
}

/// The hairline under a header band, drawn over the band's bottom edge so the band keeps its whole height.
fn rule(hair: f32, color: boltty_state::themes::Color) -> AnyElement {
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(px(hair))
        .bg(paint(color, 1.0))
        .into_any_element()
}

/// Whether the transcript ends in a running turn: a prompt after the last turn end or stop.
fn turn_runs(entries: &[Entry]) -> bool {
    entries
        .iter()
        .rev()
        .find_map(|entry| match entry {
            Entry::User { .. } => Some(true),
            Entry::TurnEnd { .. } | Entry::Stopped { .. } => Some(false),
            _ => None,
        })
        .unwrap_or(false)
}

/// The row's kind as the control record names it.
fn row_kind(row: &Row) -> &'static str {
    match row {
        Row::You { .. } => "you",
        Row::Say { .. } => "say",
        Row::Tool { .. } => "tool",
        Row::Edit { .. } => "edit",
        Row::Ask { .. } => "ask",
        Row::Stopped { .. } => "stopped",
    }
}

/// What a tool row's label starts with, by the tool's kind (the mockup's "Searched status-count").
fn tool_verb(tool: ToolKind) -> &'static str {
    match tool {
        ToolKind::Read => "Read",
        ToolKind::Edit => "Edited",
        ToolKind::Delete => "Deleted",
        ToolKind::Move => "Moved",
        ToolKind::Search => "Searched",
        ToolKind::Execute => "Ran",
        ToolKind::Think => "Thought",
        ToolKind::Fetch => "Fetched",
        ToolKind::Other => "Used",
    }
}

/// The tool's kind as the Agent Client Protocol names it.
fn tool_kind_name(tool: ToolKind) -> &'static str {
    match tool {
        ToolKind::Read => "read",
        ToolKind::Edit => "edit",
        ToolKind::Delete => "delete",
        ToolKind::Move => "move",
        ToolKind::Search => "search",
        ToolKind::Execute => "execute",
        ToolKind::Think => "think",
        ToolKind::Fetch => "fetch",
        ToolKind::Other => "other",
    }
}

/// The icon a tool row draws for the tool's kind, and its Lucide name for the record; each kind has its own.
fn tool_icon(tool: ToolKind) -> (Icon, &'static str) {
    match tool {
        ToolKind::Read => (Icon::File, "file"),
        ToolKind::Edit => (Icon::Edit, "square-pen"),
        ToolKind::Delete => (Icon::Eraser, "eraser"),
        ToolKind::Move => (Icon::ExternalLink, "external-link"),
        ToolKind::Search => (Icon::Search, "search"),
        ToolKind::Execute => (Icon::Terminal, "square-terminal"),
        ToolKind::Think => (Icon::Message, "message-square"),
        ToolKind::Fetch => (Icon::Link, "link"),
        ToolKind::Other => (Icon::More, "ellipsis"),
    }
}

/// "claude stopped (exit 1)", or the reason the session broke.
fn stopped_text(row: &Row, name: &str) -> String {
    match row {
        Row::Stopped {
            error: Some(error), ..
        } => format!("{name} stopped: {error}"),
        Row::Stopped {
            exit: Some(code), ..
        } => format!("{name} stopped (exit {code})"),
        _ => format!("{name} stopped"),
    }
}

/// The row's words as the record carries them.
fn row_text(row: &Row, name: &str) -> String {
    match row {
        Row::You { text } | Row::Say { text } => text.clone(),
        Row::Tool { tool, title, .. } => format!("{} {}", tool_verb(*tool), title),
        Row::Edit { title, .. } | Row::Ask { title, .. } => title.clone(),
        Row::Stopped { .. } => stopped_text(row, name),
    }
}

/// The first and last lines of `text`, each cut to 200 characters.
fn first_and_last(text: &str) -> (String, String) {
    let cut = |line: &str| line.chars().take(200).collect::<String>();
    let trimmed = text.trim_end_matches('\n');
    let first = trimmed.lines().next().unwrap_or_default();
    let last = trimmed.lines().last().unwrap_or_default();
    (cut(first), cut(last))
}

/// The transcript as the Terminal side shows it: each row as text, a tool's output and an edit's diff under it.
fn transcript_text(rows: &[Row], name: &str) -> String {
    let mut out = String::new();
    for row in rows {
        match row {
            Row::You { text } => out.push_str(&format!("You: {text}\n")),
            Row::Say { text } => {
                out.push_str(text);
                if !text.ends_with('\n') {
                    out.push('\n');
                }
            }
            Row::Tool { output, .. } => {
                out.push_str(&row_text(row, name));
                out.push('\n');
                for line in output.lines() {
                    out.push_str(&format!("  {line}\n"));
                }
            }
            Row::Edit {
                path,
                added,
                removed,
                diff,
                ..
            } => {
                out.push_str(&format!("Edit {path} (+{added} \u{2212}{removed})\n"));
                for line in diff {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            Row::Ask {
                title,
                options,
                state,
                ..
            } => {
                let labels: Vec<&str> = options.iter().map(|o| o.label.as_str()).collect();
                let state = match state {
                    PermissionState::Waiting => "waiting".to_owned(),
                    PermissionState::Answered { option } => options
                        .iter()
                        .find(|o| &o.id == option)
                        .map_or_else(|| option.clone(), |o| o.label.clone()),
                    PermissionState::Cancelled => "cancelled".to_owned(),
                    PermissionState::Withdrawn => "withdrawn".to_owned(),
                };
                out.push_str(&format!(
                    "{name} asks: {title} [{}] ({state})\n",
                    labels.join(" / ")
                ));
            }
            Row::Stopped { .. } => {
                out.push_str(&stopped_text(row, name));
                out.push('\n');
            }
        }
    }
    out
}

/// The text from one place to another of `lines` (in either order), its lines joined by newlines.
fn selected_text(lines: &[String], (a, b): (Spot, Spot)) -> String {
    let (start, end) = if b < a { (b, a) } else { (a, b) };
    let mut out = String::new();
    for (index, line) in lines.iter().enumerate().take(end.0 + 1).skip(start.0) {
        let from = if index == start.0 { start.1 } else { 0 };
        let to = if index == end.0 {
            end.1
        } else {
            line.chars().count()
        };
        if index > start.0 {
            out.push('\n');
        }
        out.extend(line.chars().skip(from).take(to.saturating_sub(from)));
    }
    out
}

/// `text` without its last line (a final newline ends that line), for the planted `terminal-copy-wrong` fault.
fn without_last_line(text: &str) -> String {
    let body = text.strip_suffix('\n').unwrap_or(text);
    body.rfind('\n')
        .map_or_else(String::new, |at| text[..=at].to_owned())
}

/// The newest `ROW_LINES` lines of `text` (all of them when `all`), with a line saying how many are left out.
fn last_lines(text: &str, all: bool) -> (Option<String>, Vec<String>) {
    let lines: Vec<&str> = text.trim_end_matches('\n').split('\n').collect();
    if all || lines.len() <= ROW_LINES {
        return (None, lines.into_iter().map(str::to_owned).collect());
    }
    let hidden = lines.len() - ROW_LINES;
    (
        Some(format!("{hidden} earlier lines not shown")),
        lines[hidden..]
            .iter()
            .map(|line| (*line).to_owned())
            .collect(),
    )
}

/// An agent's text, its lines wrapping.
fn text_lines(text: &str, all: bool) -> AnyElement {
    let (left_out, lines) = last_lines(text, all);
    let mut column = div().flex().flex_col();
    if let Some(left_out) = left_out {
        column = column.child(div().opacity(t::DISABLED_OPACITY).child(left_out));
    }
    for line in lines {
        column = column.child(div().min_h(px(t::AGENT_PROMPT_LINE)).child(line));
    }
    column.into_any_element()
}
