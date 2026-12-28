//! Named sessions and the clients that show them.
//!
//! A session is a tab (a workspace group) with a name: today's tab name, or under `session_names =
//! "title_and_handle"` a separate handle. Lookups are exact, by name, handle or pane id, never by prefix.
//!
//! Each window names itself as a client (`client` in its v3 `hello`) and gets its own current tab, its own focused
//! pane in each tab and its own detached sessions; the workspace's layout and names stay shared. Connections that
//! name no client share one view, the legacy view, which behaves as every window did before clients had views.
//!
//! A pane shown by several clients takes one size, chosen by `shared_pane_size`: the grid of the client that typed in
//! it last, or the smallest or largest grid of the clients showing it.
#[path = "session_facts.rs"]
mod facts;
#[path = "handover/sessions.rs"]
mod handover;

pub use facts::{value_key, value_text};

use super::{CoreError, Engine, State, error, fields, invalid, number, string};
use crate::{faults, session::Workspace, tab_name};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// The client key of connections that name no client.
pub(super) const LEGACY: &str = "";
/// The most terminals `max_terminals` may allow, and so the most a workspace may hold.
pub const MAX_TERMINALS_CAP: usize = 256;
/// The fewest terminals `max_terminals` may allow.
pub const MAX_TERMINALS_FLOOR: usize = 8;
/// The most history lines `scrollback_lines` may ask for.
pub const SCROLLBACK_CAP: usize = 100_000;
/// The connections every server allows at least, whatever `max_terminals` is.
const BASE_CONNECTIONS: usize = 1024;

/// What `session_list` lists: only named tabs, or every tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionList {
    #[default]
    Named,
    All,
}

/// What a session name may be (`session_names`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SessionNames {
    /// The tab's name, by the rename rules, unique on the server.
    #[default]
    Title,
    /// The same, but only ASCII letters, digits, `-`, `_` and `.`.
    Plain,
    /// A free title that need not be unique, and a separate unique handle of the plain characters.
    TitleAndHandle,
}

/// Whose grid a pane shown by several clients takes (`shared_pane_size`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SharedPaneSize {
    /// The client that typed in the pane last.
    #[default]
    Latest,
    /// The smallest rows and the smallest columns of the clients showing it.
    Smallest,
    /// The largest rows and the largest columns of the clients showing it.
    Largest,
}

/// What a command typed inside a pane may do (`pane_commands`). No value makes it the owner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaneCommands {
    /// The five verbs without asking; rights over its own session asked in the window.
    #[default]
    VerbsAndAsk,
    /// The five verbs only.
    Verbs,
    /// Each use asked in the window.
    AskEveryTime,
    /// Nothing: a pane's command is an agent, as before sessions.
    Off,
}

impl PaneCommands {
    /// The value as the config file and the socket API spell it.
    pub fn name(self) -> &'static str {
        match self {
            Self::VerbsAndAsk => "verbs_and_ask",
            Self::Verbs => "verbs",
            Self::AskEveryTime => "ask_every_time",
            Self::Off => "off",
        }
    }

    /// The value the config file and the socket API name `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::VerbsAndAsk, Self::Verbs, Self::AskEveryTime, Self::Off].into_iter().find(|v| v.name() == name)
    }

    /// Whether going from `self` to `to` allows nothing `self` did not: then an edit of the file applies at once.
    pub fn tightens_to(self, to: Self) -> bool {
        to == self || to == Self::Off || (self == Self::VerbsAndAsk && matches!(to, Self::Verbs | Self::AskEveryTime))
    }

    /// Whether a pane may hold rights over its own session.
    pub fn grants(self) -> bool {
        matches!(self, Self::VerbsAndAsk | Self::AskEveryTime)
    }
}

/// The session server's settings for sessions, as the config file gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionSettings {
    pub session_list: SessionList,
    pub session_names: SessionNames,
    pub shared_pane_size: SharedPaneSize,
    /// Terminals open at most, from [`MAX_TERMINALS_FLOOR`] to [`MAX_TERMINALS_CAP`].
    pub max_terminals: usize,
    /// History lines a new terminal keeps, up to [`SCROLLBACK_CAP`].
    pub scrollback_lines: usize,
    /// How much of the user's own shell's output a pane keeps, raw and masked each, in MiB, within
    /// [`SHELL_OUTPUT_MIB`](super::kept_output::SHELL_OUTPUT_MIB).
    pub shell_output_mib: usize,
    /// How much output a pane keeps of its finished commands, raw and masked together, in MiB: 0 for no limit, or
    /// within [`FINISHED_OUTPUT_MIB`](super::kept_output::FINISHED_OUTPUT_MIB).
    pub finished_output_mib: usize,
    /// Whether "Detach other clients" may detach anyone (`detached_window = "cover"`); false for `"never"`.
    pub detach_others: bool,
    /// What a command typed in a pane may do, as the file says; the server applies a loosening only with the
    /// window's yes (see `sessions_pane.rs`).
    pub pane_commands: PaneCommands,
    /// Whether an attached terminal passes a program's copy (OSC 52) on to the terminal it runs in, as the file says;
    /// turning it on from the file waits for the window's yes, as a looser `pane_commands` does.
    pub forward_clipboard: bool,
    /// Whether a terminal made now lets a program ask for Kitty's keyboard protocol and modifyOtherKeys
    /// (`extended_keys`); a terminal keeps what it was made with.
    pub extended_keys: bool,
}

impl Default for SessionSettings {
    fn default() -> Self {
        Self {
            session_list: SessionList::default(),
            session_names: SessionNames::default(),
            shared_pane_size: SharedPaneSize::default(),
            max_terminals: 128,
            scrollback_lines: 10_000,
            shell_output_mib: 1,
            finished_output_mib: 64,
            detach_others: true,
            pane_commands: PaneCommands::default(),
            forward_clipboard: false,
            extended_keys: true,
        }
    }
}

/// Whether `name` holds only the characters a plain name or a handle may hold, 1 to 64 of them.
pub fn plain_name(name: &str) -> bool {
    (1..=tab_name::MAX_CHARS).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

thread_local! {
    /// The client the request being served on this thread comes from (set by the transport per connection).
    static REQUEST_CLIENT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Names the client whose requests this thread serves: its id, the legacy view for an owner connection that named
/// none, or None for a connection that is not the owner.
pub fn set_request_client(client: Option<&str>) {
    REQUEST_CLIENT.with(|c| *c.borrow_mut() = client.map(str::to_owned));
}

pub(super) fn request_client() -> String {
    REQUEST_CLIENT.with(|c| c.borrow().clone()).unwrap_or_default()
}

/// One client's own view of the shared workspace.
#[derive(Default)]
pub(super) struct ClientView {
    /// Open connections naming this client; the view ends with the last.
    connections: usize,
    /// A pane of the client's current tab; None until it chooses one (it then sees the last tab chosen by anyone).
    active: Option<String>,
    /// The pane the client focused in each tab it focused one in.
    focus: BTreeSet<String>,
    /// A pane of each session detached from this client.
    detached: BTreeSet<String>,
    /// Whether the client has sized a pane: only a client that draws panes counts as showing one.
    draws: bool,
}

/// What one pane's clients asked of its size.
#[derive(Default)]
struct PaneSize {
    /// Each client's grid for the pane, with the order in which it was given.
    grids: BTreeMap<String, (usize, usize, u64)>,
    /// The client that typed in the pane last.
    typer: Option<String>,
}

/// Every client's view and every pane's sizes.
#[derive(Default)]
pub(super) struct Clients {
    views: BTreeMap<String, ClientView>,
    connections: BTreeMap<u64, String>,
    panes: BTreeMap<String, PaneSize>,
    order: u64,
    /// Each session's handle, by a pane of it (`session_names = "title_and_handle"`).
    handles: BTreeMap<String, String>,
    /// Each session's values, by a pane of it.
    values: BTreeMap<String, facts::Values>,
    /// How many named clients have come and how many have gone since the server started, so a look a few times a
    /// second sees a client that came and went between two looks.
    arrived: u64,
    left: u64,
}

impl Clients {
    /// Whether client `client` has a connection now.
    pub(super) fn has_view(&self, client: &str) -> bool {
        self.views.contains_key(client)
    }

    /// The index of the group `client` has as its current tab.
    pub(super) fn active(&self, workspace: &Workspace, client: &str) -> usize {
        if client == LEGACY || faults::shared_view() {
            return workspace.active;
        }
        self.views
            .get(client)
            .and_then(|view| view.active.as_ref())
            .and_then(|pane| workspace.groups.iter().position(|g| g.layout.contains(pane)))
            .unwrap_or(workspace.active)
    }

    /// Makes the tab holding `pane` the current one of `client`, a client with a view of its own; a tab detached from
    /// it stays detached.
    pub(super) fn show(&mut self, client: &str, pane: String) {
        if let Some(view) = self.views.get_mut(client) {
            view.active = Some(pane);
        }
    }

    /// Whether group `index` is detached from `client`.
    fn detached(&self, workspace: &Workspace, client: &str, index: usize) -> bool {
        let group = &workspace.groups[index];
        self.views.get(client).is_some_and(|view| view.detached.iter().any(|pane| group.layout.contains(pane)))
    }

    /// The clients that show group `index`: those whose current tab it is, that draw panes and have not detached it.
    fn showing(&self, workspace: &Workspace, index: usize) -> Vec<&str> {
        self.views
            .iter()
            .filter(|(id, view)| {
                view.connections > 0
                    && view.draws
                    && self.active(workspace, id) == index
                    && !self.detached(workspace, id, index)
            })
            .map(|(id, _)| id.as_str())
            .collect()
    }

    /// The size pane `pane` should have by `rule`, or None when no client gave it one.
    fn target(&self, workspace: &Workspace, pane: &str, rule: SharedPaneSize) -> Option<(usize, usize)> {
        let sizes = self.panes.get(pane)?;
        let latest = |among: &mut dyn Iterator<Item = &(usize, usize, u64)>| {
            among.max_by_key(|(_, _, order)| *order).map(|(rows, cols, _)| (*rows, *cols))
        };
        if faults::size_first_client() {
            return sizes.grids.values().min_by_key(|(_, _, order)| *order).map(|(r, c, _)| (*r, *c));
        }
        let index = workspace.groups.iter().position(|g| g.layout.contains(pane));
        let showing: Vec<&str> = index.map(|i| self.showing(workspace, i)).unwrap_or_default();
        let shown: Vec<&(usize, usize, u64)> =
            showing.iter().filter_map(|client| sizes.grids.get(*client)).collect();
        if shown.is_empty() {
            return latest(&mut sizes.grids.values());
        }
        match rule {
            SharedPaneSize::Latest => sizes
                .typer
                .as_ref()
                .filter(|typer| showing.contains(&typer.as_str()))
                .and_then(|typer| sizes.grids.get(typer))
                .map(|(rows, cols, _)| (*rows, *cols))
                .or_else(|| latest(&mut shown.iter().copied())),
            SharedPaneSize::Smallest => Some((
                shown.iter().map(|g| g.0).min().unwrap_or(1),
                shown.iter().map(|g| g.1).min().unwrap_or(1),
            )),
            SharedPaneSize::Largest => Some((
                shown.iter().map(|g| g.0).max().unwrap_or(1),
                shown.iter().map(|g| g.1).max().unwrap_or(1),
            )),
        }
    }

    /// The handle of group `index`: the one it was given, else under `title_and_handle` its name when that is a plain
    /// name no other group goes by, as a name made before the switch is found by.
    fn handle(&self, workspace: &Workspace, index: usize) -> Option<String> {
        let group = &workspace.groups[index];
        let given = |g: &crate::session::WorkspaceGroup| {
            self.handles.iter().find(|(pane, _)| g.layout.contains(pane)).map(|(_, handle)| handle.clone())
        };
        if let Some(handle) = given(group) {
            return Some(handle);
        }
        let name = group.name.as_deref().filter(|name| plain_name(name))?;
        let taken = workspace.groups.iter().enumerate().any(|(i, g)| {
            i != index && (given(g).as_deref() == Some(name) || (given(g).is_none() && g.name.as_deref() == Some(name)))
        });
        (!taken).then(|| name.to_owned())
    }
}

impl State {
    /// The client owner connection `connection` serves ([`LEGACY`] when it named none).
    pub(super) fn clients_of_connection(&self, connection: u64) -> String {
        self.clients.connections.get(&connection).cloned().unwrap_or_default()
    }

    /// Makes group `index` client `client`'s current tab (the shared one for the legacy view).
    pub(super) fn set_client_active(&mut self, client: &str, index: usize) {
        if client == LEGACY || faults::shared_view() {
            self.workspace.active = index;
            return;
        }
        let group = &self.workspace.groups[index];
        if let Some(view) = self.clients.views.get_mut(client) {
            let own = view.focus.iter().find(|pane| group.layout.contains(pane)).cloned();
            view.detached.retain(|pane| !group.layout.contains(pane));
            view.active = Some(own.unwrap_or_else(|| group.focus.clone()));
        }
    }

    /// Detaches group `index` from client `client`; a window that names no client cannot be covered.
    pub(super) fn detach_client(&mut self, client: &str, index: usize) -> Result<(), CoreError> {
        let focus = self.workspace.groups[index].focus.clone();
        match self.clients.views.get_mut(client).filter(|_| client != LEGACY) {
            Some(view) => {
                view.detached.insert(focus);
                Ok(())
            }
            None => Err(invalid("this window cannot be detached; it is older than detached sessions")),
        }
    }
}

/// The text a refused name gets.
const NAME_RULES: &str =
    "a session name may not hold control or bidirectional characters or spaces at its ends, and has 1 to 64 characters";
const PLAIN_RULES: &str =
    "a session name may hold only ASCII letters, digits, '-', '_' and '.' (session_names is \"plain\")";
const HANDLE_RULES: &str = "a handle has 1 to 64 ASCII letters, digits, '-', '_' or '.'";
const TAKEN: &str = "Another session has that name";

impl Engine {
    /// Takes the sessions' settings from the config file (at start and after each change of the file).
    pub fn configure_sessions(&self, settings: SessionSettings) {
        let (changed, in_force) = {
            let mut s = self.0.0.lock().unwrap();
            let changed = s.settings != settings;
            // The planted `extended-keys-live`: a change reaches the open terminals, which must keep theirs.
            if s.settings.extended_keys != settings.extended_keys && faults::planted("extended-keys-live") {
                for tab in s.tabs.values() {
                    tab.terminal.lock().unwrap().set_extended_keys(settings.extended_keys);
                }
            }
            s.settings = settings;
            Self::pane_commands_from_file(&mut s, settings.pane_commands);
            Self::forward_clipboard_from_file(&mut s, settings.forward_clipboard);
            (changed, Self::sessions_settings(&s))
        };
        self.configure_kept(&in_force);
        if changed {
            self.apply_sizes();
            self.0.1.workspace_signal.notify();
            self.0.1.window_signal.notify();
        }
    }

    /// The workspace as it is, also while the server stops: only the planted fault `layout-save-not-held` saves
    /// from it.
    pub fn workspace_unchecked(&self) -> Workspace {
        self.0.0.lock().unwrap().workspace.clone()
    }

    /// The sessions' settings in force: the configured ones, or every default under the planted fault
    /// `session-setting-ignored`.
    pub(super) fn sessions_settings(s: &State) -> SessionSettings {
        if faults::session_setting_ignored() { SessionSettings::default() } else { s.settings }
    }

    /// How many terminals may be open at once.
    pub(super) fn terminal_limit(s: &State) -> usize {
        if faults::terminals_fixed_64() { 64 } else { Self::sessions_settings(s).max_terminals }
    }

    /// Whether a terminal opened now has extended keys (the planted `extended-keys-ignored` makes none with them;
    /// `session-setting-ignored` reads the default).
    pub(super) fn extended_keys(s: &State) -> bool {
        if faults::planted("extended-keys-ignored") {
            return false;
        }
        faults::planted("session-setting-ignored") || Self::sessions_settings(s).extended_keys
    }

    /// How many lines of history a terminal opened now keeps.
    pub(super) fn history_lines(s: &State) -> usize {
        if faults::scrollback_fixed() { 10_000 } else { Self::sessions_settings(s).scrollback_lines }
    }

    /// The refusal of a terminal past the limit.
    pub(super) fn terminal_limit_error(limit: usize) -> CoreError {
        if faults::terminals_fixed_64() {
            return error("resource_limit", "tab limit or engine shut down");
        }
        error("resource_limit", format!("max_terminals is {limit}; close a terminal or raise max_terminals"))
    }

    /// How many connections the server takes at once: enough for two windows with two connections per pane at
    /// `max_terminals`, and never fewer than 1,024.
    pub fn connection_limit(&self) -> usize {
        if faults::connections_fixed() {
            return BASE_CONNECTIONS;
        }
        let s = self.0.0.lock().unwrap();
        BASE_CONNECTIONS.max(4 * Self::terminal_limit(&s) + 64)
    }

    /// How many clients (windows and attached terminals) are connected now.
    pub fn client_count(&self) -> usize {
        // A connection that named no client in its hello (an owner's script, a gate) is not a client.
        self.0.0.lock().unwrap().clients.views.keys().filter(|client| client.as_str() != LEGACY).count()
    }

    /// The clients now (as [`Engine::client_count`]), and how many named clients have arrived and left so far.
    pub fn client_comings(&self) -> (usize, u64, u64) {
        let s = self.0.0.lock().unwrap();
        let clients = &s.clients;
        let now = clients.views.keys().filter(|client| client.as_str() != LEGACY).count();
        (now, clients.arrived, clients.left)
    }

    /// Owner connection `connection` serves client `client` (its id, or [`LEGACY`]) from now on.
    pub fn client_attach(&self, connection: u64, client: &str) {
        let mut s = self.0.0.lock().unwrap();
        let clients = &mut s.clients;
        if let Some(old) = clients.connections.insert(connection, client.to_owned()) {
            if old == client {
                return;
            }
            if let Some(view) = clients.views.get_mut(&old) {
                view.connections = view.connections.saturating_sub(1);
            }
        }
        if client != LEGACY && !clients.views.contains_key(client) {
            clients.arrived += 1;
        }
        clients.views.entry(client.to_owned()).or_default().connections += 1;
    }

    /// Connection `connection` closed: a client whose last connection it was leaves, and the panes it showed take
    /// the sizes of the clients still showing them.
    pub fn client_connection_closed(&self, connection: u64) {
        let left = {
            let mut s = self.0.0.lock().unwrap();
            let clients = &mut s.clients;
            let Some(client) = clients.connections.remove(&connection) else { return };
            let ended = clients.views.get_mut(&client).is_some_and(|view| {
                view.connections = view.connections.saturating_sub(1);
                view.connections == 0
            });
            if ended {
                if client != LEGACY {
                    clients.left += 1;
                }
                // The window groups it holds stay its own for their grace (window_groups.rs).
                s.windows.client_left(&client, std::time::Instant::now());
                let clients = &mut s.clients;
                clients.views.remove(&client);
                for sizes in clients.panes.values_mut() {
                    sizes.grids.remove(&client);
                    if sizes.typer.as_deref() == Some(client.as_str()) {
                        sizes.typer = None;
                    }
                }
            }
            ended
        };
        if left {
            self.apply_sizes();
            self.0.1.workspace_signal.notify();
        }
    }

    /// The workspace as the requesting client sees it. The legacy view gets it exactly as before; a named client gets
    /// its own current tab and focus, each group's count of other clients showing it, and its detached sessions.
    pub(super) fn workspace_view(&self, s: &State) -> Value {
        let client = request_client();
        if client == LEGACY {
            return json!(s.workspace);
        }
        let clients = &s.clients;
        let workspace = &s.workspace;
        let mut value = json!(workspace);
        value["active"] = json!(clients.active(workspace, &client));
        let view = clients.views.get(&client);
        let mut detached = Vec::new();
        for (index, group) in workspace.groups.iter().enumerate() {
            if let Some(focus) = view.and_then(|v| v.focus.iter().find(|pane| group.layout.contains(pane))) {
                value["groups"][index]["focus"] = json!(focus);
            }
            let others = clients.showing(workspace, index).into_iter().filter(|id| *id != client).count();
            value["groups"][index]["clients"] = json!(others);
            if clients.detached(workspace, &client, index) {
                detached.push(group.layout.leaves().into_iter().next().unwrap_or_default());
            }
        }
        value["detached"] = json!(detached);
        value
    }

    /// After a client's `workspace_set`: its current tab and the focus of each tab are its own from now on.
    pub(super) fn workspace_chosen(&self, s: &mut State) {
        let client = request_client();
        if client == LEGACY {
            return;
        }
        let workspace = &s.workspace;
        let Some(view) = s.clients.views.get_mut(&client) else { return };
        view.active = workspace.groups.get(workspace.active).map(|g| g.focus.clone());
        for group in &workspace.groups {
            view.focus.retain(|pane| !group.layout.contains(pane));
            view.focus.insert(group.focus.clone());
        }
    }

    /// A client's `resize` of a pane: records its grid and gives the pane the size the rule picks. Replies with the
    /// pane's size.
    pub(super) fn client_resize(&self, pane: &str, rows: usize, cols: usize) -> Result<(usize, usize), CoreError> {
        super::dimensions(rows, cols)?;
        self.tab(pane, true)?;
        {
            let client = request_client();
            let mut s = self.0.0.lock().unwrap();
            let clients = &mut s.clients;
            clients.order += 1;
            let order = clients.order;
            clients.panes.entry(pane.to_owned()).or_default().grids.insert(client.clone(), (rows, cols, order));
            if let Some(view) = clients.views.get_mut(&client) {
                view.draws = true;
            }
        }
        self.apply_size(pane)?;
        Ok(self.tab(pane, true)?.terminal.lock().unwrap().size_cells())
    }

    /// A client typed in `pane`: under `latest` the pane takes that client's grid before the keys reach it.
    pub(super) fn client_typed(&self, pane: &str) -> Result<(), CoreError> {
        let client = request_client();
        let changed = {
            let mut s = self.0.0.lock().unwrap();
            let sizes = s.clients.panes.entry(pane.to_owned()).or_default();
            let changed = sizes.typer.as_deref() != Some(client.as_str());
            sizes.typer = Some(client);
            changed
        };
        if changed {
            self.apply_size(pane)?;
        }
        Ok(())
    }

    /// Gives `pane` the size its clients' grids and the rule pick, if that differs from its size now.
    fn apply_size(&self, pane: &str) -> Result<(), CoreError> {
        let target = {
            let s = self.0.0.lock().unwrap();
            let rule = Self::sessions_settings(&s).shared_pane_size;
            s.clients.target(&s.workspace, pane, rule)
        };
        let Some((rows, cols)) = target else { return Ok(()) };
        let tab = self.tab(pane, true)?;
        if tab.terminal.lock().unwrap().size_cells() != (rows, cols) {
            self.resize(pane, rows, cols)?;
        }
        Ok(())
    }

    /// Applies the size rule to every pane a client sized, after who shows what changed.
    pub(super) fn apply_sizes(&self) {
        let panes: Vec<String> = self.0.0.lock().unwrap().clients.panes.keys().cloned().collect();
        for pane in panes {
            if self.apply_size(&pane).is_err() {
                self.0.0.lock().unwrap().clients.panes.remove(&pane);
            }
        }
    }

    /// A pane closed: it has no sizes left to keep, and its session's handle and values move to another of its panes.
    pub(super) fn forget_pane(s: &mut State, pane: &str) {
        s.clients.panes.remove(pane);
        s.pane_door.started_from.remove(pane);
        let other = s
            .workspace
            .groups
            .iter()
            .find(|g| g.layout.contains(pane))
            .and_then(|g| g.layout.leaves().into_iter().find(|leaf| leaf != pane));
        s.clients.move_values(pane, other.as_ref());
        if let (Some(handle), Some(other)) = (s.clients.handles.remove(pane), other) {
            s.clients.handles.insert(other, handle);
        }
    }

    /// The index of the group that holds pane `id`.
    fn group_of(s: &State, id: &str) -> Result<usize, CoreError> {
        s.workspace.groups.iter().position(|g| g.layout.contains(id)).ok_or_else(|| error("not_found", "unknown session"))
    }

    /// The id a session goes by: its first pane in layout order.
    fn session_id(s: &State, index: usize) -> String {
        s.workspace.groups[index].layout.leaves().into_iter().next().unwrap_or_default()
    }

    /// The group `name` names exactly: by name (or handle under `title_and_handle`) when exactly one group goes by
    /// it, or by any pane id of it. Never by prefix or pattern.
    pub(super) fn find_session(&self, s: &State, name: &str) -> Option<usize> {
        let names = Self::sessions_settings(s).session_names;
        let called = |index: usize| -> Option<String> {
            if names == SessionNames::TitleAndHandle {
                s.clients.handle(&s.workspace, index)
            } else {
                s.workspace.groups[index].name.clone()
            }
        };
        if faults::name_prefix_lookup() {
            return (0..s.workspace.groups.len())
                .find(|i| called(*i).is_some_and(|called| !name.is_empty() && called.starts_with(name)));
        }
        let matches: Vec<usize> =
            (0..s.workspace.groups.len()).filter(|i| called(*i).as_deref() == Some(name)).collect();
        if let [only] = matches[..] {
            return Some(only);
        }
        if !matches.is_empty() {
            return None;
        }
        s.workspace.groups.iter().position(|g| g.layout.contains(name))
    }

    /// Whether a group other than `except` already goes by `name` as its name (or handle, with `handle`).
    fn taken(s: &State, name: &str, handle: bool, except: Option<usize>) -> bool {
        if faults::name_not_unique() {
            return false;
        }
        (0..s.workspace.groups.len()).filter(|i| Some(*i) != except).any(|i| {
            if handle {
                s.clients.handle(&s.workspace, i).as_deref() == Some(name)
            } else {
                s.workspace.groups[i].name.as_deref() == Some(name)
            }
        })
    }

    /// `session_new`: a new tab with a name, running `argv` (the user's shell by default) in `cwd` (the home folder by
    /// default). A name the rules would change or refuse is refused and nothing starts.
    pub(super) fn session_new(&self, args: &Value) -> Result<Value, CoreError> {
        let text = |key: &str| -> Result<Option<&str>, CoreError> {
            match args.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(text)) => Ok(Some(text)),
                Some(_) => Err(invalid(format!("{key} must be a string"))),
            }
        };
        let (name, handle, title) = (text("name")?, text("handle")?, text("title")?);
        let names = Self::sessions_settings(&self.0.0.lock().unwrap()).session_names;
        let checked = |raw: &str| -> Result<String, CoreError> {
            match tab_name::clean(raw) {
                Some(clean) if clean == raw => Ok(clean),
                Some(clean) if faults::create_cleans_name() => Ok(clean),
                None if raw.is_empty() => Err(invalid("a session name cannot be empty")),
                _ => Err(invalid(NAME_RULES)),
            }
        };
        let (name, handle) = if names == SessionNames::TitleAndHandle {
            let handle = match (handle, name) {
                (Some(_), Some(_)) => return Err(invalid("give the handle as handle or as name, not both")),
                (Some(handle), None) | (None, Some(handle)) => handle,
                (None, None) => return Err(invalid("handle must be a string")),
            };
            if !plain_name(handle) {
                return Err(invalid(HANDLE_RULES));
            }
            (title.and_then(tab_name::clean), Some(handle.to_owned()))
        } else {
            if handle.is_some() || title.is_some() {
                return Err(invalid("handle and title need session_names \"title_and_handle\""));
            }
            let name = checked(name.ok_or_else(|| invalid("name must be a string"))?)?;
            if names == SessionNames::Plain && !plain_name(&name) {
                return Err(invalid(PLAIN_RULES));
            }
            (Some(name), None)
        };
        let size = |key: &str, default: u64| -> Result<usize, CoreError> {
            Ok(if args.get(key).is_some() { number(args, key, 1, 1000)? } else { default } as usize)
        };
        let (rows, cols) = (size("rows", 24)?, size("cols", 80)?);
        super::dimensions(rows, cols)?;
        // `window`: the open window the new session joins (`boltty-cli new --window`); refused before anything starts.
        let window = match args.get("window") {
            None | Some(Value::Null) => None,
            Some(value) => {
                let id = value
                    .as_str()
                    .filter(|id| super::window_groups::valid_id(id))
                    .ok_or_else(|| invalid("window must be a window id: 1 to 64 printable ASCII characters"))?;
                let s = self.0.0.lock().unwrap();
                match s.windows.group(id) {
                    None => return Err(error("not_found", format!("no window {id}"))),
                    Some(group) if !group.open => return Err(invalid(format!("window {id} is closed"))),
                    Some(_) => Some(id.to_owned()),
                }
            }
        };
        let defaults = self.owner_request("shell_defaults", &json!({}))?;
        let argv = match args.get("argv") {
            None | Some(Value::Null) => defaults["argv"].clone(),
            Some(argv) => argv.clone(),
        };
        let cwd = match text("cwd")? {
            Some(cwd) => cwd.to_owned(),
            None => defaults["home"].as_str().or(defaults["cwd"].as_str()).unwrap_or("/").to_owned(),
        };
        if !Path::new(&cwd).is_absolute() || !Path::new(&cwd).is_dir() {
            return Err(invalid("cwd must be an existing absolute directory"));
        }
        let id = {
            let mut s = self.0.0.lock().unwrap();
            if let Some(handle) = &handle
                && Self::taken(&s, handle, true, None)
            {
                return Err(error("conflict", TAKEN));
            }
            if handle.is_none()
                && let Some(name) = &name
                && Self::taken(&s, name, false, None)
            {
                return Err(error("conflict", TAKEN));
            }
            let id = self.add_tab(&mut s, rows, cols, false)?;
            let group = s.workspace.groups.last_mut().expect("the group add_tab made");
            group.name = name;
            if let Some(handle) = handle {
                s.clients.handles.insert(id.clone(), handle);
            }
            if let Some(window) = &window {
                Self::place_tab_in(&mut s, &id, window);
            }
            self.0.1.workspace_signal.notify();
            self.0.1.window_signal.notify();
            id
        };
        if let Err(err) = self.request("run", &json!({"tab_id": id, "argv": argv, "cwd": cwd}), true) {
            let _ = self.request("close_tab", &json!({"tab_id": id}), true);
            return Err(err);
        }
        Ok(json!({"tab_id": id}))
    }

    /// `session_get`: the session `name` names exactly (see [`Engine::find_session`]).
    pub(super) fn session_get(&self, args: &Value) -> Result<Value, CoreError> {
        let name = string(args, "name")?;
        let s = self.0.0.lock().unwrap();
        let index = self.find_session(&s, name).ok_or_else(|| error("not_found", format!("no session named {name}")))?;
        Ok(json!({"tab_id": Self::session_id(&s, index)}))
    }

    /// `session_list`: the sessions in tab order. `trusted` is the owner, who alone gets the automatic titles of
    /// unnamed tabs under `session_list = "all"`.
    pub(super) fn session_list(&self, trusted: bool) -> Value {
        // Names are read under the state lock; automatic titles after it, since reading one locks the terminal.
        let (entries, settings) = {
            let s = self.0.0.lock().unwrap();
            let settings = Self::sessions_settings(&s);
            let entries: Vec<(String, Option<String>, Option<std::sync::Arc<super::Tab>>)> = (0..s.workspace.groups.len())
                .map(|index| {
                    let group = &s.workspace.groups[index];
                    let name = if settings.session_names == SessionNames::TitleAndHandle {
                        s.clients.handle(&s.workspace, index)
                    } else {
                        group.name.clone()
                    };
                    (Self::session_id(&s, index), name, s.tabs.get(&group.focus).cloned())
                })
                .collect();
            (entries, settings)
        };
        let titles = trusted || faults::pane_gets_titles();
        let started_from = if trusted { self.0.0.lock().unwrap().pane_door.started_from.clone() } else { Default::default() };
        let mut sessions = Vec::new();
        for (id, name, tab) in entries {
            // For the owner: the pane a session was started from, when a pane's command started it.
            let from = started_from.get(&id).cloned();
            match name {
                Some(name) if from.is_some() => {
                    sessions.push(json!({"tab_id": id, "name": name, "started_from": from}));
                }
                Some(name) => sessions.push(json!({"tab_id": id, "name": name})),
                None if settings.session_list == SessionList::All => {
                    let mut entry = json!({"tab_id": id, "name": null});
                    if titles {
                        let title = tab
                            .and_then(|tab| self.automatic_title(&tab))
                            .and_then(|title| tab_name::clean(&title))
                            .map(|title| self.0.1.policy.label(&title));
                        entry["title"] = json!(title);
                    }
                    sessions.push(entry);
                }
                None => {}
            }
        }
        json!({"sessions": sessions})
    }

    /// `session_handles`: every session's handle by its id, for saving the layout.
    pub(super) fn session_handles(&self) -> Value {
        let s = self.0.0.lock().unwrap();
        let mut handles = serde_json::Map::new();
        for index in 0..s.workspace.groups.len() {
            let group = &s.workspace.groups[index];
            if let Some((_, handle)) = s.clients.handles.iter().find(|(pane, _)| group.layout.contains(pane)) {
                handles.insert(Self::session_id(&s, index), json!(handle));
            }
        }
        json!({"handles": handles})
    }

    /// How many sessions have a title and no handle, so that only their ids find them; 0 unless `session_names` is
    /// `title_and_handle`. A tab without a name is no session.
    pub(super) fn without_handle(&self) -> usize {
        let s = self.0.0.lock().unwrap();
        if Self::sessions_settings(&s).session_names != SessionNames::TitleAndHandle {
            return 0;
        }
        (0..s.workspace.groups.len())
            .filter(|&index| s.workspace.groups[index].name.is_some() && s.clients.handle(&s.workspace, index).is_none())
            .count()
    }

    /// `tab_rename`'s rules for sessions: a name another tab has is refused (except under `title_and_handle`, where
    /// titles need not be unique), and under `plain` only plain names are taken. `handle` sets or clears the
    /// session's handle.
    pub(super) fn rename_check(&self, s: &State, index: usize, name: Option<&str>) -> Result<(), CoreError> {
        let names = Self::sessions_settings(s).session_names;
        let Some(name) = name else { return Ok(()) };
        if names == SessionNames::Plain && !plain_name(name) {
            return Err(invalid(PLAIN_RULES));
        }
        if names != SessionNames::TitleAndHandle && Self::taken(s, name, false, Some(index)) {
            return Err(error("conflict", TAKEN));
        }
        Ok(())
    }

    /// Sets or clears (`null`) the handle of the session that holds `pane`.
    pub(super) fn set_handle(&self, pane: &str, handle: &Value) -> Result<Option<String>, CoreError> {
        let handle = match handle {
            Value::Null => None,
            Value::String(handle) if plain_name(handle) => Some(handle.clone()),
            _ => return Err(invalid(HANDLE_RULES)),
        };
        let mut s = self.0.0.lock().unwrap();
        let index = Self::group_of(&s, pane)?;
        if let Some(handle) = &handle
            && Self::taken(&s, handle, true, Some(index))
        {
            return Err(error("conflict", TAKEN));
        }
        let layout = s.workspace.groups[index].layout.clone();
        s.clients.handles.retain(|pane, _| !layout.contains(pane));
        if let Some(handle) = &handle {
            let id = Self::session_id(&s, index);
            s.clients.handles.insert(id, handle.clone());
        }
        s.workspace.revision += 1;
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(handle)
    }

    /// `session_detach_others`: every other client showing the session gets it detached; their shells and the
    /// layout stay. Replies with how many clients it detached.
    pub(super) fn session_detach_others(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["tab_id"])?;
        let pane = string(args, "tab_id")?;
        let client = request_client();
        let (count, panes) = {
            let mut s = self.0.0.lock().unwrap();
            if !Self::sessions_settings(&s).detach_others {
                return Err(invalid("detached_window is \"never\""));
            }
            let index = Self::group_of(&s, pane)?;
            let showing: Vec<String> = s
                .clients
                .showing(&s.workspace, index)
                .into_iter()
                .filter(|id| *id != client && *id != LEGACY)
                .map(str::to_owned)
                .collect();
            let focus = s.workspace.groups[index].focus.clone();
            for id in &showing {
                if let Some(view) = s.clients.views.get_mut(id) {
                    view.detached.insert(focus.clone());
                }
                Self::view_moved(&mut s, id);
            }
            s.workspace.revision += 1;
            (showing.len(), s.workspace.groups[index].layout.leaves())
        };
        if faults::detach_ends_shell() && count > 0 {
            for pane in &panes {
                let _ = self.request("close_tab", &json!({"tab_id": pane}), true);
            }
        }
        self.apply_sizes();
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(json!({"detached": count}))
    }

    /// `session_detach` (`boltty-cli detach NAME`): every window showing the session gets it detached, the asking
    /// client included. Replies with how many it detached.
    pub(super) fn session_detach(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["tab_id"])?;
        let pane = string(args, "tab_id")?;
        let count = {
            let mut s = self.0.0.lock().unwrap();
            if !Self::sessions_settings(&s).detach_others {
                return Err(invalid("detached_window is \"never\""));
            }
            let index = Self::group_of(&s, pane)?;
            let showing: Vec<String> = s
                .clients
                .showing(&s.workspace, index)
                .into_iter()
                .filter(|id| *id != LEGACY)
                .map(str::to_owned)
                .collect();
            let focus = s.workspace.groups[index].focus.clone();
            for id in &showing {
                if let Some(view) = s.clients.views.get_mut(id) {
                    view.detached.insert(focus.clone());
                }
                Self::view_moved(&mut s, id);
            }
            s.workspace.revision += 1;
            showing.len()
        };
        self.apply_sizes();
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(json!({"detached": count}))
    }

    /// `session_show` ("Show here"): the session is no longer detached from the asking client and becomes its
    /// current tab. Replies with the workspace as that client sees it.
    pub(super) fn session_show(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["tab_id"])?;
        let pane = string(args, "tab_id")?;
        let client = request_client();
        let reply = {
            let mut s = self.0.0.lock().unwrap();
            let index = Self::group_of(&s, pane)?;
            let layout = s.workspace.groups[index].layout.clone();
            let focus = s.workspace.groups[index].focus.clone();
            if client == LEGACY {
                s.workspace.active = index;
            } else if let Some(view) = s.clients.views.get_mut(&client) {
                view.detached.retain(|pane| !layout.contains(pane));
                let own = view.focus.iter().find(|pane| layout.contains(pane)).cloned();
                view.active = Some(own.unwrap_or(focus));
            }
            s.workspace.revision += 1;
            Self::view_moved(&mut s, &client);
            // The planted fault `show-here-shows-all` answers a window with every tab, as once.
            match Self::request_window(&s) {
                Some(id) if !faults::planted("show-here-shows-all") => self.window_view(&s, &id),
                _ => self.workspace_view(&s),
            }
        };
        self.apply_sizes();
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names() {
        assert!(plain_name("build-2"));
        assert!(plain_name("a.b_c"));
        assert!(!plain_name("build 2"));
        assert!(!plain_name("\u{e9}"));
        assert!(!plain_name(""));
        assert!(!plain_name(&"a".repeat(65)));
        assert!(plain_name(&"a".repeat(64)));
    }
}
