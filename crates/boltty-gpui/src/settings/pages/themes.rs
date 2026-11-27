//! The theme rows, in one place so they can move as a whole when Settings is laid out anew: Follow the system, the
//! dark and light theme lists, the window's colour tokens with Reset, the theme file buttons and their sheet, and
//! the terminal's colour schemes.
//!
//! Choosing a theme row saves it for its appearance; outside Follow the system it also becomes the window's mode, as
//! in today's picker. A colour token's field writes an override into the file's `colors`, which Reset (or saving the
//! colours as a theme of one's own) takes out again.

use boltty_state::{
    config::{Config, ThemePreference},
    terminal_schemes,
    themes::{Appearance, COLOR_TOKENS, format_color, parse_color},
};
use serde_json::{Map, Value, json};

use crate::{
    settings::{
        ButtonAction, Changes, ListItem, PageContext, Row, SCHEMES_GROUP, SheetKind,
        THEME_DARK_GROUP, THEME_LIGHT_GROUP, text,
    },
    window_theme::{shown_appearance, token_label},
};

/// The value a scheme list's Follow the window theme row stores, standing for "no terminal colours".
const FOLLOW_THEME: &str = "";

/// What choosing theme `id` of `appearance` writes: the theme for that appearance, and outside Follow the system
/// the window's mode as well.
pub fn theme_choice(config: &Config, appearance: Appearance, id: &str) -> Changes {
    let slot = match appearance {
        Appearance::Dark => "theme_dark",
        Appearance::Light => "theme_light",
    };
    let mut changes: Changes = vec![(slot, Some(json!(id)))];
    if config.theme != ThemePreference::System {
        changes.push(("theme", Some(json!(appearance.as_str()))));
    }
    changes
}

/// The file's `colors` without `token`'s override, or nothing at all once no override is left.
pub fn colors_without(config: &Config, tokens: &[&str]) -> Option<Value> {
    let kept: Map<String, Value> = config
        .colors
        .iter()
        .filter(|(token, _)| !tokens.contains(&token.as_str()))
        .map(|(token, colour)| (token.clone(), json!(format_color(*colour))))
        .collect();
    (!kept.is_empty()).then_some(Value::Object(kept))
}

/// The Theme group's rows, for the Appearance page.
pub fn theme_rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    let follow = config.theme == ThemePreference::System;
    // Off keeps the mode the window shows now: light stays light (the planted fault writes dark whatever it was).
    let off = if shown_appearance(config) == Appearance::Light
        && !context.faults.follow_off_forces_dark()
    {
        "light"
    } else {
        "dark"
    };
    let mut rows = vec![
        Row::segments(
            "theme",
            "Follow the system",
            "Use one theme in dark mode and another in light mode.",
            &[("On", json!(true)), ("Off", json!(false))],
            &json!(follow),
        )
        .writes(move |on| {
            let theme = if on.as_bool() == Some(true) {
                "system"
            } else {
                off
            };
            vec![("theme", Some(json!(theme)))]
        })
        .in_group("Theme"),
        theme_list(context, Appearance::Dark),
        theme_list(context, Appearance::Light),
    ];
    rows.extend(color_rows(context));
    rows.extend(file_rows(context));
    rows
}

/// One appearance's list of themes, the saved one checked (or, while the arrows preview, the highlighted one).
fn theme_list(context: &PageContext<'_>, appearance: Appearance) -> Row {
    let config = context.config.clone();
    let (label, description, group, saved) = match appearance {
        Appearance::Dark => (
            "Dark theme",
            "Used in dark mode. Down and Up preview a theme; Enter keeps it, Escape goes back.",
            THEME_DARK_GROUP,
            &context.config.theme_dark,
        ),
        Appearance::Light => (
            "Light theme",
            "Used in light mode. Down and Up preview a theme; Enter keeps it, Escape goes back.",
            THEME_LIGHT_GROUP,
            &context.config.theme_light,
        ),
    };
    let highlight = context
        .highlight
        .filter(|(shown, _)| *shown == appearance)
        .map(|(_, place)| place);
    let items = context
        .themes
        .list(appearance)
        .iter()
        .enumerate()
        .map(|(place, entry)| ListItem {
            label: entry.name.clone().into(),
            value: json!(entry.id),
            checked: highlight.map_or(entry.id == *saved, |highlighted| highlighted == place),
            swatch: boltty_state::themes::builtin(&entry.id)
                .ok()
                .map(|theme| theme.colors.background),
        })
        .collect();
    Row::list(group, label, description, group, items)
        .writes(move |id| theme_choice(&config, appearance, id.as_str().unwrap_or_default()))
}

/// A row per window colour token: its swatch and hex field, and Reset while the file overrides it.
fn color_rows(context: &PageContext<'_>) -> Vec<Row> {
    COLOR_TOKENS
        .iter()
        .enumerate()
        .filter_map(|(place, &token)| {
            let colour = context.theme_colors.get(token)?;
            let config = context.config.clone();
            let mut row = Row::field(
                "colors",
                token_label(token),
                "A window colour; the theme's own until changed here.",
                format_color(colour),
                hex_colour,
            )
            .record_group(color_group(token))
            .swatch(colour)
            .writes(move |value| {
                let mut colors = match colors_without(&config, &[token]) {
                    Some(Value::Object(colors)) => colors,
                    _ => Map::new(),
                };
                colors.insert(token.to_owned(), value.clone());
                vec![("colors", Some(Value::Object(colors)))]
            });
            if context.config.colors.contains_key(token) {
                row = row.reset(vec![("colors", colors_without(context.config, &[token]))]);
            }
            if place == 0 {
                row = row.in_group("Window colours");
            }
            Some(row)
        })
        .collect()
}

/// The theme file buttons, and the open sheet's fields and its Apply.
fn file_rows(context: &PageContext<'_>) -> Vec<Row> {
    let mut rows = vec![
        Row::buttons(
            "Theme files",
            "Keep these colours as a theme of your own, or move a theme file in or out.",
            vec![
                (
                    "Save as new theme".into(),
                    ButtonAction::OpenSheet(SheetKind::SaveNew),
                ),
                ("Import".into(), ButtonAction::OpenSheet(SheetKind::Import)),
                ("Export".into(), ButtonAction::OpenSheet(SheetKind::Export)),
            ],
        )
        .in_group("Your own themes"),
    ];
    if let Some(sheet) = context.sheet {
        for (place, label) in sheet.kind.fields().iter().enumerate() {
            let description = match *label {
                "Name" => "The name the theme lists show.",
                "File name" => {
                    "Letters, digits, - and _; the file is this name with .json, in the themes folder."
                }
                "Source file" => "The theme file to copy in.",
                _ => "A new file; an existing one is never replaced.",
            };
            rows.push(
                Row::field("", *label, description, sheet.values[place].clone(), text)
                    .sheet_field(place),
            );
        }
        rows.push(Row::buttons(
            "",
            "",
            vec![
                ("Apply".into(), ButtonAction::Apply),
                ("Cancel".into(), ButtonAction::Cancel),
            ],
        ));
    }
    rows
}

/// The terminal's colour scheme list, for the Terminal page: Follow the window theme, then the built-in schemes.
pub fn scheme_row(context: &PageContext<'_>) -> Row {
    let set = &context.config.terminal_colors;
    let follow = *set == Default::default();
    let mut items = vec![ListItem {
        label: "Follow the window theme".into(),
        value: json!(FOLLOW_THEME),
        checked: follow,
        swatch: None,
    }];
    items.extend(terminal_schemes::builtin().iter().map(|scheme| ListItem {
        label: scheme.name.clone().into(),
        value: json!(scheme.id),
        checked: !follow && scheme.colors == *set,
        swatch: scheme.colors.background,
    }));
    Row::list(
        "terminal_colors",
        "Colour scheme",
        "The terminal's own colours, or the window theme's.",
        SCHEMES_GROUP,
        items,
    )
    .writes(|id| {
        let id = id.as_str().unwrap_or_default();
        let colors = terminal_schemes::builtin()
            .iter()
            .find(|scheme| scheme.id == id && id != FOLLOW_THEME)
            .map(|scheme| terminal_schemes::to_value(&scheme.colors));
        vec![("terminal_colors", colors)]
    })
    .in_group("Colours")
}

/// A field's text as a colour, `#rrggbb` with or without its `#`.
fn hex_colour(text: &str) -> Result<Value, String> {
    let trimmed = text.trim();
    let hex = if trimmed.starts_with('#') {
        trimmed.to_owned()
    } else {
        format!("#{trimmed}")
    };
    parse_color(&hex)
        .map(|colour| json!(format_color(colour)))
        .map_err(|_| format!("\u{201c}{trimmed}\u{201d} is not a colour like #405060"))
}

/// The record's group of a colour token's controls, `color:<token>`; made once per token for the window's life.
fn color_group(token: &'static str) -> &'static str {
    thread_local! {
        static NAMES: std::cell::RefCell<std::collections::HashMap<&'static str, &'static str>> =
            std::cell::RefCell::default();
    }
    NAMES.with(|names| {
        *names
            .borrow_mut()
            .entry(token)
            .or_insert_with(|| Box::leak(format!("color:{token}").into_boxed_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_saves_the_mode_too_unless_the_system_decides() {
        let dark = Config::window_from_json(r#"{"theme":"dark"}"#).expect("valid");
        assert_eq!(
            theme_choice(&dark, Appearance::Light, "paper-light"),
            vec![
                ("theme_light", Some(json!("paper-light"))),
                ("theme", Some(json!("light"))),
            ]
        );
        let system = Config::window_from_json(r#"{"theme":"system"}"#).expect("valid");
        assert_eq!(
            theme_choice(&system, Appearance::Dark, "ink"),
            vec![("theme_dark", Some(json!("ink")))]
        );
    }

    #[test]
    fn colours_are_typed_as_hex() {
        assert_eq!(hex_colour("#405060"), Ok(json!("#405060")));
        assert_eq!(hex_colour(" 405060 "), Ok(json!("#405060")));
        assert!(hex_colour("blue").is_err());
    }
}
