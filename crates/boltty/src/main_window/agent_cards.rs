//! Agent cards (editor-plan 13.4): when an agent in another tab, split or hidden pane needs you, is done, or stopped,
//! a card shows in the window's corner (the focused pane's agent shows its own notice inline, and a card goes when
//! its pane becomes the focused one)
//! (bottom right by default, `notify_corner`), and while the window is not focused a desktop notification goes out
//! too, each as Settings > Agents' Notifications rows say (`notify_needs_you`, `notify_done`, `notify_stopped`).
//!
//! What happens comes from the session server's agent events (`agent_events`, read on a connection of the window's
//! own by a background thread). A needs-you card carries the permission's or the question's own answers and answers
//! through the same operations as the Blocks card and the question bar (`agent_answer`, `question_answer`), never by
//! typing keys; it goes when the server says the request is over, however it was answered. A pane has at most one
//! needs-you card, its newest. Done and stopped cards leave after `notify_card_seconds`, paused while the pointer is
//! on them. At most three cards show, the newest nearest the corner, then "+N more". A card never takes the keyboard
//! from the prompt box: its buttons are reached like the window's other controls.
//!
//! Desktop notifications have no actions (answers are given in the window), their text is masked by the server and
//! escaped for the notification server's markup, and each pane sends at most one per kind every ten seconds. Post-AI
//! mode shows none of it.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use boltty_state::config::{NotifyCorner, NotifyWay};
use boltty_state::notifications::markup_escaped;
use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Task, Window, div, px,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, SCREEN, side_tabs::escape};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    tokens as t,
};

/// Control ids: each card's buttons, `IDS_PER_CARD` apart by its event's slot (the event id modulo `SLOTS`), so a
/// button keeps its id, and the keyboard its button, when a newer card arrives.
const CARD_IDS: u32 = 9800;
const IDS_PER_CARD: u32 = 10;
const SLOTS: u32 = 16;
/// The most cards shown at once; the rest are counted in "+N more".
const SHOWN: usize = 3;
/// A pane sends at most one desktop notification of a kind in this time.
const DESKTOP_EVERY: Duration = Duration::from_secs(10);
/// How long the poll for agent events waits on the server for one, in milliseconds (its most).
const POLL_MS: u64 = 1000;

/// What a card tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum CardKind {
    NeedsYou,
    Done,
    Stopped,
}

impl CardKind {
    fn name(self) -> &'static str {
        match self {
            CardKind::NeedsYou => "needs_you",
            CardKind::Done => "done",
            CardKind::Stopped => "stopped",
        }
    }
}

/// What a needs-you card's answers go to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Answer {
    /// An ACP permission request, by its id.
    Permission(String),
    /// A hook question, by its id.
    Question(u64),
}

/// One card.
#[derive(Clone, Debug)]
struct Card {
    /// The agent event it shows.
    event: u64,
    kind: CardKind,
    agent: String,
    pane: String,
    project: String,
    title: String,
    text: String,
    answer: Option<Answer>,
    /// The answers as (what is sent, the button's label).
    options: Vec<(String, String)>,
    /// A stopped card whose agent can be started again.
    restart: bool,
    /// For a done or stopped card: the time it has left as of `since`, and whether the pointer holds it.
    left: Duration,
    since: Instant,
    hovered: bool,
}

impl Card {
    /// The time left before a done or stopped card leaves; None for a needs-you card, which stays until answered.
    fn remaining(&self) -> Option<Duration> {
        if self.kind == CardKind::NeedsYou {
            return None;
        }
        Some(if self.hovered {
            self.left
        } else {
            self.left.saturating_sub(self.since.elapsed())
        })
    }
}

/// The window's agent cards.
#[derive(Default)]
pub(super) struct AgentCards {
    /// Oldest first.
    cards: Vec<Card>,
    started: bool,
    /// When each pane last sent a desktop notification of each kind.
    sent: HashMap<(String, CardKind), Instant>,
    /// Each card's button group name, made once per event (the record's group names live as long as the window).
    groups: HashMap<u64, &'static str>,
    /// The most card landmarks a frame has drawn: the rest are written empty.
    most: u32,
    /// The timer that draws the frame in which the next card leaves.
    timer: Option<Task<()>>,
    /// The window's connection now, for the events thread to open its next lane from after a reconnect.
    current: Arc<Mutex<Option<boltty_api::Client>>>,
}

impl AgentCards {
    /// The window talks through `client` from now on (a reconnect): the events thread's next lane comes from it.
    pub(super) fn follow_client(&self, client: &boltty_api::Client) {
        if let Ok(mut current) = self.current.lock() {
            *current = Some(client.clone());
        }
    }
}

/// An option's button label: its first letter in capitals ("yes" is "Yes").
fn capitalised(option: &str) -> String {
    let mut chars = option.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The title a permission entry with id `id` holds anywhere in an owner's agent transcript.
fn transcript_title(value: &Value, id: &str) -> Option<String> {
    match value {
        Value::Object(object) => {
            if object.get("id").and_then(Value::as_str) == Some(id)
                && let Some(title) = object.get("title").and_then(Value::as_str)
            {
                return Some(title.to_owned());
            }
            object
                .values()
                .find_map(|value| transcript_title(value, id))
        }
        Value::Array(items) => items.iter().find_map(|value| transcript_title(value, id)),
        _ => None,
    }
}

impl MainWindow {
    /// Starts reading the server's agent events, once per window, from the newest: earlier ones are not shown.
    fn start_agent_events(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.agent_cards.started = true;
        let Ok(mut lane) = self.client.fork_owner() else {
            return;
        };
        self.agent_cards.follow_client(&self.client);
        let current = Arc::clone(&self.agent_cards.current);
        let (sender, receiver) = async_channel::unbounded::<Vec<Value>>();
        let started = std::thread::Builder::new()
            .name("agent-events".into())
            .spawn(move || {
                let mut after = lane
                    .exchange(4, "agent_events", &json!({"after": 0, "timeout_ms": 0}))
                    .ok()
                    .and_then(|reply| reply["next"].as_u64())
                    .unwrap_or(0);
                while !sender.is_closed() {
                    match lane.exchange(
                        4,
                        "agent_events",
                        &json!({"after": after, "timeout_ms": POLL_MS}),
                    ) {
                        Ok(reply) => {
                            after = reply["next"].as_u64().unwrap_or(after);
                            let events = reply["events"].as_array().cloned().unwrap_or_default();
                            if !events.is_empty() && sender.send_blocking(events).is_err() {
                                return;
                            }
                        }
                        // Post-AI mode, or the server gone for a moment: ask again a little later, on a new
                        // connection once this one has closed (an update replaces the server in place).
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(POLL_MS));
                            // A new lane comes from the window's connection of now, which names this window as
                            // it does; the closed lane's own client would claim it with what it had before.
                            let now = current.lock().ok().and_then(|current| current.clone());
                            if lane.is_closed()
                                && let Some(now) = now.filter(|now| !now.is_closed())
                                && let Ok(fresh) = now.fork_owner()
                            {
                                lane = fresh;
                            }
                        }
                    }
                }
            });
        if started.is_err() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(events) = receiver.recv().await {
                if this
                    .update_in(cx, |this, window, cx| {
                        this.take_agent_events(&events, window, cx)
                    })
                    .is_err()
                {
                    return;
                }
            }
        })
        .detach();
    }

    /// How each kind is told, the cards' seconds and corner, from the settings (all of it, whatever they say, under
    /// the planted fault `setting-ignored`).
    fn notify_settings(&self) -> ([NotifyWay; 3], u32, NotifyCorner) {
        let ignored = self.kit.record().faults().is("setting-ignored");
        match self.settings.config() {
            Some(config) if !ignored => (
                [
                    config.notify_needs_you,
                    config.notify_done,
                    config.notify_stopped,
                ],
                config.notify_card_seconds,
                config.notify_corner,
            ),
            Some(config) => ([NotifyWay::CardAndDesktop; 3], 8, config.notify_corner),
            None => ([NotifyWay::CardAndDesktop; 3], 8, NotifyCorner::BottomRight),
        }
    }

    /// New agent events: cards come and go, desktop notifications go out. Nothing in Post-AI mode (the planted fault
    /// `postai-cards` lets them through).
    fn take_agent_events(&mut self, events: &[Value], window: &mut Window, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        if self.post_ai && !faults.is("postai-cards") {
            return;
        }
        for event in events {
            match event["kind"].as_str() {
                Some("resolved") if !faults.is("card-orphan") => {
                    let over = match (
                        event["permission_id"].as_str(),
                        event["question_id"].as_u64(),
                    ) {
                        (Some(id), _) => Some(Answer::Permission(id.to_owned())),
                        (None, Some(id)) => Some(Answer::Question(id)),
                        _ => None,
                    };
                    self.agent_cards
                        .cards
                        .retain(|card| card.answer.is_none() || card.answer != over);
                }
                Some("needs_you") => self.agent_event_card(event, CardKind::NeedsYou, window, cx),
                Some("done") => self.agent_event_card(event, CardKind::Done, window, cx),
                Some("stopped") => self.agent_event_card(event, CardKind::Stopped, window, cx),
                _ => {}
            }
        }
        cx.notify();
    }

    /// The card and the desktop notification for one needs-you, done or stopped event.
    fn agent_event_card(
        &mut self,
        event: &Value,
        mut kind: CardKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let faults = self.kit.record().faults();
        let exit = event["exit_code"].as_i64();
        // The planted fault `exit0-stopped` calls an agent that ended with status 0 stopped.
        if kind == CardKind::Done && exit == Some(0) && faults.is("exit0-stopped") {
            kind = CardKind::Stopped;
        }
        let (ways, seconds, _) = self.notify_settings();
        let way = match kind {
            CardKind::NeedsYou => ways[0],
            CardKind::Done => ways[1],
            CardKind::Stopped => ways[2],
        };
        let pane = event["tab_id"].as_str().unwrap_or_default().to_owned();
        let agent = event["agent"].as_str().unwrap_or("Agent").to_owned();
        let mut text = event["text"].as_str().unwrap_or_default().to_owned();
        let (answer, options) = match (
            event["permission_id"].as_str(),
            event["question_id"].as_u64(),
        ) {
            (Some(id), _) => {
                let options = event["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|option| {
                        Some((
                            option["id"].as_str()?.to_owned(),
                            option["name"].as_str()?.to_owned(),
                        ))
                    })
                    .collect();
                // The planted fault `card-unmasked` reads the title from the owner's transcript, which is not masked.
                if faults.is("card-unmasked")
                    && let Some(title) = self
                        .client
                        .exchange(4, "agent_transcript", &json!({"tab_id": pane}))
                        .ok()
                        .and_then(|reply| transcript_title(&reply, id))
                {
                    text = title;
                }
                (Some(Answer::Permission(id.to_owned())), options)
            }
            (None, Some(id)) => {
                let options = event["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|option| {
                        option
                            .as_str()
                            .map(|name| (name.to_owned(), capitalised(name)))
                    })
                    .collect();
                (Some(Answer::Question(id)), options)
            }
            _ => (None, Vec::new()),
        };
        let title = match kind {
            CardKind::NeedsYou => format!("{agent} needs you"),
            CardKind::Done => format!("{agent} is done"),
            CardKind::Stopped => match exit {
                Some(code) => format!("{agent} stopped, exit code {code}"),
                None => format!("{agent} stopped"),
            },
        };
        let project = self.pane_project_label(&pane, cx);
        // The focused pane's agent shows its own notice inline (its Blocks card, its question bar): a card is for an
        // agent in another tab, split or hidden pane.
        if way.card() && !self.pane_in_view(&pane) {
            if kind == CardKind::NeedsYou {
                // A pane keeps one needs-you card, its newest; an older request stays answerable in the pane.
                self.agent_cards
                    .cards
                    .retain(|card| !(card.kind == CardKind::NeedsYou && card.pane == pane));
            }
            // The server says whether it can start the agent again (an ACP agent, with its agent_start arguments).
            let restart = kind == CardKind::Stopped && event["restartable"] == true;
            self.agent_cards.cards.push(Card {
                event: event["id"].as_u64().unwrap_or_default(),
                kind,
                agent: agent.clone(),
                pane: pane.clone(),
                project: project.clone(),
                title: title.clone(),
                text: text.clone(),
                answer: if kind == CardKind::NeedsYou {
                    answer
                } else {
                    None
                },
                options: if kind == CardKind::NeedsYou {
                    options
                } else {
                    Vec::new()
                },
                restart,
                left: Duration::from_secs(u64::from(seconds)),
                since: Instant::now(),
                hovered: false,
            });
        }
        let unfocused = !window.is_window_active() || faults.is("desktop-when-focused");
        if way.desktop() && unfocused {
            let key = (pane.clone(), kind);
            let now = Instant::now();
            let due = faults.is("no-rate")
                || self
                    .agent_cards
                    .sent
                    .get(&key)
                    .is_none_or(|last| now.duration_since(*last) >= DESKTOP_EVERY);
            if due {
                self.agent_cards.sent.insert(key, now);
                let body = format!("{text} \u{b7} {project} \u{b7} {pane}");
                let (summary, body) = if faults.is("markup-raw") {
                    (title, body)
                } else {
                    (markup_escaped(&title), markup_escaped(&body))
                };
                boltty_core::platform::send_agent_notification(
                    &summary,
                    &body,
                    faults.is("desktop-actions"),
                );
            }
        }
    }

    /// Whether `pane` is the focused pane of the active tab, the one the person is looking at (never, under the
    /// planted fault `card-for-focused-pane`).
    fn pane_in_view(&self, pane: &str) -> bool {
        !self.kit.record().faults().is("card-for-focused-pane")
            && self
                .workspace
                .groups
                .get(self.workspace.active)
                .is_some_and(|group| group.focus == pane)
    }

    /// The label of the project or group the user put pane `pane`'s tab in, else of the project its folder is in now: as the side tabs show it when they group that project,
    /// else the project's folder name; "Other" outside any. The folder is asked of the server, so this holds also
    /// before the side tabs' look has seen the pane, and with top tabs.
    fn pane_project_label(&self, pane: &str, cx: &App) -> String {
        let placed = self.workspace.groups.iter().find(|group| group.layout.contains(pane)).and_then(|group| group.place.as_ref());
        let root = match placed {
            Some(place) => Some(std::path::PathBuf::from(place)),
            None => self.folder_project(pane),
        };
        let Some(root) = root else {
            return super::side_tabs::OTHER_GROUP.to_owned();
        };
        self.project_sections(cx)
            .into_iter()
            .find(|section| section.key.as_ref() == Some(&root))
            .map_or_else(|| escape(&super::own_places::place_name(&root)), |section| section.label)
    }

    /// The project of the folder pane `pane` works in now, asked of the server.
    fn folder_project(&self, pane: &str) -> Option<std::path::PathBuf> {
        self.client
            .exchange(3, "terminal_cwd", &json!({"tab_id": pane}))
            .ok()
            .and_then(|reply| reply["cwd"].as_str().map(std::path::PathBuf::from))
            .filter(|_| self.reads_local_disk())
            .and_then(|cwd| boltty_state::project::project_of(&cwd))
    }

    /// A card's answer button: the answer goes through the server as the Blocks card and the question bar send it
    /// (the planted faults `card-types-key` and `card-hook-keys` type into the pane), and the card goes.
    fn answer_card(&mut self, event: u64, value: String, cx: &mut Context<Self>) {
        let Some(card) = self
            .agent_cards
            .cards
            .iter()
            .find(|card| card.event == event)
            .cloned()
        else {
            return;
        };
        let faults = self.kit.record().faults();
        let hook_keys = faults.is("card-hook-keys");
        // The planted fault `card-types-key` also types the answer into the agent's prompt box, as a card that answered
        // by typing would.
        if faults.is("card-types-key")
            && matches!(card.answer, Some(Answer::Permission(_)))
            && let Some((pane, ..)) = self.panes.get(&card.pane)
        {
            let typed = value.clone();
            pane.update(cx, |pane, cx| pane.type_into_agent_prompt(&typed, cx));
        }
        let client = self.client.clone();
        cx.background_executor()
            .spawn(async move {
                match card.answer {
                    Some(Answer::Permission(permission)) => {
                        let _ = crate::request_log::exchange(
                            &client,
                            4,
                            "agent_answer",
                            &json!({"tab_id": card.pane, "permission_id": permission, "option_id": value}),
                        );
                    }
                    Some(Answer::Question(_)) if hook_keys => {
                        let _ = client.input(&card.pane, format!("{value}\n").as_bytes());
                    }
                    Some(Answer::Question(question)) => {
                        let _ = client.exchange(3, "question_answer", &json!({"question_id": question, "option": value}));
                    }
                    None => {}
                }
            })
            .detach();
        self.agent_cards.cards.retain(|card| card.event != event);
        cx.notify();
    }

    /// Open: the card's pane comes forward with the keyboard; a done or stopped card goes, a needs-you card stays until
    /// it is answered.
    fn open_card(&mut self, event: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self
            .agent_cards
            .cards
            .iter()
            .find(|card| card.event == event)
            .cloned()
        else {
            return;
        };
        if card.kind != CardKind::NeedsYou {
            self.agent_cards.cards.retain(|card| card.event != event);
        }
        let pane = card.pane.clone();
        self.act(window, cx, move |this, _, _| this.show_pane(&pane));
    }

    /// Restart: the server starts the pane's agent again as it was started (`agent_restart`), and the card goes; a
    /// failure shows in the status line.
    fn restart_card(&mut self, event: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self
            .agent_cards
            .cards
            .iter()
            .find(|card| card.event == event)
            .cloned()
        else {
            return;
        };
        self.agent_cards.cards.retain(|card| card.event != event);
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let restarted =
                cx.background_executor()
                    .spawn(async move {
                        client.exchange(4, "agent_restart", &json!({"tab_id": card.pane}))
                    })
                    .await;
            if let Err(error) = restarted {
                let _ = this.update(cx, |this, cx| {
                    this.notice = Some(format!(
                        "{} did not start again: {}",
                        card.agent, error.message
                    ));
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn dismiss_card(&mut self, event: u64, cx: &mut Context<Self>) {
        self.agent_cards.cards.retain(|card| card.event != event);
        cx.notify();
    }

    /// The pointer on a card holds its time; off it, the time runs on.
    fn hover_card(&mut self, event: u64, hovered: bool, cx: &mut Context<Self>) {
        if let Some(card) = self
            .agent_cards
            .cards
            .iter_mut()
            .find(|card| card.event == event)
            && card.hovered != hovered
        {
            if hovered {
                card.left = card.left.saturating_sub(card.since.elapsed());
            }
            card.since = Instant::now();
            card.hovered = hovered;
            cx.notify();
        }
    }

    /// Ctrl+F6 reaches the cards (editor-plan 13.4), as F6 steps between a window's parts: from a pane it goes to the
    /// window's first control as always; pressed again while the keyboard is on one of the window's controls, it goes
    /// to the newest card's first button; from a card, back to the first control. True when it went to a card.
    pub(super) fn focus_agent_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(newest) = self.agent_cards.cards.last() else {
            return false;
        };
        let Some((screen, id, _)) = self.kit.focused_control(window) else {
            return false;
        };
        let on_card = screen == SCREEN && (CARD_IDS..CARD_IDS + IDS_PER_CARD * SLOTS).contains(&id);
        if on_card {
            return false;
        }
        let Some(group) = self.agent_cards.groups.get(&newest.event).copied() else {
            return false;
        };
        self.kit
            .focus_first(SCREEN, Group::horizontal(group), window, cx);
        true
    }

    /// Under the planted fault `card-steals-enter`, Enter anywhere answers the newest needs-you card with its first
    /// option. True when the key was taken.
    pub(super) fn agent_cards_key(
        &mut self,
        chord: boltty_state::keys::Chord,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.kit.record().faults().is("card-steals-enter")
            || chord.key != boltty_state::keys::Key::Enter
        {
            return false;
        }
        let Some((event, value)) = self
            .agent_cards
            .cards
            .iter()
            .rev()
            .find(|card| card.kind == CardKind::NeedsYou)
            .and_then(|card| Some((card.event, card.options.first()?.0.clone())))
        else {
            return false;
        };
        self.answer_card(event, value, cx);
        true
    }

    /// The cards in their corner, over the panes, and their landmarks; None while none shows. Done and stopped cards
    /// whose time ran out go first (never under the planted fault `done-sticks`).
    pub(super) fn agent_cards_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.agent_cards.started {
            self.start_agent_events(window, cx);
        }
        let record = self.kit.record().clone();
        let faults = record.faults();
        // A card goes when its pane becomes the focused one: the pane shows its own notice.
        let in_view: Vec<u64> = self
            .agent_cards
            .cards
            .iter()
            .filter(|card| self.pane_in_view(&card.pane))
            .map(|card| card.event)
            .collect();
        self.agent_cards
            .cards
            .retain(|card| !in_view.contains(&card.event));
        if !faults.is("done-sticks") {
            self.agent_cards
                .cards
                .retain(|card| card.remaining().is_none_or(|left| !left.is_zero()));
        }
        // The next frame is drawn when the next card leaves.
        let next = self
            .agent_cards
            .cards
            .iter()
            .filter(|card| !card.hovered)
            .filter_map(Card::remaining)
            .min();
        self.agent_cards.timer = next.filter(|_| !faults.is("done-sticks")).map(|left| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(left + Duration::from_millis(20))
                    .await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
        });
        let (_, _, corner) = self.notify_settings();
        let total = self.agent_cards.cards.len();
        let shown = if faults.is("cards-uncapped") {
            total
        } else {
            total.min(SHOWN)
        };
        // Newest first: index 0 sits nearest the corner.
        let newest: Vec<Card> = self
            .agent_cards
            .cards
            .iter()
            .rev()
            .take(shown)
            .cloned()
            .collect();
        for index in newest.len() as u32..self.agent_cards.most {
            record.landmark_absent("event-card", index);
        }
        self.agent_cards.most = self.agent_cards.most.max(newest.len() as u32);
        let more = total - newest.len();
        if more == 0 {
            record.landmark_absent("event-cards-more", 0);
        }
        if newest.is_empty() {
            return None;
        }
        let mut items: Vec<AnyElement> = newest
            .iter()
            .enumerate()
            .map(|(index, card)| self.agent_card(card, index as u32, window, cx))
            .collect();
        if more > 0 {
            let text = format!("+{more} more");
            items.push(
                div()
                    .relative()
                    .flex_none()
                    .px(px(t::SPACE_12))
                    .py(px(t::SPACE_4))
                    .rounded_surface(self.kit.record(), "agent-card", t::AGENT_CARD_RADIUS)
                    .occlude()
                    .bg(paint(self.colors.card, 1.0))
                    .text_size(px(t::TEXT_UI))
                    .text_color(paint(self.colors.muted_foreground, 1.0))
                    .child(text.clone())
                    .child(record.landmark_with_text("event-cards-more", 0, text))
                    .into_any_element(),
            );
        }
        let mut stack = div()
            .absolute()
            .right(px(t::SPACE_16))
            .flex()
            .items_end()
            .gap(px(t::SPACE_8))
            .w(px(t::AGENT_CARD_WIDTH));
        stack = match corner {
            // Bottom right: the newest at the bottom, so the column is drawn from the farthest down.
            NotifyCorner::BottomRight => {
                items.reverse();
                stack
                    .flex_col()
                    .bottom(px(t::STATUS_HEIGHT + t::AGENT_CARDS_ABOVE_INPUT))
            }
            NotifyCorner::TopRight => stack.flex_col().top(px(t::TITLE_BAR_HEIGHT + t::SPACE_16)),
        };
        Some(stack.children(items).into_any_element())
    }

    /// One card: its title, its line, its buttons, and its landmark at `index` (0 nearest the corner).
    fn agent_card(
        &mut self,
        card: &Card,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = self.colors.clone();
        let event = card.event;
        let group: &'static str = self
            .agent_cards
            .groups
            .entry(event)
            .or_insert_with(|| Box::leak(format!("event-card:{event}").into_boxed_str()));
        let mut controls: Vec<Control> = Vec::new();
        let mut id = CARD_IDS + IDS_PER_CARD * (event % u64::from(SLOTS)) as u32;
        for (place, (value, label)) in card.options.iter().enumerate() {
            let (this, value) = (cx.entity(), value.clone());
            let mut button = Control::new(Kind::Button, id, escape(label))
                .group(Group::horizontal(group))
                .on_click(move |_, cx| {
                    let value = value.clone();
                    this.update(cx, |this, cx| this.answer_card(event, value, cx));
                });
            if place == 0 {
                button = button.primary();
            }
            controls.push(button);
            id += 1;
        }
        let this = cx.entity();
        controls.push(
            Control::new(Kind::Button, id, "Open")
                .group(Group::horizontal(group))
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.open_card(event, window, cx))
                }),
        );
        let this = cx.entity();
        controls.push(
            Control::new(Kind::Button, id + 1, "Dismiss")
                .group(Group::horizontal(group))
                .on_click(move |_, cx| this.update(cx, |this, cx| this.dismiss_card(event, cx))),
        );
        if card.restart {
            let this = cx.entity();
            controls.push(
                Control::new(Kind::Button, id + 2, "Restart")
                    .group(Group::horizontal(group))
                    .on_click(move |window, cx| {
                        this.update(cx, |this, cx| this.restart_card(event, window, cx))
                    }),
            );
        }
        let buttons: Vec<AnyElement> = controls
            .into_iter()
            .map(|control| self.kit.build(SCREEN, control, window, cx))
            .collect();
        let buttons = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(t::SPACE_6))
            .children(buttons);
        let mut fields = Map::new();
        fields.insert("kind".into(), json!(card.kind.name()));
        fields.insert("title".into(), json!(escape(&card.title)));
        fields.insert("text".into(), json!(escape(&card.text)));
        fields.insert("agent".into(), json!(escape(&card.agent)));
        fields.insert("project".into(), json!(card.project));
        fields.insert("pane".into(), json!(card.pane));
        fields.insert("event".into(), json!(card.event));
        fields.insert(
            "remaining_ms".into(),
            json!(card.remaining().map(|left| left.as_millis() as u64)),
        );
        let hover = cx.entity();
        // The border is the inner box's, so the landmark on the outer box measures the card's whole width (a
        // landmark inside a border measures the box within it).
        let inner = div()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .w_full()
            .p(px(t::SPACE_12))
            .rounded_surface(self.kit.record(), "agent-card", t::AGENT_CARD_RADIUS)
            .border_1()
            .border_color(paint(colors.border, 1.0))
            .bg(paint(colors.card, 1.0))
            .font_family(interface_font())
            .child(
                div()
                    .text_size(px(t::TEXT_TITLE))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(paint(colors.foreground, 1.0))
                    .child(escape(&card.title)),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(px(t::TEXT_UI))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(escape(&card.text)),
            )
            .child(buttons);
        div()
            .id(("event-card", event as usize))
            .relative()
            .flex_none()
            .w(px(t::AGENT_CARD_WIDTH))
            // A press on the card is the card's, never the pane's behind it.
            .occlude()
            .on_hover(move |hovered, _, cx| {
                hover.update(cx, |this, cx| this.hover_card(event, *hovered, cx))
            })
            .child(inner)
            .child(
                self.kit
                    .record()
                    .landmark_with_fields("event-card", index, fields),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_is_escaped_and_quotes_kept() {
        assert_eq!(
            markup_escaped("<a href=\"x\">y</a> & <img src=x>"),
            "&lt;a href=\"x\"&gt;y&lt;/a&gt; &amp; &lt;img src=x&gt;"
        );
        assert_eq!(capitalised("yes"), "Yes");
        let transcript = json!({"entries": [{"Permission": {"id": "t1", "title": "deploy"}}]});
        assert_eq!(
            transcript_title(&transcript, "t1").as_deref(),
            Some("deploy")
        );
        assert_eq!(transcript_title(&transcript, "t2"), None);
    }
}
