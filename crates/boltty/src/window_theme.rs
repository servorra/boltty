//! The window's theme: which theme the settings file chooses (a built-in or one of the user's own, in the themes
//! folder beside the settings file), its colour tokens with the file's `colors` overrides laid over them, and the
//! lists Settings offers to choose from, in today's picker order.

use boltty_state::{
    config::{Config, ThemePreference},
    theme_store::{PickerEntry, ThemeStore},
    themes::{Appearance, COLOR_TOKENS, Theme},
};

use crate::control_record::Faults;
use crate::theme_card::{Detail, Miniature};

/// Display order of the built-in themes in the picker (the mockup's columns).
pub const PICKER_DARK:[&str;11]=["graphite-dark","neutral-dark","zinc-dark","ink","stone-dark","paper-dark","catppuccin-mocha","catppuccin-macchiato","catppuccin-frappe","ai-bedazzled","unicorn-vomit"];
pub const PICKER_LIGHT:[&str;7]=["graphite-light","neutral-light","zinc-light","stone-light","paper-light","catppuccin-latte","unicorn-tears"];

/// One theme Settings offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeEntry {
    /// A built-in's id, or `user:<file name>`.
    pub id: String,
    /// The name from the theme's own file, as the list shows it.
    pub name: String,
    /// The theme as its card shows it.
    pub miniature: Miniature,
}

/// The picture of a theme the picker offers: a gradient theme's strip shows its gradient.
fn miniature(entry: &PickerEntry) -> Miniature {
    let colours = &entry.swatches;
    Miniature {
        strip: entry
            .window_gradient
            .clone()
            .unwrap_or_else(|| vec![colours.sidebar]),
        background: colours.background,
        foreground: colours.foreground,
        detail: Detail::Agent(colours.agent),
    }
}

/// The themes Settings offers, dark and light: the built-ins in today's picker order, then the user's own, each
/// list holding only themes of its appearance.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeLists {
    pub dark: Vec<ThemeEntry>,
    pub light: Vec<ThemeEntry>,
}

impl ThemeLists {
    pub fn of(store: &ThemeStore) -> Self {
        let Ok(entries) = store.picker(None) else {
            return Self::default();
        };
        let ordered = |order: &[&str], appearance: Appearance| -> Vec<ThemeEntry> {
            order
                .iter()
                .filter_map(|id| entries.iter().find(|entry| entry.id == *id))
                .chain(
                    entries
                        .iter()
                        .filter(|entry| !entry.builtin && entry.appearance == appearance),
                )
                .map(|entry| ThemeEntry {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    miniature: miniature(entry),
                })
                .collect()
        };
        ThemeLists {
            dark: ordered(&PICKER_DARK, Appearance::Dark),
            light: ordered(&PICKER_LIGHT, Appearance::Light),
        }
    }

    /// The list of one appearance.
    pub fn list(&self, appearance: Appearance) -> &[ThemeEntry] {
        match appearance {
            Appearance::Dark => &self.dark,
            Appearance::Light => &self.light,
        }
    }
}

/// The user's themes: the themes folder beside the standard settings file, as today's window keeps them, else (with
/// no standard place) the one beside the settings file the window was started with. A folder that does not exist
/// yet holds no themes; Save as new theme and Import make it.
pub fn open_store(config_file: Option<&std::path::Path>) -> Result<ThemeStore, String> {
    ThemeStore::open_default().or_else(|standard| {
        let folder = config_file
            .and_then(std::path::Path::parent)
            .map(|folder| folder.join("themes"))
            .ok_or(standard)?;
        ThemeStore::open(folder)
    })
}

/// Whether the desktop asks for light colours (its color-scheme, which gpui reads from the desktop portal).
static DESKTOP_LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Takes the desktop's appearance for "system"; true when that changes what "system" shows. The planted
/// `system-theme-always-dark` keeps it dark, as before.
pub fn set_desktop_appearance(appearance: gpui::WindowAppearance, faults: Faults) -> bool {
    let light = matches!(appearance, gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight)
        && !faults.is("system-theme-always-dark");
    DESKTOP_LIGHT.swap(light, std::sync::atomic::Ordering::Relaxed) != light
}

/// The appearance the window shows for the file's `theme`: light for "light", dark for "dark", and for "system" the
/// desktop's own (see [`set_desktop_appearance`]).
pub fn shown_appearance(config: &Config) -> Appearance {
    let light = match config.theme {
        ThemePreference::Light => true,
        ThemePreference::System | ThemePreference::Omarchy => DESKTOP_LIGHT.load(std::sync::atomic::Ordering::Relaxed),
        _ => false,
    };
    if light { Appearance::Light } else { Appearance::Dark }
}

/// The id of the theme the file chooses for the appearance shown: its `theme_light` or `theme_dark` where it sets
/// one, else Graphite, the rulebook's default.
pub fn chosen_id(config: &Config, is_set: &dyn Fn(&str) -> bool) -> String {
    match shown_appearance(config) {
        Appearance::Light if is_set("theme_light") => config.theme_light.clone(),
        Appearance::Light => "graphite-light".to_owned(),
        Appearance::Dark if is_set("theme_dark") => config.theme_dark.clone(),
        Appearance::Dark => "graphite-dark".to_owned(),
    }
}

/// The window's theme: `preview` (a theme Settings shows while its row is highlighted, unsaved), else `omarchy`
/// (Omarchy's current theme, while the window follows it), else the file's choice, read from the store so the
/// user's own themes count; with the file's colour overrides laid over it. A theme that cannot be read falls back to
/// Graphite of the same appearance.
pub fn window_theme(
    config: &Config,
    is_set: &dyn Fn(&str) -> bool,
    store: &ThemeStore,
    preview: Option<&str>,
    omarchy: Option<&Theme>,
) -> Result<Theme, String> {
    let mut theme = match (preview, omarchy) {
        (None, Some(theme)) => theme.clone(),
        _ => {
            let id = preview.map_or_else(|| chosen_id(config, is_set), str::to_owned);
            store
                .get(&id)
                .or_else(|_| {
                    boltty_state::themes::builtin(boltty_state::themes::default_id(
                        shown_appearance(config),
                    ))
                })
                .map_err(|e| format!("loading the window theme: {e}"))?
        }
    };
    for (token, colour) in &config.colors {
        if COLOR_TOKENS.contains(&token.as_str()) {
            theme.colors.set(token, *colour)?;
        }
    }
    Ok(theme)
}

/// A colour token as Settings names it: `muted_foreground` is "Muted foreground".
pub fn token_label(token: &str) -> String {
    let words = token.replace('_', " ");
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().collect::<String>() + chars.as_str()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_store() -> ThemeStore {
        let empty = std::env::temp_dir().join("boltty-window-theme-test-no-such-folder");
        ThemeStore::open(&empty).expect("a missing folder is an empty store")
    }

    #[test]
    fn the_theme_follows_the_saved_preference() {
        let store = empty_store();
        let theme = |json: &str, set: bool| {
            let config = Config::window_from_json(json).expect("the config is valid");
            window_theme(&config, &|_| set, &store, None, None).expect("a built-in theme")
        };
        assert_eq!(theme("{}", false).name, "Graphite");
        let both = r#""theme_light":"zinc-light","theme_dark":"neutral-dark""#;
        assert_eq!(
            theme(&format!(r#"{{"theme":"light",{both}}}"#), true).name,
            "Zinc"
        );
        assert_eq!(
            theme(&format!(r#"{{"theme":"dark",{both}}}"#), true).name,
            "Neutral"
        );
        assert_eq!(
            theme(r#"{"theme":"system","theme_dark":"zinc-dark"}"#, true).name,
            "Zinc"
        );
        let light_default = theme(r#"{"theme":"light"}"#, false);
        assert_eq!(
            (light_default.name.as_str(), light_default.appearance),
            ("Graphite", Appearance::Light)
        );
    }

    #[test]
    fn a_preview_and_the_files_overrides_count() {
        let store = empty_store();
        let config = Config::window_from_json(
            r##"{"theme":"dark","theme_dark":"zinc-dark","colors":{"background":"#405060"}}"##,
        )
        .expect("the config is valid");
        let previewed = window_theme(&config, &|_| true, &store, Some("catppuccin-mocha"), None)
            .expect("a built-in theme");
        assert_eq!(previewed.name, "Catppuccin Mocha");
        assert_eq!(previewed.colors.background, [0x40, 0x50, 0x60, 0xff]);
    }

    #[test]
    fn tokens_read_as_words() {
        assert_eq!(token_label("background"), "Background");
        assert_eq!(token_label("muted_foreground"), "Muted foreground");
    }

    #[test]
    fn the_built_ins_list_in_todays_picker_order() {
        // An empty themes folder: the 18 built-ins alone, 11 dark and 7 light.
        let lists = ThemeLists::of(&empty_store());
        let ids = |list: &[ThemeEntry]| list.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(&lists.dark), PICKER_DARK);
        assert_eq!(ids(&lists.light), PICKER_LIGHT);
        assert_eq!(lists.dark[6].name, "Catppuccin Mocha");
    }
}
