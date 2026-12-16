//! A window for a host's session server, reached over ssh (`boltty --connect HOST`, connect_view.rs).
//!
//! The host shows wherever the window says where it is: a chip in the title bar, a line above the side tabs and the
//! two ends of the status bar. What reads this computer's disk (Files, Changes, worktrees, the editor, opening
//! `path:line`) is off with its reason, and so are Ask and the help panel. Closing the window or Disconnect leaves
//! everything running on the host, with no question; Stop server on HOST asks first (server_control.rs).
//!
//! A lost link is said at once in a banner over the panes, which stay readable but dimmed; what is typed while it is
//! down goes nowhere and is not kept. The window then tries again quietly, with an ssh that never asks (BatchMode),
//! 1, 2, 4 and 8 s apart and then every 30 s; when ssh needs an answer to sign in, the banner says so and Reconnect
//! (which may ask, in the connect view's dialogs) is the way back. Back on the same server the panes carry on with
//! their screens and history; a server started anew in the meantime means the old shells ended, and the banner says
//! so.
//!
//! Record: the line `{"record": "remote-host", "host", "state"}` whenever the link's state changes (connected or
//! offline); landmarks host-chip {text}, host-line {host, state}, host-status {host, state}, link-banner {text} with
//! its buttons in group "link-banner", input-refused {text}, and pane-area {dimmed} per pane.

use std::{
    process::{Command as Process, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use boltty_api::{Client, lanes::Lanes};
use boltty_client::remote::{self, ConnectError};
use boltty_state::{command_palette::Command, keys::Action};
use gpui::{
    AnyElement, AppContext, Context, Entity, IntoElement, KeyDownEvent, ParentElement, Styled,
    Task, Window, div, px,
};
use serde_json::json;

use super::{MainWindow, SCREEN};
use crate::{
    connect_view::ConnectView,
    control_look::paint,
    controls::{Control, Group, Kind, Kit},
    icons::Icon,
    tokens as t,
};

/// The host a window was connected to and the ssh connection that carries its lanes.
pub struct Remote {
    pub host: String,
    pub lanes: Arc<Lanes>,
    /// What the host's older server lacks, as the banner says it, if it lacks something.
    pub older: Option<String>,
}

/// The quiet retries' pauses, from the loss and then from one try to the next: 1, 2, 4, 8, then every 30 s.
const RETRY_PAUSES: [u64; 5] = [1, 2, 4, 8, 30];
/// Added to each pause, so a try never comes before its pause is over, however the loss was timed.
const PAUSE_MARGIN: Duration = Duration::from_millis(150);
/// How often the window looks at its link.
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// The banner's buttons, one group for the arrow keys.
const BANNER: Group = Group::horizontal("link-banner");
const BANNER_IDS: u32 = 9750;
/// The panes' opacity while the link is down: the approved mockup's .45.
pub(super) const DIMMED_OPACITY: f32 = 0.45;
/// Why a tool that reads this computer's disk is off.
pub(super) const NOT_REMOTE: &str = "Not for a remote host yet";
const ASK_OFF: &str = "Ask is not in remote windows yet.";
const HELP_OFF: &str = "The help panel is not in remote windows yet.";

/// The state of the link.
enum State {
    Up,
    /// Lost: when the next quiet try starts, how many have run, whether one runs now, and whether ssh said it needs
    /// an answer (no quiet try can then succeed).
    Down {
        next: Instant,
        tries: usize,
        trying: bool,
        needs_answer: bool,
    },
}

/// What the banner over the panes says.
enum Banner {
    Lost,
    /// Back on the same server, which holds this many shells.
    Back(usize),
    /// Back on a new server: this many shells from before ended.
    Restarted(usize),
    /// The host's server is older and lacks something: the sentence.
    Older(String),
}

/// What a remote window keeps about its link.
pub(super) struct RemoteLink {
    host: String,
    lanes: Arc<Lanes>,
    state: State,
    banner: Option<Banner>,
    /// The server's pid, from its hello, to tell the same server from a new one after a loss.
    pid: Option<u32>,
    /// Panes the window showed when the link went down: the shells that ended if the server is a new one.
    shells_before: usize,
    /// The panes show the old server's screens: dimmed until "Show what runs now".
    stale: bool,
    /// The reconnect dialog over the window (Reconnect).
    reconnect: Option<Entity<ConnectView>>,
    /// The state the record's last `remote-host` line said.
    said: std::cell::Cell<Option<&'static str>>,
    /// Keys kept while the link was down (only under the planted fault `keys-kept-while-down`).
    kept: String,
    _watch: Option<Task<()>>,
}

impl RemoteLink {
    pub(super) fn new(remote: Remote, client: &Client) -> Self {
        let pid = client
            .exchange(3, "hello", &json!({}))
            .ok()
            .and_then(|hello| hello["server_pid"].as_u64())
            .and_then(|pid| u32::try_from(pid).ok());
        Self {
            host: remote.host,
            lanes: remote.lanes,
            state: State::Up,
            banner: remote.older.map(Banner::Older),
            pid,
            shells_before: 0,
            stale: false,
            reconnect: None,
            said: std::cell::Cell::new(None),
            kept: String::new(),
            _watch: None,
        }
    }
}

/// The windows this one started, for the control record's file of each (`<record>.<n>`).
static STARTED: AtomicU32 = AtomicU32::new(0);

/// Starts this program again as a window of its own: for `host` when given, else for this computer, with the same
/// settings file. Each one started writes its control record next to this window's, numbered.
pub(super) fn start_window(
    host: Option<&str>,
    config: Option<&std::path::Path>,
) -> Result<(), String> {
    let program =
        std::env::current_exe().map_err(|e| format!("finding Boltty's own program: {e}"))?;
    let mut command = Process::new(program);
    if let Some(host) = host {
        command.arg("--connect").arg(host);
    }
    if let Some(config) = config {
        command.arg("--config").arg(config);
    }
    // A frame trace is one window's own new file: a window started from here keeps none.
    command.env_remove("BOLTTY_FRAME_TRACE");
    if let Some(record) = std::env::var_os("BOLTTY_CONTROL_RECORD").filter(|path| !path.is_empty())
    {
        let n = STARTED.fetch_add(1, Ordering::Relaxed) + 1;
        let mut numbered = record;
        numbered.push(format!(".{n}"));
        command.env("BOLTTY_CONTROL_RECORD", numbered);
    }
    let mut child = command
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("starting a new window: {e}"))?;
    // Reaped when it ends, so it never lingers as a zombie of this window.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

impl MainWindow {
    /// The host of a remote window.
    pub(super) fn remote_host(&self) -> Option<&str> {
        self.remote.as_ref().map(|link| link.host.as_str())
    }

    /// Whether the window may read this computer's disk for what it shows: not in a remote window.
    pub(super) fn reads_local_disk(&self) -> bool {
        let faults = self.kit.record().faults();
        self.remote.is_none() || faults.is("local-reads") || faults.is("files-on-remote")
    }

    /// Whether the link is down now.
    pub(super) fn link_down(&self) -> bool {
        self.remote
            .as_ref()
            .is_some_and(|link| matches!(link.state, State::Down { .. }))
    }

    /// Whether the panes are drawn dimmed: while the link is down, and after a new server until its panes show. The
    /// planted fault `back-not-undimmed` keeps them dimmed once the same server is back.
    pub(super) fn panes_dimmed(&self) -> bool {
        let faults = self.kit.record().faults();
        self.remote.as_ref().is_some_and(|link| {
            (matches!(link.state, State::Down { .. }) && !faults.is("lost-not-dimmed"))
                || link.stale
                || (matches!(link.banner, Some(Banner::Back(_))) && faults.is("back-not-undimmed"))
        })
    }

    /// The planted fault `keys-kept-while-down`: what is typed while the link is down is kept, to be sent to the
    /// pane once the link is back. True when the key was kept.
    pub(super) fn keep_key_while_down(&mut self, event: &KeyDownEvent) -> bool {
        if !self.link_down() || !self.kit.record().faults().is("keys-kept-while-down") {
            return false;
        }
        let Some(link) = self.remote.as_mut() else {
            return false;
        };
        match (event.keystroke.key.as_str(), &event.keystroke.key_char) {
            ("enter", _) => link.kept.push('\r'),
            (_, Some(text)) => link.kept.push_str(text),
            _ => return false,
        }
        true
    }

    /// Why a palette command is greyed in a remote window, if it is.
    pub(super) fn remote_refusal(&self, command: &Command) -> Option<&'static str> {
        self.remote.as_ref()?;
        match command {
            Command::Action(Action::ToggleAsk) => Some(ASK_OFF),
            Command::Action(Action::ToggleHelp) => Some(HELP_OFF),
            // The planted `helpwin-remote-opens` offers the help window in a remote window.
            Command::OpenHelpWindow if !self.kit.record().faults().is("helpwin-remote-opens") => Some(HELP_OFF),
            Command::Action(Action::OpenFile) => Some(NOT_REMOTE),
            _ => None,
        }
    }

    /// Why a shortcut does nothing in a remote window, if it does nothing there.
    pub(super) fn remote_refuses_action(&self, action: Action) -> Option<&'static str> {
        self.remote_refusal(&Command::Action(action))
    }

    /// Opens a window for this computer's session server.
    pub(super) fn open_local_window(&mut self) {
        if let Err(why) = start_window(None, self.config_file.as_deref()) {
            self.notice = Some(why);
        }
    }

    /// Opens a window for `host` (the host picker's Enter): a new window, this one stays as it is (the planted fault
    /// `connect-in-place` closes it).
    pub(super) fn open_remote_window(&mut self, host: &str, cx: &mut Context<Self>) {
        match start_window(Some(host), self.config_file.as_deref()) {
            Ok(()) if self.kit.record().faults().is("connect-in-place") => cx.quit(),
            Ok(()) => {}
            Err(why) => {
                self.notice = Some(why);
                cx.notify();
            }
        }
    }

    /// Whether the reconnect dialog is open over the window: the keys are its own.
    pub(super) fn reconnecting(&self) -> bool {
        self.remote
            .as_ref()
            .is_some_and(|link| link.reconnect.is_some())
    }

    /// Disconnect from HOST, and a remote window's close: the window ends, everything on the host runs on.
    pub(super) fn disconnect(&mut self, cx: &mut Context<Self>) {
        if self.kit.record().faults().is("disconnect-stops-server") {
            let _ = self.client.exchange(3, "server_stop", &json!({}));
        }
        self.client.disconnect();
        cx.quit();
    }

    /// Starts watching a remote window's link (see the module's comment).
    pub(super) fn watch_remote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let task = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                let Ok(attempt) =
                    this.update_in(cx, |this, window, cx| this.look_at_link(window, cx))
                else {
                    return;
                };
                if let Some(host) = attempt {
                    let result = cx
                        .background_executor()
                        .spawn(async move { remote::connect_quiet(&host) })
                        .await;
                    let _ = this
                        .update_in(cx, |this, window, cx| this.quiet_result(result, window, cx));
                }
            }
        });
        if let Some(link) = self.remote.as_mut() {
            link._watch = Some(task);
        }
    }

    /// One look: a link that went down is said at once; a quiet try is due when its pause is over. Gives the host
    /// when a try is to run now.
    fn look_at_link(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        let faults = self.kit.record().faults();
        let closed = self.client.is_closed();
        let shells = self.panes.len();
        let link = self.remote.as_mut()?;
        match &mut link.state {
            State::Up if closed => {
                link.state = State::Down {
                    next: Instant::now() + Duration::from_secs(RETRY_PAUSES[0]) + PAUSE_MARGIN,
                    tries: 0,
                    trying: false,
                    needs_answer: false,
                };
                link.shells_before = shells;
                link.banner = Some(Banner::Lost);
                self.block_panes(true, cx);
                cx.notify();
                None
            }
            State::Up => None,
            State::Down {
                next,
                tries,
                trying,
                needs_answer,
            } => {
                // The banner counts down.
                cx.notify();
                if *trying || link.reconnect.is_some() {
                    return None;
                }
                let now = Instant::now();
                if *needs_answer || now < *next {
                    return None;
                }
                *trying = true;
                *tries += 1;
                let pause = if faults.is("retry-every-second") {
                    1
                } else {
                    RETRY_PAUSES[(*tries).min(RETRY_PAUSES.len() - 1)]
                };
                *next = now + Duration::from_secs(pause) + PAUSE_MARGIN;
                Some(link.host.clone())
            }
        }
    }

    /// A quiet try's end: back on the server, or still down (and, when ssh wanted an answer, waiting for Reconnect).
    fn quiet_result(
        &mut self,
        result: Result<(Arc<Lanes>, Client), ConnectError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = self.remote.as_mut() else {
            return;
        };
        let State::Down {
            trying,
            needs_answer,
            ..
        } = &mut link.state
        else {
            return;
        };
        *trying = false;
        match result {
            Ok((lanes, client)) => {
                let host = link.host.clone();
                self.link_back(Remote { host, lanes, older: None }, client, window, cx);
            }
            // The planted fault `retry-asks`: the retries ask for the answer themselves, as Reconnect does.
            Err(ConnectError::Ssh(start))
                if remote::needs_answer(&start) && self.kit.record().faults().is("retry-asks") =>
            {
                self.reconnect(window, cx);
            }
            Err(ConnectError::Ssh(start)) if remote::needs_answer(&start) => {
                *needs_answer = true;
                cx.notify();
            }
            Err(_) => {}
        }
    }

    /// The link is back, from a quiet try or Reconnect: the same server carries on with the panes as they were; a
    /// new one means the old shells ended.
    pub(crate) fn link_back(
        &mut self,
        remote: Remote,
        client: Client,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pid = client
            .exchange(3, "hello", &json!({}))
            .ok()
            .and_then(|hello| hello["server_pid"].as_u64())
            .and_then(|pid| u32::try_from(pid).ok());
        let restarted_said_same = self.kit.record().faults().is("restart-said-same");
        let Some(link) = self.remote.as_mut() else {
            return;
        };
        link.reconnect = None;
        link.lanes = remote.lanes;
        link.state = State::Up;
        let same = pid.is_some() && pid == link.pid;
        link.pid = pid;
        let before = link.shells_before;
        self.use_client(client, cx);
        if same || restarted_said_same {
            self.relink_panes(window, cx);
            self.block_panes(false, cx);
            let kept = self
                .remote
                .as_mut()
                .map(|link| std::mem::take(&mut link.kept))
                .unwrap_or_default();
            let focus = self
                .workspace
                .groups
                .get(self.workspace.active)
                .map(|group| group.focus.clone());
            if let (false, Some(focus)) = (kept.is_empty(), focus) {
                let _ = self.client.input(&focus, kept.as_bytes());
            }
            let shells = self.client.tab_ids().map_or(0, |tabs| tabs.len());
            if let Some(link) = self.remote.as_mut() {
                link.banner = Some(Banner::Back(shells));
            }
            self.after_change(window, cx);
        } else if let Some(link) = self.remote.as_mut() {
            link.banner = Some(Banner::Restarted(before));
            link.stale = true;
        }
        cx.notify();
    }

    /// Show what runs now, after a new server: the old panes go, the new server's tabs show (one opens if it has none).
    fn show_new_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(link) = self.remote.as_mut() {
            link.stale = false;
            link.banner = None;
        }
        self.block_panes(false, cx);
        if self.client.tab_ids().is_ok_and(|tabs| tabs.is_empty()) {
            let focused = self.focused_pane(window, cx);
            let (rows, cols) = self.pane_size(focused.as_deref(), cx);
            if let Err(why) = self.spawn_terminal(None, rows, cols) {
                self.notice = Some(why);
            }
        }
        self.after_change(window, cx);
        cx.notify();
    }

    /// Reconnect: a try now that may ask, in the connect view's dialogs over this window.
    fn reconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.remote.as_ref() else {
            return;
        };
        if link.reconnect.is_some() {
            return;
        }
        let host = link.host.clone();
        let main = cx.weak_entity();
        let kit = Kit::new(
            self.kit.record().clone(),
            self.colors.clone(),
            self.kit.motion(),
        );
        let colors = self.colors.clone();
        let view = cx.new(|cx| ConnectView::reconnect(host, main, kit, colors, window, cx));
        if let Some(link) = self.remote.as_mut() {
            link.reconnect = Some(view);
        }
        cx.notify();
    }

    /// The reconnect dialog closed without a link: the quiet tries go on.
    pub(crate) fn reconnect_closed(&mut self, cx: &mut Context<Self>) {
        if let Some(link) = self.remote.as_mut() {
            link.reconnect = None;
        }
        cx.notify();
    }

    /// Reconnect did not come about: its dialog closes, the status line says why, and the quiet tries go on.
    pub(crate) fn reconnect_failed(&mut self, said: String, cx: &mut Context<Self>) {
        self.notice = Some(said);
        self.reconnect_closed(cx);
    }

    /// The reconnect dialog, drawn over the window while it is open.
    pub(super) fn reconnect_layer(&self) -> Option<AnyElement> {
        let view = self.remote.as_ref()?.reconnect.clone()?;
        Some(view.into_any_element())
    }

    /// The title bar's chip: the host, and "offline" while the link is down.
    pub(super) fn host_chip(&self) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(link) = &self.remote else {
            record.landmark_absent("host-chip", 0);
            return None;
        };
        let text = if self.link_down() {
            format!("{} \u{b7} offline", link.host)
        } else {
            link.host.clone()
        };
        let colors = &self.colors;
        Some(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(t::SPACE_4))
                .h(px(t::BUTTON_HEIGHT_SMALL))
                .px(px(t::SPACE_8))
                .rounded(px(t::RADIUS_ROW))
                .bg(paint(colors.muted, 1.0))
                .text_size(px(t::TEXT_UI))
                .text_color(paint(
                    if self.link_down() {
                        colors.muted_foreground
                    } else {
                        colors.foreground
                    },
                    1.0,
                ))
                .child(
                    gpui::svg()
                        .flex_none()
                        .data(Icon::Link.svg())
                        .size(px(t::ICON_SIZE_ROW))
                        .text_color(paint(colors.muted_foreground, 1.0)),
                )
                .child(text.clone())
                .child(record.landmark_with_text("host-chip", 0, text))
                .into_any_element(),
        )
    }

    /// The host's line above the side tabs: the host and whether it is connected.
    pub(super) fn host_line(&self) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(link) = &self.remote else {
            record.landmark_absent("host-line", 0);
            return None;
        };
        if self.kit.record().faults().is("no-host-line") {
            record.landmark_absent("host-line", 0);
            return None;
        }
        let state = if self.link_down() {
            "offline"
        } else {
            "connected"
        };
        let fields = json!({"host": link.host, "state": state})
            .as_object()
            .cloned()
            .unwrap_or_default();
        let colors = &self.colors;
        Some(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(t::SPACE_6))
                .px(px(t::SPACE_8))
                .text_size(px(t::TEXT_UI))
                .child(
                    gpui::svg()
                        .flex_none()
                        .data(Icon::Link.svg())
                        .size(px(t::ICON_SIZE_ROW))
                        .text_color(paint(colors.muted_foreground, 1.0)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(link.host.clone()),
                )
                .child(
                    div()
                        .text_color(paint(colors.muted_foreground, 1.0))
                        .child(state),
                )
                .child(record.landmark_with_fields("host-line", 0, fields))
                .into_any_element(),
        )
    }

    /// Before a frame: the record's `remote-host` line, when the link's state changed since the last one.
    pub(super) fn remote_frame(&self) {
        let Some(link) = &self.remote else {
            return;
        };
        // The connect view's dialog went with it, unless Reconnect drew it again over this window.
        if link.reconnect.is_none() {
            self.kit
                .record()
                .landmark_absent(crate::connect_view::DIALOG_SCREEN, 0);
            self.kit
                .record()
                .landmark_absent(crate::connect_view::SSH_SCREEN, 0);
        }
        let state = if self.link_down() {
            "offline"
        } else {
            "connected"
        };
        if link.said.replace(Some(state)) != Some(state) {
            self.kit
                .record()
                .theme(json!({"record": "remote-host", "host": link.host, "state": state}));
        }
    }

    /// The words of the status bar's two ends in a remote window: the host and the link's state.
    pub(super) fn host_words(&self) -> Option<(String, &'static str)> {
        let link = self.remote.as_ref()?;
        let state = if self.link_down() {
            "not connected"
        } else {
            "connected over ssh"
        };
        Some((link.host.clone(), state))
    }

    /// The status bar's two ends in a remote window: the host first, the link's state last.
    pub(super) fn host_status(&self) -> Option<(AnyElement, AnyElement)> {
        let record = self.kit.record();
        let (Some(link), Some((_, state))) = (&self.remote, self.host_words()) else {
            record.landmark_absent("host-status", 0);
            return None;
        };
        let fields = json!({"host": link.host, "state": state})
            .as_object()
            .cloned()
            .unwrap_or_default();
        Some((
            div()
                .flex_none()
                .child(link.host.clone())
                .into_any_element(),
            div()
                .relative()
                .flex_none()
                .child(state)
                .child(record.landmark_with_fields("host-status", 0, fields))
                .into_any_element(),
        ))
    }

    /// The line under the panes while the link is down: what is typed is not sent.
    pub(super) fn input_refused(&self) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(link) = self.remote.as_ref().filter(|_| self.link_down()) else {
            record.landmark_absent("input-refused", 0);
            return None;
        };
        let text = format!("Not connected to {}: keys are not sent.", link.host);
        Some(
            div()
                .relative()
                .flex_none()
                .px(px(t::SPACE_12))
                .py(px(t::SPACE_4))
                .text_size(px(t::TEXT_UI))
                .text_color(paint(self.colors.muted_foreground, 1.0))
                .child(text.clone())
                .child(record.landmark_with_text("input-refused", 0, text))
                .into_any_element(),
        )
    }

    /// The banner over the panes: the link lost, back, or a new server.
    pub(super) fn link_banner(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some((link, banner)) = self
            .remote
            .as_ref()
            .and_then(|link| Some((link, link.banner.as_ref()?)))
        else {
            record.landmark_absent("link-banner", 0);
            return None;
        };
        let host = &link.host;
        let (text, buttons): (String, Vec<(&'static str, BannerAction)>) = match (
            banner,
            &link.state,
        ) {
            (
                Banner::Lost,
                State::Down {
                    needs_answer: true, ..
                },
            ) => (
                format!("Connection to {host} lost. ssh needs an answer to sign in again."),
                vec![
                    ("Reconnect", Self::reconnect),
                    ("Close window", |this, _, cx| this.disconnect(cx)),
                ],
            ),
            (Banner::Lost, State::Down { next, .. }) => {
                let left = next
                    .saturating_duration_since(Instant::now())
                    .as_secs_f32()
                    .ceil()
                    .max(1.0) as u64;
                (
                    format!(
                        "Connection to {host} lost. Retrying in {left} s. Your shells keep running there."
                    ),
                    vec![
                        ("Reconnect", Self::reconnect),
                        ("Close window", |this, _, cx| this.disconnect(cx)),
                    ],
                )
            }
            (Banner::Lost, State::Up) => return None,
            (Banner::Back(shells), _) => (
                format!(
                    "Connected to {host} again. Same server: {}, nothing lost.",
                    shells_text(*shells)
                ),
                vec![("Dismiss", |this, _, cx| {
                    if let Some(link) = this.remote.as_mut() {
                        link.banner = None;
                    }
                    cx.notify();
                })],
            ),
            (Banner::Restarted(shells), _) => (
                format!(
                    "The server on {host} was restarted. The {} from before ended.",
                    shells_text(*shells)
                ),
                vec![
                    ("Show what runs now", Self::show_new_server),
                    ("Close window", |this, _, cx| this.disconnect(cx)),
                ],
            ),
            (Banner::Older(line), _) => (
                line.clone(),
                vec![("Dismiss", |this, _, cx| {
                    if let Some(link) = this.remote.as_mut() {
                        link.banner = None;
                    }
                    cx.notify();
                })],
            ),
        };
        let colors = &self.colors;
        let mut row = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(t::SPACE_8))
            .px(px(t::SPACE_12))
            .py(px(t::SPACE_6))
            .bg(paint(colors.muted, 1.0))
            .border_b_1()
            .border_color(paint(colors.border, 1.0))
            .text_size(px(t::TEXT_UI))
            .child(div().flex_1().min_w_0().child(text.clone()));
        for (index, (label, action)) in buttons.into_iter().enumerate() {
            let entity = cx.entity();
            let control = Control::new(Kind::Button, BANNER_IDS + index as u32, label)
                .group(BANNER)
                .on_click(move |window, cx| entity.update(cx, |this, cx| action(this, window, cx)));
            row = row.child(self.kit.build(SCREEN, control, window, cx));
        }
        Some(
            row.child(record.landmark_with_text("link-banner", 0, text))
                .into_any_element(),
        )
    }
}

/// What a banner button does.
type BannerAction = fn(&mut MainWindow, &mut Window, &mut Context<MainWindow>);

/// "1 shell" or "N shells".
fn shells_text(shells: usize) -> String {
    if shells == 1 {
        "1 shell".to_owned()
    } else {
        format!("{shells} shells")
    }
}
