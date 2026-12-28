//! General: how Boltty starts, what a new window holds, and the window's layout: top or side tabs, the edge each side
//! panel sits on, which one is at the edge when they share a side, and grouping per project.

use boltty_state::config::{PanelOrder, PanelSide, TabGroups, TabStyle, ToolsSide, WindowButtons};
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
            "With Files, Changes, Recent and Agents. Auto keeps it where it has always been.",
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
        Row::switch(
            "change_counts",
            "Change counts",
            "How many lines a folder's git work tree has changed, on the side tabs and in the input.",
            config.change_counts,
        ),
        Row::segments(
            "window_buttons",
            "Window buttons",
            "Where the desktop draws no window frame, as in GNOME: all three, or the ones it is set to show.",
            &[("All three", json!("all")), ("As the desktop", json!("desktop"))],
            &json!(match config.window_buttons {
                WindowButtons::All => "all",
                WindowButtons::Desktop => "desktop",
            }),
        ),
    ]
}

/// The General page's rows, in the order today's Settings shows them.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    // "AI features" shows the opposite of post_ai: checked while post_ai is false. A server started with --post-ai
    // keeps AI features off until it restarts: the switch shows them off, disabled, and says how to turn them on.
    let faults = context.faults;
    // The planted fault `ai-features-old-label` puts back the label the switch had before 2026-11-29.
    let label = if faults.ai_features_old_label() {
        concat!("Post", "-AI mode")
    } else {
        "AI features"
    };
    let post_ai = if context.post_ai_locked {
        Row::inverted_switch(
            "post_ai",
            label,
            "Restart the server without --post-ai to turn AI features on: run boltty-cli server restart.",
            false,
        )
        .locked()
    } else {
        // The switch shows AI features as the window has them: a file without post_ai has them on (the first-start
        // card unanswered or kept on, or Reset to default). On is the default, so the row has a reset only while they
        // are off, and its reset takes post_ai out of the file, which leaves ai_features_asked, so the card stays
        // answered. The planted fault `reset-keeps-off` writes post_ai true again.
        let reset = if faults.reset_keeps_off() {
            vec![("post_ai", Some(json!(true)))]
        } else {
            vec![("post_ai", None)]
        };
        let row = if faults.ai_features_inverted() {
            // The planted fault `ai-features-inverted`: the switch shows post_ai itself.
            Row::switch(
                "post_ai",
                label,
                "Agents, Ask and the help panel. Off gives a plain terminal with tabs and splits.",
                context.post_ai,
            )
        } else {
            Row::inverted_switch(
                "post_ai",
                label,
                "Agents, Ask and the help panel. Off gives a plain terminal with tabs and splits.",
                !context.post_ai,
            )
        };
        row.own_reset(context.post_ai, "on", reset)
    };
    // Layout first, as the mockup's General page has it (editor-plan 13.3).
    let mut rows = layout_rows(context);
    rows.extend([
        post_ai.in_group("Startup"),
    ]);
    // Restore layout lives on Sessions; the planted `restore-layout-in-general` keeps it here.
    if context.faults.is("restore-layout-in-general") {
        rows.push(super::sessions::restore_layout_row(config));
    }
    rows.extend([
        Row::segments(
            "new_window_panes",
            "New windows open with",
            "Applies to the next new window. A restored layout keeps its own panes.",
            &[("One pane", json!(1)), ("Two panes", json!(2))],
            &json!(config.new_window_panes),
        ),
    ]);
    // The planted fault `greeting-row-kept` keeps the retired start-up greeting's switch (its name is built from
    // parts so no source line spells it).
    if faults.greeting_row_kept() {
        rows.push(Row::switch(
            concat!("startup", "_animation"),
            concat!("Ro", "bot greeting"),
            concat!("The ro", "bot says hello when a window opens."),
            true,
        ));
    }
    rows.extend([
        Row::switch("animations", "Animations", "Motion in the window.", config.animations),
        // The planted fault `smooth-row-default-off` shows the row off while the file leaves the key out.
        Row::switch(
            "smooth_scrolling",
            "Smooth scrolling",
            "The wheel glides lists and the terminal's history. Needs Animations on.",
            config.smooth_scrolling && !context.faults.is("smooth-row-default-off"),
        ),
        Row::switch(
            "first_start_logo",
            "Logo at first start",
            "Shows Boltty's logo above the prompt in the first tab.",
            config.first_start_logo,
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
