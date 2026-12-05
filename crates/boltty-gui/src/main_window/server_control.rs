//! The window and its session server.
//!
//! Restart session server and Stop session server (in the command palette and the app menu) ask first, in the close
//! question's card: "This ends N shells and agents.", with Keep it holding the keyboard, so Enter and Escape keep.
//! Restart stops the server as `boltty-gui server stop` does, starts a new one from this program as a window does,
//! and comes back on it with one new tab. Stop leaves the window without a server; its editor tabs stay.
//!
//! The window also follows its server by itself: when the server goes away (stopped from the command line, or by
//! another window), the window says so and looks for the next server at the same socket every [`WATCH_EVERY`],
//! without starting one. Once a new server answers, the window connects to it, opens one new tab there (unless
//! another window already did) and says so; the old server's panes are gone. A connection that broke while its server
//! still runs (a request that timed out) is replaced quietly.

use std::{path::PathBuf, time::Duration};

use boltty_api::Client;
use boltty_state::keys::{Chord, Key, Mods};
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, KeyDownEvent, ParentElement, Styled, Task,
    Window, div, px,
};
use serde_json::{Value, json};

use super::{
    MainWindow, SCREEN, chord_of,
    close_question::{ASK_IDS, CARD_WIDTH, GROUP},
};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    controls::{Control, Kind, interface_font},
    server_command, tokens as t,
};

/// How often the window checks that its server still answers, and looks for a new one while it has none.
const WATCH_EVERY: Duration = Duration::from_millis(500);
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

/// The open question before a restart or a stop.
pub(super) struct ServerAsk {
    restart: bool,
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

/// The process ID a server's hello names.
fn hello_pid(hello: &Value) -> Option<u32> {
    hello["server_pid"]
        .as_u64()
        .and_then(|pid| u32::try_from(pid).ok())
}

impl MainWindow {
    /// The watch over the window's server (see the module's comment). The planted fault `window-no-reconnect` leaves a
    /// window without its server for good.
    pub(super) fn watch_server(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(WATCH_EVERY).await;
                let Ok((client, socket, pid, busy, off)) = this.update(cx, |this, _| {
                    (
                        this.client.clone(),
                        this.server.socket.clone(),
                        this.server.pid,
                        this.server.busy,
                        this.kit.record().faults().window_no_reconnect(),
                    )
                }) else {
                    return;
                };
                if busy || off {
                    continue;
                }
                if !client.is_closed() {
                    if pid.is_none() {
                        let hello = cx
                            .background_executor()
                            .spawn(async move { client.exchange(3, "hello", &json!({})) })
                            .await;
                        if let Ok(hello) = hello {
                            let _ = this.update(cx, |this, _| this.server.pid = hello_pid(&hello));
                        }
                    }
                    continue;
                }
                let found = cx
                    .background_executor()
                    .spawn(async move {
                        let client = Client::connect_owner(&socket).ok()?;
                        let hello = client.exchange(3, "hello", &json!({})).ok()?;
                        Some((client, hello))
                    })
                    .await;
                let applied = this.update_in(cx, |this, window, cx| {
                    if this.server.busy {
                        return;
                    }
                    match found {
                        // The same server: only the connection had broken.
                        Some((client, hello))
                            if this.server.pid.is_some()
                                && hello_pid(&hello) == this.server.pid =>
                        {
                            this.use_client(client, cx);
                        }
                        Some((client, hello)) => this.adopt_server(client, &hello, window, cx),
                        None if !this.server.lost => {
                            this.server.lost = true;
                            this.notice = Some(LOST_TEXT.to_owned());
                            cx.notify();
                        }
                        None => {}
                    }
                });
                if applied.is_err() {
                    return;
                }
            }
        })
    }

    /// Talks to the server through `client` from now on: the window's requests, and the clipboard bridge's.
    fn use_client(&mut self, client: Client, cx: &mut Context<Self>) {
        self.client = client;
        self.restart_clipboard(cx);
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
        self.use_client(client, cx);
        self.server.pid = hello_pid(hello);
        self.server.lost = false;
        self.agents_stopped = false;
        self.held_access = None;
        self.finished = None;
        let opened = self.first_tab_on_new_server(window, cx);
        let version = server_command::hello_version(hello);
        self.notice = Some(match opened {
            Ok(()) => format!(
                "Session server restarted (version {version}): the old server's shells and agents have ended."
            ),
            Err(why) => {
                format!("Session server restarted (version {version}), but no tab opened: {why}")
            }
        });
        self.after_change(window, cx);
    }

    /// One new tab on a server without tabs, under the windows' startup lock, so two windows open one between them.
    fn first_tab_on_new_server(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let _guard = boltty_core::platform::StartupLock::acquire(&self.server.socket)
            .map_err(|e| format!("cannot lock window startup: {e}"))?;
        let tabs = self
            .client
            .tab_ids()
            .map_err(|e| format!("listing the new server's tabs: {}", e.message))?;
        if tabs.is_empty() {
            let focused = self.focused_pane(window, cx);
            let (rows, cols) = self.pane_size(focused.as_deref(), cx);
            self.spawn_terminal(None, rows, cols)?;
        }
        Ok(())
    }

    /// Restart session server (`restart`) or Stop session server, from the palette or the app menu: asks first
    /// while the server holds panes. Without a server there is nothing to end, and it acts at once. The planted fault
    /// `palette-no-ask` never asks.
    pub(super) fn ask_server(
        &mut self,
        restart: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.asking() || self.server.busy {
            return;
        }
        let gone = self.server.lost || self.client.is_closed();
        if gone || self.kit.record().faults().palette_no_ask() {
            self.server_action(restart, window, cx);
            return;
        }
        let panes = self.client.tab_ids().map_or(0, |tabs| tabs.len());
        self.server_ask = Some(ServerAsk {
            restart,
            panes,
            focus_wanted: true,
        });
        self.block_panes(true, cx);
        cx.notify();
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
        self.server_action(ask.restart, window, cx);
    }

    /// Stops the server (when one runs) and, for a restart, starts a new one and moves the window onto it.
    fn server_action(&mut self, restart: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.server.busy = true;
        self.notice = Some(
            if restart {
                "Restarting the session server\u{2026}"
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
                    let stopped = match server_command::running(&socket)? {
                        Some(server) => server_command::stop(server, &socket).map(|()| true)?,
                        None => false,
                    };
                    if !restart {
                        return Ok((stopped, None));
                    }
                    let started = server_command::start(&socket, config.as_deref(), overrides)?;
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
                                server_command::NONE_RUNNING
                            }
                            .to_owned(),
                        );
                    }
                    Err(why) => {
                        let what = if restart { "restarting" } else { "stopping" };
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
        // A button takes Space, which the window's chords leave out: it is the plain space here.
        let modifiers = &event.keystroke.modifiers;
        let chord = chord_of(&event.keystroke).or_else(|| {
            (event.keystroke.key == "space").then(|| {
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
        cx.defer_in(window, |this, window, cx| {
            this.kit.focus_first(SCREEN, GROUP, window, cx);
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
        let title = if ask.restart {
            "Restart the session server?"
        } else {
            "Stop the session server?"
        };
        let text = ends_text(ask.panes);
        let keep = {
            let entity = cx.entity();
            Control::new(Kind::Button, ASK_IDS, "Keep it")
                .group(GROUP)
                .primary()
                .on_click(move |window, cx| {
                    entity.update(cx, |this, cx| this.keep_server(window, cx));
                })
        };
        let confirm = {
            let entity = cx.entity();
            let label = if ask.restart {
                "Restart server"
            } else {
                "Stop server"
            };
            Control::new(Kind::Button, ASK_IDS + 1, label)
                .group(GROUP)
                .on_click(move |window, cx| {
                    entity.update(cx, |this, cx| this.confirm_server(window, cx));
                })
        };
        let card = div()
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
                    .child(title),
            )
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
                    .child(self.kit.build(SCREEN, keep, window, cx))
                    .child(self.kit.build(SCREEN, confirm, window, cx)),
            )
            .child(
                record.landmark_with_fields(
                    "close-question",
                    0,
                    json!({"title": title, "text": text, "rows": []})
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
