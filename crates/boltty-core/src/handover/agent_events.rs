//! Saving the numbered agent events the window's cards read, for a server update; see `crate::handover`.

use super::{AgentEvents, KEPT};
use crate::handover::{Reader, Result, Writer, error, restore_json, save_json};

impl AgentEvents {
    pub(crate) fn save(&self, w: &mut Writer) {
        let AgentEvents { state, added: _ } = self;
        let state = state.lock().unwrap();
        let (next, items) = &*state;
        w.u64(*next);
        w.seq(items.iter(), save_json);
    }

    /// Puts the saved events into this (new, empty) store, so a window that read up to event N goes on after N.
    pub(crate) fn restore_into(&self, r: &mut Reader<'_>) -> Result<()> {
        let next = r.u64()?;
        let items = r.seq(8, restore_json)?;
        if items.len() > KEPT {
            return Err(error("too many agent events"));
        }
        *self.state.lock().unwrap() = (next, items.into());
        Ok(())
    }
}
