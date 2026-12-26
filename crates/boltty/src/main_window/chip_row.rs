//! The facts side of the input's chip row: a closed compose box's draft, the folder, branch and shell chips, then
//! the change chip, the Agent access and Classic switches with their words, and a notice, all in the room left of the
//! agent and mode controls. The switches always keep their room, and their words stay while there is room for them
//! beside the switches. A fact chip is never a stub: when the room is short the facts give way first, the shell chip
//! goes, then the branch chip is cut at its end and goes, then the folder chip is cut from its start, so the folder's
//! own name stays, and goes. Only when even the words do not fit beside the switches do the words go too.
//!
//! The room is known only when the row has been laid out, so this side is one canvas that measures its chips, decides
//! which to draw and places them. Each fact chip is the landmark `input-chip`, index pane place x 4 plus 0 folder,
//! 1 branch, 2 shell, with its whole label and the label as drawn; one that is not drawn (or that the pane does not
//! have) is written absent. The notice is the landmark `input-notice`, index pane place, with its whole text.

use boltty_state::themes::Colors;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, IntoElement, ParentElement, Pixels, Size, Styled,
    Window, canvas, div, point, px, size,
};
use serde_json::json;

use crate::{
    control_look::{self, Kind as LookKind, State, paint},
    control_record::ControlRecord,
    controls::interface_font,
    tokens as t,
};

/// The facts' kinds, in the order they are drawn and indexed.
const KINDS: [&str; 3] = ["folder", "branch", "shell"];
const FOLDER: usize = 0;
const BRANCH: usize = 1;
const SHELL: usize = 2;
const ELLIPSIS: char = '\u{2026}';

/// How the fact chips behave when the room is short.
#[derive(Clone, Copy, Debug)]
pub(super) enum Giving {
    /// As the module describes.
    Rule,
    /// Planted fault `chips-overflow`: none gives way, so what follows is pushed past its room.
    Never,
    /// Planted fault `chips-stub`: all shrink together, into stubs.
    Together,
}

/// The fact chips of one pane's input and what drawing them needs.
pub(super) struct Facts {
    /// The labels of the folder, branch and shell chips; None for a fact the pane does not have.
    pub texts: [Option<String>; 3],
    pub colors: Colors,
    pub dim: f32,
    pub record: ControlRecord,
    /// The pane's place in the window, for the landmarks' index.
    pub place: u32,
    pub giving: Giving,
}

/// How one fact chip is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drawn {
    Whole,
    Cut(Pixels),
    Gone,
}

/// A chip that shows a fact: the chip's rest look (no edge, no fill), never a control. Its corner follows the corner step, and a chip
/// that is painted (not only measured) writes its `fact-chip` surface line.
pub(super) fn chip_face(colors: &Colors, dim: f32, record: &ControlRecord) -> gpui::Div {
    let corner = LookKind::Chip.corner(LookKind::Chip.height(), None, t::scale_now());
    let mut chip = div()
        .flex_none()
        .flex()
        .items_center()
        .h(px(LookKind::Chip.height()))
        .px(px(t::SPACE_8))
        .rounded(px(t::painted(corner, LookKind::Chip.radius())))
        .child(record.surface("fact-chip", corner))
        .whitespace_nowrap()
        .font_family(interface_font())
        .text_size(px(t::TEXT_UI))
        .text_color(paint(colors.muted_foreground, dim))
        .border(px(t::BORDER_WIDTH))
        .border_color(gpui::transparent_black());
    if let Some(edge) = control_look::border(LookKind::Chip, State::Rest, None, colors) {
        chip = chip.border_color(paint(edge, dim));
    }
    // The planted fault `chips-bordered` keeps the edge fact chips had before they became borderless.
    if record.faults().is("chips-bordered") {
        chip = chip.border_color(paint(colors.input, dim));
    }
    if let Some(fill) = control_look::fill(LookKind::Chip, State::Rest, false, None, colors) {
        chip = chip.bg(paint(fill, dim));
    }
    chip
}

/// The pane's switches after the facts: each one's words (None when they are drawn with it) and the switch.
pub(super) struct Switches {
    pub pairs: Vec<(Option<AnyElement>, AnyElement)>,
    /// The switches keep their room and their words give way; off (the planted fault `pane-switches-overflow`) they
    /// are only placed after the facts, which never give way.
    pub keep_room: bool,
    /// The planted fault `chip-words-go-first`: the switches' words go as soon as the facts do not all fit whole,
    /// before any fact gives way.
    pub words_go_first: bool,
}

/// The side's element, taking the width its row has left, and never less than its switches need: `lead` before the
/// facts, `after` and the switches behind them, then the notice in what remains.
pub(super) fn facts_side(
    lead: Vec<AnyElement>,
    facts: Facts,
    after: Vec<AnyElement>,
    switches: Switches,
    notice: Option<String>,
) -> impl IntoElement {
    let count = switches.pairs.len() as f32;
    let least = if switches.keep_room && count > 0.0 {
        count * (t::SWITCH_CONTROL_WIDTH + t::SPACE_6)
    } else {
        0.0
    };
    div().flex_1().min_w(px(least)).h(px(t::CHIP_HEIGHT)).child(
        canvas(
            move |bounds, window, cx| {
                arrange(bounds, lead, &facts, after, switches, notice, window, cx)
            },
            |_, mut placed, window, cx| {
                for element in &mut placed {
                    element.paint(window, cx);
                }
            },
        )
        .size_full(),
    )
}

/// Measures the chips, decides which facts and words fit, and places everything from the left edge of `bounds`.
#[allow(clippy::too_many_arguments)]
fn arrange(
    bounds: Bounds<Pixels>,
    lead: Vec<AnyElement>,
    facts: &Facts,
    after: Vec<AnyElement>,
    switches: Switches,
    notice: Option<String>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let gap = px(t::SPACE_6);
    let natural = size(
        AvailableSpace::MaxContent,
        AvailableSpace::Definite(bounds.size.height),
    );
    let lead: Vec<_> = lead
        .into_iter()
        .map(|e| measure(e, natural, window, cx))
        .collect();
    let after: Vec<_> = after
        .into_iter()
        .map(|e| measure(e, natural, window, cx))
        .collect();
    if notice.is_none() {
        facts.record.landmark_absent("input-notice", facts.place);
    }
    let said_whole = notice.clone().unwrap_or_default();
    let words = notice.map(|text| {
        let colour = paint(facts.colors.err, 1.0);
        let build = move || {
            div()
                .overflow_hidden()
                .whitespace_nowrap()
                .font_family(interface_font())
                .text_size(px(t::TEXT_STATUS))
                .text_color(colour)
                .child(text.clone())
        };
        let width = measure(build().into_any_element(), natural, window, cx)
            .1
            .width;
        (build, width)
    });
    let pairs: Vec<_> = switches
        .pairs
        .into_iter()
        .map(|(said, switch)| {
            (
                said.map(|e| measure(e, natural, window, cx)),
                measure(switch, natural, window, cx),
            )
        })
        .collect();
    let whole: [Option<Pixels>; 3] = std::array::from_fn(|kind| {
        facts.texts[kind].as_ref().map(|text| {
            let chip = chip_face(&facts.colors, facts.dim, &facts.record).child(text.clone());
            measure(chip.into_any_element(), natural, window, cx)
                .1
                .width
        })
    });
    // The room for the facts: everything else keeps its width, and one gap stays before the controls at the right.
    let taken = lead
        .iter()
        .chain(&after)
        .chain(pairs.iter().map(|(_, switch)| switch))
        .map(|(_, measured)| measured.width + gap)
        .chain(words.iter().map(|(_, width)| *width + gap))
        .fold(gap, |sum, width| sum + width);
    let said: Pixels = pairs
        .iter()
        .filter_map(|(said, _)| said.as_ref().map(|(_, measured)| measured.width + gap))
        .fold(px(0.0), |sum, width| sum + width);
    // The switches' words stay while they fit beside the switches; the facts give way to them.
    let keep_words = !switches.keep_room
        || if switches.words_go_first {
            row_width(&whole, gap) <= bounds.size.width - taken - said
        } else {
            said <= bounds.size.width - taken
        };
    let taken = if keep_words { taken + said } else { taken };
    let room = (bounds.size.width - taken).max(px(0.0));

    let drawn = match facts.giving {
        Giving::Rule => give_way(whole, room, gap),
        Giving::Never => whole.map(|width| width.map_or(Drawn::Gone, |_| Drawn::Whole)),
        Giving::Together => shrink_together(whole, room, gap),
    };

    let mut chips = Vec::new();
    for (kind, (text, drawn)) in facts.texts.iter().zip(drawn).enumerate() {
        let index = facts.place * 4 + kind as u32;
        let (Some(text), false) = (text, drawn == Drawn::Gone) else {
            let words = text.as_deref().unwrap_or_default();
            facts
                .record
                .set_landmark_fields("input-chip", index, fields(kind, words, ""));
            facts.record.landmark_absent("input-chip", index);
            continue;
        };
        let (shown, width) = match drawn {
            Drawn::Cut(width) => {
                let from_start = kind == FOLDER && !matches!(facts.giving, Giving::Together);
                let shown = longest_cut(text, from_start, |candidate| {
                    let chip = chip_face(&facts.colors, facts.dim, &facts.record).child(candidate.to_owned());
                    measure(chip.into_any_element(), natural, window, cx)
                        .1
                        .width
                        <= width
                });
                (shown, Some(width))
            }
            _ => (text.clone(), None),
        };
        let mut chip = chip_face(&facts.colors, facts.dim, &facts.record).child(shown.clone());
        if let Some(width) = width {
            chip = chip.w(width).overflow_hidden();
        }
        let mark =
            facts
                .record
                .landmark_with_fields("input-chip", index, fields(kind, text, &shown));
        let marked = div().relative().flex_none().child(chip).child(mark);
        chips.push(measure(marked.into_any_element(), natural, window, cx));
    }

    let mut x = bounds.origin.x;
    let middle = |height: Pixels| bounds.origin.y + (bounds.size.height - height) / 2.0;
    let mut placed = Vec::new();
    let pairs = pairs.into_iter().flat_map(|(said, switch)| {
        said.filter(|_| keep_words)
            .into_iter()
            .chain(std::iter::once(switch))
    });
    for (mut element, measured) in lead.into_iter().chain(chips).chain(after).chain(pairs) {
        element.prepaint_at(point(x, middle(measured.height)), window, cx);
        x += measured.width + gap;
        placed.push(element);
    }
    if let Some((build, width)) = words {
        let left = (bounds.origin.x + bounds.size.width - x).max(px(0.0));
        let mark = facts.record.landmark_with_text("input-notice", facts.place, said_whole);
        let mut element = build().relative().w(width.min(left)).child(mark).into_any_element();
        let measured = element.layout_as_root(natural, window, cx);
        element.prepaint_at(point(x, middle(measured.height)), window, cx);
        placed.push(element);
    }
    placed
}

/// What a fact chip's landmark says besides its box.
fn fields(kind: usize, text: &str, shown: &str) -> serde_json::Map<String, serde_json::Value> {
    let mut fields = serde_json::Map::new();
    fields.insert("kind".into(), json!(KINDS[kind]));
    fields.insert("text".into(), json!(text));
    fields.insert("shown".into(), json!(shown));
    fields
}

/// Lays an element out at the size its content asks for.
fn measure(
    mut element: AnyElement,
    natural: Size<AvailableSpace>,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, Size<Pixels>) {
    let measured = element.layout_as_root(natural, window, cx);
    (element, measured)
}

/// Which facts are drawn in `room`, given each one's whole width and the gap between chips. A cut chip is at least
/// `CHIP_FACT_MIN` wide.
fn give_way(whole: [Option<Pixels>; 3], room: Pixels, gap: Pixels) -> [Drawn; 3] {
    let min = px(t::CHIP_FACT_MIN);
    let fits = |widths: &[Option<Pixels>]| row_width(widths, gap) <= room;
    let present = |kind: usize| {
        if whole[kind].is_some() {
            Drawn::Whole
        } else {
            Drawn::Gone
        }
    };
    let [folder, branch, _] = whole;
    if fits(&whole) {
        return [present(FOLDER), present(BRANCH), present(SHELL)];
    }
    if (folder.is_some() || branch.is_some()) && fits(&[folder, branch]) {
        return [present(FOLDER), present(BRANCH), Drawn::Gone];
    }
    if branch.is_some() {
        let left = room - folder.map_or(px(0.0), |width| width + gap);
        if left >= min {
            return [present(FOLDER), Drawn::Cut(left), Drawn::Gone];
        }
    }
    match folder {
        Some(width) if width <= room => [Drawn::Whole, Drawn::Gone, Drawn::Gone],
        Some(_) if room >= min => [Drawn::Cut(room), Drawn::Gone, Drawn::Gone],
        _ => [Drawn::Gone; 3],
    }
}

/// The planted `chips-stub` fault's answer: every chip the same share of its width when they do not all fit.
fn shrink_together(whole: [Option<Pixels>; 3], room: Pixels, gap: Pixels) -> [Drawn; 3] {
    let needed = row_width(&whole, gap);
    let share = if needed > room { room / needed } else { 1.0 };
    whole.map(|width| match width {
        None => Drawn::Gone,
        Some(_) if share >= 1.0 => Drawn::Whole,
        Some(width) => Drawn::Cut(width * share),
    })
}

/// The width of the chips that are there, side by side.
fn row_width(widths: &[Option<Pixels>], gap: Pixels) -> Pixels {
    widths
        .iter()
        .flatten()
        .enumerate()
        .fold(px(0.0), |sum, (index, width)| {
            sum + *width + if index == 0 { px(0.0) } else { gap }
        })
}

/// The longest part of `text` with an ellipsis that `fits`: its end after the ellipsis (`from_start`), or its
/// beginning before it. The ellipsis alone when not even one character fits.
fn longest_cut(text: &str, from_start: bool, mut fits: impl FnMut(&str) -> bool) -> String {
    let characters: Vec<char> = text.chars().collect();
    let cut = |kept: usize| -> String {
        if from_start {
            std::iter::once(ELLIPSIS)
                .chain(characters[characters.len() - kept..].iter().copied())
                .collect()
        } else {
            characters[..kept]
                .iter()
                .copied()
                .chain([ELLIPSIS])
                .collect()
        }
    };
    let (mut kept, mut too_many) = (0, characters.len());
    while kept + 1 < too_many {
        let middle = (kept + too_many) / 2;
        if fits(&cut(middle)) {
            kept = middle;
        } else {
            too_many = middle;
        }
    }
    cut(kept)
}
