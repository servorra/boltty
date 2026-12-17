//! The theme rows, in one place so they can move as a whole when Settings is laid out anew: Follow the system, the
//! dark and light theme cards, the window's colour tokens with Reset, the theme file buttons and their sheet, and
//! the terminal's colour schemes.
//!
//! Choosing a theme card saves it for its appearance; outside Follow the system it also becomes the window's mode, as
//! in today's picker. A colour token's field writes an override into the file's `colors`, which Reset (or saving the
//! colours as a theme of one's own) takes out again.

use boltty_state::{
    config::{Config, Roundness, ThemePreference},
    terminal_schemes,
    themes::{Appearance, COLOR_TOKENS, format_color, parse_color},
};
use serde_json::{Map, Value, json};

use crate::{
    settings::{
        ButtonAction, Changes, ListItem, PageContext, Row, SCHEMES_GROUP, SheetKind,
        THEME_DARK_GROUP, THEME_LIGHT_GROUP, THEME_OMARCHY_GROUP, text,
    },
    theme_card::{Face, Mark},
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
    // While the window follows Omarchy, Follow the system shows Off, and Off keeps Omarchy's mode.
    let follow = config.theme == ThemePreference::System && context.omarchy_mode.is_none();
    let shown = context
        .omarchy_mode
        .unwrap_or_else(|| shown_appearance(config));
    // Off keeps the mode the window shows now: light stays light (the planted fault writes dark whatever it was).
    let off = if shown == Appearance::Light && !context.faults.follow_off_forces_dark() {
        "light"
    } else {
        "dark"
    };
    let mut rows: Vec<Row> = omarchy_card(context).into_iter().collect();
    rows.extend([
        // The options hold the file's own words: On is "system", Off the mode the window shows now.
        Row::segments(
            "theme",
            "Follow the system",
            "Use one theme in dark mode and another in light mode.",
            &[("On", json!("system")), ("Off", json!(off))],
            &json!(if follow { "system" } else { off }),
        ),
        theme_list(context, Appearance::Dark),
        theme_list(context, Appearance::Light),
    ]);
    let first = rows.remove(0);
    rows.insert(0, first.in_group("Theme"));
    rows.push(corner_row(context));
    rows.extend(color_rows(context));
    rows.extend(file_rows(context));
    rows
}

/// Corner roundness, after the Theme group: how round controls, menus, cards and dialogs are drawn. A file without
/// the key shows Default checked (the planted fault `corner-default-not-checked` shows none checked at Default).
fn corner_row(context: &PageContext<'_>) -> Row {
    let steps: Vec<(&'static str, serde_json::Value)> = Roundness::ALL
        .iter()
        .map(|step| (step.label(), json!(step.name())))
        .collect();
    let shown = if context.faults.is("corner-default-not-checked")
        && context.config.corner_roundness == Roundness::Default
    {
        serde_json::Value::Null
    } else {
        json!(context.config.corner_roundness.name())
    };
    Row::segments(
        "corner_roundness",
        "Corner roundness",
        "How round buttons, fields, menus, cards and dialogs are. Terminal text and lines stay as they are.",
        &steps,
        &shown,
    )
    .in_group("Corners")
}

/// The Omarchy card, first in the Theme group while Omarchy's colors.toml is there: ringed while the window follows
/// it (and no arrows preview another theme). Choosing it writes `theme = "omarchy"` and nothing else.
fn omarchy_card(context: &PageContext<'_>) -> Option<Row> {
    let card = context.omarchy?;
    let writes_dark = context.faults.is("omarchy-card-writes-theme-dark");
    let ringed = card.checked && context.highlight.is_none();
    let item = ListItem {
        label: "Omarchy".into(),
        value: json!("omarchy"),
        checked: card.checked,
        swatch: None,
        card: Some(Face {
            miniature: card.miniature.clone(),
            mark: if ringed { Mark::Chosen } else { Mark::None },
        }),
    };
    Some(
        Row::list(
            "",
            "Omarchy theme",
            "Follow the Omarchy theme, live.",
            THEME_OMARCHY_GROUP,
            vec![item],
        )
        .writes(move |_| {
            let mut changes: Changes = vec![("theme", Some(json!("omarchy")))];
            // The planted fault also writes a dark theme, as if the card were one of the dark list's.
            if writes_dark {
                changes.push(("theme_dark", Some(json!("graphite-dark"))));
            }
            changes
        }),
    )
}

/// One appearance's cards, the saved theme chosen (or, while the arrows preview, the one they reached). While the
/// window follows Omarchy, the saved theme keeps only a faint check.
fn theme_list(context: &PageContext<'_>, appearance: Appearance) -> Row {
    let config = context.config.clone();
    // A theme chosen while the window follows Omarchy leaves it: the mode is written too.
    let following = context.omarchy_mode.is_some();
    let (key, label, description, group, saved) = match appearance {
        Appearance::Dark => (
            "theme_dark",
            "Dark theme",
            "Used in dark mode. Arrows preview a theme; Enter keeps it, Escape goes back.",
            THEME_DARK_GROUP,
            &context.config.theme_dark,
        ),
        Appearance::Light => (
            "theme_light",
            "Light theme",
            "Used in light mode. Arrows preview a theme; Enter keeps it, Escape goes back.",
            THEME_LIGHT_GROUP,
            &context.config.theme_light,
        ),
    };
    let highlight = context
        .highlight
        .filter(|(shown, _)| *shown == appearance)
        .map(|(_, place)| place);
    // The planted fault keeps the ring on the saved themes while following.
    let ring_on_saved = context.faults.is("omarchy-ring-on-saved");
    let items = context
        .themes
        .list(appearance)
        .iter()
        .enumerate()
        .map(|(place, entry)| {
            let checked = highlight.map_or(entry.id == *saved, |highlighted| highlighted == place);
            let mark = if !checked {
                Mark::None
            } else if highlight.is_none() && following && !ring_on_saved {
                Mark::Saved
            } else {
                Mark::Chosen
            };
            ListItem {
                label: entry.name.clone().into(),
                value: json!(entry.id),
                checked,
                swatch: None,
                card: Some(Face {
                    miniature: entry.miniature.clone(),
                    mark,
                }),
            }
        })
        .collect();
    let row = Row::list(key, label, description, group, items).writes(move |id| {
        let mut changes = theme_choice(&config, appearance, id.as_str().unwrap_or_default());
        if following && !changes.iter().any(|(key, _)| *key == "theme") {
            changes.push(("theme", Some(json!(appearance.as_str()))));
        }
        changes
    });
    // Reset to default follows the saved theme: a preview changes nothing, and a button appearing above the cards
    // would move them. The planted fault counts the previewed theme as a change.
    if context.faults.is("reset-counts-preview") {
        row
    } else {
        row.stores(json!(saved))
    }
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
        .chain(retired_paint_row(context))
        .collect()
}

/// The planted fault `paint-row-kept`: a colour row for the retired paint colour (its name is built from parts so no
/// source line spells it), drawn in the accent colour.
fn retired_paint_row(context: &PageContext<'_>) -> Option<Row> {
    if !context.faults.paint_row_kept() {
        return None;
    }
    let colour = context.theme_colors.accent;
    Some(
        Row::field(
            "colors",
            token_label(concat!("ro", "bot_paint")),
            "A window colour; the theme's own until changed here.",
            format_color(colour),
            hex_colour,
        )
        .swatch(colour),
    )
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

/// The start of an imported scheme's value in the Colour scheme list, before its file's name.
const IMPORTED_PREFIX: &str = "imported:";

/// The terminal's colour scheme list, for the Terminal page: Follow the window theme, the schemes imported with
/// `boltty-cli import-colors`, then the built-in schemes.
pub fn scheme_row(context: &PageContext<'_>) -> Row {
    // The planted fault `scheme-colour-keeps-mark` marks a scheme by its ANSI colours alone.
    let by_ansi = context.faults.is("scheme-colour-keeps-mark");
    let set = &context.config.terminal_colors;
    let follow = *set == Default::default();
    let mut items = vec![ListItem {
        label: "Follow the window theme".into(),
        value: json!(FOLLOW_THEME),
        checked: follow,
        swatch: None,
        card: None,
    }];
    // The schemes `boltty-cli import-colors` kept come first, by name, then the built-in ones. An imported scheme's
    // value carries IMPORTED_PREFIX, so a file named like a built-in scheme's id is still its own entry. The planted
    // fault `imported-schemes-ignored` lists the built-in schemes alone.
    let imported: Vec<terminal_schemes::Scheme> = if context.faults.is("imported-schemes-ignored") {
        Vec::new()
    } else {
        context.imported_schemes.to_vec()
    };
    let checked = |scheme: &terminal_schemes::Scheme| {
        !follow && (scheme.colors == *set || by_ansi && scheme.colors.ansi == set.ansi)
    };
    items.extend(imported.iter().map(|scheme| ListItem {
        label: scheme.name.clone().into(),
        value: json!(format!("{IMPORTED_PREFIX}{}", scheme.id)),
        checked: checked(scheme),
        swatch: scheme.colors.background,
        card: None,
    }));
    items.extend(terminal_schemes::builtin().iter().map(|scheme| ListItem {
        label: scheme.name.clone().into(),
        value: json!(scheme.id),
        checked: checked(scheme),
        swatch: scheme.colors.background,
        card: None,
    }));
    Row::list(
        "terminal_colors",
        "Colour scheme",
        "The terminal's own colours, or the window theme's.",
        SCHEMES_GROUP,
        items,
    )
    .writes(move |id| {
        let id = id.as_str().unwrap_or_default();
        let scheme = match id.strip_prefix(IMPORTED_PREFIX) {
            Some(file) => imported.iter().find(|scheme| scheme.id == file),
            None => terminal_schemes::builtin()
                .iter()
                .find(|scheme| scheme.id == id && id != FOLLOW_THEME),
        };
        let colors = scheme.map(|scheme| terminal_schemes::to_value(&scheme.colors));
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
