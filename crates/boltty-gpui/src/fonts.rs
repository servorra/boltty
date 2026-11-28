//! The terminal fonts Settings' font menu offers: the installed monospace text fonts, as fontconfig lists them, and
//! the two the window bundles, in alphabetical order regardless of case.
//!
//! fontconfig is asked for fonts whose spacing is monospace, that are not colour fonts, and whose characters cover
//! English: that leaves out emoji and symbol fonts without a list of names to keep up to date. Where fontconfig is
//! not installed, only the bundled fonts are offered.

use std::process::{Command, Stdio};

/// The fonts the window carries itself (assets/fonts), offered whether or not fontconfig knows them.
const BUNDLED: [&str; 2] = ["Geist Mono", "JetBrains Mono"];
/// fontconfig's pattern for monospace text fonts, and the one property printed per font.
const PATTERN: &str = ":spacing=mono:color=false:lang=en";

/// The font menu's families, sorted case-insensitively, each once.
pub fn monospace_families() -> Vec<String> {
    let listed = Command::new("fc-list")
        .args([PATTERN, "family"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    families(&listed)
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
        .chain(BUNDLED.iter().map(|family| (*family).to_owned()))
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
                "Geist Mono",
                "iA Writer Mono S",
                "JetBrains Mono",
                "Liberation Mono",
            ]
        );
    }

    #[test]
    fn without_fontconfig_the_bundled_fonts_remain() {
        assert_eq!(families(""), ["Geist Mono", "JetBrains Mono"]);
    }
}
