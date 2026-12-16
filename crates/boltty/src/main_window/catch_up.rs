//! The connection a key's catch-up reads the server's workspace on: a lane of its own, so the read never waits in the
//! window's main connection, and a short wait for its answer, so a key never waits on a server that does not answer.
//! Without an answer in time the key acts on the window's own copy of the workspace, and the window's follow lane
//! takes the change once the server answers.

use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

use boltty_api::Client;
use boltty_core::Workspace;

/// How long a key waits for the server's workspace. A live server answers in about a millisecond.
pub(super) const CATCH_UP_WAIT: Duration = Duration::from_millis(200);

/// The lane and what it is doing. `generation` counts the window's main connections, so a lane opened for an older one
/// is dropped when its open ends.
#[derive(Default)]
struct State {
    lane: Option<Client>,
    busy: bool,
    opening: bool,
    generation: u64,
}

/// The catch-up lane of one window.
#[derive(Clone, Default)]
pub(super) struct CatchUpLane(Arc<Mutex<State>>);

impl CatchUpLane {
    /// Opens the lane from `client` off the main thread, unless it is open or being opened.
    pub(super) fn prepare(&self, client: &Client) {
        let generation = {
            let mut state = self.0.lock().unwrap();
            if state.lane.is_some() || state.opening {
                return;
            }
            state.opening = true;
            state.generation
        };
        let client = client.clone();
        let shared = self.0.clone();
        let opened = thread::Builder::new()
            .name("catch-up-lane".into())
            .spawn(move || {
                let lane = client.fork_owner().ok();
                let mut state = shared.lock().unwrap();
                state.opening = false;
                if state.generation == generation {
                    state.lane = lane;
                }
            });
        if opened.is_err() {
            self.0.lock().unwrap().opening = false;
        }
    }

    /// The window now talks to another main connection: the lane of the old one is let go.
    pub(super) fn reset(&self) {
        let mut state = self.0.lock().unwrap();
        state.generation += 1;
        state.lane = None;
        state.busy = false;
    }

    /// The server's workspace if the lane brings it within `wait`; None when the lane is not open yet, still waits on
    /// an earlier read, or the server does not answer in time. A lane whose read fails is closed and opened again.
    pub(super) fn read(&self, client: &Client, wait: Duration) -> Option<Workspace> {
        let (lane, generation) = {
            let mut state = self.0.lock().unwrap();
            match state.lane.clone() {
                Some(lane) if !state.busy => {
                    state.busy = true;
                    (lane, state.generation)
                }
                Some(_) => return None,
                None => {
                    drop(state);
                    self.prepare(client);
                    return None;
                }
            }
        };
        let (answer, answered) = mpsc::sync_channel(1);
        let shared = self.0.clone();
        let started = thread::Builder::new()
            .name("catch-up-read".into())
            .spawn(move || {
                let result = lane.workspace_get();
                let mut state = shared.lock().unwrap();
                if state.generation == generation {
                    state.busy = false;
                    if result.is_err() {
                        state.lane = None;
                    }
                }
                drop(state);
                let _ = answer.send(result.ok());
            });
        if started.is_err() {
            self.0.lock().unwrap().busy = false;
            return None;
        }
        answered.recv_timeout(wait).ok().flatten()
    }
}
