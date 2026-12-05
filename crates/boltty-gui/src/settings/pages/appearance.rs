//! Appearance: the window's panels and blocks, theme, text and opacity. Where the tabs and the side panels sit is
//! General's Layout group.

use boltty_state::config::{BlockStyle, CommandInput, LineStyle, TOOLS, Tool};
use serde_json::json;

use crate::{
    settings::{PageContext, Row, number, number_text, row_group, text},
    tokens as t,
};

/// Each tool's switch: the row's key and what it says, in Boltty's order of the tools.
const TOOL_ROWS: [(Tool, &str, &str); 4] = [
    (
        Tool::Files,
        "tools.files",
        "Whether the tools panel offers Files.",
    ),
    (
        Tool::Changes,
        "tools.changes",
        "Whether the tools panel offers Changes.",
    ),
    (
        Tool::Recent,
        "tools.recent",
        "Whether the tools panel offers Recent.",
    ),
    (
        Tool::Agents,
        "tools.agents",
        "Whether the tools panel offers Agents.",
    ),
];

/// The tools' names as one line, "none" for an empty list.
fn tool_names(tools: impl Iterator<Item = Tool>) -> String {
    let names: Vec<&str> = tools.map(Tool::label).collect();
    if names.is_empty() {
        "none".to_owned()
    } else {
        names.join(", ")
    }
}

/// A switch for each tool the panel can offer, writing the key `tools` in Boltty's order and taking it out once all
/// are on. The first row carries the reset of the whole list. With AI features off there is no Agents switch, and
/// the list keeps what it says about Agents.
fn tool_rows(context: &PageContext<'_>) -> Vec<Row> {
    let listed = &context.config.tools;
    // The planted fault `tools-written-in-click-order` puts a tool switched on at the end of the list.
    let click_order = context.faults.is("tools-written-in-click-order");
    // The planted fault `tools-default-kept` writes the list also when it is the default.
    let default_kept = context.faults.is("tools-default-kept");
    TOOL_ROWS
        .iter()
        .filter(|(tool, _, _)| !(context.post_ai && *tool == Tool::Agents))
        .enumerate()
        .map(|(place, &(tool, key, description))| {
            let before = listed.clone();
            let mut row = Row::switch(key, tool.label(), description, listed.contains(&tool))
                .record_group(row_group(key))
                .writes(move |value| {
                    let on = value.as_bool() == Some(true);
                    let mut chosen: Vec<Tool> =
                        before.iter().copied().filter(|t| *t != tool).collect();
                    if on {
                        chosen.push(tool);
                    }
                    if !click_order {
                        chosen.sort_by_key(|tool| TOOLS.iter().position(|t| t.0 == *tool));
                    }
                    let all = chosen.len() == TOOLS.len();
                    let names: Vec<&str> = chosen.iter().map(|tool| tool.id()).collect();
                    vec![("tools", (default_kept || !all).then(|| json!(names)))]
                });
            if place == 0 {
                let changed = listed.len() != TOOLS.len();
                row = row
                    .own_reset(
                        changed,
                        tool_names(TOOLS.iter().map(|t| t.0)),
                        vec![("tools", None)],
                    )
                    .reset_with_page("Tools", tool_names(listed.iter().copied()));
            }
            row
        })
        .collect()
}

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
    ];
    rows.extend(tool_rows(context));
    rows.push(Row::segments(
        "command_input",
        "Command input",
        "An editor under each pane, or the shell's own prompt.",
        &[("Editor", json!("editor")), ("Classic", json!("classic"))],
        &json!(input),
    ));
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
