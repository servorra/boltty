//! Saving the sessions' client state for a server update; see `crate::handover`.
//!
//! Only the sessions' handles are carried (`session_names = "title_and_handle"`): every other part of the client
//! state belongs to a connection (each client's view, its pane size requests, the attach order) and is built again
//! when the clients connect to the new build. The session settings are read again from the config at start.

use super::Clients;
use crate::handover::{Reader, Result, Writer};

impl Clients {
    pub(crate) fn save(&self, w: &mut Writer) {
        // The counts of clients come and gone are this process's own: the restore's looks start from zero.
        let Clients { views: _, connections: _, panes: _, order: _, handles, arrived: _, left: _ } = self;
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
}
