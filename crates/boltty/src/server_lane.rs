//! A connection of its own beside the window's, for a thread that waits on the server. When it is lost while the
//! window's own connection still works, the thread opens it again from that one instead of giving up.

use std::sync::{Arc, Mutex, PoisonError};

use boltty_api::Client;

#[derive(Clone)]
pub(crate) struct Lane {
    /// The window's connection, which new ones are opened from and named after.
    window: Client,
    /// The connection now in use; None once the lane has ended.
    now: Arc<Mutex<Option<Client>>>,
}

impl Lane {
    pub(crate) fn open(window: &Client) -> std::io::Result<Self> {
        let now = window.fork_owner()?;
        Ok(Self { window: window.clone(), now: Arc::new(Mutex::new(Some(now))) })
    }

    /// The connection to ask on; None once the lane has ended.
    pub(crate) fn client(&self) -> Option<Client> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Whether the window's own connection is closed: its reconnect then gives the pane new links, so this one has
    /// nothing left to do.
    pub(crate) fn window_lost(&self) -> bool {
        self.window.is_closed()
    }

    /// Replaces the connection with a new one. False when none could be opened, or the lane has ended.
    pub(crate) fn renew(&self) -> bool {
        let Ok(fresh) = self.window.fork_owner() else {
            return false;
        };
        let mut now = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        match now.as_mut() {
            Some(old) => {
                old.disconnect();
                *old = fresh;
                true
            }
            // It ended while the new connection opened.
            None => {
                fresh.disconnect();
                false
            }
        }
    }

    /// Closes the connection for good; a request waiting on it fails at once.
    pub(crate) fn end(&self) {
        if let Some(client) = self.now.lock().unwrap_or_else(PoisonError::into_inner).take() {
            client.disconnect();
        }
    }
}
