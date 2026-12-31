//! Windows that own their tabs (mockups/instances-windows.html, "Rules: windows that own their tabs").
//!
//! The session server keeps window groups: each tab belongs to one, and a window names its own group when it connects,
//! so it shows only that group's tabs. Closing a window keeps its group as a closed window, whose shells run on;
//! Reopen closed window… brings it back in a new window, and End its shells… ends them, after asking. A tab moves to a
//! new window or to another open one, and Merge all windows moves every other open window's tabs here. Every move is a
//! server request (`tab_move`, `windows_merge`), so a window that goes away in between changes nothing.
//!
//! A window started from here for a group (a moved tab's new window, a reopened one) is this program again with
//! `--window ID`, on the same socket and settings file, in a session of its own (setsid), so it is no child of this
//! window's terminal or process group.
//!
//! With `window_tabs = "all"` the window names no group and shows every tab, as before 2.5: the move, merge and
//! reopen entries are left out. On a session server that keeps no window groups (older than 2.5) they are shown
//! greyed, with the reason.

use std::{
    path::Path,
    process::{Command as Process, Stdio},
    sync::atomic::{AtomicI32, AtomicU32, Ordering},
    time::Duration,
};

use boltty_api::Client;
use boltty_state::{keys::Chord, list_selection::ListKey};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, Styled, Window,
    div, px,
};
use serde_json::{Value, json};

use super::{MainWindow, SCREEN as MAIN_SCREEN, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    popover::{Opener, Placement},
    request_log, tokens as t,
};

/// How far apart, in seconds, the closes of the windows open at the end of the last session may lie: those closed
/// within this of the newest close come back together at start (D8).
const SESSION_GAP: u64 = 5;

/// One window group as the server lists it (`windows_list`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WindowGroup {
    pub id: String,
    /// Open in a window now (else closed, with its shells running on).
    pub open: bool,
    /// The server's title for it: its tabs' projects, escaped by the server.
    pub title: String,
    /// Its tabs, by tab id, in order.
    pub tabs: Vec<String>,
    /// When a window last had it focused, in Unix seconds.
    pub focused_at: u64,
    /// When it was closed, in Unix seconds; None while open.
    pub closed_at: Option<u64>,
    /// A window holds it (connected, or within its grace after its last connection dropped). An open group that is
    /// not held waits for any window to take it, such as one the server restored at its start. A server older than
    /// this says nothing, and every open group counts as held.
    pub held: bool,
    /// When an open group that is not held began to wait for a window, in Unix seconds.
    pub waiting_since: Option<u64>,
}

impl WindowGroup {
    fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            id: value["id"].as_str()?.to_owned(),
            open: value["state"].as_str()? == "open",
            title: value["title"].as_str().unwrap_or_default().to_owned(),
            tabs: value["tabs"]
                .as_array()?
                .iter()
                .filter_map(|tab| tab.as_str().map(str::to_owned))
                .collect(),
            focused_at: value["focused_at"].as_u64().unwrap_or(0),
            closed_at: value["closed_at"].as_u64(),
            held: value["held"].as_bool().unwrap_or(true),
            waiting_since: value["waiting_since"].as_u64(),
        })
    }

    /// "1 tab" or "N tabs".
    pub fn tab_count(&self) -> String {
        tabs_words(self.tabs.len())
    }
}

/// "1 tab" or "N tabs".
pub(super) fn tabs_words(count: usize) -> String {
    if count == 1 { "1 tab".to_owned() } else { format!("{count} tabs") }
}

/// Where a tab moves: into a new window, or into an open one by its id.
pub(super) enum Target<'a> {
    New,
    Window(&'a str),
}

/// The server's error as one line.
fn said(error: &boltty_core::CoreError) -> String {
    error.message.clone()
}

/// Every window group, open ones first (in id order), then closed ones newest first, as the server orders them.
pub(super) fn list(client: &Client) -> Result<Vec<WindowGroup>, String> {
    let reply = request_log::exchange(client, 3, "windows_list", &json!({})).map_err(|e| said(&e))?;
    Ok(reply["windows"]
        .as_array()
        .map(|windows| windows.iter().filter_map(WindowGroup::from_json).collect())
        .unwrap_or_default())
}

/// Moves the tab holding pane `tab` to `target`; the id of the window it is in now.
pub(super) fn move_tab(client: &Client, tab: &str, target: Target<'_>) -> Result<String, String> {
    let window = match target {
        Target::New => "new",
        Target::Window(id) => id,
    };
    let reply = request_log::exchange(client, 3, "tab_move", &json!({"tab_id": tab, "window": window}))
        .map_err(|e| said(&e))?;
    reply["window"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "the session server did not say where the tab went".to_owned())
}

/// Moves every other open window's tabs into window `into`: how many windows it took them from, and how many tabs
/// the window has now.
pub(super) fn merge(client: &Client, into: &str) -> Result<(u64, u64), String> {
    let reply =
        request_log::exchange(client, 3, "windows_merge", &json!({"into": into})).map_err(|e| said(&e))?;
    Ok((reply["merged_windows"].as_u64().unwrap_or(0), reply["tabs"].as_u64().unwrap_or(0)))
}

/// Marks closed window `id` open for the window that is started for it next.
pub(super) fn reopen(client: &Client, id: &str) -> Result<(), String> {
    request_log::exchange(client, 3, "window_reopen", &json!({"window": id})).map(drop).map_err(|e| said(&e))
}

/// Ends every shell of closed window `id`, which then goes away: how many ended.
pub(super) fn end(client: &Client, id: &str) -> Result<u64, String> {
    let reply = request_log::exchange(client, 3, "window_end", &json!({"window": id})).map_err(|e| said(&e))?;
    Ok(reply["ended"].as_u64().unwrap_or(0))
}

/// Marks this window's group closed now, its shells running on.
pub(super) fn close(client: &Client, id: &str) -> Result<(), String> {
    request_log::exchange(client, 3, "window_close", &json!({"window": id})).map(drop).map_err(|e| said(&e))
}

/// One window of the last session to bring back at start: its group's id, and whether it is still open (waiting for a
/// window, not held), which a window takes directly, or closed, which is reopened first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Comeback {
    pub id: String,
    pub open: bool,
}

/// The windows to bring back when a window starts with none held (D8), newest first: the closed windows, and the open
/// ones no window holds (left open when the server stopped, and restored at its start), each at the time it closed or
/// began to wait. With `whole_session` (`reopen_windows` on) every one within [`SESSION_GAP`] of the newest, else the
/// newest alone; at the same time the one focused last goes first. Under the planted fault `reopen-all-ignored` only
/// the newest comes back either way.
pub(super) fn reopen_set(groups: &[WindowGroup], whole_session: bool, now: u64) -> Vec<Comeback> {
    let mut gone: Vec<(&WindowGroup, u64)> = groups
        .iter()
        .filter_map(|group| match (group.open, group.held) {
            (false, _) => group.closed_at.map(|at| (group, at)),
            (true, false) => Some((group, group.waiting_since.unwrap_or(now))),
            (true, true) => None,
        })
        .collect();
    gone.sort_by_key(|&(group, at)| (std::cmp::Reverse(at), std::cmp::Reverse(group.focused_at)));
    let Some(&(_, newest)) = gone.first() else {
        return Vec::new();
    };
    let take = if whole_session && !crate::control_record::Faults::from_environment().is("reopen-all-ignored") {
        gone.iter().take_while(|(_, at)| newest - at <= SESSION_GAP).count()
    } else {
        1
    };
    gone.into_iter().take(take).map(|(group, _)| Comeback { id: group.id.clone(), open: group.open }).collect()
}

/// The windows this process started, for each one's control record file (`<record>.<n>`).
static STARTED: AtomicU32 = AtomicU32::new(0);

/// What a window started from here connects to.
#[derive(Default)]
pub(super) struct Start<'a> {
    /// A remote window's host (`--connect`); None for this computer.
    pub host: Option<&'a str>,
    /// The session server's socket on this computer (`--socket`).
    pub socket: Option<&'a Path>,
    /// The server instance (`--instance`): on the host for a remote window, else in place of the socket.
    pub instance: Option<&'a str>,
    /// The settings file (`--config`).
    pub config: Option<&'a Path>,
    /// The window group it takes (`--window`); None for a new one.
    pub window: Option<&'a str>,
    /// What lets the new window take the focus from this one, where the desktop wants that.
    pub activation: Option<&'a str>,
    /// The group is a closed window coming back (`--reopened`): the new window says so in its banner.
    pub reopened: bool,
}

/// Starts this program again as a window of its own, in a session of its own (setsid), so it is not in this window's
/// process group and gets no signal meant for it. Each window started writes its control record next to this
/// window's, numbered.
pub(super) fn start(start: &Start<'_>) -> Result<(), String> {
    let program = boltty_client::programs::window().map_err(|e| format!("finding Boltty's own program: {e}"))?;
    let mut command = Process::new(program);
    if let Some(host) = start.host {
        command.arg("--connect").arg(host);
        if let Some(instance) = start.instance {
            command.arg("--instance").arg(instance);
        }
    } else if let Some(instance) = start.instance {
        command.arg("--instance").arg(instance);
    } else if let Some(socket) = start.socket {
        command.arg("--socket").arg(socket);
    }
    if let Some(config) = start.config {
        command.arg("--config").arg(config);
    }
    if let Some(window) = start.window {
        command.arg("--window").arg(window);
        if start.reopened {
            command.arg("--reopened");
        }
    }
    if let Some(token) = start.activation {
        command.env("XDG_ACTIVATION_TOKEN", token);
    }
    // A frame trace is one window's own new file: a window started from here keeps none.
    command.env_remove("BOLTTY_FRAME_TRACE");
    if let Some(record) = std::env::var_os("BOLTTY_CONTROL_RECORD").filter(|path| !path.is_empty()) {
        let n = STARTED.fetch_add(1, Ordering::Relaxed) + 1;
        let mut numbered = record;
        numbered.push(format!(".{n}"));
        command.env("BOLTTY_CONTROL_RECORD", numbered);
    }
    // SAFETY: setsid is async-signal-safe and the closure touches nothing else between fork and exec.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut command, || {
            boltty_core::platform::restore_open_files_in_child();
            if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
        });
    }
    let mut child = command.stdin(Stdio::null()).spawn().map_err(|e| format!("starting a new window: {e}"))?;
    // Reaped when it ends, so it never lingers as a zombie of this window.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}


/// What the window knows of window groups.
#[derive(Default)]
pub(super) struct Windows {
    /// The server keeps window groups (its hello said `window_groups`).
    pub supported: bool,
    /// The server's version, when it keeps none: the greyed entries say it.
    pub older: Option<String>,
    /// The window shows every tab (`window_tabs = "all"`): it names no group and offers no window entries.
    pub every_tab: bool,
    /// This window's own group, once it has claimed one.
    pub own: Option<String>,
    /// The groups as the server last listed them.
    pub groups: Vec<WindowGroup>,
    /// The banner over the panes after a reopen or a merge, until it is dismissed.
    pub banner: Option<String>,
    /// Move tab to window's list, while open.
    pub move_menu: Option<MoveMenu>,
    /// The title the record's last `session-window` line gave.
    pub recorded_title: Option<String>,
}

/// Whether the window entries (move, merge, reopen) are offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Entries {
    /// Left out: the window shows every tab.
    Hidden,
    /// Shown greyed, with the reason: the server keeps no window groups.
    Greyed(String),
    Shown,
}

impl Windows {
    /// From the server's hello and the window's setting.
    pub fn new(hello: &Value, every_tab: bool) -> Self {
        let supported = hello["window_groups"] == true;
        Self {
            supported,
            older: (!supported).then(|| hello["build"]["version"].as_str().unwrap_or("unknown").to_owned()),
            every_tab,
            ..Self::default()
        }
    }

    /// Whether the move, merge and reopen entries show, and how. The planted faults `all-mode-shows-move` and
    /// `old-server-move-enabled` show them where they should be left out or greyed.
    pub fn entries(&self) -> Entries {
        let faults = crate::control_record::Faults::from_environment();
        if self.every_tab && !faults.is("all-mode-shows-move") {
            return Entries::Hidden;
        }
        match &self.older {
            Some(version) if !faults.is("old-server-move-enabled") => {
                Entries::Greyed(format!("The session server is older ({version}); restart it to update."))
            }
            _ => Entries::Shown,
        }
    }

    /// The closed windows, newest first.
    pub fn closed(&self) -> Vec<&WindowGroup> {
        let mut closed: Vec<&WindowGroup> = self.groups.iter().filter(|group| !group.open).collect();
        closed.sort_by_key(|group| std::cmp::Reverse(group.closed_at));
        closed
    }

    /// The other open windows, most recently focused first.
    pub fn others(&self) -> Vec<&WindowGroup> {
        let mut others: Vec<&WindowGroup> =
            self.groups.iter().filter(|group| group.open && Some(&group.id) != self.own.as_ref()).collect();
        others.sort_by(|a, b| b.focused_at.cmp(&a.focused_at).then_with(|| a.id.cmp(&b.id)));
        others
    }

    /// Reads the groups again; on failure the last list stays.
    pub fn refresh(&mut self, client: &Client) {
        if self.supported
            && let Ok(groups) = list(client)
        {
            self.groups = groups;
        }
    }
}

impl MainWindow {
    /// The socket, settings file and host a window started from this one uses.
    /// A window started from this one stays on its server: the same socket here, the same host and instance there.
    /// The planted fault `new-window-drops-instance` starts it on `main` instead.
    fn start_of<'a>(&'a self, window: Option<&'a str>) -> Start<'a> {
        let drops = self.kit.record().faults().is("new-window-drops-instance");
        let remote_instance =
            (self.instance.name != super::instance::MAIN && !drops).then_some(self.instance.name.as_str());
        Start {
            host: self.remote_host(),
            socket: (!drops).then(|| self.server.socket()),
            instance: if self.remote.is_some() { remote_instance } else { None },
            config: self.config_file.as_deref(),
            window,
            activation: None,
            reopened: false,
        }
    }

    /// Starts a window for group `id`, which waits for one, and lets it take the focus with `activation`.
    pub(super) fn start_window_for(&self, id: &str, activation: Option<&str>) -> Result<(), String> {
        start(&Start { activation, ..self.start_of(Some(id)) })
    }

    /// The window closes (after its draft question): its group becomes a closed window now, its shells running on,
    /// so the windows of the last session are known at once (D8). The planted fault `closed-window-ends-shells` ends
    /// them instead.
    pub(super) fn close_window_group(&mut self) {
        let Some(own) = self.windows.own.clone() else {
            return;
        };
        if self.kit.record().faults().is("closed-window-ends-shells") {
            let all: Vec<String> = self.workspace.groups.iter().flat_map(|group| group.layout.leaves()).collect();
            let _ = self.close_terminals(&all);
            return;
        }
        if let Err(why) = close(&self.client, &own) {
            eprintln!("boltty: keeping this window's tabs as a closed window: {why}");
        }
    }

    /// Writes the `session-window` line of the control record: the window's group, server instance, profile and
    /// title, when it claims its group and whenever its title changes.
    /// A window that brought a closed window back says so: "Reopened the window "TITLE": N tabs. Their shells ran on
    /// while it was closed."
    pub(super) fn reopened_banner(&mut self) {
        let Some(group) = self.windows.own.as_ref().and_then(|own| self.windows.groups.iter().find(|group| group.id == *own))
        else {
            return;
        };
        let tabs = group.tabs.len();
        let ran = if tabs == 1 { "1 tab. Its shell ran on" } else { "tabs. Their shells ran on" };
        let count = if tabs == 1 { String::new() } else { format!("{tabs} ") };
        self.windows.banner =
            Some(format!("Reopened the window \"{}\": {count}{ran} while it was closed.", group.title));
    }

    pub(super) fn record_session_window(&mut self) {
        let Some(own) = self.windows.own.clone() else {
            return;
        };
        let title = self.windows.groups.iter().find(|group| group.id == own).map(|group| group.title.clone());
        let title = title.unwrap_or_default();
        if self.windows.recorded_title.as_deref() == Some(title.as_str()) {
            return;
        }
        self.windows.recorded_title = Some(title.clone());
        self.kit.record().theme(json!({
            "record": "session-window",
            "window": own,
            "instance": self.instance.name,
            "profile": if self.instance.light { "light" } else { "full" },
            "title": title,
        }));
    }

    /// Open window on a Settings > Servers card: a window of its own for server instance `name`.
    pub(super) fn open_instance_window(&mut self, name: &str, cx: &mut Context<Self>) {
        let target = Start { instance: Some(name), config: self.config_file.as_deref(), ..Start::default() };
        if let Err(why) = start(&target) {
            self.notice = Some(why);
            cx.notify();
        }
    }

    /// New window (Ctrl+Shift+N, the app menu): a window of its own on this window's server, and in a remote window
    /// on the same host (D13).
    pub(super) fn open_new_window(&mut self, cx: &mut Context<Self>) {
        if let Err(why) = start(&self.start_of(None)) {
            self.notice = Some(why);
            cx.notify();
        }
    }

    /// Moves the tab the window shows to a new window (`to` None) or to the open window `to`.
    pub(super) fn move_shown_tab(&mut self, to: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.workspace.active;
        self.move_tab_to_window(tab, to, window, cx);
    }

    /// Moves tab `tab` to a new window (`to` None), which is started for it, or to the open window `to`. The window
    /// then shows the next tab; left with none, it closes, and the server keeps no closed window for it.
    pub(super) fn move_tab_to_window(&mut self, tab: usize, to: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.move_tab_with(tab, to, None, window, cx);
    }

    /// The tab named by its first pane `tab` was dragged out and dropped on nothing: it moves to a new window, which
    /// comes to the front where the desktop allows it.
    pub(super) fn tear_off_tab(&mut self, tab: String, window: &mut Window, cx: &mut Context<Self>) {
        self.with_activation(window, cx, move |this, token, window, cx| {
            // Its place is looked up now: the tabs may have changed while the desktop answered.
            if let Some(at) = this.tab_by_first_pane(&tab) {
                this.move_tab_with(at, None, token.as_deref(), window, cx);
            }
        });
    }

    /// [`Self::move_tab_to_window`], handing a new window the desktop's `activation` token.
    fn move_tab_with(
        &mut self,
        tab: usize,
        to: Option<&str>,
        activation: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.windows.entries() != Entries::Shown {
            return;
        }
        let Some(pane) = self.workspace.groups.get(tab).map(|group| group.focus.clone()) else {
            return;
        };
        // Before the tab leaves: a window that cannot be started takes nothing.
        if to.is_none()
            && let Err(why) = boltty_client::programs::window()
        {
            self.notice = Some(format!("starting a new window: {why}"));
            cx.notify();
            return;
        }
        let before = self.tab_after(std::slice::from_ref(&pane));
        let target = to.map_or(Target::New, Target::Window);
        match move_tab(&self.client, &pane, target) {
            Ok(id) if to.is_none() => {
                if let Err(why) = self.start_window_for(&id, activation) {
                    self.notice = Some(why);
                    // No window came for the tab: it goes back to its place.
                    if let Err(error) = self.return_tabs(std::slice::from_ref(&pane), before.as_ref()) {
                        eprintln!("boltty: bringing the tab back: {}", error.message);
                    }
                }
            }
            Ok(_) => {}
            Err(why) => self.notice = Some(format!("moving the tab: {why}")),
        }
        self.after_window_change(window, cx);
    }

    /// Merge all windows: every other open window's tabs come here, after this window's own, the most recently used
    /// window's first. Nothing ends, so it asks nothing; the banner says what moved.
    pub(super) fn merge_windows_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.windows.entries() != Entries::Shown {
            return;
        }
        let Some(own) = self.windows.own.clone() else {
            return;
        };
        match merge(&self.client, &own) {
            Ok((windows, tabs)) => {
                let windows_words =
                    if windows == 1 { "1 window".to_owned() } else { format!("{windows} windows") };
                self.windows.banner = Some(format!(
                    "Merged {windows_words} into this one: {}.",
                    tabs_words(usize::try_from(tabs).unwrap_or(usize::MAX))
                ));
            }
            Err(why) => self.notice = Some(format!("merging the windows: {why}")),
        }
        self.after_window_change(window, cx);
    }

    /// Reopens closed window `id`: the server holds it for the window started for it now.
    pub(super) fn reopen_window(&mut self, id: &str, cx: &mut Context<Self>) {
        let result = reopen(&self.client, id).and_then(|()| start(&Start { reopened: true, ..self.start_of(Some(id)) }));
        if let Err(why) = result {
            self.notice = Some(format!("reopening the window: {why}"));
        }
        self.windows.refresh(&self.client);
        cx.notify();
    }

    /// Ends the shells of closed window `id` (after its question was answered with End): the window goes away.
    pub(super) fn end_window(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Err(why) = end(&self.client, id) {
            self.notice = Some(format!("ending the closed window's shells: {why}"));
        }
        self.windows.refresh(&self.client);
        cx.notify();
    }

    /// After a move or a merge: the window takes its tabs from the server at once, and the list of windows is read
    /// again.
    pub(super) fn after_window_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let held = self.keyboard_holder(window, cx);
        self.after_outside_change(held, window, cx);
        self.windows.refresh(&self.client);
        cx.notify();
    }
}

/// The banner's Dismiss button.
const BANNER_DISMISS_ID: u32 = 27_300;
const BANNER_GROUP: Group = Group::horizontal("window-banner");

impl MainWindow {
    /// The line under the title bar after a reopen or a merge, saying what came here, with Dismiss.
    pub(super) fn window_banner(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(text) = self.windows.banner.clone() else {
            record.landmark_absent("window-banner", 0);
            return None;
        };
        let colors = &self.colors;
        let this = cx.entity();
        let dismiss = Control::new(Kind::Button, BANNER_DISMISS_ID, "Dismiss").group(BANNER_GROUP).on_click(
            move |_, cx| {
                this.update(cx, |this, cx| {
                    this.windows.banner = None;
                    cx.notify();
                });
            },
        );
        let mut fields = serde_json::Map::new();
        fields.insert("text".into(), json!(text));
        Some(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(t::SPACE_8))
                .px(px(t::SPACE_12))
                .py(px(t::SPACE_4))
                .bg(paint(colors.card, 1.0))
                .border_b_1()
                .border_color(paint(colors.border, 1.0))
                .font_family(interface_font())
                .text_size(px(t::TEXT_UI))
                .text_color(paint(colors.foreground, 1.0))
                .child(div().flex_1().min_w_0().child(super::side_tabs::escape(&text)))
                .child(self.kit.build(MAIN_SCREEN, dismiss, window, cx))
                .child(record.landmark_with_fields("window-banner", 0, fields))
                .into_any_element(),
        )
    }
}

/// The list of other open windows for Move tab to window, in the window's popover.
pub(super) const MOVE_SCREEN: &str = "move-to-window";
const MOVE_ROWS: Group = Group::vertical("move-to-window");
const MOVE_FIRST_ID: u32 = 1;

/// What the list of open windows moves.
pub(super) enum What {
    Tab(usize),
    /// A project, by its top folder.
    Project(std::path::PathBuf),
}

/// The open list of Move tab (or project) to window: what moves, and the windows it offers (id, title, tab count
/// words).
pub(super) struct MoveMenu {
    what: What,
    rows: Vec<(String, String, String)>,
}

impl MainWindow {
    /// Opens the list of the other open windows, most recently used first, at `at`, for moving `what`; Escape gives the
    /// keyboard back to tab `tab`.
    pub(super) fn open_move_to_window(
        &mut self,
        what: What,
        tab: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.windows.entries() != Entries::Shown {
            return;
        }
        self.windows.refresh(&self.client);
        let rows: Vec<(String, String, String)> = self
            .windows
            .others()
            .into_iter()
            .map(|group| (group.id.clone(), group.title.clone(), group.tab_count()))
            .collect();
        let Some(focus) = self.workspace.groups.get(tab).map(|group| group.focus.clone()) else {
            return;
        };
        if rows.is_empty() {
            return;
        }
        // The keyboard goes to the pane first, so Escape gives it back there.
        let focus = self.focus_menu_pane(tab, &focus, window, cx);
        self.popover.open(MOVE_SCREEN, Opener::point(at, focus), Placement::Beside, window, cx);
        self.popover.restart_list(rows.len());
        self.windows.move_menu = Some(MoveMenu { what, rows });
        cx.notify();
    }

    /// The list's rows in the popover, over a backdrop that closes it on a press outside.
    pub(super) fn move_to_window_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(menu) = self.windows.move_menu.as_ref() else {
            self.close_popover(window, cx);
            return None;
        };
        // The selected row shows (and is recorded checked) only while the keyboard stays in the popover's own focus;
        // once Tab puts it on a row, that row's ring shows instead.
        let selected = self.popover.selected_row().filter(|_| self.popover.holds_keyboard(window));
        let mut rows = div().flex().flex_col().w(px(t::MENU_WIDTH)).p(px(t::POPOVER_PADDING)).text_size(px(t::TEXT_UI));
        for (index, (_, title, count)) in menu.rows.clone().into_iter().enumerate() {
            let this = cx.entity();
            let control = Control::new(Kind::MenuItem, MOVE_FIRST_ID + index as u32, super::side_tabs::escape(&title))
                .group(MOVE_ROWS)
                .detail(count)
                .checked(selected == Some(index))
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.pick_move_to_window(index, window, cx));
                });
            rows = rows.child(self.kit.build(MOVE_SCREEN, control, window, cx));
        }
        let keys = cx.entity();
        let closer = cx.entity();
        let card = self.popover.element(
            &self.kit,
            &self.colors,
            rows.into_any_element(),
            move |event, window, cx| {
                let Some(chord) = chord_of(&event.keystroke) else {
                    return;
                };
                keys.update(cx, |this, cx| this.move_to_window_key(chord, window, cx));
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_move_to_window(window, cx)),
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
                    backdrop.update(cx, |this, cx| this.close_move_to_window(window, cx));
                })
                .child(card)
                .into_any_element(),
        )
    }

    fn move_to_window_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
        // A row with the keyboard takes its own Enter and Space.
        if !self.popover.holds_keyboard(window) {
            return;
        }
        match self.popover.list_key(chord) {
            ListKey::Moved => {
                cx.stop_propagation();
                cx.notify();
            }
            ListKey::Pick(index) => {
                cx.stop_propagation();
                self.pick_move_to_window(index, window, cx);
            }
            ListKey::Ignored => {}
        }
    }

    fn close_move_to_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.windows.move_menu = None;
        if self.popover.screen() == Some(MOVE_SCREEN) {
            self.close_popover(window, cx);
        }
    }

    /// Moves the tab into the chosen window.
    fn pick_move_to_window(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.windows.move_menu.take() else {
            return;
        };
        if self.popover.screen() == Some(MOVE_SCREEN) {
            self.close_popover(window, cx);
        }
        if let Some((id, _, _)) = menu.rows.get(index) {
            match menu.what {
                What::Tab(tab) => self.move_tab_to_window(tab, Some(id), window, cx),
                What::Project(key) => self.move_project_to_window(&key, Some(id), window, cx),
            }
        }
    }
}

/// What the window names its group with when it connects: the group it claimed, or None while it names none (every
/// tab, or a server without window groups).
///
/// `--window ID` (a moved tab's new window, a reopened one) claims that group, and a group open in another window is
/// refused: the window then does not open. Without it, when the server has no open window and keeps closed ones,
/// the window takes the newest closed one and starts a window of its own for each other one of the last session
/// (D8; only the newest with `reopen_windows` off). Otherwise it asks for a new group. With `window_tabs = "all"` it
/// names only itself, as before 2.5; a server without window groups is told only that too.
pub(crate) fn claim_window(
    client: &Client,
    client_id: &str,
    window: Option<&str>,
    every_tab: bool,
    reopen_windows: bool,
    socket: &Path,
    config: Option<&Path>,
) -> Result<Option<String>, String> {
    let plain = |client: &Client| {
        if let Err(error) = client.name_client(client_id) {
            eprintln!("boltty: naming this window to the session server: {}", error.message);
        }
        Ok(None)
    };
    let faults = crate::control_record::Faults::from_environment();
    // A server older than window groups would refuse the hello's `window` field: it is told only the client. The
    // planted fault `window-view-all` names no group either, so the window shows every tab.
    let groups_kept = client.exchange(3, "hello", &json!({})).is_ok_and(|hello| hello["window_groups"] == true);
    if every_tab || !groups_kept || faults.is("window-view-all") {
        return plain(client);
    }
    let (wanted, others) = match window {
        Some(id) => (id.to_owned(), Vec::new()),
        None => {
            let groups = list(client).unwrap_or_default();
            // An open group no window holds (one the server restored at its start) is the last session's, as a
            // closed one is. The planted fault `restored-window-not-reclaimed` counts it as held, as before, so the
            // window makes a new group and the restored one closes 10 s later with the old tabs.
            let unheld_ignored = faults.is("restored-window-not-reclaimed");
            let held = groups.iter().any(|group| group.open && (group.held || unheld_ignored));
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let mut set = if held { Vec::new() } else { reopen_set(&groups, reopen_windows, now) };
            if set.is_empty() { ("new".to_owned(), Vec::new()) } else { (set.remove(0).id, set) }
        }
    };
    match client.name_client_window(client_id, &wanted) {
        Ok(claimed) => {
            for other in others {
                // A closed one is marked open for the window started for it; an open one is waiting for it already.
                let marked = if other.open { Ok(()) } else { reopen(client, &other.id) };
                let started = marked.and_then(|()| {
                    start(&Start { socket: Some(socket), config, window: Some(&other.id), reopened: true, ..Start::default() })
                });
                if let Err(why) = started {
                    eprintln!("boltty: reopening the window {}: {why}", other.id);
                }
            }
            Ok(Some(claimed))
        }
        Err(error) if error.code == "conflict" => Err(error.message),
        Err(error) if error.code == "unsupported_operation" => plain(client),
        Err(error) => Err(format!("claiming this window's tabs on the session server: {}", error.message)),
    }
}

/// The write end of the pipe the window's termination signals are reported through; -1 until
/// [`close_on_signal`] sets it up.
static SIGNAL_PIPE: AtomicI32 = AtomicI32::new(-1);

/// How long a window that got a termination signal waits for the server to close its group before it ends anyway.
const SIGNAL_CLOSE_WAIT: Duration = Duration::from_secs(2);

/// The handler of SIGTERM, SIGHUP and SIGINT: reports the signal's number through [`SIGNAL_PIPE`], which is all a
/// signal handler may safely do.
extern "C" fn on_signal(signal: libc::c_int) {
    let fd = SIGNAL_PIPE.load(Ordering::Relaxed);
    if fd >= 0 {
        let number = u8::try_from(signal).unwrap_or(0);
        // SAFETY: write(2) is async-signal-safe; it reads one byte from a live local.
        let _ = unsafe { libc::write(fd, (&raw const number).cast(), 1) };
    }
}

/// Makes the window's group close as a window close does when the window is ended by SIGTERM (a logout, a session
/// manager, a kill), SIGHUP or SIGINT, so the next window started takes it back (D8) at once instead of finding it
/// held open by a window that is gone. The group's shells run on. The window then ends by the same signal. Without
/// a claimed group (every tab, or a server without window groups) nothing is set up. The planted fault
/// `signal-keeps-window-open` ends the window without closing its group, as before.
pub(crate) fn close_on_signal(client: &Client) {
    let Some(id) = client.window() else {
        return;
    };
    let mut fds = [0 as libc::c_int; 2];
    // SAFETY: pipe2 writes two fds into the live two-element array.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        eprintln!("boltty: no pipe for the window's signals: {}", std::io::Error::last_os_error());
        return;
    }
    let [read_end, write_end] = fds;
    SIGNAL_PIPE.store(write_end, Ordering::Relaxed);
    let keeps_open = crate::control_record::Faults::from_environment().is("signal-keeps-window-open");
    let client = client.clone();
    let watch = move || {
        let mut number = 0_u8;
        loop {
            // SAFETY: reads at most one byte into a live local from the pipe's read end, which stays open.
            let read = unsafe { libc::read(read_end, (&raw mut number).cast(), 1) };
            if read == 1 {
                break;
            }
            if read < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        if !keeps_open {
            // The close goes through its own thread, so a server that does not answer cannot keep the window alive.
            let (done, closed) = std::sync::mpsc::channel();
            let _ = std::thread::Builder::new().name("close-on-signal-request".into()).spawn(move || {
                let _ = done.send(close(&client, &id));
            });
            if let Ok(Err(why)) = closed.recv_timeout(SIGNAL_CLOSE_WAIT) {
                eprintln!("boltty: closing this window's group on the session server: {why}");
            }
        }
        let signal = libc::c_int::from(number);
        // SAFETY: restores the default action for the signal and raises it again, so the window ends as the signal
        // asked (its exit status says which).
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
        std::process::exit(128 + signal);
    };
    if let Err(why) = std::thread::Builder::new().name("close-on-signal".into()).spawn(watch) {
        eprintln!("boltty: no thread for the window's signals: {why}");
        return;
    }
    for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
        // SAFETY: installs a handler that only calls write(2), with an empty mask; the sigaction struct is zeroed and
        // then filled, as sigaction(2) expects.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&raw mut action.sa_mask);
            libc::sigaction(signal, &raw const action, std::ptr::null_mut());
        }
    }
}

#[cfg(test)]
mod reopen_tests {
    use super::{Comeback, WindowGroup, reopen_set};

    fn group(id: &str, open: bool, held: bool, at: Option<u64>, focused_at: u64) -> WindowGroup {
        WindowGroup {
            id: id.to_owned(),
            open,
            title: String::new(),
            tabs: vec!["t1".to_owned()],
            focused_at,
            closed_at: if open { None } else { at },
            held,
            waiting_since: if open && !held { at } else { None },
        }
    }

    fn ids(set: &[Comeback]) -> Vec<(&str, bool)> {
        set.iter().map(|c| (c.id.as_str(), c.open)).collect()
    }

    #[test]
    fn restored_open_groups_come_back_with_the_last_session() {
        // w1 and w2 were open when the server stopped (saved at 1000), w3 closed 3 s before, w4 long before.
        let groups = [
            group("w1", true, false, Some(1000), 900),
            group("w2", true, false, Some(1000), 950),
            group("w3", false, false, Some(997), 800),
            group("w4", false, false, Some(10), 100),
        ];
        assert_eq!(ids(&reopen_set(&groups, true, 2000)), [("w2", true), ("w1", true), ("w3", false)]);
        // Reopen windows at start off: only the one focused last of the newest.
        assert_eq!(ids(&reopen_set(&groups, false, 2000)), [("w2", true)]);
    }

    #[test]
    fn a_held_open_group_is_never_taken() {
        let groups = [group("w1", true, true, None, 900), group("w2", false, false, Some(1000), 800)];
        assert_eq!(ids(&reopen_set(&groups, true, 2000)), [("w2", false)]);
    }
}
