//! Settings > Servers in the window (mockups/instances-windows.html, "Rules: Settings > Servers"): it reads every
//! server's state in the background while the page shows, runs a card's buttons (each action is one
//! `boltty_client::servers` function, off the window's thread), opens a card's menu (Reset… and Remove…), and asks
//! the questions the Rules name: Stop, Reset… and Remove… start on Keep it, Full to Light on Keep Full while agents
//! run in Blocks view, and Add a server asks a name and a profile, Light first. Light to Full, Start, Restart and
//! Update ask nothing.

use std::time::{Duration, Instant};

use boltty_client::servers::{self, ServerState};
use boltty_state::field_paste::{LINE, paste};
use boltty_state::instances::{MAIN, NAME_RULE, Profile};
use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Styled, Window, div, px,
};
use serde_json::{Map, Value, json};

use super::MainWindow;
use crate::{
    clipboard_text::pasted_by,
    control_look::paint,
    control_record::RoundedSurface,
    controls::{Control, Group, Kind, interface_font},
    popover::{Opener, Placement},
    settings::{
        self, Changes, Page,
        pages::servers::{ServerAct, ServerButton},
    },
    tokens as t,
};

/// How often the page reads the servers again while it shows.
const READ_EVERY: Duration = Duration::from_secs(2);
/// A card menu's screen in the control record.
pub(super) const MENU_SCREEN: &str = "server-menu";
const MENU_ROWS: Group = Group::vertical("server-menu");
const DIALOG_GROUP: Group = Group::horizontal("server-dialog");
const PROFILE_GROUP: Group = Group::horizontal("add-server-profile");
/// The questions' width, logical px.
const DIALOG_WIDTH: f32 = 480.0;
/// Control ids: the menu's two items, the question's buttons, the Add a server field and profile segments.
const MENU_RESET_ID: u32 = 1;
const MENU_REMOVE_ID: u32 = 2;
const KEEP_ID: u32 = 98_000;
const GO_ID: u32 = 98_001;
const NAME_ID: u32 = 98_002;
const LIGHT_ID: u32 = 98_003;
const FULL_ID: u32 = 98_004;

/// What the window keeps of Settings > Servers between frames.
#[derive(Default)]
pub(super) struct ServersPage {
    /// A read of the servers is under way.
    reading: bool,
    /// When the servers were last read.
    read_at: Option<Instant>,
    /// The server whose card menu is open, by its place in the page's list.
    menu: Option<u8>,
    /// The open question, if any.
    dialog: Option<Dialog>,
}

/// An open question of the page, with its keyboard and what had the keyboard before.
pub(super) struct Dialog {
    kind: Ask,
    focus: FocusHandle,
    give_back: Option<FocusHandle>,
    /// The keyboard goes to the question's first button (Add a server's field) after its first frame.
    focus_wanted: bool,
}

/// What a question asks.
enum Ask {
    /// `refused` says why the last paste into the name was refused, until the next key.
    Add { name: String, profile: Profile, select_all: bool, refused: Option<String> },
    Stop { name: String, panes: usize },
    Reset { name: String, panes: usize },
    Remove { name: String },
    Light { name: String, agents: usize },
}

/// "N shells and agents" as the questions count them.
fn ends_words(panes: usize) -> String {
    if panes == 1 { "This ends 1 shell or agent.".to_owned() } else { format!("This ends {panes} shells and agents.") }
}

/// What Add a server's field says about `name`, or None when it is good (or empty, which says nothing yet).
fn name_problem(name: &str, taken: &[String]) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    if boltty_client::instance::check_name(name).is_err() {
        let mut rule = NAME_RULE.to_owned();
        if let Some(first) = rule.get(..1) {
            rule.replace_range(..1, &first.to_uppercase());
        }
        return Some(format!("{rule}."));
    }
    (name == MAIN || taken.iter().any(|other| other == name)).then(|| format!("There is already a server named {name}."))
}

/// A card menu's footer: why an item is greyed.
fn menu_footer(state: &ServerState) -> Option<String> {
    if state.name == MAIN {
        Some("main cannot be removed.".to_owned())
    } else if state.running && state.panes > 0 {
        Some(format!("Stop it first: boltty-cli --instance {} server stop", state.name))
    } else if !state.running {
        Some("Nothing to reset: it is stopped.".to_owned())
    } else {
        None
    }
}

impl MainWindow {
    /// Servers… from the app menu or the palette: Settings on its Servers page.
    pub(super) fn open_servers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_from_palette(window, cx);
        self.settings.show_page(Page::Servers, window, cx);
        self.read_servers(cx);
        cx.notify();
    }

    /// The server at `place` on the page, as last read.
    fn server_at(&mut self, place: u8) -> Option<ServerState> {
        self.settings.servers().states.get(usize::from(place)).cloned()
    }

    /// While Settings shows Servers: reads the servers again when the last read is older than [`READ_EVERY`].
    pub(super) fn servers_tick(&mut self, cx: &mut Context<Self>) {
        let shows = self.settings.is_open() && self.settings.page() == Page::Servers;
        let due = self.servers_page.read_at.is_none_or(|at| at.elapsed() >= READ_EVERY);
        if shows && due && !self.servers_page.reading {
            self.read_servers(cx);
        }
    }

    /// Reads every server's state in the background and shows it.
    pub(super) fn read_servers(&mut self, cx: &mut Context<Self>) {
        self.servers_page.reading = true;
        let config = self.settings.config().cloned().unwrap_or_default();
        let own = self.instance.name.clone();
        cx.spawn(async move |this, cx| {
            let states = cx.background_executor().spawn(async move { servers::list(&config) }).await;
            let _ = this.update(cx, |this, cx| {
                this.servers_page.reading = false;
                this.servers_page.read_at = Some(Instant::now());
                let view = this.settings.servers();
                view.states = states;
                view.own = own;
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs one server action in the background; its line (when it has one) shows under the card, then the page reads
    /// the servers again.
    fn run_server(
        &mut self,
        name: String,
        job: impl FnOnce() -> Result<Option<String>, String> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx.background_executor().spawn(async move { job() }).await;
            let _ = this.update(cx, |this, cx| {
                let notes = &mut this.settings.servers().notes;
                match outcome {
                    Ok(Some(line)) => {
                        notes.insert(name, line);
                    }
                    Ok(None) => {
                        notes.remove(&name);
                    }
                    Err(why) => {
                        notes.insert(name, why);
                    }
                }
                this.read_servers(cx);
            });
        })
        .detach();
    }

    /// A card's button or switch.
    pub(super) fn server_button(&mut self, button: ServerButton, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.config_file.clone();
        if button.act == ServerAct::Add {
            self.open_server_dialog(Ask::Add { name: String::new(), profile: Profile::Light, select_all: false, refused: None }, window, cx);
            return;
        }
        let Some(state) = self.server_at(button.place) else {
            return;
        };
        let name = state.name.clone();
        match button.act {
            ServerAct::Fold => {
                let open = &mut self.settings.servers().open;
                if !open.remove(&name) {
                    open.insert(name);
                }
                cx.notify();
            }
            ServerAct::OpenWindow => self.open_instance_window(&name, cx),
            ServerAct::Start => {
                let who = name.clone();
                self.run_server(
                    name,
                    move || servers::start(&who).map(|version| version.map(|v| format!("Session server started (version {v})."))),
                    window,
                    cx,
                );
            }
            ServerAct::Stop if state.running && state.panes > 0 => {
                self.open_server_dialog(Ask::Stop { name, panes: state.panes }, window, cx);
            }
            ServerAct::Stop => self.stop_server_now(name, window, cx),
            // The planted fault `servers-restart-asks-or-ends` makes Restart a Reset, which asks.
            ServerAct::Restart if self.kit.record().faults().is("servers-restart-asks-or-ends") => {
                self.open_server_dialog(Ask::Reset { name, panes: state.panes }, window, cx);
            }
            ServerAct::Restart => {
                let who = name.clone();
                self.run_server(
                    name,
                    move || {
                        servers::restart(&who, servers::GiveUp::default(), config.as_deref())
                            .map(|restarted| Some(restarted.line()))
                            .map_err(|lines| lines.join(" "))
                    },
                    window,
                    cx,
                );
            }
            ServerAct::Update => {
                let who = name.clone();
                self.run_server(
                    name,
                    move || {
                        servers::update(&who, servers::GiveUp::default(), config.as_deref())
                            .map(Some)
                            .map_err(|lines| lines.join(" "))
                    },
                    window,
                    cx,
                );
            }
            ServerAct::More => self.open_server_menu(button.place, window, cx),
            ServerAct::StartWithLogin => {
                let (who, on) = (name.clone(), !state.enabled);
                self.run_server(name, move || servers::set_start_with_login(&who, on).map(|()| None), window, cx);
            }
            ServerAct::ReopenClosed => self.open_closed_windows(window, cx),
            ServerAct::Add => {}
        }
    }

    /// Stop with nothing to ask about: the server ends.
    fn stop_server_now(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let who = name.clone();
        self.run_server(name, move || servers::stop(&who).map(|_| None), window, cx);
    }

    /// A settings change of Settings > Servers that is not only a write: a server's profile goes through
    /// `servers::set_profile`, which also switches a running server, and Full to Light asks first while agents run
    /// in Blocks view. True when the change was taken here.
    pub(super) fn server_store(&mut self, changes: &Changes, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((name, value)) = changes.iter().find_map(|(key, value)| match settings::instance_key(key) {
            Some((name, "profile")) => Some((name.to_owned(), value.clone())),
            _ => None,
        }) else {
            return false;
        };
        // Reset to default (no value) is Full for main and Light for every other server.
        let default = if name == MAIN { Profile::Full } else { Profile::Light };
        let profile = value.as_ref().and_then(Value::as_str).and_then(Profile::named).unwrap_or(default);
        let state = self.settings.servers().states.iter().find(|state| state.name == name).cloned();
        let to_light = profile == Profile::Light && state.as_ref().is_some_and(|state| state.profile == Profile::Full);
        let agents = state.as_ref().map_or(0, |state| self.blocks_agents(state));
        if to_light && agents > 0 && !self.kit.record().faults().is("profile-dialog-missing") {
            self.open_server_dialog(Ask::Light { name, agents }, window, cx);
        } else {
            self.set_server_profile(name, profile, window, cx);
        }
        true
    }

    /// How many agents run in Blocks view on server `state`, asked of it as its owner: the status reply's
    /// `acp_agents`, or the sessions its `agent_look` lists from a server that does not say.
    fn blocks_agents(&self, state: &ServerState) -> usize {
        if !state.running {
            return 0;
        }
        let Ok(client) = boltty_api::Client::connect_owner(&state.socket) else {
            return 0;
        };
        let counted = client
            .exchange(3, "status", &json!({"tab_ids": []}))
            .ok()
            .and_then(|status| status["look"]["acp_agents"].as_u64())
            .map(|count| usize::try_from(count).unwrap_or(usize::MAX))
            .or_else(|| {
                client
                    .exchange(3, "agent_look", &json!({}))
                    .ok()
                    .and_then(|look| look["sessions"].as_array().map(Vec::len))
            })
            .unwrap_or(0);
        client.disconnect();
        counted
    }

    /// Writes server `name`'s profile and switches it when it runs.
    fn set_server_profile(&mut self, name: String, profile: Profile, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.config_file.clone();
        let who = name.clone();
        self.run_server(
            name,
            move || {
                // A server that does not run takes the profile when it starts: nothing to say.
                servers::set_profile(&who, profile, config.as_deref()).map(|_| None)
            },
            window,
            cx,
        );
    }

    // ---------------------------------------------------------------- the card menu

    /// Opens server `place`'s card menu beside its More button.
    fn open_server_menu(&mut self, place: u8, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.settings.server_button_id(place, ServerAct::More) else {
            return;
        };
        let Some(opener) = Opener::control(&self.kit, settings::SCREEN, id) else {
            return;
        };
        self.servers_page.menu = Some(place);
        self.popover.open(MENU_SCREEN, opener, Placement::Beside, window, cx);
        self.popover.restart_list(2);
        cx.notify();
    }

    /// The card menu in the popover: Reset… and Remove…, greyed with the footer's reason where they cannot act.
    pub(super) fn server_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(state) = self.servers_page.menu.and_then(|place| self.server_at(place)) else {
            self.close_popover(window, cx);
            return None;
        };
        let record = self.kit.record().clone();
        let faults = record.faults();
        let reset_on = state.running;
        let remove_on =
            state.name != MAIN && (!(state.running && state.panes > 0) || faults.is("remove-enabled-with-panes"));
        let mut rows = div().flex().flex_col().w(px(t::MENU_WIDTH)).p(px(t::POPOVER_PADDING)).text_size(px(t::TEXT_UI));
        for (id, label, on, pick) in
            [(MENU_RESET_ID, "Reset\u{2026}", reset_on, true), (MENU_REMOVE_ID, "Remove\u{2026}", remove_on, false)]
        {
            let this = cx.entity();
            let control = Control::new(Kind::MenuItem, id, label).group(MENU_ROWS).enabled(on).on_click(
                move |window, cx| {
                    if on {
                        this.update(cx, |this, cx| this.pick_server_menu(pick, window, cx));
                    }
                },
            );
            rows = rows.child(self.kit.build(MENU_SCREEN, control, window, cx));
        }
        match menu_footer(&state) {
            Some(text) => {
                rows = rows.child(
                    div()
                        .relative()
                        .px(px(t::SPACE_8))
                        .pt(px(t::SPACE_4))
                        .text_color(paint(self.colors.muted_foreground, 1.0))
                        .child(text.clone())
                        .child(record.landmark_with_text("server-menu-footer", 0, text)),
                );
            }
            None => record.landmark_absent("server-menu-footer", 0),
        }
        let closer = cx.entity();
        let card = self.popover.element(
            &self.kit,
            &self.colors,
            rows.into_any_element(),
            |_, _, _| {},
            move |window, cx| closer.update(cx, |this, cx| this.close_server_menu(window, cx)),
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
                    backdrop.update(cx, |this, cx| this.close_server_menu(window, cx));
                })
                .child(card)
                .into_any_element(),
        )
    }

    fn close_server_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.servers_page.menu = None;
        if self.popover.screen() == Some(MENU_SCREEN) {
            self.close_popover(window, cx);
        }
    }

    /// Reset… (`reset`) or Remove… from the card menu: each asks first. The planted fault `reset-without-ask` resets
    /// at once.
    fn pick_server_menu(&mut self, reset: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.servers_page.menu.and_then(|place| self.server_at(place)) else {
            return;
        };
        self.close_server_menu(window, cx);
        if reset && self.kit.record().faults().is("reset-without-ask") {
            self.reset_server_now(state.name, window, cx);
        } else if reset {
            self.open_server_dialog(Ask::Reset { name: state.name, panes: state.panes }, window, cx);
        } else {
            self.open_server_dialog(Ask::Remove { name: state.name }, window, cx);
        }
    }

    fn reset_server_now(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.config_file.clone();
        let who = name.clone();
        self.run_server(
            name,
            move || servers::reset(&who, config.as_deref()).map(|version| Some(format!("Session server reset (version {version})."))),
            window,
            cx,
        );
    }

    // ---------------------------------------------------------------- the questions

    fn open_server_dialog(&mut self, kind: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        let give_back = window.focused(cx);
        window.focus(&focus, cx);
        self.servers_page.dialog = Some(Dialog { kind, focus, give_back, focus_wanted: true });
        cx.notify();
    }

    /// Keep it, Cancel or Escape: nothing changes, and the keyboard goes back.
    fn close_server_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.servers_page.dialog.take() {
            if let Some(handle) = dialog.give_back {
                window.focus(&handle, cx);
            }
            cx.notify();
        }
    }

    /// The question's second button: the action goes ahead. Add server with a name it cannot add leaves the
    /// question as it is.
    fn confirm_server_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.servers_page.dialog.take() else {
            return;
        };
        if let Ask::Add { name, profile, .. } = &dialog.kind
            && self.add_problem(name).is_some()
            && !self.kit.record().faults().is("add-dialog-accepts-bad-name")
        {
            let kind = Ask::Add { name: name.clone(), profile: *profile, select_all: false, refused: None };
            self.servers_page.dialog = Some(Dialog { kind, ..dialog });
            return;
        }
        if let Some(handle) = &dialog.give_back {
            window.focus(handle, cx);
        }
        let config = self.config_file.clone();
        match dialog.kind {
            Ask::Add { name, profile, .. } => {
                let who = name.clone();
                self.run_server(name, move || servers::add(&who, profile, config.as_deref()).map(|()| None), window, cx);
            }
            Ask::Stop { name, .. } => self.stop_server_now(name, window, cx),
            Ask::Reset { name, .. } => self.reset_server_now(name, window, cx),
            Ask::Remove { name } => {
                let who = name.clone();
                self.run_server(name, move || servers::remove(&who, config.as_deref()).map(|()| None), window, cx);
            }
            Ask::Light { name, .. } => self.set_server_profile(name, Profile::Light, window, cx),
        }
        cx.notify();
    }

    /// Why Add server cannot add `name` yet: its field's problem, or an empty name.
    fn add_problem(&mut self, name: &str) -> Option<String> {
        let taken: Vec<String> = self.settings.servers().states.iter().map(|state| state.name.clone()).collect();
        if name.is_empty() {
            return Some(String::new());
        }
        name_problem(name, &taken)
    }

    /// Before a frame: the question's keyboard goes to its first button once its first frame has made it.
    pub(super) fn server_dialog_frame(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.servers_page.dialog.as_mut().filter(|dialog| dialog.focus_wanted) else {
            return;
        };
        dialog.focus_wanted = false;
        if matches!(dialog.kind, Ask::Add { .. }) {
            return;
        }
        cx.defer_in(window, |this, window, cx| this.kit.focus_first(settings::SCREEN, DIALOG_GROUP, window, cx));
    }

    /// A key while a question is up: Escape keeps; Add a server's field takes typing, Backspace and Ctrl+A, and
    /// Enter adds. Every key stays with the question. True when one is up.
    pub(super) fn server_dialog_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(dialog) = self.servers_page.dialog.as_mut() else {
            return false;
        };
        let keystroke = &event.keystroke;
        if keystroke.key == "escape" {
            self.close_server_dialog(window, cx);
            return true;
        }
        let Ask::Add { name, select_all, refused, .. } = &mut dialog.kind else {
            // Enter answers with the button that has the keyboard: Keep it, unless the arrows moved to the other.
            if keystroke.key == "enter" {
                let go = self.kit.focused_control(window).is_some_and(|(_, id, _)| id == GO_ID);
                if go {
                    self.confirm_server_dialog(window, cx);
                } else {
                    self.close_server_dialog(window, cx);
                }
            }
            return true;
        };
        *refused = None;
        if let Some(text) = pasted_by(keystroke, cx) {
            *refused = paste(name, select_all, &text, &LINE).err();
            cx.notify();
            return true;
        }
        let modifiers = &keystroke.modifiers;
        match keystroke.key.as_str() {
            "enter" => {
                self.confirm_server_dialog(window, cx);
                return true;
            }
            "backspace" => {
                if *select_all {
                    name.clear();
                } else {
                    name.pop();
                }
                *select_all = false;
            }
            "a" if modifiers.control => *select_all = true,
            _ if modifiers.control || modifiers.alt || modifiers.platform => {}
            _ => {
                if let Some(text) = keystroke.key_char.as_deref().filter(|text| !text.chars().any(char::is_control)) {
                    if *select_all {
                        name.clear();
                    }
                    name.push_str(text);
                    *select_all = false;
                }
            }
        }
        cx.notify();
        true
    }

    /// The open question over the dimmed window.
    pub(super) fn server_dialog_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record().clone();
        let Some(dialog) = self.servers_page.dialog.as_ref() else {
            record.landmark_absent("server-dialog", 0);
            record.landmark_absent("server-name-error", 0);
            return None;
        };
        let faults = record.faults();
        let button_kind = if faults.is("servers-control-wrong-height") { Kind::Button } else { Kind::ButtonBar };
        let colors = self.colors.clone();
        let muted = paint(colors.muted_foreground, 1.0);
        let focus = dialog.focus.clone();
        let mut refused_paste = None;
        let (title, text, keep, go, danger, body) = match &dialog.kind {
            Ask::Stop { name, panes } => (
                format!("Stop the server {name}?"),
                format!("{} Nothing starts it again until you press Start, or open a window for it.", ends_words(*panes)),
                "Keep it".to_owned(),
                format!("Stop {name}"),
                true,
                None,
            ),
            Ask::Reset { name, panes } => (
                format!("Reset the server {name}?"),
                format!(
                    "{} Boltty then starts the server afresh and restores what it can. To keep the shells running, \
                     use Restart.",
                    ends_words(*panes)
                ),
                "Keep it".to_owned(),
                format!("Reset {name}"),
                true,
                None,
            ),
            Ask::Remove { name } => (
                format!("Remove the server {name}?"),
                format!(
                    "It is stopped. Removing it deletes its entry in the settings file, its saved layout and its saved \
                     conversations. Its logs stay in ~/.local/state/boltty/logs/{name}/, because they are your record."
                ),
                "Keep it".to_owned(),
                format!("Remove {name}"),
                true,
                None,
            ),
            Ask::Light { name, agents } => (
                format!("Make {name} a Light server?"),
                format!(
                    "This ends {} in Blocks view. Shells keep running.",
                    if *agents == 1 { "1 agent".to_owned() } else { format!("{agents} agents") }
                ),
                "Keep Full".to_owned(),
                "Make it Light".to_owned(),
                false,
                None,
            ),
            Ask::Add { name, profile, refused, .. } => {
                let name = name.clone();
                refused_paste = refused.clone();
                let profile = *profile;
                (
                    "Add a server".to_owned(),
                    String::new(),
                    "Cancel".to_owned(),
                    "Add server".to_owned(),
                    false,
                    Some((name, profile)),
                )
            }
        };
        let mut card = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .p(px(t::SPACE_16))
            .child(
                div()
                    .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                    .text_size(px(t::TEXT_TITLE))
                    .child(super::side_tabs::escape(&title)),
            );
        if !text.is_empty() {
            card = card.child(div().text_color(muted).child(super::side_tabs::escape(&text)));
        }
        let mut addable = true;
        if let Some((name, profile)) = &body {
            let problem = self.add_problem(name);
            let shown = refused_paste.or_else(|| problem.clone()).filter(|text| !text.is_empty());
            addable = problem.is_none() || faults.is("add-dialog-accepts-bad-name");
            let field = Control::new(Kind::Field, NAME_ID, "Name")
                .group(DIALOG_GROUP)
                .field_text(name.clone())
                .focus(focus.clone())
                .content(div().child(if name.is_empty() { "agents".to_owned() } else { name.clone() }));
            card = card.child(div().text_color(muted).child("Name")).child(self.kit.build(settings::SCREEN, field, window, cx));
            match shown {
                Some(problem) => {
                    card = card.child(
                        div()
                            .relative()
                            .text_color(paint(colors.err, 1.0))
                            .child(problem.clone())
                            .child(record.landmark_with_text("server-name-error", 0, problem)),
                    );
                }
                None => record.landmark_absent("server-name-error", 0),
            }
            let mut segments = div().flex().gap(px(t::SPACE_4));
            for (id, label, which) in [(LIGHT_ID, "Light", Profile::Light), (FULL_ID, "Full", Profile::Full)] {
                let this = cx.entity();
                let segment = Control::new(Kind::Segment, id, label).group(PROFILE_GROUP).checked(*profile == which).on_click(
                    move |_, cx| {
                        this.update(cx, |this, cx| {
                            if let Some(Dialog { kind: Ask::Add { profile, .. }, .. }) = this.servers_page.dialog.as_mut() {
                                *profile = which;
                            }
                            cx.notify();
                        });
                    },
                );
                segments = segments.child(self.kit.build(settings::SCREEN, segment, window, cx));
            }
            let about = if *profile == Profile::Light {
                "Light: sessions, attach, capture, send and wait. No AI help, no agent API, no Blocks."
            } else {
                "Full: everything main has."
            };
            card = card
                .child(div().text_color(muted).child("Profile"))
                .child(segments)
                .child(div().text_color(muted).child(about));
        } else {
            record.landmark_absent("server-name-error", 0);
        }
        let keeper = cx.entity();
        let keep = Control::new(button_kind, KEEP_ID, keep)
            .group(DIALOG_GROUP)
            .primary()
            .on_click(move |window, cx| keeper.update(cx, |this, cx| this.close_server_dialog(window, cx)));
        let goer = cx.entity();
        let mut go = Control::new(button_kind, GO_ID, go)
            .group(DIALOG_GROUP)
            .enabled(addable)
            .on_click(move |window, cx| goer.update(cx, |this, cx| this.confirm_server_dialog(window, cx)));
        if danger {
            go = go.danger();
        }
        // Add a server's main button is Add server; the others' is Keep it.
        let (keep, go) = if body.is_some() {
            (Control::new(button_kind, KEEP_ID, "Cancel").group(DIALOG_GROUP).on_click({
                let keeper = cx.entity();
                move |window, cx| keeper.update(cx, |this, cx| this.close_server_dialog(window, cx))
            }), go.primary())
        } else {
            (keep, go)
        };
        card = card.child(
            div()
                .flex()
                .justify_end()
                .gap(px(t::SPACE_8))
                .pt(px(t::SPACE_4))
                .child(self.kit.build(settings::SCREEN, keep, window, cx))
                .child(self.kit.build(settings::SCREEN, go, window, cx)),
        );
        let mut fields = Map::new();
        fields.insert("title".into(), json!(title));
        fields.insert("text".into(), json!(text));
        let scale = window.scale_factor();
        let panel = div()
            .relative()
            .flex()
            .flex_col()
            .w(px(DIALOG_WIDTH))
            .max_w_full()
            .track_focus(&focus)
            .occlude()
            .rounded_surface(&record, "server-dialog", t::RADIUS_LARGE)
            .border(px(t::hairline(scale)))
            .border_color(paint(colors.border, 1.0))
            .bg(paint(colors.card, 1.0))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .text_color(paint(colors.foreground, 1.0))
            .child(card);
        // Measured from a wrapper with no edge of its own, so the box holds the border too (480 wide).
        let panel = div().relative().flex_none().child(panel).child(record.landmark_with_fields("server-dialog", 0, fields));
        let closer = cx.entity();
        let scrim = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(paint([0, 0, 0, 255], t::SETTINGS_SCRIM_OPACITY))
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                closer.update(cx, |this, cx| this.close_server_dialog(window, cx));
            });
        let viewport = window.viewport_size();
        let left = ((f32::from(viewport.width) - DIALOG_WIDTH) / 2.0 * scale).round().max(0.0) / scale;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(scrim)
                .child(div().absolute().top_0().left(px(left)).h_full().flex().flex_col().justify_center().child(panel))
                .into_any_element(),
        )
    }
}
