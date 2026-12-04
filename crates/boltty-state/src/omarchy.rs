//! Omarchy's current theme as a Boltty theme: the file `~/.local/state/omarchy/current/theme/colors.toml`, read only,
//! and the window tokens and terminal colours made of it.
//!
//! Omarchy resolves a key a theme leaves out from others (its `omarchy-theme-color`), so the same cascade runs here
//! first: a theme looks as it does in Omarchy's own terminals. A key that is present but not a colour, or that the
//! cascade cannot resolve, is bad: every token or terminal colour made from it takes Graphite's own value instead,
//! and the bad keys are named. The file is never written, and never opened unless it is a regular file of at most
//! [`MAX_BYTES`], so a FIFO or a device put there cannot block the window.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read as _,
    os::unix::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
};

use crate::themes::{Appearance, COLOR_TOKENS, Color, Theme, builtin, default_id};

/// The largest colors.toml read; a larger one holds no colours.
pub const MAX_BYTES: u64 = 64 * 1024;

/// The keys of the settings file that choose the window's colours: while it sets none of them and colors.toml exists,
/// the window follows Omarchy.
pub const THEME_KEYS: &[&str] = &[
    "theme",
    "theme_dark",
    "theme_light",
    "terminal_colors",
    "colors",
];

/// Where Omarchy keeps the current theme's colours, under `home`, as its own scripts spell it (not XDG_STATE_HOME).
pub fn colors_path(home: &Path) -> PathBuf {
    home.join(".local/state/omarchy/current/theme/colors.toml")
}

/// What reading colors.toml found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// No file, or a folder in its place: the card is not offered.
    Missing,
    /// Something that is not a regular file of at most [`MAX_BYTES`] (a FIFO, a device, a larger file), or a file
    /// that could not be read: it holds no colours.
    Unreadable,
    /// The file's bytes, and whether a `light.mode` file lies beside it.
    Text { bytes: Vec<u8>, light_mode: bool },
}

/// How [`read`] is allowed to read: the planted faults let it open what it must not.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReadRules {
    /// Read a file of any size.
    pub no_size_limit: bool,
    /// Open a FIFO or device too, waiting for it as an ordinary read does.
    pub opens_special: bool,
}

/// Reads colors.toml at `path` without ever blocking: links are followed, only a regular file is opened, and it is
/// opened without waiting (a FIFO swapped in after the look would give no data rather than hold the window).
pub fn read(path: &Path, rules: ReadRules) -> Found {
    let Ok(metadata) = std::fs::metadata(path) else {
        return Found::Missing;
    };
    if metadata.is_dir() {
        return Found::Missing;
    }
    if !metadata.is_file() && !rules.opens_special {
        return Found::Unreadable;
    }
    if metadata.len() > MAX_BYTES && !rules.no_size_limit {
        return Found::Unreadable;
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    if !rules.opens_special {
        options.custom_flags(libc::O_NONBLOCK);
    }
    let Ok(file) = options.open(path) else {
        return Found::Unreadable;
    };
    // One byte past the limit is read, so a file that grew since the look is still seen to be too large.
    let limit = if rules.no_size_limit {
        u64::MAX
    } else {
        MAX_BYTES + 1
    };
    let mut bytes = Vec::new();
    if file.take(limit).read_to_end(&mut bytes).is_err()
        || (!rules.no_size_limit && bytes.len() as u64 > MAX_BYTES)
    {
        return Found::Unreadable;
    }
    let light_mode = path.with_file_name("light.mode").exists();
    Found::Text { bytes, light_mode }
}

/// The lines `key = "value"` of colors.toml; `#` starts a comment line, and a later key replaces an earlier one.
pub fn parse(text: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|rest| rest.strip_suffix('"'))
            .or_else(|| {
                value
                    .strip_prefix('\'')
                    .and_then(|rest| rest.strip_suffix('\''))
            })
            .unwrap_or(value);
        values.insert(key.trim().to_owned(), value.to_owned());
    }
    values
}

/// `#rrggbb`, either case, as an opaque colour.
fn colour(text: &str) -> Option<Color> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?, 255])
}

/// Omarchy's own mix, per channel: `floor((a * (100 - p) + b * p + 50) / 100)`.
pub fn mix(a: Color, b: Color, percent: u32) -> Color {
    let channel =
        |x: u8, y: u8| ((u32::from(x) * (100 - percent) + u32::from(y) * percent + 50) / 100) as u8;
    [
        channel(a[0], b[0]),
        channel(a[1], b[1]),
        channel(a[2], b[2]),
        255,
    ]
}

const BLACK: Color = [0, 0, 0, 255];
const WHITE: Color = [255, 255, 255, 255];

/// A colour resolved from the file, or the keys whose fault it is that it could not be.
type Resolved = Result<Color, BTreeSet<String>>;

/// How [`theme_of`] makes the theme: the planted faults change one rule each.
#[derive(Clone, Copy, Debug, Default)]
pub struct Rules {
    /// Only each key's own name counts: no cascade to other keys or mixes.
    pub no_cascade: bool,
    /// The theme is always dark.
    pub mode_ignored: bool,
    /// The raised surfaces take the background instead of the lighter or darker one.
    pub surface_is_background: bool,
    /// ANSI 2 and 3 (green and yellow) change places.
    pub ansi_swapped: bool,
    /// The cursor takes the foreground instead of the bright foreground.
    pub cursor_is_foreground: bool,
    /// One bad key makes the whole theme Graphite.
    pub bad_takes_all: bool,
}

/// What Boltty makes of colors.toml.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub theme: Theme,
    /// Omarchy's darker background, which its card's sidebar strip shows (the theme itself takes it for the
    /// surfaces only in light mode).
    pub dark_background: Color,
    /// The keys that are bad (present but not a colour, or with nothing to resolve them from), in alphabetical order.
    pub bad: Vec<String>,
    /// The file holds no usable colour at all: the theme is Graphite whole.
    pub no_colours: bool,
}

struct Keys<'a> {
    values: &'a BTreeMap<String, String>,
    cascade: bool,
}

impl Keys<'_> {
    /// The first of `names` the file has: its colour, or bad when it is no colour. None when it has none of them.
    fn first(&self, names: &[&str]) -> Option<Resolved> {
        let names = if self.cascade { names } else { &names[..1] };
        names.iter().find_map(|name| {
            self.values
                .get(*name)
                .map(|text| colour(text).ok_or_else(|| BTreeSet::from([(*name).to_owned()])))
        })
    }

    /// `names` in order, else `otherwise` (when the cascade runs), else `key` is bad for want of a source.
    fn resolve(
        &self,
        key: &str,
        names: &[&str],
        otherwise: impl FnOnce() -> Option<Resolved>,
    ) -> Resolved {
        self.first(names)
            .or_else(|| if self.cascade { otherwise() } else { None })
            .unwrap_or_else(|| Err(BTreeSet::from([key.to_owned()])))
    }
}

fn derived(from: &Resolved, change: impl FnOnce(Color) -> Color) -> Resolved {
    from.clone().map(change)
}

/// The theme Boltty makes of colors.toml's `text`; `light_mode` says a `light.mode` file lies beside it.
pub fn theme_of(text: &[u8], light_mode: bool, rules: Rules) -> Outcome {
    let values = parse(&String::from_utf8_lossy(text));
    let keys = Keys {
        values: &values,
        cascade: !rules.no_cascade,
    };
    let background = keys.resolve("background", &["background", "bg", "color0"], || None);
    let foreground = keys.resolve("foreground", &["foreground", "fg", "color7"], || None);
    let mode_word = |name: &str| match values
        .get(name)
        .map(|word| word.trim().to_ascii_lowercase())
    {
        Some(word) if word == "dark" => Some(Appearance::Dark),
        Some(word) if word == "light" => Some(Appearance::Light),
        _ => None,
    };
    let appearance = if rules.mode_ignored {
        Appearance::Dark
    } else {
        mode_word("mode")
            .or_else(|| keys.cascade.then(|| mode_word("theme_type")).flatten())
            .or_else(|| (keys.cascade && light_mode).then_some(Appearance::Light))
            .or_else(|| {
                let ground = background.as_ref().ok()?;
                let sum = u32::from(ground[0]) + u32::from(ground[1]) + u32::from(ground[2]);
                (keys.cascade && sum > 382).then_some(Appearance::Light)
            })
            .unwrap_or(Appearance::Dark)
    };
    let graphite = builtin(default_id(appearance)).expect("Graphite is built in");

    let dark_background = keys.resolve("dark_background", &["dark_background", "dark_bg"], || {
        Some(derived(&background, |ground| mix(ground, BLACK, 25)))
    });
    let lighter_background = keys.resolve(
        "lighter_background",
        &["lighter_background", "lighter_bg"],
        || Some(background.clone()),
    );
    let light_foreground = keys.resolve(
        "light_foreground",
        &["light_foreground", "light_fg"],
        || Some(foreground.clone()),
    );
    let bright_foreground = keys.resolve(
        "bright_foreground",
        &["bright_foreground", "bright_fg", "color15"],
        || Some(foreground.clone()),
    );
    let red = keys.resolve("red", &["red", "color1"], || None);
    let green = keys.resolve("green", &["green", "color2"], || None);
    let yellow = keys.resolve("yellow", &["yellow", "color3"], || None);
    let blue = keys.resolve("blue", &["blue", "color4"], || None);
    let magenta = keys.resolve("magenta", &["magenta", "color5", "purple"], || None);
    let cyan = keys.resolve("cyan", &["cyan", "color6"], || None);
    let bright = |key: &str, names: &[&str], plain: &Resolved| {
        keys.resolve(key, names, || Some(derived(plain, |c| mix(c, WHITE, 20))))
    };
    let bright_red = bright("bright_red", &["bright_red", "color9"], &red);
    let bright_green = bright("bright_green", &["bright_green", "color10"], &green);
    let bright_yellow = bright("bright_yellow", &["bright_yellow", "color11"], &yellow);
    let bright_blue = bright("bright_blue", &["bright_blue", "color12"], &blue);
    let bright_magenta = bright(
        "bright_magenta",
        &["bright_magenta", "color13", "bright_purple"],
        &magenta,
    );
    let bright_cyan = bright("bright_cyan", &["bright_cyan", "color14"], &cyan);
    let accent = keys.resolve("accent", &["accent", "color4"], || Some(blue.clone()));
    let dark_foreground = keys.resolve("dark_foreground", &["dark_foreground", "dark_fg"], || {
        Some(foreground.clone())
    });
    let muted = keys.resolve("muted", &["muted", "color8"], || {
        Some(dark_foreground.clone())
    });
    let selection = keys.resolve(
        "selection",
        &["selection", "selection_background", "color8"],
        || Some(background.clone()),
    );
    let orange = keys.resolve("orange", &["orange"], || Some(yellow.clone()));

    let surface = if rules.surface_is_background {
        background.clone()
    } else if appearance == Appearance::Dark {
        lighter_background.clone()
    } else {
        dark_background.clone()
    };
    let both = |a: &Resolved, b: &Resolved, join: fn(Color, Color) -> Color| -> Resolved {
        match (a, b) {
            (Ok(a), Ok(b)) => Ok(join(*a, *b)),
            (a, b) => Err(a
                .clone()
                .err()
                .unwrap_or_default()
                .into_iter()
                .chain(b.clone().err().unwrap_or_default())
                .collect()),
        }
    };
    let raised = both(&surface, &foreground, |s, f| mix(s, f, 7));
    let alpha = |a: u8| derived(&foreground, move |f| [f[0], f[1], f[2], a]);
    let agent = orange.clone();
    let tokens: Vec<(&str, Resolved)> = vec![
        ("sidebar", surface.clone()),
        ("background", background.clone()),
        ("card", surface.clone()),
        ("muted", raised.clone()),
        ("foreground", foreground.clone()),
        ("muted_foreground", light_foreground.clone()),
        ("accent", raised.clone()),
        ("pressed", both(&surface, &foreground, |s, f| mix(s, f, 12))),
        ("border", alpha(0x17)),
        ("input", alpha(0x21)),
        ("ring", accent.clone()),
        ("primary", accent.clone()),
        ("primary_foreground", background.clone()),
        ("sidebar_accent", raised),
        ("ok", green.clone()),
        ("err", red.clone()),
        ("agent", agent),
        (
            "primary_pressed",
            both(&accent, &background, |a, b| mix(a, b, 8)),
        ),
    ];
    let mut terminal = [
        background.clone(),
        red,
        green,
        yellow,
        blue,
        magenta,
        cyan,
        foreground.clone(),
        muted,
        bright_red,
        bright_green,
        bright_yellow,
        bright_blue,
        bright_magenta,
        bright_cyan,
        bright_foreground.clone(),
    ];
    if rules.ansi_swapped {
        terminal.swap(2, 3);
    }
    let cursor = if rules.cursor_is_foreground {
        foreground
    } else {
        bright_foreground
    };

    let mut bad = BTreeSet::new();
    let mut take = |resolved: &Resolved, fallback: Color| match resolved {
        Ok(colour) => *colour,
        Err(keys) => {
            bad.extend(keys.iter().cloned());
            fallback
        }
    };
    let mut theme = graphite.clone();
    theme.name = "Omarchy".into();
    theme.description = None;
    theme.window_gradient = None;
    theme.glow = false;
    for (token, resolved) in &tokens {
        if COLOR_TOKENS.contains(token) {
            let fallback = graphite.colors.get(token).expect("a Graphite token");
            theme
                .colors
                .set(token, take(resolved, fallback))
                .expect("a known token");
        }
    }
    for (slot, resolved) in terminal.iter().enumerate() {
        theme.ansi[slot] = take(resolved, graphite.ansi[slot]);
    }
    theme.selection = Some(take(
        &selection,
        graphite.selection.unwrap_or(graphite.colors.accent),
    ));
    theme.cursor = Some(take(
        &cursor,
        graphite.cursor.unwrap_or(graphite.colors.foreground),
    ));

    let usable = values.values().any(|text| colour(text).is_some());
    let no_colours = !usable;
    if no_colours || (rules.bad_takes_all && !bad.is_empty()) {
        let mut whole = graphite;
        whole.name = "Omarchy".into();
        return Outcome {
            dark_background: whole.colors.sidebar,
            theme: whole,
            bad: if no_colours {
                Vec::new()
            } else {
                bad.into_iter().collect()
            },
            no_colours,
        };
    }
    // A bad value is already named through the tokens made from it, so the card's own copy adds no key.
    let dark_background = dark_background.unwrap_or(theme.colors.sidebar);
    Outcome {
        theme,
        dark_background,
        bad: bad.into_iter().collect(),
        no_colours,
    }
}

/// What Boltty makes of a colors.toml that holds no colours (unreadable, too large, not a file): Graphite dark.
pub fn no_colours() -> Outcome {
    theme_of(b"", false, Rules::default())
}

/// The window's notice for `outcome`, or none when the theme is whole. `named` false leaves bad keys unnamed.
pub fn notice(outcome: Option<&Outcome>, named: bool) -> Option<String> {
    match outcome {
        None => Some("Omarchy theme: no colors.toml, using Graphite".to_owned()),
        Some(outcome) if outcome.no_colours => {
            Some("Omarchy theme: colors.toml holds no colours, using Graphite".to_owned())
        }
        Some(outcome) if !outcome.bad.is_empty() && named => Some(format!(
            "Omarchy theme: using Graphite for {} (missing or not #rrggbb in colors.toml)",
            outcome.bad.join(", ")
        )),
        Some(_) => None,
    }
}

#[cfg(test)]
#[path = "omarchy_tests.rs"]
mod tests;
