//! Moving a whole project to another window of the same server (mockups/project-move.html and its Rules): all its tabs in
//! one step, with the files open beside its panes, their unsaved edits, and the text typed but not sent.
//!
//! What the server does not know (editors, input and compose text) travels as a parcel: JSON that the session server
//! keeps in memory only, until the other window has it. The window that lets the project go first opens every file as
//! the other one will, so a file that cannot be opened stops the move before anything changed.
//!
//! - By drag the window it is dropped on reads the parcel by the drag's token, opens the files, and only then moves the
//!   tabs (window_drag.rs has the platform's part).
//! - By menu or palette this window moves the tabs with the parcel tied to the window they go to, and keeps its editors
//!   aside until that window has taken them. When it does not within [`TAKE_WITHIN`], the tabs come back.
//!
//! The user goes along: the other window comes to the front on the project's last used tab, with the keyboard in it.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use boltty_api::Client;
use boltty_core::CoreError;
use boltty_edit::Open;
use boltty_state::{keys::Chord, list_selection::ListKey};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point, Styled, Window,
    div, px,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, chord_of, windows::Entries};
use crate::{
    controls::{Control, Group, Kind},
    editor_pane::carry::{Carried, open_carried},
    icons::Icon,
    popover::{Opener, Placement},
    request_log, tokens as t,
};

/// How long the window a project was sent to has to take what came with it.
const TAKE_WITHIN: Duration = Duration::from_secs(10);
/// How long a move waits for the desktop's leave to give the focus away.
const FOLLOW_WITHIN: Duration = Duration::from_millis(300);
const FOLLOW_STEP: Duration = Duration::from_millis(5);
/// How often this window asks whether it has.
const ASK_EVERY: Duration = Duration::from_millis(100);
/// The parcel's format.
const VERSION: u64 = 1;

/// A project header's menu, in the control record and as the window's popover.
pub(super) const MENU_SCREEN: &str = "project-menu";
const MENU_ROWS: Group = Group::vertical("project-menu-rows");
const MENU_FIRST_ID: u32 = 1;
pub(super) const TO_NEW: &str = "Move project to new window";
pub(super) const TO_WINDOW: &str = "Move project to window";

/// A project ready to go: what the parcel says and what this window has to remember.
pub(super) struct Packed {
    pub name: String,
    /// Its tabs in order, each by its first pane.
    pub tabs: Vec<String>,
    /// Every pane of them.
    panes: Vec<String>,
    /// The parcel's text.
    pub text: String,
}

/// A project sent to another window that has not taken it yet.
struct Leaving {
    parcel: String,
    name: String,
    tabs: Vec<String>,
    /// The first pane of the tab that followed the project here, for bringing it back to its place.
    before: Option<String>,
}

/// An open header menu: the project, where it opened and the row chosen.
struct Menu {
    key: PathBuf,
    at: Point<Pixels>,
    tab: usize,
}

/// The window's part in moving projects.
#[derive(Default)]
pub(super) struct ProjectMoves {
    /// The server can move several tabs in one step.
    pub supported: bool,
    leaving: Option<Leaving>,
    /// The panes of a project that is on its way out: their editors are neither moved to another pane nor asked about.
    away: Vec<String>,
    menu: Option<Menu>,
    /// What lets the window a project goes to take the focus from this one, asked for with the click or key that began the
    /// move. It is good for one use.
    activation: Option<String>,
    /// A move waits for that answer.
    asking: bool,
}

impl ProjectMoves {
    pub fn new(supported: bool) -> Self {
        Self { supported, ..Self::default() }
    }
}

/// The side list's section of `key`: an empty folder stands for Other, which only the planted `project-other-moves` names.
fn section_of(key: &Path) -> Option<PathBuf> {
    (!key.as_os_str().is_empty()).then(|| key.to_path_buf())
}

/// What came with a project, with every file open.
pub(super) struct Arrived {
    panes: Vec<(String, Value, Option<Carried>)>,
    /// The pane to show, and the project if it was folded.
    show: Option<String>,
    folded: Option<PathBuf>,
    activation: Option<String>,
    /// The press the project was dragged with, by the desktop's number.
    press: Option<u32>,
    /// The window was opened for this project, so it comes to the front by itself.
    new_window: bool,
}

/// The parcel `key` names (`token` or `window`): its id and text. None when there is none.
fn get_parcel(client: &Client, key: &str, value: &str) -> Result<Option<(String, String)>, String> {
    match client.parcel_get(key, value) {
        Ok(parcel) => Ok(Some(parcel)),
        Err(error) if error.code == "not_found" => Ok(None),
        Err(error) => Err(error.message),
    }
}

/// The files in a parcel's text, opened; or why one of them cannot be.
fn unpack(text: &str, options: Open) -> Result<Arrived, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| "what came with it cannot be read")?;
    if value["v"].as_u64() != Some(VERSION) {
        return Err("the other window is a different version".to_owned());
    }
    let mut panes = Vec::new();
    for (pane, held) in value["panes"].as_object().into_iter().flatten() {
        let editor = held.get("editor").map(|editor| open_carried(editor, options)).transpose()?;
        panes.push((pane.clone(), held.clone(), editor));
    }
    Ok(Arrived {
        panes,
        show: value["show"].as_str().map(str::to_owned),
        folded: value["folded"].as_str().map(PathBuf::from),
        activation: value["activation"].as_str().map(str::to_owned),
        press: value["press"].as_u64().and_then(|press| u32::try_from(press).ok()),
        new_window: value["new_window"] == true,
    })
}

/// A row of a header's menu.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HeadRow {
    Rename,
    BreakUp,
    ToNew,
    ToWindow,
}

impl MainWindow {
    /// Whether projects can be moved to other windows here now.
    pub(super) fn projects_move(&self) -> bool {
        let old = self.kit.record().faults().is("project-on-old-server");
        (self.moves.supported || old) && self.grouped() && self.windows.entries() == Entries::Shown
    }

    /// Whether `pane` belongs to a project on its way to another window.
    pub(super) fn pane_away(&self, pane: &str) -> bool {
        self.moves.away.iter().any(|away| away == pane)
    }

    /// Whether this window waits for another one to take a project: it stays open even without a tab.
    pub(super) fn project_leaving(&self) -> bool {
        self.moves.leaving.is_some()
    }

    fn open_options(&self) -> Open {
        Open { non_utf8: self.editors_non_utf8() }
    }

    /// Everything of project `key` the server does not have, once every file of it has been opened a second time to see
    /// that the other window can.
    /// `new_window` is for a window about to be opened for it, `press` the desktop's number of the press it is dragged with.
    pub(super) fn pack_project(
        &mut self,
        key: &Path,
        new_window: bool,
        press: Option<u32>,
        cx: &mut Context<Self>,
    ) -> Result<Packed, String> {
        let sections = self.project_sections(cx);
        let section = sections.iter().find(|section| section.key == section_of(key));
        let section = section.ok_or("the project has no tab here")?;
        let name = section.label.clone();
        let places = section.tabs.clone();
        let show = self.project_tab(&section_of(key)).and_then(|at| self.workspace.groups.get(at));
        let show = show.map(|group| group.focus.clone());
        let faults = self.kit.record().faults();
        let (mut tabs, mut panes, mut held) = (Vec::new(), Vec::new(), Map::new());
        for at in places {
            let leaves = self.workspace.groups[at].layout.leaves();
            tabs.extend(leaves.first().cloned());
            panes.extend(leaves);
        }
        for pane in &panes {
            let mut carried = Map::new();
            // The planted `project-drafts-lost` leaves what was typed and not sent behind.
            if let Some((view, _)) = self.panes.get(pane).filter(|_| !faults.is("project-drafts-lost")) {
                let (input, compose) = view.read(cx).unsent_texts();
                if !input.is_empty() {
                    carried.insert("input".into(), json!(input));
                }
                if !compose.is_empty() {
                    carried.insert("compose".into(), json!(compose));
                }
            }
            // The planted `project-files-stay` leaves the files behind, `project-unsaved-lost` their unsaved text.
            if !faults.is("project-files-stay")
                && let Some(mut editor) = self.carry_editor(pane, cx)
            {
                if faults.is("project-unsaved-lost")
                    && let Some(files) = editor["tabs"].as_array_mut()
                {
                    files.iter_mut().for_each(|file| file["unsaved"] = Value::Null);
                }
                carried.insert("editor".into(), editor);
            }
            if !carried.is_empty() {
                held.insert(pane.clone(), Value::Object(carried));
            }
        }
        let folded = !self.side.open.contains(&Some(key.to_path_buf()));
        let parcel = json!({
            "v": VERSION,
            "project": name,
            "show": show,
            "folded": folded.then_some(key),
            "new_window": new_window,
            "press": press,
            "activation": if new_window { None } else { self.moves.activation.take() },
            "panes": held,
        });
        let text = parcel.to_string();
        if !faults.is("project-moves-before-files") {
            unpack(&text, self.open_options())?;
        }
        Ok(Packed { name, tabs, panes, text })
    }

    /// Says over the panes that project `name` stayed, and why.
    pub(super) fn project_stays(&mut self, name: &str, why: &str, cx: &mut Context<Self>) {
        self.windows.banner = Some(format!("{name} was not moved: {why}. Everything is still here."));
        cx.notify();
    }

    /// The label of project `key`, for a notice about it.
    pub(super) fn project_label(&self, key: &Path, cx: &gpui::App) -> String {
        self.project_sections(cx)
            .into_iter()
            .find(|section| section.key.as_deref() == Some(key))
            .map_or_else(|| "The project".to_owned(), |section| section.label)
    }

    /// The panes of a packed project are on their way out: their editors wait where they are.
    pub(super) fn set_away(&mut self, packed: &Packed) {
        self.moves.away.clone_from(&packed.panes);
    }

    /// The project is not on its way any more. With `gone` the other window has it, and this one lets its editors go.
    pub(super) fn end_away(&mut self, gone: bool, cx: &mut Context<Self>) {
        let away = std::mem::take(&mut self.moves.away);
        // The planted `project-cancel-loses-files` lets them go after a cancelled drag too.
        if gone || self.kit.record().faults().is("project-cancel-loses-files") {
            self.forget_editors(&away, cx);
        }
        cx.notify();
    }

    /// Asks the desktop to let the window a project goes to take the focus: on Wayland only the window the user just
    /// clicked or typed in can pass it on. The answer waits in `activation` for the move.
    pub(super) fn ask_to_be_followed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.moves.activation = None;
        if let Some(answer) = window.request_activation_token() {
            cx.spawn_in(window, async move |this, cx| {
                if let Ok(token) = answer.await {
                    let _ = this.update(cx, |this, _| this.moves.activation = Some(token));
                }
            })
            .detach();
        }
    }

    /// Moves project `key` to open window `to`, or to a new one, once the desktop has said whether that window may take
    /// the focus (it is not waited for longer than [`FOLLOW_WITHIN`]).
    pub(super) fn move_project_to_window(
        &mut self,
        key: &Path,
        to: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.projects_move() || self.moves.leaving.is_some() || self.moves.asking {
            return;
        }
        self.moves.asking = true;
        let (key, to) = (key.to_path_buf(), to.map(str::to_owned));
        self.with_activation(window, cx, move |this, token, window, cx| {
            this.moves.asking = false;
            this.moves.activation = token;
            this.send_project(&key, to.as_deref(), window, cx);
        });
    }

    /// Runs `then` with the desktop's leave for another window to take the focus from this one, or with None once it
    /// has not come within [`FOLLOW_WITHIN`]; at once where the desktop has none to give.
    pub(super) fn with_activation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Option<String>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(mut answer) = window.request_activation_token() else {
            then(self, None, window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let started = std::time::Instant::now();
            let token = loop {
                match answer.try_recv() {
                    Ok(None) if started.elapsed() < FOLLOW_WITHIN => {
                        cx.background_executor().timer(FOLLOW_STEP).await;
                    }
                    Ok(token) => break token,
                    Err(_) => break None,
                }
            };
            let _ = this.update_in(cx, |this, window, cx| then(this, token, window, cx));
        })
        .detach();
    }

    /// Moves project `key` and waits aside for the other window to take its files.
    fn send_project(&mut self, key: &Path, to: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if self.moves.leaving.is_some() {
            return;
        }
        // Before anything leaves: a window that cannot be started takes nothing.
        if to.is_none()
            && let Err(why) = boltty_client::programs::window()
        {
            let name = self.project_label(key, cx);
            self.project_stays(&name, &why.to_string(), cx);
            return;
        }
        let packed = match self.pack_project(key, to.is_none(), None, cx) {
            Ok(packed) => packed,
            Err(why) => {
                let name = self.project_label(key, cx);
                self.project_stays(&name, &why, cx);
                return;
            }
        };
        let before = self.tab_after(&packed.tabs);
        let sent = self.client.parcel_put(&packed.text).and_then(|parcel| {
            let request = json!({"tabs": packed.tabs, "window": to.unwrap_or("new"), "parcel": parcel});
            request_log::exchange(&self.client, 3, "tabs_move", &request).map(|reply| (parcel, reply))
        });
        let (parcel, reply) = match sent {
            Ok(sent) => sent,
            Err(error) => {
                self.project_stays(&packed.name, &error.message, cx);
                return;
            }
        };
        self.set_away(&packed);
        self.moves.leaving = Some(Leaving { parcel, name: packed.name, tabs: packed.tabs, before });
        let activation = self.moves.activation.take();
        if to.is_none()
            && let Some(id) = reply["window"].as_str()
            && let Err(why) = self.start_window_for(id, activation.as_deref())
        {
            self.bring_back(&why, window, cx);
            return;
        }
        self.wait_for_taking(window, cx);
        self.after_window_change(window, cx);
    }

    /// The first pane of the tab that follows the last of `tabs` (each named by one of its panes) in this window.
    pub(super) fn tab_after(&self, tabs: &[String]) -> Option<String> {
        let first = |at: usize| self.workspace.groups.get(at)?.layout.leaves().into_iter().next();
        let mine = |at: usize| tabs.iter().any(|pane| self.workspace.groups[at].layout.contains(pane));
        let last = (0..self.workspace.groups.len()).rev().find(|&at| mine(at))?;
        first(last + 1)
    }

    /// Asks the server until the other window has taken the parcel, or until its time is up.
    fn wait_for_taking(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(parcel) = self.moves.leaving.as_ref().map(|leaving| leaving.parcel.clone()) else {
            return;
        };
        let ignored = self.kit.record().faults().is("project-timeout-ignored");
        cx.spawn_in(window, async move |this, cx| {
            let started = std::time::Instant::now();
            loop {
                cx.background_executor().timer(ASK_EVERY).await;
                let Ok(client) = this.update(cx, |this, _| this.client.clone()) else {
                    return;
                };
                let id = parcel.clone();
                let state = cx
                    .background_executor()
                    .spawn(async move { request_log::exchange(&client, 3, "parcel_state", &json!({"parcel": id})) })
                    .await;
                let state = state.ok().and_then(|reply| reply["state"].as_str().map(str::to_owned));
                let over = started.elapsed() >= TAKE_WITHIN && !ignored;
                let ended = match state.as_deref() {
                    Some("taken") => this.update_in(cx, |this, window, cx| this.project_taken(window, cx)),
                    Some("gone") if !ignored => this.update_in(cx, |this, window, cx| {
                        this.bring_back("the other window did not take it", window, cx);
                    }),
                    _ if over => this.update_in(cx, |this, window, cx| {
                        this.bring_back("the other window did not take it", window, cx);
                    }),
                    _ => continue,
                };
                let _ = ended;
                return;
            }
        })
        .detach();
    }

    /// The other window has everything: this one lets go, and closes when that was its last project.
    fn project_taken(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.moves.leaving = None;
        self.end_away(true, cx);
        self.after_window_change(window, cx);
    }

    /// Puts a project the other window did not take back where it was, with its editors.
    fn bring_back(&mut self, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(leaving) = self.moves.leaving.take() else {
            return;
        };
        if let Err(error) = self.return_tabs(&leaving.tabs, leaving.before.as_ref()) {
            // The tabs run on in the window they are in now; the files stay here, beside another pane.
            self.end_away(false, cx);
            self.windows.banner = Some(format!("{} could not be brought back: {}.", leaving.name, error.message));
        } else {
            self.after_window_change(window, cx);
            self.end_away(false, cx);
            self.project_stays(&leaving.name, why, cx);
        }
        self.after_window_change(window, cx);
    }

    /// Moves `tabs` back into this window, before the tab `before` names, or into a group of its own again when they
    /// were all it had.
    pub(super) fn return_tabs(&mut self, tabs: &[String], before: Option<&String>) -> Result<(), CoreError> {
        let move_to = |client: &Client, target: &str, before: Option<&String>| {
            let mut request = json!({"tabs": tabs, "window": target});
            if let Some(before) = before {
                request["before"] = json!(before);
            }
            request_log::exchange(client, 3, "tabs_move", &request)
        };
        if let Some(own) = self.windows.own.clone() {
            match move_to(&self.client, &own, before) {
                Err(error) if error.code == "not_found" => {}
                other => return other.map(drop),
            }
        }
        // The project was this window's last, so the server let its group go: it takes the tabs as a new one.
        let reply = move_to(&self.client, "new", None)?;
        let id = reply["window"].as_str().unwrap_or_default().to_owned();
        self.windows.own = Some(self.client.claim_window_again(&id)?);
        Ok(())
    }

    /// Takes a project sent to this window by menu: called when tabs came in, and when the window opens.
    pub(super) fn take_sent_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(own) = self.windows.own.clone().filter(|_| self.moves.supported) else {
            return;
        };
        let Ok(Some((id, text))) = get_parcel(&self.client, "window", &own) else {
            return;
        };
        match unpack(&text, self.open_options()) {
            Ok(arrived) => {
                if request_log::exchange(&self.client, 3, "parcel_done", &json!({"parcel": id})).is_ok() {
                    self.settle_project(arrived, window, cx);
                }
            }
            // Nothing is confirmed, so the window that sent it takes it back.
            Err(why) => eprintln!("boltty: taking a project from another window: {why}"),
        }
    }

    /// A project was dropped on this window: its files are opened, then its tabs moved with the drag's `token`, before
    /// the tab `before` names.
    pub(super) fn land_project(
        &mut self,
        tabs: &[String],
        token: &str,
        before: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let own = self.windows.own.clone().ok_or("this window has no tabs of its own")?;
        let (id, text) = get_parcel(&self.client, "token", token)?.ok_or("the other window let it go")?;
        let mut request = json!({"tabs": tabs, "window": own, "token": token});
        if let Some(before) = before {
            request["before"] = json!(before);
        }
        let send = |client: &Client| request_log::exchange(client, 3, "tabs_move", &request).map_err(|e| e.message);
        // The planted `project-moves-before-files` moves the tabs first and only then looks at the files.
        let early = self.kit.record().faults().is("project-moves-before-files");
        if early {
            send(&self.client)?;
        }
        let arrived = unpack(&text, self.open_options())?;
        if !early {
            send(&self.client)?;
        }
        let _ = request_log::exchange(&self.client, 3, "parcel_done", &json!({"parcel": id}));
        self.sync(window, cx)?;
        self.settle_project(arrived, window, cx);
        Ok(())
    }

    /// Puts the files and texts of a project that came here beside its panes, shows its last used tab and comes to the
    /// front.
    fn settle_project(&mut self, arrived: Arrived, window: &mut Window, cx: &mut Context<Self>) {
        for (pane, held, editor) in arrived.panes {
            if let Some((view, _)) = self.panes.get(&pane) {
                let text = |name: &str| held[name].as_str().unwrap_or_default().to_owned();
                let (input, compose) = (text("input"), text("compose"));
                view.update(cx, |view, cx| view.resume_texts(&input, &compose, cx));
            }
            if let Some(editor) = editor {
                self.attach_carried(pane, editor, window, cx);
            }
        }
        // The planted `project-unfolds` shows the project open whatever it was.
        if let Some(key) = arrived.folded.filter(|_| !self.kit.record().faults().is("project-unfolds")) {
            self.fold_project(key);
        }
        // The planted `project-not-followed` leaves the window as it was, behind the other one.
        if self.kit.record().faults().is("project-not-followed") {
            cx.notify();
            return;
        }
        let shown = arrived.show.and_then(|pane| {
            self.workspace.groups.iter().position(|group| group.layout.contains(&pane))
        });
        if let Some(tab) = shown
            && let Err(why) = self.select_tab(tab)
        {
            self.notice = Some(why);
        }
        // A window opened for the project comes to the front as new windows do. Another one needs what the first window
        // passed on; without it the desktop at least says that it wants attention.
        let followed = arrived.activation.is_some_and(|token| window.activate_with_token(&token));
        match arrived.press {
            Some(press) => window.activate_after_drop(press),
            None if !followed && !arrived.new_window => window.activate(),
            None => {}
        }
        self.focus_active_pane(window, cx);
        cx.notify();
    }

    /// A right click on project `key`'s header opens its menu at `at`.
    pub(super) fn open_project_menu(
        &mut self,
        key: Option<PathBuf>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Other is no project; the planted `project-other-moves` offers the menu there too.
        let faulty = self.kit.record().faults().is("project-other-moves");
        let Some(key) = key.or_else(|| faulty.then(PathBuf::new)) else {
            return;
        };
        if !self.projects_move() {
            return;
        }
        let Some(tab) = self.project_tab(&section_of(&key)) else {
            return;
        };
        self.windows.refresh(&self.client);
        let pane = self.workspace.groups[tab].focus.clone();
        let focus = self.focus_menu_pane(tab, &pane, window, cx);
        self.popover.open(MENU_SCREEN, Opener::point(at, focus), Placement::Beside, window, cx);
        self.moves.menu = Some(Menu { key, at, tab });
        self.popover.restart_list(self.project_rows().len());
        cx.notify();
    }

    /// The rows of the open header menu: a group of the user's own can also be renamed and broken up.
    fn project_rows(&self) -> Vec<HeadRow> {
        let own = self.moves.menu.as_ref().is_some_and(|menu| super::own_places::group_name(&menu.key).is_some());
        let mut rows = if own { vec![HeadRow::Rename, HeadRow::BreakUp] } else { Vec::new() };
        rows.extend([HeadRow::ToNew, HeadRow::ToWindow]);
        rows
    }

    /// The header menu's rows in the popover, over a backdrop that closes it on a press outside.
    pub(super) fn project_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.moves.menu.is_none() {
            self.close_popover(window, cx);
            return None;
        }
        let selected = self.popover.selected_row().filter(|_| self.popover.holds_keyboard(window));
        let alone = self.windows.others().is_empty();
        let mut rows = div().flex().flex_col().w(px(t::MENU_WIDTH)).p(px(t::POPOVER_PADDING)).text_size(px(t::TEXT_UI));
        let own = self.moves.menu.as_ref().is_some_and(|menu| super::own_places::group_name(&menu.key).is_some());
        for (index, row) in self.project_rows().into_iter().enumerate() {
            let (label, icon) = match row {
                HeadRow::Rename => ("Rename group\u{2026}", Icon::Edit),
                HeadRow::BreakUp => ("Break up group", Icon::Reset),
                HeadRow::ToNew => (if own { "Move group to new window" } else { TO_NEW }, Icon::Plus),
                HeadRow::ToWindow => (if own { "Move group to window" } else { TO_WINDOW }, Icon::ChevronRight),
            };
            let this = cx.entity();
            let mut control = Control::new(Kind::MenuItem, MENU_FIRST_ID + index as u32, label)
                .icon(icon)
                .group(MENU_ROWS)
                .checked(selected == Some(index))
                .on_click(move |window, cx| this.update(cx, |this, cx| this.pick_project_menu(index, window, cx)));
            if row == HeadRow::BreakUp {
                control = control.detail("back to their folders");
            }
            if row == HeadRow::ToWindow {
                control = control.record_field("submenu", json!(true));
                if alone {
                    control = control.enabled(false).tooltip("No other window is open.");
                }
            }
            rows = rows.child(self.kit.build(MENU_SCREEN, control, window, cx));
        }
        let (keys, closer, backdrop) = (cx.entity(), cx.entity(), cx.entity());
        let card = self.popover.element(
            &self.kit,
            &self.colors,
            rows.into_any_element(),
            move |event, window, cx| {
                if let Some(chord) = chord_of(&event.keystroke) {
                    keys.update(cx, |this, cx| this.project_menu_key(chord, window, cx));
                }
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_project_menu(window, cx)),
            window,
        )?;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    backdrop.update(cx, |this, cx| this.close_project_menu(window, cx));
                })
                .child(card)
                .into_any_element(),
        )
    }

    fn project_menu_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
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
                self.pick_project_menu(index, window, cx);
            }
            ListKey::Ignored => {}
        }
    }

    fn close_project_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.moves.menu = None;
        if self.popover.screen() == Some(MENU_SCREEN) {
            self.close_popover(window, cx);
        }
    }

    fn pick_project_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.project_rows().get(index).copied() else {
            return;
        };
        if row == HeadRow::ToWindow && self.windows.others().is_empty() {
            return;
        }
        let Some(menu) = self.moves.menu.take() else {
            return;
        };
        self.close_project_menu(window, cx);
        match row {
            HeadRow::Rename => self.name_group(menu.key.to_string_lossy().into_owned(), None, window, cx),
            HeadRow::BreakUp => self.break_up_group(&menu.key, window, cx),
            HeadRow::ToNew => self.move_project_to_window(&menu.key, None, window, cx),
            HeadRow::ToWindow => {
                self.open_move_to_window(super::windows::What::Project(menu.key), menu.tab, menu.at, window, cx);
            }
        }
    }

    /// The palette's and a top tab's menu's move of the project tab `tab` belongs to.
    pub(super) fn move_project_of(&mut self, tab: usize, to: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.tab_project(tab) {
            self.move_project_to_window(&key, to, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boltty_edit::NonUtf8;

    #[test]
    fn a_parcel_of_another_version_or_with_a_missing_file_is_refused() {
        let options = Open { non_utf8: NonUtf8::Refuse };
        let why = |text: &str| unpack(text, options).err().unwrap();
        assert_eq!(why("{"), "what came with it cannot be read");
        assert_eq!(why(r#"{"v":2,"panes":{}}"#), "the other window is a different version");
        let missing = r#"{"v":1,"panes":{"t1":{"editor":{"tabs":[{"path":"/nonexistent/a.txt"}]}}}}"#;
        assert!(why(missing).starts_with("/nonexistent/a.txt cannot be opened: "), "{}", why(missing));
        let arrived = unpack(r#"{"v":1,"show":"t2","folded":"/p","panes":{"t1":{"input":"ls"}}}"#, options).unwrap();
        assert_eq!((arrived.show.as_deref(), arrived.folded), (Some("t2"), Some(PathBuf::from("/p"))));
        assert_eq!((arrived.panes[0].0.as_str(), arrived.panes[0].1["input"].as_str()), ("t1", Some("ls")));
        assert!(arrived.panes[0].2.is_none());
    }
}
