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

/// The longest a tab wait sleeps before it looks at the generation again: the tab's own signal covers output,
/// scrolling and resets; this catches any other change to the grid (a resize) without a signal of its own.
const RECHECK:Duration=Duration::from_millis(100);

/// Waits until one tab's terminal generation differs from `after`, or its shell has finished, or until `timeout`.
/// Returns the generation, whether it changed, and whether the shell the window started in the tab has finished.
///
/// Each pane of a window watches only its own tab and sleeps on that tab's own signal, so output in one pane wakes
/// neither the other panes' connections nor their waits in the server. The signal's revision is read before the
/// generation, so a change between the two ends the next wait at once and is never missed. The shell's end
/// notifies the same signal, so the window learns it from this wait instead of asking `finished_shells` (the
/// planted fault `exit-no-signal` never says it).
pub(super) fn wait_tab(tab:&Tab,after:u64,timeout:Duration)->(u64,bool,bool){
    let deadline=Instant::now()+timeout;
    let signal=if crate::faults::pane_wait_session_wide(){&tab.safety.window_signal}else{&*tab.pane_signal};
    let finished=||!crate::faults::exit_no_signal() && tab.shell_finished();
    loop{
        let seen=signal.current();
        // A closed tab answers at once, so the window fetches and learns it is gone.
        if tab.closed.load(Ordering::Acquire){return (after.wrapping_add(1),true,false);}
        let generation=tab.terminal.lock().unwrap().generation;
        if generation!=after{return (generation,true,finished());}
        if finished(){return (after,false,true);}
        let left=deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || tab.safety.stopping(){return (after,false,false);}
        signal.wait(seen,left.min(RECHECK));
    }
}
