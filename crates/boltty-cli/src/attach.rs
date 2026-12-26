//! `boltty-cli attach [NAME] [-d]`: a session in the terminal this runs in, outside Boltty or over SSH, as tmux's
//! attach does it. It is a client of the session server like a window, with an id of its own, so the server keeps its
//! own current session and counts it for the pane's size.
//!
//! It draws one pane at a time, from the masked snapshot a window gets, with a status line; splits stay in the window
//! and are reached through the picker or the prefix's keys. Keys go to the pane as typed, except the prefix (or the
//! detach key when the prefix is `none`). Only the client's own drawing reaches the terminal (see `draw`). Every way
//! out puts the terminal back as it was and says why in one last line (see `term`).
//!
//! Inside one of the server's panes it does not nest: it switches that pane's window to the session, as
//! `boltty-cli switch NAME` does there.
//!
//! When the server is replaced by a new build (an update), the client comes back to the same pane by itself.
//!
//! `boltty-cli connect HOST SESSION` without a display runs the same client against HOST's session server, over the
//! lanes of one ssh connection ([`run_remote`]).

mod copy;
mod draw;
mod keys;
mod term;

use std::{
    path::{Path, PathBuf},
    process::ExitCode,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use boltty_api::Client;
use boltty_client::{
    faults::Faults,
    lanes::{Lanes, plain},
    remote,
};
use boltty_core::{
    CoreError, MODE_BRACKETED_PASTE, MODE_FOCUS, MODE_MOUSE_CLICK, MODE_MOUSE_DRAG, MODE_MOUSE_MOTION, MODE_MOUSE_REPORT,
    MODE_MOUSE_SGR, MODE_MOUSE_UTF8, TerminalSnapshot, Workspace,
};
use boltty_state::{
    attach::{AttachSettings, PrefixKeys, SplitPane, StatusLine},
    config::Config,
    copy_mode::{self, CopyMode, KeySet, Outcome},
};
use serde_json::{Value, json};

use crate::sessions::{Arguments, Problem, failed, finish, usage, words_and_rest};
use draw::Look;
use keys::{Action, Choice, Keys};
use term::{Way, Writer};

/// How often the client looks at the workspace (detached, ended, renamed) and for copies to pass on.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// The longest one wait for a pane's change lasts.
const WAIT_MS: u64 = 500;
/// How long the client tries to get back to a server that is being replaced.
const BACK_WAIT: Duration = Duration::from_secs(5);
/// The pause between two tries.
const BACK_STEP: Duration = Duration::from_millis(20);

/// Runs `boltty-cli attach` with the arguments after it.
pub fn run(args: &[String]) -> ExitCode {
    finish(run_inner(args))
}

fn run_inner(args: &[String]) -> Result<ExitCode, Problem> {
    let mut parsed = Arguments::parse(args, &["-d"], &[], None)?;
    words_and_rest(&mut parsed);
    if parsed.words.len() > 1 {
        return Err(usage("attach takes one session name"));
    }
    let name = parsed.words.first().cloned();
    let socket = parsed.socket()?;
    let faults = Faults::from_environment();
    let client = match crate::sessions::connect(&socket, false) {
        Err(Problem::InPane(socket)) => return in_pane(name, &socket, faults),
        Err(problem) => return Err(problem),
        Ok(None) => {
            return Err(failed(match &name {
                Some(name) => format!("no session named {name}"),
                None => "no sessions: no session server runs".into(),
            }));
        }
        Ok(Some(client)) => client,
    };
    // The session is looked up before anything about this terminal is asked: a wrong name is the answer first.
    let chosen = match &name {
        Some(name) => Some(crate::sessions::find(&client, name)?),
        None => None,
    };
    start(client, chosen, parsed.flag("-d"), Place::Here(socket), faults)
}

/// The steps after the session is found, the same for this computer's server and for a host's: the terminal
/// check, this computer's config file (the keys are this terminal's), the client's name, `-d`, the wait lane, and the
/// client itself.
fn start(
    client: Client,
    chosen: Option<String>,
    detach_others: bool,
    place: Place,
    faults: Faults,
) -> Result<ExitCode, Problem> {
    if !term::is_terminal() {
        return Err(usage("attach needs a terminal for its input and output"));
    }
    let config = Config::load_strict(None).map_err(|error| failed(format!("the config file: {error}")))?;
    let id = format!("attach-{}", std::process::id());
    client.name_client(&id).map_err(|e| failed(crate::sessions::said(&e)))?;
    if let Some(chosen) = &chosen
        && detach_others
    {
        client
            .exchange(3, "session_detach_others", &json!({"tab_id": chosen}))
            .map_err(|e| failed(crate::sessions::said(&e)))?;
    }
    let (mut remote, home) = match place {
        Place::Here(socket) => (None, Home::of(&client, socket, &id)),
        Place::There(remote) => (Some(remote), None),
    };
    let lane = match &mut remote {
        // The planted fault `connect-attach-second-ssh`: the wait lane comes over a second ssh.
        Some(remote) if faults.is("connect-attach-second-ssh") => {
            let (lanes, lane) = remote::connect(&remote.host, &[])
                .map_err(|error| failed(crate::connect::failed_text(&remote.host, error)))?;
            remote.lanes.push(lanes);
            lane
        }
        _ => client.fork_owner().map_err(|e| failed(format!("cannot reach the session server: {e}")))?,
    };
    let mut app = App::new(client, lane, config.attach, faults, remote);
    app.copy_keys = config.copy_keys;
    app.home = home;
    if !term::entered() {
        term::enter(faults.is("attach-no-restore"))
            .map_err(|e| failed(format!("cannot set up the terminal: {e}")))?;
    }
    Ok(app.run(chosen))
}

/// Where the session server is.
enum Place {
    /// This computer, at this socket.
    Here(PathBuf),
    /// Another one. Its connection is kept open while attached.
    There(Remote),
}

/// This computer's session server, as the client needs it to come back after the server was replaced.
#[derive(Clone)]
struct Home {
    socket: PathBuf,
    /// The client's id, which its connections name themselves with.
    client: String,
    /// The server's process, which an update keeps, and its image, which an update changes.
    pid: u32,
    image: Value,
}

impl Home {
    /// The server `client` is connected to; None when it does not say its process.
    fn of(client: &Client, socket: PathBuf, id: &str) -> Option<Self> {
        let hello = client.exchange(3, "hello", &json!({})).ok()?;
        let pid = u32::try_from(hello["server_pid"].as_u64()?).ok()?;
        Some(Self { socket, client: id.to_owned(), pid, image: hello["image"].clone() })
    }

    /// Connects to the new build once it answers in the same process: the client's connection, its wait lane and the
    /// new image. Err(true) while that can still come, Err(false) when it cannot: the process ended, its socket is
    /// gone, or another server is there, whose sessions are not these. `any` plants `attach-retry-any-server`, which
    /// takes whichever server answers.
    fn connect(&self, any: bool) -> Result<(Client, Client, Value), bool> {
        if any {
            let client = Client::connect_owner(&self.socket).map_err(|_| true)?;
            let lane = client.fork_owner().map_err(|_| true)?;
            return Ok((client, lane, Value::Null));
        }
        if !boltty_core::platform::process_running(self.pid) || !self.socket.exists() {
            return Err(false);
        }
        let client = Client::connect_owner(&self.socket).map_err(|_| true)?;
        let hello = client.exchange(3, "hello", &json!({})).map_err(|_| true)?;
        if hello["server_pid"].as_u64() != Some(u64::from(self.pid)) {
            return Err(false);
        }
        // The old image answers until the moment it is replaced.
        if hello["image"] == self.image {
            return Err(true);
        }
        // An update that ended the shells keeps the process too, but this pane's program is gone.
        if hello["shells_ended"] == true {
            return Err(false);
        }
        client.name_client(&self.client).map_err(|_| true)?;
        let lane = client.fork_owner().map_err(|_| true)?;
        Ok((client, lane, hello["image"].clone()))
    }
}

/// HOST's session server, reached over ssh: the name as typed (the status line and the last line show it) and the
/// lanes the client's connections run on, which end, with this client's ssh, when it leaves.
struct Remote {
    host: String,
    lanes: Vec<std::sync::Arc<Lanes>>,
}

/// `boltty-cli connect HOST SESSION` without a display: session `name` on `host`'s session server, in this terminal.
/// ssh connects before the terminal is touched, so its own questions (a passphrase, a host key) are asked as usual.
pub fn run_remote(host: &str, name: &str) -> ExitCode {
    let faults = Faults::from_environment();
    // The planted fault `connect-attach-local`: this computer's server instead of the host's.
    if faults.is("connect-attach-local") {
        return run(&["--".to_owned(), name.to_owned()]);
    }
    let code = finish(run_remote_inner(host, name, faults));
    // A refusal after the planted fault `connect-attach-raw-first` set the terminal up still puts it back.
    if term::entered() {
        term::restore_after(Way::Left, "");
    }
    code
}

fn run_remote_inner(host: &str, name: &str, faults: Faults) -> Result<ExitCode, Problem> {
    // The planted fault `connect-attach-raw-first`: the terminal is set up before ssh asks anything.
    if faults.is("connect-attach-raw-first") && term::is_terminal() {
        term::enter(faults.is("attach-no-restore")).map_err(|e| failed(format!("cannot set up the terminal: {e}")))?;
    }
    let (lanes, client) =
        remote::connect(host, &[]).map_err(|error| failed(crate::connect::failed_text(host, error)))?;
    let hello = client.exchange(3, "hello", &json!({})).map_err(|e| failed(crate::sessions::said(&e)))?;
    if let remote::Fit::TooNew { title, text } = remote::fit(host, &hello, boltty_client::BUILD_VERSION) {
        return Err(failed(format!("{title}: {text}")));
    }
    // The text client needs a view of its own on the server (2.1.0); the planted fault `connect-attach-old-server`
    // attaches to an older one anyway.
    if hello["client_view"] != true && !faults.is("connect-attach-old-server") {
        let version = plain(hello["build"]["version"].as_str().unwrap_or("unknown").as_bytes());
        return Err(failed(format!(
            "{host} runs boltty-server {version}; attaching from a terminal needs 2.1.0 there"
        )));
    }
    let chosen = match client.exchange(3, "session_get", &json!({"name": name})) {
        Ok(reply) => reply["tab_id"].as_str().map(str::to_owned).ok_or_else(|| failed("the server sent no id"))?,
        Err(error) if error.code == "not_found" => return Err(failed(format!("no session named {name} on {host}"))),
        Err(error) => return Err(failed(crate::sessions::said(&error))),
    };
    let remote = Remote { host: host.to_owned(), lanes: vec![lanes] };
    start(client, Some(chosen), false, Place::There(remote), faults)
}

/// Inside one of the server's panes: the pane's window switches to the session instead.
fn in_pane(name: Option<String>, socket: &Path, faults: Faults) -> Result<ExitCode, Problem> {
    // The planted fault `attach-nests` tries to start a client here, which the server refuses.
    if faults.is("attach-nests") {
        return Err(failed("cannot attach: the session server refuses owner rights inside its own panes"));
    }
    let name = name.ok_or_else(|| usage("from inside a pane, attach needs a session name: it switches this pane's window"))?;
    crate::sessions_pane::run("switch", &["--".to_owned(), name], socket)
}

/// What the area under the status line shows.
enum Mode {
    Pane,
    /// The picker: every session (`only` None) or one session's panes; `first` when it opened before any pane
    /// showed, so closing it leaves.
    Picker { only: Option<usize>, pick: usize, first: bool },
    Keys,
    /// Copy mode over the shown pane (the state is `App::copy`).
    Copy,
}

/// One row of the picker: a session (by a pane of it) or one of its panes.
struct PickRow {
    session: String,
    pane: Option<String>,
    text: String,
}

/// Something the wait lane saw.
enum Wake {
    Changed,
    Lost,
}

/// Why the client leaves.
struct Leave {
    way: Way,
    line: String,
    code: ExitCode,
    /// The connection to this computer's server was lost: it may be coming back as a new build.
    lost: bool,
}

struct App {
    client: Client,
    /// The second connection, which the wait lane takes.
    lane: Option<Client>,
    settings: AttachSettings,
    faults: Faults,
    keys: Keys,
    writer: Writer,
    host: String,
    /// HOST's connection when attached over ssh.
    remote: Option<Remote>,
    /// This computer's server, to come back to; None over ssh.
    home: Option<Home>,
    /// Typing the server did not take, oldest first, with when: sent again if the server comes back.
    unsent: Vec<(Instant, Action)>,
    /// The terminal's size, rows and columns.
    size: (usize, usize),
    mode: Mode,
    /// The pane shown, shared with the wait lane.
    pane: Arc<Mutex<Option<String>>>,
    /// The session's panes as last seen, so a closed pane's session is still found.
    members: Vec<String>,
    session_name: String,
    snapshot: Option<TerminalSnapshot>,
    /// The pane changed since the last snapshot.
    dirty: bool,
    /// Something only the client draws changed (the prefix, a mode).
    redraw: bool,
    fetched: Instant,
    looked: Instant,
    drew_once: bool,
    /// What the wait lane saw.
    wake: Option<mpsc::Receiver<Wake>>,
    /// Copy mode's keys (`copy_keys`), and its state while it is open.
    copy_keys: KeySet,
    copy: Option<(CopyMode, copy::Rows)>,
}

impl App {
    fn new(client: Client, lane: Client, settings: AttachSettings, faults: Faults, remote: Option<Remote>) -> Self {
        let mut writer = Writer::default();
        writer.keep_all = faults.is("attach-queues-frames");
        term::KEYS_LEFT.store(faults.is("attach-keys-left"), std::sync::atomic::Ordering::Release);
        draw::PASS_TEXT.store(faults.is("attach-passes-output"), std::sync::atomic::Ordering::Relaxed);
        Self {
            client,
            lane: Some(lane),
            settings,
            faults,
            keys: Keys::new(settings, faults.is("attach-prefix-sends"), faults.is("attach-detach-key-always"), faults.is("attach-prefix-plain")),
            writer,
            host: remote.as_ref().map_or_else(term::host_name, |remote| remote.host.clone()),
            remote,
            home: None,
            unsent: Vec::new(),
            size: term::size(),
            mode: Mode::Pane,
            pane: Arc::new(Mutex::new(None)),
            members: Vec::new(),
            session_name: String::new(),
            snapshot: None,
            dirty: true,
            redraw: true,
            fetched: Instant::now(),
            looked: Instant::now(),
            drew_once: false,
            wake: None,
            copy_keys: KeySet::Vi,
            copy: None,
        }
    }

    /// The rows the pane area has, and how many rows down it starts.
    fn area(&self) -> (usize, usize) {
        let rows = self.size.0.saturating_sub(1).max(1);
        let offset = if self.settings.status_line == StatusLine::Top { 1 } else { 0 };
        (rows, offset)
    }

    fn shown_pane(&self) -> Option<String> {
        self.pane.lock().unwrap().clone()
    }

    fn run(&mut self, chosen: Option<String>) -> ExitCode {
        let leave = self.attach(chosen).err().unwrap_or_else(|| self.serve());
        self.writer.finish();
        term::restore_after(leave.way, &leave.line);
        self.client.disconnect();
        leave.code
    }

    /// Starts on session `chosen` (or the picker of every session when none was named).
    fn attach(&mut self, chosen: Option<String>) -> Result<(), Leave> {
        let (tx, rx) = mpsc::sync_channel(1);
        self.start_waiting(tx);
        self.wake = Some(rx);
        match chosen {
            Some(session) => {
                let workspace = self.show_session(&session)?;
                let index = group_of(&workspace, &session).ok_or_else(|| self.ended())?;
                let panes = workspace.groups[index].layout.leaves();
                if self.settings.split_pane == SplitPane::Picker && panes.len() > 1 {
                    self.mode = Mode::Picker { only: Some(index), pick: 0, first: true };
                    *self.pane.lock().unwrap() = None;
                }
            }
            None => self.mode = Mode::Picker { only: None, pick: 0, first: true },
        }
        Ok(())
    }

    /// Makes session `session` (a pane of it) this client's current one and shows its focused pane.
    fn show_session(&mut self, session: &str) -> Result<Workspace, Leave> {
        let value = self.client.exchange(3, "session_show", &json!({"tab_id": session})).map_err(|e| self.lost(&e))?;
        let workspace = self.client.workspace_from(value).map_err(|e| self.lost(&e))?;
        let index = group_of(&workspace, session).ok_or_else(|| self.ended())?;
        let group = &workspace.groups[index];
        self.members = group.layout.leaves();
        self.session_name = group.name.clone().unwrap_or_else(|| format!("({session})"));
        self.show_pane(group.focus.clone())?;
        Ok(workspace)
    }

    /// Shows pane `pane` at this terminal's size.
    fn show_pane(&mut self, pane: String) -> Result<(), Leave> {
        *self.pane.lock().unwrap() = Some(pane.clone());
        self.mode = Mode::Pane;
        self.snapshot = None;
        self.dirty = true;
        self.redraw = true;
        self.writer.forget();
        self.send_size()
    }

    fn send_size(&mut self) -> Result<(), Leave> {
        let Some(pane) = self.shown_pane() else { return Ok(()) };
        let (rows, _) = self.area();
        match self.client.resize(&pane, rows.min(1000), self.size.1.clamp(1, 1000)) {
            Err(error) if error.code == "transport_error" => Err(self.lost(&error)),
            _ => Ok(()),
        }
    }

    /// The wait lane: waits for the shown pane's changes and tells the loop; reports a lost server.
    fn start_waiting(&mut self, tx: mpsc::SyncSender<Wake>) {
        let Some(mut lane) = self.lane.take() else { return };
        let client = self.client.clone();
        let pane = self.pane.clone();
        thread::spawn(move || {
            let mut seen: Option<(String, u64)> = None;
            // When the lane opened: one lost again at once is not replaced for ever.
            let mut lane_since = Instant::now();
            loop {
                let Some(current) = pane.lock().unwrap().clone() else {
                    thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let after = seen.as_ref().filter(|(p, _)| *p == current).map_or(0, |(_, g)| *g);
                match lane.exchange(3, "window_changes", &json!({"after": after, "timeout_ms": WAIT_MS, "tab_id": current})) {
                    Ok(reply) => {
                        seen = Some((current, reply["revision"].as_u64().unwrap_or(0)));
                        if reply["changed"] == true && tx.try_send(Wake::Changed).is_err() {
                            // A wake is already waiting: the loop fetches the newest state anyway.
                        }
                    }
                    // Only this connection is gone while the client's own still works: a new one takes its place.
                    Err(error) if error.code == "transport_error" => match client.fork_owner() {
                        Ok(fresh) if lane_since.elapsed() >= Duration::from_secs(1) && !client.is_closed() => {
                            lane = fresh;
                            lane_since = Instant::now();
                        }
                        _ => {
                            let _ = tx.send(Wake::Lost);
                            return;
                        }
                    },
                    Err(_) => thread::sleep(Duration::from_millis(100)),
                }
            }
        });
    }

    fn serve(&mut self) -> Leave {
        loop {
            let mut step = self.turn();
            // The server may be replaced again while the client is still coming back.
            while let Err(leave) = step {
                if let Err(leave) = self.reconnect(leave) {
                    return leave;
                }
                step = self.resume();
            }
        }
    }

    /// After `leave`: when the server was lost, waits for its new build and connects to it. Err when the client leaves
    /// after all.
    fn reconnect(&mut self, leave: Leave) -> Result<(), Leave> {
        if !leave.lost || self.faults.is("attach-no-retry") {
            return Err(leave);
        }
        self.client.disconnect();
        let Some(home) = self.home.clone() else { return Err(leave) };
        // On a thread of its own: a server that takes the connection and does not answer must not hold up a signal.
        let (tx, tries) = mpsc::channel();
        let any = self.faults.is("attach-retry-any-server");
        let deadline = Instant::now() + BACK_WAIT;
        thread::spawn(move || {
            loop {
                match home.connect(any) {
                    Err(true) if Instant::now() < deadline => thread::sleep(BACK_STEP),
                    outcome => {
                        let _ = tx.send(outcome.ok());
                        return;
                    }
                }
            }
        });
        let (client, lane, image) = loop {
            self.signalled()?;
            match tries.recv_timeout(BACK_STEP) {
                Ok(Some(back)) => break back,
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                _ => return Err(leave),
            }
        };
        if let Some(home) = &mut self.home {
            home.image = image;
        }
        self.client = client;
        self.lane = Some(lane);
        let (tx, rx) = mpsc::sync_channel(1);
        self.start_waiting(tx);
        self.wake = Some(rx);
        Ok(())
    }

    /// Goes on with the same pane on the new build, and sends what was typed meanwhile.
    fn resume(&mut self) -> Result<(), Leave> {
        // The new build knows nothing of this client's view. The next look finds a session that ended.
        if let Some(session) = self.shown_pane().or_else(|| self.members.first().cloned()) {
            match self.client.exchange(3, "session_show", &json!({"tab_id": session})) {
                Err(error) if error.code == "transport_error" => return Err(self.lost(&error)),
                _ => {}
            }
        }
        self.send_size()?;
        self.dirty = true;
        self.redraw = true;
        let unsent = std::mem::take(&mut self.unsent);
        let fresh = unsent.into_iter().filter(|(at, _)| at.elapsed() < BACK_WAIT * 2).map(|(_, action)| action);
        let mut fresh: Vec<Action> = fresh.collect();
        if self.faults.is("attach-retry-keys-twice") {
            fresh.extend(fresh.clone());
        }
        self.act_all(fresh)
    }

    /// Carries `actions` out in order. When the server is lost on the way, those not done are kept for its return.
    fn act_all(&mut self, actions: Vec<Action>) -> Result<(), Leave> {
        let mut actions = actions.into_iter();
        while let Some(action) = actions.next() {
            if let Err(leave) = self.act(action) {
                if leave.lost {
                    let now = Instant::now();
                    self.unsent.extend(actions.map(|action| (now, action)));
                }
                return Err(leave);
            }
        }
        Ok(())
    }

    /// Err with the last line once a signal asked the client to end.
    fn signalled(&self) -> Result<(), Leave> {
        let name = match term::SIGNALLED.load(std::sync::atomic::Ordering::Acquire) {
            0 => return Ok(()),
            libc::SIGHUP => "SIGHUP",
            libc::SIGINT => "SIGINT",
            libc::SIGQUIT => "SIGQUIT",
            _ => "SIGTERM",
        };
        Err(Leave {
            way: Way::Failed,
            line: format!("[detached from {}: {name}]", self.session_label()),
            code: ExitCode::SUCCESS,
            lost: false,
        })
    }

    /// One turn of the loop: signals, the terminal's size, keys, the pane's changes, the workspace, the writer.
    fn turn(&mut self) -> Result<(), Leave> {
        self.signalled()?;
        if term::RESIZED.swap(false, std::sync::atomic::Ordering::AcqRel) {
            self.size = term::size();
            self.writer.forget();
            self.redraw = true;
            self.send_size()?;
        }
        let wait = if self.writer.busy() { 10 } else { 50 };
        match term::read_input(wait) {
            Ok(bytes) if !bytes.is_empty() => self.typed(&bytes)?,
            Ok(_) => {}
            Err(_) => {
                return Err(Leave { way: Way::Failed, line: String::new(), code: ExitCode::FAILURE, lost: false });
            }
        }
        while let Some(wake) = self.wake.as_ref().and_then(|rx| rx.try_recv().ok()) {
            match wake {
                Wake::Changed => self.dirty = true,
                Wake::Lost => return Err(self.lost_line()),
            }
        }
        if self.looked.elapsed() >= LOOK_EVERY {
            self.looked = Instant::now();
            self.look()?;
        }
        let may_fetch = !self.writer.busy() || self.writer.keep_all || self.fetched.elapsed() >= LOOK_EVERY;
        if self.dirty && may_fetch && matches!(self.mode, Mode::Pane) {
            self.fetch()?;
        }
        if self.dirty && may_fetch && matches!(self.mode, Mode::Copy) {
            self.copy_refresh()?;
        }
        let (flags, other) = self.keyboard();
        self.writer.keyboard(flags, other);
        if self.redraw {
            self.redraw = false;
            self.draw()?;
        }
        if self.writer.flush().is_err() {
            return Err(Leave { way: Way::Failed, line: String::new(), code: ExitCode::FAILURE, lost: false });
        }
        if self.drew_once && !self.writer.busy() && self.faults.is("attach-crash") {
            panic!("planted fault attach-crash");
        }
        Ok(())
    }

    /// The keyboard mode the terminal should have now: the one the shown pane's program asked for, and none on the
    /// client's own screens, which read plain keys. Planted faults: `attach-keys-never` asks for none ever,
    /// `attach-keys-always` for flags 1 all the time.
    fn keyboard(&self) -> (u8, u8) {
        if self.faults.is("attach-keys-never") {
            return (0, 0);
        }
        if self.faults.is("attach-keys-always") {
            return (1, 0);
        }
        let shown = self.snapshot.as_ref().filter(|_| matches!(self.mode, Mode::Pane));
        shown.and_then(|snapshot| snapshot.keyboard).map_or((0, 0), |asked| (asked.kitty, asked.modify_other_keys))
    }

    fn fetch(&mut self) -> Result<(), Leave> {
        let Some(pane) = self.shown_pane() else { return Ok(()) };
        self.dirty = false;
        self.fetched = Instant::now();
        match self.client.snapshot(&pane) {
            Ok(snapshot) => {
                self.snapshot = Some(snapshot);
                self.redraw = true;
                Ok(())
            }
            Err(error) if error.code == "transport_error" => Err(self.lost(&error)),
            // The pane closed: the next look finds the session's other pane, or its end.
            Err(_) => {
                self.look()?;
                Ok(())
            }
        }
    }

    /// Looks at the workspace: the session ended, was detached from this client, lost the shown pane or was
    /// renamed; and passes copies on.
    fn look(&mut self) -> Result<(), Leave> {
        // No session chosen yet (the picker of every session).
        if self.members.is_empty() {
            return Ok(());
        }
        let workspace = self.client.workspace_get().map_err(|e| self.lost(&e))?;
        let index = self.members.iter().find_map(|pane| group_of(&workspace, pane)).ok_or_else(|| self.ended())?;
        let group = &workspace.groups[index];
        if let Some(view) = self.client.session_view()
            && view.detached.iter().any(|pane| group.layout.contains(pane))
        {
            return Err(Leave {
                way: Way::Left,
                line: format!("[detached from {}: another client attached with -d]", self.session_label()),
                code: ExitCode::SUCCESS,
                lost: false,
            });
        }
        let name = group.name.clone().unwrap_or_else(|| format!("({})", group.focus));
        if name != self.session_name {
            self.session_name = name;
            self.redraw = true;
        }
        self.members = group.layout.leaves();
        let focus = group.focus.clone();
        if let Some(pane) = self.shown_pane()
            && !self.members.contains(&pane)
        {
            self.show_pane(focus)?;
        }
        self.pass_copies()
    }

    /// Passes a program's copies on to the terminal when the server says to (`attach_forward_clipboard`); never a
    /// request to read the clipboard.
    fn pass_copies(&mut self) -> Result<(), Leave> {
        let Some(pane) = self.shown_pane() else { return Ok(()) };
        let on = self
            .client
            .exchange(3, "pane_commands_state", &json!({}))
            .map_err(|e| self.lost(&e))?["forward_clipboard"]
            == true;
        let write = on || self.faults.is("attach-clipboard-always");
        let read = self.faults.is("attach-forwards-read");
        if !write && !read {
            return Ok(());
        }
        for _ in 0..8 {
            let reply = match self.client.exchange(3, "clipboard_events", &json!({"tab_id": pane, "write": write, "read": read})) {
                Ok(reply) => reply,
                Err(error) if error.code == "transport_error" => return Err(self.lost(&error)),
                Err(_) => return Ok(()),
            };
            let Some(event) = reply["events"].as_array().and_then(|events| events.first()).cloned() else {
                return Ok(());
            };
            match event["kind"].as_str() {
                Some("write") => {
                    // The data is base64 already; anything else in it would not be base64, so it is refused.
                    let data = event["data"].as_str().unwrap_or_default();
                    if data.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')) {
                        self.writer.keep(format!("\x1b]52;c;{data}\x07").into_bytes());
                    }
                }
                Some("read") => self.writer.keep(b"\x1b]52;c;?\x07".to_vec()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Keys typed into the terminal.
    fn typed(&mut self, bytes: &[u8]) -> Result<(), Leave> {
        match self.mode {
            Mode::Keys => {
                // Letting go of the key that opened it does not close it.
                if keys::plain(bytes).is_empty() {
                    return Ok(());
                }
                self.mode = Mode::Pane;
                self.writer.forget();
                self.redraw = true;
                Ok(())
            }
            Mode::Picker { .. } => {
                if self.faults.is("attach-picker-types")
                    && let Some(pane) = self.shown_pane()
                {
                    let _ = self.client.input(&pane, bytes);
                }
                for choice in keys::choices(&keys::plain(bytes)) {
                    self.picked(choice)?;
                    if !matches!(self.mode, Mode::Picker { .. }) {
                        break;
                    }
                }
                Ok(())
            }
            Mode::Pane => {
                let actions = self.keys.feed(bytes);
                self.act_all(actions)
            }
            Mode::Copy => self.copy_typed(bytes),
        }
    }

    /// Copy mode opens on the shown pane, its view where the pane's screen is.
    fn copy_open(&mut self) -> Result<(), Leave> {
        let Some(pane) = self.shown_pane() else { return Ok(()) };
        let screen_rows = self.snapshot.as_ref().map_or(self.area().0, |s| s.rows);
        let mut rows = match copy::Rows::open(&self.client, &pane, screen_rows) {
            Ok(rows) => rows,
            Err(error) if error.code == "transport_error" => return Err(self.lost(&error)),
            // The pane closed: the next look finds the session's other pane, or its end.
            Err(_) => return Ok(()),
        };
        // The planted fault `copy-scrolls-shared-view` moves the view every client of the pane shares.
        if self.faults.is("copy-scrolls-shared-view") {
            let _ = self.client.scroll(&pane, 1);
        }
        let scrolled = self.snapshot.as_ref().map_or(0, |s| s.display_offset) as u64;
        let top = rows.next().saturating_sub(screen_rows as u64 + scrolled);
        let cursor = rows.cursor();
        let faults = copy_mode::Faults {
            vi_excludes_cursor: self.faults.is("copy-vi-excludes-cursor"),
            wrap_newline: self.faults.is("copy-wrap-newline"),
            follows_output: self.faults.is("copy-follows-output"),
        };
        let area_rows = self.area().0;
        let mode = CopyMode::open(self.copy_keys, faults, cursor, top, area_rows, &mut copy::Source {
            rows: &mut rows,
            client: &self.client,
        });
        self.copy = Some((mode, rows));
        self.mode = Mode::Copy;
        self.writer.forget();
        self.redraw = true;
        Ok(())
    }

    /// Copy mode closes and the pane shows again.
    fn copy_close(&mut self) {
        self.copy = None;
        self.mode = Mode::Pane;
        self.writer.forget();
        self.dirty = true;
        self.redraw = true;
    }

    /// The pane changed while copy mode shows: its rows are read again; the view stays on its lines.
    fn copy_refresh(&mut self) -> Result<(), Leave> {
        self.dirty = false;
        self.fetched = Instant::now();
        let Some((mode, rows)) = &mut self.copy else { return Ok(()) };
        match rows.refresh(&self.client, mode.top, mode.rows) {
            Ok(()) => {}
            Err(error) if error.code == "transport_error" => return Err(self.lost(&error)),
            Err(_) => {
                self.copy_close();
                return Ok(());
            }
        }
        mode.update(&mut copy::Source { rows, client: &self.client });
        self.redraw = true;
        Ok(())
    }

    /// Keys in copy mode: the table first; a key it does not take may be the prefix (or, without one, the detach
    /// key). Nothing reaches the pane.
    fn copy_typed(&mut self, bytes: &[u8]) -> Result<(), Leave> {
        if self.faults.is("copy-keys-reach-pane")
            && let Some(pane) = self.shown_pane()
        {
            let _ = self.client.input(&pane, bytes);
        }
        let keys = copy::keys(&keys::plain(bytes));
        for (at, (key, raw)) in keys.iter().enumerate() {
            let (key, raw) = (*key, raw.as_slice());
            // The keys after one that left copy mode are the pane's again.
            let rest = || keys[at + 1..].iter().flat_map(|(_, raw)| raw.clone()).collect::<Vec<u8>>();
            if self.keys.prefixed() {
                for action in self.keys.feed(raw) {
                    match action {
                        Action::Send(_) | Action::CopyMode => {}
                        action => self.act(action)?,
                    }
                }
                if !matches!(self.mode, Mode::Copy) {
                    return self.typed(&rest());
                }
                self.redraw = true;
                continue;
            }
            let Some((mode, rows)) = &mut self.copy else { return Ok(()) };
            let outcome = mode.key(key, &mut copy::Source { rows, client: &self.client });
            if let Some(error) = rows.lost.take() {
                return Err(self.lost(&error));
            }
            match outcome {
                Outcome::Stay => {}
                Outcome::Leave => {
                    self.copy_close();
                    return self.typed(&rest());
                }
                Outcome::Copy(text) => {
                    self.writer.keep(copy::clipboard(&text));
                    self.copy_close();
                    return self.typed(&rest());
                }
                Outcome::Unknown => {
                    for action in self.keys.feed(raw) {
                        match action {
                            Action::Prefixed | Action::Detach => self.act(action)?,
                            _ => {}
                        }
                    }
                }
            }
            self.redraw = true;
        }
        Ok(())
    }

    fn act(&mut self, action: Action) -> Result<(), Leave> {
        match action {
            Action::Send(bytes) => {
                let Some(pane) = self.shown_pane() else { return Ok(()) };
                let modes = self.snapshot.as_ref().map_or(0, |s| s.modes);
                let typed = Action::Send(bytes.clone());
                let bytes = if modes & MODE_MOUSE_REPORT != 0 {
                    let (rows, offset) = self.area();
                    keys::mouse_to_pane(&bytes, offset, rows)
                } else {
                    bytes
                };
                for chunk in bytes.chunks(60_000) {
                    let Err(error) = self.client.input(&pane, chunk) else { continue };
                    // A server about to be replaced has already given its terminals up and takes no input, so a
                    // refusal is kept as well; without a new build soon after, it is forgotten.
                    self.unsent.retain(|(at, _)| at.elapsed() < BACK_WAIT * 2);
                    self.unsent.push((Instant::now(), typed));
                    return if error.code == "transport_error" { Err(self.lost(&error)) } else { Ok(()) };
                }
                self.unsent.clear();
                Ok(())
            }
            Action::Prefixed | Action::Nothing => {
                self.redraw = true;
                Ok(())
            }
            Action::Detach => Err(Leave {
                way: Way::Left,
                line: format!("[detached from {}]", self.session_label()),
                code: ExitCode::SUCCESS,
                lost: false,
            }),
            Action::Picker => {
                self.mode = Mode::Picker { only: None, pick: 0, first: false };
                self.writer.forget();
                self.redraw = true;
                Ok(())
            }
            Action::NextPane | Action::PreviousPane => {
                let Some(pane) = self.shown_pane() else { return Ok(()) };
                let count = self.members.len();
                let at = self.members.iter().position(|p| *p == pane).unwrap_or(0);
                if count > 1 {
                    let next = if action == Action::NextPane { (at + 1) % count } else { (at + count - 1) % count };
                    let next = self.members[next].clone();
                    self.show_pane(next)?;
                } else {
                    self.redraw = true;
                }
                Ok(())
            }
            Action::Keys => {
                self.mode = Mode::Keys;
                self.writer.forget();
                self.redraw = true;
                Ok(())
            }
            Action::CopyMode => self.copy_open(),
        }
    }

    /// A key in the picker.
    fn picked(&mut self, choice: Choice) -> Result<(), Leave> {
        let Mode::Picker { only, pick, first } = self.mode else { return Ok(()) };
        let rows = self.pick_rows(only)?;
        match choice {
            Choice::Up => self.mode = Mode::Picker { only, pick: pick.saturating_sub(1), first },
            Choice::Down => self.mode = Mode::Picker { only, pick: (pick + 1).min(rows.len().saturating_sub(1)), first },
            Choice::Enter => {
                let Some(row) = rows.get(pick) else { return Ok(()) };
                let pane = row.pane.clone();
                self.show_session(&row.session.clone())?;
                if let Some(pane) = pane {
                    self.show_pane(pane)?;
                }
            }
            Choice::Close if first => {
                let line = if self.members.is_empty() { String::new() } else { format!("[detached from {}]", self.session_label()) };
                return Err(Leave { way: Way::Left, line, code: ExitCode::SUCCESS, lost: false });
            }
            Choice::Close => {
                self.mode = Mode::Pane;
                self.writer.forget();
            }
            Choice::Other => {}
        }
        self.redraw = true;
        Ok(())
    }

    /// The picker's rows: each session the server lists, with its panes when it has several; or one session's panes.
    fn pick_rows(&self, only: Option<usize>) -> Result<Vec<PickRow>, Leave> {
        let listed = self.client.exchange(3, "session_list", &json!({})).map_err(|e| self.lost(&e))?;
        let workspace = self.client.workspace_get().map_err(|e| self.lost(&e))?;
        let view = self.client.session_view();
        let mut rows = Vec::new();
        for session in listed["sessions"].as_array().into_iter().flatten() {
            let id = session["tab_id"].as_str().unwrap_or_default().to_owned();
            let Some(index) = group_of(&workspace, &id) else { continue };
            if only.is_some_and(|only| only != index) {
                continue;
            }
            let panes = workspace.groups[index].layout.leaves();
            let label = match session["name"].as_str() {
                Some(name) => name.to_owned(),
                None => format!("({id}) {}", session["title"].as_str().unwrap_or_default()),
            };
            let count = if panes.len() == 1 { "1 pane ".to_owned() } else { format!("{} panes", panes.len()) };
            let others = view.as_ref().and_then(|v| v.clients.get(index)).copied().unwrap_or(0);
            let note = if others > 0 { "shown elsewhere" } else { "" };
            let (label, used) = draw::text(&label, 17);
            let text = format!("{label}{}{count}   {note}", " ".repeat(18 - used)).trim_end().to_owned();
            rows.push(PickRow { session: id.clone(), pane: None, text });
            if panes.len() > 1 {
                for (n, pane) in panes.iter().enumerate() {
                    let info = self.client.exchange(3, "terminal_info", &json!({"tab_id": pane})).unwrap_or_default();
                    let program = info["program"].as_str().unwrap_or_default();
                    let cwd = info["cwd"].as_str().unwrap_or_default();
                    let cwd = std::env::var("HOME")
                        .ok()
                        .filter(|home| !home.is_empty() && cwd.starts_with(home.as_str()))
                        .map_or_else(|| cwd.to_owned(), |home| format!("~{}", &cwd[home.len()..]));
                    let text = format!("   {}  {program}  {cwd}", n + 1).trim_end().to_owned();
                    rows.push(PickRow { session: id.clone(), pane: Some(pane.clone()), text });
                }
            }
        }
        Ok(rows)
    }

    fn session_label(&self) -> String {
        draw::text(&self.session_name, 200).0
    }

    /// Draws the whole screen as it should be; the writer sends only rows that differ.
    fn draw(&mut self) -> Result<(), Leave> {
        let (area_rows, offset) = self.area();
        let width = self.size.1;
        let pass = self.faults.is("attach-passes-output");
        let mut flags = Vec::new();
        if matches!(self.mode, Mode::Copy) {
            flags.push("COPY");
        }
        if self.keys.prefixed() {
            flags.push("PREFIX");
        }
        let (area, middle): (Vec<Vec<u8>>, String) = match self.mode {
            Mode::Pane => {
                let middle = self.pane_middle(area_rows, width);
                match &self.snapshot {
                    Some(snapshot) => (draw::pane(snapshot, area_rows, width, pass), middle),
                    None => (draw::lines(&[], area_rows, width), middle),
                }
            }
            Mode::Picker { only, pick, first } => {
                let rows = self.pick_rows(only)?;
                let title = match only {
                    Some(_) => format!("{}: choose a pane", self.session_label()),
                    None => "Sessions and panes".to_owned(),
                };
                let mut lines = vec![(Look::Dim, title), (Look::Plain, String::new())];
                for (i, row) in rows.iter().enumerate() {
                    lines.push((if i == pick { Look::Chosen } else { Look::Plain }, row.text.clone()));
                }
                lines.push((Look::Plain, String::new()));
                let leave = if first && only.is_some() { "detach" } else { "close" };
                lines.push((Look::Dim, format!("↑ ↓ or j k move · Enter attach · q or Esc {leave}")));
                let middle = match only {
                    Some(index) if first => {
                        let count = self.client.workspace_get().ok().and_then(|w| w.groups.get(index).map(|g| g.layout.leaves().len()));
                        format!("{} panes: choose one", count.unwrap_or(0))
                    }
                    _ => "choose with ↑ ↓".to_owned(),
                };
                (draw::lines(&lines, area_rows, width), middle)
            }
            Mode::Keys => (draw::lines(&self.keys_screen(), area_rows, width), String::new()),
            Mode::Copy => {
                let Some((mode, rows)) = &mut self.copy else { return Ok(()) };
                mode.resize(area_rows);
                let view = copy::view(mode, &mut copy::Source { rows, client: &self.client }, area_rows, width);
                let middle = if self.keys.prefixed() {
                    match self.settings.prefix_keys {
                        PrefixKeys::Tmux => "d detach · s sessions · ? keys".to_owned(),
                        PrefixKeys::Minimal => "d detach · s sessions".to_owned(),
                    }
                } else if let Some(prompt) = mode.prompt_text() {
                    prompt
                } else if let Some(message) = &mode.message {
                    message.clone()
                } else {
                    format!("{} · {}", mode.mode_name(), mode.place_text())
                };
                if let Some(error) = rows.lost.take() {
                    return Err(self.lost(&error));
                }
                (view, middle)
            }
        };
        let status = draw::status(&self.session_name, &flags, &middle, &self.host, width);
        let mut rows = vec![Vec::new(); area_rows + 1];
        let status_row = if offset == 1 { 0 } else { area_rows };
        rows[status_row] = status;
        for (i, row) in area.into_iter().enumerate() {
            rows[i + offset] = row;
        }
        let rows: Vec<Vec<u8>> = rows
            .into_iter()
            .enumerate()
            .map(|(i, row)| [format!("\x1b[{};1H", i + 1).into_bytes(), row].concat())
            .collect();
        let tail = self.tail(area_rows, offset);
        self.writer.frame(rows, tail);
        self.drew_once = true;
        Ok(())
    }

    /// The status line's middle while a pane shows.
    fn pane_middle(&self, area_rows: usize, width: usize) -> String {
        if self.keys.prefixed() {
            return match self.settings.prefix_keys {
                PrefixKeys::Tmux => "d detach · s sessions · ? keys".to_owned(),
                PrefixKeys::Minimal => "d detach · s sessions".to_owned(),
            };
        }
        if let Some(snapshot) = &self.snapshot
            && (snapshot.cols > width || snapshot.rows > area_rows)
        {
            return format!("pane {} × {}, set by the window: top left shown", snapshot.cols, snapshot.rows);
        }
        let pane = self.shown_pane();
        if self.members.len() > 1 {
            let at = self.members.iter().position(|p| Some(p) == pane.as_ref()).map_or(0, |i| i + 1);
            return format!("pane {at} of {}", self.members.len());
        }
        String::new()
    }

    /// The keys screen (the prefix, then `?`).
    fn keys_screen(&self) -> Vec<(Look, String)> {
        let prefix = self.settings.prefix.map_or_else(|| "none".to_owned(), |chord| chord.label());
        let line = |keys: &str, what: &str| (Look::Plain, format!("  {keys:<13}{what}"));
        vec![
            (Look::Dim, format!("After {prefix}")),
            (Look::Plain, String::new()),
            line(&prefix, &format!("send {prefix} to the program")),
            line("d", "detach"),
            line("s", "sessions and panes"),
            line("[", "copy mode"),
            line("o  ← → ↑ ↓", "the session's other panes"),
            line("?", "these keys"),
            (Look::Plain, String::new()),
            (Look::Dim, "Any key closes this.".to_owned()),
        ]
    }

    /// After a frame's rows: the terminal's modes as the pane asks for them, and the cursor.
    fn tail(&self, area_rows: usize, offset: usize) -> Vec<u8> {
        let pane_shows = matches!(self.mode, Mode::Pane);
        let snapshot = self.snapshot.as_ref().filter(|_| pane_shows);
        let modes = snapshot.map_or(0, |s| s.modes);
        let set = |on: bool, mode: u32| format!("\x1b[?{mode}{}", if on { 'h' } else { 'l' });
        let mut out = String::new();
        out.push_str(&set(snapshot.is_some_and(|s| s.app_cursor), 1));
        out.push_str(&set(modes & MODE_BRACKETED_PASTE != 0, 2004));
        out.push_str(&set(modes & MODE_MOUSE_CLICK != 0, 1000));
        out.push_str(&set(modes & MODE_MOUSE_DRAG != 0, 1002));
        out.push_str(&set(modes & MODE_MOUSE_MOTION != 0, 1003));
        out.push_str(&set(modes & MODE_MOUSE_SGR != 0, 1006));
        out.push_str(&set(modes & MODE_MOUSE_UTF8 != 0, 1005));
        out.push_str(&set(modes & MODE_FOCUS != 0, 1004));
        if let Some((mode, _)) = self.copy.as_ref().filter(|_| matches!(self.mode, Mode::Copy)) {
            // Copy mode's cursor is the terminal's own, a block on its cell.
            let row = mode.cursor.line.saturating_sub(mode.top) as usize;
            if mode.cursor.line >= mode.top && row < area_rows && mode.cursor.col < self.size.1 {
                out.push_str(&format!("\x1b[2 q\x1b[{};{}H\x1b[?25h", row + offset + 1, mode.cursor.col + 1));
            } else {
                out.push_str("\x1b[?25l");
            }
            return out.into_bytes();
        }
        match snapshot.and_then(|s| s.cursor.map(|c| (c, s.cursor_shape))) {
            Some(((row, col), shape)) if row < area_rows && col < self.size.1 => {
                let shape = match shape {
                    boltty_core::CURSOR_UNDERLINE => 4,
                    boltty_core::CURSOR_BAR => 6,
                    _ => 2,
                };
                out.push_str(&format!("\x1b[{shape} q\x1b[{};{}H\x1b[?25h", row + offset + 1, col + 1));
            }
            _ => out.push_str("\x1b[?25l"),
        }
        out.into_bytes()
    }

    fn lost(&self, error: &CoreError) -> Leave {
        if error.code == "transport_error" {
            return self.lost_line();
        }
        Leave {
            way: Way::Failed,
            line: format!("[{}]", crate::sessions::said(error)),
            code: ExitCode::FAILURE,
            lost: false,
        }
    }

    fn lost_line(&self) -> Leave {
        let line = match &self.remote {
            Some(remote) => {
                // The planted fault `connect-attach-lost-stays`: a lost link is not acted on; the client waits on.
                if self.faults.is("connect-attach-lost-stays") {
                    loop {
                        thread::sleep(Duration::from_secs(1));
                    }
                }
                format!("[lost the connection to {}]", remote.host)
            }
            None => "[lost the session server]".into(),
        };
        Leave { way: Way::Failed, line, code: ExitCode::FAILURE, lost: self.remote.is_none() }
    }

    fn ended(&self) -> Leave {
        Leave {
            way: Way::Left,
            line: format!("[session {} ended]", self.session_label()),
            code: ExitCode::SUCCESS,
            lost: false,
        }
    }
}

/// The index of the workspace group holding pane `pane`.
fn group_of(workspace: &Workspace, pane: &str) -> Option<usize> {
    workspace.groups.iter().position(|group| group.layout.contains(pane))
}
