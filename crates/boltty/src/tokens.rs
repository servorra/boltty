//! The calm interface's design tokens: one table for every size, radius, spacing step, height, shadow
//! and motion value the window chrome, palette, menus and settings draw with.
//!
//! Sizes are logical pixels; screens multiply them by the window scale where they draw. Colours are
//! the theme's roles (`themes::Colors`: background, card, accent, foreground, muted_foreground,
//! border, input, err, ok, agent); this table only holds the few colour rules that are not theme
//! data, such as how the window frame is mixed from the card colour.
//!
//! The values follow Terax's interface (numbers and ideas only), with GitHub's Primer as the fallback
//! where a Terax size reads too small, and the design rulebook's amendments for the values its table left
//! open. Screens use these names, never a number of their own, so that neighbouring parts never end up a
//! pixel or two apart.
use std::cell::Cell;

use boltty_state::config::Roundness;
use boltty_state::themes::{Color, Colors, Theme};

use crate::control_record::Faults;

// Text sizes. Inter for the interface, the terminal font for terminal text and code. The terminal
// keeps its own size from the config (16 px by default) and stays the largest text on screen.

/// File and list rows, recent folders.
pub const TEXT_TREE: f32 = 13.0;
/// Settings row titles and palette rows (weight 500).
pub const TEXT_TITLE: f32 = 12.5;
/// Tabs, menus, chips, buttons and the completion list.
pub const TEXT_UI: f32 = 12.0;
/// Settings section tabs.
pub const TEXT_TAB_SWITCH: f32 = 11.5;
/// The status line, small buttons and the palette footer.
pub const TEXT_STATUS: f32 = 11.0;
/// Settings descriptions, in the muted foreground.
pub const TEXT_DESCRIPTION: f32 = 10.5;
/// Block meta (folder, time, duration, exit code), with tabular digits.
pub const TEXT_META: f32 = 10.0;

/// Two weights for running text, and one heavier weight for the single title of a dialog.
pub const WEIGHT_REGULAR: u16 = 400;
pub const WEIGHT_MEDIUM: u16 = 500;
pub const WEIGHT_DIALOG_TITLE: u16 = 600;

// Corner radii. An item inside a container is one step smaller than the container.

/// Menu items, chips inside a bar, swatches.
pub const RADIUS_SMALL: f32 = 6.0;
/// Tabs, buttons in bars, fields, the block toolbar, command block cards.
pub const RADIUS_MEDIUM: f32 = 8.0;
/// Menus, the palette, settings cards, dialogs.
pub const RADIUS_LARGE: f32 = 10.0;
/// The window itself, where Boltty draws its own frame.
pub const RADIUS_WINDOW: f32 = 12.0;
/// Each control's corner, by the containment rule: buttons and icon buttons at every size, fields, list rows and
/// palette rows (inside large containers) are medium; a segment (inside the medium switcher pill) is small; a switch
/// is fully rounded.
pub const RADIUS_BUTTON: f32 = RADIUS_MEDIUM;
pub const RADIUS_FIELD: f32 = RADIUS_MEDIUM;
pub const RADIUS_ROW: f32 = RADIUS_MEDIUM;
pub const RADIUS_SEGMENT: f32 = RADIUS_SMALL;
pub const RADIUS_SWITCH: f32 = SWITCH_CONTROL_HEIGHT / 2.0;

// Corner roundness (`corner_roundness`). Every radius above is Default's; a screen draws `radius(base, scale)`, which
// scales it by the step in use: Square 0, Subtle 1/2, Default 1, Round 3/2. Default is today's radius exactly; the
// other steps land on whole device pixels, half rounded up. Switches and sliders stay pills at every step, and round
// marks (dots, badges, the editor's marks), tree lines, hairlines and the terminal never scale.

/// The step the window draws at, with the planted faults that bend the rule (for the gates).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Corners {
    pub step: Roundness,
    pub faults: Faults,
}

thread_local! {
    /// The window's corner step. Every window of the process reads the same settings file, and gpui draws on one
    /// thread, so one value serves them all.
    static CORNERS: Cell<Corners> = Cell::new(Corners::default());
}

thread_local! {
    /// The scale of the window being drawn, for the parts that place a radius without the window at hand.
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
}

/// Sets the scale of the window whose frame is being drawn.
pub fn set_scale(scale: f32) {
    SCALE.with(|cell| cell.set(scale));
}

/// The scale of the window being drawn.
pub fn scale_now() -> f32 {
    SCALE.with(Cell::get)
}

/// [`radius`] at the scale of the window being drawn.
pub fn radius_now(base: f32) -> f32 {
    radius(base, scale_now())
}

/// [`painted`] for [`radius_now`]: the radius to paint for Default's `base` in the window being drawn.
pub fn painted_now(base: f32) -> f32 {
    painted(radius_now(base), base)
}

/// Sets the corner step every later frame draws at.
pub fn set_corners(corners: Corners) {
    CORNERS.with(|cell| cell.set(corners));
}

/// The corner step in use.
pub fn corners() -> Corners {
    CORNERS.with(Cell::get)
}

/// A radius of `base` (Default's, logical px) at the step in use and the window's scale: `base` itself at Default,
/// else `floor(base * factor * scale + 0.5) / scale`, a whole number of device pixels.
pub fn radius(base: f32, scale: f32) -> f32 {
    radius_at(corners(), base, scale)
}

/// [`radius`] at a given step.
pub fn radius_at(corners: Corners, base: f32, scale: f32) -> f32 {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let faults = corners.faults;
    if corners.step == Roundness::Default {
        return if faults == Faults::CornerDefaultRounds {
            (base * scale).round() / scale
        } else if faults == Faults::CornerDefaultOffByOne {
            base + 1.0
        } else {
            base
        };
    }
    let wanted = base * corners.step.factor();
    if faults == Faults::CornerLogicalRounding {
        return wanted.round();
    }
    if faults == Faults::CornerSubtleFloor {
        return (wanted * scale).floor() / scale;
    }
    (wanted * scale + 0.5).floor() / scale
}

/// [`radius`] for a box whose shorter side is `short`: never more than half of it. Default stays today's radius as it
/// is.
pub fn radius_in(base: f32, scale: f32, short: f32) -> f32 {
    let drawn = radius(base, scale);
    if corners().step == Roundness::Default {
        drawn
    } else {
        drawn.min(short.max(0.0) / 2.0)
    }
}

/// The radius to paint for one recorded as `radius` (Default's `base`): the same, except under the planted fault
/// `corner-record-only`, which records the step's radius and paints Default's.
pub fn painted(radius: f32, base: f32) -> f32 {
    if corners().faults == Faults::CornerRecordOnly {
        base
    } else {
        radius
    }
}

/// A focus ring's radius around a control drawn at `radius`: the ring's width further out, and square around a
/// square control.
pub fn ring_radius(radius: f32, ring: f32) -> f32 {
    if radius <= 0.0 && corners().faults != Faults::CornerRingRound {
        0.0
    } else {
        radius + ring
    }
}

/// A switch's or a slider's track or knob `height` high: a pill at every step.
pub fn pill(height: f32, scale: f32) -> f32 {
    if corners().faults == Faults::CornerPillScaled {
        radius(height / 2.0, scale)
    } else {
        height / 2.0
    }
}

// The terminal's text when the config sets none: the rulebook's terminal font at the size Marc kept.

pub const TERMINAL_FONT_FAMILY: &str = "JetBrains Mono";
pub const TERMINAL_FONT_SIZE: f32 = 16.0;
pub const TERMINAL_LINE_HEIGHT: f32 = 1.2;

// Spacing, on a 4 px grid with two half steps. Nothing else is used between parts.

pub const SPACE_2: f32 = 2.0;
pub const SPACE_4: f32 = 4.0;
pub const SPACE_6: f32 = 6.0;
pub const SPACE_8: f32 = 8.0;
pub const SPACE_12: f32 = 12.0;
pub const SPACE_16: f32 = 16.0;
pub const SPACE_24: f32 = 24.0;
pub const SPACE_32: f32 = 32.0;
/// Every allowed spacing step, smallest first.
pub const SPACING_STEPS: [f32; 8] = [
    SPACE_2, SPACE_4, SPACE_6, SPACE_8, SPACE_12, SPACE_16, SPACE_24, SPACE_32,
];

// Heights.

/// The window's title bar, which holds the tabs.
pub const TITLE_BAR_HEIGHT: f32 = 40.0;
/// A tab. The active tab is a pill of the foreground at `ACTIVE_TAB_FILL` with an inner ring at
/// `ACTIVE_TAB_RING`.
pub const TAB_HEIGHT: f32 = 28.0;
/// The field that takes a title-bar tab's place while the tab is renamed.
pub const TAB_FIELD_WIDTH: f32 = 160.0;
/// The widest a tab grows; a longer label ends in an ellipsis.
pub const TAB_MAX_WIDTH: f32 = 200.0;
/// List rows (files, recent folders).
pub const ROW_HEIGHT: f32 = 24.0;
/// Context menu and dropdown items.
pub const MENU_ITEM_HEIGHT: f32 = 28.0;
/// A menu's width. The rulebook gives none. The pane's longest row, "Start an agent here…" (Inter 12 px, 118.8 by the
/// font file's advances) with its icon and "Ctrl+Shift+G" (JetBrains Mono 12 px, 86.4), needs 263 with the popover's
/// padding and the row's padding and gaps; 272 is the next multiple of 8, so the label never ends in an ellipsis.
pub const MENU_WIDTH: f32 = 272.0;
/// The reason under a greyed row of the pane's menu.
pub const MENU_REASON_TEXT: f32 = 10.5;
/// The line style picker's width, from the approved mockup: its rows hold a style's name and "default".
pub const LINE_STYLE_MENU_WIDTH: f32 = 200.0;
/// Palette results.
pub const PALETTE_ROW_HEIGHT: f32 = 36.0;
/// The palette's search field.
pub const PALETTE_INPUT_HEIGHT: f32 = 44.0;
/// The status line and the palette footer.
pub const STATUS_HEIGHT: f32 = 32.0;
/// Buttons: small, in a bar, default, large. Buttons in bars are `BUTTON_HEIGHT_BAR`.
pub const BUTTON_HEIGHT_SMALL: f32 = 24.0;
/// A Settings > Servers card's head: at least this high (the servers mockup).
pub const SERVER_CARD_HEAD_HEIGHT: f32 = 64.0;
/// The narrowest a server card's name and profile get beside its state (the mockup's `.pname`, 150 px).
pub const SERVER_NAME_MIN_WIDTH: f32 = 150.0;
pub const BUTTON_HEIGHT_BAR: f32 = 28.0;
pub const BUTTON_HEIGHT_DEFAULT: f32 = 32.0;
pub const BUTTON_HEIGHT_LARGE: f32 = 36.0;
/// Accounts & models: the least height of a provider card's header (the approved mockup's 64).
pub const ACCOUNT_CARD_HEADER_HEIGHT: f32 = 64.0;
/// Accounts & models: the least width a row's words keep before its state and buttons wrap to the next line.
pub const ACCOUNT_WORDS_MIN_WIDTH: f32 = 96.0;
/// Command bar chips.
pub const CHIP_HEIGHT: f32 = 28.0;
/// The narrowest a cut fact chip of the command input is drawn; with less room it is not drawn.
pub const CHIP_FACT_MIN: f32 = 96.0;
/// Icon buttons: as tall as bar buttons in bars.
pub const ICON_BUTTON_HEIGHT_BAR: f32 = BUTTON_HEIGHT_BAR;
/// A button inside another control (a tab's close): square at the smallest hit size (rulebook amendment,
/// 2026-11-17).
pub const ICON_BUTTON_INLINE_SIZE: f32 = MIN_HIT_SIZE;
/// The command block toolbar, and the size of each of its buttons.
pub const BLOCK_TOOLBAR_HEIGHT: f32 = 18.0;
pub const BLOCK_TOOLBAR_BUTTON_WIDTH: f32 = 22.0;
/// Dialog and settings headers.
pub const DIALOG_HEADER_HEIGHT: f32 = 44.0;
/// Text fields, at the default button height.
pub const FIELD_HEIGHT: f32 = BUTTON_HEIGHT_DEFAULT;
/// A text area (a system prompt's box) at its tallest: six lines of its own line height inside `SPACE_8` of padding
/// at top and bottom. The text wraps and scrolls inside it.
pub const TEXT_AREA_LINES: f32 = 6.0;
/// The lines an empty text area shows; it grows a line at a time with its text up to `TEXT_AREA_LINES`.
pub const TEXT_AREA_MIN_LINES: f32 = 4.0;
pub const TEXT_AREA_LINE_HEIGHT: f32 = 18.0;
pub const TEXT_AREA_HEIGHT: f32 = TEXT_AREA_LINES * TEXT_AREA_LINE_HEIGHT + 2.0 * SPACE_8;
/// A segment of a segmented switcher: the switcher is a tab-high pill and holds its segments inset by
/// `SPACE_2` on every side.
pub const SEGMENT_HEIGHT: f32 = TAB_HEIGHT - 2.0 * SPACE_2;
/// The smallest box a pointer can hit: no control is smaller than this either way.
pub const MIN_HIT_SIZE: f32 = 24.0;
/// A switch control, a full pill: as tall as the smallest hit box, so what is drawn is what is hit.
pub const SWITCH_CONTROL_HEIGHT: f32 = MIN_HIT_SIZE;
pub const SWITCH_CONTROL_WIDTH: f32 = 40.0;

// Widths and the parts of a list row.

/// The help panel's column beside the panes (AI help mockup, 2026-11-27: a command fits on two or three lines).
pub const HELP_PANEL_WIDTH: f32 = 360.0;
/// An agent card (needs you, done, stopped) in the window's corner (editor-plan 13.4, the mockup's screen 9).
pub const AGENT_CARD_WIDTH: f32 = 360.0;
pub const AGENT_CARD_RADIUS: f32 = RADIUS_LARGE;
/// How far above the status line the cards' corner sits, so they stay above a pane's input (its chips and its two
/// rows, 75 tall) rather than over it.
pub const AGENT_CARDS_ABOVE_INPUT: f32 = 88.0;
/// The side column (tools panel, side tabs).
pub const SIDE_COLUMN_WIDTH: f32 = 236.0;
/// The side column folded into a rail of icons: a row's icon with the column's padding and some room around it
/// (the side tabs mockup, `.side.rail`).
pub const SIDE_COLUMN_FOLDED_WIDTH: f32 = 52.0;
/// The `side-width` planted fault draws the side column this much wider than `SIDE_COLUMN_WIDTH`.
pub const SIDE_COLUMN_FAULT_EXTRA: f32 = 4.0;
/// A side tab row: two lines of text beside the session icon (the mockup's `.row`, `min-height: 48px`).
pub const SIDE_TAB_ROW_HEIGHT: f32 = 48.0;
/// The side column's filter field, as tall as a tab (the mockup's `.filter`).
pub const SIDE_FILTER_HEIGHT: f32 = TAB_HEIGHT;
/// The session icon of a side tab row: a rounded square holding the program's mark (the mockup's `.ico`).
pub const SESSION_ICON_SIZE: f32 = 28.0;
/// The mark's text inside the session icon, in the terminal font.
pub const SESSION_MARK_TEXT: f32 = TEXT_UI;
/// An agent's session icon is filled with the agent colour at this opacity (the mockup's `.ico.agent`).
pub const SESSION_AGENT_FILL: f32 = 0.14;
/// The state badge on the session icon's bottom-right corner: a circle this wide, its edge `BADGE_EDGE` of the
/// frame colour, standing out of the icon by `BADGE_OUTSET` (the mockup's `.badge`).
pub const BADGE_SIZE: f32 = 12.0;
pub const BADGE_EDGE: f32 = SPACE_2;
pub const BADGE_OUTSET: f32 = 3.0;
/// The notch that steps round a working badge: a square of the frame colour this wide.
pub const SPINNER_NOTCH_SIZE: f32 = SPACE_2;
/// How far a waiting badge's dot shrinks at the low point of its pulse, from each side.
pub const PULSE_SHRINK: f32 = 1.5;
/// A waiting badge pulses once in this many milliseconds (the mockup's `pulse 1.6s`).
pub const PULSE_PERIOD_MS: f32 = 1600.0;
/// The state dot before a top tab's title (the mockup's top-tab `.badge`, 8 px).
pub const TAB_DOT_SIZE: f32 = SPACE_8;
/// A side tab row's sub line (branch or folder) in the terminal font, and its icon.
pub const SIDE_SUB_TEXT: f32 = TEXT_DESCRIPTION;
pub const SIDE_SUB_ICON_SIZE: f32 = 11.0;
/// The state words at the sub line's right end.
pub const SIDE_STATE_TEXT: f32 = TEXT_META;
/// A group's name over its rows (the mockup's `.groupname`).
pub const SIDE_GROUP_TEXT: f32 = TEXT_DESCRIPTION;
/// The command palette.
pub const PALETTE_WIDTH: f32 = 560.0;
/// The palette's top edge: today's palette sits 24 px below the title bar.
pub const PALETTE_TOP: f32 = TITLE_BAR_HEIGHT + SPACE_24;
/// The most result rows the palette shows at once, as today's; the rest scroll into view with the selection.
pub const PALETTE_VISIBLE_ROWS: usize = 10;
/// The typing caret in the palette's search line: one logical pixel wide, as tall as today's.
pub const CARET_WIDTH: f32 = BORDER_WIDTH;
pub const PALETTE_CARET_HEIGHT: f32 = 16.0;
/// The title bar's search box, which opens the palette: today's width, at the field height.
pub const SEARCH_BOX_WIDTH: f32 = 320.0;
/// Panes sit flush, square-cornered, edge to edge with each other and with the panels around them; one hairline in
/// the border colour divides each from the next. The pointer grabs a divider anywhere in this width around it.
pub const DIVIDER_HIT_WIDTH: f32 = SPACE_8;
/// Inside the side column, around its header and list.
pub const SIDE_COLUMN_PADDING: f32 = SPACE_8;
// The side tabs as a tree (mockups/side-tabs-hierarchy.html, approved 2026-11-29).
/// A project's header row (.ghead height 28).
pub const SIDE_TREE_HEAD_HEIGHT: f32 = 28.0;
/// The header's room before its chevron (.ghead padding-left 4).
pub const SIDE_TREE_HEAD_PAD_LEFT: f32 = 4.0;
/// The header's chevron (.ghead .chev 12 px).
pub const SIDE_TREE_CHEVRON: f32 = 12.0;
/// A tab row's room on its left for the line from its header (.row padding-left 24).
pub const SIDE_TREE_TAB_INDENT: f32 = 24.0;
/// A pane row (.pane-row height 28).
pub const SIDE_PANE_ROW_HEIGHT: f32 = 28.0;
/// A row of the Changes tool: a file's name over its folder.
pub const CHANGE_ROW_HEIGHT: f32 = 40.0;
/// A pane row's room on its left for the line from its tab (.pane-row padding-left 52).
pub const SIDE_PANE_INDENT: f32 = 52.0;
/// A pane row's icon (.ico.xs 16 px, radius 5).
pub const SIDE_PANE_ICON: f32 = 16.0;
pub const SIDE_PANE_ICON_RADIUS: f32 = 5.0;
/// A tab's number while Ctrl is held (.num: 18 px high, radius 5, 6 px in from the row's right, 10.5 px text).
pub const TAB_NUMBER_SIZE: f32 = 18.0;
pub const TAB_NUMBER_RADIUS: f32 = 5.0;
pub const TAB_NUMBER_INSET: f32 = 6.0;
pub const TAB_NUMBER_TEXT: f32 = 10.5;
/// The Cards style: the shown project's tabs as cards (.cards .row min-height 56) and other projects' tabs one line
/// each (.line-row height 28).
pub const SIDE_CARD_HEIGHT: f32 = 56.0;
pub const SIDE_LINE_ROW_HEIGHT: f32 = 28.0;
/// The card at the pointer while a tab or project is dragged in the side tabs: its padding across, its icon, its name's
/// text, and the smaller text of the detail after the name.
pub const DRAG_CARD_PADDING_X: f32 = 10.0;
pub const DRAG_CARD_ICON_SIZE: f32 = 13.0;
pub const DRAG_CARD_TEXT: f32 = TEXT_UI;
pub const DRAG_CARD_DETAIL_TEXT: f32 = TEXT_DESCRIPTION;
/// The rounded ends of the line that shows where a dragged tab or project lands, from this window or another.
pub const DROP_LINE_RADIUS: f32 = 1.0;
/// The widest the side shell's folder is drawn before its input line; a longer one is cut.
pub const SIDE_SHELL_FOLDER_MAX_WIDTH: f32 = 220.0;
/// Copy mode's tag in the pane's top right corner: its padding above and below its text, and its corner.
pub const COPY_TAG_PADDING_Y: f32 = SPACE_2;
pub const COPY_TAG_RADIUS: f32 = 5.0;
/// Inside each pane, around the terminal grid.
pub const PANE_PADDING: f32 = SPACE_12;
/// The agent strip over a pane that runs an agent tool (agent-view mockup: "Strip 40 high").
pub const AGENT_STRIP_HEIGHT: f32 = 40.0;
/// The strip's "Needs you" chip: lower than the strip's 28 high switcher it sits beside, on a plate of the agent
/// colour at this opacity.
pub const AGENT_STATE_CHIP_HEIGHT: f32 = 20.0;
pub const AGENT_STATE_CHIP_FILL: f32 = 0.16;
/// An ACP agent's tool row in the Blocks view (agent-view mockup: "Tool blocks 30 high, radius 8").
pub const AGENT_TOOL_ROW_HEIGHT: f32 = 30.0;
/// An item of the editor's bar (line and column, indentation, the language): the minimum hit box, 24 high in the
/// 28 high bar, where the editor mockup's `.bi` is 22 (the hit-box rule wins, decided 2026-11-27).
pub const EDITOR_BAR_ITEM_HEIGHT: f32 = MIN_HIT_SIZE;
/// Plain code text in the editor: this share of the way from the window's background to its foreground, the editor
/// mockup's `--term` (mockups/editor.html: #e8e8e8 dark, #1f1f1f light; in Graphite #e9e9e9 and #1f1f1f). One share
/// for every theme, as comments and line numbers have theirs (decided 2026-11-27).
pub const CODE_TEXT_MIX: f32 = 0.94;
/// A diff or permission card's header band (mockup: "header 36").
pub const AGENT_CARD_HEADER_HEIGHT: f32 = 36.0;
/// Between two rows of an agent's turn (mockup: "10 between blocks").
pub const AGENT_ROW_GAP: f32 = 10.0;
/// The prompt box's distance from the pane's sides and bottom, and the rows' inset (mockup: 12).
pub const AGENT_PROMPT_INSET: f32 = SPACE_12;
/// One line of the prompt box and of an agent's text.
pub const AGENT_PROMPT_LINE: f32 = 18.0;
/// A list row: indent per level, chevron, icon, and the gap between them.
pub const ROW_INDENT: f32 = SPACE_12;
/// The Files tree's indent a level: room for the 8 px turn of its hierarchy lines (the mockup's 18).
pub const TREE_INDENT: f32 = 18.0;
/// The hierarchy lines (the approved mockup's drawing): the turn's radius, the lines' widths and dots, how far short
/// of its anchor a line stops (a file or plain tab, a folder or split tab, the same in Git graph), where the start
/// dot sits under the guide's top, how far down a tall row its line meets it, and each style's opacity.
pub const TREE_LINE_TURN: f32 = 8.0;
pub const TREE_LINE_WIDTH: f32 = 1.0;
pub const TREE_LINE_GRAPH_WIDTH: f32 = 1.5;
pub const TREE_LINE_ROUTE_WIDTH: f32 = 1.5;
pub const TREE_LINE_START_DOT: f32 = 2.0;
pub const TREE_LINE_START_DOT_DROP: f32 = 2.5;
pub const TREE_LINE_BRANCH_DOT: f32 = 2.5;
pub const TREE_LINE_LEAF_GAP: f32 = 5.0;
pub const TREE_LINE_BRANCH_GAP: f32 = 2.0;
pub const TREE_LINE_BRANCH_GAP_GRAPH: f32 = 3.0;
/// How far the planted fault `line-under-name` runs a line under its row's name.
pub const TREE_LINE_UNDER_ANCHOR: f32 = 4.0;
pub const TREE_LINE_ROW_REACH: f32 = 48.0;
pub const TREE_LINE_GRAPH_OPACITY: f32 = 0.78;
pub const TREE_LINE_QUIET_OPACITY_DARK: f32 = 0.18;
pub const TREE_LINE_QUIET_OPACITY_LIGHT: f32 = 0.30;
pub const TREE_LINE_TRACE_OPACITY_DARK: f32 = 0.14;
pub const TREE_LINE_TRACE_OPACITY_LIGHT: f32 = 0.24;
pub const TREE_LINE_ROUTE_OPACITY: f32 = 0.9;
pub const ROW_CHEVRON_SIZE: f32 = 12.0;
pub const ROW_ICON_SIZE: f32 = 16.0;
pub const ROW_GAP: f32 = SPACE_8;
/// Interface icons: one stroke family, 16 px in rows and 14 px in bars.
pub const ICON_STROKE_WIDTH: f32 = 1.75;
pub const ICON_SIZE_ROW: f32 = 16.0;
pub const ICON_SIZE_BAR: f32 = 14.0;
/// The icons of the editor's bar items (editor mockup's `.bi svg`).
pub const ICON_SIZE_EDITOR_BAR: f32 = 12.0;
/// Pane edges, dividers and field outlines.
pub const BORDER_WIDTH: f32 = 1.0;

/// The width of a hairline (pane edges, dividers, the status line's top line) in logical pixels: one device pixel at
/// every scale, so it is never drawn two pixels wide at a fractional scale.
pub fn hairline(scale: f32) -> f32 {
    1.0 / scale.max(1.0)
}

// Settings window layout (the approved mockup's structure, Y26; its sizes where the rulebook gives none, Y36).
// Settings is a dialog over the dimmed window: a section list on the left under the heading "Settings", and beside it
// a title bar with the page's name and Close, the page's rows (one setting per row, a hairline between rows of a
// group), and a footer.

/// The dialog's size where the window has room for it, and the room kept between it and the window's edges in a
/// window too small for it: it then shrinks to fit, the section list keeping its width.
pub const SETTINGS_PANEL_WIDTH: f32 = 780.0;
pub const SETTINGS_PANEL_MAX_HEIGHT: f32 = 600.0;
pub const SETTINGS_PANEL_MARGIN: f32 = SPACE_12;
/// The section list: its width, its padding (down, across), its items' height, and the heading above them.
pub const SETTINGS_NAV_WIDTH: f32 = 200.0;
pub const SETTINGS_NAV_PADDING_Y: f32 = SPACE_16;
pub const SETTINGS_NAV_PADDING_X: f32 = SPACE_8;
pub const SETTINGS_NAV_ITEM_HEIGHT: f32 = 32.0;
pub const SETTINGS_NAV_GAP: f32 = SPACE_2;
pub const SETTINGS_NAV_HEADING_SIZE: f32 = 16.0;
/// The heading's own inset (from the items' edge) and the room under it.
pub const SETTINGS_NAV_HEADING_INSET: f32 = SPACE_8;
pub const SETTINGS_NAV_HEADING_GAP: f32 = SPACE_12;
/// The page column: its side padding, and its padding above the first row and under the last.
pub const SETTINGS_PADDING_SIDE: f32 = 28.0;
pub const SETTINGS_PADDING_TOP: f32 = SPACE_8;
pub const SETTINGS_PADDING_BOTTOM: f32 = SPACE_24;
/// The title bar's page name.
pub const SETTINGS_TITLE_SIZE: f32 = 16.0;
/// A setting's row: at least this tall, this much padding above and below its words, and the room between its
/// words and its control.
pub const SETTINGS_ROW_MIN_HEIGHT: f32 = 64.0;
pub const SETTINGS_ROW_PADDING_Y: f32 = 14.0;
/// A box under a row that names what the row does not cover, at least.
pub const SETTINGS_NOTE_HEIGHT: f32 = 32.0;
pub const SETTINGS_CONTROL_GAP: f32 = SPACE_24;
/// The dot before a changed setting's title (editor-plan.md 13.1): a circle in the focus ring's colour.
pub const SETTINGS_CHANGED_DOT: f32 = 6.0;
/// The AI help model editor's fields, wider than a Settings field so an endpoint fits (mockups/ai-help.html: 280).
pub const AI_MODEL_FIELD_WIDTH: f32 = 280.0;
/// The card over Settings > AI help that shows a whole system prompt, level by level.
pub const PROMPT_PREVIEW_WIDTH: f32 = 560.0;
/// The least width of the field of a command that names a pane's conversation, beside its button: its example fits.
pub const SETTINGS_CONVERSATION_WIDTH: f32 = 240.0;
/// A card of rows in Settings (an agent tool's): the line with its name, the column of its fields' labels, and the least
/// width a field keeps beside its label before it goes under it.
pub const SETTINGS_CARD_HEAD_HEIGHT: f32 = 40.0;
pub const SETTINGS_CARD_LABEL_WIDTH: f32 = 170.0;
pub const SETTINGS_CARD_FIELD_MIN_WIDTH: f32 = 200.0;
/// Between a row's title and its description.
pub const SETTINGS_TITLE_GAP: f32 = 3.0;
/// A group's label: the room above it (after the previous group) and under it.
pub const SETTINGS_GROUP_GAP: f32 = 20.0;
pub const SETTINGS_GROUP_LABEL_GAP: f32 = SPACE_4;
/// The footer: as tall as the header, saying that changes apply as they are made.
pub const SETTINGS_FOOTER_HEIGHT: f32 = DIALOG_HEADER_HEIGHT;
pub const SETTINGS_FOOTER_TEXT: &str = "Changes apply and save as you go.";
/// The window behind an open Settings is dimmed: black at this opacity over all of it (a little stronger than the
/// mockup's 40 %, so the dim is plain to see).
pub const SETTINGS_SCRIM_OPACITY: f32 = 0.45;
/// The section switcher and segmented controls: a pill of the muted colour at this opacity, holding
/// small buttons inset by `SPACE_2`.
pub const SWITCHER_FILL_OPACITY: f32 = 0.4;
/// The selected segment is raised off that pill: in a dark theme the muted colour this share of the way to the
/// foreground (lighter than the pill), in a light theme the lighter of the window's and the cards' colour with an edge
/// in the border colour. Its text is the foreground; the other segments' text is the muted foreground.
pub const SEGMENT_SELECTED_LIFT: f32 = 0.12;
/// The dialog's corner: the window's own radius, as the dialog is a window of its own over the main one.
pub const SETTINGS_PANEL_RADIUS: f32 = RADIUS_WINDOW;
/// The title bar over the page, its bottom divider included.
pub const SETTINGS_HEADER_HEIGHT: f32 = DIALOG_HEADER_HEIGHT;
/// A row's segment tray: tab high, the button radius.
pub const SETTINGS_TAB_PILL_HEIGHT: f32 = TAB_HEIGHT;
pub const SETTINGS_PILL_RADIUS: f32 = RADIUS_BUTTON;
/// A row's field and slider, at the row's right end.
pub const SETTINGS_FIELD_WIDTH: f32 = 120.0;
pub const SETTINGS_SLIDER_WIDTH: f32 = 160.0;
/// The stepper's value between its − and + buttons.
pub const SETTINGS_STEPPER_VALUE_WIDTH: f32 = 44.0;
/// The terminal font sizes the stepper keeps to, as the settings file allows them.
pub const FONT_SIZE_RANGE: (f32, f32) = (8.0, 32.0);
/// A colour swatch: a colour token's beside its hex field, a theme's or scheme's background on its list row.
pub const SETTINGS_SWATCH: f32 = 16.0;
/// A theme card (the approved mockup `settings-theme-cards.html`): the miniature, the room round it that the focus
/// plate fills, the gap between cards, and the card's height with a name of one line.
pub const THEME_PREVIEW_WIDTH: f32 = 79.0;
pub const THEME_PREVIEW_HEIGHT: f32 = 40.0;
pub const THEME_PREVIEW_RADIUS: f32 = RADIUS_MEDIUM;
pub const THEME_CARD_PADDING: f32 = SPACE_4;
pub const THEME_CARD_WIDTH: f32 = THEME_PREVIEW_WIDTH + 2.0 * THEME_CARD_PADDING;
pub const THEME_CARD_GAP: f32 = SPACE_2;
pub const THEME_CARD_HEIGHT: f32 =
    2.0 * THEME_CARD_PADDING + THEME_PREVIEW_HEIGHT + THEME_NAME_GAP + THEME_NAME_LINE;
/// The most cards beside each other; a narrower panel holds fewer.
pub const THEME_COLUMNS: usize = 6;
/// Inside the miniature: the sidebar strip, the text bars and their room above, and Omarchy's dots.
pub const THEME_STRIP_WIDTH: f32 = 14.0;
pub const THEME_BAR_HEIGHT: f32 = 3.0;
pub const THEME_TEXT_PADDING_Y: f32 = 7.0;
pub const THEME_DOT_SIZE: f32 = 5.0;
/// The chosen card's ring, drawn one ring's width off the miniature.
pub const THEME_RING_WIDTH: f32 = 2.0;
/// The name under the miniature, its line, and the check beside it (fainter for a saved theme while the window
/// follows Omarchy).
pub const THEME_NAME_GAP: f32 = SPACE_6;
pub const THEME_NAME_LINE: f32 = 15.0;
/// The name's size: a step under the interface's, so most names fit their one line whole.
pub const THEME_NAME_TEXT: f32 = TEXT_TAB_SWITCH;
pub const THEME_CHECK_SIZE: f32 = 12.0;
/// A card's name: all of the card but the check. A name wider than this is cut with an ellipsis.
pub const THEME_NAME_WIDTH: f32 = THEME_CARD_WIDTH - 2.0 * THEME_CARD_PADDING - THEME_CHECK_SIZE;
pub const THEME_SAVED_CHECK_STRENGTH: f32 = 0.55;
/// A card grid's row: the room between the description and the cards, and under the cards.
pub const THEME_GRID_GAP: f32 = SPACE_6;
pub const THEME_GRID_PADDING_BOTTOM: f32 = SPACE_8;
/// One wheel line over the page body; a notch of the wheel is three lines on X11, so a notch scrolls 48.
pub const SETTINGS_SCROLL_LINE: f32 = 16.0;
/// The error banner at the dialog's bottom, as tall as the status line.
pub const SETTINGS_BANNER_HEIGHT: f32 = STATUS_HEIGHT;
/// How often the window looks at the settings file for a change made outside it (live reload).
pub const SETTINGS_POLL_MS: u64 = 500;
/// Inter's own line box, ascender plus descender (1984 + 494 units of its 2048 an em): Settings sets its titles,
/// descriptions and group labels in it, so a line's top is its ascender and no half leading moves the text down.
pub const INTER_LINE_SPAN: f32 = 2478.0 / 2048.0;

/// A slider (Opacity): as tall as a switch, a full pill, `SETTINGS_SLIDER_WIDTH` wide in a settings row.
pub const SLIDER_HEIGHT: f32 = MIN_HIT_SIZE;
pub const RADIUS_SLIDER: f32 = SLIDER_HEIGHT / 2.0;

// Colour rules that are not theme data. Colour carries meaning only (failure, agent, success);
// hierarchy comes from foreground against muted foreground and from opacity, never from a new grey.

/// The border and input roles are the foreground's opposite (white on dark, black on light) at
/// these opacities; the theme files hold the result.
pub const BORDER_OPACITY: f32 = 0.09;
pub const INPUT_OPACITY: f32 = 0.13;
/// The window frame behind the panes: the card colour moved this far toward the foreground.
pub const FRAME_MIX: f32 = 0.03;
/// The active tab pill: the foreground at this opacity, with an inner ring at `ACTIVE_TAB_RING`.
pub const ACTIVE_TAB_FILL: f32 = 0.07;
pub const ACTIVE_TAB_RING: f32 = 0.05;
/// A button inside another control: hover and pressed are the foreground at these opacities over whatever lies
/// under it, so they show on the active tab's pill too.
pub const INLINE_BUTTON_HOVER_FILL: f32 = 0.08;
pub const INLINE_BUTTON_PRESSED_FILL: f32 = 0.14;
/// The command block toolbar at rest; it is fully opaque under the pointer.
pub const BLOCK_TOOLBAR_REST_OPACITY: f32 = 0.72;
/// The line between command blocks: the foreground at this opacity, or `err` at
/// `BLOCK_DIVIDER_FAILED` after a failed command.
pub const BLOCK_DIVIDER: f32 = 0.08;
pub const BLOCK_DIVIDER_FAILED: f32 = 0.5;
/// The space between command blocks with the command input on (the mockup's `.blk` and `.meta` on the 4 px grid):
/// under a block's last row, then the divider, then over the next block's meta row, the meta row itself (the
/// rulebook's 18), and between the meta row and the command.
pub const BLOCK_SPACE_BELOW: f32 = SPACE_12;
pub const BLOCK_SPACE_ABOVE: f32 = SPACE_8;
pub const BLOCK_META_ROW_HEIGHT: f32 = 18.0;
pub const BLOCK_META_GAP: f32 = SPACE_2;
/// Card-style blocks (`block_style` cards): each command framed, its command row the card's header band. The frame
/// reaches this far past the grid on either side (kept a pixel inside the pane) and stops this far above the next
/// block's command row; its corner is the rulebook's radius_md, its edge a hairline in `border` (`err` at
/// `BLOCK_DIVIDER_FAILED` for a failed command).
pub const CARD_OUTSET: f32 = 6.0;
pub const CARD_GAP: f32 = 2.0;
pub const CARD_RADIUS: f32 = RADIUS_MEDIUM;
/// The header band: the muted colour at this opacity over the pane's background, under the command's text.
pub const CARD_HEADER_FILL: f32 = 0.6;
/// The exit badge: as tall as the block toolbar (h_block_bar), this far inside the frame's right edge, its corner
/// and its padding across; the duration ends this far left of it. The badge's text, border and fill are `ok` or
/// `err`, the border and fill at these opacities.
pub const CARD_BADGE_HEIGHT: f32 = BLOCK_TOOLBAR_HEIGHT;
pub const CARD_BADGE_INSET: f32 = 6.0;
pub const CARD_BADGE_RADIUS: f32 = RADIUS_SMALL;
pub const CARD_BADGE_PADDING: f32 = SPACE_6;
/// The badge's mark (a check, or a cross for a failure) and the room between it and the exit code.
pub const CARD_BADGE_ICON: f32 = 10.0;
pub const CARD_BADGE_ICON_GAP: f32 = 3.0;
pub const CARD_DURATION_GAP: f32 = SPACE_8;
pub const CARD_BADGE_BORDER: f32 = 0.35;
pub const CARD_BADGE_FILL: f32 = 0.1;

/// Keyboard focus: a ring this wide outside the control in the ring colour at this opacity, and the
/// control's own border in the ring colour.
pub const FOCUS_RING_WIDTH: f32 = SPACE_2;
pub const FOCUS_RING_OPACITY: f32 = 0.25;
/// A disabled control is drawn at this opacity.
pub const DISABLED_OPACITY: f32 = 0.5;

/// Fully transparent: the fill of a shape drawn only for its shadow.
pub const TRANSPARENT: Color = [0, 0, 0, 0];

/// The terminal's selection background: the theme's own, else its hover colour.
pub fn selection(theme: &Theme) -> Color {
    theme.selection.unwrap_or(theme.colors.accent)
}

/// The window frame colour for a theme.
pub fn frame(colors: &Colors) -> Color {
    let mix = |card: u8, foreground: u8| {
        (f32::from(card) + (f32::from(foreground) - f32::from(card)) * FRAME_MIX).round() as u8
    };
    let (card, foreground) = (colors.card, colors.foreground);
    [
        mix(card[0], foreground[0]),
        mix(card[1], foreground[1]),
        mix(card[2], foreground[2]),
        255,
    ]
}

// Shadows. Panes have none: only floating things do.

/// A drop shadow: how far down it falls, how far it blurs, and the opacity of its black.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowToken {
    pub offset_y: f32,
    pub blur: f32,
    pub opacity: f32,
}
impl ShadowToken {
    /// The shadow's colour: black at the token's opacity.
    pub fn color(&self) -> Color {
        [0, 0, 0, (self.opacity * 255.0).round() as u8]
    }

    /// The Gaussian's standard deviation, which is what gpui's `blur_radius` takes: a CSS blur radius, as the
    /// rulebook writes shadows, is twice the standard deviation.
    pub fn sigma(&self) -> f32 {
        self.blur / 2.0
    }
}
/// Menus, the palette, the completion list and dialogs.
pub const SHADOW_POPOVER: ShadowToken = ShadowToken {
    offset_y: 12.0,
    blur: 32.0,
    opacity: 0.35,
};
/// The command block toolbar.
pub const SHADOW_TOOLBAR: ShadowToken = ShadowToken {
    offset_y: 4.0,
    blur: 14.0,
    opacity: 0.28,
};

// Popovers: the one floating element under the palette, the menus, the agent picker, the completion list and the
// find bar. Its edge is `RADIUS_LARGE` with a hairline in `border` on `card`, its shadow `SHADOW_POPOVER`.

/// The room between a popover and what opened it: next to it, never touching or covering it.
pub const POPOVER_OPENER_GAP: f32 = SPACE_4;
/// How close a popover may come to the window's edge: one spacing step, as the old pane margin was, so a popover
/// never touches the window's rounded corner.
pub const POPOVER_WINDOW_MARGIN: f32 = SPACE_8;
/// The room between a popover's edge and its rows: the rows' radius is one step below the popover's.
pub const POPOVER_PADDING: f32 = SPACE_4;
/// The pane's find bar, a popover over the pane's top right corner: as wide as the find bar it replaces (calm
/// `scene.rs` `find_bar`, 360), with a field (`FIELD_HEIGHT`) and bar icon buttons (`ICON_BUTTON_HEIGHT_BAR`).
pub const FIND_BAR_WIDTH: f32 = 360.0;
/// How far the find bar sits in from the pane's top and right edges, as today's bar sits in from the right.
pub const FIND_BAR_INSET: f32 = SPACE_8;
/// Between the find bar's field and its buttons, and between the buttons.
pub const FIND_BAR_GAP: f32 = SPACE_4;
/// A field's caret: one device pixel wide, as tall as `text_ui` with a pixel of room above and below.
pub const CARET_HEIGHT: f32 = TEXT_UI + SPACE_2;
/// The line under text an input method is still composing in a one-line field.
pub const COMPOSED_UNDERLINE_WIDTH: f32 = 1.0;

// The compose box (compose_box.rs).
/// Its head, spelling bar and foot: padding at the left, and at the right before their icon buttons.
pub const COMPOSE_BAR_PAD_LEFT: f32 = SPACE_12;
pub const COMPOSE_HEAD_PAD_RIGHT: f32 = SPACE_4;
pub const COMPOSE_BAR_PAD_RIGHT: f32 = SPACE_6;
/// The band over the box's top edge that resizes it, centred on the edge.
pub const COMPOSE_GRIP_HEIGHT: f32 = SPACE_8;
/// The find field's height in the head.
pub const COMPOSE_FIND_HEIGHT: f32 = 24.0;
/// The text caret, two pixels wide as in the terminal's bar cursor.
pub const COMPOSE_CARET_WIDTH: f32 = 2.0;
/// A misspelled word's wavy mark: its height, and how far it sits above the line's bottom.
pub const SPELL_MARK_HEIGHT: f32 = 2.0;
pub const SPELL_MARK_LIFT: f32 = 1.0;
/// The spelling menu's width.
pub const COMPOSE_SPELL_MENU_WIDTH: f32 = 220.0;

// Motion. Every animation pauses while the window is unfocused or hidden, and reduced motion turns
// them off, so an idle window draws no frames.

pub const MOTION_FAST_MS: f32 = 160.0;
pub const MOTION_MEDIUM_MS: f32 = 240.0;
pub const MOTION_SLOW_MS: f32 = 320.0;
/// The one easing curve, as the control points of a CSS cubic-bezier.
pub const EASING: [f32; 4] = [0.16, 1.0, 0.3, 1.0];
/// Spinners step 12 times a turn, 4 steps a second.
pub const SPINNER_STEPS_PER_TURN: u32 = 12;
pub const SPINNER_STEPS_PER_SECOND: u32 = 4;

// ----- The code editor pane (mockups/editor.html; editor-plan.md 12 W2). -----

/// The tab strip (mockups/editor.html, Sizes: 40).
pub const EDITOR_TAB_STRIP_HEIGHT: f32 = 40.0;
/// A tab's widest, its name cut short past it.
pub const EDITOR_TAB_MAX_WIDTH: f32 = 200.0;
/// The find widget's match count keeps this much room, so the row does not move as it changes.
pub const EDITOR_FIND_COUNT_WIDTH: f32 = 64.0;
/// The one-line notice under the tabs (a failed save, a refused close, a missing server).
pub const EDITOR_NOTICE_HEIGHT: f32 = 32.0;
/// The Problems drawer (mockups/editor.html: 176, a 32 header and 24 rows).
pub const EDITOR_PROBLEMS_HEIGHT: f32 = 176.0;
/// A problem's underline.
pub const EDITOR_SQUIGGLE_HEIGHT: f32 = 2.0;
/// A tab's end slot: its close button or its unsaved dot.
pub const EDITOR_TAB_END: f32 = 20.0;
/// The breadcrumb row (mockups/editor.html: 24).
pub const EDITOR_BREADCRUMB_HEIGHT: f32 = 24.0;
/// The breadcrumb's text.
pub const EDITOR_BREADCRUMB_TEXT: f32 = 11.5;
/// The gutter (mockups/editor.html: 60): git bar, numbers and folds.
pub const EDITOR_GUTTER_WIDTH: f32 = 60.0;
/// The gutter's git bar.
pub const EDITOR_GIT_BAR_WIDTH: f32 = 3.0;
/// The gutter's line numbers, right-aligned in it.
pub const EDITOR_NUMBERS_WIDTH: f32 = 36.0;
/// The gutter's fold chevrons.
pub const EDITOR_FOLD_WIDTH: f32 = 18.0;
/// The editor's fold chevron, inside its 18 px slot (the mockup's 11 px).
pub const EDITOR_FOLD_ICON: f32 = 11.0;
/// The editor's outline menu (Go to symbol): 272 wide with 28 px rows, nested rows indented 28, badges 16 square.
pub const OUTLINE_MENU_WIDTH: f32 = 272.0;
pub const OUTLINE_ROW_HEIGHT: f32 = 28.0;
pub const OUTLINE_INDENT: f32 = 28.0;
pub const OUTLINE_BADGE: f32 = 16.0;
/// The code's left inset after the gutter.
pub const EDITOR_TEXT_INSET: f32 = 4.0;
/// The code's top inset (mockups/editor.html .code padding-top 6).
pub const EDITOR_CODE_TOP: f32 = 6.0;
/// The marks column (Y67: a 12 px marks column, no minimap).
pub const EDITOR_MARKS_WIDTH: f32 = 12.0;
/// A tick in the marks column: its right half (6 of 12 px), 1 px from the edge, 3 high.
pub const EDITOR_MARK_LEFT: f32 = 6.0;
pub const EDITOR_MARK_RIGHT: f32 = 1.0;
pub const EDITOR_MARK_HEIGHT: f32 = 3.0;
pub const EDITOR_MARK_RADIUS: f32 = 1.0;
/// The editor bar (mockups/editor.html: 28).
pub const EDITOR_BAR_HEIGHT: f32 = 28.0;
/// The code's cursor.
pub const EDITOR_CURSOR_WIDTH: f32 = 2.0;
/// The find widget (mockups/editor.html: 430) with its 28 high fields.
pub const EDITOR_FIND_WIDTH: f32 = 430.0;
/// The find widget's distance from the code's right edge.
pub const EDITOR_FIND_RIGHT: f32 = 24.0;
pub const EDITOR_FIND_FIELD_HEIGHT: f32 = 28.0;
/// Token colours: numbers this share of the way from ANSI 1 to ANSI 3.
pub const EDITOR_NUMBER_MIX: f32 = 0.6;
/// Comments, line numbers and the caret's line: this share of the way from the background to muted_foreground.
pub const EDITOR_COMMENT_MIX: f32 = 0.51;
pub const EDITOR_GUTTER_MIX: f32 = 0.39;
pub const EDITOR_CARET_LINE_MIX: f32 = 0.035;
/// In dark themes comments and line numbers sit one step lighter (Y70 B): in Graphite dark #737373 and #525252.
pub const EDITOR_DARK_COMMENT_MIX: f32 = 0.664;
pub const EDITOR_DARK_GUTTER_MIX: f32 = 0.434;
/// The review bar over an agent's changes (mockups/editor.html: 36).
pub const EDITOR_REVIEW_BAR_HEIGHT: f32 = 36.0;
/// A change's band with its Accept and Reject (mockups/editor.html: 28).
pub const EDITOR_HUNK_BAND_HEIGHT: f32 = 28.0;
/// The completion list, hover and signature popups (mockups/editor.html: 440).
pub const EDITOR_COMPLETION_WIDTH: f32 = 440.0;
/// The error card and the server card (mockups/editor.html: 440 to 460).
pub const EDITOR_CARD_WIDTH: f32 = 440.0;
/// The code actions menu and the rename field.
pub const EDITOR_MENU_WIDTH: f32 = 260.0;
/// A Problems row and a completion row (mockups/editor.html: 24).
pub const EDITOR_LIST_ROW_HEIGHT: f32 = 24.0;
/// The Problems drawer's header (mockups/editor.html: 32).
pub const EDITOR_PROBLEMS_HEADER: f32 = 32.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphite_selects_with_its_own_colour_and_other_themes_with_accent() {
        let graphite =
            boltty_state::themes::builtin("graphite-dark").expect("graphite-dark is built in");
        assert_eq!(selection(&graphite), [0x39, 0x39, 0x39, 255]);
        let light =
            boltty_state::themes::builtin("graphite-light").expect("graphite-light is built in");
        assert_eq!(selection(&light), [0xce, 0xce, 0xce, 255]);
        let stone = boltty_state::themes::builtin("stone-dark").expect("stone-dark is built in");
        assert_eq!(selection(&stone), stone.colors.accent);
    }

    #[test]
    fn a_hairline_is_one_device_pixel() {
        assert_eq!(hairline(1.0) * 1.0, 1.0);
        assert_eq!(hairline(1.5) * 1.5, 1.0);
        assert_eq!(hairline(2.0) * 2.0, 1.0);
    }

    #[test]
    fn frame_mixes_card_toward_foreground() {
        // Graphite dark: card #1d1d1d (29), foreground #f7f7f7 (247); 29 + 0.03 x 218 = 35.54, so 36.
        let theme =
            boltty_state::themes::builtin("graphite-dark").expect("graphite-dark is built in");
        assert_eq!(frame(&theme.colors), [36, 36, 36, 255]);
    }

    /// The plan's table: each base radius at each step, as device pixels, at scales 1, 1.5 and 2.
    #[test]
    fn corner_radii_follow_the_table() {
        let bases = [5.0, 6.0, 8.0, 10.0, 12.0];
        // (step, scale, device px per base), worked out by hand from floor(base * factor * scale + 0.5).
        let table: [(Roundness, f32, [f32; 5]); 9] = [
            (Roundness::Square, 1.0, [0.0; 5]),
            (Roundness::Subtle, 1.0, [3.0, 3.0, 4.0, 5.0, 6.0]),
            (Roundness::Round, 1.0, [8.0, 9.0, 12.0, 15.0, 18.0]),
            (Roundness::Square, 1.5, [0.0; 5]),
            (Roundness::Subtle, 1.5, [4.0, 5.0, 6.0, 8.0, 9.0]),
            (Roundness::Round, 1.5, [11.0, 14.0, 18.0, 23.0, 27.0]),
            (Roundness::Square, 2.0, [0.0; 5]),
            (Roundness::Subtle, 2.0, [5.0, 6.0, 8.0, 10.0, 12.0]),
            (Roundness::Round, 2.0, [15.0, 18.0, 24.0, 30.0, 36.0]),
        ];
        for (step, scale, want) in table {
            let corners = Corners {
                step,
                faults: Faults::None,
            };
            for (base, want) in bases.iter().zip(want) {
                let got = radius_at(corners, *base, scale) * scale;
                assert!(
                    (got - want).abs() < 1e-4,
                    "{step:?} {base} at {scale}: {got} device px, want {want}"
                );
            }
        }
        // Default is today's radius exactly, unrounded: 5 at scale 1.5 stays 7.5 device px.
        for scale in [1.0, 1.5, 2.0] {
            for base in bases {
                assert_eq!(radius_at(Corners::default(), base, scale), base);
            }
        }
    }

    /// Half the shorter side at most, a square ring round a square control, and pills that stay pills.
    #[test]
    fn corners_clamp_ring_and_pill() {
        set_corners(Corners {
            step: Roundness::Round,
            faults: Faults::None,
        });
        assert_eq!(radius_in(8.0, 1.0, 22.0), 11.0);
        assert_eq!(radius_in(8.0, 1.0, 28.0), 12.0);
        assert_eq!(pill(20.0, 1.0), 10.0);
        set_corners(Corners {
            step: Roundness::Square,
            faults: Faults::None,
        });
        assert_eq!(ring_radius(radius(8.0, 1.0), 2.0), 0.0);
        assert_eq!(pill(20.0, 1.0), 10.0);
        set_corners(Corners {
            step: Roundness::Default,
            faults: Faults::None,
        });
        assert_eq!(ring_radius(radius(8.0, 1.0), 2.0), 10.0);
        assert_eq!(radius_in(12.0, 1.0, 16.0), 12.0);
    }
}
