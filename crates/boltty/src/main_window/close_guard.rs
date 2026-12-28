//! Closing never loses unsaved editor files (mockups/close-confirm.html, "Rules: when it asks").
//!
//! Closing the last terminal closes the window, so it counts as closing the window, whichever way it happens: the
//! pane's key, its menu, the palette, the x on a tab in the title bar or the side tabs, `exit` or Ctrl+D in the
//! shell, or the window manager's own close. While an editor holds an unsaved file the window stays and the notice
//! under the title bar names the files; the editor's own question (Save, Don't save, Cancel) answers them one at a
//! time, and no button discards them all. When the last one is answered the close goes on. Cancel stops it.
//!
//! After `exit` in the last terminal the shell has already ended: the window stays on the editor, and Cancel opens
//! a new shell beside it, in the folder the old one was in. Closing any other terminal keeps its editors, which
//! move beside another pane. "Ask before closing" does not turn this off.
//!
//! The session server drops a window's tab as soon as its shells have ended, and the last tab can also go without this
//! window's doing: closed by a command, moved to another window, merged into one. A window with unsaved files then
//! keeps the view it had ([`MainWindow::strand`]) until they are answered. The planted fault `exit-loses-editor` lets
//! it end with them.

use gpui::{
    AnyElement, App, Context, Entity, IntoElement, ParentElement, Styled, Window, div, px,
};
use serde_json::json;

use super::{MainWindow, SCREEN, close_question::Scope};
use crate::{
    control_look::paint,
    controls::{Control, Kind, interface_font},
    editor_pane::{CloseAnswer, EditorView},
    tokens as t,
};

/// The notice's button.
const NOTICE_IDS: u32 = 9600;

/// How a close was asked for, so a planted fault can leave one route unguarded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Route {
    /// Ctrl+Shift+W.
    Key,
    /// The palette's Close pane.
    Palette,
    /// The pane's menu.
    Menu,
    /// The x on a tab in the title bar.
    TitleTab,
    /// The x on a row of the side tabs.
    SideRow,
    /// The shell ended by itself (`exit`, Ctrl+D).
    Finished,
}

/// A close that waits for unsaved editor files to be answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Hold {
    /// The window's own close.
    Window,
    /// Terminals the user asked to close, all that the window has, and by which route.
    Panes(Vec<String>, Route),
    /// The last terminal, whose shell has already ended.
    Ended(String),
    /// The last tab went elsewhere or was closed by someone else: there is nothing left here to close.
    Gone,
}

/// One unsaved file: the editor pane that holds it, its tab and its name.
pub(super) struct Unsaved {
    view: Entity<EditorView>,
    tab: usize,
    name: String,
}

impl MainWindow {
    /// The files that must not be lost: the tabs of every editor pane with unsaved changes (the planted fault
    /// `saved-still-asks` counts every open file).
    fn unsaved_files(&self, cx: &App) -> Vec<Unsaved> {
        let all = self.kit.record().faults().saved_still_asks();
        // The planted fault `guard-skips-hidden` leaves a hidden editor's files out.
        let skip_hidden = self.kit.record().faults().guard_skips_hidden();
        self.editor_views()
            .into_iter()
            .filter(|view| !(skip_hidden && self.is_hidden(view)))
            .flat_map(|view| {
                let tabs = view.read(cx).unsaved(all);
                tabs.into_iter().map(move |(tab, name)| Unsaved {
                    view: view.clone(),
                    tab,
                    name,
                })
            })
            .collect()
    }

    /// Whether the guard is switched off by a planted fault that makes it follow "Ask before closing".
    fn guard_off_by_setting(&self) -> bool {
        self.kit.record().faults().guard_follows_setting() && !self.live.ask_before_closing
    }

    /// The window manager's close: false while unsaved files hold it back (the notice then names them).
    pub(super) fn window_close_requested(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let faults = self.kit.record().faults();
        if faults.wm_close_unguarded() || self.guard_off_by_setting() {
            return true;
        }
        // A remote window just disconnects: everything runs on on the host (Marc, 2026-12-05, Y227 A). The planted
        // fault `close-asks` asks first, about what runs there, as a local pane's close does.
        if self.remote.is_some() {
            if !faults.is("close-asks") {
                self.disconnect(cx);
                return true;
            }
            if !self.asking() {
                let all: Vec<String> =
                    self.workspace.groups.iter().flat_map(|group| group.layout.leaves()).collect();
                self.begin_ask(all, Scope::Window, window, cx);
            }
            return false;
        }
        if self.unsaved_files(cx).is_empty() {
            return self.window_close_goes_on(window, cx);
        }
        self.closing = Some(Hold::Window);
        self.show_close_question(window, cx);
        false
    }

    /// Closes `ids` for `route`, unless unsaved editor files stop it: closing every terminal the window has is
    /// closing the window, and the files come first.
    pub(super) fn request_close(
        &mut self,
        ids: Vec<String>,
        route: Route,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let faults = self.kit.record().faults();
        // What a stranded window still shows is not its own: it may run on in another window.
        if self.stranded && route != Route::Finished {
            self.closing = Some(Hold::Gone);
            self.show_close_question(window, cx);
            return Ok(());
        }
        let unguarded = match route {
            Route::Key => faults.close_pane_unguarded(),
            Route::Palette => faults.palette_close_unguarded(),
            Route::TitleTab => faults.title_x_unguarded(),
            Route::SideRow => faults.side_x_unguarded(),
            Route::Finished => faults.pane_finished_unguarded(),
            Route::Menu => false,
        };
        // The planted fault `files-after-command` asks about commands first and alone, never holding the close for
        // the files.
        let unguarded = unguarded || faults.files_after_command();
        let every = self
            .workspace
            .groups
            .iter()
            .flat_map(|group| group.layout.leaves())
            .all(|leaf| ids.contains(&leaf));
        let stops = every || faults.other_close_asks();
        if !unguarded && stops && !self.guard_off_by_setting() && !self.unsaved_files(cx).is_empty() {
            self.closing = Some(match (route, ids.first()) {
                (Route::Finished, Some(id)) if every => Hold::Ended(id.clone()),
                _ => Hold::Panes(ids, route),
            });
            self.show_close_question(window, cx);
            return Ok(());
        }
        self.close_or_ask(ids, route, window, cx)
    }

    /// The window's own close, with no unsaved file in the way: every pane keeps running in the session server, so
    /// it asks nothing about commands or agents, only about drafts and prompt text that would go with the window.
    /// (The planted fault `window-close-asks` asks about everything; `window-close-kills` ends every pane's
    /// programs.) False when the window waits for a question.
    fn window_close_goes_on(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let faults = self.kit.record().faults();
        let all: Vec<String> = self
            .workspace
            .groups
            .iter()
            .flat_map(|group| group.layout.leaves())
            .collect();
        if faults.window_close_asks() && !self.asking() {
            self.begin_ask(all, Scope::Window, window, cx);
            return false;
        }
        if self.window_holds_unsent(cx) {
            // A second close while the window's question is up leaves it up; a pane's question gives way to it.
            if !self.asks_about_window() {
                self.begin_ask(all, Scope::Window, window, cx);
            }
            return false;
        }
        if faults.window_close_kills() {
            let _ = self.close_terminals(&all);
        }
        true
    }

    /// The window closes (after its question, or unsaved files, were answered).
    pub(super) fn finish_window_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        if faults.window_close_kills() {
            let all: Vec<String> = self
                .workspace
                .groups
                .iter()
                .flat_map(|group| group.layout.leaves())
                .collect();
            let _ = self.close_terminals(&all);
        }
        let _ = window;
        self.close_window_group();
        cx.quit();
    }

    /// The editor's close question for the first unsaved file, in the tab that draws it: shown as soon as a close
    /// is held, and again by the notice's Show.
    pub(super) fn show_close_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = self.unsaved_files(cx).into_iter().next() else {
            return;
        };
        self.reveal_editor(&file.view, cx);
        file.view
            .update(cx, |view, cx| view.ask_close_of(file.tab, cx));
        let focus = file.view.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    /// The close question was answered. A saved or dropped file moves the close on: the next file's question, or
    /// the close itself after the last. Cancel ends the close.
    pub(super) fn close_answered(
        &mut self,
        answer: CloseAnswer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.closing.is_none() {
            return;
        }
        match answer {
            CloseAnswer::Failed => {}
            CloseAnswer::Cancelled => self.cancel_closing(window, cx),
            CloseAnswer::Saved | CloseAnswer::Dropped => {
                if self.kit.record().faults().one_question_for_all() {
                    self.answer_all(answer, cx);
                }
                self.continue_closing(window, cx);
            }
        }
    }

    /// The planted fault `one-question-for-all`: the answer given to one file is given to every other as well.
    fn answer_all(&mut self, answer: CloseAnswer, cx: &mut Context<Self>) {
        let code = u8::from(answer != CloseAnswer::Saved);
        let mut left = self.unsaved_files(cx).len();
        while left > 0 {
            let Some(file) = self.unsaved_files(cx).into_iter().next() else {
                break;
            };
            file.view
                .update(cx, |view, cx| view.answer_for(file.tab, code, cx));
            let now = self.unsaved_files(cx).len();
            if now >= left {
                break;
            }
            left = now;
        }
    }

    /// With files left their question shows; with none left the close goes on.
    fn continue_closing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.unsaved_files(cx).is_empty() {
            self.finish_closing(window, cx);
        } else {
            self.show_close_question(window, cx);
        }
    }

    /// Run on every status look: a file saved by hand, without the question, lets the held close go on too.
    pub(super) fn close_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.unsaved_files(cx).is_empty() {
            return;
        }
        if self.closing.is_some() {
            self.finish_closing(window, cx);
        } else if self.stranded {
            self.after_change(window, cx);
        }
    }

    /// Every file is answered: the held close happens.
    fn finish_closing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(hold) = self.closing.take() else {
            return;
        };
        match hold {
            Hold::Window => {
                if self.window_close_goes_on(window, cx) {
                    self.finish_window_close(window, cx);
                }
            }
            Hold::Panes(ids, route) => {
                self.act(window, cx, move |this, window, cx| {
                    this.close_or_ask(ids, route, window, cx)
                });
            }
            Hold::Ended(id) => {
                self.act(window, cx, move |this, _, _| this.close_ended(id));
            }
            Hold::Gone => self.after_change(window, cx),
        }
        // No file is left in the way and no tab was opened meanwhile; the server may have ended with the last one.
        if self.stranded {
            cx.quit();
        }
        cx.notify();
    }

    /// Cancel: the close is dropped. After a shell ended, a new one opens beside the editor in the same folder
    /// (the planted fault `cancel-after-exit-no-shell` leaves the ended pane alone).
    fn cancel_closing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ended = match self.closing.take() {
            Some(Hold::Ended(id)) => Some(id),
            _ => None,
        };
        if (ended.is_some() || self.stranded) && !self.kit.record().faults().cancel_after_exit_no_shell() {
            self.act(window, cx, move |this, window, cx| {
                this.replace_lost_shell(ended, window, cx)
            });
        }
        cx.notify();
    }

    /// Whether the window has files to keep now that it has no tab left.
    pub(super) fn keeps_unsaved(&self, cx: &App) -> bool {
        !self.workspace.groups.is_empty()
            && !self.kit.record().faults().is("exit-loses-editor")
            // Another window has, or is about to take, the files of a project that left.
            && self.unsaved_files(cx).iter().any(|file| !self.editor_away(&file.view))
    }

    /// The server has no tab left for this window, whose editors hold unsaved files: the tab last shown stays in view
    /// with the editors, taking no keys (it may run on in another window), and the files are asked about. `revision`
    /// is the empty workspace's, so the window waits for the next change instead of asking for this one again.
    pub(super) fn strand(&mut self, revision: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.workspace.revision = revision;
        if self.stranded && self.closing.is_some() {
            return;
        }
        let shown = self.workspace.active.min(self.workspace.groups.len() - 1);
        self.workspace.groups = vec![self.workspace.groups.swap_remove(shown)];
        self.workspace.active = 0;
        self.stranded = true;
        for id in self.workspace.groups[0].layout.leaves() {
            if let Some((pane, _)) = self.panes.get(&id) {
                pane.update(cx, |pane, _| pane.set_blocked(true, false));
            }
        }
        if self.closing.is_none() {
            self.closing = Some(Hold::Gone);
            self.show_close_question(window, cx);
        }
    }

    /// Keeps the folder of the shown tab from a look at the server.
    pub(super) fn remember_folder(&mut self, paths: &std::collections::BTreeMap<String, String>) {
        let shown = self.workspace.groups.get(self.workspace.active);
        if let Some(path) = shown.and_then(|group| paths.get(&group.focus)) {
            self.last_folder = Some(path.clone());
        }
    }

    /// A stranded window's group went with its last tab: before it opens another tab it takes a new group, or the tab
    /// would open in another window.
    pub(super) fn take_new_group(&mut self) -> Result<(), String> {
        let Some(own) = self.windows.own.clone().filter(|_| self.stranded) else {
            return Ok(());
        };
        self.windows.refresh(&self.client);
        if self.windows.groups.iter().any(|group| group.id == own && group.open) {
            return Ok(());
        }
        let Some(client) = self.client.client_id() else {
            return Ok(());
        };
        let own = self
            .client
            .name_client_window(&client, "new")
            .map_err(|error| format!("opening a tab in this window: {}", error.message))?;
        self.windows.own = Some(own);
        self.windows.refresh(&self.client);
        self.record_session_window();
        Ok(())
    }

    /// Closes the pane `id`, whose shell ended, if the server still has it.
    fn close_ended(&mut self, id: String) -> Result<(), String> {
        match self.close_terminals(std::slice::from_ref(&id)) {
            Err(why) if self.client.exchange(3, "terminal_info", &json!({"tab_id": id})).is_ok() => Err(why),
            _ => Ok(()),
        }
    }

    /// A new tab whose shell starts in the folder of the one that is gone, whose editors move beside the new one.
    /// `ended` is the pane whose shell ended, which is closed then.
    fn replace_lost_shell(
        &mut self,
        ended: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.server.lost() || self.client.is_closed() {
            self.shell_on_next_server(window, cx);
            return Ok(());
        }
        let lost = ended.clone().or_else(|| self.workspace.groups.first().map(|group| group.focus.clone()));
        let (rows, cols) = self.pane_size(lost.as_deref(), cx);
        let folder = lost
            .and_then(|id| self.client.exchange(3, "terminal_cwd", &json!({"tab_id": id})).ok())
            .and_then(|reply| reply["cwd"].as_str().map(str::to_owned))
            .or_else(|| self.last_folder.clone());
        self.worktrees.spawn_cwd = folder;
        let new = self.spawn_terminal(None, rows, cols);
        self.worktrees.spawn_cwd = None;
        let new = new?;
        self.sync(window, cx)?;
        self.workspace.active = self
            .workspace
            .groups
            .iter()
            .position(|group| group.layout.contains(&new))
            .ok_or("the new tab is missing from the workspace")?;
        self.save()?;
        ended.map_or(Ok(()), |id| self.close_ended(id))
    }

    /// The text of the notice for the files still unsaved.
    fn close_text(&self, hold: &Hold, files: &[Unsaved]) -> String {
        let names = files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        match hold {
            Hold::Window => format!(
                "Save or discard first: {names} {} unsaved changes.",
                if files.len() == 1 { "has" } else { "have" }
            ),
            Hold::Panes(..) => {
                format!("Closing this closes the window. Save or discard first: {names}.")
            }
            Hold::Ended(_) => format!("The shell ended. Save or discard first: {names}."),
            Hold::Gone => format!("This window has no terminal left. Save or discard first: {names}."),
        }
    }

    /// The notice under the title bar while a close waits for unsaved files: what it names, and Show.
    pub(super) fn close_notice(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(hold) = &self.closing else {
            record.landmark_absent("close-notice", 0);
            return None;
        };
        let files = self.unsaved_files(cx);
        let text = self.close_text(hold, &files);
        let entity = cx.entity();
        let show = Control::new(Kind::Button, NOTICE_IDS, "Show")
            .primary()
            .on_click(move |window, cx| {
                entity.update(cx, |this, cx| this.show_close_question(window, cx));
            });
        let bar = div()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .px(px(t::PANE_PADDING))
            .py(px(t::SPACE_8))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(paint(self.colors.foreground, 1.0))
                    .child(super::side_tabs::escape(&text)),
            )
            .child(self.kit.build(SCREEN, show, window, cx));
        Some(
            div()
                .relative()
                .flex_none()
                .flex()
                .flex_col()
                .bg(paint(self.colors.card, 1.0))
                .child(bar)
                .child(
                    div()
                        .flex_none()
                        .w_full()
                        .h(px(t::hairline(window.scale_factor())))
                        .bg(paint(self.colors.border, 1.0)),
                )
                .child(record.landmark_with_text("close-notice", 0, text))
                .into_any_element(),
        )
    }
}
