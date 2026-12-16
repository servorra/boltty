//! A theme's card in Settings > Appearance: the theme in miniature (its sidebar strip beside text on its
//! background), its name with a check beside it, and the ring round the miniature of the chosen theme. The control
//! kit draws the card's box and its focus plate; this module draws what is inside.

use boltty_state::themes::{Color, Colors};
use gpui::{
    AnyElement, Div, FontWeight, IntoElement, ParentElement, Pixels, SharedString, Styled, Window,
    div, linear_color_stop, linear_gradient, px, relative, svg,
};

use crate::{
    control_look::{State, paint, with_alpha},
    control_record::{ControlRecord, Part},
    controls::interface_font,
    icons::Icon,
    tokens as t,
};

/// A theme in miniature: the colours its card draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Miniature {
    /// The sidebar strip from top to bottom: one colour, or a gradient's stops.
    pub strip: Vec<Color>,
    pub background: Color,
    pub foreground: Color,
    pub detail: Detail,
}

/// What a miniature draws under its first text bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detail {
    /// A faded bar, then a short one in the agent colour.
    Agent(Color),
    /// Omarchy's card: a bar in the accent, then dots of the theme's red, green and blue.
    Dots { accent: Color, dots: [Color; 3] },
}

/// What a card says about its theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    /// The ring and the check: the chosen theme, or the one the arrows preview.
    Chosen,
    /// A faint check alone: a saved theme while the window follows Omarchy.
    Saved,
}

/// A card's picture and mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub miniature: Miniature,
    pub mark: Mark,
}

/// A card's name as drawn, and the lines it takes: the whole name when it fits the room beside the check on one
/// line, else its start and "…". The planted `theme-name-no-ellipsis` keeps the whole name (clipped where the room
/// ends); `theme-name-wraps` keeps it whole on as many lines as 2.3.0's wrapping gave it.
pub fn fit_name(
    window: &Window,
    name: &SharedString,
    record: &ControlRecord,
) -> (SharedString, u32) {
    let faults = record.faults();
    let family = interface_font();
    if faults.theme_name_wraps() {
        let lines = if name_width(window, &family, t::TEXT_UI, name) > t::THEME_NAME_WIDTH {
            2
        } else {
            1
        };
        return (name.clone(), lines);
    }
    let room = t::THEME_NAME_WIDTH;
    if faults.theme_name_no_ellipsis()
        || name_width(window, &family, t::THEME_NAME_TEXT, name) <= room
    {
        return (name.clone(), 1);
    }
    let chars: Vec<char> = name.chars().collect();
    for keep in (1..chars.len()).rev() {
        let start: String = chars[..keep].iter().collect();
        let cut = format!("{}\u{2026}", start.trim_end());
        if name_width(window, &family, t::THEME_NAME_TEXT, &cut) <= room {
            return (cut.into(), 1);
        }
    }
    ("\u{2026}".into(), 1)
}

/// The width of `text` in logical pixels, set in `family` at `size` in the name's weight.
fn name_width(window: &Window, family: &SharedString, size: f32, text: &str) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let mut font = gpui::font(family.clone());
    font.weight = FontWeight(f32::from(t::WEIGHT_MEDIUM));
    let runs = [gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
        letter_spacing: None,
    }];
    f32::from(
        window
            .text_system()
            .shape_line(SharedString::from(text.to_owned()), px(size), &runs)
            .width,
    )
}

/// The inside of the card `id` of `screen`: the miniature, with the ring when chosen, over the name as drawn
/// (`shown`, from [`fit_name`]) and the check. The miniature's edge brightens under the pointer.
pub fn draw(
    face: &Face,
    shown: &SharedString,
    (screen, id): (&'static str, u32),
    (state, check): (State, Option<f32>),
    scale: f32,
    colors: &Colors,
    record: &ControlRecord,
) -> AnyElement {
    let faults = record.faults();
    // The planted fault draws every miniature in the window's own colours instead of its theme's.
    let miniature = if faults.is("theme-preview-current") {
        Miniature {
            strip: vec![colors.sidebar],
            background: colors.background,
            foreground: colors.foreground,
            detail: face.miniature.detail.clone(),
        }
    } else {
        face.miniature.clone()
    };
    let ring = (face.mark == Mark::Chosen && !faults.is("theme-ring-missing")).then(|| {
        let reach = t::THEME_CARD_PADDING;
        div()
            .absolute()
            .top(px(-reach))
            .left(px(-reach))
            .w(px(t::THEME_PREVIEW_WIDTH + 2.0 * reach))
            .h(px(t::THEME_PREVIEW_HEIGHT + 2.0 * reach))
            .rounded(px(t::ring_radius(preview_radius(scale), reach)))
            .border(px(t::THEME_RING_WIDTH))
            .border_color(paint(colors.ring, 1.0))
    });
    let edge = if matches!(state, State::Hover | State::Pressed) {
        colors.input
    } else {
        colors.border
    };
    let picture = div()
        .relative()
        .flex_none()
        .child(preview(&miniature, edge, scale, record))
        .children(ring);

    // The name has the room the check leaves, on one line: cut to fit with an ellipsis (`fit_name`), so every card
    // of a set has the same height. The planted `theme-name-wraps` wraps it to two lines in the larger size.
    let wraps = faults.theme_name_wraps();
    let words = div()
        .relative()
        .flex_none()
        .w(px(t::THEME_NAME_WIDTH))
        .overflow_hidden()
        .font_family(interface_font())
        .line_height(px(t::THEME_NAME_LINE))
        .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
        .text_color(paint(colors.foreground, 1.0));
    let words = if wraps {
        words
            .whitespace_normal()
            .line_clamp(2)
            .text_ellipsis()
            .text_size(px(t::TEXT_UI))
    } else {
        words.whitespace_nowrap().text_size(px(t::THEME_NAME_TEXT))
    };
    let words = words
        .child(shown.clone())
        .child(record.part(screen, id, Part::Label));
    // The check keeps its room on every card, so a name wraps the same whether or not it is chosen. Its strength is
    // the mark's, or as far as its fade has come (`check`).
    let marked = match face.mark {
        Mark::None => None,
        Mark::Chosen => Some(1.0),
        Mark::Saved => Some(t::THEME_SAVED_CHECK_STRENGTH),
    };
    let strength = check.or(marked).filter(|strength| *strength > 0.0);
    let mut check = div()
        .relative()
        .flex_none()
        .size(px(t::THEME_CHECK_SIZE))
        .mt(px((t::THEME_NAME_LINE - t::THEME_CHECK_SIZE) / 2.0));
    if let Some(strength) = strength {
        check = check.child(
            svg()
                .data(Icon::Check.svg())
                .size(px(t::THEME_CHECK_SIZE))
                .text_color(paint(colors.foreground, strength)),
        );
    }
    if marked.is_some() {
        check = check.child(record.part(screen, id, Part::Check));
    }
    div()
        .flex()
        .flex_col()
        .w_full()
        .gap(px(t::THEME_NAME_GAP))
        .child(picture)
        .child(div().flex().items_start().child(words).child(check))
        .into_any_element()
}

/// The miniature's corner at the corner step in use, as a card's (Default's is `THEME_PREVIEW_RADIUS`), before the
/// planted `corner-record-only` keeps the paint at Default's.
fn preview_corner(scale: f32) -> f32 {
    t::radius_in(t::THEME_PREVIEW_RADIUS, scale, t::THEME_PREVIEW_HEIGHT)
}

/// The miniature's corner as painted.
fn preview_radius(scale: f32) -> f32 {
    t::painted(preview_corner(scale), t::THEME_PREVIEW_RADIUS)
}

/// The strip rounding its own corners: one colour, or a gradient piece per pair of colours, the first and last
/// piece rounded at the miniature's left corners.
fn own_corner_strip(colours: &[Color], corner: Pixels) -> Div {
    let mut strip = div()
        .flex()
        .flex_col()
        .flex_none()
        .h_full()
        .w(px(t::THEME_STRIP_WIDTH));
    if let [only] = colours {
        return strip
            .rounded_tl(corner)
            .rounded_bl(corner)
            .bg(paint(*only, 1.0));
    }
    // gpui's gradients have two stops, so a longer one is drawn as one piece for each pair.
    let pieces = colours.len().saturating_sub(1);
    for (place, pair) in colours.windows(2).enumerate() {
        let mut piece = div().w_full().flex_1().bg(gradient(pair));
        if place == 0 {
            piece = piece.rounded_tl(corner);
        }
        if place + 1 == pieces {
            piece = piece.rounded_bl(corner);
        }
        strip = strip.child(piece);
    }
    strip
}

/// The strip for a corner larger than half its width or its end pieces: at least two corners wide, its first and
/// last colours in rounded caps two corners high behind the square gradient pieces between them.
fn layered_strip(colours: &[Color], corner: Pixels) -> Div {
    let width = px(t::THEME_STRIP_WIDTH).max(corner * 2.0);
    let layer = || div().absolute().left_0().w(width);
    let (Some(first), Some(last)) = (colours.first(), colours.last()) else {
        return div();
    };
    let mut strip = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .w(width)
        .child(
            layer()
                .top_0()
                .h(corner * 2.0)
                .rounded_tl(corner)
                .bg(paint(*first, 1.0)),
        )
        .child(
            layer()
                .bottom_0()
                .h(corner * 2.0)
                .rounded_bl(corner)
                .bg(paint(*last, 1.0)),
        );
    if colours.len() > 1 {
        let pieces = colours
            .windows(2)
            .map(|pair| div().w_full().flex_1().bg(gradient(pair)));
        strip = strip.child(
            layer()
                .top(corner)
                .bottom(corner)
                .flex()
                .flex_col()
                .children(pieces),
        );
    } else {
        strip = strip.child(layer().top(corner).bottom(corner).bg(paint(*first, 1.0)));
    }
    strip
}

/// One gradient piece of the strip, from the first colour of `pair` at the top to the second at the bottom.
fn gradient(pair: &[Color]) -> gpui::Background {
    linear_gradient(
        180.0,
        linear_color_stop(paint(pair[0], 1.0), 0.0),
        linear_color_stop(paint(pair[1], 1.0), 1.0),
    )
}

/// The miniature itself: the sidebar strip, then text bars on the background.
fn preview(miniature: &Miniature, edge: Color, scale: f32, record: &ControlRecord) -> AnyElement {
    let hair = t::hairline(scale);
    // The inside and the strip round their own corners to the edge's inside curve: a box clips to a rectangle,
    // not to its corners.
    let outer = preview_radius(scale);
    let corner = px((outer - hair).max(0.0));
    // gpui clamps a corner to half its element's shorter side. While the strip and its end pieces hold the corner
    // whole they round their own corners; at a rounder step the strip is drawn wide enough for its corner, under the
    // text's ground, with its end colours in caps one corner high.
    let pieces = miniature.strip.len().saturating_sub(1).max(1);
    let inside_height = t::THEME_PREVIEW_HEIGHT - 2.0 * hair;
    let end_height = inside_height / pieces as f32;
    let layered = 2.0 * f32::from(corner) > t::THEME_STRIP_WIDTH.min(end_height);
    let strip = if layered {
        layered_strip(&miniature.strip, corner)
    } else {
        own_corner_strip(&miniature.strip, corner)
    };
    let bar = |colour: Color, share: f32| -> Div {
        div()
            .flex_none()
            .h(px(t::THEME_BAR_HEIGHT))
            .w(relative(share))
            .rounded(px(t::THEME_BAR_HEIGHT / 2.0))
            .bg(paint(colour, 1.0))
    };
    let mut text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .px(px(t::SPACE_6))
        .py(px(t::THEME_TEXT_PADDING_Y))
        .gap(px(t::SPACE_4))
        .child(bar(miniature.foreground, 0.8));
    text = match miniature.detail {
        Detail::Agent(agent) => text
            .child(bar(with_alpha(miniature.foreground, 0.45), 0.6))
            .child(bar(agent, 0.36)),
        Detail::Dots { accent, dots } => text.child(bar(accent, 0.5)).child(
            div()
                .flex()
                .gap(px(t::SPACE_4))
                .mt(px(t::SPACE_2))
                .children(dots.map(|colour| {
                    div()
                        .flex_none()
                        .size(px(t::THEME_DOT_SIZE))
                        .rounded(px(t::THEME_DOT_SIZE / 2.0))
                        .bg(paint(colour, 1.0))
                })),
        ),
    };

    // The edge lies over the window's own ground, not over the miniature: its colours are the window's and half
    // clear, so over another theme's background (a light window's edge on a dark theme) they would not show.
    let inside = if layered {
        // The text's ground starts where the strip shows its edge and covers the rest of the wider strip.
        div().relative().size_full().child(strip).child(
            text.absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .left(px(t::THEME_STRIP_WIDTH))
                .rounded_tr(corner)
                .rounded_br(corner)
                .bg(paint(miniature.background, 1.0)),
        )
    } else {
        div()
            .flex()
            .size_full()
            .rounded(corner)
            .bg(paint(miniature.background, 1.0))
            .child(strip)
            .child(text)
    };
    // The surface line measures a borderless wrapper: the miniature's outer box, its edge included.
    div()
        .relative()
        .flex_none()
        .w(px(t::THEME_PREVIEW_WIDTH))
        .h(px(t::THEME_PREVIEW_HEIGHT))
        .child(
            div()
                .flex()
                .size_full()
                .rounded(px(outer))
                .border(px(hair))
                .border_color(paint(edge, 1.0))
                .child(inside),
        )
        .child(record.surface("theme-preview", preview_corner(scale)))
        .into_any_element()
}
