//! Editor: the code editor's settings (editor-plan.md 13.1, in its table's order), its language servers, and
//! spelling and sending in the compose editor (shown only with the fault compose-key-to-pane: this window has no
//! compose box yet). Every default and range comes from `config::DEFAULTS`.

use boltty_state::config::{Config, LineNumbers, NonUtf8Setting, Range, default_of};
use serde_json::json;

use crate::settings::{PageContext, Row, text, whole_number};

/// What the font and size rows show while they follow the terminal's.
pub const SAME_AS_TERMINAL: &str = "Same as terminal";

/// The Editor page's rows.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    let editor = &config.editor;
    let lsp = &config.lsp;
    let mut rows = vec![
        Row::menu(
            "editor_font_family",
            "Font",
            "The editor's font; by default the terminal's.",
            editor
                .font_family
                .clone()
                .unwrap_or_else(|| SAME_AS_TERMINAL.to_owned()),
        )
        .in_group("Text"),
        Row::stepper(
            "editor_font_size",
            "Size",
            "The editor's text size; by default the terminal's.",
            (editor.font_size.unwrap_or(config.font_size) * 100.0).round() / 100.0,
            number_range("editor_font_size"),
        ),
        Row::segments(
            "editor_soft_wrap",
            "Soft wrap",
            "Long lines wrap at the pane's edge instead of scrolling sideways.",
            &[("Off", json!(false)), ("On", json!(true))],
            &json!(editor.soft_wrap),
        ),
        Row::segments(
            "editor_line_numbers",
            "Line numbers",
            "Relative counts from the cursor's line.",
            &[
                ("On", json!("on")),
                ("Relative", json!("relative")),
                ("Off", json!("off")),
            ],
            &json!(match editor.line_numbers {
                LineNumbers::On => "on",
                LineNumbers::Relative => "relative",
                LineNumbers::Off => "off",
            }),
        ),
        Row::stepper(
            "editor_tab_size",
            "Tab size",
            "Columns per indentation step.",
            editor.tab_size as f32,
            number_range("editor_tab_size"),
        )
        // The stepper's number is stored whole, as the config takes it.
        .writes(|value| {
            vec![(
                "editor_tab_size",
                Some(json!(value.as_f64().unwrap_or(4.0).round() as u64)),
            )]
        })
        .in_group("Indentation"),
        Row::segments(
            "editor_insert_spaces",
            "Indent with",
            "What Tab and auto-indent put in.",
            &[("Spaces", json!(true)), ("Tabs", json!(false))],
            &json!(editor.insert_spaces),
        ),
        Row::switch(
            "editor_detect_indentation",
            "Detect from the file",
            "A file indented another way keeps its own indentation.",
            editor.detect_indentation,
        ),
        Row::switch(
            "editor_auto_close",
            "Close brackets and quotes",
            "Typing an opening bracket or quote adds its closing one.",
            editor.auto_close,
        )
        .in_group("Editing"),
        whole(
            "editor_undo_group_ms",
            "Undo groups typing within",
            "Letters typed this close together, in milliseconds, undo as one step.",
            editor.undo_group_ms,
        ),
        Row::switch(
            "editor_format_on_save",
            "Format on save",
            "The language server formats the file as it is saved.",
            editor.format_on_save,
        )
        .in_group("Saving"),
        whole(
            "editor_format_timeout_ms",
            "Formatting may take",
            "After this long, in milliseconds, the file is saved as it is.",
            editor.format_timeout_ms,
        ),
        Row::switch(
            "editor_trim_trailing_spaces",
            "Trim trailing spaces",
            "Spaces at the ends of lines go when the file is saved.",
            editor.trim_trailing_spaces,
        ),
        Row::switch(
            "editor_final_newline",
            "End with a newline",
            "A saved file ends with a line break.",
            editor.final_newline,
        ),
        Row::segments(
            "editor_non_utf8",
            "Files that are not UTF-8",
            "Such a file opens without saving, or does not open.",
            &[
                ("Open read-only", json!("read-only")),
                ("Don't open", json!("refuse")),
            ],
            &json!(match editor.non_utf8 {
                NonUtf8Setting::ReadOnly => "read-only",
                NonUtf8Setting::Refuse => "refuse",
            }),
        )
        .in_group("Files"),
        whole(
            "editor_syntax_limit_mib",
            "Colours and folding up to",
            "Larger files open without colours or folding, in MiB.",
            u64::from(editor.syntax_limit_mib),
        ),
        whole(
            "editor_long_line_bytes",
            "Colours on lines up to",
            "Longer lines are drawn without colours, in bytes.",
            u64::from(editor.long_line_bytes),
        ),
        whole(
            "lsp_restarts",
            "Restart a crashed server",
            "How many times a crashed language server starts again before it is left stopped.",
            u64::from(lsp.restarts),
        )
        .in_group("Language servers"),
        whole(
            "lsp_restart_minutes",
            "Restarts counted within",
            "The minutes over which the restarts are counted.",
            u64::from(lsp.restart_minutes),
        ),
        whole(
            "lsp_completion_delay_ms",
            "Completions after typing",
            "How long typing rests, in milliseconds, before completions are asked for.",
            lsp.completion_delay_ms,
        ),
        whole(
            "lsp_hover_delay_ms",
            "Hover after",
            "How long the pointer rests, in milliseconds, before a hover card shows.",
            lsp.hover_delay_ms,
        ),
        whole(
            "lsp_idle_stop_s",
            "Stop a server with no files",
            "A language server with no file open stops after this long, in seconds.",
            lsp.idle_stop_s,
        ),
    ];
    // One row per language, after the group's own settings.
    rows.extend(super::language_servers::rows(context));
    rows.push(
        Row::switch(
            "editor_git_marks",
            "Marks in the gutter",
            "Added, changed and removed lines against the last commit.",
            editor.git_marks,
        )
        .in_group("Git"),
    );
    // The compose settings drive only the old window's compose box; this window has none yet, so they are left out
    // here (its key does nothing, main_window.rs). The planted fault compose-key-to-pane shows them again.
    if crate::control_record::Faults::from_environment().compose_key_to_pane() {
        rows.extend(compose_rows(config));
    }
    rows
}

/// The compose box's settings, in the group "Compose".
fn compose_rows(config: &Config) -> [Row; 3] {
    [
        Row::field(
            "compose_dictionary",
            "Dictionary",
            "The spelling language of the compose editor.",
            config.compose_dictionary.clone(),
            text,
        )
        .in_group("Compose"),
        // The settings model rejects a folder that is not absolute, so the plain text parser is enough here.
        Row::field(
            "compose_dictionary_dir",
            "Dictionary folder",
            "Where the spelling dictionaries are.",
            config.compose_dictionary_dir.to_string_lossy().into_owned(),
            text,
        ),
        Row::switch(
            "compose_send_enter",
            "Enter after send",
            "Press Enter in the pane after a draft is sent.",
            config.compose_send_enter,
        ),
    ]
}

/// A whole-number field with its range from the table: typed text outside it is not stored.
fn whole(key: &'static str, label: &str, description: &str, value: u64) -> Row {
    let (least, most) = match default_of(key).map(|setting| setting.range) {
        Some(Range::Whole(least, most)) => (least, most),
        _ => (0, u64::MAX),
    };
    Row::field(
        key,
        label.to_owned(),
        format!("{description} From {least} to {most}."),
        value.to_string(),
        whole_number,
    )
    .within(least, most)
}

/// A stepper's range from the table.
fn number_range(key: &str) -> (f32, f32) {
    match default_of(key).map(|setting| setting.range) {
        Some(Range::Whole(least, most)) => (least as f32, most as f32),
        Some(Range::Number(least, most)) => (least as f32, most as f32),
        _ => (0.0, f32::MAX),
    }
}
