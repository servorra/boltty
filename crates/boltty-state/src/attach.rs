//! The settings of a terminal attached with `boltty-cli attach NAME` (docs/config.md, "Sessions"): its prefix, the
//! detach key used without one, what attaching to a session with splits shows, where the status line goes and which
//! keys follow the prefix. They are read by the attached terminal from the config file when it attaches.

/// A Ctrl chord an attached terminal reacts to: Ctrl with a letter, Space or `\`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    /// The byte the terminal sends for it: Ctrl+A is 01, Ctrl+Space 00, Ctrl+\ 1c.
    pub byte: u8,
}

impl Chord {
    /// The chord `text` names (`ctrl+space`, `ctrl+b`, `ctrl+\`, any case); None for anything else. Ctrl+I and Ctrl+M
    /// are refused: a terminal sends them as Tab and Enter, so they could never be told apart.
    pub fn parse(text: &str) -> Option<Self> {
        let lower = text.trim().to_ascii_lowercase();
        let key = lower.strip_prefix("ctrl+")?;
        let byte = match key {
            "space" => 0x00,
            "\\" => 0x1c,
            _ => {
                let mut chars = key.chars();
                let letter = chars.next().filter(|c| c.is_ascii_lowercase())?;
                if chars.next().is_some() || matches!(letter, 'i' | 'm') {
                    return None;
                }
                letter as u8 - b'a' + 1
            }
        };
        Some(Self { byte })
    }

    /// The chord as the config file and the screen write it: `Ctrl+Space`, `Ctrl+B`, `Ctrl+\`.
    pub fn label(self) -> String {
        match self.byte {
            0x00 => "Ctrl+Space".into(),
            0x1c => "Ctrl+\\".into(),
            byte => format!("Ctrl+{}", char::from(byte - 1 + b'A')),
        }
    }
}

/// What attaching to a session with splits shows first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitPane {
    /// The pane the session last had focused.
    #[default]
    Focused,
    /// The picker for that session's panes, and no pane until one is chosen.
    Picker,
}

/// Where the attached terminal's status line goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusLine {
    #[default]
    Top,
    Bottom,
}

/// The keys that follow the prefix.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrefixKeys {
    /// tmux's: the prefix again, `d`, `s`, `[`, and `o`, the arrows and `?`.
    #[default]
    Tmux,
    /// Only the prefix again, `d`, `s` and `[`.
    Minimal,
}

/// The attached terminal's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachSettings {
    /// The prefix; None for `none`, when only the detach key is Boltty's.
    pub prefix: Option<Chord>,
    /// The detach key, used only while the prefix is `none`.
    pub detach_key: Chord,
    pub split_pane: SplitPane,
    pub status_line: StatusLine,
    pub prefix_keys: PrefixKeys,
}

impl Default for AttachSettings {
    fn default() -> Self {
        Self {
            prefix: Some(Chord { byte: 0x00 }),
            detach_key: Chord { byte: 0x1c },
            split_pane: SplitPane::default(),
            status_line: StatusLine::default(),
            prefix_keys: PrefixKeys::default(),
        }
    }
}

/// The error a bad `attach_prefix` gets.
pub const PREFIX_ERROR: &str =
    "attach_prefix must be a Ctrl chord (ctrl+ with a letter, space or \\) or \"none\"; ctrl+i and ctrl+m are Tab and Enter";
/// The error a bad `attach_detach_key` gets.
pub const DETACH_KEY_ERROR: &str =
    "attach_detach_key must be a Ctrl chord (ctrl+ with a letter, space or \\); ctrl+i and ctrl+m are Tab and Enter";

impl AttachSettings {
    /// Reads `attach_*` key `key` from `value` into these settings; Ok(false) for a key that is not one of them.
    pub fn read(&mut self, key: &str, value: &serde_json::Value) -> Result<bool, String> {
        let text = value.as_str();
        match key {
            "attach_prefix" => {
                self.prefix = match text {
                    Some(t) if t.trim().eq_ignore_ascii_case("none") => None,
                    Some(t) => Some(Chord::parse(t).ok_or(PREFIX_ERROR)?),
                    None => return Err(PREFIX_ERROR.into()),
                };
            }
            "attach_detach_key" => {
                self.detach_key = text.and_then(Chord::parse).ok_or(DETACH_KEY_ERROR)?;
            }
            "attach_split_pane" => {
                self.split_pane = match text {
                    Some("focused") => SplitPane::Focused,
                    Some("picker") => SplitPane::Picker,
                    _ => return Err("attach_split_pane must be \"focused\" or \"picker\"".into()),
                };
            }
            "attach_status_line" => {
                self.status_line = match text {
                    Some("top") => StatusLine::Top,
                    Some("bottom") => StatusLine::Bottom,
                    _ => return Err("attach_status_line must be \"top\" or \"bottom\"".into()),
                };
            }
            "attach_prefix_keys" => {
                self.prefix_keys = match text {
                    Some("tmux") => PrefixKeys::Tmux,
                    Some("minimal") => PrefixKeys::Minimal,
                    _ => return Err("attach_prefix_keys must be \"tmux\" or \"minimal\"".into()),
                };
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_give_the_bytes_a_terminal_sends() {
        let byte = |text| Chord::parse(text).map(|c| c.byte);
        assert_eq!(byte("ctrl+space"), Some(0x00));
        assert_eq!(byte("Ctrl+B"), Some(0x02));
        assert_eq!(byte("ctrl+\\"), Some(0x1c));
        assert_eq!(byte("ctrl+q"), Some(0x11));
        assert_eq!(byte("ctrl+i"), None);
        assert_eq!(byte("ctrl+m"), None);
        assert_eq!(byte("alt+b"), None);
        assert_eq!(byte("ctrl+bb"), None);
        assert_eq!(Chord::parse("ctrl+b").map(Chord::label).as_deref(), Some("Ctrl+B"));
    }
}
