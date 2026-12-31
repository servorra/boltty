//! Dragging a tab from one window's side tabs to another window of the same server (Wayland and X11).
//!
//! The source: a side-tab drag of a tab that leaves the window becomes a platform drag. The window asks its server for
//! a single-use token for the tab (`tab_drag_token`) and offers `{instance, window, tab, token}` as JSON under
//! [`MIME`]. A drop on another window moves the tab, which is the target's doing. Dropped where no Boltty window takes
//! it, the tab moves to a new window, unless it is the only one here. Esc, or a Boltty window that refuses the drop,
//! changes nothing. A desktop that does not tell a drop on nothing from Esc ends both as a cancel.
//!
//! The target: a window takes such a drag only from its own server (the `instance`, a hash of the server's socket
//! path, matches its own) and only while it holds a window group. Over the side tabs it shows the drop line and the
//! tab lands there; anywhere else in the window it joins as the last tab. The move is `tab_move` with the token, so a
//! drag another program made up cannot move anything.
//!
//! A project's header dragged out of the window goes the same way under [`PROJECT_MIME`], with all its tabs and a token for
//! them (`tabs_drag_token`) that has the project's files tied to it (project_move.rs). Over another window's side tabs
//! the line lies between that window's projects; a window that has tabs of the same project shows that project's edge
//! instead, which the tabs join.
//!
//! A source window whose last tab left this way quits, as any window does whose group the server removed
//! (`window_gone`).

use std::{
    path::{Path, PathBuf},
    sync::Once,
};

use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, DragOutcome, ExternalData, ExternalDragPayload,
    FileDropEvent, IntoElement, MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, Styled, Window, canvas, deferred, div, px,
};
use serde_json::{Value, json};

use super::{MainWindow, drag::Drag, side_drag::Moving};
use crate::control_look::paint;

/// The MIME type of a tab dragged between Boltty windows.
pub(super) const MIME: &str = "application/x-boltty-tab-drag";
/// The MIME type of a project dragged between Boltty windows.
pub(super) const PROJECT_MIME: &str = "application/x-boltty-project-drag";
/// The edge around the project a dragged one joins: its landmark and its thickness.
const JOIN: &str = "side-project-join";
const JOIN_EDGE: f32 = 2.0;
/// The drop line's landmark, the same one an in-window drag draws.
const DROP_LINE: &str = "side-drop-line";
/// The drop line's thickness, in logical pixels.
const LINE: f32 = 2.0;

/// What a dragged tab carries between windows, as JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Payload {
    /// The server's instance: the first 16 hex digits of the SHA-256 of its socket path.
    instance: String,
    /// The source window's group.
    window: String,
    /// The tab, by its first pane.
    tab: String,
    /// The single-use token the source got for the tab.
    token: String,
}

impl Payload {
    fn to_bytes(&self) -> Vec<u8> {
        json!({"instance": self.instance, "window": self.window, "tab": self.tab, "token": self.token}).to_string().into_bytes()
    }

    /// The payload in `bytes`: None unless every field is a string.
    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        let field = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
        Some(Self { instance: field("instance")?, window: field("window")?, tab: field("tab")?, token: field("token")? })
    }
}

/// What a dragged project carries between windows, as JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProjectPayload {
    instance: String,
    window: String,
    /// The project's top folder.
    project: PathBuf,
    /// Its tabs in order, each by its first pane.
    tabs: Vec<String>,
    /// The single-use token for exactly these tabs.
    token: String,
}

impl ProjectPayload {
    fn to_bytes(&self) -> Vec<u8> {
        json!({
            "instance": self.instance,
            "window": self.window,
            "project": self.project,
            "tabs": self.tabs,
            "token": self.token,
        })
        .to_string()
        .into_bytes()
    }

    /// The payload in `bytes`: None unless every field has its type and there is a tab.
    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        let field = |name: &str| value.get(name).and_then(Value::as_str).map(str::to_owned);
        let tabs = value.get("tabs")?.as_array()?.iter().map(|tab| tab.as_str().map(str::to_owned));
        let tabs = tabs.collect::<Option<Vec<_>>>().filter(|tabs| !tabs.is_empty())?;
        Some(Self {
            instance: field("instance")?,
            window: field("window")?,
            project: PathBuf::from(field("project")?),
            tabs,
            token: field("token")?,
        })
    }
}

/// What is dragged between windows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Load {
    Tab(Payload),
    Project(ProjectPayload),
}

impl Load {
    fn read(data: &ExternalData) -> Option<Self> {
        if data.mime == PROJECT_MIME {
            ProjectPayload::from_bytes(&data.bytes).map(Self::Project)
        } else {
            Payload::from_bytes(&data.bytes).map(Self::Tab)
        }
    }

    fn instance(&self) -> &str {
        match self {
            Self::Tab(payload) => &payload.instance,
            Self::Project(payload) => &payload.instance,
        }
    }
}

/// What this window is dragging out now.
enum Outgoing {
    /// A tab, by its first pane.
    Tab(String),
    /// A project, by its name and its top folder.
    Project { name: String, key: PathBuf },
}

/// How far outside the window, in logical pixels, a tab of the title bar has to be before it leaves: that strip lies at
/// the window's edge, and a tab dragged along it is only changing places.
const TOP_TAB_MARGIN: f32 = 40.0;

/// Something dragged in from another window, while it is over this one.
#[derive(Clone, Debug)]
struct Incoming {
    load: Load,
    /// The bytes it was read from, to tell one drag from the next.
    bytes: Vec<u8>,
    /// Whether this window takes it: same server, and this window holds a group.
    accepted: bool,
    /// Esc in this window refused it for the rest of its pass over the window.
    refused: bool,
    /// Over the side tabs: the line's box, and the tab (by first pane) it lands before; None before the end.
    line: Option<(Bounds<Pixels>, Option<String>)>,
    /// The box of this window's own part of a dragged project, which it joins.
    join: Option<Bounds<Pixels>>,
}

/// The window's part in drags between windows.
#[derive(Default)]
pub(super) struct WindowDrag {
    outgoing: Option<Outgoing>,
    incoming: Option<Incoming>,
}

/// The instance a drag names for the server at `socket`, as the server works it out from the same path.
fn instance_of(socket: &std::path::Path) -> String {
    let hash = boltty_model::sha256_hex(&socket.to_string_lossy());
    hash.get(..16).unwrap_or(&hash).to_owned()
}

/// Where among the side rows a drop at `y` lands: the drawn rows in order, each with its box. The line sits at the top
/// of the first row whose middle is below the pointer (the tab lands before it), else at the foot of the last row.
fn place_at(rows: &[(String, Bounds<Pixels>)], y: f32) -> Option<(Bounds<Pixels>, Option<String>)> {
    let (_, last) = rows.last()?;
    for (first_pane, row) in rows {
        let middle = f32::from(row.origin.y) + f32::from(row.size.height) / 2.0;
        if y < middle {
            let line = Bounds::new(row.origin, gpui::size(row.size.width, px(LINE)));
            return Some((line, Some(first_pane.clone())));
        }
    }
    let foot = gpui::point(last.origin.x, last.origin.y + last.size.height - px(LINE));
    Some((Bounds::new(foot, gpui::size(last.size.width, px(LINE))), None))
}

/// The control record's line for a platform drag this window started: `started` while it runs (no outcome), `ended`
/// with `dropped`, `cancelled` or `nowhere` once the platform said how it ended.
fn platform_drag_line(outgoing: &Outgoing, outcome: Option<DragOutcome>) -> Value {
    let (kind, name) = match outgoing {
        Outgoing::Tab(tab) => ("tab", tab),
        Outgoing::Project { name, .. } => ("project", name),
    };
    match outcome {
        None => json!({"record": "platform-drag", "state": "started", kind: name}),
        Some(outcome) => json!({
            "record": "platform-drag",
            "state": "ended",
            kind: name,
            "outcome": match outcome {
                DragOutcome::Dropped => "dropped",
                DragOutcome::Cancelled => "cancelled",
                DragOutcome::Nowhere => "nowhere",
            },
        }),
    }
}

impl MainWindow {
    /// What the drag in this window moves, once it may leave the window: a tab or project of the side tabs, or a tab of
    /// the title bar, and how far outside the pointer has to be.
    fn leaving_drag(&self) -> Option<(Moving, f32)> {
        match &self.drag {
            Some(Drag::Side(side)) if side.moved && !self.side_drag_cancelled() => Some((side.moving.clone(), 0.0)),
            Some(Drag::Tab { at, moved: true, .. }) => Some((Moving::Tab(self.tab_key(*at)?), TOP_TAB_MARGIN)),
            _ => None,
        }
    }

    /// A drag of a tab or project whose pointer left the window becomes a platform drag, where the platform can start
    /// one. True when it did: the in-window drag is over, and the platform has the pointer until the drag ends.
    pub(super) fn hand_drag_to_platform(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((moving, margin)) = self.leaving_drag() else {
            return false;
        };
        let viewport = window.viewport_size();
        let (x, y) = (f32::from(position.x), f32::from(position.y));
        let inside = x >= -margin
            && y >= -margin
            && x < f32::from(viewport.width) + margin
            && y < f32::from(viewport.height) + margin;
        if inside {
            return false;
        }
        let Some(own) = self.windows.own.clone() else {
            return false;
        };
        let tab = match moving {
            Moving::Tab(tab) => tab,
            Moving::Project(Some(key)) => return self.hand_project_to_platform(&key, own, window, cx),
            Moving::Project(None) => return false,
        };
        let Ok(reply) = crate::request_log::exchange(
            &self.client,
            3,
            "tab_drag_token",
            &json!({"tab_id": tab}),
        ) else {
            return false;
        };
        let (Some(token), Some(instance)) = (reply["token"].as_str(), reply["instance"].as_str()) else {
            return false;
        };
        let payload = Payload {
            instance: instance.to_owned(),
            window: own,
            tab: tab.clone(),
            token: token.to_owned(),
        };
        let bytes = payload.to_bytes();
        let held = self.drag.take();
        if window.start_platform_drag(ExternalDragPayload::Data { mime: MIME.to_owned(), bytes }) {
            let outgoing = Outgoing::Tab(tab);
            self.kit.record().theme(platform_drag_line(&outgoing, None));
            self.window_drag.outgoing = Some(outgoing);
            if matches!(held, Some(Drag::Tab { .. })) {
                // The places it passed in the title bar on its way out are the tabs' order now.
                self.act(window, cx, |this, _, _| this.save());
            }
            true
        } else {
            // The platform cannot start a drag now: the drag stays in the window, refused outside it.
            self.drag = held;
            false
        }
    }

    /// A project's header dragged out of the window: its files are opened once more to see that another window can,
    /// then handed to the server under the drag's token. When one cannot be opened the drag ends here and the banner
    /// says why. True when the in-window drag is over.
    fn hand_project_to_platform(&mut self, key: &Path, own: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.projects_move() {
            return false;
        }
        let packed = match self.pack_project(key, false, window.press_serial(), cx) {
            Ok(packed) => packed,
            Err(why) => {
                self.drag = None;
                let name = self.project_label(key, cx);
                self.project_stays(&name, &why, cx);
                return true;
            }
        };
        let token = self.client.parcel_put(&packed.text).and_then(|parcel| {
            crate::request_log::exchange(&self.client, 3, "tabs_drag_token", &json!({"tabs": packed.tabs, "parcel": parcel}))
        });
        let reply = match token {
            Ok(reply) => reply,
            Err(error) => {
                self.drag = None;
                self.project_stays(&packed.name, &error.message, cx);
                return true;
            }
        };
        let text = |name: &str| reply[name].as_str().unwrap_or_default().to_owned();
        let payload = ProjectPayload {
            instance: text("instance"),
            window: own,
            project: key.to_path_buf(),
            tabs: packed.tabs.clone(),
            token: text("token"),
        };
        let held = self.drag.take();
        let data = ExternalDragPayload::Data { mime: PROJECT_MIME.to_owned(), bytes: payload.to_bytes() };
        if !window.start_platform_drag(data) {
            self.drag = held;
            return false;
        }
        self.set_away(&packed);
        let outgoing = Outgoing::Project { name: packed.name, key: key.to_path_buf() };
        self.kit.record().theme(platform_drag_line(&outgoing, None));
        self.window_drag.outgoing = Some(outgoing);
        true
    }

    /// Esc during a drag between windows, in whichever window has the keyboard: the window dragging a tab out cancels
    /// the drag; a window a tab is dragged into refuses it, so the release there drops nothing and the drag ends as
    /// cancelled. The planted `drag-cancel-still-moves` lets the window a tab is dragged into ignore it. True when the
    /// key was taken.
    pub(super) fn platform_drag_escape(&mut self, window: &mut Window) -> bool {
        if self.window_drag.outgoing.is_some() {
            window.cancel_platform_drag();
            return true;
        }
        let still = self.kit.record().faults().is("drag-cancel-still-moves");
        let Some(incoming) = self.window_drag.incoming.as_mut() else {
            return false;
        };
        if !still {
            incoming.refused = true;
            incoming.line = None;
            incoming.join = None;
            window.set_external_drop_accepted(false);
        }
        true
    }

    /// The drag this window started ended. A drop moved the tab or project (the target did it); a cancel or a refused
    /// drop changes nothing; dropped on nothing it moves to a new window, unless it is all this window has. The planted
    /// `drop-on-nothing-ignored` leaves it here, `drag-cancel-tears-off` takes a cancel for a drop on nothing.
    fn outgoing_ended(&mut self, outcome: DragOutcome, window: &mut Window, cx: &mut Context<Self>) {
        let Some(outgoing) = self.window_drag.outgoing.take() else {
            return;
        };
        // Written first, so the line marks the moment the platform said the drag ended, before any fault acts.
        self.kit.record().theme(platform_drag_line(&outgoing, Some(outcome)));
        let faults = self.kit.record().faults();
        let tears_off = match outcome {
            DragOutcome::Nowhere => !faults.is("drop-on-nothing-ignored"),
            DragOutcome::Cancelled => faults.is("drag-cancel-tears-off"),
            DragOutcome::Dropped => false,
        };
        let tabs = 0..self.workspace.groups.len();
        match outgoing {
            Outgoing::Tab(tab) if tears_off && tabs.len() > 1 => self.tear_off_tab(tab, window, cx),
            Outgoing::Tab(_) => {}
            Outgoing::Project { key, .. } => {
                self.end_away(outcome == DragOutcome::Dropped, cx);
                self.after_window_change(window, cx);
                let all = tabs.into_iter().all(|tab| self.tab_project(tab).as_ref() == Some(&key));
                if tears_off && !all {
                    self.move_project_to_window(&key, None, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// A tab's drag from another window is over this one at `position`: whether this window takes it, and where.
    fn incoming_at(&mut self, data: &ExternalData, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let fresh = self
            .window_drag
            .incoming
            .as_ref()
            .is_none_or(|incoming| incoming.bytes != data.bytes);
        if fresh {
            let Some(load) = Load::read(data) else {
                window.set_external_drop_accepted(false);
                return;
            };
            let own = instance_of(self.server.socket());
            let other_ok = self.kit.record().faults().is("drag-accepts-other-instance");
            let accepted = self.windows.own.is_some() && (load.instance() == own || other_ok);
            let bytes = data.bytes.clone();
            self.window_drag.incoming = Some(Incoming { load, bytes, accepted, refused: false, line: None, join: None });
        }
        let project = match self.window_drag.incoming.as_ref().map(|incoming| &incoming.load) {
            Some(Load::Project(payload)) => Some(payload.project.clone()),
            _ => None,
        };
        let (line, join) = match project {
            None => (self.side_line_at(position), None),
            Some(key) => self.project_place(&key, position),
        };
        let Some(incoming) = self.window_drag.incoming.as_mut() else {
            return;
        };
        let takes = incoming.accepted && !incoming.refused;
        incoming.line = if takes { line } else { None };
        incoming.join = if takes { join } else { None };
        window.set_external_drop_accepted(takes);
        cx.notify();
    }

    /// Where project `key` lands for a pointer at `position`: the drop line with the tab it goes before, or the box of
    /// this window's own part of the project, which it joins wherever in the window it is dropped (the planted
    /// `project-join-apart` puts it beside that part instead).
    #[allow(clippy::type_complexity)]
    fn project_place(
        &self,
        key: &Path,
        position: Point<Pixels>,
    ) -> (Option<(Bounds<Pixels>, Option<String>)>, Option<Bounds<Pixels>>) {
        if !self.vertical() {
            return (None, None);
        }
        if !self.grouped() {
            return (self.side_line_at(position), None);
        }
        let here = (0..self.workspace.groups.len()).any(|tab| self.tab_project(tab).as_deref() == Some(key));
        if here && !self.kit.record().faults().is("project-join-apart") {
            return (None, self.project_box(key));
        }
        (self.arriving_project_at(key, position), None)
    }

    /// The drop line for a pointer at `position` over the side list: None outside it.
    fn side_line_at(&self, position: Point<Pixels>) -> Option<(Bounds<Pixels>, Option<String>)> {
        let list = self.side.scroll.bounds();
        if !list.contains(&position) {
            return None;
        }
        let mut rows: Vec<(String, Bounds<Pixels>)> = (0..self.workspace.groups.len())
            .filter_map(|tab| Some((self.tab_key(tab)?, self.side_places.tab_box(tab)?)))
            .collect();
        rows.sort_by(|a, b| f32::from(a.1.origin.y).total_cmp(&f32::from(b.1.origin.y)));
        place_at(&rows, f32::from(position.y))
    }

    /// The drag went away without a drop here (it left the window, or its source cancelled it). The planted
    /// `drag-cancel-still-moves` takes a drag it had accepted as dropped all the same.
    fn incoming_left(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let still = self.kit.record().faults().is("drag-cancel-still-moves");
        match self.window_drag.incoming.take() {
            Some(incoming) if still && incoming.accepted && !incoming.refused => self.land(incoming, window, cx),
            _ => cx.notify(),
        }
    }

    /// The drag was dropped here. The planted `drag-drop-ignored` drops nothing.
    fn incoming_dropped(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(incoming) = self.window_drag.incoming.take() else {
            return;
        };
        if !incoming.accepted || incoming.refused || self.kit.record().faults().is("drag-drop-ignored") {
            cx.notify();
            return;
        }
        self.land(incoming, window, cx);
    }

    /// Moves the dragged tab into this window with its token: after this window's last tab, then before the tab the
    /// drop line named, when it named one. The move runs inside the drop's own handling, so a move the server refuses
    /// (a bad or spent token) refuses the drop too, and the drag's source hears it was not taken. The planted
    /// `drop-refusal-unreported` keeps a refused drop accepted, so the source hears it was taken.
    fn land(&mut self, incoming: Incoming, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = self.windows.own.clone() else {
            window.set_external_drop_accepted(false);
            return;
        };
        let before = incoming.line.and_then(|(_, before)| before);
        let Payload { tab, token, .. } = match incoming.load {
            Load::Tab(payload) => payload,
            Load::Project(payload) => {
                let ProjectPayload { project, tabs, token, .. } = payload;
                if let Err(why) = self.land_project(&tabs, &token, before.as_deref(), window, cx) {
                    window.set_external_drop_accepted(false);
                    let name = project.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    self.notice = Some(format!("{} was not moved: {why}.", super::side_tabs::escape(&name)));
                    cx.notify();
                }
                return;
            }
        };
        self.act(window, cx, move |this, window, cx| {
            crate::request_log::exchange(
                &this.client,
                3,
                "tab_move",
                &json!({"tab_id": tab, "window": own, "token": token}),
            )
            .map_err(|e| {
                if !this.kit.record().faults().is("drop-refusal-unreported") {
                    window.set_external_drop_accepted(false);
                }
                e.message
            })?;
            this.sync(window, cx)?;
            if let Some(before) = before {
                let count = this.workspace.groups.len();
                let moved = (0..count).find(|&at| this.tab_key(at).as_deref() == Some(tab.as_str()));
                let target = (0..count).find(|&at| this.tab_key(at).as_deref() == Some(before.as_str()));
                if let (Some(moved), Some(target)) = (moved, target) {
                    let mut order: Vec<usize> = (0..count).filter(|&at| at != moved).collect();
                    let slot = order.iter().position(|&at| at == target).unwrap_or(order.len());
                    order.insert(slot, moved);
                    this.apply_side_order(&order, window, cx);
                }
            }
            Ok(())
        });
    }

    /// The drop line of what is dragged in from another window, over the side tabs, or the edge around the project a
    /// dragged one joins.
    pub(super) fn window_drop_layer(&self) -> Option<AnyElement> {
        let record = self.kit.record();
        let incoming = self.window_drag.incoming.as_ref()?;
        if let (Some(area), Load::Project(payload)) = (incoming.join, &incoming.load) {
            let name = payload.project.file_name().map(|name| name.to_string_lossy().into_owned());
            let fields = json!({"project": name}).as_object().cloned().unwrap_or_default();
            let edge = div()
                .absolute()
                .left(area.origin.x)
                .top(area.origin.y)
                .w(area.size.width)
                .h(area.size.height)
                .rounded(px(crate::tokens::RADIUS_MEDIUM))
                .border(px(JOIN_EDGE))
                .border_color(paint(self.tools.lines.colours.route(), 1.0))
                .child(record.landmark_with_fields(JOIN, 0, fields));
            let layer = div().absolute().top_0().left_0().size_full().child(edge);
            return Some(deferred(layer).priority(2).into_any_element());
        }
        let (line, _) = incoming.line.clone()?;
        Some(
            deferred(
                div().absolute().top_0().left_0().size_full().child(
                    div()
                        .absolute()
                        .left(line.origin.x)
                        .top(line.origin.y)
                        .w(line.size.width)
                        .h(line.size.height)
                        .rounded(px(crate::tokens::DROP_LINE_RADIUS))
                        .bg(paint(self.tools.lines.colours.route(), 1.0))
                        .child(record.landmark_with_fields(
                            DROP_LINE,
                            0,
                            json!({"from": "window"}).as_object().cloned().unwrap_or_default(),
                        )),
                ),
            )
            .priority(2)
            .into_any_element(),
        )
    }

    /// The window-wide listener for drags between windows: a dragged tab over this window, its drop or its leaving,
    /// and the end of a drag this window started.
    pub(super) fn window_drag_listener(cx: &mut Context<Self>) -> AnyElement {
        static ACCEPT: Once = Once::new();
        ACCEPT.call_once(|| gpui::accept_external_drag_data([MIME, PROJECT_MIME]));
        let (moves, drops, ends) = (cx.entity(), cx.entity(), cx.entity());
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let moves = moves.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx: &mut App| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let Some(data) = dragged_tab(cx) else {
                        return;
                    };
                    moves.update(cx, |this, cx| this.incoming_at(&data, event.position, window, cx));
                });
                let drops = drops.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx: &mut App| {
                    if phase != DispatchPhase::Capture || event.button != MouseButton::Left || dragged_tab(cx).is_none() {
                        return;
                    }
                    cx.stop_active_drag(window);
                    drops.update(cx, |this, cx| this.incoming_dropped(window, cx));
                    cx.stop_propagation();
                });
                let ends = ends.clone();
                window.on_mouse_event(move |event: &FileDropEvent, phase, window, cx: &mut App| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    match event {
                        FileDropEvent::Exited => ends.update(cx, |this, cx| this.incoming_left(window, cx)),
                        FileDropEvent::Ended { outcome } => {
                            ends.update(cx, |this, cx| this.outgoing_ended(*outcome, window, cx));
                        }
                        _ => {}
                    }
                });
            },
        )
        .into_any_element()
    }
}

/// The tab dragged in from another window, while the app's drag is one.
fn dragged_tab(cx: &App) -> Option<ExternalData> {
    cx.active_drag()
        .and_then(|drag| drag.value.downcast_ref::<ExternalData>())
        .filter(|data| data.mime == MIME || data.mime == PROJECT_MIME)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn a_platform_drag_records_its_start_and_how_it_ended() {
        let project = Outgoing::Project { name: "alpha".to_owned(), key: PathBuf::from("/git/alpha") };
        assert_eq!(
            platform_drag_line(&Outgoing::Tab("t7".to_owned()), None),
            json!({"record": "platform-drag", "state": "started", "tab": "t7"})
        );
        assert_eq!(
            platform_drag_line(&Outgoing::Tab("t7".to_owned()), Some(DragOutcome::Dropped)),
            json!({"record": "platform-drag", "state": "ended", "tab": "t7", "outcome": "dropped"})
        );
        assert_eq!(
            platform_drag_line(&Outgoing::Tab("t7".to_owned()), Some(DragOutcome::Cancelled)),
            json!({"record": "platform-drag", "state": "ended", "tab": "t7", "outcome": "cancelled"})
        );
        assert_eq!(
            platform_drag_line(&Outgoing::Tab("t7".to_owned()), Some(DragOutcome::Nowhere)),
            json!({"record": "platform-drag", "state": "ended", "tab": "t7", "outcome": "nowhere"})
        );
        assert_eq!(
            platform_drag_line(&project, Some(DragOutcome::Dropped)),
            json!({"record": "platform-drag", "state": "ended", "project": "alpha", "outcome": "dropped"})
        );
    }

    #[test]
    fn a_project_payload_reads_back_and_one_without_tabs_reads_as_none() {
        let bytes = br#"{"instance":"i","window":"w2","project":"/git/alpha","tabs":["t5","t7"],"token":"00ff"}"#;
        let payload = ProjectPayload::from_bytes(bytes).unwrap();
        assert_eq!((payload.project.as_path(), payload.tabs.len()), (std::path::Path::new("/git/alpha"), 2));
        assert_eq!(ProjectPayload::from_bytes(&payload.to_bytes()), Some(payload));
        for damaged in [r#""tabs":[],"#, r#""tabs":[5],"#, ""] {
            let text = format!(r#"{{"instance":"i","window":"w2","project":"/a",{damaged}"token":"t"}}"#);
            assert_eq!(ProjectPayload::from_bytes(text.as_bytes()), None, "{text}");
        }
    }

    fn row(y: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(8.0), px(y)), size(px(200.0), px(40.0)))
    }

    #[test]
    fn a_drop_lands_before_the_first_row_whose_middle_is_below_the_pointer() {
        let rows = vec![("t1".to_owned(), row(100.0)), ("t2".to_owned(), row(140.0))];
        // Above t1's middle (120): before t1, the line on t1's top.
        let (line, before) = place_at(&rows, 110.0).unwrap();
        assert_eq!((before.as_deref(), f32::from(line.origin.y)), (Some("t1"), 100.0));
        // Between the middles: before t2.
        let (line, before) = place_at(&rows, 150.0).unwrap();
        assert_eq!((before.as_deref(), f32::from(line.origin.y)), (Some("t2"), 140.0));
        // Below the last middle (160): after the last row, the line at its foot.
        let (line, before) = place_at(&rows, 170.0).unwrap();
        assert_eq!((before, f32::from(line.origin.y)), (None, 178.0));
        assert!(place_at(&[], 10.0).is_none());
    }

    #[test]
    fn a_payload_reads_back_and_a_damaged_one_reads_as_none() {
        let bytes = br#"{"instance":"23cea415fd5bd945","window":"w2","tab":"t5","token":"00ff"}"#;
        let payload = Payload::from_bytes(bytes).unwrap();
        assert_eq!(
            (payload.instance.as_str(), payload.window.as_str(), payload.tab.as_str(), payload.token.as_str()),
            ("23cea415fd5bd945", "w2", "t5", "00ff")
        );
        assert_eq!(Payload::from_bytes(&payload.to_bytes()), Some(payload));
        assert_eq!(Payload::from_bytes(br#"{"instance":"x","window":"w2","tab":"t5"}"#), None);
        assert_eq!(Payload::from_bytes(b"not json"), None);
    }

    #[test]
    fn the_instance_is_the_first_16_hex_of_the_socket_paths_sha256() {
        // Worked out apart from this code: Python's hashlib.sha256 of each path, its first 16 hex digits.
        assert_eq!(instance_of(std::path::Path::new("/run/user/1000/boltty/server.sock")), "23cea415fd5bd945");
        assert_eq!(instance_of(std::path::Path::new("/tmp/a.sock")), "7a411c15c4b7d1b8");
    }
}
