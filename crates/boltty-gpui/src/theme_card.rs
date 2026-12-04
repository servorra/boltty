//! A theme's card in Settings > Appearance: the theme in miniature (its sidebar strip beside text on its
//! background), its name with a check beside it, and the ring round the miniature of the chosen theme. The control
//! kit draws the card's box and its focus plate; this module draws what is inside.

use boltty_state::themes::{Color, Colors};
use gpui::{
    AnyElement, Div, FontWeight, IntoElement, ParentElement, SharedString, Styled, div,
    linear_color_stop, linear_gradient, px, relative, svg,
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

/// The inside of the card `id` of `screen`: the miniature, with the ring when chosen, over the name and the check.
/// The miniature's edge brightens under the pointer.
pub fn draw(
    face: &Face,
    name: &SharedString,
    (screen, id): (&'static str, u32),
    state: State,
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
            .rounded(px(t::THEME_PREVIEW_RADIUS + reach))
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
        .child(preview(&miniature, edge, scale))
        .children(ring);

    // The name has the room the check leaves, as a width of its own: a long name's height is then measured with
    // it wrapped.
    let words = div()
        .relative()
        .flex_none()
        .w(px(t::THEME_NAME_WIDTH))
        .whitespace_normal()
        .overflow_hidden()
        .line_clamp(2)
        .text_ellipsis()
        .font_family(interface_font())
        .text_size(px(t::TEXT_UI))
        .line_height(px(t::THEME_NAME_LINE))
        .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
        .text_color(paint(colors.foreground, 1.0))
        .child(name.clone())
        .child(record.part(screen, id, Part::Label));
    // The check keeps its room on every card, so a name wraps the same whether or not it is chosen.
    let strength = match face.mark {
        Mark::None => None,
        Mark::Chosen => Some(1.0),
        Mark::Saved => Some(t::THEME_SAVED_CHECK_STRENGTH),
    };
    let mut check = div()
        .relative()
        .flex_none()
        .size(px(t::THEME_CHECK_SIZE))
        .mt(px((t::THEME_NAME_LINE - t::THEME_CHECK_SIZE) / 2.0));
    if let Some(strength) = strength {
        check = check
            .child(
                svg()
                    .data(Icon::Check.svg())
                    .size(px(t::THEME_CHECK_SIZE))
                    .text_color(paint(colors.foreground, strength)),
            )
            .child(record.part(screen, id, Part::Check));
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

/// The miniature itself: the sidebar strip, then text bars on the background.
fn preview(miniature: &Miniature, edge: Color, scale: f32) -> AnyElement {
    let hair = t::hairline(scale);
    // The inside and the strip round their own corners to the edge's inside curve: a box clips to a rectangle,
    // not to its corners.
    let corner = px(t::THEME_PREVIEW_RADIUS - hair);
    let mut strip = div()
        .flex()
        .flex_col()
        .flex_none()
        .h_full()
        .w(px(t::THEME_STRIP_WIDTH));
    if let [only] = miniature.strip.as_slice() {
        strip = strip
            .rounded_tl(corner)
            .rounded_bl(corner)
            .bg(paint(*only, 1.0));
    } else {
        // gpui's gradients have two stops, so a longer one is drawn as one piece for each pair.
        let pieces = miniature.strip.len().saturating_sub(1);
        for (place, pair) in miniature.strip.windows(2).enumerate() {
            let mut piece = div().w_full().flex_1().bg(linear_gradient(
                180.0,
                linear_color_stop(paint(pair[0], 1.0), 0.0),
                linear_color_stop(paint(pair[1], 1.0), 1.0),
            ));
            if place == 0 {
                piece = piece.rounded_tl(corner);
            }
            if place + 1 == pieces {
                piece = piece.rounded_bl(corner);
            }
            strip = strip.child(piece);
        }
    }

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
    let inside = div()
        .flex()
        .size_full()
        .rounded(corner)
        .bg(paint(miniature.background, 1.0))
        .child(strip)
        .child(text);
    div()
        .flex()
        .w(px(t::THEME_PREVIEW_WIDTH))
        .h(px(t::THEME_PREVIEW_HEIGHT))
        .rounded(px(t::THEME_PREVIEW_RADIUS))
        .border(px(hair))
        .border_color(paint(edge, 1.0))
        .child(inside)
        .into_any_element()
}
