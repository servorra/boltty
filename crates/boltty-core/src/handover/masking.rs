//! Saving the masking policy's runtime secrets for a server update; see `crate::handover`.
//!
//! The environment's secrets are read again by the new build from the same environment (an `exec` keeps it); the
//! literals added while the server ran (the owner token, model keys) exist nowhere else and are carried. They go
//! only into the update's anonymous memory, never into a file.

use super::{HELD_MARKER, Policy};
use crate::handover::{Reader, Result, Writer, error};

impl Policy {
    pub(crate) fn save_extra(&self, w: &mut Writer) {
        let Policy { environment: _, invalid_environment: _, extra, held } = self;
        let mut extra = extra.lock().unwrap().clone();
        // A server still waiting for the keyring says so with a literal of its own, which a build that does not know it
        // takes for one more text to hide. The planted `keyring-update-forgets` leaves it out.
        if held.lock().unwrap().is_some() && !crate::faults::planted("keyring-update-forgets") {
            extra.push((HELD_MARKER.into(), HELD_MARKER.into()));
        }
        w.seq(extra.iter(), |w, (label, value)| {
            w.str(label);
            w.str(value);
        });
    }

    /// Adds the saved literals to this policy (a new one, read from the same environment).
    pub(crate) fn restore_extra(&self, r: &mut Reader<'_>) -> Result<()> {
        let mut extra = r.seq(2, |r| Ok((r.string()?, r.string()?)))?;
        if extra.len() > 128 {
            return Err(error("too many masking literals"));
        }
        let carried = extra.len();
        extra.retain(|(label, _)| label != HELD_MARKER);
        if extra.len() != carried {
            self.hold();
        }
        *self.extra.lock().unwrap() = extra;
        Ok(())
    }
}
