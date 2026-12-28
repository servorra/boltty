//! The help panel in a window of its own: "Open in its own window" in the panel's header or the palette moves the
//! panel out of its column beside the pane into a separate window, and "Put back" docks it again.
//!
//! The window draws the same panel as the column (help_panel.rs draws both), with the main window's conversation
//! state, so the two are one conversation, live both ways: the window follows the main window's focused pane,
//! a question asked there continues that pane's thread, Put in input fills the main window's input, and Ask about
//! this in the main window brings the help window to the front. Nothing about what the panel may do changes: output
//! is masked by the session server before any model sees it, and nothing runs.
//!
//! The window uses the main window's colours, Corner roundness and Animations setting as they are now, so a change
//! of any reaches it at once. It draws from a look of the panel (`HelpLook`) that it reads after each change of the
//! main window, outside its own frames, and draws again only when that look changed: drawing reads nothing of the
//! main window, so the main window's own changes (a command's output, its input, its status) draw no frame here. Closing it loses nothing: the panel is closed, and Ctrl+Shift+H shows it beside the
//! pane again. Its size is kept, across a restart too, in the state folder.

use std::path::PathBuf;

use boltty_state::themes::Colors;
use gpui::{
    AnyWindowHandle, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement, Pixels, Render, Size,
    Styled, Subscription, WeakEntity, Window, div,
};
use serde_json::json;

use super::{MainWindow, help_panel::HelpLook, paint};
use crate::{
    controls::{Kit, interface_font},
    tokens as t,
};

/// The help window's name in the control record: its controls' screen.
pub(super) const HELP_SCREEN: &str = "help-window";
/// The help window's size the first time it opens, in logical pixels.
const FIRST_SIZE: (f32, f32) = (440.0, 640.0);
/// The smallest size kept for the next opening, so a window squeezed to nothing does not come back that way.
const SMALLEST_KEPT: f32 = 200.0;
/// The file in the state folder that keeps the window's size: "WIDTH HEIGHT".
const SIZE_FILE: &str = "help-window-size";

/// The open help window: its window, and its view.
pub(super) struct Undocked {
    handle: AnyWindowHandle,
    view: WeakEntity<HelpWindow>,
}

/// The help window's view: it draws the main window's help panel with its own controls and record.
pub(super) struct HelpWindow {
    main: WeakEntity<MainWindow>,
    /// What the panel draws, as last read from the main window; None once AI features are off.
    look: Option<HelpLook>,
    /// The composer's focus, shared with the main window's panel state.
    field: FocusHandle,
    /// Reads the look again after each change of the main window.
    _follow: Option<Subscription>,
    /// The window's own controls, with a record of its own whose landmark lines carry `window` "help".
    kit: Kit,
    /// How many row and card landmarks the panel drew here last, as the main window keeps for its column.
    drawn: (u32, u32),
    /// The same for the notices and the compaction lines.
    drawn_lines: (u32, u32),
    /// The frames the window has drawn, for the record's `help-window` landmark.
    frames: u64,
    /// The colours the window opened with (the planted `helpwin-own-theme` keeps them).
    first_colors: Colors,
    /// The window's size as last drawn, kept when the window goes.
    size: Size<Pixels>,
    /// The window is going: it draws nothing more and its record has said so.
    retired: bool,
}

impl HelpWindow {
    fn new(
        main: WeakEntity<MainWindow>,
        kit: Kit,
        colors: Colors,
        field: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The window manager's close: the panel is closed and its conversation stays.
        let closing = main.clone();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = closing.update(cx, |main, cx| main.help_window_closed(cx));
            true
        });
        crate::window_frame::watch(window);
        let follow = main
            .upgrade()
            .map(|entity| cx.observe(&entity, |this, main, cx| this.follow(&main, cx)));
        HelpWindow {
            main,
            look: None,
            field,
            _follow: follow,
            kit,
            drawn: (0, 0),
            drawn_lines: (0, 0),
            frames: 0,
            first_colors: colors,
            size: window.viewport_size(),
            retired: false,
        }
    }

    /// Reads the panel's look from the main window after one of its changes, and draws again only when it differs
    /// (the planted `helpwin-redraws-with-main` draws again after every change of the main window).
    fn follow(&mut self, main: &Entity<MainWindow>, cx: &mut Context<Self>) {
        if self.retired {
            return;
        }
        let look = main.update(cx, |main, cx| main.help_window_look(cx));
        let faults = self.kit.record().faults();
        if look != self.look || faults.is("helpwin-redraws-with-main") {
            self.look = look;
            cx.notify();
        }
    }

    /// The window is going: the record says that nothing of it is drawn any more, and it draws nothing again.
    fn retire(&mut self) -> Size<Pixels> {
        self.retired = true;
        let mut gone: Vec<(&'static str, u32)> = vec![
            ("help-window", 0),
            ("help-panel", 0),
            ("help-header", 0),
            ("help-model", 0),
            ("help-composer", 0),
            ("ai-wait", 0),
            ("ai-cache-share", 0),
        ];
        gone.extend((0..self.drawn.0).map(|index| ("help-row", index)));
        gone.extend((0..self.drawn.1).map(|index| ("help-card", index)));
        gone.extend((0..self.drawn_lines.0).map(|index| ("ai-notice", index)));
        gone.extend((0..self.drawn_lines.1).map(|index| ("ai-compaction-line", index)));
        self.kit.record().write_gone_now(&gone);
        self.size
    }
}

impl Render for HelpWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.retired {
            return div().into_any_element();
        }
        self.frames += 1;
        self.kit.begin_frame();
        self.size = window.viewport_size();
        let faults = self.kit.record().faults();
        // The planted `helpwin-redraws` asks for another frame after every one.
        if faults.is("helpwin-redraws") {
            window.request_animation_frame();
        }
        let Some(main) = self.main.upgrade() else {
            return div().into_any_element();
        };
        // The planted `helpwin-own-theme` keeps the colours the window opened with.
        let colors = match &self.look {
            Some(_) if faults.is("helpwin-own-theme") => self.first_colors.clone(),
            Some(look) => look.colors.clone(),
            None => self.first_colors.clone(),
        };
        let panel = match &self.look {
            Some(look) if look.offered => {
                self.kit.set_colors(colors.clone());
                // The planted `helpwin-ignores-animations` lets the window's controls fade with animations off.
                self.kit
                    .set_motion(look.motion || faults.is("helpwin-ignores-animations"));
                Some(look.draw(
                    &self.kit,
                    self.field.clone(),
                    (&mut self.drawn, &mut self.drawn_lines),
                    main,
                    window,
                    cx,
                ))
            }
            _ => {
                super::help_panel::write_gone(self.kit.record(), &mut self.drawn, &mut self.drawn_lines);
                None
            }
        };
        let mut fields = serde_json::Map::new();
        fields.insert("frames".into(), json!(self.frames));
        let record = self.kit.record().clone();
        let frame = crate::window_frame::Frame::of(window, cx);
        let bar = frame.as_ref().map(|frame| frame.title_bar(crate::TITLE));
        let layer = frame.map(|frame| {
            let main = self.main.clone();
            let close = move |window: &mut Window, cx: &mut gpui::App| {
                let _ = main.update(cx, |main, cx| main.help_window_closed(cx));
                window.remove_window();
            };
            frame.over(&self.kit, HELP_SCREEN, &colors, false, close, window, cx)
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(paint(t::frame(&colors), 1.0))
            .font_family(interface_font())
            .text_color(paint(colors.foreground, 1.0))
            .on_key_down(|event, _, _| crate::whole_text::key_untaken(event))
            .child(crate::whole_text::handler())
            .children(bar)
            .child(
                // Under the window's own bar the panel takes what is left of the height.
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .children(panel),
            )
            .children(layer)
            .child(record.landmark_with_fields("help-window", 0, fields))
            .child(record.flush())
            .into_any_element()
    }
}

/// Where the window's size is kept.
fn size_file() -> Option<PathBuf> {
    boltty_state::platform::state_folder().map(|folder| folder.join(SIZE_FILE))
}

/// The size kept by an earlier window, if one was.
fn kept_size() -> Option<(f32, f32)> {
    let text = std::fs::read_to_string(size_file()?).ok()?;
    let mut words = text.split_whitespace().map(str::parse::<f32>);
    match (words.next(), words.next()) {
        (Some(Ok(width)), Some(Ok(height)))
            if width >= SMALLEST_KEPT && height >= SMALLEST_KEPT =>
        {
            Some((width, height))
        }
        _ => None,
    }
}

/// Keeps the size for the next window; a failure only means the next window opens at its first size.
fn keep_size(size: (f32, f32)) {
    let Some(path) = size_file() else { return };
    if let Some(folder) = path.parent()
        && std::fs::create_dir_all(folder).is_err()
    {
        return;
    }
    let _ = std::fs::write(path, format!("{} {}\n", size.0.round(), size.1.round()));
}

impl MainWindow {
    /// "Open in its own window": the panel leaves its column for a window of its own, with the keyboard in its
    /// composer. Offered only with AI features on, and not in a remote window (the planted `helpwin-remote-opens`
    /// opens it there too). An open help window comes to the front.
    pub(super) fn open_help_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        if !self.help_offered() || (self.remote.is_some() && !faults.is("helpwin-remote-opens")) {
            return;
        }
        if self.help.window.is_some() {
            self.bring_help_window(cx);
            return;
        }
        if self.help.opening {
            return;
        }
        self.help.opening = true;
        self.help.main_handle = Some(window.window_handle());
        self.help.window_pane = self.focused_pane(window, cx);
        // The planted `helpwin-size-forgotten` opens at the first size every time.
        let size = if faults.is("helpwin-size-forgotten") {
            FIRST_SIZE
        } else {
            *self
                .help
                .window_size
                .get_or_insert_with(|| kept_size().unwrap_or(FIRST_SIZE))
        };
        // The planted `helpwin-ignores-animations` lets the window's controls fade with animations off.
        let motion = self.kit.motion() || faults.is("helpwin-ignores-animations");
        let kit = Kit::new(
            self.kit.record().for_window("help"),
            self.colors.clone(),
            motion,
        );
        let colors = self.colors.clone();
        let field = self
            .help
            .field
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let main = cx.weak_entity();
        let composer = field.clone();
        cx.defer(move |cx| {
            let title = format!("Help \u{b7} {}", crate::TITLE);
            let opened = cx.open_window(crate::window_options(size, &title), |window, cx| {
                cx.new(|cx| HelpWindow::new(main.clone(), kit, colors, composer, window, cx))
            });
            let undocked = opened.ok().and_then(|handle| {
                handle
                    .update(cx, |_, window, cx| {
                        window.focus(&field, cx);
                        Undocked {
                            handle: window.window_handle(),
                            view: cx.weak_entity(),
                        }
                    })
                    .ok()
            });
            let _ = main.update(cx, |this, cx| {
                this.help.opening = false;
                if let Some(undocked) = undocked {
                    this.help.window = Some(undocked);
                    // The planted `helpwin-stays-docked` leaves the column open as well.
                    if !this.kit.record().faults().is("helpwin-stays-docked") {
                        this.help.open = false;
                    }
                }
                cx.notify();
            });
        });
    }

    /// Brings the help window to the front with the keyboard in its composer.
    pub(super) fn bring_help_window(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.help.window.as_ref().map(|undocked| undocked.handle) else {
            return;
        };
        let field = self
            .help
            .field
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                window.activate();
                window.focus(&field, cx);
                window.refresh();
            });
        });
    }

    /// The help window goes (for any reason): its record says so and its size is kept. Returns its window, still to
    /// be closed by the caller unless it is closing already.
    fn end_help_window(&mut self, cx: &mut Context<Self>) -> Option<AnyWindowHandle> {
        let undocked = self.help.window.take()?;
        if let Ok(size) = undocked.view.update(cx, |view, _| view.retire()) {
            let size = (f32::from(size.width), f32::from(size.height));
            if size.0 >= SMALLEST_KEPT && size.1 >= SMALLEST_KEPT {
                self.help.window_size = Some(size);
                keep_size(size);
            }
        }
        cx.notify();
        Some(undocked.handle)
    }

    /// Closes the help window from the main window's side (AI features turned off, the main window closing). The
    /// panel stays closed; the conversation stays.
    pub(super) fn close_help_window(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.end_help_window(cx) {
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
    }

    /// The window manager closed the help window: the panel is closed and nothing of the conversation is lost (the
    /// planted `helpwin-close-clears` clears it).
    fn help_window_closed(&mut self, cx: &mut Context<Self>) {
        self.end_help_window(cx);
        self.help.open = false;
        if self.kit.record().faults().is("helpwin-close-clears")
            && let Some(pane) = self.help.shown.clone()
        {
            let _ = self
                .client
                .exchange(4, "ai_clear", &json!({"tab_id": pane}));
            self.help.threads.remove(&pane);
        }
        cx.notify();
    }

    /// "Put back" in the help window: the window goes and the panel is back in its column beside the pane, with the
    /// same conversation and the keyboard in its composer (the planted `helpwin-putback-loses` docks it empty).
    pub(super) fn put_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.end_help_window(cx).is_none() {
            return;
        }
        window.remove_window();
        self.help.open = true;
        if self.kit.record().faults().is("helpwin-putback-loses")
            && let Some(pane) = self.help.shown.clone()
        {
            self.help.threads.remove(&pane);
        }
        let field = self
            .help
            .field
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        if let Some(main) = self.help.main_handle {
            cx.defer(move |cx| {
                let _ = main.update(cx, |_, window, cx| {
                    window.activate();
                    window.focus(&field, cx);
                });
            });
        }
        cx.notify();
    }
}
