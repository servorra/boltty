//! Window groups: which window holds each tab (designs/instances-windows-plan.md part 5).
//!
//! The server keeps them beside the workspace, never inside a workspace group, so a window or a state file from before
//! them reads every workspace as it always did. Each pane of a windowed tab maps to its window's id (`w1`, `w2`, ...,
//! never reused while the server runs); a tab belongs to the window of its panes, and a tab whose panes map to none is
//! loose until the next window takes it. A tab's id in every reply is its group's first pane, as `session_list` names
//! it.
//!
//! A window names its group in its v3 `hello` (`window: "new"` or an id). The group stays open while a connection of
//! that client holds it and for 10 s after the last one drops, so a window that lost its link takes its own group
//! back; then it is closed, with its tabs and shells running. A window that sees its own group gets only that group's
//! tabs from `workspace_get`, with a revision of the group's own, and its `workspace_set` is merged back into the
//! slots its tabs hold in the one global order, so windows never conflict with each other.
//!
//! Everything here runs under the engine's state lock, so a move, a merge, an end and a reopen are each atomic
//! against the others. The groups' timed changes (a grace running out) are made when the groups are next read.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};

use super::{
    CoreError, Engine, State, error, fields, invalid,
    parcels::{Parcels, parcel_id},
    sessions::request_client,
    string,
};
use crate::{
    faults,
    handover::{Reader, Result as HandoverResult, Writer},
    session::WorkspaceGroup,
};

/// How long a group stays open, held for its window, after the window's last connection drops; and how long a
/// group made for a window that has not connected yet waits for it.
pub(crate) const GRACE: Duration = Duration::from_secs(10);
/// The most window groups a server keeps, open and closed.
const MAX_GROUPS: usize = 256;
/// The most window groups under the planted fault `windows-limit-low`.
const LOW_GROUPS: usize = 8;
/// The longest window id a request may name.
const ID_MAX: usize = 64;

/// A window group as a restore brings it back (see [`Engine::windows_restored`]).
pub struct RestoredWindow {
    pub id: String,
    pub open: bool,
    /// The panes of its tabs, as the restore made them.
    pub panes: Vec<String>,
    pub focused_at: u64,
    pub closed_at: Option<u64>,
    /// When the state was saved, in Unix seconds: an open group has waited for a window since then.
    pub saved_at: Option<u64>,
}

/// One window group.
pub(crate) struct Group {
    pub(crate) id: String,
    pub(crate) open: bool,
    /// The client (window process) that holds it; None while it waits for a window to claim it, and while closed.
    pub(crate) holder: Option<String>,
    /// When an open group without a live holder closes.
    pub(crate) grace_until: Option<Instant>,
    /// When its window last asked for its tabs or set them, in Unix seconds.
    pub(crate) focused_at: u64,
    /// When it closed, in Unix seconds; None while open.
    pub(crate) closed_at: Option<u64>,
    /// When an open group without a holder began to wait for a window to claim it (made for a moved tab or a
    /// reopen, or restored at a server start), in Unix seconds; None while a window holds it and while closed.
    pub(crate) waiting_since: Option<u64>,
    /// Its own workspace revision: it changes whenever its own tabs do, and never for another window's.
    pub(crate) revision: u64,
    /// Its tabs as they were last seen, to tell when they changed.
    signature: String,
    /// Whether it has had a tab: one that loses its last tab goes away, a new one waits for its first.
    pub(crate) had_tabs: bool,
}

/// Every window group of the server and the window of each windowed pane.
#[derive(Default)]
pub(crate) struct Windows {
    pub(crate) next: u64,
    pub(crate) groups: Vec<Group>,
    pub(crate) pane_window: BTreeMap<String, String>,
    /// Panes whose window was ended and that are closing: no window takes them.
    ending: BTreeSet<String>,
    /// Each client whose held group went away (its last tab moved out or ended), with that group's id and last
    /// revision: until it claims another group it sees no tabs, never every tab as an unwindowed client would.
    gone: BTreeMap<String, (String, u64)>,
    /// The ids of removed groups, newest kept, so a hello naming one is told the window is gone.
    gone_ids: BTreeSet<String>,
    /// Drag tokens not yet spent: each with the tab it moves (its first pane) and when it runs out. They live only in
    /// this process: an update drops them, which ends a drag in flight.
    drag_tokens: BTreeMap<String, (String, Instant)>,
    /// Unspent tokens for moving several tabs by one drag, as `drag_tokens` for one.
    tabs_tokens: BTreeMap<String, TabsToken>,
    /// The text windows hand each other (parcels.rs); an update drops it.
    pub(super) parcels: Arc<Mutex<Parcels>>,
    /// Groups a move emptied that the planted faults `drag-last-tab-keeps-closed` and `tabs-move-keeps-empty` keep
    /// (they close at the end of their grace instead of going away).
    kept_after_drag: BTreeSet<String>,
}

/// What a token of `tabs_drag_token` stands for.
struct TabsToken {
    /// The first pane of each of its tabs.
    tabs: BTreeSet<String>,
    /// The parcel that goes along.
    parcel: Option<String>,
    until: Instant,
}

/// How many unspent drag tokens are kept; past it the one that runs out first goes.
const DRAG_TOKENS: usize = 256;

/// How long a drag token lasts: 30 s. A gate build takes another length, in ms, from BOLTTY_GATE_DRAG_TOKEN_MS.
fn drag_token_life() -> Duration {
    #[cfg(feature = "control-faults")]
    if let Some(ms) = std::env::var("BOLTTY_GATE_DRAG_TOKEN_MS").ok().and_then(|ms| ms.parse::<u64>().ok()) {
        return Duration::from_millis(ms);
    }
    Duration::from_secs(30)
}

/// 16 random bytes in lower-case hex, from the kernel; an error when it gives none, never a guessable token.
pub(super) fn random_token() -> Result<String, CoreError> {
    let mut bytes = [0_u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut random| std::io::Read::read_exact(&mut random, &mut bytes))
        .map_err(|e| error("io_error", format!("no random bytes for a token: {e}")))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// This server's instance as a drag names it: the first 16 hex digits of the SHA-256 of its socket path, as the server
/// was given it (BOLTTY_SOCKET, set before any thread starts). A window takes a drop only from its own server's tabs.
fn drag_instance() -> &'static str {
    static INSTANCE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    INSTANCE.get_or_init(|| {
        let socket = std::env::var_os("BOLTTY_SOCKET").map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        boltty_model::sha256_hex(&socket)[..16].to_owned()
    })
}

/// The most panes one move of several tabs may name.
const MOVED_PANES: usize = 1024;

/// The pane a tab is named by: its first.
fn first_pane(tab: &WorkspaceGroup) -> String {
    tab.layout.leaves().into_iter().next().unwrap_or_default()
}

/// How many removed group ids are remembered for the hello's "is gone" answer.
const GONE_IDS: usize = 1024;

/// Unix seconds now.
pub(crate) fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether `id` may name a window: 1 to 64 printable ASCII characters other than space and `/`. The planted fault
/// `window-id-unchecked` takes any id.
pub(crate) fn valid_id(id: &str) -> bool {
    if faults::planted("window-id-unchecked") {
        return true;
    }
    (1..=ID_MAX).contains(&id.len()) && id.bytes().all(|b| (0x21..=0x7e).contains(&b) && b != b'/')
}

/// A window id from a request field, checked.
fn id_field<'a>(args: &'a Value, key: &str) -> Result<&'a str, CoreError> {
    let id = string(args, key)?;
    if !valid_id(id) {
        return Err(invalid(format!("{key} must be a window id: 1 to 64 printable ASCII characters, no space or /")));
    }
    Ok(id)
}

/// The refusal for an open group another window holds.
fn held_elsewhere(id: &str) -> CoreError {
    error("conflict", format!("window {id} is open in another window"))
}

impl Group {
    fn new(id: String, holder: Option<String>, now: Instant) -> Self {
        let grace_until = holder.is_none().then(|| now + GRACE);
        let waiting_since = holder.is_none().then(now_secs);
        Self {
            id,
            open: true,
            holder,
            grace_until,
            focused_at: now_secs(),
            closed_at: None,
            waiting_since,
            revision: 1,
            signature: String::new(),
            had_tabs: false,
        }
    }

    fn close(&mut self) {
        self.open = false;
        self.holder = None;
        self.grace_until = None;
        self.closed_at = Some(now_secs());
        self.waiting_since = None;
    }
}

impl Windows {
    fn limit() -> usize {
        if faults::planted("windows-limit-low") { LOW_GROUPS } else { MAX_GROUPS }
    }

    pub(crate) fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    fn group_mut(&mut self, id: &str) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    /// The open group `client` holds.
    pub(crate) fn held_by(&self, client: &str) -> Option<&str> {
        if client.is_empty() {
            return None;
        }
        self.groups.iter().find(|g| g.open && g.holder.as_deref() == Some(client)).map(|g| g.id.as_str())
    }

    /// The window of workspace group `group`: its first pane's.
    pub(crate) fn of_group(&self, group: &WorkspaceGroup) -> Option<&str> {
        group.layout.leaves().into_iter().find_map(|pane| self.pane_window.get(&pane)).map(String::as_str)
    }

    /// The open group with a holder that was focused last; ties go to the newest.
    fn most_recent_open(&self) -> Option<&str> {
        self.groups
            .iter()
            .filter(|g| g.open && g.holder.is_some())
            .max_by_key(|g| g.focused_at)
            .map(|g| g.id.as_str())
    }

    /// A new group, open: held by `holder`, or waiting [`GRACE`] for a window to claim it.
    fn create(&mut self, holder: Option<String>, now: Instant) -> Result<String, CoreError> {
        if self.groups.len() >= Self::limit() {
            return Err(error("resource_limit", format!("at most {} windows", Self::limit())));
        }
        self.next += 1;
        let id = format!("w{}", self.next);
        self.groups.push(Group::new(id.clone(), holder, now));
        Ok(id)
    }

    /// Gives every loose pane of `groups` to window `id`.
    fn take_loose(&mut self, groups: &[WorkspaceGroup], id: &str) {
        for group in groups {
            for pane in group.layout.leaves() {
                if !self.pane_window.contains_key(&pane) && !self.ending.contains(&pane) {
                    self.pane_window.insert(pane, id.to_owned());
                }
            }
        }
    }

    /// Puts every pane of workspace group `group` in window `id`.
    fn assign(&mut self, group: &WorkspaceGroup, id: &str) {
        for pane in group.layout.leaves() {
            self.pane_window.insert(pane, id.to_owned());
        }
    }

    /// The parcel tied to the unspent drag token `token`.
    pub(super) fn token_parcel(&self, token: &str, now: Instant) -> Option<String> {
        self.tabs_tokens.get(token).filter(|held| held.until > now).and_then(|held| held.parcel.clone())
    }

    /// Brings the groups up to date with the workspace and the clock: forgets ended panes, closes groups whose grace
    /// ran out, removes groups that lost their last live tab (a tab whose shells all exited counts as gone: its
    /// window would close it), and gives a group whose tabs changed a new revision.
    pub(crate) fn tidy(
        &mut self,
        groups: &[WorkspaceGroup],
        has_view: &dyn Fn(&str) -> bool,
        finished: &dyn Fn(&str) -> bool,
        now: Instant,
    ) {
        let live: BTreeSet<String> = groups.iter().flat_map(|g| g.layout.leaves()).collect();
        self.pane_window.retain(|pane, _| live.contains(pane));
        self.ending.retain(|pane| live.contains(pane));
        let never_closes = faults::planted("grace-never-closes");
        let stuck_open = faults::planted("new-window-stuck-open");
        for group in &mut self.groups {
            if !group.open {
                continue;
            }
            match &group.holder {
                Some(holder) if has_view(holder) => group.grace_until = None,
                Some(_) => {
                    let until = *group.grace_until.get_or_insert(now + GRACE);
                    if until <= now && !never_closes {
                        group.close();
                    }
                }
                None => {
                    if group.grace_until.is_some_and(|until| until <= now) && !stuck_open {
                        group.close();
                    }
                }
            }
        }
        let keep_empty = faults::planted("last-tab-keeps-empty-window");
        let mut own: BTreeMap<String, Vec<&WorkspaceGroup>> = BTreeMap::new();
        for group in groups {
            if let Some(id) = self.of_group(group) {
                own.entry(id.to_owned()).or_default().push(group);
            }
        }
        let mut gone: Vec<String> = Vec::new();
        let mut removed: Vec<(Option<String>, String, u64)> = Vec::new();
        self.groups.retain_mut(|group| {
            let tabs = own.get(&group.id).map_or(&[][..], Vec::as_slice);
            let live = tabs.iter().any(|tab| tab.layout.leaves().iter().any(|pane| !finished(pane)));
            if !live {
                let keep = !group.had_tabs || keep_empty || self.kept_after_drag.contains(&group.id);
                if !keep {
                    gone.push(group.id.clone());
                    removed.push((group.open.then(|| group.holder.clone()).flatten(), group.id.clone(), group.revision));
                }
                return keep;
            }
            group.had_tabs = true;
            let signature = serde_json::to_string(tabs).unwrap_or_default();
            if signature != group.signature {
                group.signature = signature;
                group.revision += 1;
            }
            true
        });
        if !gone.is_empty() {
            self.pane_window.retain(|_, window| !gone.contains(window));
        }
        for (holder, id, revision) in removed {
            self.forget(holder, id, revision);
        }
    }

    /// Group `id` was removed: its holder, if any, keeps seeing it as gone, and a hello naming it is told so. The
    /// planted fault `gone-window-sees-all` forgets the removal, so the holder counts as unwindowed and sees every tab.
    fn forget(&mut self, holder: Option<String>, id: String, revision: u64) {
        if faults::planted("gone-window-sees-all") {
            return;
        }
        if let Some(holder) = holder {
            self.gone.insert(holder, (id.clone(), revision));
        }
        self.gone_ids.insert(id);
        while self.gone_ids.len() > GONE_IDS {
            // Window ids are counted up, so the shortest, then lowest, id is the oldest.
            let oldest = self.gone_ids.iter().min_by(|a, b| a.len().cmp(&b.len()).then(a.cmp(b))).cloned();
            match oldest {
                Some(oldest) => self.gone_ids.remove(&oldest),
                None => break,
            };
        }
    }

    /// The removed group `client` still held, with its last revision.
    pub(crate) fn gone_for(&self, client: &str) -> Option<&(String, u64)> {
        if client.is_empty() {
            return None;
        }
        self.gone.get(client)
    }

    /// The client `client`'s last connection closed: the open groups it holds start their grace. The planted fault
    /// `move-orphans-on-close` drops those groups' tabs from every window instead.
    pub(crate) fn client_left(&mut self, client: &str, now: Instant) {
        let mut left = Vec::new();
        for group in self.groups.iter_mut().filter(|g| g.open && g.holder.as_deref() == Some(client)) {
            group.grace_until = Some(now + GRACE);
            left.push(group.id.clone());
        }
        if faults::planted("move-orphans-on-close") {
            self.pane_window.retain(|_, window| !left.contains(window));
        }
        self.gone.remove(client);
    }
}

impl Windows {
    /// Writes the window groups for a server update (state format 7): the id counter, every group, and the window of
    /// each windowed pane (a pane it does not list is loose). The planted fault `handover-drops-windows` writes none.
    pub(crate) fn save(&self, w: &mut Writer) {
        let none = Windows::default();
        let saved = if faults::planted("handover-drops-windows") { &none } else { self };
        w.u64(saved.next);
        w.seq(saved.groups.iter(), |w, group| {
            w.str(&group.id);
            w.bool(group.open);
            w.option(group.holder.as_deref(), Writer::str);
            w.u64(group.focused_at);
            w.option(group.closed_at, Writer::u64);
            w.u64(group.revision);
            w.bool(group.had_tabs);
        });
        w.seq(saved.pane_window.iter(), |w, (pane, window)| {
            w.str(pane);
            w.str(window);
        });
    }

    /// Reads what [`Windows::save`] wrote. Every open group, held or waiting for a window, gets a new [`GRACE`] for its
    /// window to reconnect; a pane naming a group the state does not hold is loose.
    pub(crate) fn restore(r: &mut Reader<'_>, now: Instant) -> HandoverResult<Self> {
        let next = r.u64()?;
        let groups = r.seq(32, |r| {
            let id = r.string()?;
            let open = r.bool()?;
            let holder = r.option(Reader::string)?;
            let focused_at = r.u64()?;
            let closed_at = r.option(Reader::u64)?;
            let revision = r.u64()?;
            let had_tabs = r.bool()?;
            let waiting_since = (open && holder.is_none()).then(now_secs);
            Ok(Group {
                id,
                open,
                holder,
                grace_until: open.then(|| now + GRACE),
                waiting_since,
                focused_at,
                closed_at,
                revision,
                signature: String::new(),
                had_tabs,
            })
        })?;
        if groups.len() > MAX_GROUPS || groups.iter().any(|g| !valid_id(&g.id)) {
            return Err(crate::handover::error("the saved window groups are not valid"));
        }
        let panes = r.seq(16, |r| Ok((r.string()?, r.string()?)))?;
        let known: BTreeSet<&str> = groups.iter().map(|g| g.id.as_str()).collect();
        let pane_window = panes.into_iter().filter(|(_, window)| known.contains(window.as_str())).collect();
        // The planted fault `update-forgets-windows`: after an update no window holds its tabs.
        if faults::planted("update-forgets-windows") {
            return Ok(Self { next, ..Self::default() });
        }
        Ok(Self { next, groups, pane_window, ..Self::default() })
    }

    /// The window groups after reading a state from before them (format 6 or older): none, so every pane is loose and
    /// the next window to open takes them. The planted fault `v6-panes-not-loose` puts them all in a new group.
    pub(crate) fn before_groups(panes: impl Iterator<Item = String>, now: Instant) -> Self {
        let mut windows = Self::default();
        if faults::planted("v6-panes-not-loose")
            && let Ok(id) = windows.create(None, now)
        {
            for pane in panes {
                windows.pane_window.insert(pane, id.clone());
            }
        }
        windows
    }
}

/// The git repository folder `folder` (an absolute path) is in, by name, for a window's title: the nearest folder at
/// or above it that holds a `.git`.
fn repository_of(folder: &Path) -> Option<String> {
    folder
        .ancestors()
        .find(|path| path.join(".git").exists())
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
}

/// `text` without control characters (below 0x20, 0x7f, C1) and bidi controls.
fn printable(text: &str) -> String {
    text.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}')
        })
        .collect()
}

impl Engine {
    /// Whether this server offers window groups (its hello says `window_groups`). The planted fault
    /// `window-groups-disabled` turns them off.
    pub fn window_groups_enabled(&self) -> bool {
        !faults::planted("window-groups-disabled")
    }

    /// Brings `s.windows` up to date (see [`Windows::tidy`]).
    pub(super) fn windows_tidy(s: &mut State) {
        let State { windows, workspace, clients, tabs, .. } = s;
        windows.tidy(
            &workspace.groups,
            &|client| clients.has_view(client),
            &|pane| tabs.get(pane).is_some_and(|tab| tab.shell_finished()),
            Instant::now(),
        );
    }

    /// The v3 hello's `window` from client `client`: `"new"` makes a group for it, an id claims that group. A group
    /// open for another client that still has a connection, or is within its grace, is refused with `conflict`. A
    /// claimed group takes every loose tab. Gives the group's id.
    pub fn window_hello(&self, client: &str, window: &str) -> Result<String, CoreError> {
        if window != "new" && !valid_id(window) {
            return Err(invalid("window must be \"new\" or a window id: 1 to 64 printable ASCII characters"));
        }
        // The planted fault `reopen-race-double-claim` checks the group, lets go of the lock and claims it later
        // without looking again, so two windows racing for one closed group can both win.
        let racy = faults::planted("reopen-race-double-claim") && window != "new";
        let mut s = self.0.0.lock().unwrap();
        Self::windows_tidy(&mut s);
        let now = Instant::now();
        let id = if window == "new" {
            s.windows.create(Some(client.to_owned()), now)?
        } else {
            let alive = |holder: &str| s.clients.has_view(holder);
            let group = s.windows.group(window).ok_or_else(|| Self::no_window(&s, window))?;
            if group.open
                && let Some(holder) = group.holder.as_deref()
                && holder != client
                && (alive(holder) || group.grace_until.is_some_and(|until| until > now))
                && !faults::planted("window-steals-group")
            {
                return Err(held_elsewhere(window));
            }
            if racy {
                drop(s);
                std::thread::sleep(Duration::from_millis(50));
                s = self.0.0.lock().unwrap();
            }
            let missing = Self::no_window(&s, window);
            let group = s.windows.group_mut(window).ok_or(missing)?;
            group.open = true;
            group.holder = Some(client.to_owned());
            group.grace_until = None;
            group.closed_at = None;
            group.waiting_since = None;
            group.focused_at = now_secs();
            window.to_owned()
        };
        s.windows.gone.remove(client);
        let State { windows, workspace, .. } = &mut *s;
        windows.take_loose(&workspace.groups, &id);
        Self::windows_tidy(&mut s);
        drop(s);
        self.0.1.workspace_signal.notify();
        Ok(id)
    }

    /// The `not_found` error for window `id`: one that was removed says it is gone.
    fn no_window(s: &State, id: &str) -> CoreError {
        if s.windows.gone_ids.contains(id) {
            error("not_found", format!("window {id} is gone"))
        } else {
            error("not_found", format!("no window {id}"))
        }
    }

    /// For a client whose held group was removed: the empty view it sees until it claims another group, with a
    /// revision past the group's last one and `window_gone`.
    pub(super) fn gone_view(s: &State) -> Option<(u64, Value)> {
        let (_, revision) = s.windows.gone_for(&request_client())?;
        let revision = revision + 1;
        Some((revision, json!({"revision": revision, "groups": [], "active": 0, "window_gone": true})))
    }

    /// The workspace revision the requesting client's `workspace_get` answers with: its window's own, the gone view's,
    /// or the global one. A window's status tick compares it with the revision it last read, so the two must be the
    /// same number. The planted fault `status-global-revision` gives the global one to every caller.
    pub(super) fn request_revision(s: &State) -> u64 {
        if faults::planted("status-global-revision") || faults::planted("window-view-all") {
            return s.workspace.revision;
        }
        if let Some(id) = Self::request_window(s) {
            return s.windows.group(&id).map_or(0, |g| g.revision);
        }
        if let Some((revision, _)) = Self::gone_view(s) {
            return revision;
        }
        s.workspace.revision
    }

    /// Something other than its own window changed what client `client` sees (its current tab, a tab detached from it):
    /// the window it holds gets a new revision, which is what tells it to read its tabs again. The planted fault
    /// `view-change-unseen` leaves the revision as it is.
    pub(super) fn view_moved(s: &mut State, client: &str) {
        let held = s.windows.held_by(client).map(str::to_owned);
        if let Some(group) = held.and_then(|id| s.windows.group_mut(&id))
            && !faults::planted("view-change-unseen")
        {
            group.revision += 1;
        }
    }

    /// The window the requesting client holds open, if any.
    pub(super) fn request_window(s: &State) -> Option<String> {
        s.windows.held_by(&request_client()).map(str::to_owned)
    }

    /// After a new tab whose pane is `pane`: it joins the requesting client's window, else the window focused last,
    /// else it stays loose for the next window.
    pub(super) fn place_new_tab(s: &mut State, pane: &str) {
        let target = Self::request_window(s).or_else(|| s.windows.most_recent_open().map(str::to_owned));
        if let Some(id) = target {
            s.windows.pane_window.insert(pane.to_owned(), id);
        }
    }

    /// Puts the tab holding `pane` in window `id`, when that window is open (a pane's new session, `new --window`).
    pub(super) fn place_tab_in(s: &mut State, pane: &str, id: &str) {
        if !s.windows.group(id).is_some_and(|g| g.open) {
            return;
        }
        if let Some(group) = s.workspace.groups.iter().find(|g| g.layout.contains(pane)).cloned() {
            s.windows.assign(&group, id);
        }
    }

    /// The window of the tab holding `pane`.
    pub(super) fn window_of_pane(s: &State, pane: &str) -> Option<String> {
        s.windows.pane_window.get(pane).cloned()
    }

    /// The workspace as window `id` sees it: its own tabs in the global order, its own revision, and `active` as an
    /// index into its own tabs. The planted fault `window-view-all` shows every tab.
    pub(super) fn window_view(&self, s: &State, id: &str) -> Value {
        let mut value = self.workspace_view(s);
        if faults::planted("window-view-all") {
            return value;
        }
        let own: Vec<usize> = s
            .workspace
            .groups
            .iter()
            .enumerate()
            .filter(|(_, g)| s.windows.of_group(g) == Some(id))
            .map(|(index, _)| index)
            .collect();
        let global_active = value["active"].as_u64().map_or(s.workspace.active, |a| a as usize);
        let groups: Vec<Value> = own.iter().map(|index| value["groups"][*index].clone()).collect();
        let own_panes: BTreeSet<String> =
            own.iter().flat_map(|index| s.workspace.groups[*index].layout.leaves()).collect();
        if let Some(detached) = value["detached"].as_array() {
            let kept: Vec<Value> =
                detached.iter().filter(|p| p.as_str().is_some_and(|p| own_panes.contains(p))).cloned().collect();
            value["detached"] = json!(kept);
        }
        value["groups"] = json!(groups);
        value["active"] = json!(own.iter().position(|index| *index == global_active).unwrap_or(0));
        value["revision"] = json!(s.windows.group(id).map_or(0, |g| g.revision));
        value
    }

    /// The unwindowed workspace. The planted fault `old-call-filtered` filters it to the window focused last.
    pub(super) fn plain_workspace_view(&self, s: &State) -> Value {
        if faults::planted("old-call-filtered")
            && let Some(id) = s.windows.most_recent_open()
        {
            return self.window_view(s, id);
        }
        self.workspace_view(s)
    }

    /// Window `id`'s `workspace_set`: its own tabs, checked against its own panes and its own revision, merged back
    /// into the global slots its tabs hold. Gives the window's new view.
    pub(super) fn window_set(&self, s: &mut State, id: &str, args: &Value) -> Result<Value, CoreError> {
        let revision = super::number(args, "revision", 0, u64::MAX)?;
        let own_revision = s.windows.group(id).map_or(0, |g| g.revision);
        let checked = if faults::planted("revision-stays-global") { s.workspace.revision } else { own_revision };
        if revision != checked && !faults::planted("per-window-revision-unchecked") {
            return Err(error("conflict", "workspace revision changed"));
        }
        // A window may send its tabs back as its view gave them: the view's own count of other clients showing a tab
        // is read-only and left out here.
        let mut groups = args.get("groups").cloned().unwrap_or(Value::Null);
        if let Some(list) = groups.as_array_mut() {
            for group in list.iter_mut().filter_map(Value::as_object_mut) {
                group.remove("clients");
            }
        }
        let mut submitted: crate::session::Workspace =
            serde_json::from_value(json!({"revision": 0, "groups": groups, "active": args.get("active")}))
                .map_err(|_| invalid("invalid workspace"))?;
        submitted.keep_places(&s.workspace.groups);
        let slots: Vec<usize> = s
            .workspace
            .groups
            .iter()
            .enumerate()
            .filter(|(_, g)| s.windows.of_group(g) == Some(id))
            .map(|(index, _)| index)
            .collect();
        if !faults::planted("workspace-set-crosses-window") {
            let own: BTreeSet<String> = slots.iter().flat_map(|i| s.workspace.groups[*i].layout.leaves()).collect();
            let given: Vec<String> = submitted.groups.iter().flat_map(|g| g.layout.leaves()).collect();
            let unique: BTreeSet<String> = given.iter().cloned().collect();
            if unique.len() != given.len() || unique != own {
                return Err(invalid("a window's workspace holds exactly its own panes, each once"));
            }
            if (submitted.groups.is_empty() && submitted.active != 0)
                || (!submitted.groups.is_empty() && submitted.active >= submitted.groups.len())
            {
                return Err(invalid("active is not one of the window's tabs"));
            }
        }
        // Each submitted tab goes into the next slot this window's tabs held; fewer tabs leave the last slots out,
        // more go after the last slot. The planted fault `merge-reorders` puts them all at the end.
        let mut merged: Vec<WorkspaceGroup> = Vec::with_capacity(s.workspace.groups.len() + submitted.groups.len());
        let mut given = submitted.groups.clone().into_iter();
        let reorder = faults::planted("merge-reorders");
        let last = slots.last().copied();
        for (index, group) in s.workspace.groups.iter().enumerate() {
            if slots.contains(&index) {
                if !reorder && let Some(next) = given.next() {
                    merged.push(next);
                }
            } else {
                merged.push(group.clone());
            }
            if !reorder && Some(index) == last {
                merged.extend(given.by_ref());
            }
        }
        merged.extend(given);
        let focus = submitted.groups.get(submitted.active).map(|g| g.focus.clone());
        let active = focus
            .and_then(|pane| merged.iter().position(|g| g.layout.contains(&pane)))
            .unwrap_or(s.workspace.active.min(merged.len().saturating_sub(1)));
        let workspace = crate::session::Workspace {
            revision: s
                .workspace
                .revision
                .checked_add(1)
                .ok_or_else(|| error("resource_limit", "workspace revision exhausted"))?,
            groups: merged,
            active,
        };
        if !workspace.valid(s.tabs.keys()) {
            return Err(invalid("invalid workspace layout, focus or active group"));
        }
        // A pane the window took into one of its tabs is the window's.
        for group in &submitted.groups {
            s.windows.assign(group, id);
        }
        s.workspace = workspace;
        self.workspace_chosen(s);
        Self::windows_tidy(s);
        if let Some(group) = s.windows.group_mut(id) {
            // Its own set is always a new revision, also when it changed nothing.
            group.revision += 1;
        }
        Ok(self.window_view(s, id))
    }

    /// A window put its keyboard focus in `pane` (`focus_set`, sent as its OS window becomes active): when the pane is
    /// in the window group that window holds, that group is the one focused last. Reading or setting its tabs does not
    /// count, since a window does both on every status tick, active or not.
    pub(super) fn window_focus_set(&self, connection: u64, pane: &str) {
        let mut s = self.0.0.lock().unwrap();
        let client = s.clients_of_connection(connection);
        let Some(id) = s.windows.held_by(&client).map(str::to_owned) else { return };
        if s.windows.pane_window.get(pane) == Some(&id)
            && let Some(group) = s.windows.group_mut(&id)
        {
            group.focused_at = now_secs();
        }
    }

    /// The v3 window operations (owner only): `windows_list`, `window_close`, `tab_move`, `tabs_move`, `windows_merge`,
    /// `window_reopen` and `window_end`, the drag tokens and the parcels. None for any other operation.
    pub(super) fn window_request(&self, op: &str, args: &Value) -> Option<Result<Value, CoreError>> {
        let allowed: &[&str] = match op {
            "windows_list" => &[],
            "window_close" | "window_reopen" | "window_end" => &["window"],
            "tab_move" => &["tab_id", "window", "token"],
            "tab_drag_token" => &["tab_id"],
            "tabs_move" => &["tabs", "window", "before", "token", "parcel"],
            "tabs_drag_token" => &["tabs", "parcel"],
            "parcel_put" => &["parcel", "data", "last"],
            "parcel_get" => &["token", "window", "parcel", "at"],
            "parcel_state" | "parcel_done" => &["parcel"],
            "windows_merge" => &["into"],
            _ => return None,
        };
        let unchecked = faults::planted("window-ops-unchecked");
        if !unchecked && let Err(problem) = fields(args, allowed) {
            return Some(Err(problem));
        }
        Some(match op {
            "windows_list" => Ok(self.windows_list()),
            "window_close" => self.window_close(args),
            "tab_move" => self.tab_move(args, unchecked),
            "tab_drag_token" => self.tab_drag_token(args),
            "tabs_move" => self.tabs_move(args, unchecked),
            "tabs_drag_token" => self.tabs_drag_token(args),
            "parcel_put" => self.parcel_put(args),
            "parcel_get" => self.parcel_get(args),
            "parcel_state" => self.parcel_state(args),
            "parcel_done" => self.parcel_done(args),
            "windows_merge" => self.windows_merge(args, unchecked),
            "window_reopen" => self.window_reopen(args),
            _ => self.window_end(args, unchecked),
        })
    }

    /// `windows_list`: open groups in the order they were made, then closed ones, last closed first.
    pub(crate) fn windows_list(&self) -> Value {
        // The groups are read under the state lock; the tabs' folders after it, since reading one locks the terminal.
        struct Listed {
            id: String,
            open: bool,
            /// A window holds it: connected, or within its grace after its last connection dropped.
            held: bool,
            focused_at: u64,
            closed_at: Option<u64>,
            waiting_since: Option<u64>,
            tabs: Vec<String>,
            /// Each tab's name and terminal, for the title.
            named: Vec<(Option<String>, Option<std::sync::Arc<super::Tab>>, String)>,
        }
        let mut listed: Vec<Listed> = {
            let mut s = self.0.0.lock().unwrap();
            Self::windows_tidy(&mut s);
            let mut listed: Vec<Listed> = s
                .windows
                .groups
                .iter()
                .map(|g| Listed {
                    id: g.id.clone(),
                    open: g.open,
                    held: g.open && g.holder.is_some(),
                    focused_at: g.focused_at,
                    closed_at: g.closed_at,
                    waiting_since: g.waiting_since,
                    tabs: Vec::new(),
                    named: Vec::new(),
                })
                .collect();
            for group in &s.workspace.groups {
                if let Some(id) = s.windows.of_group(group)
                    && let Some(entry) = listed.iter_mut().find(|l| l.id == id)
                {
                    let first = group.layout.leaves().into_iter().next().unwrap_or_default();
                    entry.tabs.push(first.clone());
                    entry.named.push((group.name.clone(), s.tabs.get(&group.focus).cloned(), first));
                }
            }
            listed
        };
        let number = |id: &str| id[1..].parse::<u64>().unwrap_or(u64::MAX);
        let (mut open, mut closed): (Vec<Listed>, Vec<Listed>) = listed.drain(..).partition(|l| l.open);
        open.sort_by_key(|l| number(&l.id));
        closed.sort_by(|a, b| b.closed_at.cmp(&a.closed_at).then_with(|| number(&b.id).cmp(&number(&a.id))));
        if faults::planted("closed-list-truncated") {
            closed.truncate(10);
        }
        let mut seen_titles: BTreeMap<String, usize> = BTreeMap::new();
        let windows: Vec<Value> = open
            .into_iter()
            .chain(closed)
            .map(|entry| {
                let tabs: Vec<(Option<String>, Option<String>, String)> = entry
                    .named
                    .iter()
                    .map(|(name, tab, pane)| (name.clone(), tab.as_ref().and_then(|tab| Self::tab_folder(tab)), pane.clone()))
                    .collect();
                let base = Self::window_title(&tabs);
                let count = seen_titles.entry(base.clone()).or_insert(0);
                *count += 1;
                let title = if *count == 1 { base } else { format!("{base} {count}") };
                json!({
                    "id": entry.id,
                    "state": if entry.open { "open" } else { "closed" },
                    "title": title,
                    "tabs": entry.tabs,
                    "focused_at": entry.focused_at,
                    "closed_at": entry.closed_at,
                    "held": entry.held,
                    "waiting_since": entry.waiting_since,
                })
            })
            .collect();
        json!({"windows": windows})
    }

    /// The folder a tab's shell is in, as `terminal_cwd` gives it: the one the shell reported (OSC 7), else the
    /// folder of its process.
    fn tab_folder(tab: &super::Tab) -> Option<String> {
        let reported = { tab.terminal.lock().unwrap().cwd() };
        reported.or_else(|| tab.process.lock().unwrap().as_ref().and_then(super::Process::cwd))
    }

    /// A window's title from its tabs, in order, each with the name a user gave it, its folder and its pane: each tab's
    /// project (the git repository its folder is in), else its name, else its folder's name, else its pane; the first
    /// three different ones, then "and N more"; printable characters only.
    fn window_title(tabs: &[(Option<String>, Option<String>, String)]) -> String {
        let mut names: Vec<String> = Vec::new();
        for (name, cwd, pane) in tabs {
            let folder = cwd.as_deref().map(Path::new).filter(|path| path.is_absolute());
            // The planted fault `window-title-tab-id` names a tab outside a repository by its pane id.
            let tab_id = faults::planted("window-title-tab-id");
            let project = folder
                .and_then(repository_of)
                .or_else(|| tab_id.then(|| pane.clone()))
                .or_else(|| name.clone())
                .or_else(|| folder.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_else(|| pane.clone());
            let project = printable(&project);
            if !project.is_empty() && !names.contains(&project) {
                names.push(project);
            }
        }
        match names.len() {
            0 => "Boltty".to_owned(),
            1..=3 => names.join(", "),
            n => format!("{} and {} more", names[..3].join(", "), n - 3),
        }
    }

    fn window_close(&self, args: &Value) -> Result<Value, CoreError> {
        let id = id_field(args, "window")?;
        let mut s = self.0.0.lock().unwrap();
        Self::windows_tidy(&mut s);
        let group = s.windows.group_mut(id).ok_or_else(|| error("not_found", format!("no window {id}")))?;
        if group.open {
            group.close();
        }
        // The planted fault `move-orphans-on-close` drops the closed window's tabs from every window.
        if faults::planted("move-orphans-on-close") {
            s.windows.pane_window.retain(|_, window| window != id);
        }
        drop(s);
        self.0.1.workspace_signal.notify();
        Ok(json!({"window": id, "state": "closed"}))
    }

    /// `tab_drag_token`: a single-use token for moving the tab holding `tab_id` by a drag between windows, good for
    /// 30 s. The window the tab is dropped on passes it to `tab_move`.
    fn tab_drag_token(&self, args: &Value) -> Result<Value, CoreError> {
        let tab = string(args, "tab_id")?;
        let token = random_token()?;
        let life = drag_token_life();
        let mut s = self.0.0.lock().unwrap();
        let first = s
            .workspace
            .groups
            .iter()
            .find(|g| g.layout.contains(tab))
            .and_then(|g| g.layout.leaves().into_iter().next())
            .ok_or_else(|| error("not_found", format!("no tab {tab}")))?;
        let now = Instant::now();
        let tokens = &mut s.windows.drag_tokens;
        tokens.retain(|_, (_, until)| *until > now);
        while tokens.len() >= DRAG_TOKENS {
            let first_out = tokens.iter().min_by_key(|(_, (_, until))| *until).map(|(token, _)| token.clone());
            match first_out {
                Some(token) => tokens.remove(&token),
                None => break,
            };
        }
        tokens.insert(token.clone(), (first, now + life));
        let expires_in = u64::try_from(life.as_millis().div_ceil(1000)).unwrap_or(u64::MAX);
        Ok(json!({"token": token, "instance": drag_instance(), "expires_in": expires_in}))
    }

    /// Checks a drag token for moving `group` and spends it: one that is unknown, spent, run out or made for another
    /// tab is refused with `permission_denied`. The planted faults `drag-token-reusable` (not spent),
    /// `drag-token-any-tab` (any tab) and `drag-token-no-expiry` (never runs out) each skip one part.
    fn spend_drag_token(windows: &mut Windows, token: &str, group: &WorkspaceGroup, now: Instant) -> Result<(), CoreError> {
        let refused = || error("permission_denied", "the drag token is not valid for this tab");
        let (pane, until) = windows.drag_tokens.get(token).cloned().ok_or_else(refused)?;
        if until <= now && !faults::planted("drag-token-no-expiry") {
            windows.drag_tokens.remove(token);
            return Err(refused());
        }
        if group.layout.leaves().into_iter().next().as_deref() != Some(pane.as_str())
            && !faults::planted("drag-token-any-tab")
        {
            return Err(refused());
        }
        if !faults::planted("drag-token-reusable") {
            windows.drag_tokens.remove(token);
        }
        if faults::planted("drag-last-tab-keeps-closed")
            && let Some(source) = windows.of_group(group).map(str::to_owned)
        {
            windows.kept_after_drag.insert(source);
        }
        Ok(())
    }

    fn tab_move(&self, args: &Value, unchecked: bool) -> Result<Value, CoreError> {
        let tab = string(args, "tab_id")?;
        let target = string(args, "window")?;
        if target != "new" && !valid_id(target) {
            return Err(invalid("window must be \"new\" or a window id: 1 to 64 printable ASCII characters"));
        }
        let token = match args.get("token") {
            None => None,
            Some(Value::String(token)) => Some(token.as_str()),
            Some(_) => return Err(invalid("token must be a string")),
        };
        let mut s = self.0.0.lock().unwrap();
        Self::windows_tidy(&mut s);
        let group = s
            .workspace
            .groups
            .iter()
            .find(|g| g.layout.contains(tab))
            .cloned()
            .ok_or_else(|| error("not_found", format!("no tab {tab}")))?;
        let now = Instant::now();
        // A move by a drag between windows carries the token the source window got for this tab.
        if let Some(token) = token {
            Self::spend_drag_token(&mut s.windows, token, &group, now)?;
        }
        let id = if target == "new" {
            s.windows.create(None, now)?
        } else {
            let found = s.windows.group(target).ok_or_else(|| error("not_found", format!("no window {target}")))?;
            if !found.open && !unchecked {
                return Err(invalid(format!("window {target} is closed")));
            }
            target.to_owned()
        };
        if s.windows.of_group(&group) == Some(id.as_str()) {
            return Ok(json!({"window": id}));
        }
        // The planted fault `move-non-atomic` takes the tab out, lets go of the lock and puts it in later; when another
        // move placed it meanwhile, that one is undone and the tab is left in no window.
        if faults::planted("move-non-atomic") {
            for pane in group.layout.leaves() {
                s.windows.pane_window.remove(&pane);
            }
            drop(s);
            std::thread::sleep(Duration::from_millis(30));
            s = self.0.0.lock().unwrap();
            if s.windows.of_group(&group).is_some() {
                for pane in group.layout.leaves() {
                    s.windows.pane_window.remove(&pane);
                }
                return Ok(json!({"window": id}));
            }
        }
        s.windows.assign(&group, &id);
        // The planted fault `tab-name-lost-on-move` drops the tab's name as it joins the window.
        if faults::planted("tab-name-lost-on-move")
            && let Some(moved) = s.workspace.groups.iter_mut().find(|g| g.layout.contains(tab))
        {
            moved.name = None;
        }
        // In the global order the tab goes after the target window's last tab, so the target shows it last; a tab
        // moved to a new window keeps its place.
        if target != "new" {
            let active_pane = s.workspace.groups.get(s.workspace.active).map(|g| g.focus.clone());
            let first = group.layout.leaves().into_iter().next().unwrap_or_default();
            if let Some(from) = s.workspace.groups.iter().position(|g| g.layout.contains(&first)) {
                let moved = s.workspace.groups.remove(from);
                let after = s
                    .workspace
                    .groups
                    .iter()
                    .rposition(|g| s.windows.of_group(g) == Some(id.as_str()))
                    .map_or(from.min(s.workspace.groups.len()), |last| last + 1);
                s.workspace.groups.insert(after, moved);
                s.workspace.active = active_pane
                    .and_then(|pane| s.workspace.groups.iter().position(|g| g.layout.contains(&pane)))
                    .unwrap_or(0);
                s.workspace.revision += 1;
            }
        }
        Self::windows_tidy(&mut s);
        drop(s);
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(json!({"window": id}))
    }

    /// The tabs a request's `tabs` names, one or more panes per tab: each tab once, in the order given.
    /// With `skip_gone` (a planted fault) tabs that are gone are left out instead of refused.
    fn tabs_named(s: &State, args: &Value, skip_gone: bool) -> Result<Vec<WorkspaceGroup>, CoreError> {
        let panes: Vec<&str> = args
            .get("tabs")
            .and_then(Value::as_array)
            .filter(|panes| (1..=MOVED_PANES).contains(&panes.len()))
            .and_then(|panes| panes.iter().map(Value::as_str).collect())
            .ok_or_else(|| invalid(format!("tabs must be a list of 1 to {MOVED_PANES} pane ids")))?;
        let homes: BTreeMap<String, usize> = s
            .workspace
            .groups
            .iter()
            .enumerate()
            .flat_map(|(index, group)| group.layout.leaves().into_iter().map(move |pane| (pane, index)))
            .collect();
        let mut taken = BTreeSet::new();
        let mut tabs = Vec::new();
        for pane in panes {
            let Some(&index) = homes.get(pane) else {
                if skip_gone {
                    continue;
                }
                return Err(error("not_found", format!("no tab {pane}")));
            };
            if taken.insert(index) {
                tabs.push(s.workspace.groups[index].clone());
            }
        }
        Ok(tabs)
    }

    /// `tabs_drag_token`: a single-use token for moving these tabs together by a drag between windows, good for 30 s,
    /// with the finished parcel that goes along.
    fn tabs_drag_token(&self, args: &Value) -> Result<Value, CoreError> {
        let parcel = args.get("parcel").is_some().then(|| parcel_id(args, "parcel")).transpose()?;
        let token = random_token()?;
        let life = drag_token_life();
        let mut s = self.0.0.lock().unwrap();
        let tabs = Self::tabs_named(&s, args, false)?.iter().map(first_pane).collect();
        let now = Instant::now();
        if let Some(parcel) = parcel {
            s.windows.parcels.lock().unwrap().check(parcel, now)?;
        }
        let tokens = &mut s.windows.tabs_tokens;
        tokens.retain(|_, held| held.until > now);
        while tokens.len() >= DRAG_TOKENS {
            let first_out = tokens.iter().min_by_key(|(_, held)| held.until).map(|(token, _)| token.clone());
            match first_out {
                Some(token) => tokens.remove(&token),
                None => break,
            };
        }
        tokens.insert(token.clone(), TabsToken { tabs, parcel: parcel.map(str::to_owned), until: now + life });
        let expires_in = u64::try_from(life.as_millis().div_ceil(1000)).unwrap_or(u64::MAX);
        Ok(json!({"token": token, "instance": drag_instance(), "expires_in": expires_in}))
    }

    /// `tabs_move`: moves several tabs to one window in one step, together and in the order given. Everything is
    /// checked before anything changes, all under one lock, so no reader ever sees some of them moved.
    fn tabs_move(&self, args: &Value, unchecked: bool) -> Result<Value, CoreError> {
        let target = string(args, "window")?;
        if target != "new" && !valid_id(target) {
            return Err(invalid("window must be \"new\" or a window id: 1 to 64 printable ASCII characters"));
        }
        let before = args.get("before").is_some().then(|| string(args, "before")).transpose()?;
        let token = args.get("token").is_some().then(|| string(args, "token")).transpose()?;
        let parcel = args.get("parcel").is_some().then(|| parcel_id(args, "parcel")).transpose()?;
        let mut s = self.0.0.lock().unwrap();
        Self::windows_tidy(&mut s);
        let now = Instant::now();
        // The planted fault `tabs-move-skips-gone` moves the other tabs when one is gone.
        let mut tabs = Self::tabs_named(&s, args, faults::planted("tabs-move-skips-gone"))?;
        if target != "new" {
            let found = s.windows.group(target).ok_or_else(|| error("not_found", format!("no window {target}")))?;
            if !found.open && !unchecked {
                return Err(invalid(format!("window {target} is closed")));
            }
        }
        if let Some(before) = before {
            let there = s.windows.pane_window.get(before).is_some_and(|window| window == target);
            if !there || tabs.iter().any(|tab| tab.layout.contains(before)) {
                return Err(invalid("before must be a pane of a tab of the window that is not moved itself"));
            }
        }
        if let Some(token) = token {
            // The planted fault `tabs-token-any-tabs` takes a token for any tabs.
            let named: BTreeSet<String> = tabs.iter().map(first_pane).collect();
            let valid = s.windows.tabs_tokens.get(token).is_some_and(|held| {
                held.until > now && (held.tabs == named || faults::planted("tabs-token-any-tabs"))
            });
            if !valid {
                return Err(error("permission_denied", "the drag token is not valid for these tabs"));
            }
        }
        let parcels = s.windows.parcels.clone();
        // Held until the parcel is bound, so it cannot run out in between.
        let mut held = parcel.is_some().then(|| parcels.lock().unwrap());
        if let (Some(held), Some(parcel)) = (&mut held, parcel) {
            held.check(parcel, now)?;
        }
        // The last step that can be refused.
        let id = if target == "new" { s.windows.create(None, now)? } else { target.to_owned() };
        if let Some(token) = token {
            s.windows.tabs_tokens.remove(token);
        }
        if let (Some(held), Some(parcel)) = (&mut held, parcel) {
            held.bind(parcel, &id, now);
        }
        drop(held);
        let from = tabs.first().and_then(|tab| s.windows.of_group(tab)).map(str::to_owned);
        // The planted fault `tabs-move-before-ignored` puts the tabs last whatever `before` says.
        let before = before.filter(|_| !faults::planted("tabs-move-before-ignored"));
        // The planted fault `tabs-move-keeps-empty` keeps a window that loses its last tab.
        if faults::planted("tabs-move-keeps-empty") {
            let sources: Vec<String> =
                tabs.iter().filter_map(|tab| s.windows.of_group(tab)).map(str::to_owned).collect();
            s.windows.kept_after_drag.extend(sources);
        }
        // The planted fault `tabs-move-order-lost` sorts the tabs by their ids.
        if faults::planted("tabs-move-order-lost") {
            tabs.sort_by_key(|tab| {
                let pane = first_pane(tab);
                (pane.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u64>().unwrap_or(u64::MAX), pane)
            });
        }
        // The planted fault `tabs-move-one-by-one` moves tab by tab and lets go of the lock between them.
        if faults::planted("tabs-move-one-by-one") {
            for tab in &tabs {
                Self::place_tabs(&mut s, std::slice::from_ref(tab), &id, before, target == "new");
                drop(s);
                self.0.1.workspace_signal.notify();
                std::thread::sleep(Duration::from_millis(30));
                s = self.0.0.lock().unwrap();
            }
        } else {
            Self::place_tabs(&mut s, &tabs, &id, before, target == "new");
        }
        drop(s);
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(json!({"window": id, "from": from}))
    }

    /// Puts `tabs` in window `id`, in their order: directly before the tab holding pane `before`, else after the
    /// window's last other tab. In a window made for them (`own_places`) they stay in the places they had in the
    /// global order.
    fn place_tabs(s: &mut State, tabs: &[WorkspaceGroup], id: &str, before: Option<&str>, own_places: bool) {
        let panes: BTreeSet<String> = tabs.iter().flat_map(|tab| tab.layout.leaves()).collect();
        let moves = |group: &WorkspaceGroup| panes.contains(&group.focus);
        // Each window that shows one of the tabs and keeps others shows the next of those, else the one before.
        let mut shown: Vec<(String, String)> = Vec::new();
        for source in s.windows.groups.iter().filter(|g| g.open && g.id != id) {
            let Some(holder) = &source.holder else { continue };
            let own = |group: &WorkspaceGroup| s.windows.of_group(group) == Some(source.id.as_str());
            let showing = s.clients.active(&s.workspace, holder);
            let groups = &s.workspace.groups;
            if !groups.get(showing).is_some_and(|group| own(group) && moves(group)) {
                continue;
            }
            let stays = |group: &&WorkspaceGroup| own(group) && !moves(group);
            let next = groups[showing..].iter().find(stays).or_else(|| groups[..showing].iter().rev().find(stays));
            if let Some(next) = next {
                shown.push((holder.clone(), next.focus.clone()));
            }
        }
        for tab in tabs {
            s.windows.assign(tab, id);
        }
        let active_pane = s.workspace.groups.get(s.workspace.active).map(|g| g.focus.clone());
        let old = std::mem::take(&mut s.workspace.groups);
        // As the state holds them now, names and focus included.
        let mut moved: Vec<WorkspaceGroup> = Vec::with_capacity(tabs.len());
        for tab in tabs {
            moved.extend(old.iter().find(|group| group.layout.contains(&tab.focus)).cloned());
        }
        let groups = if own_places {
            let mut moved = moved.into_iter();
            old.into_iter().map(|group| if moves(&group) { moved.next().unwrap_or(group) } else { group }).collect()
        } else {
            // Where the first of them was, for a window that has no other tab.
            let first = old.iter().position(&moves).unwrap_or(old.len());
            let mut kept: Vec<WorkspaceGroup> = old.into_iter().filter(|group| !moves(group)).collect();
            let at = before
                .and_then(|pane| kept.iter().position(|group| group.layout.contains(pane)))
                .or_else(|| kept.iter().rposition(|g| s.windows.of_group(g) == Some(id)).map(|last| last + 1))
                .unwrap_or(first.min(kept.len()));
            kept.splice(at..at, moved);
            kept
        };
        s.workspace.active =
            active_pane.and_then(|pane| groups.iter().position(|g| g.layout.contains(&pane))).unwrap_or(0);
        s.workspace.groups = groups;
        s.workspace.revision += 1;
        for (client, pane) in shown {
            s.clients.show(&client, pane);
        }
        Self::windows_tidy(s);
    }

    fn windows_merge(&self, args: &Value, unchecked: bool) -> Result<Value, CoreError> {
        let into = id_field(args, "into")?.to_owned();
        let mut s = self.0.0.lock().unwrap();
        Self::windows_tidy(&mut s);
        let target = s.windows.group(&into).ok_or_else(|| error("not_found", format!("no window {into}")))?;
        if !target.open && !unchecked {
            return Err(invalid(format!("window {into} is closed")));
        }
        // The others, focused last first, then by id.
        let mut others: Vec<(u64, u64, String)> = s
            .windows
            .groups
            .iter()
            .filter(|g| g.open && g.id != into)
            .map(|g| (g.focused_at, g.id[1..].parse::<u64>().unwrap_or(u64::MAX), g.id.clone()))
            .collect();
        others.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        // The planted fault `merge-deadlocks-or-loses` lets go of the lock between choosing and moving, so two merges
        // racing each other can both go ahead.
        if faults::planted("merge-deadlocks-or-loses") {
            drop(s);
            std::thread::sleep(Duration::from_millis(50));
            s = self.0.0.lock().unwrap();
        }
        let order: Vec<String> = others.into_iter().map(|(_, _, id)| id).collect();
        // The moved tabs go right after the target's last tab, window by window, each in its own order.
        let mut moved: Vec<WorkspaceGroup> = Vec::new();
        for id in &order {
            moved.extend(s.workspace.groups.iter().filter(|g| s.windows.of_group(g) == Some(id.as_str())).cloned());
        }
        let moved_panes: BTreeSet<String> = moved.iter().flat_map(|g| g.layout.leaves()).collect();
        let active_pane = s.workspace.groups.get(s.workspace.active).map(|g| g.focus.clone());
        let mut kept: Vec<WorkspaceGroup> =
            s.workspace.groups.iter().filter(|g| !g.layout.leaves().iter().any(|p| moved_panes.contains(p))).cloned().collect();
        let after = kept.iter().rposition(|g| s.windows.of_group(g) == Some(into.as_str())).map_or(kept.len(), |i| i + 1);
        let tail = kept.split_off(after);
        kept.extend(moved.iter().cloned());
        kept.extend(tail);
        for group in &moved {
            s.windows.assign(group, &into);
        }
        // Each merged window is told its group is gone, or it would be answered as a client without a window. The
        // planted fault `merged-window-stays` tells it nothing.
        let (merged, left): (Vec<Group>, Vec<Group>) =
            std::mem::take(&mut s.windows.groups).into_iter().partition(|g| order.contains(&g.id));
        s.windows.groups = left;
        if !faults::planted("merged-window-stays") {
            for group in merged {
                s.windows.forget(group.holder, group.id, group.revision);
            }
        }
        s.workspace.active = active_pane.and_then(|p| kept.iter().position(|g| g.layout.contains(&p))).unwrap_or(0);
        s.workspace.groups = kept;
        s.workspace.revision += 1;
        Self::windows_tidy(&mut s);
        let tabs = s.workspace.groups.iter().filter(|g| s.windows.of_group(g) == Some(into.as_str())).count();
        drop(s);
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(json!({"window": into, "merged_windows": order.len(), "tabs": tabs}))
    }

    fn window_reopen(&self, args: &Value) -> Result<Value, CoreError> {
        let id = id_field(args, "window")?;
        let mut s = self.0.0.lock().unwrap();
        Self::windows_tidy(&mut s);
        let group = s.windows.group_mut(id).ok_or_else(|| error("not_found", format!("no window {id}")))?;
        if group.open {
            return Err(held_elsewhere(id));
        }
        group.open = true;
        group.holder = None;
        group.closed_at = None;
        group.waiting_since = Some(now_secs());
        group.grace_until = Some(Instant::now() + GRACE);
        Ok(json!({"window": id}))
    }

    fn window_end(&self, args: &Value, unchecked: bool) -> Result<Value, CoreError> {
        let id = id_field(args, "window")?.to_owned();
        let mut s = self.0.0.lock().unwrap();
        Self::windows_tidy(&mut s);
        let group = s.windows.group(&id).ok_or_else(|| error("not_found", format!("no window {id}")))?;
        // The planted fault `end-races-with-reopen` takes a window that was reopened but that no window has claimed yet
        // for a closed one, so an end racing a reopen ends the reopened window's shells.
        let open = if faults::planted("end-races-with-reopen") { group.open && group.holder.is_some() } else { group.open };
        if open && !unchecked {
            return Err(invalid(format!("window {id} is open: close it first")));
        }
        let panes: Vec<String> =
            s.windows.pane_window.iter().filter(|(_, w)| **w == id).map(|(pane, _)| pane.clone()).collect();
        let ended = s.workspace.groups.iter().filter(|g| s.windows.of_group(g) == Some(id.as_str())).count();
        let holder = group.open.then(|| group.holder.clone()).flatten();
        let revision = group.revision;
        for pane in &panes {
            s.windows.pane_window.remove(pane);
            s.windows.ending.insert(pane.clone());
        }
        s.windows.groups.retain(|g| g.id != id);
        s.windows.forget(holder, id.clone(), revision);
        drop(s);
        for pane in &panes {
            let _ = self.request("close_tab", &json!({"tab_id": pane}), true);
        }
        self.0.1.workspace_signal.notify();
        Ok(json!({"ended": ended}))
    }

    /// `session_list {windows: true}`: each entry gains the window of its tab (null for a loose tab).
    pub(super) fn session_list_windows(&self, mut list: Value) -> Value {
        let mut s = self.0.0.lock().unwrap();
        Self::windows_tidy(&mut s);
        if let Some(sessions) = list["sessions"].as_array_mut() {
            for entry in sessions {
                let window = entry["tab_id"].as_str().and_then(|pane| s.windows.pane_window.get(pane)).cloned();
                entry["window"] = json!(window);
            }
        }
        list
    }

    /// The window groups for the restore's state file: each as `windows_list` lists it, without its title, `open` as a
    /// boolean. Kept beside the groups of the workspace, never inside them.
    pub fn windows_saved(&self) -> Value {
        let mut s = self.0.0.lock().unwrap();
        Self::windows_tidy(&mut s);
        let mut tabs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for group in &s.workspace.groups {
            if let Some(id) = s.windows.of_group(group) {
                tabs.entry(id).or_default().push(group.layout.leaves().into_iter().next().unwrap_or_default());
            }
        }
        let windows: Vec<Value> = s
            .windows
            .groups
            .iter()
            .map(|group| {
                json!({
                    "id": group.id,
                    "state": if group.open { "open" } else { "closed" },
                    "tabs": tabs.get(group.id.as_str()).cloned().unwrap_or_default(),
                    "focused_at": group.focused_at,
                    "closed_at": group.closed_at,
                })
            })
            .collect();
        json!(windows)
    }

    /// After a restore: brings back the saved window groups with their ids, each with the panes its tabs have now.
    /// An open one waits [`GRACE`] for a window to take it back (the next window started does, D8: it is listed open and
    /// not held, waiting since the state was saved), then closes; a closed one stays closed with its shells running. A
    /// group whose id is not a window id, given twice, or past the limit is left out, and so is a pane already given
    /// to another group: its tab stays loose for the next window.
    pub fn windows_restored(&self, restored: Vec<RestoredWindow>) {
        let mut s = self.0.0.lock().unwrap();
        let now = Instant::now();
        let live: BTreeSet<String> = s.workspace.groups.iter().flat_map(|g| g.layout.leaves()).collect();
        for window in restored {
            if !valid_id(&window.id) || s.windows.group(&window.id).is_some() || s.windows.groups.len() >= Windows::limit() {
                continue;
            }
            let mut group = Group::new(window.id.clone(), None, now);
            group.focused_at = window.focused_at;
            if window.open {
                // It waits for the next window to take it back (D8), since the server stopped (or saved last).
                group.waiting_since = Some(window.saved_at.unwrap_or_else(now_secs));
            } else {
                group.open = false;
                group.grace_until = None;
                group.closed_at = Some(window.closed_at.unwrap_or_else(now_secs));
                group.waiting_since = None;
            }
            if let Some(number) = window.id.strip_prefix('w').and_then(|n| n.parse::<u64>().ok()) {
                s.windows.next = s.windows.next.max(number);
            }
            for pane in window.panes {
                if live.contains(&pane) && !s.windows.pane_window.contains_key(&pane) {
                    s.windows.pane_window.insert(pane, window.id.clone());
                }
            }
            s.windows.groups.push(group);
        }
        Self::windows_tidy(&mut s);
        drop(s);
        self.0.1.workspace_signal.notify();
    }

    /// Whether the window holding `pane` is open; None for a pane in no window.
    pub fn pane_window_open(&self, pane: &str) -> Option<bool> {
        let s = self.0.0.lock().unwrap();
        let id = s.windows.pane_window.get(pane)?;
        s.windows.group(id).map(|g| g.open)
    }

    /// A pane's `session_switch` from window `id`: the named session's tab joins that window.
    pub(super) fn pull_into_window(s: &mut State, index: usize, id: &str) {
        if let Some(group) = s.workspace.groups.get(index).cloned()
            && s.windows.group(id).is_some_and(|g| g.open)
        {
            s.windows.assign(&group, id);
        }
    }
}

#[cfg(test)]
mod restored_tests {
    use super::*;

    #[test]
    fn a_restored_open_group_is_open_and_not_held_until_a_window_takes_it() {
        let engine = Engine::new();
        engine.windows_restored(vec![RestoredWindow {
            id: "w1".into(),
            open: true,
            panes: Vec::new(),
            focused_at: 5,
            closed_at: None,
            saved_at: Some(1234),
        }]);
        let listed = |engine: &Engine| {
            let list = engine.windows_list();
            let w = &list["windows"][0];
            (w["id"].clone(), w["state"].clone(), w["held"].clone(), w["waiting_since"].clone())
        };
        assert_eq!(listed(&engine), (json!("w1"), json!("open"), json!(false), json!(1234)));
        assert_eq!(engine.window_hello("window-restored-test", "w1").unwrap(), "w1");
        assert_eq!(listed(&engine), (json!("w1"), json!("open"), json!(true), Value::Null));
    }
}

#[cfg(test)]
mod tabs_move_tests {
    use super::*;

    /// A server with the tabs t0 to t5 and three windows, each held by a client: `a` holds t0, t2, t3 and t5, `b` holds
    /// t1, `c` holds t4. Each client has the first of its tabs in front.
    fn three_windows() -> (Engine, [String; 3]) {
        let engine = Engine::new();
        {
            let mut s = engine.0.0.lock().unwrap();
            for pane in 0..6 {
                s.workspace.add(format!("t{pane}"));
            }
        }
        // The first window to claim a group takes every loose tab.
        let windows = ["a", "b", "c"].map(|client| {
            engine.client_attach(u64::from(client.as_bytes()[0]), client);
            engine.window_hello(client, "new").unwrap()
        });
        let mut s = engine.0.0.lock().unwrap();
        s.windows.pane_window.insert("t1".into(), windows[1].clone());
        s.windows.pane_window.insert("t4".into(), windows[2].clone());
        for (client, pane) in [("a", "t0"), ("b", "t1"), ("c", "t4")] {
            s.clients.show(client, pane.into());
        }
        Engine::windows_tidy(&mut s);
        drop(s);
        (engine, windows)
    }

    fn call(engine: &Engine, op: &str, args: Value) -> Result<Value, CoreError> {
        engine.owner_request(op, &args)
    }

    fn code(result: Result<Value, CoreError>) -> String {
        result.err().map(|e| e.code).unwrap_or_default()
    }

    /// The tabs of `window` in order, joined by spaces.
    fn tabs(engine: &Engine, window: &str) -> String {
        let s = engine.0.0.lock().unwrap();
        let own = s.workspace.groups.iter().filter(|g| s.windows.of_group(g) == Some(window));
        own.map(first_pane).collect::<Vec<_>>().join(" ")
    }

    /// Every tab in the global order, joined by spaces.
    fn order(engine: &Engine) -> String {
        let s = engine.0.0.lock().unwrap();
        s.workspace.groups.iter().map(first_pane).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn tabs_go_after_the_last_tab_or_before_a_named_one_in_the_order_given() {
        let (engine, [a, b, c]) = three_windows();
        let moved = call(&engine, "tabs_move", json!({"tabs": ["t3", "t0", "t3"], "window": b})).unwrap();
        assert_eq!(moved, json!({"window": b, "from": a}));
        assert_eq!(tabs(&engine, &b), "t1 t3 t0");
        assert_eq!(tabs(&engine, &a), "t2 t5");
        // The first named tab comes from c, which it leaves empty: that window goes.
        let moved = call(&engine, "tabs_move", json!({"tabs": ["t4", "t2"], "window": b, "before": "t3"})).unwrap();
        assert_eq!(moved, json!({"window": b, "from": c}));
        assert_eq!(tabs(&engine, &b), "t1 t4 t2 t3 t0");
        assert!(engine.0.0.lock().unwrap().windows.group(&c).is_none());
        // Asked again, with every one of them there already.
        call(&engine, "tabs_move", json!({"tabs": ["t4", "t2"], "window": b, "before": "t3"})).unwrap();
        assert_eq!(tabs(&engine, &b), "t1 t4 t2 t3 t0");
    }

    #[test]
    fn tabs_moved_to_a_new_window_keep_their_places() {
        let (engine, [a, ..]) = three_windows();
        let moved = call(&engine, "tabs_move", json!({"tabs": ["t2", "t5"], "window": "new"})).unwrap();
        let new = moved["window"].as_str().unwrap();
        assert_eq!(moved["from"], json!(a));
        assert_eq!(tabs(&engine, new), "t2 t5");
        assert_eq!(order(&engine), "t0 t1 t2 t3 t4 t5");
    }

    #[test]
    fn a_refused_move_changes_nothing() {
        let (engine, [a, b, c]) = three_windows();
        call(&engine, "window_close", json!({"window": c})).unwrap();
        let unknown = "0".repeat(32);
        let revision = engine.0.0.lock().unwrap().workspace.revision;
        for (args, want) in [
            (json!({"tabs": [], "window": b}), "invalid_request"),
            (json!({"tabs": ["t0", 1], "window": b}), "invalid_request"),
            (json!({"tabs": ["t0", "t9"], "window": b}), "not_found"),
            (json!({"tabs": ["t0"], "window": "w99"}), "not_found"),
            (json!({"tabs": ["t0"], "window": c}), "invalid_request"),
            (json!({"tabs": ["t0", "t1"], "window": b, "before": "t1"}), "invalid_request"),
            (json!({"tabs": ["t0"], "window": b, "before": "t2"}), "invalid_request"),
            (json!({"tabs": ["t0"], "window": "new", "before": "t1"}), "invalid_request"),
            (json!({"tabs": ["t0"], "window": "new", "token": unknown}), "permission_denied"),
            (json!({"tabs": ["t0"], "window": "new", "parcel": unknown}), "not_found"),
            (json!({"tabs": ["t0"], "window": "new", "parcel": "short"}), "invalid_request"),
        ] {
            assert_eq!(code(call(&engine, "tabs_move", args.clone())), want, "{args}");
        }
        let s = engine.0.0.lock().unwrap();
        assert_eq!((s.workspace.revision, s.windows.groups.len()), (revision, 3));
        drop(s);
        assert_eq!((tabs(&engine, &a), tabs(&engine, &b)), ("t0 t2 t3 t5".into(), "t1".into()));
    }

    #[test]
    fn the_source_shows_a_tab_it_still_has() {
        let (engine, [_, b, _]) = three_windows();
        let shown = |client: &str| {
            let s = engine.0.0.lock().unwrap();
            first_pane(&s.workspace.groups[s.clients.active(&s.workspace, client)])
        };
        engine.0.0.lock().unwrap().clients.show("a", "t2".into());
        // The next tab that stays; the target goes on showing its own.
        call(&engine, "tabs_move", json!({"tabs": ["t2", "t3"], "window": b})).unwrap();
        assert_eq!((shown("a"), shown("b")), ("t5".into(), "t1".into()));
        // None comes after it: the one before.
        call(&engine, "tabs_move", json!({"tabs": ["t5"], "window": b})).unwrap();
        assert_eq!(shown("a"), "t0");
    }

    #[test]
    fn a_token_moves_exactly_its_tabs_once_and_names_its_parcel() {
        let (engine, [_, b, _]) = three_windows();
        let parcel = call(&engine, "parcel_put", json!({"data": "text", "last": true})).unwrap()["id"].clone();
        let given = call(&engine, "tabs_drag_token", json!({"tabs": ["t0", "t2"], "parcel": parcel})).unwrap();
        assert_eq!(given["expires_in"], 30);
        let token = &given["token"];
        let got = call(&engine, "parcel_get", json!({"token": token, "at": 0})).unwrap();
        assert_eq!(got, json!({"data": "text", "next": null, "id": parcel}));
        let moving = |tabs: Value| call(&engine, "tabs_move", json!({"tabs": tabs, "window": b, "token": token}));
        assert_eq!(code(moving(json!(["t0"]))), "permission_denied");
        assert_eq!(code(moving(json!(["t0", "t2", "t3"]))), "permission_denied");
        moving(json!(["t0", "t2"])).unwrap();
        assert_eq!(code(moving(json!(["t0", "t2"]))), "permission_denied");
        assert_eq!(code(call(&engine, "parcel_get", json!({"token": token, "at": 0}))), "not_found");
    }

    #[test]
    fn a_parcel_waits_for_the_window_its_tabs_went_to() {
        let (engine, [_, b, _]) = three_windows();
        let state = |parcel: &Value| call(&engine, "parcel_state", json!({"parcel": parcel})).unwrap()["state"].clone();
        let parcel = call(&engine, "parcel_put", json!({"data": "text", "last": false})).unwrap()["id"].clone();
        let args = json!({"tabs": ["t0"], "window": b, "parcel": parcel});
        assert_eq!(code(call(&engine, "tabs_move", args.clone())), "invalid_request");
        call(&engine, "parcel_put", json!({"parcel": parcel, "data": "", "last": true})).unwrap();
        assert_eq!(code(call(&engine, "parcel_get", json!({"window": b, "at": 0}))), "not_found");
        call(&engine, "tabs_move", args).unwrap();
        assert_eq!(state(&parcel), "bound");
        assert_eq!(call(&engine, "parcel_get", json!({"window": b, "at": 0})).unwrap()["id"], parcel);
        call(&engine, "parcel_done", json!({"parcel": parcel})).unwrap();
        assert_eq!(state(&parcel), "taken");
        assert_eq!(state(&json!("0".repeat(32))), "gone");
        let both = json!({"window": b, "parcel": parcel, "at": 0});
        assert_eq!(code(call(&engine, "parcel_get", both)), "invalid_request");
    }

    #[test]
    fn an_update_hands_over_no_parcel_and_no_token() {
        let (engine, _) = three_windows();
        let secret = "unsaved words";
        let parcel = call(&engine, "parcel_put", json!({"data": secret, "last": true})).unwrap()["id"].clone();
        call(&engine, "tabs_drag_token", json!({"tabs": ["t0"], "parcel": parcel})).unwrap();
        let mut w = Writer::new();
        engine.0.0.lock().unwrap().windows.save(&mut w);
        let saved = w.into_bytes();
        assert!(!saved.windows(secret.len()).any(|part| part == secret.as_bytes()));
        let restored = Windows::restore(&mut Reader::new(&saved), Instant::now()).unwrap();
        assert!(restored.tabs_tokens.is_empty());
        let id = parcel.as_str().unwrap();
        assert_eq!(restored.parcels.lock().unwrap().check(id, Instant::now()).unwrap_err().code, "not_found");
    }
}
