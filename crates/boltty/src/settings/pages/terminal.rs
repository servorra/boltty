//! Terminal: the cursor, the clipboard, closing, the terminal's colours, the command input at a shell prompt and
//! worktrees.

use boltty_state::{
    config::{CursorBlink, TerminalColors},
    terminal_schemes,
    themes::{Color, format_color},
};
use serde_json::{Value, json};

use crate::{
    palette::Palette,
    settings::{PageContext, Row, program_names, row_group, whole_number},
};

/// One of the terminal's own colours: where `terminal_colors` holds it and what the terminal draws for it.
struct TerminalColour {
    /// The setting's name inside the file, which also names the row's record group.
    key: &'static str,
    label: &'static str,
    description: &'static str,
    slot: fn(&mut TerminalColors) -> &mut Option<Color>,
    drawn: fn(&Palette) -> [u8; 3],
}

/// The terminal's colours that have a row each, in the order the rows show.
const TERMINAL_COLOURS: [TerminalColour; 4] = [
    TerminalColour {
        key: "terminal_colors.background",
        label: "Background",
        description: "Behind the terminal's text; the theme's until changed here.",
        slot: |colours| &mut colours.background,
        drawn: |palette| palette.background,
    },
    TerminalColour {
        key: "terminal_colors.foreground",
        label: "Foreground",
        description: "Text a program gives no colour of its own.",
        slot: |colours| &mut colours.foreground,
        drawn: |palette| palette.foreground,
    },
    TerminalColour {
        key: "terminal_colors.cursor",
        label: "Cursor",
        description: "The cursor; the theme's, or the text colour, until changed here.",
        slot: |colours| &mut colours.cursor,
        drawn: |palette| palette.cursor,
    },
    TerminalColour {
        key: "terminal_colors.selection",
        label: "Selection",
        description: "Behind selected cells.",
        slot: |colours| &mut colours.selection,
        drawn: |palette| palette.selection,
    },
];

/// The sixteen ANSI colours' keys and names, in the order of their numbers.
const ANSI_COLOURS: [(&str, &str); 16] = [
    ("terminal_colors.ansi.0", "Black"),
    ("terminal_colors.ansi.1", "Red"),
    ("terminal_colors.ansi.2", "Green"),
    ("terminal_colors.ansi.3", "Yellow"),
    ("terminal_colors.ansi.4", "Blue"),
    ("terminal_colors.ansi.5", "Magenta"),
    ("terminal_colors.ansi.6", "Cyan"),
    ("terminal_colors.ansi.7", "White"),
    ("terminal_colors.ansi.8", "Bright black"),
    ("terminal_colors.ansi.9", "Bright red"),
    ("terminal_colors.ansi.10", "Bright green"),
    ("terminal_colors.ansi.11", "Bright yellow"),
    ("terminal_colors.ansi.12", "Bright blue"),
    ("terminal_colors.ansi.13", "Bright magenta"),
    ("terminal_colors.ansi.14", "Bright cyan"),
    ("terminal_colors.ansi.15", "Bright white"),
];

/// What `terminal_colors` is written as: only the colours set, and no key at all once none is.
fn colours_written(colours: &TerminalColors) -> Option<Value> {
    (*colours != TerminalColors::default()).then(|| terminal_schemes::to_value(colours))
}

/// A field's text as an opaque colour, `#rrggbb` with or without its `#`.
fn opaque_colour(text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        Ok(json!(format!("#{}", digits.to_ascii_lowercase())))
    } else {
        Err(format!(
            "\u{201c}{trimmed}\u{201d} is not a colour like #405060"
        ))
    }
}

/// The planted fault `bad-colour-written`: text that is not a colour is taken as black.
fn colour_or_black(text: &str) -> Result<Value, String> {
    Ok(opaque_colour(text).unwrap_or_else(|_| json!(format_color([0, 0, 0, u8::MAX]))))
}

/// A row for each of the terminal's colours: a swatch and a hex field showing what the terminal draws, and Reset
/// while the file sets a colour other than the one an unset row would show.
fn colour_rows(context: &PageContext<'_>) -> Vec<Row> {
    let faults = context.faults;
    let theme = context.terminal_theme;
    let palette = Palette::from_config(context.config, theme);
    let parse = if faults.is("bad-colour-written") {
        colour_or_black
    } else {
        opaque_colour
    };
    TERMINAL_COLOURS
        .iter()
        .enumerate()
        .map(|(place, colour)| {
            let set = context.config.terminal_colors.clone();
            let mut without = context.config.clone();
            let was_set = (colour.slot)(&mut without.terminal_colors).take();
            let unset = (colour.drawn)(&Palette::from_config(&without, theme));
            let mut shown = (colour.drawn)(&palette);
            // The planted fault `selection-shows-blend` shows an unset selection as a blend of the text and the
            // background, which the terminal does not draw.
            if was_set.is_none()
                && colour.label == "Selection"
                && faults.is("selection-shows-blend")
            {
                let [r, g, b] = palette.background;
                let [fr, fg, fb] = palette.foreground;
                let [r, g, b, _] =
                    terminal_schemes::default_selection([r, g, b, 255], [fr, fg, fb, 255]);
                shown = [r, g, b];
            }
            let [r, g, b] = shown;
            let slot = colour.slot;
            let kept = set.clone();
            let dropped = faults.is("terminal-colour-not-written");
            let mut row = Row::field(
                colour.key,
                colour.label,
                colour.description,
                format_color([r, g, b, 255]),
                parse,
            )
            .record_group(row_group(colour.key))
            .swatch([r, g, b, 255])
            .writes(move |value| {
                if dropped {
                    return Vec::new();
                }
                let mut colours = kept.clone();
                *slot(&mut colours) = value
                    .as_str()
                    .and_then(|text| boltty_state::themes::parse_color(text).ok());
                vec![("terminal_colors", colours_written(&colours))]
            });
            if was_set.is_some_and(|[r, g, b, _]| [r, g, b] != unset) {
                let mut colours = set;
                *slot(&mut colours) = None;
                // The planted fault `reset-removes-all-colours` takes every terminal colour out.
                let value = if faults.is("reset-removes-all-colours") {
                    None
                } else {
                    colours_written(&colours)
                };
                row = row.reset(vec![("terminal_colors", value)]);
            }
            if place == 0 {
                row = row.in_group("Terminal colours");
            }
            row
        })
        .collect()
}

/// A row for each ANSI colour, in the shape of the other colour rows. The file holds the sixteen as one list, so a
/// change starts from the theme's sixteen where the list is not set, and a Reset that leaves the list equal to the
/// theme's takes it out.
fn ansi_rows(context: &PageContext<'_>) -> Vec<Row> {
    let theme = context.terminal_theme.ansi;
    let set = &context.config.terminal_colors;
    // The planted fault `ansi-write-zeroes-others` starts a new list from black, not from the theme's colours.
    let start = if context.faults.is("ansi-write-zeroes-others") {
        [[0, 0, 0, u8::MAX]; 16]
    } else {
        theme
    };
    let parse = if context.faults.is("bad-colour-written") {
        colour_or_black
    } else {
        opaque_colour
    };
    ANSI_COLOURS
        .iter()
        .enumerate()
        .map(|(index, &(key, label))| {
            let [r, g, b, _] = set.ansi.unwrap_or(theme)[index];
            let kept = set.clone();
            let mut row = Row::field(
                key,
                label,
                "One of the terminal's sixteen colours.",
                format_color([r, g, b, u8::MAX]),
                parse,
            )
            .record_group(row_group(key))
            .swatch([r, g, b, u8::MAX])
            .writes(move |value| {
                let mut colours = kept.clone();
                let colour = value
                    .as_str()
                    .and_then(|text| boltty_state::themes::parse_color(text).ok());
                if let Some(colour) = colour {
                    colours.ansi.get_or_insert(start)[index] = colour;
                }
                vec![("terminal_colors", colours_written(&colours))]
            });
            let [tr, tg, tb, _] = theme[index];
            if set.ansi.is_some() && [r, g, b] != [tr, tg, tb] {
                let mut colours = set.clone();
                colours.ansi = colours.ansi.map(|mut ansi| {
                    ansi[index] = theme[index];
                    ansi
                });
                if colours.ansi == Some(theme) {
                    colours.ansi = None;
                }
                row = row.reset(vec![("terminal_colors", colours_written(&colours))]);
            }
            row
        })
        .collect()
}

/// The config's Line editor programs as one line of text.
fn line_programs(text: &str) -> Result<Value, String> {
    Ok(json!(text.split_whitespace().collect::<Vec<_>>().join(" ")))
}

/// The planted fault `line-programs-bad-written`: names the config would refuse are dropped and the rest written.
fn line_programs_dropping_bad(text: &str) -> Result<Value, String> {
    let names: Vec<&str> = text
        .split_whitespace()
        .filter(|name| name.len() <= 15 && !name.contains('/'))
        .collect();
    Ok(json!(names.join(" ")))
}

/// Line editor programs: the field's text goes to the config as it is, which refuses what is not a program name; an
/// emptied field takes the key out.
fn line_programs_row(context: &PageContext<'_>) -> Row {
    // The planted fault `line-programs-empty-kept` writes an emptied field as an empty value.
    let empty_kept = context.faults.is("line-programs-empty-kept");
    let parse = if context.faults.is("line-programs-bad-written") {
        line_programs_dropping_bad
    } else {
        line_programs
    };
    Row::field(
        "line_input_programs",
        "Line editor programs",
        "Programs the command input also edits lines for, besides the ones Boltty knows. Names as ps shows them, \
         separated by spaces.",
        context.config.line_input_programs.join(" "),
        parse,
    )
    .writes(move |value| {
        let names = value.as_str().unwrap_or_default();
        let value = (empty_kept || !names.is_empty()).then(|| value.clone());
        vec![("line_input_programs", value)]
    })
}

/// The Terminal page's rows.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    // The config file spells the blink modes in lower case.
    let blink = match config.cursor_blink {
        CursorBlink::System => "system",
        CursorBlink::On => "on",
        CursorBlink::Off => "off",
    };
    let ctrl_r = config.history_ctrl_r.name();
    let mut rows = vec![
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
        Row::field(
            "scrollback_lines",
            "History lines",
            "Lines kept above the screen, 0 to 100000. New terminals take a change; open ones keep theirs.",
            config.sessions.scrollback_lines.to_string(),
            whole_number,
        )
        .within(0, 100_000)
        .in_group("History"),
        Row::switch(
            "window_copy_mode",
            "Keyboard copy mode",
            "Ctrl+Shift+X moves a cursor over a pane's output to select and copy. Off, the keys reach the program.",
            config.window_copy_mode,
        )
        .in_group("Copy mode"),
        Row::segments(
            "copy_keys",
            "Copy mode keys",
            "The keys copy mode takes here and in an attached terminal.",
            &[("vi", json!("vi")), ("emacs", json!("emacs"))],
            &json!(config.copy_keys.name()),
        ),
        Row::switch(
            "extended_keys",
            "Extended keys",
            "Programs that ask can tell Shift+Enter, Ctrl+Enter and Esc apart. New terminals take a change.",
            config.sessions.extended_keys,
        )
        .in_group("Keys"),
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
    ];
    rows.extend(colour_rows(context));
    rows.extend(ansi_rows(context));
    rows.extend([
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
        line_programs_row(context),
        Row::field(
            "worktree_folder",
            "Worktree folder",
            "Where a new worktree goes: {repository} is the repository's folder, {branch} the branch.",
            config.worktree_folder.clone(),
            folder_template,
        )
        .in_group("Worktrees"),
    ]);
    rows
}

/// A Worktree folder value as typed: it must hold {branch}, so two worktrees never share a folder.
fn folder_template(text: &str) -> Result<Value, String> {
    let text = text.trim();
    if text.is_empty() || !text.contains("{branch}") || text.chars().any(char::is_control) {
        return Err("A folder holding {branch}, such as {repository}.worktrees/{branch}".into());
    }
    Ok(json!(text))
}
