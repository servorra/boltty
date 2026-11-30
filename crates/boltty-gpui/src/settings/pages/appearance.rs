//! Appearance: the window's panels and blocks, theme, text and opacity. Where the tabs and the side panels sit is
//! General's Layout group.

use boltty_state::config::{BlockStyle, CommandInput, LineStyle};
use serde_json::json;

use crate::{
    settings::{PageContext, Row, number, number_text, text},
    tokens as t,
};

/// The Appearance page's rows.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    let input = match config.command_input {
        CommandInput::Editor => "editor",
        CommandInput::Classic => "classic",
    };
    let mut rows = vec![
        Row::segments(
            "tools_panel",
            "Tools panel",
            "A panel beside the panes. Ctrl+Shift+B shows it or puts it away; General says which side it is on.",
            // The file spells this setting "on" and "off", not true and false.
            &[("On", json!("on")), ("Off", json!("off"))],
            &json!(if config.tools_panel { "on" } else { "off" }),
        )
        .in_group("Panels"),
        Row::segments(
            "command_input",
            "Command input",
            "An editor under each pane, or the shell's own prompt.",
            &[("Editor", json!("editor")), ("Classic", json!("classic"))],
            &json!(input),
        ),
    ];
    // The planted `blocks-row-missing` fault leaves the Blocks row out.
    if !context.faults.blocks_row_missing() {
        let blocks = match config.block_style {
            BlockStyle::Quiet => "quiet",
            BlockStyle::Cards => "cards",
        };
        rows.push(Row::segments(
            "block_style",
            "Blocks",
            "Quiet lines between commands, or each command framed as a card.",
            &[("Quiet", json!("quiet")), ("Cards", json!("cards"))],
            &json!(blocks),
        ));
    }
    rows.push(Row::segments(
        "status_line",
        "Status line",
        "Session, server and masking, in one row at the bottom.",
        // Spelled "show" and "hide" in the file.
        &[("Show", json!("show")), ("Hide", json!("hide"))],
        &json!(if config.status_line { "show" } else { "hide" }),
    ));
    // The planted `files-row-offers-cards` fault offers the Files tree the side tabs' styles.
    let files_styles = if context.faults.files_row_offers_cards() {
        LineStyle::SIDE_TABS
    } else {
        LineStyle::FILES_TREE
    };
    let styles = |offered: &[LineStyle]| {
        offered
            .iter()
            .map(|style| (style.label(), json!(style.name())))
            .collect::<Vec<_>>()
    };
    rows.push(Row::segments(
        "side_tab_lines",
        "Side tab lines",
        "How the side tabs draw projects, tabs and panes. L steps through them while the side tabs have the keyboard.",
        &styles(LineStyle::SIDE_TABS),
        &json!(config.side_tab_lines.name()),
    ));
    rows.push(Row::segments(
        "files_tree_lines",
        "Files tree lines",
        "How the tools panel's Files tree draws its folders. L steps through them while the tree has the keyboard.",
        &styles(files_styles),
        &json!(config.files_tree_lines.name()),
    ));
    rows.extend([
        Row::stepper(
            "font_size",
            "Font size",
            "Ctrl + and Ctrl - change it for one window.",
            // The default comes from points (11 pt is 14.666... px); two places are as fine as a size is set. The
            // planted `default-twice` fault shows one more than the file and the table say.
            (config.font_size * 100.0).round() / 100.0 + if context.faults.default_twice() { 1.0 } else { 0.0 },
            t::FONT_SIZE_RANGE,
        )
        .in_group("Text"),
        Row::menu(
            "font_family",
            "Terminal font",
            "Used in every terminal pane.",
            config.font_family.clone(),
        ),
        Row::switch(
            "font_ligatures",
            "Ligatures",
            "Draw pairs such as -> and != as one glyph, in fonts that have them. Each character keeps its own cell.",
            config.font_ligatures,
        ),
        Row::field(
            "ui_font_family",
            "Interface font",
            "Used for menus, tabs and Settings.",
            config.ui_font_family.clone(),
            text,
        ),
        Row::field(
            "cell_width_scale",
            "Cell width",
            "Wider cells space the letters out, as in Ptyxis.",
            number_text(config.cell_width_scale),
            number,
        ),
        Row::field(
            "cell_height_scale",
            "Line height",
            "Taller rows space the lines out, as in Ptyxis.",
            number_text(config.cell_height_scale),
            number,
        ),
        Row::slider(
            "opacity",
            "Opacity",
            "How much of the desktop shows through.",
            // The file holds an f32; read back at two places so 0.8 shows as 0.8, not 0.800000011920929.
            (f64::from(config.opacity) * 100.0).round() / 100.0,
            (0.5, 1.0),
            0.01,
        )
        .in_group("Window"),
    ]);
    // The theme rows (Follow the system, the theme lists, the window colours and the theme files) are one piece,
    // last on the page as it is the longest.
    rows.extend(super::themes::theme_rows(context));
    rows
}
