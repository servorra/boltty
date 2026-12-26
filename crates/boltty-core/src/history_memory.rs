//! Keeps the memory of the panes' histories small: once a second it trims the lines that scrolled out of every pane, and
//! gives what that freed back to the system.

use super::Engine;
use std::time::{Duration, Instant};

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Freed rows after which the memory goes back at once: about 15 MB at 160 columns.
const GIVE_BACK_AT: usize = 5_000;
/// Fewer freed rows than this are not worth it: new lines use their memory again.
const GIVE_BACK_LEAST: usize = 500;

/// The server's looks at its panes' histories, made by its monitor thread.
pub struct HistoryMemory {
    engine: Engine,
    looked: Instant,
    /// Rows trimmed since memory last went back to the system.
    freed: usize,
}

impl HistoryMemory {
    pub fn new(engine: Engine) -> Self {
        HistoryMemory { engine, looked: Instant::now(), freed: 0 }
    }

    /// Looks at every pane when a second has passed since the last time. A pane whose terminal is in use is left for the
    /// next look.
    pub fn look(&mut self) {
        if self.looked.elapsed() < LOOK_EVERY {
            return;
        }
        self.looked = Instant::now();
        let tabs: Vec<_> = {
            let state = self.engine.0.0.lock().unwrap();
            state.tabs.values().chain(state.sides.values()).cloned().collect()
        };
        let trimmed: usize =
            tabs.iter().filter_map(|tab| Some(tab.terminal.try_lock().ok()?.trim_history())).sum();
        self.freed += trimmed;
        // Giving memory back walks the whole heap, so it waits until there is much of it or the panes are quiet.
        if self.freed >= GIVE_BACK_AT || (trimmed == 0 && self.freed >= GIVE_BACK_LEAST) {
            self.freed = 0;
            // The planted `freed-memory-kept` leaves it with the allocator.
            if !crate::faults::planted("freed-memory-kept") {
                crate::platform::give_back_freed_memory();
            }
        }
    }
}
