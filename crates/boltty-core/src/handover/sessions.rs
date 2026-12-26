//! Saving the sessions' client state for a server update; see `crate::handover`.
//!
//! Only the sessions' handles (`session_names = "title_and_handle"`) and values are carried: every other part of the client
//! state belongs to a connection (each client's view, its pane size requests, the attach order) and is built again
//! when the clients connect to the new build. The session settings are read again from the config at start.

use super::Clients;
use crate::handover::{Reader, Result, Writer};

impl Clients {
    pub(crate) fn save(&self, w: &mut Writer) {
        // The counts of clients come and gone are this process's own: the restore's looks start from zero.
        let Clients { views: _, connections: _, panes: _, order: _, handles, values: _, arrived: _, left: _ } = self;
        w.seq(handles.iter(), |w, (pane, handle)| {
            w.str(pane);
            w.str(handle);
        });
    }

    /// A new client state holding the saved handles.
    pub(crate) fn restore(r: &mut Reader<'_>) -> Result<Clients> {
        let handles = r.seq(2, |r| Ok((r.string()?, r.string()?)))?.into_iter().collect();
        Ok(Clients { handles, ..Clients::default() })
    }

    /// The sessions' values, which a state has from version 8 on, after the window groups.
    pub(crate) fn save_values(&self, w: &mut Writer) {
        let kept = self.values.iter().filter(|_| !crate::faults::value_lost_on_update());
        w.seq(kept.collect::<Vec<_>>().into_iter(), |w, (pane, values)| {
            w.str(pane);
            w.seq(values.iter(), |w, (key, value)| {
                w.str(key);
                w.str(value);
            });
        });
    }

    /// Reads what [`Self::save_values`] wrote.
    pub(crate) fn restore_values(&mut self, r: &mut Reader<'_>) -> Result<()> {
        let values = r.seq(2, |r| Ok((r.string()?, r.seq(2, |r| Ok((r.string()?, r.string()?)))?)))?;
        self.values = values.into_iter().map(|(pane, values)| (pane, values.into_iter().collect())).collect();
        Ok(())
    }
}
