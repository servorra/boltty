//! Saving the masking policy's runtime secrets for a server update; see `crate::handover`.
//!
//! The environment's secrets are read again by the new build from the same environment (an `exec` keeps it); the
//! literals added while the server ran (the owner token, model keys) exist nowhere else and are carried. They go
//! only into the update's anonymous memory, never into a file.

use super::Policy;
use crate::handover::{Reader, Result, Writer, error};

impl Policy {
    pub(crate) fn save_extra(&self, w: &mut Writer) {
        let Policy { environment: _, invalid_environment: _, extra } = self;
        let extra = extra.lock().unwrap();
        w.seq(extra.iter(), |w, (label, value)| {
            w.str(label);
            w.str(value);
        });
    }

    /// Adds the saved literals to this policy (a new one, read from the same environment).
    pub(crate) fn restore_extra(&self, r: &mut Reader<'_>) -> Result<()> {
        let extra = r.seq(2, |r| Ok((r.string()?, r.string()?)))?;
        if extra.len() > 128 {
            return Err(error("too many masking literals"));
        }
        *self.extra.lock().unwrap() = extra;
        Ok(())
    }
}
