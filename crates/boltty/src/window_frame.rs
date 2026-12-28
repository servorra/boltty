//! The window's own frame, on a desktop that draws none (GNOME on Wayland): minimize, maximize and close buttons in
//! the title bar, moving the window by the bar, resizing it by its edges, and a hairline around it. On a desktop that
//! frames its windows, and on X11, `Frame::of` is None and nothing here is drawn.
//!
//! Which buttons show is the config's `window_buttons`: all three on the right, or the desktop's own choice and
//! sides. A button the desktop says it cannot act on is left out either way.

use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
};

use boltty_state::{config::WindowButtons, themes::Colors};
use gpui::{
    AnyElement, App, CursorStyle, Decorations, Div, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, ParentElement, ResizeEdge, Styled, Tiling, Window, WindowButton,
    WindowButtonLayout, div, px,
};
use serde_json::json;

use crate::{
    control_look::{Kind, paint},
    control_record::Faults,
    controls::{Control, Kit},
    icons::Icon,
    popover::keeps_mouse,
    tokens as t,
};

/// The buttons' control ids: minimize, maximize, close.
const FIRST_ID: u32 = 27_400;
/// How far in from an edge, and along it from a corner, a press resizes the window.
const EDGE: f32 = 5.0;
const CORNER: f32 = 10.0;
/// Bare title bar kept beside the buttons, so a bar full of tabs can still move the window.
const GRAB_WIDTH: f32 = t::SPACE_24;

/// The config's `window_buttons` is "desktop".
static AS_DESKTOP: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The left button went down on the bar and has not moved yet: the next move takes the window along. A press
    /// alone must not, or the desktop would take the second press of a double click.
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

/// Takes the config's `window_buttons`, at start and whenever the settings file changes.
pub fn configure(buttons: WindowButtons) {
    AS_DESKTOP.store(buttons == WindowButtons::Desktop, Ordering::Relaxed);
}

/// How much of the window's top its own buttons need to themselves: the title bar where Boltty draws the frame, else 0.
pub fn bar_height(window: &Window) -> f32 {
    match window.window_decorations() {
        Decorations::Client { .. } => t::TITLE_BAR_HEIGHT,
        Decorations::Server => 0.0,
    }
}

/// Draws the window again when the desktop's choice of buttons changes.
pub fn watch(window: &Window) {
    window
        .observe_button_layout_changed(|window, _| window.refresh())
        .detach();
}

/// The frame a window draws for itself in this frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    tiling: Tiling,
    maximized: bool,
    left: Vec<WindowButton>,
    right: Vec<WindowButton>,
}

impl Frame {
    /// The window's frame, or None where the desktop draws it (the planted `frame-over-framed` draws one there too;
    /// the planted `frame-ignores-desktop` shows all three buttons whatever the setting).
    pub fn of(window: &Window, cx: &App) -> Option<Self> {
        let faults = Faults::from_environment();
        let tiling = match window.window_decorations() {
            Decorations::Client { tiling } => tiling,
            Decorations::Server if faults.is("frame-over-framed") => Tiling::default(),
            Decorations::Server => return None,
        };
        let layout = if AS_DESKTOP.load(Ordering::Relaxed) && !faults.is("frame-ignores-desktop") {
            cx.button_layout()
        } else {
            None
        }
        .unwrap_or_else(WindowButtonLayout::linux_default);
        let can = window.window_controls();
        let offered = |side: &[Option<WindowButton>]| {
            side.iter()
                .flatten()
                .copied()
                .filter(|button| match button {
                    WindowButton::Minimize => can.minimize,
                    WindowButton::Maximize => can.maximize,
                    WindowButton::Close => true,
                })
                .collect::<Vec<_>>()
        };
        Some(Self {
            tiling,
            maximized: window.is_maximized(),
            left: offered(&layout.left),
            right: offered(&layout.right),
        })
    }

    /// `bar`, the window's title bar, with room at its ends for the buttons `buttons` lays there.
    pub fn around(&self, bar: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .w_full()
            .h(px(t::TITLE_BAR_HEIGHT))
            .child(grab(div().flex_none().h_full().w(px(room(&self.left)))))
            .child(div().flex_1().min_w_0().child(bar))
            .child(grab(
                div()
                    .flex_none()
                    .h_full()
                    .w(px(GRAB_WIDTH + room(&self.right))),
            ))
            .into_any_element()
    }

    /// A title bar for a window that has none of its own: its title, and room for the buttons.
    pub fn title_bar(&self, title: impl IntoElement) -> AnyElement {
        self.around(grab(
            div()
                .flex()
                .items_center()
                .h(px(t::TITLE_BAR_HEIGHT))
                .px(px(t::SPACE_12))
                .text_size(px(t::TEXT_STATUS))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(title),
        ))
    }

    /// The buttons, the edges that resize and the hairline around the window: laid over everything else, so a dialog
    /// that covers the window leaves it closable. While one does (`covered`) the whole bar moves the window, since nothing
    /// in it takes a click then. `close` closes the window as the desktop's own close does.
    #[allow(clippy::too_many_arguments)]
    pub fn over(
        &self,
        kit: &Kit,
        screen: &'static str,
        colors: &Colors,
        covered: bool,
        close: impl Fn(&mut Window, &mut App) + Clone + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let names = |side: &[WindowButton]| side.iter().map(WindowButton::id).collect::<Vec<_>>();
        let fields = json!({
            "maximized": self.maximized,
            "left": names(&self.left),
            "right": names(&self.right),
        })
        .as_object()
        .cloned()
        .unwrap_or_default();
        let mut layer = div().absolute().inset_0();
        if covered {
            let bar = div().absolute().top_0().left_0().right_0().h(px(t::TITLE_BAR_HEIGHT));
            layer = layer.child(grab(keeps_mouse(bar)));
        }
        for (side, on_left) in [(&self.left, true), (&self.right, false)] {
            if side.is_empty() {
                continue;
            }
            let mut row = keeps_mouse(div())
                .absolute()
                .top_0()
                .flex()
                .items_center()
                .gap(px(t::SPACE_2))
                .h(px(t::TITLE_BAR_HEIGHT));
            row = if on_left {
                row.left(px(t::SPACE_8))
            } else {
                row.right(px(t::SPACE_8))
            };
            for button in side {
                row = row.child(self.button(*button, kit, screen, close.clone(), window, cx));
            }
            layer = layer.child(row);
        }
        layer
            .child(self.hairline(colors, window.scale_factor()))
            .children(self.edges())
            .child(kit.record().landmark_with_fields("window-frame", 0, fields))
            .into_any_element()
    }

    fn button(
        &self,
        button: WindowButton,
        kit: &Kit,
        screen: &'static str,
        close: impl Fn(&mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let (place, label, icon) = match button {
            WindowButton::Minimize => (0, "Minimize", Icon::Minimize),
            WindowButton::Maximize if self.maximized => (1, "Restore", Icon::Restore),
            WindowButton::Maximize => (1, "Maximize", Icon::Maximize),
            WindowButton::Close => (2, "Close window", Icon::Close),
        };
        // Tab passes them by, as it does a desktop's own window buttons.
        let control = Control::new(Kind::IconButton, FIRST_ID + place, label)
            .icon(icon)
            .tab_stop(false)
            .on_click(move |window, cx| match button {
                WindowButton::Minimize => window.minimize_window(),
                WindowButton::Maximize => window.zoom_window(),
                WindowButton::Close => close(window, cx),
            });
        kit.build(screen, control, window, cx)
    }

    /// A line along each edge that touches the desktop, so two dark windows can be told apart.
    fn hairline(&self, colors: &Colors, scale: f32) -> Div {
        let width = |tiled: bool| px(if tiled { 0.0 } else { t::hairline(scale) });
        div()
            .absolute()
            .inset_0()
            .border_color(paint(colors.border, 1.0))
            .border_t(width(self.tiling.top))
            .border_b(width(self.tiling.bottom))
            .border_l(width(self.tiling.left))
            .border_r(width(self.tiling.right))
    }

    /// The strips along the free edges, and the corners between two of them, where a press resizes the window.
    fn edges(&self) -> Vec<AnyElement> {
        edges(self.tiling)
            .into_iter()
            .map(|edge| {
                let strip = keeps_mouse(div()).absolute();
                let (along, corner) = (px(EDGE), px(CORNER));
                let (strip, cursor) = match edge {
                    ResizeEdge::Top => (
                        strip.top_0().left_0().right_0().h(along),
                        CursorStyle::ResizeUpDown,
                    ),
                    ResizeEdge::Bottom => (
                        strip.bottom_0().left_0().right_0().h(along),
                        CursorStyle::ResizeUpDown,
                    ),
                    ResizeEdge::Left => (
                        strip.left_0().top_0().bottom_0().w(along),
                        CursorStyle::ResizeLeftRight,
                    ),
                    ResizeEdge::Right => (
                        strip.right_0().top_0().bottom_0().w(along),
                        CursorStyle::ResizeLeftRight,
                    ),
                    ResizeEdge::TopLeft => (
                        strip.top_0().left_0().size(corner),
                        CursorStyle::ResizeUpLeftDownRight,
                    ),
                    ResizeEdge::TopRight => (
                        strip.top_0().right_0().size(corner),
                        CursorStyle::ResizeUpRightDownLeft,
                    ),
                    ResizeEdge::BottomLeft => (
                        strip.bottom_0().left_0().size(corner),
                        CursorStyle::ResizeUpRightDownLeft,
                    ),
                    ResizeEdge::BottomRight => (
                        strip.bottom_0().right_0().size(corner),
                        CursorStyle::ResizeUpLeftDownRight,
                    ),
                };
                strip
                    .cursor(cursor)
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        cx.stop_propagation();
                        window.start_window_resize(edge);
                    })
                    .into_any_element()
            })
            .collect()
    }
}

/// The edges and corners that resize a window tiled as `tiling`: none on a tiled side. Corners come last, over the
/// strips they share a place with.
fn edges(tiling: Tiling) -> Vec<ResizeEdge> {
    let (top, bottom, left, right) = (!tiling.top, !tiling.bottom, !tiling.left, !tiling.right);
    [
        (top, ResizeEdge::Top),
        (bottom, ResizeEdge::Bottom),
        (left, ResizeEdge::Left),
        (right, ResizeEdge::Right),
        (top && left, ResizeEdge::TopLeft),
        (top && right, ResizeEdge::TopRight),
        (bottom && left, ResizeEdge::BottomLeft),
        (bottom && right, ResizeEdge::BottomRight),
    ]
    .into_iter()
    .filter_map(|(free, edge)| free.then_some(edge))
    .collect()
}

/// The room a side's buttons take in the bar, the bar's own padding included; none without buttons.
fn room(buttons: &[WindowButton]) -> f32 {
    if buttons.is_empty() {
        return 0.0;
    }
    let count = buttons.len() as f32;
    count * t::ICON_BUTTON_HEIGHT_BAR + (count - 1.0) * t::SPACE_2 + t::SPACE_8
}

/// `bare`, a part of the title bar without controls: dragging it moves the window, a double click maximizes or
/// restores it, and a right click opens the desktop's window menu.
pub fn grab(bare: Div) -> Div {
    bare.on_mouse_down(MouseButton::Left, |event: &MouseDownEvent, window, _| {
        let double = event.click_count == 2;
        ARMED.set(!double);
        if double && window.window_controls().maximize {
            window.zoom_window();
        }
    })
    .on_mouse_move(|event, window, _| {
        if event.pressed_button != Some(MouseButton::Left) {
            ARMED.set(false);
        } else if ARMED.replace(false) {
            window.start_window_move();
        }
    })
    .on_mouse_up(MouseButton::Left, |_, _, _| ARMED.set(false))
    .on_mouse_down(MouseButton::Right, |event: &MouseDownEvent, window, cx| {
        if window.window_controls().window_menu {
            cx.stop_propagation();
            window.show_window_menu(event.position);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tiled_side_does_not_resize() {
        assert_eq!(edges(Tiling::default()).len(), 8);
        assert!(edges(Tiling::tiled()).is_empty());
        // Snapped to the left half of the screen: only the right edge is free.
        let half = Tiling { right: false, ..Tiling::tiled() };
        assert_eq!(edges(half), [ResizeEdge::Right]);
    }

    #[test]
    fn the_bar_keeps_room_for_its_buttons() {
        let all = [WindowButton::Minimize, WindowButton::Maximize, WindowButton::Close];
        assert_eq!(room(&[]), 0.0);
        assert_eq!(room(&all[2..]), t::ICON_BUTTON_HEIGHT_BAR + 8.0);
        assert_eq!(room(&all), 3.0 * t::ICON_BUTTON_HEIGHT_BAR + 12.0);
    }
}
