//! Following Omarchy's current theme (designs/omarchy-theme.md): the window looks at colors.toml on every settings
//! poll and takes its colours when the file's bytes change. `omarchy theme set` removes the theme folder and moves a
//! new one in its place, so nothing here watches the file's inode or modification time, and while the file is gone
//! the colours last taken stay.
//!
//! The window follows Omarchy while the settings file says `theme = "omarchy"`, or while it chooses no colours at
//! all (none of [`omarchy::THEME_KEYS`]) and there is an Omarchy theme to follow.

use std::path::{Path, PathBuf};

use boltty_state::{
    config::{Config, ThemePreference},
    omarchy::{self, Found, Outcome, ReadRules, Rules},
    themes::Theme,
};

use crate::{
    control_record::Faults,
    theme_card::{Detail, Miniature},
};

/// What a look found, kept to tell whether the next one found anything new.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Seen {
    Missing,
    Unreadable,
    Bytes(Vec<u8>, bool),
    /// Only the length and modification time (the `omarchy-watches-mtime` fault).
    Stamp(usize, Option<std::time::SystemTime>, bool),
}

/// The Omarchy card in Settings > Appearance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// The window follows Omarchy now.
    pub checked: bool,
    /// The theme in miniature: its darker background as the strip, its accent, and red, green and blue dots.
    pub miniature: Miniature,
}

/// The window's view of Omarchy's current theme.
pub struct Follow {
    path: Option<PathBuf>,
    seen: Option<Seen>,
    /// colors.toml is there (a file, readable or not).
    present: bool,
    /// The colours last taken from it; kept while the file is gone.
    outcome: Option<Outcome>,
    looked: bool,
}

impl Follow {
    /// The first look, at `$HOME/.local/state/omarchy/current/theme/colors.toml`.
    pub fn start(faults: Faults) -> Self {
        let path = std::env::var_os("HOME").map(|home| omarchy::colors_path(Path::new(&home)));
        let mut follow = Follow {
            path,
            seen: None,
            present: false,
            outcome: None,
            looked: false,
        };
        follow.look(faults);
        follow
    }

    /// Looks at colors.toml again; true when what the window takes from it changed.
    pub fn look(&mut self, faults: Faults) -> bool {
        if self.looked && faults.is("omarchy-not-live") {
            return false;
        }
        self.looked = true;
        let Some(path) = self.path.clone() else {
            return false;
        };
        let found = omarchy::read(
            &path,
            ReadRules {
                no_size_limit: faults.is("omarchy-no-size-limit"),
                opens_special: faults.is("omarchy-opens-fifo"),
            },
        );
        if faults.is("omarchy-writes-state") && matches!(found, Found::Text { .. }) {
            let _ = std::fs::write(path.with_file_name("boltty-seen"), b"seen\n");
        }
        let seen = match &found {
            Found::Missing => Seen::Missing,
            Found::Unreadable => Seen::Unreadable,
            Found::Text { bytes, light_mode } if faults.is("omarchy-watches-mtime") => Seen::Stamp(
                bytes.len(),
                std::fs::metadata(&path)
                    .and_then(|meta| meta.modified())
                    .ok(),
                *light_mode,
            ),
            Found::Text { bytes, light_mode } => Seen::Bytes(bytes.clone(), *light_mode),
        };
        if self.seen.as_ref() == Some(&seen) {
            return false;
        }
        self.seen = Some(seen);
        match found {
            Found::Missing => {
                self.present = false;
                if faults.is("omarchy-gap-resets") {
                    self.outcome = None;
                }
            }
            Found::Unreadable => {
                self.present = true;
                self.outcome = Some(omarchy::no_colours());
            }
            Found::Text { bytes, light_mode } => {
                self.present = true;
                self.outcome = Some(omarchy::theme_of(&bytes, light_mode, rules(faults)));
            }
        }
        true
    }

    /// Whether the window follows Omarchy for `config`, whose set keys `is_set` names.
    pub fn in_use(&self, config: &Config, is_set: &dyn Fn(&str) -> bool, faults: Faults) -> bool {
        if config.theme == ThemePreference::Omarchy {
            return true;
        }
        if faults.is("omarchy-default-off") {
            return false;
        }
        let chosen = omarchy::THEME_KEYS.iter().any(|key| is_set(key))
            && !faults.is("omarchy-overrides-choice");
        !chosen
            && (self.present || self.outcome.is_some() || faults.is("omarchy-default-without-file"))
    }

    /// The theme to show while following: Omarchy's, or Graphite dark while there is none yet.
    pub fn theme(&self) -> Theme {
        self.outcome.as_ref().map_or_else(
            || omarchy::no_colours().theme,
            |outcome| outcome.theme.clone(),
        )
    }

    /// What the window's notice says about Omarchy's theme while it is followed.
    pub fn notice(&self, in_use: bool, faults: Faults) -> Option<String> {
        in_use
            .then(|| omarchy::notice(self.outcome.as_ref(), !faults.is("omarchy-bad-silent")))
            .flatten()
    }

    /// The card Settings shows, while colors.toml is there.
    pub fn card(&self, in_use: bool, faults: Faults) -> Option<Card> {
        if !self.present && !faults.is("omarchy-card-always") {
            return None;
        }
        let outcome = self.outcome.clone().unwrap_or_else(omarchy::no_colours);
        let theme = outcome.theme;
        Some(Card {
            checked: in_use,
            miniature: Miniature {
                strip: vec![outcome.dark_background],
                background: theme.colors.background,
                foreground: theme.colors.foreground,
                detail: Detail::Dots {
                    accent: theme.colors.primary,
                    dots: [theme.ansi[1], theme.ansi[2], theme.ansi[4]],
                },
            },
        })
    }
}

/// The theme rules with the planted fault's change, if one is planted.
fn rules(faults: Faults) -> Rules {
    Rules {
        no_cascade: faults.is("omarchy-no-cascade"),
        mode_ignored: faults.is("omarchy-mode-ignored"),
        surface_is_background: faults.is("omarchy-surface-is-background"),
        ansi_swapped: faults.is("omarchy-ansi-swapped"),
        cursor_is_foreground: faults.is("omarchy-cursor-is-foreground"),
        bad_takes_all: faults.is("omarchy-bad-takes-all"),
    }
}
