//! Owner-only invalidation notices: no terminal bytes and no polling of the grid.
use super::*;

pub(super) struct WindowSignal { revision:Mutex<u64>, changed:Condvar }
impl WindowSignal {
    pub fn new()->Self{Self{revision:Mutex::new(0),changed:Condvar::new()}}
    pub fn notify(&self){
        let mut revision=self.revision.lock().unwrap();
        *revision=revision.wrapping_add(1);
        self.changed.notify_all();
    }
    pub fn wait(&self,after:u64,timeout:Duration)->u64{
        let revision=self.revision.lock().unwrap();
        let (revision,_)=self.changed.wait_timeout_while(revision,timeout,|revision|*revision==after).unwrap();
        *revision
    }
    /// The session-wide revision as it is now.
    pub fn current(&self)->u64{
        *self.revision.lock().unwrap()
    }
}

/// Waits until one tab's terminal generation differs from `after`, or until `timeout`.
///
/// Each pane of a window watches only its own tab, so output in one pane no longer wakes every other pane's
/// connection (which then asked the server for its unchanged screen). The session-wide signal still carries the
/// wake-ups; this only decides, inside the server, whether the change was this tab's. The revision is read before
/// the generation, so a change between the two ends the next wait at once and is never missed.
pub(super) fn wait_tab(signal:&WindowSignal,tab:&Tab,after:u64,timeout:Duration)->(u64,bool){
    let deadline=Instant::now()+timeout;
    loop{
        let seen=signal.current();
        // A closed tab answers at once, so the window fetches and learns it is gone.
        if tab.closed.load(Ordering::Acquire){return (after.wrapping_add(1),true);}
        let generation=tab.terminal.lock().unwrap().generation;
        if generation!=after{return (generation,true);}
        let left=deadline.saturating_duration_since(Instant::now());
        if left.is_zero(){return (after,false);}
        signal.wait(seen,left);
    }
}
