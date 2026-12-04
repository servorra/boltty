//! M12 theme documents. Loading is strict and independent of window/GPU state.
//! The old look::Theme stays separate until the app adopts these semantic tokens.
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub type Color = [u8; 4];
pub const MAX_THEME_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Dark,
    Light,
}
impl Appearance {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

macro_rules! colors {
    ($($field:ident),+ $(,)?) => {
        pub const COLOR_TOKENS: &[&str] = &[$(stringify!($field)),+];
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct Colors { $(pub $field: Color),+ }
        impl Colors {
            pub fn get(&self, token: &str) -> Option<Color> {
                match token { $(stringify!($field) => Some(self.$field),)+ _ => None }
            }
            pub fn set(&mut self, token: &str, value: Color) -> Result<(), String> {
                match token {
                    $(stringify!($field) => self.$field = value,)+
                    _ => return Err("unknown theme color token".into()),
                }
                Ok(())
            }
            fn from_value(value: &Value) -> Result<Self, String> {
                let object = value.as_object().ok_or("theme colors must be an object")?;
                // A retired token is ignored (the planted fault `old-theme-rejected` refuses it again); any other
                // unknown token is an error (the planted fault `any-theme-colour-accepted` ignores it too).
                let refused = |key: &str| {
                    if is_retired_color(key) {
                        crate::faults::planted("old-theme-rejected")
                    } else {
                        !crate::faults::planted("any-theme-colour-accepted")
                    }
                };
                if object.keys().any(|key| !COLOR_TOKENS.contains(&key.as_str()) && refused(key)) {
                    return Err("unknown theme color token".into());
                }
                let get = |token: &str| -> Result<Color, String> {
                    let value = object.get(token)
                        .ok_or_else(|| format!("theme colors missing required token: {token}"))?;
                    parse_color(value.as_str().ok_or_else(|| format!("theme color {token} must be a string"))?)
                        .map_err(|_| format!("theme color {token} must be #rrggbb or #rrggbbaa"))
                };
                Ok(Self { $($field: get(stringify!($field))?),+ })
            }
            fn to_value(&self) -> Value {
                let mut object = Map::new();
                $(object.insert(stringify!($field).into(), json!(format_color(self.$field)));)+
                Value::Object(object)
            }
        }
    }
}
colors!(
    sidebar,
    background,
    card,
    muted,
    foreground,
    muted_foreground,
    accent,
    pressed,
    border,
    input,
    ring,
    primary,
    primary_foreground,
    sidebar_accent,
    ok,
    err,
    agent,
    primary_pressed
);

/// Colour tokens Boltty used to have. A theme or config file that still holds one loads as before, the colour is
/// ignored, and the window names it in the unknown-settings notice. Any other unknown token stays an error.
pub const RETIRED_COLOR_TOKENS: &[&str] = &["robot_paint"];

/// Whether `token` is a retired colour token ([`RETIRED_COLOR_TOKENS`]).
pub fn is_retired_color(token: &str) -> bool {
    RETIRED_COLOR_TOKENS.contains(&token)
}

/// The retired colour tokens a theme file's text holds, in file order; none for a file that does not parse.
pub fn retired_colors_in(source: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<Value>(source) else {
        return Vec::new();
    };
    value
        .get("colors")
        .and_then(Value::as_object)
        .map(|colors| colors.keys().filter(|key| is_retired_color(key)).cloned().collect())
        .unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub appearance: Appearance,
    pub colors: Colors,
    /// Standard ANSI order: black, red, green, yellow, blue, magenta, cyan, white;
    /// then their bright variants. Values are straight RGBA, like all tokens.
    pub ansi: [Color; 16],
    /// Two to eight straight-RGBA stops, spread evenly from top to bottom.
    pub window_gradient: Option<Vec<Color>>,
    pub glow: bool,
    pub description: Option<String>,
    /// The terminal's selection background. Optional: a theme without one selects with `accent`.
    pub selection: Option<Color>,
    /// The terminal's cursor. Optional: a theme without one draws the cursor in the foreground colour.
    pub cursor: Option<Color>,
}
impl Theme {
    pub fn from_json(source: &str) -> Result<Self, String> {
        if source.len() > MAX_THEME_BYTES {
            return Err("theme exceeds 64 KiB".into());
        }
        let value: Value = serde_json::from_str(source).map_err(|_| "theme must be valid JSON")?;
        let object = value.as_object().ok_or("theme must be an object")?;
        let allowed = [
            "name",
            "appearance",
            "colors",
            "ansi",
            "window_gradient",
            "glow",
            "description",
            "selection",
            "cursor",
        ];
        if object.keys().any(|key| !allowed.contains(&key.as_str())) {
            return Err("unknown theme field".into());
        }
        let required = |key: &str| {
            object
                .get(key)
                .ok_or_else(|| format!("theme missing required field: {key}"))
        };
        let name = required("name")?
            .as_str()
            .ok_or("theme name must be a string")?
            .to_owned();
        let appearance = match required("appearance")?.as_str() {
            Some("dark") => Appearance::Dark,
            Some("light") => Appearance::Light,
            _ => return Err("theme appearance must be dark or light".into()),
        };
        let colors = Colors::from_value(required("colors")?)?;
        let ansi = color_array::<16>(required("ansi")?, "theme ansi must contain 16 colors")?;
        let window_gradient = match required("window_gradient")? {
            Value::Null => None,
            value => {
                let stops = value
                    .as_array()
                    .filter(|stops| (2..=8).contains(&stops.len()))
                    .ok_or("theme window_gradient must be null or 2 to 8 colors")?;
                Some(
                    stops
                        .iter()
                        .map(|value| {
                            parse_color(
                                value
                                    .as_str()
                                    .ok_or("theme gradient stops must be colors")?,
                            )
                        })
                        .collect::<Result<_, String>>()?,
                )
            }
        };
        let glow = required("glow")?
            .as_bool()
            .ok_or("theme glow must be boolean")?;
        let description = match object.get("description") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(text.clone()),
            _ => return Err("theme description must be a string".into()),
        };
        let selection = match object.get("selection") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => {
                Some(parse_color(text).map_err(|_| "theme selection must be #rrggbb or #rrggbbaa")?)
            }
            _ => return Err("theme selection must be a color".into()),
        };
        let cursor = match object.get("cursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => {
                Some(parse_color(text).map_err(|_| "theme cursor must be #rrggbb or #rrggbbaa")?)
            }
            _ => return Err("theme cursor must be a color".into()),
        };
        let theme = Self {
            name,
            appearance,
            colors,
            ansi,
            window_gradient,
            glow,
            description,
            selection,
            cursor,
        };
        theme.validate()?;
        Ok(theme)
    }

    /// Canonical UTF-8 JSON, with one final newline. Editing a built-in produces
    /// an independent value; embedded documents are never changed.
    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        let mut value = json!({
            "name": self.name, "appearance": self.appearance.as_str(),
            "colors": self.colors.to_value(),
            "ansi": self.ansi.map(format_color),
            "window_gradient": self.window_gradient.as_ref().map(|colors| colors.iter().copied().map(format_color).collect::<Vec<_>>()),
            "glow": self.glow,
        });
        if let Some(description) = &self.description {
            value["description"] = json!(description);
        }
        if let Some(selection) = self.selection {
            value["selection"] = json!(format_color(selection));
        }
        if let Some(cursor) = self.cursor {
            value["cursor"] = json!(format_color(cursor));
        }
        let mut source = serde_json::to_string_pretty(&value).map_err(|_| "cannot encode theme")?;
        source.push('\n');
        if source.len() > MAX_THEME_BYTES {
            return Err("theme exceeds 64 KiB".into());
        }
        Ok(source)
    }

    /// Apply config overrides transactionally, leaving the original theme intact.
    pub fn with_overrides(&self, overrides: &BTreeMap<String, String>) -> Result<Self, String> {
        let mut theme = self.clone();
        for (token, value) in overrides {
            theme.colors.set(token, parse_color(value)?)?;
        }
        Ok(theme)
    }

    fn validate(&self) -> Result<(), String> {
        if self
            .window_gradient
            .as_ref()
            .is_some_and(|stops| !(2..=8).contains(&stops.len()))
        {
            return Err("theme window_gradient must be null or 2 to 8 colors".into());
        }
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || self.name.chars().any(char::is_control)
        {
            return Err("theme name must be 1 to 128 bytes without control characters".into());
        }
        if self
            .description
            .as_ref()
            .is_some_and(|s| s.len() > 1024 || s.chars().any(char::is_control))
        {
            return Err(
                "theme description must be at most 1024 bytes without control characters".into(),
            );
        }
        Ok(())
    }
}

/// Strict ASCII hex, straight alpha; six digits imply opaque alpha.
pub fn parse_color(text: &str) -> Result<Color, String> {
    let bytes = text.as_bytes();
    if !matches!(bytes.len(), 7 | 9)
        || bytes[0] != b'#'
        || !bytes[1..].iter().all(u8::is_ascii_hexdigit)
    {
        return Err("color must be #rrggbb or #rrggbbaa".into());
    }
    let mut color = [255; 4];
    for (index, pair) in bytes[1..].as_chunks::<2>().0.iter().enumerate() {
        let digit = |b: u8| {
            if b.is_ascii_digit() {
                b - b'0'
            } else {
                b.to_ascii_lowercase() - b'a' + 10
            }
        };
        color[index] = digit(pair[0]) * 16 + digit(pair[1]);
    }
    Ok(color)
}
pub fn format_color(color: Color) -> String {
    if color[3] == 255 {
        format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
    } else {
        format!(
            "#{:02x}{:02x}{:02x}{:02x}",
            color[0], color[1], color[2], color[3]
        )
    }
}
fn color_array<const N: usize>(value: &Value, message: &str) -> Result<[Color; N], String> {
    let values = value
        .as_array()
        .filter(|values| values.len() == N)
        .ok_or(message)?;
    let mut colors = [[0; 4]; N];
    for (color, value) in colors.iter_mut().zip(values) {
        *color = parse_color(value.as_str().ok_or(message)?).map_err(|_| message)?;
    }
    Ok(colors)
}

#[derive(Clone, Copy, Debug)]
pub struct Builtin {
    /// Stable picker/config identifier; never derive identifiers from labels.
    pub id: &'static str,
    pub name: &'static str,
    pub appearance: Appearance,
    source: &'static str,
}
impl Builtin {
    pub fn load(&self) -> Result<Theme, String> {
        Theme::from_json(self.source)
    }
}
pub const BUILTINS: &[Builtin] = &[
    Builtin {
        id: "stone-dark",
        name: "Stone",
        appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/stone-dark.json"),
    },
    Builtin {
        id: "stone-light",
        name: "Stone",
        appearance: Appearance::Light,
        source: include_str!("../../../assets/themes/stone-light.json"),
    },
    Builtin {
        id: "paper-dark", name: "Paper", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/paper-dark.json"),
    },
    Builtin {
        id: "paper-light", name: "Paper", appearance: Appearance::Light,
        source: include_str!("../../../assets/themes/paper-light.json"),
    },
    Builtin {
        id: "graphite-dark", name: "Graphite", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/graphite-dark.json"),
    },
    Builtin {
        id: "graphite-light", name: "Graphite", appearance: Appearance::Light,
        source: include_str!("../../../assets/themes/graphite-light.json"),
    },
    Builtin {
        id: "neutral-dark", name: "Neutral", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/neutral-dark.json"),
    },
    Builtin {
        id: "neutral-light", name: "Neutral", appearance: Appearance::Light,
        source: include_str!("../../../assets/themes/neutral-light.json"),
    },
    Builtin {
        id: "zinc-dark", name: "Zinc", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/zinc-dark.json"),
    },
    Builtin {
        id: "zinc-light", name: "Zinc", appearance: Appearance::Light,
        source: include_str!("../../../assets/themes/zinc-light.json"),
    },
    Builtin {
        id: "ink", name: "Ink", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/ink.json"),
    },
    Builtin {
        id: "catppuccin-latte", name: "Catppuccin Latte", appearance: Appearance::Light,
        source: include_str!("../../../assets/themes/catppuccin-latte.json"),
    },
    Builtin {
        id: "catppuccin-frappe", name: "Catppuccin Frappé", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/catppuccin-frappe.json"),
    },
    Builtin {
        id: "catppuccin-macchiato", name: "Catppuccin Macchiato", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/catppuccin-macchiato.json"),
    },
    Builtin {
        id: "catppuccin-mocha", name: "Catppuccin Mocha", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/catppuccin-mocha.json"),
    },
    Builtin {
        id: "ai-bedazzled", name: "AI Bedazzled", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/ai-bedazzled.json"),
    },
    Builtin {
        id: "unicorn-tears", name: "Unicorn Tears", appearance: Appearance::Light,
        source: include_str!("../../../assets/themes/unicorn-tears.json"),
    },
    Builtin {
        id: "unicorn-vomit", name: "Unicorn Vomit", appearance: Appearance::Dark,
        source: include_str!("../../../assets/themes/unicorn-vomit.json"),
    },
];
pub fn builtin(id: &str) -> Result<Theme, String> {
    BUILTINS
        .iter()
        .find(|theme| theme.id == id)
        .ok_or("unknown built-in theme")?
        .load()
}
pub fn default_id(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Dark => "graphite-dark",
        Appearance::Light => "graphite-light",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Theme documents are the real inputs. Catppuccin's expected colours come
    /// from the unmodified upstream palette, not from our theme generator.
    #[test]
    fn builtin_documents() {
        let expected_ids = [
            "stone-dark", "stone-light", "paper-dark", "paper-light",
            "graphite-dark", "graphite-light", "neutral-dark", "neutral-light",
            "zinc-dark", "zinc-light", "ink", "catppuccin-latte",
            "catppuccin-frappe", "catppuccin-macchiato", "catppuccin-mocha",
            "ai-bedazzled", "unicorn-tears", "unicorn-vomit",
        ];
        assert_eq!(BUILTINS.iter().map(|b| b.id).collect::<Vec<_>>(), expected_ids);
        for entry in BUILTINS {
            let theme = entry.load().unwrap();
            assert_eq!(theme.name, entry.name);
            assert_eq!(theme.appearance, entry.appearance);
            assert!(theme.ansi.iter().all(|color| color[3] == 255));
            assert_eq!(Theme::from_json(&theme.to_json().unwrap()).unwrap(), theme);
        }
        let palette: Value = serde_json::from_str(include_str!(
            "../../../assets/themes/upstream/catppuccin-palette.json"
        )).unwrap();
        assert_eq!(palette["version"], "1.8.0");
        let mapping = [
            ("sidebar", "crust"), ("background", "base"), ("card", "mantle"),
            ("muted", "surface0"), ("foreground", "text"),
            ("muted_foreground", "subtext1"), ("accent", "surface0"),
            ("pressed", "surface1"), ("border", "surface1"), ("input", "surface2"),
            ("ring", "overlay1"), ("primary", "text"), ("primary_foreground", "base"),
            ("sidebar_accent", "surface0"), ("ok", "green"), ("err", "red"),
            ("agent", "peach"), ("primary_pressed", "subtext1"),
        ];
        for flavour in ["latte", "frappe", "macchiato", "mocha"] {
            let mut theme = builtin(&format!("catppuccin-{flavour}")).unwrap();
            if std::env::var_os("BOLTTY_BUILTIN_FAULT").is_some() {
                theme.colors.agent = [0, 0, 0, 255];
            }
            let upstream = &palette[flavour];
            for (token, name) in mapping {
                assert_eq!(theme.colors.get(token).unwrap(),
                    parse_color(upstream["colors"][name]["hex"].as_str().unwrap()).unwrap(),
                    "{flavour} {token}");
            }
            for pair in upstream["ansiColors"].as_object().unwrap().values() {
                for variant in ["normal", "bright"] {
                    let color = &pair[variant];
                    assert_eq!(theme.ansi[color["code"].as_u64().unwrap() as usize],
                        parse_color(color["hex"].as_str().unwrap()).unwrap());
                }
            }
        }
        for (id, stops) in [
            ("ai-bedazzled", vec!["#4c1d95", "#1e3a8a"]),
            ("unicorn-tears", vec!["#fde2f3", "#e4dcff"]),
            ("unicorn-vomit", vec!["#7a0019", "#7a3000", "#524000", "#005522", "#002a7a", "#4a0088"]),
        ] {
            let theme = builtin(id).unwrap();
            assert!(theme.glow);
            assert_eq!(theme.window_gradient.unwrap(), stops.into_iter().map(|c| parse_color(c).unwrap()).collect::<Vec<_>>());
        }
        assert_eq!(builtin("unicorn-tears").unwrap().colors.foreground, [59, 42, 77, 255]);
        for entry in BUILTINS.iter().take(11) {
            let theme = entry.load().unwrap();
            assert!(!theme.glow);
            assert!(theme.window_gradient.is_none());
        }
        println!("PASS: 14 built-ins load, complete ANSI palettes round-trip, four Catppuccin palettes match upstream, three joke gradients match design");
    }

    // Literal expected channels are transcribed from the approved component
    // sheets, not produced by the loader or by a rendering result.
    #[test]
    fn stone_documents() {
        let mut source = BUILTINS[0].source.to_owned();
        if std::env::var_os("BOLTTY_THEME_FAULT").is_some() {
            source = source.replace("#0f0d0b", "#000000");
        }
        let dark = Theme::from_json(&source).unwrap();
        let light = builtin("stone-light").unwrap();
        let expected_dark = [
            [15, 13, 11, 255], // darker Stone, approved 2026-11-12
            [20, 18, 16, 255],
            [25, 23, 20, 255],
            [31, 28, 25, 255],
            [235, 230, 223, 255],
            [160, 151, 141, 255],
            [36, 32, 29, 255],
            [44, 40, 36, 255],
            [255, 240, 225, 20],
            [255, 240, 225, 31],
            [138, 129, 120, 255],
            [235, 230, 223, 255],
            [20, 18, 16, 255],
            [26, 24, 21, 255],
            [134, 190, 142, 255],
            [228, 132, 114, 255],
            [220, 164, 104, 255],
            [214, 208, 200, 255], // approved primary_pressed #d6d0c8
        ];
        let expected_light = [
            [243, 240, 235, 255],
            [251, 250, 248, 255],
            [255, 255, 255, 255],
            [243, 240, 235, 255],
            [42, 38, 34, 255],
            [107, 98, 89, 255], // Marc's approved Stone light contrast correction
            [239, 235, 229, 255],
            [230, 224, 216, 255],
            [231, 225, 217, 255],
            [221, 214, 204, 255],
            [163, 154, 143, 255],
            [42, 38, 34, 255],
            [251, 250, 248, 255],
            [233, 228, 220, 255],
            [69, 110, 77, 255],
            [161, 73, 56, 255],
            [140, 89, 37, 255],
            [61, 56, 50, 255], // approved primary_pressed #3d3832
        ];
        for (theme, expected) in [(&dark, expected_dark), (&light, expected_light)] {
            for (token, rgba) in COLOR_TOKENS.iter().zip(expected) {
                assert_eq!(theme.colors.get(token), Some(rgba), "{token}");
            }
            assert!(!theme.glow);
            assert_eq!(theme.window_gradient, None);
        }
        assert_eq!(dark.appearance, Appearance::Dark);
        assert_eq!(light.appearance, Appearance::Light);
        assert_eq!(parse_color("#1a181680").unwrap(), [26, 24, 22, 128]);
        let mut broken: Value = serde_json::from_str(BUILTINS[0].source).unwrap();
        broken["colors"].as_object_mut().unwrap().remove("ring");
        assert_eq!(
            Theme::from_json(&broken.to_string()).unwrap_err(),
            "theme colors missing required token: ring"
        );
        let mut gradient = serde_json::from_str::<Value>(BUILTINS[0].source).unwrap();
        gradient["window_gradient"] = json!([
            "#ff0000", "#ff8000", "#ffff00", "#00ff00", "#0000ff", "#8000ff"
        ]);
        let gradient = Theme::from_json(&gradient.to_string()).unwrap();
        assert_eq!(
            gradient.window_gradient,
            Some(vec![
                [255, 0, 0, 255],
                [255, 128, 0, 255],
                [255, 255, 0, 255],
                [0, 255, 0, 255],
                [0, 0, 255, 255],
                [128, 0, 255, 255],
            ])
        );
        println!(
            "PASS: Stone dark/light match all 18 tokens; missing ring refused; six gradient stops preserved"
        );
    }

    #[test]
    fn retired_colour_loads_and_others_are_refused() {
        // A theme saved before the colour was retired still loads, and only that one colour is let through.
        let mut old: Value = serde_json::from_str(BUILTINS[0].source).unwrap();
        old["colors"]["robot_paint"] = json!("#6b5236");
        let source = old.to_string();
        assert!(Theme::from_json(&source).is_ok());
        assert_eq!(retired_colors_in(&source), vec!["robot_paint".to_owned()]);
        let mut unknown: Value = serde_json::from_str(BUILTINS[0].source).unwrap();
        unknown["colors"]["paint_x"] = json!("#6b5236");
        assert_eq!(Theme::from_json(&unknown.to_string()).unwrap_err(), "unknown theme color token");
        assert!(retired_colors_in(BUILTINS[0].source).is_empty());
    }
}
