//! The question before a close that would end something (mockups/close-confirm.html, "Rules: when it asks").
//!
//! Closing a pane or a tab asks first when a running command, a background or stopped job, an agent, a compose
//! draft or text typed into an agent's prompt would be lost; an idle shell, a finished or exited program and the
//! programs on the "Close without asking" list close at once. At the moment of the close the window asks the session
//! server what runs in each pane, never what it last drew; when the server does not answer the question says so and
//! nothing closes.
//!
//! Closing the window leaves every program running in the session server, so it asks only about what the window
//! alone holds and would take with it: compose drafts and text in an agent's prompt, in every tab. The server is not
//! asked for that.
//!
//! The question names what ends, each with its state, lies over only what will close and takes the keyboard: no key
//! and no mouse event reaches a program while it shows. The keyboard starts on Keep it, so Enter and Escape keep;
//! a second, separate press of Ctrl+Shift+W closes, and a held key that repeats does nothing. It stays true: a
//! command that ends is shown as finished and nothing closes by itself. A shell that ends by itself (`exit`,
//! Ctrl+D) and an agent's own request over the socket are not asked about.

use std::time::{Duration, Instant};

use boltty_api::Client;
use boltty_state::keys::{Action, Chord, Key, Mods, action_for};
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, KeyDownEvent, ParentElement, Styled, Window, div,
    px,
};
use serde_json::{Value, json};

use super::{MainWindow, SCREEN, chord_of, close_guard::Route};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    request_log, tokens as t,
};

/// The question's two buttons, one group so the arrow keys step between them.
pub(super) const GROUP: Group = Group::horizontal("close-question");
/// Control ids of the buttons.
pub(super) const ASK_IDS: u32 = 9650;
/// How long the window waits for the server before it says it got no answer.
const SILENT_AFTER: Duration = Duration::from_millis(1200);
/// How often a showing question asks the server again.
const LOOK_EVERY: Duration = Duration::from_millis(900);
/// The card's width.
pub(super) const CARD_WIDTH: f32 = 440.0;
/// Rows drawn before "and N more" (the record always lists all of them).
pub(super) const ROWS_DRAWN: usize = 14;
/// The longest a row's name may be drawn.
const NAME_CHARS: usize = 60;
const LAST_TEXT: &str =
    "This is the last pane: the window closes with it, and nothing is left running.";
const SILENT_TEXT: &str =
    "The session server did not answer, so something may still be running here.";
const DRAFT_TEXT: &str = "Drafts are never saved to disk.";
const KEPT_TEXT: &str = "Your panes keep running and come back with the next window.";

/// What a close covers, which names the question and its second button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Scope {
    /// One pane (or, with several, a pane close that spans them).
    Pane,
    /// A tab, by the name its side row or title bar tab shows.
    Tab(String),
    /// The window, by its own close.
    Window,
}

/// One process of a pane's session, as the server's `close_info` lists it.
#[derive(Clone, Debug)]
struct Member {
    pid: i64,
    name: String,
    argv: Vec<String>,
    state: char,
    foreground: bool,
    seconds: u64,
}

impl Member {
    fn from_json(value: &Value) -> Option<Self> {
        Some(Member {
            pid: value["pid"].as_i64()?,
            name: value["name"].as_str()?.to_owned(),
            argv: value["argv"]
                .as_array()
                .map(|args| {
                    args.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            state: value["state"].as_str()?.chars().next()?,
            foreground: value["foreground"].as_bool()?,
            seconds: value["seconds"].as_u64().unwrap_or(0),
        })
    }
}

/// What the server said about one pane: its processes and the title a program set.
struct Seen {
    pane: String,
    members: Vec<Member>,
    title: Option<String>,
}

/// One thing that would end: its pane, what it is called, and its state line.
#[derive(Clone, Debug)]
struct Item {
    pane: String,
    /// Tells the same thing apart from one look to the next.
    key: String,
    who: String,
    state: String,
    /// When the thing was last seen running, once it is not any more.
    gone: Option<Instant>,
    /// Held by the window itself (a draft): it stays listed as it was until its pane goes.
    unsent: bool,
}

impl Item {
    /// The row as the question draws and records it: the name, then the state.
    fn text(&self) -> String {
        format!("{} \u{b7} {}", self.who, self.state)
    }
}

/// A close question, from the moment of the close until it is answered.
pub(super) struct Ask {
    /// The terminals the question covers, and only those close on the answer.
    ids: Vec<String>,
    scope: Scope,
    /// Tells a late reply of an earlier look from this one's.
    serial: u64,
    /// When the question first showed; None while the window still waits for the server.
    shown: Option<Instant>,
    items: Vec<Item>,
    /// Panes of the question with nothing to lose.
    idle: usize,
    /// The server did not answer.
    silent: bool,
    /// Every terminal the window has is covered: closing them closes the window.
    last: bool,
    /// When the server was last asked.
    looked: Instant,
    /// The keyboard has to be given to Keep it once its control exists.
    focus_wanted: bool,
}

impl Ask {
    /// Whether the window still waits for the server's first word.
    pub(super) fn pending(&self) -> bool {
        self.shown.is_none()
    }
}

/// Replaces control characters and the bidirectional controls, which could turn a name round, with U+FFFD.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| {
            let bidi = matches!(c, '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if c.is_control() || bidi { '\u{fffd}' } else { c }
        })
        .collect()
}

/// `text` cut to `limit` characters, with an ellipsis when it was longer.
fn short(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(limit.saturating_sub(1)).collect();
    cut.push('\u{2026}');
    cut
}

/// A time as the rows say it: "12 s", "3 min 4 s", "2 h 5 min".
pub(super) fn duration(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds} s"),
        60..=3599 => format!("{} min {} s", seconds / 60, seconds % 60),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

/// Asks the server what runs in each of `panes`. A pane the server has no process for has nothing running; any
/// other failure means the server did not answer.
fn look(client: &Client, panes: &[String]) -> Result<Vec<Seen>, String> {
    let mut found = Vec::new();
    for pane in panes {
        match request_log::exchange(client, 3, "close_info", &json!({"tab_id": pane})) {
            Ok(reply) => {
                let members = reply["members"]
                    .as_array()
                    .map(|list| list.iter().filter_map(Member::from_json).collect())
                    .unwrap_or_default();
                found.push(Seen {
                    pane: pane.clone(),
                    members,
                    title: reply["title"].as_str().map(str::to_owned),
                });
            }
            Err(error) if error.code == "not_found" => found.push(Seen {
                pane: pane.clone(),
                members: Vec::new(),
                title: None,
            }),
            Err(error) => return Err(error.message),
        }
    }
    Ok(found)
}

impl MainWindow {
    /// Whether a close question is up, waiting for the server or showing.
    pub(super) fn asking(&self) -> bool {
        self.ask.is_some() || self.server_ask.is_some()
    }

    /// Whether the question that is up is about closing the window.
    pub(super) fn asks_about_window(&self) -> bool {
        self.ask
            .as_ref()
            .is_some_and(|ask| ask.scope == Scope::Window)
    }

    /// Whether the question showing lists only what the window holds: the window's own close ends no program.
    fn lists_unsent_only(&self) -> bool {
        let faults = self.kit.record().faults();
        self.ask
            .as_ref()
            .is_some_and(|ask| ask.scope == Scope::Window)
            && !faults.window_close_asks()
            && !faults.window_lists_commands()
            && !(self.remote.is_some() && faults.is("close-asks"))
    }

    /// What closing `ids` would lose, one item for each thing that would end, and how many of the panes are idle.
    fn judge(&self, ids: &[String], seen: &[Seen], cx: &gpui::App) -> (Vec<Item>, usize) {
        if self.lists_unsent_only() {
            let items = ids
                .iter()
                .flat_map(|pane| self.unsent_in(pane, cx))
                .collect();
            return (items, 0);
        }
        let faults = self.kit.record().faults();
        let quiet: Vec<&str> = if faults.list_ignored() {
            Vec::new()
        } else {
            self.close_quiet.iter().map(String::as_str).collect()
        };
        let mut items = Vec::new();
        let mut idle = 0;
        for pane in ids {
            let before = items.len();
            let here = seen.iter().find(|one| &one.pane == pane);
            let theirs: &[Member] = here.map_or(&[], |one| one.members.as_slice());
            let title = here.and_then(|one| one.title.as_deref());
            // An agent in Blocks speaks for the pane; its own process is not listed besides it.
            let acp = self
                .acp_session(pane)
                .and_then(|session| Some((session.name.clone(), session.state_line()?)));
            if let Some((name, line)) = acp {
                if !faults.blocks_agent_ignored()
                    && !(faults.idle_agent_closes() && line.starts_with("Waiting at"))
                {
                    items.push(Item {
                        pane: pane.clone(),
                        key: format!("{pane}:agent"),
                        who: clean(&name.unwrap_or_else(|| "agent".to_owned())),
                        state: line.to_owned(),
                        gone: None,
                        unsent: false,
                    });
                }
            } else if !self.judged_idle(pane, theirs) {
                let silenced = faults.any_listed_silences()
                    && theirs.iter().any(|m| self.is_quiet(m, &quiet, title));
                for member in theirs {
                    if silenced || self.is_quiet(member, &quiet, title) {
                        continue;
                    }
                    if faults.jobs_ignored() && !member.foreground {
                        continue;
                    }
                    let agent = self.is_agent(&member.name);
                    if agent && faults.idle_agent_closes() {
                        continue;
                    }
                    items.push(self.item_of(pane, member, agent));
                }
            }
            items.extend(self.unsent_in(pane, cx));
            if items.len() == before {
                idle += 1;
                if faults.idle_listed() {
                    items.push(Item {
                        pane: pane.clone(),
                        key: format!("{pane}:idle"),
                        who: "Shell".to_owned(),
                        state: "Idle at its prompt".to_owned(),
                        gone: None,
                        unsent: false,
                    });
                }
            }
        }
        (items, idle)
    }

    /// The planted faults that judge by what the window saw: the last prompt mark (`trusts-prompt-marks`) or its
    /// first look at the pane, when the shell had only just started (`stale-view`).
    fn judged_idle(&self, pane: &str, _members: &[Member]) -> bool {
        let faults = self.kit.record().faults();
        if faults.trusts_prompt_marks() || faults.stale_view() {
            return self.prompt_seen.get(pane).copied().unwrap_or(true);
        }
        false
    }

    /// Whether the program is on the "Close without asking" list: by its kernel name, not by what it was told it
    /// is called nor by the title it set. The planted faults match a prefix, or the title.
    fn is_quiet(&self, member: &Member, quiet: &[&str], title: Option<&str>) -> bool {
        let faults = self.kit.record().faults();
        if faults.list_by_prefix() {
            return quiet.iter().any(|name| member.name.starts_with(name));
        }
        if faults.list_by_title() && title.is_some_and(|title| quiet.contains(&title)) {
            return true;
        }
        quiet.contains(&member.name.as_str())
    }

    /// Whether a program is one of the config's agent tools.
    fn is_agent(&self, program: &str) -> bool {
        self.agent_programs.iter().any(|tool| {
            tool.name.eq_ignore_ascii_case(program)
                || super::side_tabs::program_of(&tool.command) == Some(program)
        })
    }

    /// One process as a row: its name and arguments, then its state.
    fn item_of(&self, pane: &str, member: &Member, agent: bool) -> Item {
        let faults = self.kit.record().faults();
        let mut who = member.name.clone();
        for arg in member.argv.iter().skip(1) {
            who.push(' ');
            who.push_str(arg);
        }
        let who = if faults.label_raw() {
            who
        } else if faults.buttons_pushed_out() {
            clean(&who)
        } else {
            short(&clean(&who), NAME_CHARS)
        };
        let state = if member.state == 'T' {
            "A stopped job of this shell".to_owned()
        } else if !member.foreground {
            "A background job of this shell".to_owned()
        } else if agent {
            format!("Agent \u{b7} running for {}", duration(member.seconds))
        } else {
            format!("Running for {}", duration(member.seconds))
        };
        Item {
            pane: pane.to_owned(),
            key: format!("{pane}:{}", member.pid),
            who,
            state,
            gone: None,
            unsent: false,
        }
    }

    /// What the window alone holds for pane `id` and has not sent: the text in an agent's prompt box (Blocks) and the
    /// compose draft, shown or in a closed box.
    fn unsent_in(&self, id: &str, cx: &gpui::App) -> Vec<Item> {
        let faults = self.kit.record().faults();
        let hidden = self
            .workspace
            .groups
            .get(self.workspace.active)
            .is_none_or(|group| !group.layout.contains(id));
        let Some((pane, _)) = self.panes.get(id) else {
            return Vec::new();
        };
        if faults.hidden_draft_forgotten() && hidden {
            return Vec::new();
        }
        let pane = pane.read(cx);
        let item = |kind: &str, who: &str, state: String| Item {
            pane: id.to_owned(),
            key: format!("{id}:{kind}"),
            who: who.to_owned(),
            state,
            gone: None,
            unsent: true,
        };
        let mut items = Vec::new();
        if let Some(text) = pane.agent().and_then(|agent| agent.unsent_prompt()) {
            let state = format!(
                "\u{201c}{}\u{201d} in the agent's prompt",
                short(&clean(&text), 40)
            );
            items.push(item("unsent", "Text not sent", state));
        }
        if let Some((lines, first)) = pane.compose_unsent().filter(|_| !faults.draft_ignored()) {
            let plural = if lines == 1 { "" } else { "s" };
            // The ellipsis says the draft goes on past what the row shows.
            let more = if lines > 1 && first.chars().count() <= 40 {
                "\u{2026}"
            } else {
                ""
            };
            let state = format!(
                "{lines} line{plural}, not sent: \u{201c}{}{more}\u{201d}",
                short(&clean(&first), 40)
            );
            items.push(item("draft", "Compose draft", state));
        }
        items
    }

    /// Whether "Ask before closing" is off, so no close asks (the planted fault `setting-ignored` asks anyway).
    fn asking_off(&self) -> bool {
        !self.live.ask_before_closing && !self.kit.record().faults().is("setting-ignored")
    }

    /// Whether closing the window would lose something only it holds, and the setting lets the window ask about it.
    pub(super) fn window_holds_unsent(&self, cx: &gpui::App) -> bool {
        let faults = self.kit.record().faults();
        if faults.window_draft_ignored() || (self.asking_off() && !faults.draft_ignores_setting()) {
            return false;
        }
        self.panes
            .keys()
            .any(|id| !self.unsent_in(id, cx).is_empty())
    }

    /// Closes `ids` for `route`: at once when nothing is lost (or the route or setting does not ask), else with
    /// the question.
    pub(super) fn close_or_ask(
        &mut self,
        ids: Vec<String>,
        route: Route,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let faults = self.kit.record().faults();
        let unasked = match route {
            Route::Key => faults.key_unasked(),
            Route::Palette => faults.palette_unasked(),
            Route::Menu => faults.menu_unasked(),
            Route::TitleTab => faults.title_x_unasked(),
            Route::SideRow => faults.side_x_unasked(),
            Route::Finished => !faults.exit_asks(),
        };
        let setting_off = self.asking_off()
            && !(faults.draft_ignores_setting()
                && ids.iter().any(|id| !self.unsent_in(id, cx).is_empty()));
        if unasked
            || setting_off
            || faults.running_closes()
            || (faults.answer_remembered() && self.answered_yes)
            || self.ask.is_some()
        {
            if self.ask.is_some() && !unasked {
                return Ok(());
            }
            return self.close_terminals(&ids);
        }
        let scope = match route {
            Route::TitleTab | Route::SideRow => ids
                .first()
                .and_then(|id| {
                    self.workspace
                        .groups
                        .iter()
                        .position(|g| g.layout.contains(id))
                })
                .map_or(Scope::Pane, |index| Scope::Tab(self.tab_title(index))),
            _ => Scope::Pane,
        };
        // The planted fault `one-question-per-pane` asks about a tab pane by pane, starting with its first.
        if faults.one_question_per_pane() && ids.len() > 1 {
            self.begin_ask(vec![ids[0].clone()], Scope::Pane, window, cx);
            return Ok(());
        }
        self.begin_ask(ids, scope, window, cx);
        Ok(())
    }

    /// Starts a question for `ids`: the server is asked now, and the answer decides whether it shows at all.
    pub(super) fn begin_ask(
        &mut self,
        ids: Vec<String>,
        scope: Scope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let every = self
            .workspace
            .groups
            .iter()
            .flat_map(|group| group.layout.leaves())
            .all(|leaf| ids.contains(&leaf));
        self.ask_gen += 1;
        let serial = self.ask_gen;
        self.ask = Some(Ask {
            ids: ids.clone(),
            scope,
            serial,
            shown: None,
            items: Vec::new(),
            idle: 0,
            silent: false,
            last: every,
            looked: Instant::now(),
            focus_wanted: false,
        });
        self.block_panes(true, cx);
        self.start_look(serial, ids, window, cx);
        // The window waits this long for the server, then asks the person.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SILENT_AFTER).await;
            let _ = this.update_in(cx, |this, window, cx| this.ask_silent(serial, window, cx));
        })
        .detach();
        cx.notify();
    }

    /// Asks the server about `ids` off the drawing thread; the reply goes to [`Self::ask_reply`].
    fn start_look(
        &mut self,
        serial: u64,
        ids: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // What the window holds needs no word from the server, which may be the reason the window is being closed.
        let ids = if self.lists_unsent_only() {
            Vec::new()
        } else {
            ids
        };
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let reply = cx
                .background_executor()
                .spawn(async move { look(&client, &ids) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.ask_reply(serial, reply, window, cx)
            });
        })
        .detach();
    }

    /// The server's word on a look: nothing to lose closes at once; otherwise the question shows or is brought
    /// up to date.
    fn ask_reply(
        &mut self,
        serial: u64,
        reply: Result<Vec<Seen>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ask) = self.ask.as_ref().filter(|ask| ask.serial == serial) else {
            return;
        };
        let ids = ask.ids.clone();
        let whole_window = ask.scope == Scope::Window;
        let Ok(members) = reply else {
            self.ask_silent(serial, window, cx);
            return;
        };
        let (fresh, idle) = self.judge(&ids, &members, cx);
        let faults = self.kit.record().faults();
        let showing = ask.shown.is_some();
        if fresh.is_empty() && !showing && !faults.idle_asks() {
            self.ask = None;
            self.block_panes(false, cx);
            if whole_window {
                self.finish_window_close(window, cx);
            } else {
                self.act(window, cx, move |this, _, _| this.close_terminals(&ids));
            }
            return;
        }
        let Some(ask) = self.ask.as_mut() else {
            return;
        };
        let now = Instant::now();
        // What was listed and is not running any more stays, as finished; what is new is added.
        let mut merged: Vec<Item> = Vec::new();
        for old in &ask.items {
            match fresh.iter().find(|item| item.key == old.key) {
                Some(item) => merged.push(item.clone()),
                None if old.unsent => merged.push(old.clone()),
                None => {
                    let mut item = old.clone();
                    if item.gone.is_none() {
                        item.gone = Some(now);
                        item.state = "Finished just now".to_owned();
                    }
                    merged.push(item);
                }
            }
        }
        for item in fresh {
            if !merged.iter().any(|seen| seen.key == item.key) {
                merged.push(item);
            }
        }
        ask.items = merged;
        ask.idle = idle;
        ask.silent = false;
        ask.looked = now;
        if ask.shown.is_none() {
            ask.shown = Some(now);
            ask.focus_wanted = true;
        }
        let all_finished =
            !ask.items.is_empty() && ask.items.iter().all(|item| item.gone.is_some());
        if all_finished && self.kit.record().faults().closes_when_finished() {
            self.confirm_close(window, cx);
            return;
        }
        cx.notify();
    }

    /// The server has not answered in time: the question shows and says so, and nothing closes (the planted fault
    /// `silent-server-closes` closes).
    fn ask_silent(&mut self, serial: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.ask.as_mut().filter(|ask| ask.serial == serial) else {
            return;
        };
        if ask.shown.is_some() && !ask.silent && !ask.items.is_empty() {
            return;
        }
        if self.kit.record().faults().silent_server_closes() {
            let ids = ask.ids.clone();
            self.ask = None;
            self.block_panes(false, cx);
            self.act(window, cx, move |this, _, _| this.close_terminals(&ids));
            return;
        }
        if ask.shown.is_none() {
            ask.shown = Some(Instant::now());
            ask.focus_wanted = true;
        }
        ask.silent = true;
        cx.notify();
    }

    /// Run on every status look: a showing question asks the server again, drops panes that have gone and goes
    /// away when none is left.
    pub(super) fn ask_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        let Some(ask) = self.ask.as_mut() else {
            return;
        };
        if !faults.question_outlives_pane() {
            let present: Vec<String> = self
                .workspace
                .groups
                .iter()
                .flat_map(|group| group.layout.leaves())
                .collect();
            ask.ids.retain(|id| present.contains(id));
            ask.items.retain(|item| present.contains(&item.pane));
            if ask.ids.is_empty() {
                self.ask = None;
                self.block_panes(false, cx);
                cx.notify();
                return;
            }
        }
        if ask.shown.is_some() && ask.looked.elapsed() >= LOOK_EVERY {
            ask.looked = Instant::now();
            let (serial, ids) = (ask.serial, ask.ids.clone());
            self.start_look(serial, ids, window, cx);
        }
    }

    /// For the planted faults only, once a look of the status loop: which panes the last prompt mark showed idle,
    /// or, for `stale-view`, every pane as idle from its first look on.
    pub(super) fn note_prompts(&mut self, cx: &gpui::App) {
        let faults = self.kit.record().faults();
        if faults.stale_view() {
            for id in self.panes.keys() {
                self.prompt_seen.entry(id.clone()).or_insert(true);
            }
        } else if faults.trusts_prompt_marks() {
            for (id, pane) in &self.panes {
                let at_prompt = pane.0.read(cx).at_prompt();
                self.prompt_seen.insert(id.clone(), at_prompt);
            }
        }
    }

    /// The planted fault `socket-close-asks`: a pane that another client closed (`before` is how many there were)
    /// brings up a question about the ones that are left.
    pub(super) fn ask_after_outside_close(
        &mut self,
        before: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.kit.record().faults().socket_close_asks()
            || self.panes.len() >= before
            || self.asking()
        {
            return;
        }
        let left = self
            .workspace
            .groups
            .iter()
            .flat_map(|group| group.layout.leaves())
            .collect();
        self.begin_ask(left, Scope::Pane, window, cx);
    }

    /// Keep it: the question goes and nothing closes; the keyboard goes back to the pane.
    pub(super) fn keep_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ask.take().is_none() {
            return;
        }
        self.block_panes(false, cx);
        if let Some(handle) = self
            .focused_pane(window, cx)
            .and_then(|id| self.panes.get(&id))
            .map(|pane| pane.0.read(cx).focus_handle().clone())
        {
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    /// The second button, or a second press of the key: what the question covers closes, and nothing else.
    pub(super) fn confirm_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.ask.take() else {
            return;
        };
        self.block_panes(false, cx);
        let faults = self.kit.record().faults();
        self.answered_yes = true;
        let present: Vec<String> = self
            .workspace
            .groups
            .iter()
            .flat_map(|group| group.layout.leaves())
            .collect();
        let ids: Vec<String> = if faults.closes_focused_instead() {
            self.focused_pane(window, cx).into_iter().collect()
        } else {
            ask.ids
                .into_iter()
                .filter(|id| present.contains(id))
                .collect()
        };
        if ask.scope == Scope::Window {
            self.finish_window_close(window, cx);
            return;
        }
        if ask.last && faults.last_pane_kept_running() {
            // The window goes and the programs stay in the session server.
            cx.quit();
            return;
        }
        self.act(window, cx, move |this, _, _| this.close_terminals(&ids));
    }

    /// Stops every pane's programs from getting input (or lets them again): while the question shows, none does.
    pub(super) fn block_panes(&mut self, on: bool, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        let keys = on && !faults.keys_pass_through();
        let mouse_open = on && faults.mouse_passes_through();
        for (pane, _) in self.panes.values() {
            pane.update(cx, |pane, _| pane.set_blocked(keys, mouse_open));
        }
    }

    /// A key while a question is up. True when it was taken: nothing but the question's own keys reaches anything.
    pub(super) fn ask_key(
        &mut self,
        event: &KeyDownEvent,
        repeating: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let faults = self.kit.record().faults();
        let Some(ask) = &self.ask else {
            return false;
        };
        if faults.keys_pass_through() {
            return false;
        }
        // The window's chords have no space key, but a button takes Space: it is the plain space here, so it reaches
        // the button that has the keyboard instead of being swallowed. The planted fault `space-not-a-chord` leaves it
        // out, as it was.
        let modifiers = &event.keystroke.modifiers;
        let chord = chord_of(&event.keystroke).or_else(|| {
            (event.keystroke.key == "space" && !faults.space_not_a_chord()).then(|| {
                Chord::new(
                    Mods {
                        ctrl: modifiers.control,
                        shift: modifiers.shift,
                        alt: modifiers.alt,
                    },
                    Key::Char(' '),
                )
            })
        });
        let closing = chord.and_then(action_for) == Some(Action::ClosePane);
        let held = repeating && !faults.repeat_closes();
        // Before the server has answered no question is complete: a press now closes nothing.
        if ask.shown.is_none() {
            if closing && !held && faults.early_press_closes() {
                self.confirm_close(window, cx);
            }
            return true;
        }
        if closing {
            if !held && !faults.second_press_ignored() {
                self.confirm_close(window, cx);
            }
            return true;
        }
        let plain = chord.filter(|chord| !chord.mods.ctrl && !chord.mods.alt);
        match plain.map(|chord| chord.key) {
            Some(Key::Escape) => {
                self.keep_open(window, cx);
                true
            }
            Some(Key::Enter) if faults.enter_closes() => {
                self.confirm_close(window, cx);
                true
            }
            // The buttons take Tab, the arrows, Enter and Space while the keyboard is on one of them.
            Some(
                Key::Tab
                | Key::Left
                | Key::Right
                | Key::Up
                | Key::Down
                | Key::Enter
                | Key::Char(' '),
            ) if self.kit.group_has_focus(SCREEN, GROUP, window) => false,
            // The keyboard is not on a button (a pane was clicked): Enter still keeps.
            Some(Key::Enter) => {
                self.keep_open(window, cx);
                true
            }
            _ => true,
        }
    }

    /// The title, the paragraph under the rows and the rows of the question as drawn and recorded.
    fn ask_words(&self, ask: &Ask) -> (String, String, Vec<String>) {
        let title = match &ask.scope {
            Scope::Pane => "Close this pane?".to_owned(),
            Scope::Tab(name) => format!("Close the tab \u{201c}{}\u{201d}?", clean(name)),
            Scope::Window => "Close the window?".to_owned(),
        };
        let mut parts: Vec<String> = Vec::new();
        if ask.silent {
            parts.push(SILENT_TEXT.to_owned());
        }
        let unsent = ask.items.iter().filter(|item| item.unsent).count();
        if ask.scope == Scope::Window {
            let lost = match unsent {
                1 => "This draft lives only in this window and is lost.",
                _ => "These drafts live only in this window and are lost.",
            };
            if unsent > 0 {
                parts.push(format!("{KEPT_TEXT} {lost}"));
            }
            let rows = ask.items.iter().map(Item::text).collect();
            return (title, parts.join(" "), rows);
        }
        if ask.items.iter().any(|item| item.key.ends_with(":draft")) {
            parts.push(DRAFT_TEXT.to_owned());
        }
        if matches!(ask.scope, Scope::Tab(_)) && ask.idle > 0 {
            let plural = ask.idle != 1;
            parts.push(format!(
                "{} idle shell{} close{} with it.",
                ask.idle,
                if plural { "s" } else { "" },
                if plural { "" } else { "s" }
            ));
        }
        if ask.last {
            parts.push(LAST_TEXT.to_owned());
        }
        let rows = ask.items.iter().map(Item::text).collect();
        (title, parts.join(" "), rows)
    }

    /// The card, in a box over the pane it asks about (or, for a tab, the window, or with the planted fault
    /// `shade-covers-all` always the window).
    pub(super) fn close_question_over_pane(
        &self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ask = self.ask.as_ref()?;
        let faults = self.kit.record().faults();
        let visible = self
            .workspace
            .groups
            .get(self.workspace.active)
            .is_some_and(|group| group.layout.contains(&ask.ids[0]));
        let here = ask.scope == Scope::Pane
            && ask.ids.first().map(String::as_str) == Some(id)
            && visible
            && !faults.shade_covers_all();
        here.then(|| self.close_card(window, cx)).flatten()
    }

    /// The card over the whole window, when it does not lie over one pane.
    pub(super) fn close_question_over_window(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The question before a server restart or stop is drawn in the same card (server_control.rs).
        if self.server_ask.is_some() {
            return self.server_card(window, cx);
        }
        let record = self.kit.record();
        // End its shells… draws its question in this card's place and landmark (closed_windows.rs).
        if self.ending_closed_window() {
            return None;
        }
        let Some(ask) = self.ask.as_ref().filter(|ask| ask.shown.is_some()) else {
            record.landmark_absent("close-question", 0);
            // The question is answered: the next one fades in afresh.
            crate::motion::forget("dialog", "close-question");
            return None;
        };
        let faults = record.faults();
        let visible = self
            .workspace
            .groups
            .get(self.workspace.active)
            .is_some_and(|group| ask.ids.first().is_some_and(|id| group.layout.contains(id)));
        let over_pane = ask.scope == Scope::Pane && visible && !faults.shade_covers_all();
        if over_pane {
            return None;
        }
        self.close_card(window, cx)
    }

    /// The card centred in the box of its container.
    fn close_card(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ask = self.ask.as_ref().filter(|ask| ask.shown.is_some())?;
        let record = self.kit.record();
        let faults = record.faults();
        let (title, text, rows) = self.ask_words(ask);
        let colors = &self.colors;
        let second = match ask.scope {
            Scope::Pane => "Close pane",
            Scope::Tab(_) => "Close tab",
            Scope::Window => "Close window",
        };
        let keep = {
            let entity = cx.entity();
            Control::new(Kind::Button, ASK_IDS, "Keep it")
                .group(GROUP)
                .primary()
                .on_click(move |window, cx| {
                    entity.update(cx, |this, cx| this.keep_open(window, cx));
                })
        };
        let confirm = {
            let entity = cx.entity();
            Control::new(Kind::Button, ASK_IDS + 1, second)
                .group(GROUP)
                .on_click(move |window, cx| {
                    entity.update(cx, |this, cx| this.confirm_close(window, cx));
                })
        };
        let mut card = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .p(px(t::SPACE_16))
            .bg(paint(colors.card, 1.0))
            .border_1()
            .border_color(paint(colors.border, 1.0))
            .rounded_surface(self.kit.record(), "close-question", t::RADIUS_LARGE)
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .text_color(paint(colors.foreground, 1.0))
            .child(
                div()
                    .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                    .text_size(px(t::TEXT_TITLE))
                    .child(super::side_tabs::escape(&title)),
            );
        // The planted fault `buttons-pushed-out` lets the card grow as wide as its longest row, whole.
        if !faults.buttons_pushed_out() {
            card = card.w(px(CARD_WIDTH)).max_w_full();
        }
        for row in rows.iter().take(ROWS_DRAWN) {
            let mut line = div().whitespace_nowrap();
            if !faults.buttons_pushed_out() {
                line = line.min_w_0().overflow_hidden().text_ellipsis();
            }
            card = card.child(line.child(super::side_tabs::escape(row)));
        }
        if rows.len() > ROWS_DRAWN {
            card = card.child(
                div()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(format!("and {} more", rows.len() - ROWS_DRAWN)),
            );
        }
        if !text.is_empty() {
            card = card.child(
                div()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(super::side_tabs::escape(&text)),
            );
        }
        card = card
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(t::SPACE_8))
                    .pt(px(t::SPACE_4))
                    .child(self.kit.build(SCREEN, keep, window, cx))
                    .child(self.kit.build(SCREEN, confirm, window, cx)),
            )
            .child(
                record.landmark_with_fields(
                    "close-question",
                    0,
                    json!({"title": title, "text": text, "rows": rows})
                        .as_object()
                        .cloned()
                        .unwrap_or_default(),
                ),
            );
        // The card fades in and rises 4 px into its place, on whole device pixels.
        let look = self
            .dialog_motion("close-question", true, window)
            .unwrap_or_default();
        let scale = window.scale_factor();
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .opacity(look.panel)
                .child(card.top(px((look.rise * scale).round() / scale)))
                .into_any_element(),
        )
    }

    /// Before a frame: gives the keyboard to Keep it once the question's first frame has made it.
    pub(super) fn ask_frame(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(ask) = self
            .ask
            .as_mut()
            .filter(|ask| ask.focus_wanted && ask.shown.is_some())
        else {
            return;
        };
        ask.focus_wanted = false;
        cx.defer_in(window, |this, window, cx| {
            this.kit.focus_first(SCREEN, GROUP, window, cx);
        });
    }
}
