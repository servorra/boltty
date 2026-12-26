//! Whether a key going down is a press of its own or the repeat of one that is held.
//!
//! X11 sends a release and a press for every repeat, and under load the two can reach the window apart, so a release by
//! itself proves nothing. One counts only once the window has heard nothing more of the key for a while
//! ([`KeyHold::settle`]); a press before that is still the held key's.

/// A key that is followed from its press to its release.
#[derive(Debug, Default)]
pub struct KeyHold {
    /// The key that went down and is not known to have come up.
    held: Option<String>,
    /// Counts the times it went down.
    downs: u64,
}

/// What was last known of a key when its release was heard, or when it went down: void once it goes down again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard(u64);

impl KeyHold {
    /// `key` went down; `repeat` is the platform's own word that it is held. True when this is no press of its own.
    pub fn down(&mut self, key: &str, repeat: bool) -> bool {
        let repeating = repeat || self.held.is_some();
        self.held = Some(key.to_lowercase());
        self.downs += 1;
        repeating
    }

    /// `key` came up. The release counts once it is given back to [`KeyHold::settle`] with nothing heard since; None
    /// for a key that is not the held one.
    pub fn up(&self, key: &str) -> Option<Heard> {
        (self.held.as_deref() == Some(key.to_lowercase().as_str())).then(|| self.heard())
    }

    /// What is known of the key now.
    pub fn heard(&self) -> Heard {
        Heard(self.downs)
    }

    /// Nothing was heard of the key for long enough after `heard`: unless it went down meanwhile, it is up.
    pub fn settle(&mut self, heard: Heard) {
        if heard == self.heard() {
            self.held = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeat_split_from_its_release_is_no_press() {
        let mut hold = KeyHold::default();
        assert!(!hold.down("w", false));
        for _ in 0..40 {
            let release = hold.up("w").unwrap();
            assert!(hold.down("w", false));
            // The wait after that release ends late, when the key is down again.
            hold.settle(release);
            assert!(hold.down("w", false));
        }
    }

    #[test]
    fn a_press_after_a_settled_release_is_a_new_one() {
        let mut hold = KeyHold::default();
        assert!(!hold.down("W", false));
        assert_eq!(hold.up("Shift"), None);
        let release = hold.up("w").unwrap();
        hold.settle(release);
        assert!(!hold.down("w", false));
        // The platform's own word is enough, also for a hold that began elsewhere.
        hold.settle(hold.heard());
        assert!(hold.down("w", true));
    }

    #[test]
    fn a_release_that_never_came_is_given_up() {
        let mut hold = KeyHold::default();
        hold.down("w", false);
        let pressed = hold.heard();
        hold.settle(pressed);
        assert!(!hold.down("w", false));
    }
}
