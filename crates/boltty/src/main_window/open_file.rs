//! Open file (Ctrl+Shift+O): a path typed into a field at the top of the window opens in an editor pane beside the
//! focused terminal pane, as a click in the Files tree does. A path that is not absolute is read from the home folder;
//! a leading `~` is the home folder.

use std::path::PathBuf;

use gpui::{
    AnyElement, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Styled, Window, anchored, deferred, div, point, px,
};

use super::MainWindow;
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    popover::keeps_mouse,
    text_field::{Look, TextField},
    tokens as t,
};

/// The screen the field is recorded under: the main window's.
const SCREEN: &str = "main-window";
/// The field's control id.
const OPEN_FILE_ID: u32 = 27_000;
/// The prompt's width and its distance from the window's top, logical px.
const PROMPT_WIDTH: f32 = 520.0;
const PROMPT_TOP: f32 = 48.0;
const OPEN_FILE_GROUP: Group = Group::vertical("open-file");

/// The prompt while it is open: the path's field and its keyboard handle.
pub(super) struct OpenFilePrompt {
    path: TextField,
    focus: FocusHandle,
}

/// The file a typed path names: `~` and paths that are not absolute are read from the home folder.
fn path_of(typed: &str) -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let typed = typed.trim();
    if let Some(rest) = typed.strip_prefix("~/") {
        return home.join(rest);
    }
    if typed == "~" {
        return home;
    }
    let path = PathBuf::from(typed);
    if path.is_absolute() {
        path
    } else {
        home.join(path)
    }
}

thread_local! {
    /// The field of the last prompt, for the planted fault `field-keeps-old-caret`.
    static LAST: std::cell::RefCell<TextField> = std::cell::RefCell::default();
}

impl MainWindow {
    /// Ctrl+Shift+O: the prompt opens, with the keyboard.
    pub(super) fn open_file_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let path = if self.kit.record().faults().is("field-keeps-old-caret") {
            LAST.with_borrow(TextField::clone)
        } else {
            TextField::default()
        };
        self.open_file = Some(OpenFilePrompt { path, focus });
        cx.notify();
    }

    /// A key while the prompt is open: Enter to open, Escape to close, the rest is the field's. Always taken.
    pub(super) fn open_file_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(prompt) = &self.open_file else {
            return false;
        };
        match event.keystroke.key.as_str() {
            "escape" => {
                self.open_file = None;
                self.focus_last_pane(window, cx);
            }
            "enter" => {
                let path = path_of(&prompt.path.text());
                self.open_file = None;
                self.focus_last_pane(window, cx);
                if !path.as_os_str().is_empty() {
                    self.open_editor(&path.to_string_lossy(), window, cx);
                }
            }
            _ => {
                if let Some(told) = prompt.path.clone().key(event, cx) {
                    self.field_told(told, cx);
                }
            }
        }
        cx.notify();
        true
    }

    /// The keyboard back to the terminal pane it came from.
    fn focus_last_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self
            .workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.focus.clone());
        if let Some((entity, _)) = pane.and_then(|id| self.panes.get(&id)) {
            let focus = entity.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        }
    }

    /// The prompt, over the top of the window while it is open.
    pub(super) fn open_file_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(prompt) = &self.open_file else {
            record.landmark_absent("open-file", 0);
            return None;
        };
        let look = Look::new("open", SCREEN, Some(OPEN_FILE_ID), &self.colors, record).typed_with(Some(prompt.focus.clone()));
        let tell = Self::field_tell(cx, |_, _, _| ());
        let field = Control::new(Kind::Field, OPEN_FILE_ID, "Open file")
            .group(OPEN_FILE_GROUP)
            .focus(prompt.focus.clone());
        let field = prompt.path.clone().into_control(field, look, tell);
        let width = f32::from(window.viewport_size().width);
        let left = ((width - PROMPT_WIDTH) / 2.0).max(0.0);
        let body = keeps_mouse(div())
            .relative()
            .w(px(PROMPT_WIDTH))
            .p(px(t::SPACE_6))
            .rounded_surface(self.kit.record(), "open-file", t::RADIUS_MEDIUM)
            .border_1()
            .border_color(paint(self.colors.border, 1.0))
            .bg(paint(self.colors.card, 1.0))
            .font_family(crate::controls::interface_font())
            .text_size(px(t::TEXT_UI))
            .track_focus(&prompt.focus)
            .child(self.kit.build(SCREEN, field, window, cx))
            .child(record.landmark("open-file", 0));
        Some(
            deferred(
                anchored()
                    .position(point(px(left), px(PROMPT_TOP)))
                    .child(body),
            )
            .priority(2)
            .into_any_element(),
        )
    }
}
