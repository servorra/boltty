//! The window and its session server.
//!
//! Restart session server and Stop session server (in the command palette and the app menu) ask first, in the close
//! question's card: "This ends N shells and agents.", with Keep it holding the keyboard, so Enter and Escape keep.
//! Restart stops the server as `boltty-cli server stop` does, starts a new one from this program as a window does,
//! and comes back on it with one new tab. Stop leaves the window without a server; its editor tabs stay.
//!
//! Update the session server moves the server to the installed build in its own process and keeps every shell; the
//! window waits for the same server to answer again and says which version runs. With `keep_shells_on_upgrade` off
//! the server refuses with the count of shells that would end, and the window asks first in the same card (the
//! approved sessions mockup's warning): Keep running has the keyboard, Enter and Escape keep; End shells and update
//! ends them, and the tabs come back with new shells when `restore_layout` is on.
//!
//! The window also follows its server by itself: when the server goes away (stopped from the command line, or by
//! another window), the window says so and looks for the next server at the same socket every [`WATCH_EVERY`],
//! without starting one. Once a new server answers, the window connects to it, opens one new tab there (unless
//! another window already did) and says so; the old server's panes are gone. A connection that broke while its server
//! still runs (a request that timed out) is replaced quietly.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use boltty_api::Client;
use boltty_client::lifecycle;
use boltty_state::keys::Key;
use gpui::{
    AnyElement, App, Context, FontWeight, IntoElement, KeyDownEvent, ParentElement, Styled, Task,
    Window, div, px,
};
use serde_json::{Value, json};

use super::{
    MainWindow, SCREEN, chord_of,
    close_question::{ASK_IDS, CARD_WIDTH, GROUP, ROWS_DRAWN},
};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    controls::{Control, Kind, interface_font},
    tokens as t,
};

/// How often the window checks that its server still answers, and looks for a new one while it has none.
const WATCH_EVERY: Duration = Duration::from_millis(500);
/// A pane to link again: its id, and whether its link reports its shell's exit.
type Wanted = (String, bool);

/// A pane's grid size (rows, columns) and cell size as last told to the server.
type SentSize = ((usize, usize), (f32, f32));

/// One pane's new connections, opened off the window's thread: its id, its update and screen lanes, its agent link.
type Opened = (
    String,
    Result<(crate::link::Link, async_channel::Receiver<crate::link::Update>), String>,
    Option<(crate::agent_link::AgentLink, async_channel::Receiver<crate::agent_link::AgentUpdate>)>,
);

/// Opens the panes' connections together, each pane's three at once (its two lanes and its agent link), and gives
/// them when all are open.
fn open_links(round: Vec<Wanted>, client: &Client) -> Vec<Opened> {
    let threads: Vec<_> = round
        .into_iter()
        .map(|(id, watch_exit)| {
            let client = client.clone();
            std::thread::spawn(move || {
                let agent = {
                    let (client, id) = (client.clone(), id.clone());
                    std::thread::spawn(move || crate::agent_link::AgentLink::start(&client, id).ok())
                };
                let started = crate::link::Link::start(&client, id.clone(), watch_exit);
                (id, started, agent.join().ok().flatten())
            })
        })
        .collect();
    threads.into_iter().filter_map(|thread| thread.join().ok()).collect()
}

/// What the window's watch knows before its connection closes, so that a reconnect can run to the end off the
/// window's thread: waiting for that thread first costs 10 to 30 ms, more with more tabs (the dead connection keeps it
/// busy).
#[derive(Clone)]
struct Plan {
    socket: std::path::PathBuf,
    pid: Option<u32>,
    /// The connection that closed: its client id and window group name the new one.
    old: Client,
    /// The planted fault `window-reconnect-unnamed`: the new connection is not named.
    unnamed: bool,
    /// The planted fault `relink-per-pane`: the reconnect goes back to the window's thread first, as before.
    per_pane: bool,
    /// The shown tab's panes and the size each last told the server.
    shown: Vec<(Wanted, Option<SentSize>)>,
}

/// The watch's plan: a reconnect's [`Plan`], and how the watch behaves now.
#[derive(Clone)]
struct WatchPlan {
    plan: Plan,
    /// The planted fault `client-no-close-watch`: the watch looks for a close only once a tick.
    ticks: bool,
    /// The planted fault `watch-hops-to-window`: after each wait that runs out, the watch waits for the window's
    /// thread to refresh its plan before it watches again, as it once did.
    hops: bool,
    /// The window reconnects by itself now (a remote window, a restart or stop under way, or `window-no-reconnect`).
    skip: bool,
}

/// The watch's own thread: waits for the window's connection to close and reconnects to the end
/// ([`reconnect_off_thread`]) without the window's thread, and hands the result back (`backs`). Until the window has
/// taken a new connection and published it in its plan, the watch watches that connection itself, so an update soon
/// after another does not wait for the window's thread either. The planted fault `watch-hops-to-window` waits for the
/// window instead: after a reconnect until the window has applied it (`applied`), and after each wait that runs out
/// until its next plan. Ends with the window.
fn watch_connection(
    shared: &Mutex<Option<(u64, WatchPlan)>>,
    backs: &async_channel::Sender<Back>,
    applied: &async_channel::Receiver<()>,
) {
    let read = || shared.lock().ok().and_then(|held| held.clone());
    // Whether the last reconnect found no server: only then does the next try wait a little first.
    let mut retrying = false;
    // The connection a reconnect made, until the window's plan names it (its old one closed).
    let mut made: Option<Client> = None;
    while !backs.is_closed() {
        let Some((generation, mut watch)) = read() else {
            std::thread::sleep(RETRY_EVERY);
            continue;
        };
        if watch.plan.old.is_closed() {
            if let Some(made) = &made {
                watch.plan.old = made.clone();
            }
        } else {
            made = None;
        }
        let closed = if watch.ticks {
            std::thread::sleep(WATCH_EVERY);
            watch.plan.old.is_closed()
        } else if watch.plan.old.is_closed() {
            // Still closed after a try (the server is not back yet): the next try comes a little later. A connection
            // that closed while the watch was not waiting is reconnected at once.
            if retrying {
                std::thread::sleep(RETRY_EVERY);
            }
            true
        } else {
            watch.plan.old.wait_closed(WATCH_EVERY)
        };
        if !closed {
            if watch.hops {
                while !backs.is_closed() && read().is_some_and(|(now, _)| now == generation) {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }
            continue;
        }
        if watch.skip {
            std::thread::sleep(RETRY_EVERY);
            continue;
        }
        let hops = watch.hops;
        let back = reconnect_off_thread(watch.plan);
        retrying = matches!(back, Back::Nobody);
        made = match &back {
            Back::Nobody => made,
            Back::Other(client, _) | Back::Unfinished(client) | Back::Same { client, .. } => Some(client.clone()),
        };
        if backs.send_blocking(back).is_err() || (hops && applied.recv_blocking().is_err()) {
            return;
        }
    }
}

/// How a reconnect off the window's thread ended.
enum Back {
    /// No server answers yet.
    Nobody,
    /// Another server answers (its shells are not the window's): the window moves onto it.
    Other(Client, Value),
    /// The same server, for the window's thread to finish (the planted fault `relink-per-pane`).
    Unfinished(Client),
    /// The same server: the new connection is named, the shown panes' sizes are told and their links open.
    Same { client: Client, sized: Vec<String>, links: Vec<Opened> },
}

/// Names a new connection as the old one was named: the same client, so the server keeps the window's view (its
/// tab, focus and detached sessions), and the same window group; a group the server no longer has is claimed anew.
fn name_like(old: &Client, new: &Client) {
    match (old.client_id(), old.window()) {
        (Some(id), Some(group)) => {
            if new.name_client_window(&id, &group).is_err() {
                let _ = new.name_client_window(&id, "new");
            }
        }
        (Some(id), None) => {
            let _ = new.name_client(&id);
        }
        _ => {}
    }
}

/// The reconnect after the window's connection closed, to the end, off the window's thread: a new connection, named
/// as before; the shown panes' sizes told through it, so the server counts the window as showing its tabs at once;
/// the shown panes' links opened. The window's thread then only hands the panes their links.
fn reconnect_off_thread(plan: Plan) -> Back {
    // The gates widen the gap to type into it: the window waits this long after its connection closed.
    #[cfg(feature = "control-faults")]
    if let Some(hold) = std::env::var("BOLTTY_GATE_HOLD_RECONNECT_MS").ok().and_then(|ms| ms.parse::<u64>().ok()) {
        std::thread::sleep(Duration::from_millis(hold));
    }
    // The close comes a moment before the new server listens (an update's exec): the connect is tried again at short
    // intervals for a while, rather than a whole retry later.
    let deadline = std::time::Instant::now() + CONNECT_PATIENCE;
    let (client, hello) = loop {
        let answered = Client::connect_owner(&plan.socket)
            .ok()
            .and_then(|client| client.exchange(3, "hello", &json!({})).ok().map(|hello| (client, hello)));
        match answered {
            Some(answered) => break answered,
            None if std::time::Instant::now() < deadline => std::thread::sleep(CONNECT_AGAIN),
            None => return Back::Nobody,
        }
    };
    if plan.pid.is_none() || hello_pid(&hello) != plan.pid {
        return Back::Other(client, hello);
    }
    if plan.per_pane {
        return Back::Unfinished(client);
    }
    if !plan.unnamed {
        name_like(&plan.old, &client);
    }
    let mut sized = Vec::new();
    for ((id, _), size) in &plan.shown {
        let Some(((rows, cols), cell)) = *size else {
            continue;
        };
        let told = if cell.0 >= 1.0 && cell.1 >= 1.0 {
            client.resize_cells(id, rows, cols, cell)
        } else {
            client.resize(id, rows, cols)
        };
        if told.is_ok() {
            sized.push(id.clone());
        }
    }
    let links = open_links(plan.shown.into_iter().map(|(wanted, _)| wanted).collect(), &client);
    Back::Same { client, sized, links }
}

/// How long a reconnect keeps trying to connect, at `CONNECT_AGAIN` intervals, before it leaves the next try to the
/// watch: an update's new server starts listening within a few milliseconds of the old one closing.
const CONNECT_PATIENCE: Duration = Duration::from_millis(250);
const CONNECT_AGAIN: Duration = Duration::from_millis(2);

/// How long after the shown panes the hidden ones are linked again after a reconnect: no one sees them, and their
/// connections opened at once would keep the server from answering for the shown ones.
const HIDDEN_RELINK_AFTER: Duration = Duration::from_millis(100);
/// How often the window's thread refreshes what a reconnect needs (the shown tab's panes and sizes, the connection),
/// and links again a pane whose link could not be opened.
const PLAN_EVERY: Duration = Duration::from_millis(200);
/// How often a closed connection is tried again while the server is not back.
const RETRY_EVERY: Duration = Duration::from_millis(100);
const LOST_TEXT: &str = "The session server stopped, and its shells and agents have ended. Restart session server \
                         in the command palette starts a new one.";
const STOPPED_TEXT: &str = "Session server stopped: its shells and agents have ended. Restart session server in \
                            the command palette starts a new one.";

/// What the window knows about the server it is attached to.
pub(super) struct ServerLink {
    /// The socket the window found its server at, where it looks for the next one.
    socket: PathBuf,
    /// The server's process ID, once its hello said it.
    pid: Option<u32>,
    /// The server went away and no new one has answered yet.
    lost: bool,
    /// A restart or stop asked in this window is under way; the watch waits for it.
    busy: bool,
}

impl ServerLink {
    /// The socket the window found its server at.
    pub(super) fn socket(&self) -> &std::path::Path {
        &self.socket
    }

    pub(super) fn new(socket: PathBuf) -> Self {
        Self {
            socket,
            pid: None,
            lost: false,
            busy: false,
        }
    }

    /// Whether the window has no server now.
    pub(super) fn lost(&self) -> bool {
        self.lost
    }
}

/// How long the window waits for its server to answer again after an update.
const UPDATE_WAIT: Duration = Duration::from_secs(20);
/// What comes back after an update that ends the shells, by `restore_layout`: the restore after a restart's.
const BACK_ON: &str =
    "Tabs, names, folders and their saved output come back with new shells; only the programs you listed start again.";
const BACK_OFF: &str = "Nothing comes back: \u{201c}Restore layout\u{201d} is off, so tabs and names are not restored either.";

/// What the question asks about.
enum AskKind {
    /// Reset session server: ends every shell, one row each, and starts the server afresh.
    Reset { rows: Vec<String> },
    /// Stop session server: ends every shell. One row per shell, as for the reset.
    Stop { rows: Vec<String> },
    /// An update that would end the shells: the server's count, as the card's title, and one row per shell.
    Update { title: String, rows: Vec<String> },
    /// Stop server on HOST in a remote window: its title (with the count of shells that end) and one row per shell.
    StopRemote { host: String, title: String, rows: Vec<String> },
}

/// The open question before a restart, a stop or an update that ends the shells.
pub(super) struct ServerAsk {
    kind: AskKind,
    /// The panes (shells and agents) the server holds, which end.
    panes: usize,
    /// Keep it takes the keyboard after the card's first frame.
    focus_wanted: bool,
}

/// The question's sentence for `panes` shells and agents.
fn ends_text(panes: usize) -> String {
    if panes == 1 {
        "This ends 1 shell or agent.".to_owned()
    } else {
        format!("This ends {panes} shells and agents.")
    }
}

/// What an update came to, for the window to show.
enum Updated {
    /// The server took the update: the same server answering again, its hello and its pane count, or why it did not.
    Kept(Result<(Client, Value, usize), String>),
    /// It would end shells: the card's title and its rows.
    Ask(String, Vec<String>),
    Failed(String),
}

/// Waits for the server at `socket` to answer again after an update: the same pid, since it replaced itself in its
/// own process, but a new process image (hello's `image`), since the old one answers under that pid until its
/// `exec`. Gives the new connection, its hello and its pane count.
fn wait_back(socket: &std::path::Path, pid: Option<u32>, image: &Value) -> Result<(Client, Value, usize), String> {
    let deadline = Instant::now() + UPDATE_WAIT;
    loop {
        std::thread::sleep(Duration::from_millis(100));
        if let Ok(client) = Client::connect_owner(socket)
            && let Ok(hello) = client.exchange(3, "hello", &json!({}))
            && (pid.is_none() || hello_pid(&hello) == pid)
            && (image.is_null() || hello["image"] != *image)
        {
            let panes = client.tab_ids().map_or(0, |tabs| tabs.len());
            return Ok((client, hello, panes));
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "The session server did not answer within {} s of its update.",
                UPDATE_WAIT.as_secs()
            ));
        }
    }
}

/// The ids of every terminal the server holds, whichever window shows it, if any does.
fn server_tabs(client: &Client) -> Result<Vec<String>, boltty_core::CoreError> {
    let reply = client.exchange(1, "list_tabs", &json!({}))?;
    let tabs = reply["tabs"].as_array().into_iter().flatten();
    Ok(tabs.filter_map(|tab| tab["tab_id"].as_str().map(str::to_owned)).collect())
}

/// One row per shell the server holds, as the warning lists them, and whether it runs a command: the program in
/// front of the shell and how long it has run, or the shell at its prompt. `close_info` lists the programs a pane
/// runs besides its shell; a pane with none waits at its prompt, and the shell is named from `terminal_info`.
///
/// The server's own list, not this window's workspace: the shells of other windows, closed windows and named sessions
/// end too. The planted fault `question-counts-window` (`window_only`) takes this window's.
fn shell_rows(client: &Client, window_only: bool) -> Vec<(String, bool)> {
    let tabs = if window_only { client.tab_ids() } else { server_tabs(client) }.unwrap_or_default();
    tabs.iter()
        .map(|tab| {
            let info = client.exchange(3, "close_info", &json!({"tab_id": tab})).unwrap_or_default();
            let members = info["members"].as_array().cloned().unwrap_or_default();
            let name = |member: &Value| clean(member["name"].as_str().unwrap_or("program"));
            match members.iter().rfind(|member| member["foreground"] == true) {
                Some(program) => (
                    format!(
                        "{} \u{b7} running for {}",
                        name(program),
                        super::close_question::duration(program["seconds"].as_u64().unwrap_or(0))
                    ),
                    true,
                ),
                None => {
                    let shell = client
                        .exchange(3, "terminal_info", &json!({"tab_id": tab}))
                        .ok()
                        .and_then(|info| {
                            let exe = info["exe"].as_str()?;
                            Some(clean(std::path::Path::new(exe).file_name()?.to_str()?))
                        })
                        .unwrap_or_else(|| "shell".to_owned());
                    (format!("{shell} \u{b7} at its prompt"), false)
                }
            }
        })
        .collect()
}

/// A program's name as a row shows it: control and bidirectional characters replaced, at most 40 characters.
fn clean(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| {
            let bidi = matches!(c, '\u{200e}' | '\u{200f}' | '\u{061c}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
            if c.is_control() || bidi { '\u{fffd}' } else { c }
        })
        .collect();
    cleaned.chars().take(40).collect()
}

/// The process ID a server's hello names.
fn hello_pid(hello: &Value) -> Option<u32> {
    hello["server_pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
}

impl MainWindow {
    /// The watch over the window's server (see the module's comment). The planted fault `window-no-reconnect` leaves a
    /// window without its server for good.
    ///
    /// A thread of its own waits for the window's connection to close and reconnects at once ([`watch_connection`]):
    /// no step of it waits for the window's thread, which may be drawing a frame or busy with what the dead connection
    /// caused. The window's thread keeps the reconnect's plan fresh every [`PLAN_EVERY`] and applies what a reconnect
    /// brings back.
    pub(super) fn watch_server(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let shared: Arc<Mutex<Option<(u64, WatchPlan)>>> = Arc::default();
        let (backs, arrivals) = async_channel::unbounded::<Back>();
        let (applied, applied_wait) = async_channel::bounded::<()>(1);
        {
            let shared = Arc::clone(&shared);
            let spawned = std::thread::Builder::new()
                .name("server-watch".into())
                .spawn(move || watch_connection(&shared, &backs, &applied_wait));
            if let Err(error) = spawned {
                eprintln!("boltty: cannot start the server watch: {error}");
            }
        }
        let refresh = cx.spawn_in(window, {
            let shared = Arc::clone(&shared);
            async move |this, cx| {
                // The gates hold the window's thread this long in each refresh, to show the watch does not wait for it.
                #[cfg(feature = "control-faults")]
                let hold = std::env::var("BOLTTY_GATE_HOLD_PLAN_MS")
                    .ok()
                    .and_then(|ms| ms.parse::<u64>().ok())
                    .map(Duration::from_millis);
                loop {
                    let Ok((client, open)) = this.update(cx, |this, cx| {
                        #[cfg(feature = "control-faults")]
                        if let Some(hold) = hold {
                            std::thread::sleep(hold);
                        }
                        this.publish_watch_plan(&shared, cx);
                        let open = !this.client.is_closed() && !this.server.busy && this.remote.is_none();
                        (this.client.clone(), open)
                    }) else {
                        return;
                    };
                    if open {
                        if this.update(cx, |this, _| this.server.pid.is_none()).unwrap_or(false) {
                            let hello = cx
                                .background_executor()
                                .spawn(async move { client.exchange(3, "hello", &json!({})) })
                                .await;
                            if let Ok(hello) = hello {
                                let _ = this.update(cx, |this, _| this.server.pid = hello_pid(&hello));
                            }
                        }
                        // A pane whose new link could not be opened at the reconnect (the server was still taking
                        // over) is linked again now.
                        let _ = this.update_in(cx, |this, window, cx| this.relink_closed_panes(window, cx));
                    }
                    cx.background_executor().timer(PLAN_EVERY).await;
                }
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let _refresh = refresh;
            while let Ok(back) = arrivals.recv().await {
                let applied_now = this.update_in(cx, |this, window, cx| {
                    if !this.server.busy {
                        this.apply_reconnect(back, window, cx);
                    }
                    // The watch goes on with the connection the window has now, not the closed one it reconnected.
                    this.publish_watch_plan(&shared, cx);
                });
                // Only the planted `watch-hops-to-window` waits for this; otherwise it is dropped unread.
                if applied_now.is_err() || applied.is_closed() {
                    return;
                }
                let _ = applied.try_send(());
            }
        })
    }

    /// Puts what a reconnect needs now ([`WatchPlan`]) where the watch's thread reads it, one generation on.
    fn publish_watch_plan(&self, shared: &Mutex<Option<(u64, WatchPlan)>>, cx: &App) {
        let faults = self.kit.record().faults();
        let shown = self
            .shown_pane_ids()
            .into_iter()
            .map(|id| {
                let size = self.panes.get(&id).and_then(|(pane, _)| pane.read(cx).sent_size());
                (self.wanted(id), size)
            })
            .collect();
        let plan = WatchPlan {
            plan: Plan {
                socket: self.server.socket.clone(),
                pid: self.server.pid,
                old: self.client.clone(),
                unnamed: faults.is("window-reconnect-unnamed"),
                per_pane: faults.is("relink-per-pane"),
                shown,
            },
            ticks: faults.is("client-no-close-watch"),
            hops: faults.is("watch-hops-to-window"),
            // A remote window follows its link itself (remote_link.rs); a restart or stop asked in this window
            // reconnects by itself too.
            skip: self.server.busy || faults.window_no_reconnect() || self.remote.is_some(),
        };
        if let Ok(mut held) = shared.lock() {
            let generation = held.as_ref().map_or(0, |(generation, _)| generation + 1);
            *held = Some((generation, plan));
        }
    }

    /// The window's part of a reconnect: the panes take the links opened for them, or the window moves to another
    /// server, or says its server is gone.
    fn apply_reconnect(&mut self, back: Back, window: &mut Window, cx: &mut Context<Self>) {
        match back {
            Back::Same { client, sized, links } => {
                self.server_answers_again();
                if self.kit.record().faults().is("gap-notice-stays") {
                    self.notice = Some("reading the workspace: Connection closed".to_owned());
                }
                self.windows.own = client.window().or(self.windows.own.take());
                self.use_client(client, cx);
                let mut linked = Vec::new();
                for opened in links {
                    linked.push(opened.0.clone());
                    let sized = sized.contains(&opened.0);
                    self.take_links(opened, sized, window, cx);
                }
                let rest: Vec<Wanted> = self
                    .panes
                    .keys()
                    .filter(|id| !linked.contains(id))
                    .cloned()
                    .collect::<Vec<_>>()
                    .into_iter()
                    .map(|id| self.wanted(id))
                    .collect();
                self.relink_later(rest, window, cx);
                cx.notify();
            }
            Back::Unfinished(client) => {
                self.server_answers_again();
                self.name_as_before(&client);
                self.use_client(client, cx);
                self.relink_panes(window, cx);
            }
            Back::Other(client, hello) => self.adopt_server(client, &hello, window, cx),
            Back::Nobody if !self.server.lost => {
                self.server.lost = true;
                self.notice = Some(LOST_TEXT.to_owned());
                cx.notify();
            }
            Back::Nobody => {}
        }
    }

    /// The server the window took for stopped answers after all: it did not for longer than a request waits, or it
    /// started afresh in the same process, ending its shells, and restored its tabs before it listened. The planted
    /// fault `lost-stays-lost` leaves it at that.
    fn server_answers_again(&mut self) {
        if !self.server.lost || self.kit.record().faults().is("lost-stays-lost") {
            return;
        }
        self.server.lost = false;
        if self.notice.as_deref() == Some(LOST_TEXT) {
            self.notice = None;
        }
    }

    /// Whether the window's connection has closed and its reconnect is still to come: what the window reads for itself
    /// fails then, is read again on the new connection, and is no news. A server that does not come back is, and
    /// [`Self::apply_reconnect`] says it.
    pub(super) fn reconnect_due(&self) -> bool {
        self.client.is_closed() && !self.server.lost
    }

    /// Called before each frame: something the person asked for that met a closing connection says so in words of its
    /// own. Whether the server still did it is not known.
    pub(super) fn settle_notice(&mut self) {
        if self.server.lost || self.kit.record().faults().is("gap-notice-stays") {
            return;
        }
        if let Some(said) = self.notice.as_deref().and_then(crate::pane::cut_off) {
            self.notice = Some(said);
        }
    }

    /// Talks to the server through `client` from now on: the window's requests, and the clipboard bridge's.
    pub(super) fn use_client(&mut self, client: Client, cx: &mut Context<Self>) {
        self.client = client;
        self.agent_cards.follow_client(&self.client);
        self.catch_up_lane.reset();
        self.catch_up_lane.prepare(&self.client);
        self.restart_clipboard(cx);
        self.look_at_build(cx);
        self.read_saved_recall(super::saved_recall::Why::Changed, cx);
        // The server may be a new one, or one that took over and kept only part of the AI settings: send them again.
        if let Some(config) = self.settings.config() {
            let settings = config.ai.to_json();
            let client = self.client.clone();
            cx.background_executor()
                .spawn(async move {
                    let _ = client.exchange(4, "ai_models_set", &settings);
                })
                .detach();
        }
    }

    /// The line that the server runs another build goes once a new connection shows it runs the installed one: the
    /// server was updated, here or from a terminal. A server that is still another build is named as it is now. The
    /// planted fault `build-line-stays` leaves the line as the window opened with it.
    fn look_at_build(&mut self, cx: &mut Context<Self>) {
        if self.build_notice.is_none() || self.kit.record().faults().is("build-line-stays") {
            return;
        }
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let looked = cx
                .background_executor()
                .spawn(async move { boltty_client::session::server_build(&client) })
                .await;
            let Some(now) = looked else { return };
            let _ = this.update(cx, |this, cx| {
                if this.build_notice == now {
                    return;
                }
                let Some(was) = std::mem::replace(&mut this.build_notice, now.clone()) else {
                    return;
                };
                let shown = this.notice.as_ref().is_some_and(|notice| notice.contains(&was));
                this.take_from_notice(&was);
                if shown && let Some(now) = now {
                    this.notice = Some(this.notice.take().map_or(now.clone(), |other| format!("{other}. {now}")));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A new connection to the same server (an update in place, a restart that kept the shells, a broken connection)
    /// names itself as the old one did, before the panes' lanes are forked from it: the same client, so the server
    /// keeps this window's view (its tab, focus and detached sessions), and the same window group. A group the server
    /// no longer has is claimed anew. The planted fault `window-reconnect-unnamed` reconnects with a bare hello.
    pub(super) fn name_as_before(&mut self, client: &Client) {
        if self.kit.record().faults().is("window-reconnect-unnamed") {
            return;
        }
        name_like(&self.client, client);
        if self.client.window().is_some() {
            self.windows.own = client.window();
        }
    }

    /// Gives every pane new connections to the same server, which kept its shells (an update in place, or a broken
    /// connection to a server that still runs): each pane's input, screen updates and agent link go through them.
    pub(super) fn relink_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.panes.keys().cloned().collect();
        self.relink(ids, window, cx);
    }

    /// Links again the panes whose connection is still the closed one of before a reconnect.
    fn relink_closed_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .panes
            .iter()
            .filter(|(_, (pane, _))| pane.read(cx).link_closed())
            .map(|(id, _)| id.clone())
            .collect();
        if !ids.is_empty() {
            self.relink(ids, window, cx);
        }
    }

    /// Gives panes `ids` new connections through the window's current one. Each pane's three connections (its update
    /// and screen lanes and its agent link) open together. The shown tab's panes come first: their connections open in
    /// one round and they take them, and tell the server their size, before this returns. The hidden panes open theirs
    /// a moment later ([`Self::relink_later`]). A pane whose links could not be opened keeps its closed connection,
    /// and the watch links it again later ([`Self::relink_closed_panes`]). The planted fault `relink-per-pane` links
    /// the panes one after another, each connection in turn, on the window's thread.
    fn relink(&mut self, ids: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        if self.kit.record().faults().is("relink-per-pane") {
            for id in ids {
                let watch_exit = self.exec_tab.as_deref() != Some(id.as_str());
                let Ok((link, updates)) = crate::link::Link::start(&client, id.clone(), watch_exit) else {
                    continue;
                };
                if let Some((pane, _)) = self.panes.get(&id) {
                    let client = client.clone();
                    pane.update(cx, |pane, cx| pane.reconnect(client, link, updates, window, cx));
                }
            }
            return;
        }
        let shown = self.shown_pane_ids();
        let (first, rest): (Vec<Wanted>, Vec<Wanted>) =
            ids.into_iter().map(|id| self.wanted(id)).partition(|(id, _)| shown.contains(id));
        for opened in open_links(first, &client) {
            self.take_links(opened, false, window, cx);
        }
        self.relink_later(rest, window, cx);
    }

    /// The panes of the tab the window shows.
    fn shown_pane_ids(&self) -> Vec<String> {
        self.workspace.groups.get(self.workspace.active).map(|group| group.layout.leaves()).unwrap_or_default()
    }

    /// A pane to link again, and whether its link reports its shell's exit (not for a window's `--exec` pane).
    fn wanted(&self, id: String) -> Wanted {
        let watch_exit = self.exec_tab.as_deref() != Some(id.as_str());
        (id, watch_exit)
    }

    /// A pane takes the connections opened for it; with `sized`, its size already went out through them.
    fn take_links(&mut self, opened: Opened, sized: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (id, started, agent) = opened;
        let (Ok((link, updates)), Some((pane, _))) = (started, self.panes.get(&id)) else {
            return;
        };
        let client = self.client.clone();
        pane.update(cx, |pane, cx| {
            pane.reconnect_linked(client, crate::pane::Relinked { link, updates, agent }, sized, window, cx);
        });
    }

    /// The hidden panes are linked again a moment after the shown ones ([`HIDDEN_RELINK_AFTER`]), their connections
    /// opened together in the background, and each takes them as they arrive: no one sees them, and their connections
    /// opened at once would keep the server from answering for the shown ones.
    fn relink_later(&mut self, rest: Vec<Wanted>, window: &mut Window, cx: &mut Context<Self>) {
        if rest.is_empty() {
            return;
        }
        let client = self.client.clone();
        let (opened, arrivals) = async_channel::unbounded();
        std::thread::spawn(move || {
            std::thread::sleep(HIDDEN_RELINK_AFTER);
            for links in open_links(rest, &client) {
                let _ = opened.send_blocking(links);
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(links) = arrivals.recv().await {
                if this.update_in(cx, |this, window, cx| this.take_links(links, false, window, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Moves the window onto a new server: its panes of the old one go, one new tab opens there (unless another
    /// window opened one first) and the notice says what happened.
    fn adopt_server(
        &mut self,
        client: Client,
        hello: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The new server knows its connections only by what they say: without a name this one would be shown the tabs
        // of every window.
        self.name_as_before(&client);
        // It counts its panes from the start again: one of the old server's must not stand in for the new pane of the
        // same name.
        self.panes.clear();
        self.use_client(client, cx);
        self.server.pid = hello_pid(hello);
        self.server.lost = false;
        self.agents_stopped = false;
        self.held_access = None;
        self.finished = None;
        let opened = self.first_tab_on_new_server(window, cx);
        let version = lifecycle::hello_version(hello);
        self.notice = Some(match opened {
            Ok(()) => format!("Session server reset (version {version}): the old server's shells and agents have ended."),
            Err(why) => format!("Session server reset (version {version}), but no tab opened: {why}"),
        });
        self.after_change(window, cx);
    }

    /// For a window whose last tab went and took the session server with it, with unsaved files still in its editors:
    /// joins the server that answers now, else starts one, and opens a shell in the folder of the lost one. A server
    /// another window started meanwhile keeps its shells.
    pub(super) fn shell_on_next_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.server.busy = true;
        let (socket, config, overrides) = (self.server.socket.clone(), self.config_file.clone(), self.overrides);
        cx.spawn_in(window, async move |this, cx| {
            let next = cx
                .background_executor()
                .spawn(async move {
                    match lifecycle::running(&socket)? {
                        Some(server) => {
                            let hello = server.client.exchange(3, "hello", &json!({})).map_err(|e| e.message)?;
                            Ok((server.client, hello))
                        }
                        None => lifecycle::start(&socket, config.as_deref(), overrides),
                    }
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.server.busy = false;
                match next {
                    Ok((client, hello)) => {
                        this.worktrees.spawn_cwd = this.last_folder.clone();
                        this.adopt_server(client, &hello, window, cx);
                        this.worktrees.spawn_cwd = None;
                    }
                    Err(why) => this.notice = Some(format!("starting the session server: {why}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// One new tab on a server without tabs, under the windows' startup lock, so two windows open one between them.
    fn first_tab_on_new_server(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let _guard = boltty_core::platform::StartupLock::acquire(&self.server.socket)
            .map_err(|e| format!("cannot lock window startup: {e}"))?;
        // This window's own tabs: another window may have opened one there already.
        let view = crate::request_log::exchange(&self.client, 3, "workspace_get", &json!({}))
            .map_err(|e| format!("listing the new server's tabs: {}", e.message))?;
        if view["groups"].as_array().is_none_or(Vec::is_empty) {
            let focused = self.focused_pane(window, cx);
            let (rows, cols) = self.pane_size(focused.as_deref(), cx);
            self.spawn_terminal(None, rows, cols)?;
        }
        Ok(())
    }

    /// Reset session server (`reset`) or Stop session server, from the palette or the app menu: both end the
    /// shells, so each asks first while the server holds panes. Without a server there is nothing to end, and it acts
    /// at once. The planted fault `palette-no-ask` never asks.
    pub(super) fn ask_server(
        &mut self,
        reset: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.asking() || self.server.busy {
            return;
        }
        let gone = self.server.lost || self.client.is_closed();
        if gone || self.kit.record().faults().palette_no_ask() {
            self.server_action(reset, window, cx);
            return;
        }
        let rows: Vec<String> = self.ending_shells().into_iter().map(|(row, _)| row).collect();
        self.server_ask = Some(ServerAsk {
            panes: rows.len(),
            kind: if reset { AskKind::Reset { rows } } else { AskKind::Stop { rows } },
            focus_wanted: true,
        });
        self.block_panes(true, cx);
        cx.notify();
    }

    /// A row for every shell that ends with the server, and whether it runs a command.
    fn ending_shells(&self) -> Vec<(String, bool)> {
        shell_rows(&self.client, self.kit.record().faults().is("question-counts-window"))
    }

    /// Keep it, Enter or Escape: the question goes and nothing changes.
    fn keep_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.server_ask.take().is_none() {
            return;
        }
        self.block_panes(false, cx);
        self.focus_active_pane(window, cx);
        cx.notify();
    }

    /// The question's second button: the restart or stop goes ahead.
    fn confirm_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.server_ask.take() else {
            return;
        };
        self.block_panes(false, cx);
        match ask.kind {
            AskKind::Reset { .. } => self.server_action(true, window, cx),
            AskKind::Stop { .. } => self.server_action(false, window, cx),
            AskKind::Update { .. } => self.end_shells_and_update(window, cx),
            AskKind::StopRemote { .. } => self.stop_remote_server(cx),
        }
    }

    /// Stop server on HOST, from the palette or the app menu of a remote window: asks first, with Keep running
    /// holding the keyboard (the approved mockup's warning).
    pub(super) fn ask_stop_remote(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(host) = self.remote_host().map(str::to_owned) else {
            return;
        };
        if self.asking() || self.link_down() {
            return;
        }
        let judged = self.ending_shells();
        let shells = judged.len();
        let running = judged.iter().filter(|(_, running)| *running).count();
        let rows: Vec<String> = judged.into_iter().map(|(row, _)| row).collect();
        let ends = if shells == 1 { "1 shell ends".to_owned() } else { format!("{shells} shells end") };
        let title = if running > 0 {
            format!("Stop the server on {host}? {ends} ({running} with a running command)")
        } else {
            format!("Stop the server on {host}? {ends}")
        };
        self.server_ask = Some(ServerAsk {
            kind: AskKind::StopRemote { host, title, rows },
            panes: shells,
            focus_wanted: true,
        });
        self.block_panes(true, cx);
        cx.notify();
    }

    /// The warning's Stop server: the host's server ends with its shells, and the window with it.
    fn stop_remote_server(&mut self, cx: &mut Context<Self>) {
        match self.client.exchange(3, "server_stop", &json!({})) {
            Ok(_) => self.disconnect(cx),
            Err(error) => {
                self.notice = Some(format!("stopping the server: {}", error.message));
                cx.notify();
            }
        }
    }

    /// Restart session server, from the palette or the app menu: the server hands its shells over to the installed
    /// build in its own process (the handover of an update), so nothing ends and nothing asks; the line under the
    /// window says the version and how many shells kept running, or why the handover was refused, which changes
    /// nothing. A stopped server is started.
    pub(super) fn restart_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The planted fault `palette-restart-resets` makes Restart what Reset is: it asks, then ends the shells.
        if self.kit.record().faults().is("palette-restart-resets") {
            self.ask_server(true, window, cx);
            return;
        }
        if self.asking() || self.server.busy {
            return;
        }
        self.server.busy = true;
        self.notice = Some("Restarting the session server\u{2026}".to_owned());
        cx.notify();
        let (socket, name, config) =
            (self.server.socket.clone(), self.instance.name.clone(), self.config_file.clone());
        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let restarted = boltty_client::servers::restart_at(&socket, &name, Default::default(), config.as_deref())?;
                    let back = lifecycle::running(&socket).map_err(|why| vec![why])?;
                    Ok::<_, Vec<String>>((restarted, back.map(|server| server.client)))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.server.busy = false;
                match outcome {
                    Ok((restarted, Some(client))) => {
                        if let Ok(hello) = client.exchange(3, "hello", &json!({})) {
                            this.server.pid = hello_pid(&hello);
                        }
                        this.server.lost = false;
                        this.name_as_before(&client);
                        this.use_client(client, cx);
                        this.relink_panes(window, cx);
                        if restarted.started {
                            let _ = this.first_tab_on_new_server(window, cx);
                            this.after_change(window, cx);
                        }
                        this.notice = Some(restarted.line());
                    }
                    Ok((restarted, None)) => this.notice = Some(restarted.line()),
                    Err(lines) => this.notice = Some(lines.join(" ")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Update the session server, from the palette or the app menu: the server moves to the installed build and keeps
    /// its shells, or says why not; with `keep_shells_on_upgrade` off it says how many would end, and the window asks.
    /// An older server that would lose commands `boltty-cli run` started is not updated while there are any.
    pub(super) fn update_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking() || self.server.busy {
            return;
        }
        if self.server.lost || self.client.is_closed() {
            self.notice = Some(lifecycle::NONE_RUNNING.to_owned());
            cx.notify();
            return;
        }
        self.server.busy = true;
        self.notice = Some("Checking that the installed Boltty can take over your shells\u{2026}".to_owned());
        cx.notify();
        let (client, socket, pid) = (self.client.clone(), self.server.socket.clone(), self.server.pid);
        let window_only = self.kit.record().faults().is("question-counts-window");
        let command = format!("{} update-server", boltty_client::servers::cli_for(&self.instance.name));
        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    match boltty_client::runs::lost_by_update(&socket) {
                        Ok(None) => {}
                        Ok(Some(reason)) => {
                            return Updated::Failed(format!("{reason} {}", boltty_client::runs::go_ahead(&command)));
                        }
                        Err(why) => return Updated::Failed(why),
                    }
                    let image = client.exchange(3, "hello", &json!({})).map(|hello| hello["image"].clone()).unwrap_or_default();
                    match client.exchange(3, "update_server", &json!({})) {
                        Ok(_) => Updated::Kept(wait_back(&socket, pid, &image)),
                        Err(error) if error.code == "update_refused" && error.message.starts_with("This update ends ") => {
                            Updated::Ask(
                                error.message.trim_end_matches('.').to_owned(),
                                shell_rows(&client, window_only).into_iter().map(|(row, _)| row).collect(),
                            )
                        }
                        Err(error) => Updated::Failed(error.message),
                    }
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.server.busy = false;
                match outcome {
                    Updated::Kept(Ok((client, hello, panes))) => {
                        this.name_as_before(&client);
                        this.use_client(client, cx);
                        this.relink_panes(window, cx);
                        this.server.pid = hello_pid(&hello);
                        let shells = if panes == 1 { "1 shell".to_owned() } else { format!("{panes} shells") };
                        this.notice = Some(format!(
                            "The session server runs {}. {shells} kept running.",
                            lifecycle::hello_version(&hello)
                        ));
                    }
                    Updated::Kept(Err(why)) | Updated::Failed(why) => this.notice = Some(why),
                    Updated::Ask(title, rows) => {
                        this.notice = None;
                        this.server_ask = Some(ServerAsk {
                            kind: AskKind::Update { title, rows },
                            panes: 0,
                            focus_wanted: true,
                        });
                        this.block_panes(true, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the settings have Restore layout on now (on while they cannot be read, as its default).
    fn restore_layout_on(&self) -> bool {
        self.settings.config().is_none_or(|config| config.restore_layout)
    }

    /// The warning's End shells and update: the server ends every pane and starts the installed build afresh in its
    /// own process; the window comes back on it, with the saved layout when `restore_layout` is on.
    fn end_shells_and_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.server.busy = true;
        self.notice = Some("Updating the session server\u{2026}".to_owned());
        cx.notify();
        let (client, socket, pid) = (self.client.clone(), self.server.socket.clone(), self.server.pid);
        // The new build restores the saved tabs itself before it takes connections (boltty-state's `restore`).
        let restore = self.restore_layout_on();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let image = client.exchange(3, "hello", &json!({})).map(|hello| hello["image"].clone()).unwrap_or_default();
                    client
                        .exchange(3, "update_server", &json!({"end_shells": true}))
                        .map_err(|error| error.message)?;
                    let (client, hello, _) = wait_back(&socket, pid, &image)?;
                    let restored = restore;
                    Ok::<_, String>((client, hello, restored))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.server.busy = false;
                match outcome {
                    Ok((client, hello, restored)) => {
                        this.use_client(client, cx);
                        this.server.pid = hello_pid(&hello);
                        this.server.lost = false;
                        this.agents_stopped = false;
                        this.held_access = None;
                        this.finished = None;
                        let version = lifecycle::hello_version(&hello);
                        let tabs = this.client.tab_ids().map_or(0, |tabs| tabs.len());
                        this.notice = Some(if restored && tabs > 0 {
                            let came = if tabs == 1 { "1 tab came".to_owned() } else { format!("{tabs} tabs came") };
                            format!("The session server runs {version}. {came} back with new shells.")
                        } else {
                            let _ = this.first_tab_on_new_server(window, cx);
                            format!("The session server runs {version}. Its shells were ended.")
                        });
                        this.after_change(window, cx);
                    }
                    Err(why) => this.notice = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stops the server (when one runs) and, for a reset, starts a new one and moves the window onto it.
    fn server_action(&mut self, restart: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.server.busy = true;
        self.notice = Some(
            if restart {
                "Resetting the session server\u{2026}"
            } else {
                "Stopping the session server\u{2026}"
            }
            .to_owned(),
        );
        cx.notify();
        let socket = self.server.socket.clone();
        let config = self.config_file.clone();
        let overrides = self.overrides;
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let running = lifecycle::running(&socket)?;
                    let stopped = running.is_some();
                    if !restart {
                        if let Some(server) = running {
                            lifecycle::stop(server, &socket)?;
                        }
                        return Ok((stopped, None));
                    }
                    let started = match running {
                        Some(server) => lifecycle::restart(server, &socket, config.as_deref(), overrides)?,
                        None => lifecycle::start(&socket, config.as_deref(), overrides)?,
                    };
                    Ok::<_, String>((stopped, Some(started)))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.server.busy = false;
                match result {
                    Ok((_, Some((client, hello)))) => this.adopt_server(client, &hello, window, cx),
                    Ok((stopped, None)) => {
                        this.server.lost = true;
                        this.notice = Some(
                            if stopped {
                                STOPPED_TEXT
                            } else {
                                lifecycle::NONE_RUNNING
                            }
                            .to_owned(),
                        );
                    }
                    Err(why) => {
                        let what = if restart { "resetting" } else { "stopping" };
                        this.notice = Some(format!("{what} the session server: {why}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A key while the question shows. True when it was taken: nothing but the question's own keys reaches anything.
    pub(super) fn server_ask_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.server_ask.is_none() {
            return false;
        }
        let chord = chord_of(&event.keystroke);
        let plain = chord.filter(|chord| !chord.mods.ctrl && !chord.mods.alt);
        match plain.map(|chord| chord.key) {
            Some(Key::Escape) => {
                self.keep_server(window, cx);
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
            // The keyboard is not on a button: Enter still keeps.
            Some(Key::Enter) => {
                self.keep_server(window, cx);
                true
            }
            _ => true,
        }
    }

    /// Before a frame: gives the keyboard to Keep it once the question's first frame has made it.
    pub(super) fn server_ask_frame(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(ask) = self.server_ask.as_mut().filter(|ask| ask.focus_wanted) else {
            return;
        };
        ask.focus_wanted = false;
        // Stop server on HOST's warning has Disconnect first in its group, so Keep running is the second; the planted
        // fault `stop-default-stop` gives the keyboard to Stop server instead.
        let place = match ask.kind {
            AskKind::StopRemote { .. } if self.kit.record().faults().is("stop-default-stop") => 2,
            AskKind::StopRemote { .. } => 1,
            _ => 0,
        };
        cx.defer_in(window, move |this, window, cx| {
            this.kit.focus_in_group(SCREEN, GROUP, place, window, cx);
        });
    }

    /// The question's card over the window, drawn and recorded as the close question is (landmark close-question).
    pub(super) fn server_card(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ask = self.server_ask.as_ref()?;
        let record = self.kit.record();
        let colors = &self.colors;
        let (title, text, rows): (String, String, Vec<String>) = match &ask.kind {
            AskKind::Reset { rows } => ("Reset the session server?".to_owned(), ends_text(ask.panes), rows.clone()),
            AskKind::Stop { rows } => ("Stop the session server?".to_owned(), ends_text(ask.panes), rows.clone()),
            AskKind::Update { title, rows } => {
                let back = if self.restore_layout_on() { BACK_ON } else { BACK_OFF };
                (title.clone(), back.to_owned(), rows.clone())
            }
            AskKind::StopRemote { title, rows, .. } => (
                title.clone(),
                "To only leave, disconnect: everything keeps running.".to_owned(),
                rows.clone(),
            ),
        };
        let update = matches!(ask.kind, AskKind::Update { .. } | AskKind::StopRemote { .. });
        let keep = {
            let entity = cx.entity();
            Control::new(Kind::Button, ASK_IDS, if update { "Keep running" } else { "Keep it" })
                .group(GROUP)
                .primary()
                .on_click(move |window, cx| {
                    entity.update(cx, |this, cx| this.keep_server(window, cx));
                })
        };
        let confirm = {
            let entity = cx.entity();
            let label = match &ask.kind {
                AskKind::Reset { .. } => "Reset server".to_owned(),
                AskKind::Stop { .. } => "Stop server".to_owned(),
                AskKind::Update { .. } => "End shells and update".to_owned(),
                AskKind::StopRemote { host, .. } => format!("Stop server on {host}"),
            };
            Control::new(Kind::Button, ASK_IDS + 1, label)
                .group(GROUP)
                .on_click(move |window, cx| {
                    entity.update(cx, |this, cx| this.confirm_server(window, cx));
                })
        };
        // Stop server on HOST offers to only leave, at the card's left, first of the question's buttons.
        let disconnect = matches!(ask.kind, AskKind::StopRemote { .. }).then(|| {
            let entity = cx.entity();
            let control = Control::new(Kind::Button, ASK_IDS + 2, "Disconnect").group(GROUP).on_click(move |_, cx| {
                entity.update(cx, |this, cx| this.disconnect(cx));
            });
            self.kit.build(SCREEN, control, window, cx)
        });
        let card = crate::popover::keeps_mouse(div())
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .p(px(t::SPACE_16))
            .w(px(CARD_WIDTH))
            .max_w_full()
            .bg(paint(colors.card, 1.0))
            .border_1()
            .border_color(paint(colors.border, 1.0))
            .rounded_surface(record, "close-question", t::RADIUS_LARGE)
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .text_color(paint(colors.foreground, 1.0))
            .child(
                div()
                    .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                    .text_size(px(t::TEXT_TITLE))
                    .child(title.clone()),
            )
            .children(rows.iter().take(ROWS_DRAWN).map(|row| div().child(row.clone())))
            .children((rows.len() > ROWS_DRAWN).then(|| {
                div()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(format!("and {} more", rows.len() - ROWS_DRAWN))
            }))
            .child(
                div()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(text.clone()),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(t::SPACE_8))
                    .pt(px(t::SPACE_4))
                    .children(disconnect)
                    .child(div().flex_1())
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
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(card)
                .into_any_element(),
        )
    }
}
