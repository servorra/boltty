//! General: how Boltty starts, what a new window holds, and the window's layout: top or side tabs, the edge each side
//! panel sits on, which one is at the edge when they share a side, and grouping per project.

use boltty_state::config::{PanelOrder, PanelSide, TabGroups, TabStyle, ToolsSide};
use serde_json::json;

use crate::settings::{PageContext, Row, whole_number};

/// The Tools panel menu's text for each `tools_panel_side`, in the menu's order.
pub const TOOLS_SIDE_CHOICES: [(&str, &str); 3] = [
    ("Auto (right with side tabs, left with top tabs)", "auto"),
    ("Left", "left"),
    ("Right", "right"),
];

/// The Layout group's rows (editor-plan 13.3): "On the same side" is always shown, and disabled while the panels sit
/// on different sides (live under the planted fault `order-row-live`).
fn layout_rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    let vertical = config.tab_style == TabStyle::Vertical;
    let tabs_side = config.side_tabs_side;
    let tools_side = match config.tools_panel_side {
        ToolsSide::Auto if vertical => PanelSide::Right,
        ToolsSide::Auto => PanelSide::Left,
        ToolsSide::Left => PanelSide::Left,
        ToolsSide::Right => PanelSide::Right,
    };
    let shared = vertical && tabs_side == tools_side;
    let tools_text = match config.tools_panel_side {
        ToolsSide::Auto => "Auto",
        ToolsSide::Left => "Left",
        ToolsSide::Right => "Right",
    };
    let order = Row::segments(
        "side_panel_order",
        "On the same side",
        if shared {
            "Which one sits at the window's edge."
        } else {
            "Applies when both are on the same side."
        },
        &[
            ("Tabs at the edge", json!("tabs-outside")),
            ("Tools at the edge", json!("tools-outside")),
        ],
        &json!(match config.side_panel_order {
            PanelOrder::TabsOutside => "tabs-outside",
            PanelOrder::ToolsOutside => "tools-outside",
        }),
    );
    let order = if shared || context.faults.order_row_live() {
        order
    } else {
        order.locked()
    };
    vec![
        Row::segments(
            "tab_style",
            "Tabs",
            "At the top of the window or down the side.",
            &[("Top", json!("horizontal")), ("Side", json!("vertical"))],
            &json!(if vertical { "vertical" } else { "horizontal" }),
        )
        .in_group("Layout"),
        Row::segments(
            "side_tabs_side",
            "Side tabs",
            "Which edge of the window they sit on.",
            &[("Left", json!("left")), ("Right", json!("right"))],
            &json!(match tabs_side {
                PanelSide::Left => "left",
                PanelSide::Right => "right",
            }),
        ),
        Row::menu(
            "tools_panel_side",
            "Tools panel",
            "With Files, Recent and Agents. Auto keeps it where it has always been.",
            tools_text,
        )
        .stores(json!(match config.tools_panel_side {
            ToolsSide::Auto => "auto",
            ToolsSide::Left => "left",
            ToolsSide::Right => "right",
        })),
        order,
        Row::segments(
            "tab_groups",
            "Group by project",
            "Terminals, editor tabs, files and agents together per project.",
            &[("On", json!("project")), ("Off", json!("none"))],
            &json!(match config.tab_groups {
                TabGroups::Project => "project",
                TabGroups::Flat => "none",
            }),
        ),
    ]
}

/// The General page's rows, in the order today's Settings shows them.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    // A server started with --post-ai keeps the mode on until it restarts: the switch shows it on and says how to
    // turn it off, as today's Settings does.
    let post_ai = if context.post_ai_locked {
        Row::switch(
            "post_ai",
            "Post-AI mode",
            "Restart the server without --post-ai to turn this off.",
            true,
        )
        .locked()
    } else {
        Row::switch(
            "post_ai",
            "Post-AI mode",
            "A plain terminal with tabs and splits. No agents, no AI features.",
            config.post_ai,
        )
    };
    // Layout first, as the mockup's General page has it (editor-plan 13.3).
    let mut rows = layout_rows(context);
    rows.extend([
        post_ai.in_group("Startup"),
        Row::switch(
            "restore_layout",
            "Restore layout",
            "Reopen the last tabs and splits when Boltty starts.",
            config.restore_layout,
        ),
        Row::segments(
            "new_window_panes",
            "New windows open with",
            "Applies to the next new window. A restored layout keeps its own panes.",
            &[("One pane", json!(1)), ("Two panes", json!(2))],
            &json!(config.new_window_panes),
        ),
        Row::switch(
            "startup_animation",
            "Robot greeting",
            "The robot says hello when a window opens.",
            config.startup_animation,
        ),
        Row::switch(
            "animations",
            "Animations",
            "Motion in the window, the robot's greeting included.",
            config.animations,
        ),
        Row::field(
            "notify_after_seconds",
            "Notify after",
            "A notice when a command runs this long, in seconds.",
            config.notify_after_seconds.to_string(),
            whole_number,
        ),
        Row::field(
            "columns",
            "Columns",
            "Width of a new window in characters. Applies to new windows.",
            config.columns.to_string(),
            whole_number,
        ),
        Row::field(
            "rows",
            "Rows",
            "Height of a new window in lines. Applies to new windows.",
            config.rows.to_string(),
            whole_number,
        ),
    ]);
    rows
}
