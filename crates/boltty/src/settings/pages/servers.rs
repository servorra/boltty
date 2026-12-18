//! Settings > Servers (mockups/instances-windows.html, "Rules: Settings > Servers"): the session server instances,
//! `main` first and then the others by name, each a card with its state, its buttons and, opened, its settings.
//!
//! Above the cards the page says what Restart and Reset do. A card's head shows the server's name, its profile, its
//! state in words with a dot and its pane count, then its buttons: Open window, Stop and Restart while it runs (with
//! Update first when another build runs), Start and Open window while it is stopped, and a menu with Reset… and
//! Remove…. Its chevron opens the card's rows: Profile, Start with login, Logs, Terminals at most, Driven from, and
//! the Windows row while the server runs. Add a server… comes last, greyed at 16 servers.
//!
//! A window inside a pane of a session server never opens (main.rs), so the page always belongs to the servers'
//! owner.

use std::collections::{BTreeSet, HashMap};

use boltty_client::servers::ServerState;
use boltty_state::instances::{MAIN, MAX_INSTANCES, Profile};
use serde_json::{Map, Value, json};

use crate::settings::{ButtonAction, Dot, Page, PageContext, Row, whole_number};

/// What the page says above the cards when the window may manage the servers.
pub const OWNER_NOTE: &str =
    "Restart keeps the shells running. Reset\u{2026} ends them and starts afresh. Stopping a server ends its shells too.";
/// What Add a server… says at the cap.
pub const CAP_NOTE: &str = "At most 16 instances.";
/// What Terminals at most says outside its range.
pub const MAX_TERMINALS_PROBLEM: &str = "Terminals at most takes a number from 8 to 256.";

/// The least and most a server's Terminals at most takes.
const MAX_TERMINALS_RANGE: (u64, u64) = (8, 256);

/// A card's button or switch, for the server at `place` in the page's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerButton {
    pub place: u8,
    pub act: ServerAct,
    /// The card's main button.
    pub primary: bool,
}

/// What a card's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerAct {
    /// The chevron: opens or folds the card's rows.
    Fold,
    OpenWindow,
    Start,
    Stop,
    Restart,
    Update,
    /// The menu with Reset… and Remove….
    More,
    /// The Start with login switch: enables or disables the server's user unit.
    StartWithLogin,
    /// Add a server…, under the cards.
    Add,
    /// The Windows row's Reopen closed window….
    ReopenClosed,
}

/// What the page shows besides the settings file: each server's state, the open cards, the line under a card after
/// an action, and whether the window may manage the servers.
#[derive(Clone, Debug, Default)]
pub struct ServersView {
    /// The servers as last read, `main` first and the others by name.
    pub states: Vec<ServerState>,
    /// The cards whose rows are open, by server name.
    pub open: BTreeSet<String>,
    /// The line under a card after an action (Restart's "Session server restarted …"), by server name.
    pub notes: HashMap<String, String>,
    /// The window's own server, whose Windows row reopens its closed windows here.
    pub own: String,
}

/// `text` as a name that lives as long as the window (a row key, a record group), made once per text; the page has
/// at most 16 servers with a handful of names each.
fn kept(text: String) -> &'static str {
    thread_local! {
        static NAMES: std::cell::RefCell<HashMap<String, &'static str>> = std::cell::RefCell::default();
    }
    NAMES.with(|names| *names.borrow_mut().entry(text.clone()).or_insert_with(|| Box::leak(text.into_boxed_str())))
}

/// A row key of server `name`'s own setting `field` (`instance:NAME:FIELD`), which Settings writes to that server's
/// entry of the settings file.
pub fn row_key(name: &str, field: &str) -> &'static str {
    kept(format!("instance:{name}:{field}"))
}

/// The record group of server `name`'s card buttons, `instance-card:NAME`.
pub fn card_group(name: &str) -> &'static str {
    kept(format!("instance-card:{name}"))
}

/// A row that only says something, under a landmark carrying its text.
fn note(text: &str, landmark: &'static str) -> Row {
    let mut fields = Map::new();
    fields.insert("text".into(), json!(text));
    Row::buttons("", text.to_owned(), Vec::new()).landmark(landmark, 0, fields).user_data()
}

/// A Light window's note at the top of a page whose features its server holds off: the reason, `then`, and Open
/// Servers, under the landmark `light-note`.
pub fn light_note(name: &str, then: &str) -> Row {
    let text = format!("Off on the Light server {name}. {then}");
    let mut fields = Map::new();
    fields.insert("text".into(), json!(text));
    Row::buttons("", text, vec![("Open Servers".into(), ButtonAction::OpenPage(Page::Servers))])
        .landmark("light-note", 0, fields)
        .user_data()
}

/// "1 pane", "2 panes", "0 panes".
fn panes_words(count: usize) -> String {
    if count == 1 { "1 pane".to_owned() } else { format!("{count} panes") }
}

/// "5 h 12 min", "12 min", "40 s".
fn uptime_words(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds / 60),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

/// The card's state in words, and the dot that goes with them (never the state alone).
fn state_words(state: &ServerState) -> (String, Dot) {
    if !state.running {
        return ("Stopped".to_owned(), Dot::Grey);
    }
    let version = state.version.clone().unwrap_or_default();
    if state.runs_installed == Some(false) {
        return (format!("Another build: {version} runs, {} is installed", boltty_client::BUILD_VERSION), Dot::Yellow);
    }
    let mut words = format!("Running {version}");
    if let Some(pid) = state.pid {
        words.push_str(&format!(" \u{b7} pid {pid}"));
    }
    if let Some(up) = state.uptime_secs {
        words.push_str(&format!(" \u{b7} up {}", uptime_words(up)));
    }
    (words, Dot::Green)
}

/// The profile's word on the card.
fn profile_word(profile: Profile) -> &'static str {
    match profile {
        Profile::Full => "Full",
        Profile::Light => "Light",
    }
}

/// A card button of the server at `place`.
fn button(place: usize, act: ServerAct, primary: bool) -> ButtonAction {
    ButtonAction::Server(ServerButton { place: u8::try_from(place).unwrap_or(u8::MAX), act, primary })
}

/// The head of server `state`'s card, at `place`: its name, profile, state, pane count and buttons.
fn head(context: &PageContext<'_>, place: usize, state: &ServerState) -> Row {
    let view = context.servers;
    let name = &state.name;
    let (words, dot) = state_words(state);
    let panes = panes_words(state.panes);
    let buttons: Vec<(gpui::SharedString, ButtonAction)> = if !state.running {
        vec![
            ("Start".into(), button(place, ServerAct::Start, true)),
            ("Open window".into(), button(place, ServerAct::OpenWindow, false)),
            (format!("More for {name}").into(), button(place, ServerAct::More, false)),
        ]
    } else if state.runs_installed == Some(false) {
        vec![
            ("Update".into(), button(place, ServerAct::Update, true)),
            ("Open window".into(), button(place, ServerAct::OpenWindow, false)),
            ("Stop".into(), button(place, ServerAct::Stop, false)),
            ("Restart".into(), button(place, ServerAct::Restart, false)),
            (format!("More for {name}").into(), button(place, ServerAct::More, false)),
        ]
    } else {
        vec![
            ("Open window".into(), button(place, ServerAct::OpenWindow, true)),
            ("Stop".into(), button(place, ServerAct::Stop, false)),
            ("Restart".into(), button(place, ServerAct::Restart, false)),
            (format!("More for {name}").into(), button(place, ServerAct::More, false)),
        ]
    };
    let mut fields = Map::new();
    fields.insert("instance".into(), json!(name));
    fields.insert("profile".into(), json!(profile_word(state.profile)));
    fields.insert("state".into(), json!(words));
    fields.insert("panes_text".into(), json!(panes));
    let open = view.open.contains(name);
    let chevron = if open { format!("Hide the settings of {name}") } else { format!("Show the settings of {name}") };
    let index = u32::try_from(place).unwrap_or(u32::MAX);
    let mut row = Row::buttons(name.clone(), profile_word(state.profile), buttons)
        .record_group(card_group(name))
        .chevron(chevron, open, button(place, ServerAct::Fold, false))
        .landmark("server-card", index, fields)
        .landmark("server-card-head", index, Map::new())
        .landmark("server-card-name", index, Map::from_iter([("instance".to_owned(), json!(name))]))
        .landmark("server-card-state", index, Map::from_iter([("instance".to_owned(), json!(name))]))
        .user_data();
    row.status = Some((dot, format!("{words} \u{b7} {panes}")));
    row.min_height = Some(crate::tokens::SERVER_CARD_HEAD_HEIGHT);
    row
}

/// The value server `name`'s entry sets for `field`, if it sets one.
fn own_value(context: &PageContext<'_>, name: &str, field: &str) -> Option<Value> {
    context.config.instance(name).and_then(|entry| entry.settings.get(field).cloned())
}

/// The rows of server `state`'s open card.
fn card_rows(context: &PageContext<'_>, place: usize, state: &ServerState) -> Vec<Row> {
    let name = state.name.as_str();
    let light = state.profile == Profile::Light;
    let mut rows = Vec::new();

    let profile_key = row_key(name, "profile");
    let profile = json!(state.profile.name());
    let mut profile_row = Row::segments(
        profile_key,
        "Profile",
        "Full has everything. Light has sessions only: no AI help, no agent API, no Blocks.",
        &[("Full", json!("full")), ("Light", json!("light"))],
        &profile,
    )
    .record_group(profile_key);
    // main is Full by default, every other server Light.
    let (default, default_words) = if name == MAIN { (Profile::Full, "Full") } else { (Profile::Light, "Light") };
    profile_row = profile_row.own_reset(state.profile != default, default_words, vec![(profile_key, None)]);
    rows.push(profile_row);

    let login_key = row_key(name, "start_with_login");
    let mut login = Row::switch(
        login_key,
        "Start with login",
        format!("Its user unit, {}, starts when you log in.", boltty_client::servers::unit_of(name)),
        state.enabled,
    )
    .record_group(login_key)
    .user_data();
    login.action = Some(button(place, ServerAct::StartWithLogin, false));
    rows.push(login);

    let log_key = row_key(name, "log");
    let log_default = if light { "commands_and_output" } else { "off" };
    let log_set = own_value(context, name, "log");
    let log_now = log_set.clone().unwrap_or_else(|| json!(log_default));
    let log_default_words = if light { "Commands and output" } else { "Off" };
    rows.push(
        Row::segments(
            log_key,
            "Logs",
            "What the server writes to its log folder.",
            &[("Off", json!("off")), ("Commands", json!("commands")), ("Commands and output", json!("commands_and_output"))],
            &log_now,
        )
        .record_group(log_key)
        .own_reset(log_set.is_some(), log_default_words, vec![(log_key, None)])
        .reset_with_page(kept(format!("Logs of {name}")), value_words(&log_now)),
    );

    let max_key = row_key(name, "max_terminals");
    let max_default: u64 = if light { 64 } else { 128 };
    let max_set = own_value(context, name, "max_terminals");
    let max_now = max_set.as_ref().and_then(Value::as_u64).unwrap_or(max_default);
    rows.push(
        Row::field(max_key, "Terminals at most", "How many terminals the server keeps at once.", max_now.to_string(), whole_number)
            .record_group(max_key)
            .within_saying(MAX_TERMINALS_RANGE.0, MAX_TERMINALS_RANGE.1, MAX_TERMINALS_PROBLEM)
            .own_reset(max_set.is_some(), max_default.to_string(), vec![(max_key, None)])
            .reset_with_page(kept(format!("Terminals at most of {name}")), max_now.to_string()),
    );
    if let Some(problem) = context.accounts.row_errors.get(max_key) {
        let mut fields = Map::new();
        fields.insert("text".into(), json!(problem));
        rows.push(Row::buttons("", problem.clone(), Vec::new()).landmark("server-max-error", 0, fields).user_data());
    }

    let driven_key = row_key(name, "driven_from");
    let drivers: Vec<String> = context.config.instance(name).map(|entry| entry.driven_from.clone()).unwrap_or_default();
    for other in context.servers.states.iter().map(|other| other.name.clone()).filter(|other| other != name) {
        let on = drivers.contains(&other);
        let label = format!("{other} may drive {name}");
        let now = drivers.clone();
        let who = other.clone();
        let mut row = Row::switch(
            driven_key,
            label.clone(),
            "Programs in its panes may use this server's sessions: new, run, send, capture, wait and kill.",
            on,
        )
        .record_group(driven_key)
        .user_data()
        .writes(move |_| {
            let mut list = now.clone();
            if list.contains(&who) {
                list.retain(|name| *name != who);
            } else {
                list.push(who.clone());
            }
            vec![(driven_key, (!list.is_empty()).then(|| json!(list)))]
        });
        row.control_label = Some(label.into());
        rows.push(row);
    }

    if state.running {
        let windows_key = row_key(name, "windows");
        let buttons = if name == context.servers.own {
            vec![("Reopen closed window\u{2026}".into(), button(place, ServerAct::ReopenClosed, false))]
        } else {
            Vec::new()
        };
        rows.push(
            Row::buttons("Windows", "Closed windows keep their tabs, and their shells keep running.", buttons)
                .record_group(windows_key)
                .user_data(),
        );
        if let Some(last) = rows.last_mut() {
            last.key = windows_key;
        }
    }
    rows
}

/// A stored value as its segment says it.
fn value_words(value: &Value) -> String {
    match value.as_str() {
        Some("off") => "Off".to_owned(),
        Some("commands") => "Commands".to_owned(),
        Some("commands_and_output") => "Commands and output".to_owned(),
        Some(other) => other.to_owned(),
        None => value.to_string(),
    }
}

pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let view = context.servers;
    let mut rows = vec![note(OWNER_NOTE, "servers-owner-note")];
    // The planted fault `servers-wrong-card-order` lists the servers in the settings file's order.
    let mut states: Vec<&ServerState> = view.states.iter().collect();
    if context.faults.is("servers-wrong-card-order") {
        let order: Vec<&str> = context.config.instances.iter().map(|entry| entry.name.as_str()).collect();
        states.sort_by_key(|state| order.iter().position(|name| *name == state.name).map_or(0, |at| at + 1));
    }
    for state in states {
        let place = view.states.iter().position(|other| other.name == state.name).unwrap_or(0);
        rows.push(head(context, place, state));
        if let Some(line) = view.notes.get(&state.name) {
            let mut fields = Map::new();
            fields.insert("instance".into(), json!(state.name));
            fields.insert("text".into(), json!(line));
            rows.push(
                Row::buttons("", line.clone(), Vec::new())
                    .landmark("server-card-note", u32::try_from(place).unwrap_or(u32::MAX), fields)
                    .user_data(),
            );
        }
        if view.open.contains(&state.name) {
            rows.extend(card_rows(context, place, state));
        }
    }
    let at_cap = view.states.len() >= MAX_INSTANCES;
    let description = if at_cap { CAP_NOTE } else { "A new server is Light and stopped until you start it." };
    let mut add = Row::buttons("", description, vec![("Add a server\u{2026}".into(), button(0, ServerAct::Add, false))])
        .user_data();
    if at_cap {
        add = add.locked();
    }
    rows.push(add);
    rows
}
