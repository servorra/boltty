//! The window's editor panes. A file clicked in the Files tree opens in an editor pane to the right of the focused
//! terminal pane, as in today's window. The session server's workspace holds terminals only, so editor panes are the
//! window's own (today's window kept them in a layout of its own around the terminals too): each sits beside one
//! terminal pane and shares that pane's room in the split tree equally with it.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
};

use boltty_edit::Open;
use boltty_editor::{Clock, Editor};

use crate::editor_pane::SyntaxColors;
use gpui::{
    AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Styled, Subscription,
    Window, div, px,
};

use super::MainWindow;
use crate::{
    editor_pane::{EditorEvent, EditorSetup, EditorView, SharedLsp},
    grid_element::colour,
    palette::Palette,
    window_theme::window_theme,
};
use boltty_core::layout::Axis;

/// Files larger than this are not opened: the buffer would hold it all in memory.
const MAX_FILE_BYTES: u64 = 1 << 30;

struct Attached {
    /// The terminal pane the editor sits beside.
    beside: String,
    /// The pane's slot, the index of its landmarks.
    slot: u32,
    view: Entity<EditorView>,
    _closed: Subscription,
}

pub(super) struct Editors {
    attached: Vec<Attached>,
    /// The next pane's slot: its landmarks' index and its controls' ids, never reused while the window lives.
    next_slot: u32,
    syntax: SyntaxColors,
    /// The window's language servers, shared by every editor pane.
    lsp: SharedLsp,
    /// Why the last file clicked was not opened (binary, too big), shown in the status line in the place of a pane.
    pub(super) refused: Option<String>,
    /// Panes closed since the last frame, (slot, tabs): the next frame marks their landmarks absent.
    closed: std::cell::RefCell<Vec<(u32, u32)>>,
    /// The agent's change under review in an editor pane, and whose it is.
    pub(super) review: Option<super::review::Link>,
    /// The editor panes' palette, from the window theme alone (see [`MainWindow::editor_palette`]); None until an
    /// editor pane first needs it.
    palette: Option<Palette>,
}

/// How a file is opened: as a preview tab, at a place, read-only for being outside the project.
#[derive(Clone, Copy, Default)]
struct Opening {
    preview: bool,
    /// Line and column, from 1.
    at: Option<(usize, usize)>,
    outside: bool,
}

impl Opening {
    /// The place and the read-only mark, on the tab just opened.
    fn apply(self, view: &mut EditorView, cx: &mut Context<EditorView>) {
        if self.outside {
            view.mark_outside(cx);
        }
        if let Some((line, column)) = self.at {
            view.go_to(line, column, cx);
        }
    }
}

/// The `editor-notice` landmark's index for a file that was not opened: past every pane's slot.
pub(super) const REFUSED_NOTICE: u32 = 1_000_000;

impl Editors {
    pub(super) fn new(syntax: SyntaxColors, lsp: SharedLsp) -> Self {
        Editors {
            attached: Vec::new(),
            next_slot: 0,
            syntax,
            lsp,
            refused: None,
            closed: std::cell::RefCell::default(),
            review: None,
            palette: None,
        }
    }
}

impl MainWindow {
    /// Gives every editor pane the window's terminal text, after the config changed it.
    pub(super) fn retext_editors(&self, cx: &mut Context<Self>) {
        for attached in &self.editors.attached {
            attached
                .view
                .update(cx, |view, cx| view.set_text(&self.text, cx));
        }
    }

    /// Gives every editor pane the window's colours, after the theme or the terminal colours changed.
    pub(super) fn recolor_editors(&mut self, syntax: SyntaxColors, cx: &mut Context<Self>) {
        self.editors.syntax = syntax;
        let palette = self.editor_palette();
        for attached in &self.editors.attached {
            attached.view.update(cx, |view, cx| {
                view.set_colors(palette.clone(), syntax, self.colors.clone(), cx);
            });
        }
    }

    /// The editor panes' palette: the window theme's colours with none of `terminal_colors`, which colours the
    /// terminal panes only. Editor colours follow the window theme (docs/config.md, "Editor colours"), so a
    /// terminal colour scheme never reaches an editor's background, selection, caret or find marks. The theme is
    /// resolved as [`MainWindow::apply_theme`] does; while it cannot be (the window shows why), the last palette
    /// worked out stays.
    fn editor_palette(&mut self) -> Palette {
        let resolved = self.settings.config().cloned().and_then(|mut config| {
            self.overrides.apply(&mut config);
            let named = self.settings.keys_set();
            let is_set = |name: &str| named.iter().any(|set| set == name);
            let faults = self.kit.record().faults();
            let omarchy = self
                .omarchy
                .in_use(&config, &is_set, faults)
                .then(|| self.omarchy.theme());
            let theme = window_theme(
                &config,
                &is_set,
                &self.themes,
                self.theme_preview.as_deref(),
                omarchy.as_ref(),
            )
            .ok()?;
            config.terminal_colors = Default::default();
            Some(Palette::from_config(&config, &theme))
        });
        if let Some(palette) = resolved {
            self.editors.palette = Some(palette);
        }
        self.editors
            .palette
            .clone()
            .unwrap_or_else(|| self.palette.clone())
    }

    /// Opens a file in a lasting tab of the editor pane beside the focused terminal pane and gives it the keyboard.
    /// The editor pane that has `path` open in a tab.
    pub(super) fn editor_for(&self, path: &str, cx: &gpui::App) -> Option<Entity<EditorView>> {
        let path = Path::new(path);
        self.editors
            .attached
            .iter()
            .find(|attached| {
                attached
                    .view
                    .read(cx)
                    .paths()
                    .iter()
                    .any(|open| open == path)
            })
            .map(|attached| attached.view.clone())
    }

    /// Every editor pane of the window.
    pub(super) fn editor_views(&self) -> Vec<Entity<EditorView>> {
        self.editors
            .attached
            .iter()
            .map(|attached| attached.view.clone())
            .collect()
    }

    pub(super) fn open_editor(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_editor_with(Path::new(path), Opening::default(), window, cx);
    }

    /// A Files single click: the file in a preview tab, which the next preview replaces (a lasting tab under the
    /// planted fault `preview-never`).
    pub(super) fn open_editor_preview(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let preview = !self.kit.record().faults().preview_never();
        let opening = Opening {
            preview,
            ..Opening::default()
        };
        self.open_editor_with(Path::new(path), opening, window, cx);
    }

    /// A `path:line[:column]` from the terminal: the file in a lasting tab with the cursor at `line` and `column`
    /// (from 1, as printed; column 1 when none was), read-only when it is `outside` the terminal's project.
    pub(super) fn open_editor_at(
        &mut self,
        path: &Path,
        line: usize,
        column: usize,
        outside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let opening = Opening {
            preview: false,
            at: Some((line, column)),
            outside,
        };
        self.open_editor_with(path, opening, window, cx);
    }

    /// Opens a file in the editor pane beside the focused terminal pane, or in a new one when it has none, and gives
    /// it the keyboard.
    fn open_editor_with(
        &mut self,
        path: &Path,
        opening: Opening,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = path.display().to_string();
        let path = shown.as_str();
        let Some(beside) = self.focused_pane(window, cx) else {
            self.notice = Some("there is no pane to open the file beside".into());
            cx.notify();
            return;
        };
        // A file that is not UTF-8 opens read-only (Y78 A) or not at all (`editor_non_utf8`); a binary file is not
        // opened.
        let options = Open {
            non_utf8: self.editors.lsp.borrow().non_utf8(),
        };
        let too_big = std::fs::metadata(path).is_ok_and(|meta| meta.len() > MAX_FILE_BYTES);
        let opened = if too_big {
            Err(None)
        } else {
            Editor::open_with(Path::new(path), options, Clock::system()).map_err(Some)
        };
        let editor = match opened {
            Ok(editor) => editor,
            Err(error) => {
                let refused = match error {
                    None => "This file is too big to open (over 1 GiB).".to_owned(),
                    Some(boltty_edit::Error::Binary) => {
                        "This file is binary and is not opened.".to_owned()
                    }
                    Some(boltty_edit::Error::InvalidUtf8) => {
                        "This file is not valid UTF-8 and is not opened.".to_owned()
                    }
                    Some(error) => format!("opening {path}: {error}"),
                };
                self.editors.refused = Some(refused.clone());
                self.notice = Some(refused);
                cx.notify();
                return;
            }
        };
        let existing = self
            .editors
            .attached
            .iter()
            .find(|attached| attached.beside == beside)
            .map(|attached| attached.view.clone());
        if let Some(view) = existing {
            view.update(cx, |view, cx| {
                view.add_tab(Path::new(path).to_path_buf(), editor, opening.preview, cx);
                opening.apply(view, cx);
            });
            let focus = view.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
            self.notice = None;
            self.editors.refused = None;
            cx.notify();
            return;
        }
        let palette = self.editor_palette();
        let setup = EditorSetup {
            path: Path::new(path).to_path_buf(),
            editor,
            preview: opening.preview,
            lsp: Rc::clone(&self.editors.lsp),
            palette,
            text: self.text.clone(),
            syntax: self.editors.syntax,
            colors: self.colors.clone(),
            kit: self.kit.clone(),
            trace: Rc::clone(&self.trace),
            slot: self.editors.next_slot,
        };
        let slot = self.editors.next_slot;
        self.editors.next_slot += 1;
        let view = cx.new(|cx| EditorView::new(setup, cx));
        view.update(cx, |view, cx| opening.apply(view, cx));
        let closed = cx.subscribe_in(&view, window, |this, view, event, window, cx| match event {
            EditorEvent::Closed => this.drop_editor(view, window, cx),
            EditorEvent::ReviewDecided { edit, accepted } => {
                this.review_decided(edit, *accepted, cx);
                // Answering the agent may move the keyboard to its pane; the review goes on in the editor.
                let focus = view.read(cx).focus_handle().clone();
                window.focus(&focus, cx);
            }
            EditorEvent::OpenSettings => this.open_settings(window, cx),
            EditorEvent::CloseAnswered(answer) => this.close_answered(*answer, window, cx),
        });
        let focus = view.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        self.editors.attached.push(Attached {
            beside,
            slot,
            view,
            _closed: closed,
        });
        self.notice = None;
        self.editors.refused = None;
        cx.notify();
    }

    /// Takes a closed editor pane out and gives the keyboard to the terminal pane it sat beside.
    fn drop_editor(
        &mut self,
        view: &Entity<EditorView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(place) = self
            .editors
            .attached
            .iter()
            .position(|attached| &attached.view == view)
        else {
            return;
        };
        let attached = self.editors.attached.remove(place);
        self.editors
            .closed
            .borrow_mut()
            .push(attached.view.read(cx).slot_and_tabs());
        if let Some(pane) = self.panes.get(&attached.beside) {
            window.focus(&pane.0.read(cx).focus_handle().clone(), cx);
        }
        cx.notify();
    }

    /// The editor's settings changed (Settings, the config file): every editor pane takes them now.
    pub(super) fn apply_editor_settings(
        &mut self,
        config: &boltty_state::config::Config,
        cx: &mut Context<Self>,
    ) {
        self.editors.lsp.borrow_mut().update(
            config.language_servers.clone(),
            config.editor.clone(),
            config.lsp.restarts,
        );
        for attached in &self.editors.attached {
            attached.view.update(cx, |_, cx| cx.notify());
        }
    }

    /// The files open in editor tabs, one path per tab, in the panes' order.
    pub(super) fn editor_files(&self, cx: &gpui::App) -> Vec<PathBuf> {
        self.editors
            .attached
            .iter()
            .flat_map(|attached| attached.view.read(cx).paths())
            .collect()
    }

    /// Marks absent the landmarks of every editor pane this frame does not draw: closed since the last frame, or
    /// beside a terminal pane outside the active tab (an editor belongs to the pane it sits beside, and with grouping
    /// per project to that pane's tab and project). It runs while the window draws, before the
    /// panes: the record keeps what the frame being drawn writes, and a drawn pane writes its own over it.
    pub(super) fn forget_hidden_editors(&self, cx: &gpui::App) {
        let record = self.kit.record();
        for (slot, tabs) in self.editors.closed.borrow_mut().drain(..) {
            crate::editor_pane::forget_landmarks(record, slot, tabs);
        }
        let leaves = self
            .workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.layout.leaves())
            .unwrap_or_default();
        for attached in &self.editors.attached {
            if !leaves.contains(&attached.beside) {
                let (slot, tabs) = attached.view.read(cx).slot_and_tabs();
                crate::editor_pane::forget_landmarks(record, slot, tabs);
            }
        }
    }

    /// Whether an editor pane (its text or one of its own controls) has the keyboard.
    pub(super) fn editor_has_focus(&self, window: &Window, cx: &gpui::App) -> bool {
        self.editors
            .attached
            .iter()
            .any(|attached| attached.view.read(cx).focus_handle().contains_focused(window, cx))
    }

    /// The terminal pane beside which the editor that has the keyboard sits, if an editor has it.
    pub(super) fn focused_editor_beside(&self, window: &Window, cx: &gpui::App) -> Option<String> {
        self.editors
            .attached
            .iter()
            .find(|attached| attached.view.read(cx).focus_handle().contains_focused(window, cx))
            .map(|attached| attached.beside.clone())
    }

    /// Whether a field of an editor's find widget has the keyboard: Escape there is the editor's.
    pub(super) fn editor_find_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.editors
            .attached
            .iter()
            .any(|attached| attached.view.read(cx).find_focused(window))
    }

    /// Ctrl+Shift+W in an editor pane: it closes, or says why it does not. False when no editor pane has the keyboard.
    pub(super) fn close_focused_editor(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(view) = self
            .editors
            .attached
            .iter()
            .map(|attached| attached.view.clone())
            // Focus may sit on one of the pane's own controls (its tab, the find widget), still inside it.
            .find(|view| view.read(cx).focus_handle().contains_focused(window, cx))
        else {
            return false;
        };
        view.update(cx, EditorView::request_close);
        true
    }

    /// Shows the tab that draws editor pane `view`, which sits beside a terminal pane of some tab.
    pub(super) fn reveal_editor(&mut self, view: &Entity<EditorView>) {
        let Some(beside) = self
            .editors
            .attached
            .iter()
            .find(|attached| &attached.view == view)
            .map(|attached| attached.beside.clone())
        else {
            return;
        };
        if let Some(index) = self
            .workspace
            .groups
            .iter()
            .position(|group| group.layout.contains(&beside))
            && index != self.workspace.active
        {
            self.workspace.active = index;
            let _ = self.save();
        }
    }

    /// Editor panes whose terminal pane has gone move beside the active tab's focused pane, so none is lost.
    pub(super) fn rehome_editors(&mut self) {
        let leaves: Vec<String> = self
            .workspace
            .groups
            .iter()
            .flat_map(|group| group.layout.leaves())
            .collect();
        let Some(home) = self
            .workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.focus.clone())
        else {
            return;
        };
        for attached in &mut self.editors.attached {
            if !leaves.contains(&attached.beside) {
                attached.beside.clone_from(&home);
            }
        }
    }

    /// A terminal pane's room in the split tree, with the editor panes beside it sharing it equally.
    pub(super) fn editors_beside(
        &self,
        id: &str,
        share: f32,
        pane: AnyElement,
        scale: f32,
    ) -> AnyElement {
        let editors: Vec<AnyElement> = self
            .editors
            .attached
            .iter()
            .filter(|attached| attached.beside == id)
            .map(|attached| {
                div()
                    .flex()
                    .flex_basis(px(0.0))
                    .flex_grow(share)
                    .min_w_0()
                    .min_h_0()
                    .relative()
                    .child(
                        div()
                            .flex()
                            .size_full()
                            .overflow_hidden()
                            .bg(colour(
                                self.editors
                                    .palette
                                    .as_ref()
                                    .unwrap_or(&self.palette)
                                    .background,
                            ))
                            .child(attached.view.clone()),
                    )
                    // The landmark measures the pane's box; flush panes have no border, the divider before it does.
                    .child(self.kit.record().landmark("editor-pane", attached.slot))
                    .into_any_element()
            })
            .collect();
        if editors.is_empty() {
            return pane;
        }
        let mut row = div()
            .flex()
            .flex_row()
            .flex_basis(px(0.0))
            .flex_grow(share)
            .min_w_0()
            .min_h_0()
            .child(pane);
        for editor in editors {
            row = row.child(self.hairline(Axis::Columns, scale)).child(editor);
        }
        row.into_any_element()
    }
}
