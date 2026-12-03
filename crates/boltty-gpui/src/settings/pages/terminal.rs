//! Terminal: the cursor, the clipboard and the terminal's colours.

use boltty_state::config::CursorBlink;
use serde_json::json;

use crate::settings::{PageContext, Row, program_names, whole_number};

/// The Terminal page's rows, in the order today's Settings shows them.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    // The config file spells the blink modes in lower case.
    let blink = match config.cursor_blink {
        CursorBlink::System => "system",
        CursorBlink::On => "on",
        CursorBlink::Off => "off",
    };
    let ctrl_r = config.history_ctrl_r.name();
    vec![
        Row::segments(
            "cursor_blink",
            "Cursor blink",
            "System follows the GNOME setting.",
            &[
                ("System", json!("system")),
                ("On", json!("on")),
                ("Off", json!("off")),
            ],
            &json!(blink),
        )
        .in_group("Cursor"),
        Row::field(
            "cursor_blink_time_ms",
            "Blink cycle",
            "One full blink, shown and hidden, in milliseconds.",
            config.cursor_blink_time_ms.to_string(),
            whole_number,
        ),
        Row::field(
            "cursor_blink_timeout_s",
            "Stop blinking after",
            "Seconds after the last key press.",
            config.cursor_blink_timeout_s.to_string(),
            whole_number,
        ),
        Row::switch(
            "osc52_write",
            "Clipboard writes",
            "Programs in the terminal may copy text (OSC 52).",
            config.osc52_write,
        )
        .in_group("Clipboard"),
        Row::switch(
            "osc52_read",
            "Clipboard reads",
            "Programs in the terminal may read what you copied.",
            config.osc52_read,
        ),
        Row::switch(
            "ask_before_closing",
            "Ask before closing",
            "Ask before a close that would end a running program, an agent or a draft.",
            config.ask_before_closing,
        )
        .in_group("Closing"),
        Row::field(
            "close_without_asking",
            "Close without asking",
            "Programs whose end loses nothing, separated by spaces: a pane running only these closes at once.",
            config.close_without_asking.join(" "),
            program_names,
        ),
        super::themes::scheme_row(context),
        Row::segments(
            "history_ctrl_r",
            "Ctrl+R",
            "What Ctrl+R does in the command input at a shell prompt.",
            &[
                ("Panel unless the shell binds it", json!("panel_unless_bound")),
                ("Always the panel", json!("panel")),
                ("Always the shell", json!("shell")),
            ],
            &json!(ctrl_r),
        )
        .in_group("History search"),
        Row::field(
            "worktree_folder",
            "Worktree folder",
            "Where a new worktree goes: {repository} is the repository's folder, {branch} the branch.",
            config.worktree_folder.clone(),
            folder_template,
        )
        .in_group("Worktrees"),
    ]
}

/// A Worktree folder value as typed: it must hold {branch}, so two worktrees never share a folder.
fn folder_template(text: &str) -> Result<serde_json::Value, String> {
    let text = text.trim();
    if text.is_empty() || !text.contains("{branch}") || text.chars().any(char::is_control) {
        return Err("A folder holding {branch}, such as {repository}.worktrees/{branch}".into());
    }
    Ok(json!(text))
}
