//! The bundled fonts and the terminal fonts Settings' font menu offers.
//!
//! The bundled fonts (assets/fonts, NOTICE) are compiled into the binary but given to gpui's text system only when
//! they are used: at start the interface font, the terminal and editor fonts the config names, JetBrains Mono (the
//! default terminal font, which the tab strips draw with too) and Nerd Fonts' symbols (the fallback after any
//! terminal font); any other bundled family when it is chosen ([`ensure`]). A parsed face costs memory, and most
//! windows never use the coding fonts. A fallback never loads one: the fallback list holds only loaded families.
//!
//! The menu offers the installed monospace text fonts, as fontconfig lists them, and the bundled ones, in
//! alphabetical order regardless of case. fontconfig is asked for fonts whose spacing is monospace, that are not
//! colour fonts, and whose characters cover English: that leaves out emoji and symbol fonts without a list of names
//! to keep up to date. Where fontconfig is not installed, only the bundled fonts are offered.

use std::{
    borrow::Cow,
    collections::BTreeSet,
    process::{Command, Stdio},
    sync::Mutex,
};

use gpui::App;

/// Each bundled family with its faces (SIL Open Font License 1.1 unless NOTICE says otherwise).
const FACES: &[(&str, &[&[u8]])] = &[
    (
        "Geist Mono",
        &[
            include_bytes!("../../../assets/fonts/GeistMono-Regular.ttf"),
            include_bytes!("../../../assets/fonts/GeistMono-Medium.ttf"),
            include_bytes!("../../../assets/fonts/GeistMono-SemiBold.ttf"),
        ],
    ),
    (
        "JetBrains Mono",
        &[
            include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"),
            include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf"),
            include_bytes!("../../../assets/fonts/JetBrainsMono-Italic.ttf"),
            include_bytes!("../../../assets/fonts/JetBrainsMono-BoldItalic.ttf"),
        ],
    ),
    (
        "Inter",
        &[
            include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
            include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
            include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
        ],
    ),
    // Nerd Fonts' symbols (assets/fonts/LICENSE-NerdFonts.txt, NOTICE), so icons draw with any terminal font.
    (
        "Symbols Nerd Font Mono",
        &[include_bytes!(
            "../../../assets/fonts/SymbolsNerdFontMono-Regular.ttf"
        )],
    ),
    // The coding fonts a user can pick in Settings > Appearance (NOTICE).
    (
        "Fira Code",
        &[
            include_bytes!("../../../assets/fonts/FiraCode-Regular.ttf"),
            include_bytes!("../../../assets/fonts/FiraCode-Bold.ttf"),
        ],
    ),
    (
        "Cascadia Code",
        &[
            include_bytes!("../../../assets/fonts/CascadiaCode-Regular.ttf"),
            include_bytes!("../../../assets/fonts/CascadiaCode-Bold.ttf"),
            include_bytes!("../../../assets/fonts/CascadiaCode-Italic.ttf"),
            include_bytes!("../../../assets/fonts/CascadiaCode-BoldItalic.ttf"),
        ],
    ),
    (
        "Monaspace Neon",
        &[
            include_bytes!("../../../assets/fonts/MonaspaceNeon-Regular.otf"),
            include_bytes!("../../../assets/fonts/MonaspaceNeon-Bold.otf"),
            include_bytes!("../../../assets/fonts/MonaspaceNeon-Italic.otf"),
            include_bytes!("../../../assets/fonts/MonaspaceNeon-BoldItalic.otf"),
        ],
    ),
    (
        "Maple Mono",
        &[
            include_bytes!("../../../assets/fonts/MapleMono-Regular.ttf"),
            include_bytes!("../../../assets/fonts/MapleMono-Bold.ttf"),
            include_bytes!("../../../assets/fonts/MapleMono-Italic.ttf"),
            include_bytes!("../../../assets/fonts/MapleMono-BoldItalic.ttf"),
        ],
    ),
    (
        "IBM Plex Mono",
        &[
            include_bytes!("../../../assets/fonts/IBMPlexMono-Regular.ttf"),
            include_bytes!("../../../assets/fonts/IBMPlexMono-Bold.ttf"),
            include_bytes!("../../../assets/fonts/IBMPlexMono-Italic.ttf"),
            include_bytes!("../../../assets/fonts/IBMPlexMono-BoldItalic.ttf"),
        ],
    ),
    (
        "Iosevka",
        &[
            include_bytes!("../../../assets/fonts/Iosevka-Regular.ttf"),
            include_bytes!("../../../assets/fonts/Iosevka-Bold.ttf"),
            include_bytes!("../../../assets/fonts/Iosevka-Italic.ttf"),
            include_bytes!("../../../assets/fonts/Iosevka-BoldItalic.ttf"),
        ],
    ),
];

/// The families loaded at start whatever the config says: Inter, the default interface font and the one to fall back
/// on; JetBrains Mono, the default terminal font and the tab strips' font; and the symbols fallback.
const ALWAYS: [&str; 3] = [
    crate::controls::DEFAULT_INTERFACE_FONT,
    "JetBrains Mono",
    crate::font_fallback::BUNDLED_SYMBOLS,
];

/// The bundled families given to the text system so far.
static LOADED: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

/// Loads, at start, [`ALWAYS`] and each bundled family among `families` (the interface, terminal and editor fonts the
/// config names; other names are ignored). The planted `load-all-fonts` loads every bundled family, as before.
pub fn load_start<'a>(families: impl IntoIterator<Item = &'a str>, cx: &App) -> Result<(), String> {
    if crate::control_record::Faults::from_environment().load_all_fonts() {
        return FACES.iter().try_for_each(|(family, _)| load(family, cx));
    }
    ALWAYS
        .into_iter()
        .chain(families)
        .try_for_each(|family| load(family, cx))
}

/// Loads the bundled family `family` names (any case) when it is not loaded yet: a family chosen in Settings. Not
/// a bundled family, or already loaded: nothing happens. The planted `lazy-font-not-loaded` loads nothing.
pub fn ensure(family: &str, cx: &App) {
    if crate::control_record::Faults::from_environment().lazy_font_not_loaded() {
        return;
    }
    if let Err(error) = load(family, cx) {
        eprintln!("boltty: {error}");
    }
}

/// The bundled families loaded so far, sorted, each once: the record's `fonts_loaded`.
pub fn loaded() -> Vec<&'static str> {
    LOADED
        .lock()
        .map(|set| set.iter().copied().collect())
        .unwrap_or_default()
}

fn load(family: &str, cx: &App) -> Result<(), String> {
    let Some((name, faces)) = FACES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(family.trim()))
    else {
        return Ok(());
    };
    // The planted `coding-font-dropped` leaves Maple Mono out of the bundle.
    if *name == "Maple Mono"
        && crate::control_record::Faults::from_environment().coding_font_dropped()
    {
        return Ok(());
    }
    let mut loaded = LOADED
        .lock()
        .map_err(|_| "the loaded-fonts list is poisoned".to_owned())?;
    if loaded.contains(name) {
        return Ok(());
    }
    cx.text_system()
        .add_fonts(faces.iter().map(|bytes| Cow::Borrowed(*bytes)).collect())
        .map_err(|e| format!("loading the bundled font {name}: {e}"))?;
    loaded.insert(name);
    Ok(())
}

/// The fonts the window carries itself (assets/fonts), offered whether or not fontconfig knows them.
const BUNDLED: [&str; 8] = [
    "Geist Mono",
    "JetBrains Mono",
    "Fira Code",
    "Cascadia Code",
    "Monaspace Neon",
    "Maple Mono",
    "IBM Plex Mono",
    "Iosevka",
];
/// fontconfig's pattern for monospace text fonts, and the one property printed per font.
const PATTERN: &str = ":spacing=mono:color=false:lang=en";

/// The font menu's families, sorted case-insensitively, each once.
pub fn monospace_families() -> Vec<String> {
    let mut command = Command::new("fc-list");
    command
        .args([PATTERN, "family"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    boltty_core::platform::restore_open_files(&mut command);
    let listed = command
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    families(&listed)
}

/// The bundled families, less Maple Mono under the planted `coding-font-dropped` (which leaves its faces out).
fn bundled() -> impl Iterator<Item = &'static str> {
    let dropped = crate::control_record::Faults::from_environment().coding_font_dropped();
    BUNDLED
        .into_iter()
        .filter(move |family| !(dropped && *family == "Maple Mono"))
}

/// The families in fc-list's output (one font per line, its family names separated by commas: the first is the
/// family's own name), with the bundled fonts, sorted and without repeats.
fn families(listed: &str) -> Vec<String> {
    let mut families: Vec<String> = listed
        .lines()
        .filter_map(|line| line.split(',').next())
        .map(str::trim)
        .filter(|family| !family.is_empty())
        .map(str::to_owned)
        .chain(bundled().map(|family| family.to_owned()))
        .collect();
    families.sort_by_key(|family| family.to_lowercase());
    families.dedup();
    families
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_family_once_by_its_first_name_in_order() {
        let listed = "Liberation Mono\nAdwaita Mono\niA Writer Mono S,iA Writer Mono S Regular\nLiberation Mono\n\n";
        assert_eq!(
            families(listed),
            [
                "Adwaita Mono",
                "Cascadia Code",
                "Fira Code",
                "Geist Mono",
                "iA Writer Mono S",
                "IBM Plex Mono",
                "Iosevka",
                "JetBrains Mono",
                "Liberation Mono",
                "Maple Mono",
                "Monaspace Neon",
            ]
        );
    }

    #[test]
    fn without_fontconfig_the_bundled_fonts_remain() {
        assert_eq!(
            families(""),
            [
                "Cascadia Code",
                "Fira Code",
                "Geist Mono",
                "IBM Plex Mono",
                "Iosevka",
                "JetBrains Mono",
                "Maple Mono",
                "Monaspace Neon",
            ]
        );
    }
}
