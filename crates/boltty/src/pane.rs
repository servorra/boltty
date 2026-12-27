//! One terminal pane: the latest snapshot from the session server, and every input that goes back to it
//! (keys, input-method text, paste, mouse reports, wheel, selection). The grid itself is drawn by `GridElement`.

use std::{
    cell::{Cell as Shared, RefCell},
    ops::Range,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use boltty_api::Client;
use boltty_core::{MODE_ALT_SCREEN, MODE_BRACKETED_PASTE, MODE_FOCUS, TerminalSnapshot};
use boltty_state::config::Zoom;
use boltty_state::mouse::{self, Clicks, Kind, Mods, Pos, Selection};
use boltty_state::{
    context_menu::{Block, Context as MenuContext},
    cursor_blink::Blink,
    themes::Colors,
};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, EntityInputHandler, EventEmitter,
    FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render,
    ScrollDelta, ScrollWheelEvent, StatefulInteractiveElement, Styled, Subscription, Task,
    UTF16Selection, Window, div, point, px, size,
};
use serde_json::Value;

mod actions;
pub use actions::run_again;
pub mod agent;
pub mod ask;
mod blocks;
mod command;
pub mod compose;
pub mod copy;
mod find;
mod history_scroll;
pub use compose::{
    ComposeShown, FindShown, Settings as ComposeSettings, SharedCompose, compose_settings,
};

pub use command::{InputShown, SharedInput};

use crate::{
    control_record::ControlRecord,
    controls::Kit,
    grid_element::{GridElement, GridOwner, Metrics, TextSettings, colour},
    keys,
    link::{Link, Update},
    palette::Palette,
    tokens as t,
};

/// CSS points per logical pixel: the config gives the text size in pixels, `Zoom` counts points.
const POINTS_PER_PIXEL: f32 = 0.75;

/// At most this much typing is held for the program while the connection to the session server is down.
const HOLD_MOST_BYTES: usize = 4 * 1024;
/// Keys held longer than this are dropped rather than sent: typing should not reach a program long after it was
/// typed (an answer to a question that has moved on).
const HOLD_LONGEST: Duration = Duration::from_secs(1);

/// Lines the history scrolls per wheel notch, as VTE.
const WHEEL_LINES: f32 = 3.0;
/// Lines gpui-ce reports for one wheel notch on X11 and Wayland (`SCROLL_LINES` in `gpui_linux`).
const GPUI_LINES_PER_NOTCH: f32 = 3.0;

/// Wheel notches in a scroll event: a mouse wheel's lines, or a touchpad's pixels as rows of history.
fn wheel_notches(delta: ScrollDelta, scale: f32, line_height: f32) -> f32 {
    match delta {
        ScrollDelta::Lines(delta) => delta.y / GPUI_LINES_PER_NOTCH,
        ScrollDelta::Pixels(delta) => {
            f32::from(delta.y) * scale / line_height.max(1.0) / WHEEL_LINES
        }
    }
}

/// A pane's new connections after a reconnect, opened off the window's thread: its update and screen lanes and its
/// agent link (None when that could not be opened).
pub struct Relinked {
    pub link: Link,
    pub updates: async_channel::Receiver<Update>,
    pub agent: Option<(crate::agent_link::AgentLink, async_channel::Receiver<crate::agent_link::AgentUpdate>)>,
}

pub struct TerminalPane {
    client: Client,
    tab: String,
    snapshot: Option<Arc<TerminalSnapshot>>,
    /// How many screens with new output have arrived since the first, for the side tabs' unread mark.
    outputs: u64,
    /// The server's command blocks for `snapshot`, from the same reply.
    blocks: Arc<Value>,
    palette: Palette,
    /// The interface colours, for the blocks' hairlines, meta text and sticky line.
    colors: Colors,
    record: ControlRecord,
    home: Option<String>,
    /// The host in a window for another machine.
    host: Option<String>,
    /// Wakes the pane on the next whole second while a running time counts.
    tick: Option<Task<()>>,
    /// The command input under the grid; None with the classic input (the shell's own prompt).
    input: Option<command::Input>,
    /// The rows as last drawn with space between command blocks, and that space.
    breath: Option<blocks::Spaced>,
    /// Device pixels the wheel took back from the lift that keeps the newest row in view.
    lift: f32,
    /// The text as drawn: the config's, at the zoomed size.
    text: TextSettings,
    /// The text as the config sets it, before any zoom.
    configured: TextSettings,
    /// The text size in points, changed by Ctrl+wheel and Ctrl+= / Ctrl+- / Ctrl+0, as today's window.
    zoom: Zoom,
    focus: FocusHandle,
    metrics: Rc<Shared<Metrics>>,
    /// The size last sent to the server, so a resize is sent once per change.
    size_sent: (usize, usize),
    /// The size sent last met a closing connection: the server may not have it.
    size_unsent: bool,
    /// Keys typed into the program while the connection to the session server was down (a reconnect after an
    /// update), sent once when the pane is linked again, and when they were first held.
    held_keys: Vec<u8>,
    held_since: Option<Instant>,
    /// How many bytes of typing were dropped while the connection was down, said once the pane is linked again.
    lost_keys: usize,
    selection: Option<Selection>,
    /// The find bar's matches on the grid.
    found: Vec<boltty_state::pane_find::Run>,
    /// Copy mode, while it shows (pane/copy.rs).
    copy: Option<copy::PaneCopy>,
    selecting: bool,
    clicks: Clicks,
    /// The button held while the program receives mouse reports, and the cell last reported.
    reporting_button: Option<(u8, (usize, usize))>,
    /// The cell last reported for motion with no button held (mode 1003).
    motion_cell: Option<(usize, usize)>,
    wheel_rest: f32,
    /// The history's scroll and how it moves smoothly (pane/history_scroll.rs).
    history_scroll: history_scroll::Scrollback,
    /// Text the input method is composing; it is shown nowhere yet and sent only when committed.
    marked: Option<String>,
    /// The pane got the keyboard (it opened, or a click went into it) and no text was typed since; the planted
    /// first-key fault sends that first text to the shell.
    keys_fresh: bool,
    /// The window's close question shows: no byte goes to the program.
    blocked: bool,
    /// With the planted fault `mouse-passes-through`: the mouse still reaches the program while blocked.
    mouse_open: bool,
    /// The `meta-text` landmark indices the last frame wrote, to mark absent the ones a later frame drops.
    meta_written: Vec<u32>,
    /// Command blocks drawn as cards (`block_style` cards) rather than quiet lines.
    cards: bool,
    /// How many `block-card` landmarks the last frame wrote.
    cards_written: u32,
    /// The window's pane that last had the keyboard: it names its cards in the control record, also while the
    /// keyboard is in Settings or a popover.
    primary: bool,
    /// The window's controls, for the block actions' bar.
    kit: Kit,
    /// Post-AI mode, which leaves Ask agent out of the block actions.
    post_ai: bool,
    /// Where each block on screen puts its actions' bar, from the last frame.
    bar_places: Vec<actions::BarPlace>,
    /// The block under the pointer, whose actions show.
    hovered_block: Option<String>,
    /// The block whose actions Ctrl+Shift+F6 gave the keyboard to, and whether the keyboard is still to go there.
    actions_for: Option<String>,
    focus_actions: bool,
    /// The pane's inline images on the GPU, kept across frames.
    images: Rc<std::cell::RefCell<crate::images::ImageCache>>,
    /// The cell size last sent to the server with a resize, in logical pixels.
    cell_sent: (f32, f32),
    /// The program's attention count (bells and notifications) as the side tabs last read it, and the count the last
    /// key typed into the pane answered (None until the first read, which answers whatever came before).
    attention: std::cell::Cell<(u64, Option<u64>)>,
    notice: Option<String>,
    /// Boltty's opt-in frame log (`BOLTTY_FRAME_TRACE`), shared by the window's panes: the pane logs its keys, the
    /// window logs its frames.
    trace: SharedTrace,
    blink: Blink,
    /// When the blink last restarted, in motion time (ms): a key press, or the window gaining or losing focus.
    blink_start: f64,
    /// Wakes the pane when the cursor next appears or disappears; none once the blink rests.
    blink_task: Option<Task<()>>,
    /// Wakes the pane when its input caret's blink next starts to fade, and when that is due.
    caret_task: Option<(Instant, Task<()>)>,
    window_active: bool,
    _activation: Subscription,
    /// Whether the pane had the keyboard in an active window when that last changed: a program that asked for focus
    /// reports (DECSET 1004) hears each change as ESC [ I or ESC [ O.
    focus_reported: bool,
    _focus_in: Subscription,
    _focus_out: Subscription,
    _link: Link,
    _updates: Task<()>,
    /// The notice that said the link was lost, until it is back.
    lost_said: Option<String>,
    /// The agent the session server runs for this pane over the Agent Client Protocol, while it has one.
    agent: Option<agent::AgentState>,
    _agent_link: Option<crate::agent_link::AgentLink>,
    _agent_updates: Option<Task<()>>,
    /// The compose box over this pane, and its draft (memory only).
    compose: compose::ComposeState,
    compose_shared: SharedCompose,
    /// Cached from `blocks` whenever a snapshot arrives, so side tabs read them without scanning JSON.
    last_finished_id: Option<String>,
    last_finished: Option<(String, i64)>,
    /// Shared counter bumped when anything this pane contributes to side tabs changes.
    side_rev: Arc<AtomicU64>,
    /// Whether unseen output while hidden has already bumped `side_rev` since this pane was last shown.
    unread_noted: Shared<bool>,
}

pub struct PaneSetup {
    pub client: Client,
    pub tab: String,
    pub palette: Palette,
    pub colors: Colors,
    pub record: ControlRecord,
    /// The home folder where the pane runs, which "~" stands for.
    pub home: Option<String>,
    /// The host in a window for another machine: nothing of the pane is then run or looked up on this computer.
    pub host: Option<String>,
    /// Set when the pane shows a command input.
    pub input: Option<SharedInput>,
    pub text: TextSettings,
    pub size_sent: (usize, usize),
    pub link: Link,
    pub updates: async_channel::Receiver<Update>,
    pub trace: SharedTrace,
    /// The cursor's and the input caret's blink, from the config.
    pub blink: Blink,
    /// Command blocks drawn as cards (`block_style` cards).
    pub cards: bool,
    /// The window's controls, for the block actions' bar.
    pub kit: Kit,
    /// Post-AI mode at start.
    pub post_ai: bool,
    /// The window's compose settings and spelling.
    pub compose: SharedCompose,
    /// Shared counter bumped when anything this pane contributes to side tabs changes.
    pub side_rev: Arc<AtomicU64>,
}

/// The window's one frame trace, shared by its panes.
pub type SharedTrace = Rc<RefCell<crate::frame_trace::FrameTrace>>;

/// What a pane tells the window.
pub enum PaneEvent {
    /// The shell the window started in the pane has exited.
    Finished,
    /// A right-click the program does not take asks for the pane's menu, at this point in the window.
    Menu(Point<Pixels>),
    /// A key typed into the pane answered the bell or notification its program sent.
    Answered,
    /// Enter in the input's Agent mode: start the input's agent tool with `text` as its task, in a split with `split`.
    StartAgent { text: String, split: bool },
    /// Enter in the input's Ask mode: ask the model `question`; `anyway` asks for a command even for coding work.
    Ask { question: String, anyway: bool },
    /// Esc while a question waits: stop the answer.
    AskCancel,
    /// The answer belongs in the help panel.
    OpenHelp,
    /// "Ask about this" on a block: the help panel with that block attached.
    AskAbout {
        block: String,
        command: String,
        exit: Option<i64>,
    },
    /// "Review N changes": the agent's edits under review open in the editor.
    Review,
    /// Ctrl+click on a `path:line` in the output: open that file there.
    OpenPath(boltty_state::path_link::PathLink),
    /// Ctrl+R in the input's Shell mode at a prompt: the history panel, searching for `query` (the input's text).
    HistoryPanel { query: String },
}

impl EventEmitter<PaneEvent> for TerminalPane {}

/// A move through the history from the keyboard.
#[derive(Clone, Copy)]
enum HistoryScroll {
    PageUp,
    PageDown,
    Oldest,
    Newest,
}

impl TerminalPane {
    pub fn new(setup: PaneSetup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let task = Self::watch_updates(setup.updates, window, cx);
        // The pane's agent, if the server runs one for it; the window draws it while it does.
        let (agent_link, agent_updates) = Self::link_agent(&setup.client, &setup.tab, window, cx);
        let focus = cx.focus_handle();
        let focus_in = cx.on_focus_in(&focus, window, |pane, window, cx| pane.report_focus(window, cx));
        let focus_out = cx.on_focus_out(&focus, window, |pane, _, window, cx| pane.report_focus(window, cx));
        Self {
            client: setup.client,
            tab: setup.tab,
            snapshot: None,
            outputs: 0,
            blocks: Arc::new(Value::Null),
            palette: setup.palette,
            colors: setup.colors,
            record: setup.record,
            home: setup.home,
            host: setup.host,
            tick: None,
            input: setup.input.map(command::Input::new),
            breath: None,
            lift: 0.0,
            zoom: Zoom::new(setup.text.size * POINTS_PER_PIXEL),
            configured: setup.text.clone(),
            text: setup.text,
            focus,
            metrics: Rc::new(Shared::new(Metrics::default())),
            size_sent: setup.size_sent,
            size_unsent: false,
            held_keys: Vec::new(),
            held_since: None,
            lost_keys: 0,
            selection: None,
            found: Vec::new(),
            copy: None,
            selecting: false,
            clicks: Clicks::default(),
            reporting_button: None,
            motion_cell: None,
            wheel_rest: 0.0,
            history_scroll: history_scroll::Scrollback::default(),
            marked: None,
            keys_fresh: true,
            blocked: false,
            mouse_open: false,
            meta_written: Vec::new(),
            cards: setup.cards,
            cards_written: 0,
            primary: false,
            kit: setup.kit,
            post_ai: setup.post_ai,
            bar_places: Vec::new(),
            hovered_block: None,
            actions_for: None,
            focus_actions: false,
            images: Rc::default(),
            cell_sent: (0.0, 0.0),
            attention: std::cell::Cell::new((0, None)),
            notice: None,
            trace: setup.trace,
            blink: setup.blink,
            blink_start: crate::motion::current(),
            blink_task: None,
            caret_task: None,
            window_active: window.is_window_active(),
            _activation: cx.observe_window_activation(window, |pane, window, cx| {
                pane.window_active = window.is_window_active();
                pane.blink_start = crate::motion::current();
                pane.blink_task = None;
                pane.report_focus(window, cx);
                cx.notify();
            }),
            focus_reported: false,
            _focus_in: focus_in,
            _focus_out: focus_out,
            _link: setup.link,
            lost_said: None,
            _updates: task,
            agent: None,
            _agent_link: agent_link,
            _agent_updates: agent_updates,
            compose: compose::ComposeState::default(),
            compose_shared: setup.compose,
            last_finished_id: None,
            last_finished: None,
            side_rev: setup.side_rev,
            unread_noted: Shared::new(false),
        }
    }

    /// Applies the pane link's updates as they arrive: screens, who reads the input, a lost server, the shell's end.
    fn watch_updates(
        updates: async_channel::Receiver<Update>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |pane, cx| {
            while let Ok(update) = updates.recv().await {
                let finished = matches!(update, Update::Finished);
                let applied = pane.update(cx, |pane, cx| {
                    match update {
                        Update::Snapshot(snapshot, blocks) => {
                            // The first screen is what the pane already held; every later one is new output.
                            let mut side_changed = false;
                            if pane.snapshot.is_some() {
                                pane.outputs += 1;
                                if !pane._link.is_shown() && !pane.unread_noted.get() {
                                    pane.unread_noted.set(true);
                                    side_changed = true;
                                }
                            }
                            let finished_before = pane.last_finished_id.clone();
                            let finished_pair_before = pane.last_finished.clone();
                            pane.snapshot = Some(snapshot);
                            pane.blocks = blocks;
                            pane.refresh_last_finished();
                            if pane.last_finished_id != finished_before
                                || pane.last_finished != finished_pair_before
                            {
                                side_changed = true;
                            }
                            if side_changed {
                                pane.side_rev.fetch_add(1, Ordering::Release);
                            }
                            pane.learn_commands();
                            if pane.copy_active() {
                                pane.copy_refresh();
                            }
                            // A pane on a tab that is not shown draws nothing, so its new screen asks for no frame:
                            // showing the tab draws it, and the side tab's unread mark comes from the window's status
                            // tick. A command that finished changes the side tab's state, so that screen still asks.
                            // The planted fault `hidden-output-redraws` asks for a frame on every screen.
                            if !pane._link.is_shown()
                                && pane.last_finished_id == finished_before
                                && !pane.kit.record().faults().is("hidden-output-redraws")
                            {
                                return;
                            }
                        }
                        Update::Line(line, asked) => {
                            pane.line_update(line, asked, cx);
                            return;
                        }
                        // A link lost with the window's own connection is replaced by the reconnect under way: no
                        // notice and no frame for it, in every pane at once.
                        Update::Lost(_) if pane.client.is_closed() => return,
                        Update::Lost(message) => {
                            pane.lost_said = Some(message.clone());
                            pane.notice = Some(message);
                        }
                        Update::Back => {
                            // A notice that came since says something else and stays.
                            let said = pane.lost_said.take();
                            if said.is_some() && pane.notice == said {
                                pane.notice = None;
                            }
                        }
                        Update::Finished => cx.emit(PaneEvent::Finished),
                    }
                    cx.notify();
                });
                if applied.is_err() || finished {
                    break;
                }
            }
        })
    }

    /// The pane's agent link, if the server runs an agent for it, and the task applying its updates.
    fn link_agent(
        client: &Client,
        tab: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Option<crate::agent_link::AgentLink>, Option<Task<()>>) {
        Self::follow_agent(crate::agent_link::AgentLink::start(client, tab.to_owned()).ok(), window, cx)
    }

    /// Follows an agent link already started (off the window's thread, as a reconnect opens every pane's links at
    /// once): its updates are applied to the pane.
    fn follow_agent(
        started: Option<(crate::agent_link::AgentLink, async_channel::Receiver<crate::agent_link::AgentUpdate>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Option<crate::agent_link::AgentLink>, Option<Task<()>>) {
        match started {
            Some((link, updates)) => {
                let task = cx.spawn_in(window, async move |pane, cx| {
                    while let Ok(update) = updates.recv().await {
                        // Everything already queued is applied before the next frame, so a streaming agent costs
                        // one frame per batch rather than one per update.
                        let mut batch = vec![update];
                        while let Ok(more) = updates.try_recv() {
                            batch.push(more);
                        }
                        let applied = pane.update(cx, |pane, cx| {
                            for update in batch {
                                pane.agent_update(update, cx);
                            }
                        });
                        if applied.is_err() {
                            break;
                        }
                    }
                });
                (Some(link), Some(task))
            }
            None => (None, None),
        }
    }

    /// Takes the pane onto new connections to the same server, after an update that kept the shells: the server
    /// replaced itself in its own process, which ended every connection, so input, the screen's updates and the
    /// agent link go through new ones from here on. The pane's screen and state stay as they are.
    pub fn reconnect(
        &mut self,
        client: Client,
        link: Link,
        updates: async_channel::Receiver<Update>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let agent = crate::agent_link::AgentLink::start(&client, self.tab.clone()).ok();
        self.reconnect_linked(client, Relinked { link, updates, agent }, false, window, cx);
    }

    /// The grid size and cell size last told to the server; None before the pane was first laid out.
    pub fn sent_size(&self) -> Option<((usize, usize), (f32, f32))> {
        (self.size_sent.0 > 0 && self.size_sent.1 > 0).then_some((self.size_sent, self.cell_sent))
    }

    /// As [`TerminalPane::reconnect`], with the agent link already started off the window's thread. With `sized`,
    /// the pane's size was already sent through `client` (by the reconnect, before the pane took its links).
    pub fn reconnect_linked(
        &mut self,
        client: Client,
        linked: Relinked,
        sized: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Relinked { link, updates, agent } = linked;
        self._updates = Self::watch_updates(updates, window, cx);
        let old_link = std::mem::replace(&mut self._link, link);
        let (agent_link, agent_updates) = Self::follow_agent(agent, window, cx);
        let old_agent_link = std::mem::replace(&mut self._agent_link, agent_link);
        // The old links stop their threads on a thread of their own: each waits out its current wait, which would hold
        // the window (and the reconnect after an update) up to a fraction of a second per pane.
        std::thread::spawn(move || drop((old_link, old_agent_link)));
        self._agent_updates = agent_updates;
        self.client = client;
        // What the person asked for and the closing connection cut off stays said; the rest was about that connection.
        self.notice = self.notice.take().and_then(|said| cut_off(&said));
        self.send_held();
        // Typing lost during the gap is said once, now that the pane works again.
        self.say_lost_keys();
        self.lost_keys = 0;
        // The server hears the pane's size again at once: the new connection's view counts as drawing (a client of
        // its tabs) only once it has sent one. A pane not laid out yet sends it with its first frame. A size that met
        // the closing connection is newer than the one the reconnect sent.
        if !sized || self.size_unsent {
            let (rows, cols) = std::mem::take(&mut self.size_sent);
            if rows > 0 && cols > 0 {
                self.fit(rows, cols);
            }
        }
        cx.notify();
    }

    /// Whether the pane still talks through a connection that has closed (it was not linked again yet).
    pub fn link_closed(&self) -> bool {
        self.client.is_closed()
    }

    /// Tells the program the pane gained or lost the keyboard (it, or its input bar, is focused in the active
    /// window), when that changed and the program asked for focus reports (DECSET 1004). The planted
    /// `no-focus-in-out` never tells it, as before. The report is not typing: it ends no selection and leaves the
    /// view where it is, and it is not held while the connection is down.
    fn report_focus(&mut self, window: &Window, cx: &App) {
        let focused = self.window_active && self.focus.contains_focused(window, cx);
        if focused == self.focus_reported {
            return;
        }
        self.focus_reported = focused;
        let wants = self.snapshot.as_ref().is_some_and(|s| s.modes & MODE_FOCUS != 0);
        if !wants || self.blocked || self.client.is_closed() || self.record.faults().is("no-focus-in-out") {
            return;
        }
        let report: &[u8] = if focused { b"\x1b[I" } else { b"\x1b[O" };
        let _ = self.client.input(&self.tab, report);
    }

    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// New settings from the config, applied at once as today's window does: the text (a new font size also
    /// drops the pane's zoom, while a new family or cell shape keeps it), the cursor's blink, and the command
    /// input under the grid (`None` for the shell's own prompt). The grid is laid out again at the next frame,
    /// which sends the server the new size in cells.
    pub fn configure(
        &mut self,
        text: &TextSettings,
        blink: Blink,
        input: Option<&SharedInput>,
        cx: &mut Context<Self>,
    ) {
        if *text != self.configured {
            if text.size != self.configured.size {
                self.zoom = Zoom::new(text.size * POINTS_PER_PIXEL);
            }
            self.configured = text.clone();
            self.text = TextSettings {
                size: self.zoom.points() / POINTS_PER_PIXEL,
                ..text.clone()
            };
        }
        if blink != self.blink {
            self.blink = blink;
            self.blink_start = crate::motion::current();
            self.blink_task = None;
        }
        if input.is_some() != self.input.is_some() {
            self.input = input.cloned().map(command::Input::new);
            // The space between command blocks belongs to the command input's layout.
            self.breath = None;
            self.lift = 0.0;
        }
        cx.notify();
    }

    /// Post-AI mode switched on or off: Ask agent leaves or comes back among the block actions.
    pub fn set_post_ai(&mut self, post_ai: bool, cx: &mut Context<Self>) {
        if post_ai != self.post_ai {
            self.post_ai = post_ai;
            cx.notify();
        }
    }

    /// Whether this is the window's pane that last had the keyboard (see `primary`).
    pub fn set_primary(&mut self, primary: bool, cx: &mut Context<Self>) {
        if primary != self.primary {
            self.primary = primary;
            cx.notify();
        }
    }

    /// Command blocks as cards or as quiet lines, after the config changed `block_style`; drawn from the next
    /// frame. Cards keep the rows evenly spaced, so the space between quiet blocks and its lift go.
    pub fn set_cards(&mut self, cards: bool, cx: &mut Context<Self>) {
        if cards != self.cards {
            self.cards = cards;
            self.breath = None;
            self.lift = 0.0;
            cx.notify();
        }
    }

    /// New colours from the window's theme or the config's terminal colours, drawn from the next frame.
    pub fn set_colors(&mut self, palette: Palette, colors: Colors, cx: &mut Context<Self>) {
        self.palette = palette;
        self.colors = colors;
        cx.notify();
    }

    /// Whether the program's bells and notifications, `attention` of them so far (the server's count), include one no
    /// key typed into the pane has answered yet. The first count read is taken as answered.
    pub fn attention_unanswered(&self, attention: u64) -> bool {
        let (_, answered) = self.attention.get();
        let answered = answered.unwrap_or(attention);
        self.attention.set((attention, Some(answered)));
        attention > answered
    }

    /// The grid size last sent to the server.
    pub fn size_sent(&self) -> (usize, usize) {
        self.size_sent
    }

    /// The size the server keeps the terminal at, as (rows, cols), from the latest snapshot: another client's grid
    /// when several show the pane.
    pub fn shown_size(&self) -> Option<(usize, usize)> {
        self.snapshot
            .as_ref()
            .map(|snapshot| (snapshot.rows, snapshot.cols))
    }

    /// One cell's width and height in logical pixels, once the pane has been laid out.
    pub fn cell_size(&self) -> Option<(f32, f32)> {
        let metrics = self.metrics.get();
        (metrics.cell_width > 0.0 && metrics.scale > 0.0).then(|| {
            (
                metrics.cell_width / metrics.scale,
                metrics.line_height / metrics.scale,
            )
        })
    }

    /// The pane's width in logical pixels, once it has been laid out.
    pub fn width(&self) -> Option<f32> {
        let metrics = self.metrics.get();
        (metrics.scale > 0.0).then(|| metrics.pane_width / metrics.scale)
    }

    /// The exit code of the newest finished block on the screen whose command is `command`.
    pub fn last_exit(&self, command: &str) -> Option<i32> {
        self.blocks["blocks"]
            .as_array()?
            .iter()
            .rev()
            .find(|block| {
                block["complete"] == true
                    && block["command"].as_str().map(str::trim) == Some(command)
            })
            .and_then(|block| block["exit_code"].as_i64())
            .and_then(|code| i32::try_from(code).ok())
    }

    /// How many screens of new output have arrived since the pane's first.
    pub fn outputs(&self) -> u64 {
        self.outputs
    }

    /// Says whether the pane is on the tab shown now, so a hidden pane fetches its screen only now and then.
    pub fn set_shown(&self, shown: bool) {
        if shown {
            self.unread_noted.set(false);
        }
        self._link.set_shown(shown);
    }

    fn refresh_last_finished(&mut self) {
        let found = self.blocks["blocks"]
            .as_array()
            .and_then(|blocks| {
                blocks
                    .iter()
                    .rev()
                    .find(|block| block["complete"] == true)
            });
        self.last_finished_id =
            found.and_then(|block| block["block_id"].as_str().map(str::to_owned));
        self.last_finished = found.map(|block| {
            (
                block["command"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
                block["exit_code"].as_i64().unwrap_or(0),
            )
        });
    }

    /// The server's id of the newest finished block on the screen, if any has finished.
    pub fn last_finished_id(&self) -> Option<String> {
        self.last_finished_id.clone()
    }

    /// Borrowed form of [`Self::last_finished_id`], avoiding allocation on hot paths.
    pub fn last_finished_id_ref(&self) -> Option<&str> {
        self.last_finished_id.as_deref()
    }

    /// The newest finished block's command and exit code, if any block on the screen has finished.
    pub fn last_finished(&self) -> Option<(String, i64)> {
        self.last_finished.clone()
    }

    /// Called while laying out: tells the server the grid's size when it changed.
    pub fn fit(&mut self, rows: usize, cols: usize) {
        // The cell size goes with the grid size, so images sized in pixels or percent are laid out in this pane's
        // cells; a zoom changes it without changing the grid.
        let cell = self.cell_size().unwrap_or((0.0, 0.0));
        if self.size_sent == (rows, cols) && self.cell_sent == cell && !self.size_unsent {
            return;
        }
        self.size_sent = (rows, cols);
        self.cell_sent = cell;
        let sent = if cell.0 >= 1.0 && cell.1 >= 1.0 {
            self.client.resize_cells(&self.tab, rows, cols, cell)
        } else {
            self.client.resize(&self.tab, rows, cols)
        };
        // On a connection that closed, the size goes again through the next one.
        self.size_unsent = sent.is_err() && self.client.is_closed();
        if let Err(error) = sent {
            self.say_failed("resizing the pane", &error.message);
        }
    }

    /// Notes that something the pane did by itself failed, unless its connection has just closed: the reconnect is
    /// under way then, and what was scrolled or resized is told anew.
    fn say_failed(&mut self, what: &str, why: &str) {
        if !self.client.is_closed() {
            self.notice = Some(format!("{what}: {why}"));
        }
    }

    /// How the grid draws this pane's images, the planted faults included.
    fn image_look(&self) -> crate::images::ImageLook {
        let faults = self.record.faults();
        crate::images::ImageLook {
            cache: self.images.clone(),
            hidden: faults.kitty_image_hidden(),
            offset: faults.image_offset_by_one(),
            swapped: faults.image_channels_swapped(),
            idle_redraw: faults.image_idle_redraw(),
        }
    }

    /// Sends keys to the program. True when the pane itself must be drawn again (a selection ended or the input
    /// failed); the echo the program writes back arrives as an update of its own, so typing alone draws no frame.
    /// While the connection to the session server is down, the keys are held and go out once it is back.
    fn send(&mut self, bytes: &[u8]) -> bool {
        self.deliver(bytes, true).0
    }

    /// Sends `bytes` to the program; gives whether the pane must be drawn again and whether they went out. With
    /// `hold`, keys typed while the connection is down are held for the reconnect ([`HOLD_MOST_BYTES`],
    /// [`HOLD_LONGEST`]); without it (a line sent from the input bar) they are not, and the caller keeps the line.
    fn deliver(&mut self, bytes: &[u8], hold: bool) -> (bool, bool) {
        // While the window's close question shows, nothing reaches the program.
        if bytes.is_empty() || self.blocked {
            return (false, false);
        }
        // Typing ends a selection and returns the view to the bottom.
        let ended_selection = self.selection.take().is_some();
        let held_ahead = !self.held_keys.is_empty();
        let mut unsent = bytes;
        if !self.client.is_closed() && !held_ahead {
            self.return_to_newest();
            let mut sent = Ok(());
            let mut rest = bytes;
            for chunk in bytes.chunks(64 * 1024) {
                if let Err(error) = self.client.input(&self.tab, chunk) {
                    sent = Err(error);
                    break;
                }
                rest = &rest[chunk.len()..];
            }
            match sent {
                Ok(()) => return (ended_selection, true),
                Err(error) if !self.client.is_closed() => {
                    self.notice = Some(format!("sending input: {}", error.message));
                    return (true, false);
                }
                // What the server took before the connection closed is not held.
                Err(_) => unsent = rest,
            }
        }
        // The connection is down (or keys are already waiting, which go first).
        if !hold || self.record.faults().is("gap-keys-dropped") {
            if hold {
                self.notice = Some("sending input: Connection closed".to_owned());
            }
            return (true, false);
        }
        self.hold_keys(unsent);
        (true, false)
    }

    /// Holds keys for the reconnect, within the bound: everything held goes once the oldest key is older than
    /// [`HOLD_LONGEST`] or the keys would pass [`HOLD_MOST_BYTES`], and the notice says how many were lost.
    fn hold_keys(&mut self, bytes: &[u8]) {
        let now = Instant::now();
        let stale = self.held_since.is_some_and(|since| now.duration_since(since) > HOLD_LONGEST);
        if stale || self.held_keys.len() + bytes.len() > HOLD_MOST_BYTES {
            let lost = self.held_keys.len() + bytes.len();
            self.drop_held(lost);
            return;
        }
        self.held_keys.extend_from_slice(bytes);
        self.held_since.get_or_insert(now);
    }

    /// Forgets the held keys, saying how many bytes of typing were not sent.
    fn drop_held(&mut self, lost: usize) {
        self.held_keys.clear();
        self.held_since = None;
        self.lost_keys += lost;
        self.say_lost_keys();
    }

    /// The notice for typing that was not sent.
    fn say_lost_keys(&mut self) {
        let lost = self.lost_keys;
        if lost > 0 {
            let keys = if lost == 1 { "1 key".to_owned() } else { format!("{lost} keys") };
            self.notice = Some(format!("{keys} typed while reconnecting were not sent"));
        }
    }

    /// After the pane is linked again: the keys held while the connection was down go out once, in order, before any
    /// new key; held longer than [`HOLD_LONGEST`] they are dropped instead. The planted fault `gap-keys-twice` sends
    /// them twice.
    fn send_held(&mut self) {
        if self.held_keys.is_empty() {
            return;
        }
        let Some(since) = self.held_since else {
            return;
        };
        if since.elapsed() > HOLD_LONGEST {
            let lost = self.held_keys.len();
            self.drop_held(lost);
            return;
        }
        let keys = std::mem::take(&mut self.held_keys);
        self.held_since = None;
        let times = if self.record.faults().is("gap-keys-twice") { 2 } else { 1 };
        for _ in 0..times {
            if let Err(error) = self.client.input(&self.tab, &keys) {
                // The next update closed the connection before the server took them: they wait for that one.
                if self.client.is_closed() {
                    self.held_keys = keys;
                    self.held_since = Some(since);
                    return;
                }
                self.notice = Some(format!("sending input: {}", error.message));
                return;
            }
        }
    }

    /// Returns the view to the newest rows, out of the history and any wheel lift, as VTE's scroll-on-keystroke
    /// does for every key typed into the pane, the command input's included.
    fn return_to_newest(&mut self) {
        self.lift = 0.0;
        self.history_follow_server();
        let back = self.snapshot.as_ref().map_or(0, |s| s.display_offset);
        if back > 0
            && let Err(error) = self
                .client
                .scroll(&self.tab, -i32::try_from(back).unwrap_or(i32::MAX))
        {
            self.say_failed("returning to the newest rows", &error.message);
        }
    }

    /// How the program asked for keys (extended keys); the planted `extended-keys-unasked` encodes as Kitty's flag 1
    /// for a program that asked nothing.
    fn keyboard(&self) -> Option<boltty_core::Keyboard> {
        let asked = self.snapshot.as_ref().and_then(|s| s.keyboard);
        if asked.is_none() && self.record.faults().is("extended-keys-unasked") {
            return Some(boltty_core::Keyboard {
                kitty: 1,
                modify_other_keys: 0,
            });
        }
        asked
    }

    fn modes(&self) -> (u32, bool) {
        self.snapshot
            .as_ref()
            .map_or((0, false), |s| (s.modes, s.app_cursor))
    }

    /// One zoom step in or out, or back to the configured size for a step of zero.
    fn zoom_by(&mut self, step: f32, cx: &mut Context<Self>) {
        if step == 0.0 {
            self.zoom.reset();
        } else {
            self.zoom.adjust(step);
        }
        self.text.size = self.zoom.points() / POINTS_PER_PIXEL;
        cx.notify();
    }

    /// A paste goes into the command input while it takes keys, else to the program.
    fn paste(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.compose.has_keys_flag() {
            self.compose_insert(text, cx);
            return;
        }
        if self.input_takes_keys() {
            self.input_text(text, cx);
            return;
        }
        let bracketed = self.modes().0 & MODE_BRACKETED_PASTE != 0;
        // A paste keeps the selection, as today's window does: only typing ends it, and a middle-click paste of the
        // primary selection must not drop the very selection it pasted.
        let kept = self.selection.take();
        self.send(&mouse::pastify(text, bracketed));
        self.selection = kept;
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // An open compose box with the keyboard takes every key first, before the agent view and the input.
        if self.compose_key(&event.keystroke, window, cx) {
            return;
        }
        // While the pane shows the agent view, its keys are the prompt box's; nothing goes to the shell.
        if self.shows_agent() && self.agent_key(event, window, cx) {
            return;
        }
        // A key press restarts the blink, as in VTE.
        self.blink_start = crate::motion::current();
        self.blink_task = None;
        // Any key typed into the pane answers its program's bell or notification, whether the key goes to the
        // program or stays in the command input.
        let (seen, answered) = self.attention.get();
        if answered != Some(seen) {
            self.attention.set((seen, Some(seen)));
            self.side_rev.fetch_add(1, Ordering::Release);
            cx.emit(PaneEvent::Answered);
        }
        let keystroke = &event.keystroke;
        let m = &keystroke.modifiers;
        if m.control && m.shift && !m.alt {
            match keystroke.key.as_str() {
                "c" => {
                    self.copy_selection(cx);
                    cx.stop_propagation();
                    return;
                }
                "v" => {
                    self.paste_clipboard(cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }
        if m.control && !m.alt {
            let step = match keystroke.key.as_str() {
                "=" | "+" => Some(1.0),
                "-" => Some(-1.0),
                "0" => Some(0.0),
                _ => None,
            };
            if let Some(step) = step {
                self.zoom_by(step, cx);
                cx.stop_propagation();
                return;
            }
        }
        if m.shift
            && !m.control
            && !m.alt
            && !m.platform
            && let Some(scroll) = self.history_key(keystroke.key.as_str())
        {
            // The planted fault leaves the view where it is, the key used up as before.
            if !self.record.faults().scroll_keys_dead() {
                self.scroll_history(scroll, cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.history_grab(keystroke, cx) {
            return;
        }
        if self.input_takes_keys() {
            self.input_key(keystroke, cx);
            return;
        }
        if let Some(bytes) = keys::bytes_for(keystroke, self.modes().1, self.keyboard()) {
            self.trace.borrow_mut().key_event();
            self.program_keys(&bytes);
            if self.send(&bytes) {
                cx.notify();
            }
            cx.stop_propagation();
        }
    }

    /// The history scroll a Shift key asks for, as in VTE: Shift+Page Up and Page Down move a page, Shift+Home and
    /// End go to the oldest and newest rows. None leaves the key to the program or the command input: on the
    /// alternate screen (there is no history; less and vim read these keys), and for Shift+Home and End while the
    /// command input holds text, where they select to the start or end of the line.
    fn history_key(&self, key: &str) -> Option<HistoryScroll> {
        let alternate = self
            .snapshot
            .as_ref()
            .is_none_or(|s| s.modes & MODE_ALT_SCREEN != 0);
        if alternate {
            return None;
        }
        let editing = self.input_takes_keys() && !self.input_is_empty();
        match key {
            "pageup" => Some(HistoryScroll::PageUp),
            "pagedown" => Some(HistoryScroll::PageDown),
            "home" if !editing => Some(HistoryScroll::Oldest),
            "end" if !editing => Some(HistoryScroll::Newest),
            _ => None,
        }
    }

    /// Moves the view through the history, a page at a time (the screen's rows, as VTE pages). In the command input's
    /// layout the wheel's lift at the top of the history is used
    /// up first, so a page up there shows the rows the lift held back.
    fn scroll_history(&mut self, scroll: HistoryScroll, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let page = i32::try_from(snapshot.rows.max(1)).unwrap_or(i32::MAX);
        let above = i32::try_from(snapshot.history.saturating_sub(snapshot.display_offset))
            .unwrap_or(i32::MAX);
        let back = i32::try_from(snapshot.display_offset).unwrap_or(i32::MAX);
        let delta = match scroll {
            HistoryScroll::PageUp if self.lift_by_wheel(page as f32) => 0,
            HistoryScroll::PageUp => page,
            HistoryScroll::PageDown if self.lift_by_wheel(-(page as f32)) => 0,
            HistoryScroll::PageDown => -page,
            HistoryScroll::Oldest => above,
            HistoryScroll::Newest => {
                self.lift = 0.0;
                -back
            }
        };
        self.history_follow_server();
        if delta != 0
            && let Err(error) = self.client.scroll(&self.tab, delta)
        {
            self.say_failed("scrolling", &error.message);
        }
        cx.notify();
    }

    fn top_line(&self) -> i64 {
        self.snapshot
            .as_ref()
            .map_or(0, |s| s.history as i64 - s.display_offset as i64)
    }

    fn pos_at(&self, x: Pixels, y: Pixels) -> (Pos, usize, usize) {
        let m = self.metrics.get();
        // While the history glides the rows are drawn `shift` lower than their places on the grid.
        let y = y - self.history_shift_logical();
        let (row, col, right) = m.cell_at(x, y);
        let row = self
            .row_at(f32::from(y) * m.scale - m.origin_y)
            .unwrap_or(row);
        let row = self.history_row(row);
        (
            Pos {
                line: self.top_line() + row as i64,
                col,
                right,
            },
            row,
            col,
        )
    }

    fn mods(modifiers: Modifiers) -> Mods {
        Mods {
            shift: modifiers.shift,
            alt: modifiers.alt,
            ctrl: modifiers.control,
        }
    }

    /// Runs a mouse handler; with the planted fault `mouse-passes-through` the close question's block does not
    /// hold back what it sends.
    fn with_mouse<R>(&mut self, handler: impl FnOnce(&mut Self) -> R) -> R {
        let blocked = self.blocked;
        if self.mouse_open {
            self.blocked = false;
        }
        let result = handler(self);
        self.blocked = blocked;
        result
    }

    /// Whether the program gets this mouse event (Shift keeps the mouse for selecting, as in VTE).
    fn reports(&self, modifiers: Modifiers) -> bool {
        mouse::reporting(self.modes().0) && !modifiers.shift
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.keys_fresh = true;
        // A click in the terminal gives the program the keyboard; an open compose box stays without it.
        self.compose_click_outside();
        self.input_release();
        let (pos, row, col) = self.pos_at(event.position.x, event.position.y);
        let button = match event.button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 3,
            MouseButton::Navigate(_) => return,
        };
        if self.reports(event.modifiers) {
            if let Some(bytes) = mouse::report(
                self.modes().0,
                button,
                Self::mods(event.modifiers),
                col,
                row,
                false,
                false,
            ) {
                self.send(&bytes);
            }
            self.reporting_button = Some((button, (row, col)));
            return;
        }
        match button {
            // Ctrl+click on a `path:line` opens it (a plain click under the planted fault `path-click-no-ctrl`);
            // anywhere else Ctrl+drag still selects a rectangle.
            1 if (event.modifiers.control || self.record.faults().path_click_no_ctrl())
                && let Some(link) = self.path_link_at(row, col) =>
            {
                cx.emit(PaneEvent::OpenPath(link));
            }
            1 => {
                let kind = match self.clicks.press(Instant::now(), pos.line, pos.col) {
                    2 => Kind::Word,
                    3 => Kind::Line,
                    _ => Kind::Char,
                };
                self.selection = Some(Selection::new(kind, event.modifiers.control, pos));
                self.selecting = true;
                cx.notify();
            }
            2 => {
                if let Some(text) = cx.read_from_primary().and_then(|item| item.text()) {
                    self.paste(&text, cx);
                }
            }
            _ => cx.emit(PaneEvent::Menu(event.position)),
        }
    }

    /// The `path:line` link in the word at screen row `row`, column `col`, if that word is one.
    fn path_link_at(&self, row: usize, col: usize) -> Option<boltty_state::path_link::PathLink> {
        let snapshot = self.snapshot.as_deref()?;
        if row >= snapshot.rows {
            return None;
        }
        let start = row * snapshot.cols;
        let cells = snapshot.cells.get(start..start + snapshot.cols)?;
        let chars: Vec<char> = cells.iter().map(|cell| cell.ch).collect();
        boltty_state::path_link::link_at(&chars, col)
    }

    /// Ctrl+Shift+C: the selection to the clipboard.
    pub fn copy_selection(&self, cx: &mut App) {
        if let (Some(selection), Some(snapshot)) = (&self.selection, &self.snapshot) {
            cx.write_to_clipboard(ClipboardItem::new_string(selection.text(snapshot)));
        }
    }

    /// Ctrl+Shift+V: the clipboard to the program, or to the command input while it takes keys.
    pub fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.paste(&text, cx);
        }
        cx.notify();
    }

    /// A middle click in the command input: the primary selection into the input, as a middle click on the output
    /// pastes it.
    pub fn paste_primary(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_primary().and_then(|item| item.text()) {
            self.paste(&text, cx);
        }
        cx.notify();
    }

    /// Selects the whole screen and makes it the primary selection, as a drag over it would.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        if snapshot.rows == 0 || snapshot.cols == 0 {
            return;
        }
        let top = self.top_line();
        let mut selection = Selection::new(
            Kind::Char,
            false,
            Pos {
                line: top,
                col: 0,
                right: false,
            },
        );
        selection.head = Pos {
            line: top + snapshot.rows as i64 - 1,
            col: snapshot.cols - 1,
            right: true,
        };
        cx.write_to_primary(ClipboardItem::new_string(selection.text(&snapshot)));
        self.selection = Some(selection);
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.selection = None;
        cx.notify();
    }

    /// What the pane's menu offers for a point in the window: the web address under it, the finished command block
    /// under it, and whether the pane holds a selection with text in it.
    pub fn menu_context(&self, at: Point<Pixels>) -> MenuContext {
        let has_text = |snapshot: &TerminalSnapshot| {
            self.selection
                .as_ref()
                .is_some_and(|selection| !selection.text(snapshot).is_empty())
        };
        let Some(snapshot) = self.snapshot.as_deref() else {
            return MenuContext::default();
        };
        let (_, row, col) = self.pos_at(at.x, at.y);
        let link = boltty_client::window_tools::url_at(snapshot, row, col)
            .map(|hit| hit.url)
            .filter(|url| boltty_client::window_tools::valid_url(url));
        let block = boltty_state::blocks::matched_blocks(snapshot, &self.blocks)
            .into_iter()
            .find(|card| !card.running && card.first_row <= row && row <= card.last_row)
            .map(|card| Block {
                id: card.id,
                command: card.command.trim().to_owned(),
            });
        MenuContext {
            link,
            block,
            selection: has_text(snapshot),
            ..MenuContext::default()
        }
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (pos, row, col) = self.pos_at(event.position.x, event.position.y);
        // The block under the pointer shows its actions (not while a button is held for a selection or a report).
        if event.pressed_button.is_none() {
            self.hover_row(Some(row), cx);
        }
        if let Some((button, last)) = self.reporting_button {
            let modes = self.modes().0;
            if last != (row, col) && mouse::reports_motion(modes, true) {
                if let Some(bytes) = mouse::report(
                    modes,
                    button,
                    Self::mods(event.modifiers),
                    col,
                    row,
                    true,
                    false,
                ) {
                    self.send(&bytes);
                }
                self.reporting_button = Some((button, (row, col)));
            }
            return;
        }
        // Mode 1003 reports motion with no button held too, once per new cell, as button 0 (as xterm and VTE).
        if event.pressed_button.is_none()
            && self.reports(event.modifiers)
            && mouse::reports_motion(self.modes().0, false)
            && self.motion_cell != Some((row, col))
        {
            self.motion_cell = Some((row, col));
            if let Some(bytes) = mouse::report(
                self.modes().0,
                0,
                Self::mods(event.modifiers),
                col,
                row,
                true,
                false,
            ) {
                self.send(&bytes);
            }
            return;
        }
        if self.selecting
            && event.pressed_button == Some(MouseButton::Left)
            && let Some(selection) = &mut self.selection
        {
            selection.head = pos;
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let (_, row, col) = self.pos_at(event.position.x, event.position.y);
        if let Some((button, _)) = self.reporting_button.take() {
            if let Some(bytes) = mouse::report(
                self.modes().0,
                button,
                Self::mods(event.modifiers),
                col,
                row,
                false,
                true,
            ) {
                self.send(&bytes);
            }
            return;
        }
        if self.selecting {
            self.selecting = false;
            // A finished selection becomes the primary selection, as on every X11 terminal.
            let text = self
                .selection
                .as_ref()
                .zip(self.snapshot.as_ref())
                .map(|(s, snapshot)| s.text(snapshot));
            match text {
                Some(text) if !text.is_empty() => {
                    cx.write_to_primary(ClipboardItem::new_string(text));
                }
                _ => self.selection = None,
            }
            cx.notify();
        }
    }

    fn on_scroll(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let wheel = crate::smooth_scroll::delta(event);
        // Ctrl+wheel zooms, as in Ptyxis with enable-zoom-scroll-ctrl: one step per event.
        if event.modifiers.control {
            let lines = match wheel {
                ScrollDelta::Lines(delta) => delta.y,
                ScrollDelta::Pixels(delta) => f32::from(delta.y),
            };
            if lines != 0.0 {
                self.zoom_by(lines.signum(), cx);
            }
            return;
        }
        let m = self.metrics.get();
        let smooth = self.history_glides(window);
        // With smooth scrolling a touchpad moves the history by its own pixels; it settles on a whole line once it
        // rests. A program that takes the wheel still gets whole notches.
        if smooth
            && let ScrollDelta::Pixels(pixels) = wheel
            && self.history_takes_wheel(event.modifiers, f32::from(pixels.y) > 0.0)
        {
            self.touch_history(f32::from(pixels.y) * m.scale);
            cx.notify();
            return;
        }
        self.wheel_rest += wheel_notches(wheel, m.scale, m.line_height);
        let notches = self.wheel_rest.trunc();
        self.wheel_rest -= notches;
        if notches == 0.0 {
            return;
        }
        let up = notches > 0.0;
        let (modes, app_cursor) = self.modes();
        let (_, row, col) = self.pos_at(event.position.x, event.position.y);
        for _ in 0..notches.abs() as usize {
            if self.reports(event.modifiers) {
                let button = if up { 4 } else { 5 };
                if let Some(bytes) = mouse::report(
                    modes,
                    button,
                    Self::mods(event.modifiers),
                    col,
                    row,
                    false,
                    false,
                ) {
                    self.send(&bytes);
                }
            } else if let Some(bytes) = mouse::wheel_keys(modes, app_cursor, m.rows, up) {
                self.send(&bytes);
            } else if !self.lift_by_wheel(if up { WHEEL_LINES } else { -WHEEL_LINES }) {
                let delta = if up {
                    WHEEL_LINES as i32
                } else {
                    -(WHEEL_LINES as i32)
                };
                if smooth {
                    // The next frame glides there, telling the server each whole line it passes.
                    self.wheel_history(i64::from(delta));
                } else {
                    if let Err(error) = self.client.scroll(&self.tab, delta) {
                        self.say_failed("scrolling", &error.message);
                    }
                    self.jumped_history(delta);
                }
            }
        }
        cx.notify();
    }

    fn cursor_bounds(&self) -> Option<Bounds<Pixels>> {
        let snapshot = self.snapshot.as_ref()?;
        let (row, col) = snapshot.cursor?;
        let m = self.metrics.get();
        let x = (m.origin_x + col as f32 * m.cell_width) / m.scale;
        let y = (m.origin_y + self.row_offset(row)) / m.scale;
        Some(Bounds::new(
            point(px(x), px(y)),
            size(px(m.cell_width / m.scale), px(m.line_height / m.scale)),
        ))
    }
}

impl TerminalPane {}

impl Render for TerminalPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.shows_agent() {
            return self.agent_element(window, cx);
        }
        self.agent_landmarks_absent();
        let selection = match (&self.selection, &self.snapshot) {
            (Some(selection), Some(snapshot)) => {
                let top = self.top_line();
                selection
                    .spans(snapshot)
                    .into_iter()
                    .filter_map(|(line, start, end)| {
                        let row = line - top;
                        (row >= 0 && (row as usize) < snapshot.rows).then_some((
                            row as usize,
                            start,
                            end,
                        ))
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        self.history_frame(window);
        let drawn = self.blocks_drawn(window, cx);
        // While the history glides, the rows and what is drawn with them sit `shift` device px lower.
        let tops = self.shifted_tops(drawn.tops, drawn.snapshot.as_deref());
        let underlay = drawn.underlay.map(|layer| self.shifted_layer(layer));
        let overlay = drawn.overlay.map(|layer| self.shifted_layer(layer));
        // Asked every frame: it also wakes the pane for the next blink, for the cursor and the input's caret alike.
        let blink_on = self.caret_on(cx);
        let mut grid = GridElement {
            pane: cx.entity(),
            snapshot: drawn.snapshot,
            tops,
            images: Some(self.image_look()),
            palette: self.palette.clone(),
            text: self.text.clone(),
            selection,
            found: self.found_fills(),
            focus: self.focus.clone(),
            metrics: self.metrics.clone(),
            // The command input has the caret while it takes keys; the shell's empty prompt shows none.
            show_cursor: !self.input_takes_keys() && (!self.focus.is_focused(window) || blink_on),
        };
        // Copy mode draws its own rows, selection, matches and cursor in the grid's place (pane/copy.rs).
        if let Some(copy) = self.copy_grid() {
            grid.snapshot = Some(copy.snapshot);
            grid.tops = None;
            grid.images = None;
            grid.selection = copy.selection;
            grid.found = copy.found;
            grid.show_cursor = true;
        }
        let copy_overlay = self.copy_overlay();
        // The pointer shows where a click goes: the arrow while the program gets the mouse, the I-beam while a drag
        // selects text (Shift takes the mouse back for selecting, as `reports` says).
        let cursor = if self.reports(window.modifiers()) && !self.record.faults().mouse_mode_ibeam()
        {
            CursorStyle::Arrow
        } else {
            CursorStyle::IBeam
        };
        div()
            .id(gpui::SharedString::from(format!("pane-{}", self.tab)))
            .size_full()
            .cursor(cursor)
            // Shift changes where a click goes, so the pointer's shape follows it at once.
            .on_modifiers_changed(cx.listener(|pane, _: &gpui::ModifiersChangedEvent, _, cx| {
                if mouse::reporting(pane.modes().0) {
                    cx.notify();
                }
            }))
            .track_focus(&self.focus)
            .key_context("Terminal")
            .on_key_down(cx.listener(Self::on_key_down))
            // The pointer leaving the pane hides the block actions it showed.
            .on_hover(cx.listener(|pane, hovered: &bool, _, cx| {
                if !*hovered {
                    pane.hover_left(cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.with_mouse(|this| this.on_mouse_down(event, window, cx))
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|this, event, window, cx| {
                    this.with_mouse(|this| this.on_mouse_down(event, window, cx))
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, window, cx| {
                    this.with_mouse(|this| this.on_mouse_down(event, window, cx))
                }),
            )
            .on_mouse_move(cx.listener(|this, event, window, cx| {
                this.with_mouse(|this| this.on_mouse_move(event, window, cx))
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    this.with_mouse(|this| this.on_mouse_up(event, window, cx))
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|this, event, window, cx| {
                    this.with_mouse(|this| this.on_mouse_up(event, window, cx))
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, event, window, cx| {
                    this.with_mouse(|this| this.on_mouse_up(event, window, cx))
                }),
            )
            .on_scroll_wheel(cx.listener(|this, event, window, cx| {
                this.with_mouse(|this| this.on_scroll(event, window, cx))
            }))
            .relative()
            // Card header bands go under the grid's text (and its images); frames and badges over it.
            .children(underlay)
            .child(grid)
            .children(overlay)
            .children(
                self.actions_bar(window, cx)
                    .map(|bar| self.shifted_layer(bar)),
            )
            .children(
                self.text_landmark(window)
                    .map(|mark| self.shifted_layer(mark)),
            )
            .children(self.found_landmark())
            .children(copy_overlay)
            .children(self.notice.clone().map(|notice| {
                // The line's words go into the control record too (landmark `pane-notice`), for the gates.
                self.record
                    .set_landmark_text("pane-notice", 0, notice.clone());
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .p(px(t::SPACE_8))
                    .bg(colour(self.palette.background))
                    .text_color(colour(self.palette.foreground))
                    .child(self.record.landmark("pane-notice", 0))
                    .child(notice)
            }))
            .into_any_element()
    }
}

impl EntityInputHandler for TerminalPane {
    fn text_for_range(
        &mut self,
        _range: Range<usize>,
        _adjusted: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|text| 0..text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
        self.marked = None;
    }

    fn replace_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Committed text from the input method (or a plain key): an open compose box with the keyboard takes it,
        // then the command input while it takes keys, else the program reads it as typed.
        let had_marked = self.marked.take().is_some();
        if self.compose_takes_text(window) {
            self.compose_insert(text, cx);
            return;
        }
        let first = std::mem::take(&mut self.keys_fresh);
        if self.input_takes_keys() && !(first && self.record.faults().first_key_to_shell()) {
            self.input_text(text, cx);
            return;
        }
        self.trace.borrow_mut().key_event();
        if self.send(text.as_bytes()) || had_marked {
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.marked = (!new_text.is_empty()).then(|| new_text.to_owned());
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // The input method's window opens at the cursor.
        self.cursor_bounds()
    }

    fn character_index_for_point(
        &mut self,
        _point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

impl GridOwner for TerminalPane {
    fn fit(&mut self, rows: usize, cols: usize, _cx: &mut Context<Self>) {
        TerminalPane::fit(self, rows, cols);
    }
}

impl gpui::Focusable for TerminalPane {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What a notice about something the person asked for says when its connection closed under it, or None for any other
/// notice. Whether the server still did it is not known: the connection can close after it was asked and before it
/// answers.
pub fn cut_off(said: &str) -> Option<String> {
    let what = boltty_api::before_connection_closed(said)?;
    let (the, it) = if what.is_empty() { ("The", "what you asked for") } else { ("the", "it") };
    Some(format!("{what}{the} connection to the session server closed just then, so {it} may not have been done"))
}

#[cfg(test)]
// The notch counts compared are exact in binary: whole numbers from whole-number inputs.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;
    use gpui::{point, px};

    #[test]
    fn an_action_the_connection_cut_off_says_so() {
        assert_eq!(
            cut_off("closing the pane: Connection closed").as_deref(),
            Some("closing the pane: the connection to the session server closed just then, so it may not have been done")
        );
        assert_eq!(
            cut_off("Connection closed").as_deref(),
            Some("The connection to the session server closed just then, so what you asked for may not have been done")
        );
        assert_eq!(cut_off("closing the pane: no such pane"), None);
    }

    #[test]
    fn one_wheel_notch_is_one_notch() {
        // gpui-ce reports one notch up as three lines; a mouse program must get one wheel report for it.
        assert_eq!(
            wheel_notches(ScrollDelta::Lines(point(0.0, 3.0)), 1.0, 19.0),
            1.0
        );
        assert_eq!(
            wheel_notches(ScrollDelta::Lines(point(0.0, -6.0)), 1.5, 29.0),
            -2.0
        );
        // A touchpad's 57 device pixels at 19 px rows are three rows of history, one notch.
        assert_eq!(
            wheel_notches(ScrollDelta::Pixels(point(px(0.0), px(57.0))), 1.0, 19.0),
            1.0
        );
    }
}
