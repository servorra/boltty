//! The door that input goes through on its way to a pane, shut while an update of the server is being decided.
//!
//! From the moment the terminals are given up until the new build has them, no pane can take input. A request that
//! types waits at the door meanwhile. When the server is replaced, its connection closes with the request untouched, so
//! the client may send it again to the new build; when the update is called off, the door opens and the request goes on.
//! The door shuts only once every request that was let in has its answer, so a client never sends again what a pane has.

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

/// The longest a request waits at the door. Shorter than a client waits for an answer: one that gave up may send the
/// input again, which must not go through here as well.
const WAIT_MOST: Duration = Duration::from_secs(5);
/// The longest an update waits for the answers of the requests that were let in. They take well under a millisecond;
/// one that asks the user first does not hold the update up for longer than this.
const ANSWERS_MOST: Duration = Duration::from_millis(500);

struct Door {
    shut: bool,
    /// The requests that were let in and have no answer yet.
    inside: usize,
}

static DOOR: Mutex<Door> = Mutex::new(Door { shut: false, inside: 0 });
static MOVED: Condvar = Condvar::new();

/// A request that was let in; dropped once its answer is on its way.
pub struct Inside(());

impl Drop for Inside {
    fn drop(&mut self) {
        DOOR.lock().unwrap_or_else(PoisonError::into_inner).inside -= 1;
        MOVED.notify_all();
    }
}

/// Lets a request that types in, once no update is being decided. None when that takes too long: the input was not
/// sent.
pub fn enter() -> Option<Inside> {
    let door = DOOR.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut door, _) =
        MOVED.wait_timeout_while(door, WAIT_MOST, |door| door.shut).unwrap_or_else(PoisonError::into_inner);
    if door.shut {
        return None;
    }
    door.inside += 1;
    Some(Inside(()))
}

/// Shuts the door and waits for the answers of the requests inside. The planted fault `input-refused-in-update` leaves
/// it open, and `input-answer-cut` waits for no answer.
pub(crate) fn shut() {
    if crate::faults::planted("input-refused-in-update") {
        return;
    }
    let mut door = DOOR.lock().unwrap_or_else(PoisonError::into_inner);
    door.shut = true;
    if !crate::faults::input_answer_cut() {
        drop(MOVED.wait_timeout_while(door, ANSWERS_MOST, |door| door.inside > 0));
    }
}

/// Opens the door again: the terminals are back with their panes. The planted fault `input-door-stays-shut` forgets to.
pub(crate) fn open() {
    if !crate::faults::planted("input-door-stays-shut") {
        DOOR.lock().unwrap_or_else(PoisonError::into_inner).shut = false;
        MOVED.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, thread, time::Instant};

    #[test]
    fn an_update_waits_for_answers_and_input_waits_for_the_update() {
        let inside = enter().unwrap();
        let answering = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            drop(inside);
        });
        let asked = Instant::now();
        shut();
        assert!(asked.elapsed() >= Duration::from_millis(90));
        answering.join().unwrap();

        let (tell, told) = mpsc::channel();
        let typing = thread::spawn(move || tell.send(enter().is_some()).unwrap());
        assert!(told.recv_timeout(Duration::from_millis(100)).is_err());
        open();
        assert_eq!(told.recv_timeout(Duration::from_secs(1)), Ok(true));
        typing.join().unwrap();
    }
}
