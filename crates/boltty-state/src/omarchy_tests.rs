//! The cascade and mapping against the values scripts/settings/omarchy_fixtures.py prints for its fixture themes.

use super::*;
use crate::themes::{format_color, parse_color};

/// omarchy_fixtures.py's fake-a, as its toml() writes it.
const FAKE_A: &str = r##"mode = "dark"
background = "#101820"
dark_background = "#0c1218"
darker_background = "#080c10"
lighter_background = "#1c2630"
foreground = "#d0d8e0"
dark_foreground = "#607080"
light_foreground = "#b0bcc8"
bright_foreground = "#f0f4f8"
accent = "#40c0e0"
selection = "#2a3c50"
muted = "#506070"
red = "#e06070"
green = "#60c080"
yellow = "#e0c060"
blue = "#6090e0"
magenta = "#b080e0"
cyan = "#50c0c0"
orange = "#e09050"
brown = "#806040"
bright_red = "#f08090"
bright_green = "#80e0a0"
bright_yellow = "#f0e080"
bright_blue = "#80b0f0"
bright_magenta = "#d0a0f0"
bright_cyan = "#70e0e0"
"##;

fn hex(colour: Color) -> String {
    format_color(colour)
}

fn token(outcome: &Outcome, name: &str) -> String {
    hex(outcome.theme.colors.get(name).expect("a token"))
}

#[test]
fn fake_a_maps_as_the_fixtures_print() {
    let outcome = theme_of(FAKE_A.as_bytes(), false, Rules::default());
    assert_eq!((outcome.bad.len(), outcome.no_colours), (0, false));
    assert_eq!(outcome.theme.appearance, Appearance::Dark);
    let want = [
        ("sidebar", "#1c2630"),
        ("background", "#101820"),
        ("card", "#1c2630"),
        ("muted", "#29323c"),
        ("foreground", "#d0d8e0"),
        ("muted_foreground", "#b0bcc8"),
        ("accent", "#29323c"),
        ("pressed", "#323b45"),
        ("border", "#d0d8e017"),
        ("input", "#d0d8e021"),
        ("ring", "#40c0e0"),
        ("primary", "#40c0e0"),
        ("primary_foreground", "#101820"),
        ("sidebar_accent", "#29323c"),
        ("ok", "#60c080"),
        ("err", "#e06070"),
        ("agent", "#e09050"),
        ("primary_pressed", "#3cb3d1"),
    ];
    for (name, colour) in want {
        assert_eq!(token(&outcome, name), colour, "{name}");
    }
    let ansi: Vec<String> = outcome.theme.ansi.iter().copied().map(hex).collect();
    assert_eq!(
        ansi.join(" "),
        "#101820 #e06070 #60c080 #e0c060 #6090e0 #b080e0 #50c0c0 #d0d8e0 \
         #506070 #f08090 #80e0a0 #f0e080 #80b0f0 #d0a0f0 #70e0e0 #f0f4f8"
    );
    assert_eq!(outcome.theme.selection.map(hex).as_deref(), Some("#2a3c50"));
    assert_eq!(outcome.theme.cursor.map(hex).as_deref(), Some("#f0f4f8"));
    assert_eq!(notice(Some(&outcome), true), None);
}

#[test]
fn a_theme_by_numbers_resolves_as_omarchy_does() {
    // omarchy_fixtures.py's fake-legacy: no mode, no semantic names, color0 and color7 unlike background and text.
    let numbers = [
        "#000000", "#c04048", "#48a060", "#c0a048", "#4870c0", "#a060c0", "#48a0a0", "#ffffff",
        "#585868", "#e06068", "#68c080", "#e0c068", "#6890e0", "#c080e0", "#68c0c0", "#f0f0f8",
    ];
    let mut text =
        "background = \"#1a1a20\"\nforeground = \"#c8c8d0\"\naccent = \"#4070d0\"\n".to_owned();
    for (place, colour) in numbers.iter().enumerate() {
        text.push_str(&format!("color{place} = \"{colour}\"\n"));
    }
    let outcome = theme_of(text.as_bytes(), false, Rules::default());
    assert_eq!(
        (outcome.bad.clone(), outcome.theme.appearance),
        (Vec::new(), Appearance::Dark)
    );
    assert_eq!(token(&outcome, "muted"), "#26262c");
    assert_eq!(token(&outcome, "agent"), "#c0a048");
    assert_eq!(hex(outcome.theme.ansi[0]), "#1a1a20");
    assert_eq!(hex(outcome.theme.ansi[8]), "#585868");
    assert_eq!(outcome.theme.selection.map(hex).as_deref(), Some("#585868"));
    assert_eq!(outcome.theme.cursor.map(hex).as_deref(), Some("#f0f0f8"));
}

#[test]
fn bad_keys_take_graphite_only_where_used() {
    // fake-bad: fake-a without accent and yellow, with a red that is no colour.
    let text: String = FAKE_A
        .lines()
        .filter(|line| !line.starts_with("accent ") && !line.starts_with("yellow "))
        .map(|line| {
            if line.starts_with("red ") {
                "red = \"tomato\"".to_owned()
            } else {
                line.to_owned()
            }
        })
        .map(|line| line + "\n")
        .collect();
    let outcome = theme_of(text.as_bytes(), false, Rules::default());
    assert_eq!(outcome.bad, ["red", "yellow"]);
    assert_eq!(token(&outcome, "err"), "#e97e7e");
    assert_eq!(hex(outcome.theme.ansi[1]), "#f0716a");
    assert_eq!(hex(outcome.theme.ansi[3]), "#e2b64f");
    assert_eq!(token(&outcome, "ring"), "#6090e0");
    assert_eq!(token(&outcome, "background"), "#101820");
    assert_eq!(
        notice(Some(&outcome), true).as_deref(),
        Some(
            "Omarchy theme: using Graphite for red, yellow (missing or not #rrggbb in colors.toml)"
        )
    );
    let all = theme_of(
        text.as_bytes(),
        false,
        Rules {
            bad_takes_all: true,
            ..Rules::default()
        },
    );
    assert_eq!(
        token(&all, "background"),
        hex(builtin("graphite-dark").unwrap().colors.background)
    );
}

#[test]
fn light_follows_the_mode_or_the_background() {
    let light = "background = \"#f4f0e8\"\nforeground = \"#403830\"\n";
    assert_eq!(
        theme_of(light.as_bytes(), false, Rules::default())
            .theme
            .appearance,
        Appearance::Light
    );
    let dark = "background = \"#101820\"\nforeground = \"#d0d8e0\"\n";
    assert_eq!(
        theme_of(dark.as_bytes(), true, Rules::default())
            .theme
            .appearance,
        Appearance::Light
    );
    assert_eq!(
        theme_of(dark.as_bytes(), false, Rules::default())
            .theme
            .appearance,
        Appearance::Dark
    );
}

#[test]
fn a_file_without_colours_is_graphite_with_its_notice() {
    for text in [&b""[..], b"\xff\xfe garbage = 12\n", b"red = \"tomato\"\n"] {
        let outcome = theme_of(text, false, Rules::default());
        assert!(outcome.no_colours);
        assert_eq!(
            outcome.theme.colors,
            builtin("graphite-dark").unwrap().colors
        );
        assert_eq!(
            notice(Some(&outcome), true).as_deref(),
            Some("Omarchy theme: colors.toml holds no colours, using Graphite")
        );
    }
    assert_eq!(
        notice(None, true).as_deref(),
        Some("Omarchy theme: no colors.toml, using Graphite")
    );
}

#[test]
fn only_a_small_regular_file_is_read() {
    let folder = std::env::temp_dir().join(format!("boltty-omarchy-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("colors.toml");
    assert_eq!(read(&file, ReadRules::default()), Found::Missing);
    std::fs::create_dir(&file).unwrap();
    assert_eq!(read(&file, ReadRules::default()), Found::Missing);
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, vec![b'#'; MAX_BYTES as usize + 1]).unwrap();
    assert_eq!(read(&file, ReadRules::default()), Found::Unreadable);
    std::fs::write(&file, FAKE_A).unwrap();
    assert_eq!(
        read(&file, ReadRules::default()),
        Found::Text {
            bytes: FAKE_A.as_bytes().to_vec(),
            light_mode: false
        }
    );
    std::fs::remove_file(&file).unwrap();
    let path = std::ffi::CString::new(file.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
    assert_eq!(read(&file, ReadRules::default()), Found::Unreadable);
    std::fs::remove_dir_all(&folder).unwrap();
    assert!(parse_color("#101820").is_ok());
}
