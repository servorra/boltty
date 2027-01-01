//! The app icon in the title bar and the About Boltty dialog.
//!
//! The title bar's first control is Boltty's app icon, the "Boltty menu" button: a click opens the app menu
//! (`app_menu.rs`). The icon is the small-size drawing of the app icon (assets/icons/hicolor: 16 px, 24 px at a scale
//! of 1.5, 32 px at 2), not the scalable master scaled down, which loses its lines at that size.
//!
//! About Boltty (from the app menu or the palette) is a dialog over the dimmed window, like Settings: a header titled
//! "About Boltty" with a Close button, then the app icon, the name, the build's version, the credit line, the
//! copyright line and the licence. Escape, Close or a click on the dim layer closes it, and the keyboard goes back to
//! what had it.

use std::sync::{Arc, OnceLock};

use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, Image, ImageFormat, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, ParentElement, Styled, Window, div, img, px,
};

use super::{MainWindow, SCREEN};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    tokens as t,
};

/// The title bar's app icon button, a control of the main window.
pub(super) const TITLE_ICON_ID: u32 = 27_100;
/// The dialog's Close button.
const CLOSE_ID: u32 = 27_110;
const BUTTON_GROUP: Group = Group::horizontal("app-menu-button");
const DIALOG_GROUP: Group = Group::horizontal("about");
/// The app icon's size in the title bar and in the dialog, logical px. In the bar it is centred in the standard icon
/// button, whose fill shows around it.
const TITLE_ICON_SIZE: f32 = 16.0;
const LOGO_SIZE: f32 = 64.0;
/// The dialog's width, logical px.
const DIALOG_WIDTH: f32 = 360.0;
/// The name's size under the logo.
const NAME_SIZE: f32 = 18.0;
const LICENCE: &str = "MIT OR Apache-2.0";
/// Who made Boltty, shown under the version: the same credit NOTICE and the README carry.
const CREDIT: &str = "Created by Marc Mironescu (@rustytensor)";
/// The copyright holder, on its own line under the credit: the company holds the copyright, the credit names the
/// person.
const COPYRIGHT: &str = "\u{a9} 2026 Servorra LLC";
/// What else the company makes, on the last of the three lines about who made Boltty.
const MAKER: &str = "From Servorra, the makers of Larra";
/// The version the planted `about-version-stale` shows, as a dialog written once and never updated would.
const STALE_VERSION: &str = "1.8.0";
/// The colours the planted `about-raw-colours` draws with: the dark theme's, whatever the theme.
const RAW_CARD: [u8; 4] = [0x1c, 0x1c, 0x1c, 0xff];
const RAW_BORDER: [u8; 4] = [0x33, 0x33, 0x33, 0xff];
const RAW_TEXT: [u8; 4] = [0xe6, 0xe6, 0xe6, 0xff];

/// The app icon's small-size drawings (assets/icons/hicolor), by their size in pixels, smallest first.
const DRAWINGS: [(u32, &[u8]); 6] = [
    (
        16,
        include_bytes!("../../../../assets/icons/hicolor/16x16/apps/boltty.png"),
    ),
    (
        24,
        include_bytes!("../../../../assets/icons/hicolor/24x24/apps/boltty.png"),
    ),
    (
        32,
        include_bytes!("../../../../assets/icons/hicolor/32x32/apps/boltty.png"),
    ),
    (
        48,
        include_bytes!("../../../../assets/icons/hicolor/48x48/apps/boltty.png"),
    ),
    (
        64,
        include_bytes!("../../../../assets/icons/hicolor/64x64/apps/boltty.png"),
    ),
    (
        128,
        include_bytes!("../../../../assets/icons/hicolor/128x128/apps/boltty.png"),
    ),
];

/// The app icon drawn at `size` logical px: the drawing made for that many device pixels (16 px at a scale of 1, 24
/// at 1.5, 32 at 2), else the next larger one. Each file is decoded once.
fn icon_image(size: f32, scale: f32) -> Arc<Image> {
    static CELLS: [OnceLock<Arc<Image>>; DRAWINGS.len()] =
        [const { OnceLock::new() }; DRAWINGS.len()];
    let device = (size * scale).round() as u32;
    let place = DRAWINGS
        .iter()
        .position(|(pixels, _)| *pixels >= device)
        .unwrap_or(DRAWINGS.len() - 1);
    CELLS[place]
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Png,
                DRAWINGS[place].1.to_vec(),
            ))
        })
        .clone()
}

/// The full drawing scaled down: what the planted `icon-from-master` draws in the title bar. It is the 128 px PNG, a
/// render of the scalable master, because the master itself (1024 units, with filters) takes seconds to rasterise
/// and would leave the button blank.
fn master_image() -> Arc<Image> {
    icon_image(DRAWINGS[DRAWINGS.len() - 1].0 as f32, 1.0)
}

/// The open About dialog: its keyboard handle, and what had the keyboard before it opened.
pub(super) struct AboutDialog {
    focus: FocusHandle,
    give_back: Option<FocusHandle>,
}

impl MainWindow {
    /// The title bar's first control: the app icon, which opens the app menu.
    pub(super) fn title_icon(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let record = self.kit.record();
        let faults = record.faults();
        let scale = window.scale_factor();
        let picture = if faults.icon_from_master() {
            Some(master_image())
        } else {
            (!faults.title_icon_missing()).then(|| icon_image(TITLE_ICON_SIZE, scale))
        };
        let mut face = div().relative().flex_none().size(px(TITLE_ICON_SIZE));
        if let Some(picture) = picture {
            face = face.child(img(picture).size(px(TITLE_ICON_SIZE)));
        }
        // The control lays its content out from the left of its inside (inside its border): the icon is centred in
        // the whole of it, so it lands in the middle of the button.
        let face = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(face.child(record.landmark("title-icon", 0)));
        let this = cx.entity();
        let dead = faults.app_menu_dead();
        let button = Control::new(Kind::IconButton, TITLE_ICON_ID, "Boltty menu")
            .group(BUTTON_GROUP)
            .content(face)
            .on_click(move |window, cx| {
                if !dead {
                    this.update(cx, |this, cx| this.open_app_menu(window, cx));
                }
            });
        self.kit.build(SCREEN, button, window, cx)
    }

    /// Opens About Boltty, with the keyboard; what had the keyboard gets it back when the dialog closes.
    pub(super) fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = cx.focus_handle();
        let give_back = window.focused(cx);
        window.focus(&focus, cx);
        self.about = Some(AboutDialog { focus, give_back });
        cx.notify();
    }

    /// Closes the dialog and gives the keyboard back.
    fn close_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.about.take() {
            if let Some(handle) = dialog.give_back {
                window.focus(&handle, cx);
            }
            cx.notify();
        }
    }

    /// A key while the dialog is open: Escape closes it, and every other key stays with the dialog. True when taken.
    pub(super) fn about_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.about.is_none() {
            return false;
        }
        if event.keystroke.key == "escape" && !self.kit.record().faults().about_esc_dead() {
            self.close_about(window, cx);
        }
        true
    }

    /// The dialog over the dimmed window while it is open; its landmarks are written absent while it is closed.
    pub(super) fn about_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(dialog) = &self.about else {
            for name in [
                "about",
                "about-title",
                "about-logo",
                "about-name",
                "about-version",
                "about-credit",
                "about-copyright",
                "about-maker",
                "about-licence",
            ] {
                record.landmark_absent(name, 0);
            }
            return None;
        };
        let faults = record.faults();
        let raw = faults.about_raw_colours();
        let card = if raw { RAW_CARD } else { self.colors.card };
        let border = if raw { RAW_BORDER } else { self.colors.border };
        let text = if raw {
            RAW_TEXT
        } else {
            self.colors.foreground
        };
        let muted = if raw {
            RAW_TEXT
        } else {
            self.colors.muted_foreground
        };
        let scale = window.scale_factor();
        let hair = t::hairline(scale);
        let version = format!(
            "Version {}",
            if faults.about_version_stale() {
                STALE_VERSION
            } else {
                env!("CARGO_PKG_VERSION")
            }
        );

        let this = cx.entity();
        let close = Control::new(Kind::IconButton, CLOSE_ID, "Close")
            .icon(Icon::Close)
            .group(DIALOG_GROUP)
            .on_click(move |window, cx| this.update(cx, |this, cx| this.close_about(window, cx)));
        let title = div()
            .relative()
            .flex_1()
            .min_w_0()
            .text_size(px(t::SETTINGS_TITLE_SIZE))
            .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
            .child("About Boltty")
            .child(record.landmark_with_text("about-title", 0, "About Boltty".into()));
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(t::DIALOG_HEADER_HEIGHT))
            .pl(px(t::SPACE_16))
            .pr(px(t::SPACE_8))
            .border_b(px(hair))
            .border_color(paint(border, 1.0))
            .child(title)
            .child(self.kit.build(SCREEN, close, window, cx));

        let mut logo = div().relative().flex_none().size(px(LOGO_SIZE));
        if !faults.about_logo_missing() {
            logo = logo.child(img(icon_image(LOGO_SIZE, scale)).size(px(LOGO_SIZE)));
        }
        let logo = logo.child(record.landmark("about-logo", 0));
        let line = |name: &'static str, words: String, size: f32, ink: [u8; 4], weight: u16| {
            div()
                .relative()
                .text_size(px(size))
                .font_weight(FontWeight(f32::from(weight)))
                .text_color(paint(ink, 1.0))
                .child(words.clone())
                .child(record.landmark_with_text(name, 0, words))
        };
        let mut body = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(t::SPACE_8))
            .p(px(t::SPACE_24))
            .child(logo)
            .child(line(
                "about-name",
                "Boltty".into(),
                NAME_SIZE,
                text,
                t::WEIGHT_DIALOG_TITLE,
            ))
            .child(line(
                "about-version",
                version,
                t::TEXT_UI,
                muted,
                t::WEIGHT_REGULAR,
            ));
        if faults.about_credit_missing() {
            record.landmark_absent("about-credit", 0);
        } else {
            body = body.child(line(
                "about-credit",
                CREDIT.into(),
                t::TEXT_UI,
                muted,
                t::WEIGHT_REGULAR,
            ));
        }
        if faults.about_copyright_missing() {
            record.landmark_absent("about-copyright", 0);
        } else {
            body = body.child(line(
                "about-copyright",
                COPYRIGHT.into(),
                t::TEXT_UI,
                muted,
                t::WEIGHT_REGULAR,
            ));
        }
        if faults.is("about-maker-missing") {
            record.landmark_absent("about-maker", 0);
        } else {
            body = body.child(line("about-maker", MAKER.into(), t::TEXT_UI, muted, t::WEIGHT_REGULAR));
        }
        let body = body.child(line(
            "about-licence",
            LICENCE.into(),
            t::TEXT_UI,
            muted,
            t::WEIGHT_REGULAR,
        ));

        let viewport = window.viewport_size();
        let whole = |value: f32| (value * scale).round() / scale;
        let left = whole((f32::from(viewport.width) - DIALOG_WIDTH) / 2.0).max(0.0);
        let panel = div()
            .relative()
            .flex()
            .flex_col()
            .w(px(DIALOG_WIDTH))
            .overflow_hidden()
            .track_focus(&dialog.focus)
            .occlude()
            .rounded_surface(self.kit.record(), "about", t::RADIUS_LARGE)
            .border(px(hair))
            .border_color(paint(border, 1.0))
            .bg(paint(card, 1.0))
            .font_family(crate::controls::interface_font())
            .text_color(paint(text, 1.0))
            .child(header)
            .child(body);
        // Measured from a wrapper with no edge of its own, so the box holds the border too.
        let panel = div()
            .relative()
            .flex_none()
            .child(panel)
            .child(record.landmark("about", 0));
        let closer = cx.entity();
        let scrim = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(paint([0, 0, 0, 255], t::SETTINGS_SCRIM_OPACITY))
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                closer.update(cx, |this, cx| this.close_about(window, cx));
            });
        // The card is centred by a full-window column; its left edge is put on a whole device pixel.
        let placed = div()
            .absolute()
            .top_0()
            .left(px(left))
            .h_full()
            .flex()
            .flex_col()
            .justify_center()
            .child(panel);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(scrim)
                .child(placed)
                .into_any_element(),
        )
    }
}
