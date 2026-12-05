//! OSC 52 for the window's panes: a program's clipboard write reaches the desktop's clipboard, and a program's
//! clipboard read gets an answer, as far as the config allows each (`osc52_write`, `osc52_read`).
//!
//! The session server queues each pane's OSC 52 requests for the owner; a worker thread asks for them pane by pane,
//! as today's window does (`boltty_state::clipboard::handle_events`, which also enforces the policy and the size
//! limits), so the window never waits on the server. The clipboard itself is gpui's, the same one Ctrl+Shift+C and
//! Ctrl+Shift+V use, so no helper program (wl-copy, xclip) is needed on any display. gpui's clipboard lives on the
//! window's thread: the worker hands each write to it, and for a read waits for its answer.

use std::{
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

use boltty_api::Client;
use gpui::{App, ClipboardItem};

/// How long the worker rests between two panes' requests, as today's bridge does.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// How long a read waits for the window's thread to read the clipboard.
const READ_TIMEOUT: Duration = Duration::from_secs(1);
/// A failure this many times in a row on a pane still open is reported; a single one is not news.
const FAILURES_REPORTED: u32 = 3;
/// At most this many panes are asked, as today's bridge does.
const MOST_PANES: usize = 64;

/// What the worker asks of the window's thread.
pub enum ClipboardRequest {
    /// Put this text on the clipboard.
    Copy(String),
    /// Answer with the clipboard's text, or why there is none.
    Paste(mpsc::Sender<Result<Vec<u8>, String>>),
}

#[derive(Default)]
struct State {
    panes: Vec<String>,
    write: bool,
    read: bool,
    stop: bool,
    error: Option<String>,
}

/// The worker's shared state; dropping the bridge stops the worker after its current pane.
pub struct ClipboardBridge {
    shared: Arc<(Mutex<State>, Condvar)>,
}

impl ClipboardBridge {
    /// Starts the worker with the config's rules; the receiver's requests are for [`serve`] on the window's thread.
    pub fn start(
        client: Client,
        write: bool,
        read: bool,
    ) -> (Self, async_channel::Receiver<ClipboardRequest>) {
        let shared = Arc::new((
            Mutex::new(State {
                write,
                read,
                ..State::default()
            }),
            Condvar::new(),
        ));
        let (requests, received) = async_channel::unbounded();
        let state = Arc::clone(&shared);
        let started = thread::Builder::new()
            .name("osc52-bridge".into())
            .spawn(move || work(&client, &state, &requests));
        if started.is_err() {
            lock(&shared.0).error = Some("the clipboard worker could not start".into());
        }
        (ClipboardBridge { shared }, received)
    }

    /// The panes whose programs may use the clipboard.
    pub fn set_panes(&self, panes: Vec<String>) {
        lock(&self.shared.0).panes = panes.into_iter().take(MOST_PANES).collect();
        self.shared.1.notify_one();
    }

    /// New rules from the config, in force from the next request on.
    pub fn set_rules(&self, write: bool, read: bool) {
        let mut state = lock(&self.shared.0);
        state.write = write;
        state.read = read;
    }

    /// The worker's last failure worth showing, once.
    pub fn take_error(&self) -> Option<String> {
        lock(&self.shared.0).error.take()
    }
}

impl Drop for ClipboardBridge {
    // The worker is not joined: it may be waiting for the window's thread, which is the one dropping the bridge.
    // It ends by itself after its current pane.
    fn drop(&mut self) {
        lock(&self.shared.0).stop = true;
        self.shared.1.notify_one();
    }
}

/// Carries out a worker's request on the window's thread.
pub fn serve(request: ClipboardRequest, cx: &mut App) {
    match request {
        ClipboardRequest::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
        ClipboardRequest::Paste(answer) => {
            let text = cx
                .read_from_clipboard()
                .and_then(|item| item.text())
                .map(String::into_bytes)
                .ok_or_else(|| "the clipboard holds no text".to_owned());
            // The worker may have stopped waiting; then nobody needs the answer.
            let _ = answer.send(text);
        }
    }
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    // A worker that panicked mid-update leaves fields that are each still whole.
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The worker: one pane's requests at a time, round-robin, until the bridge is dropped or the connection closes.
fn work(
    client: &Client,
    shared: &(Mutex<State>, Condvar),
    requests: &async_channel::Sender<ClipboardRequest>,
) {
    let (state, wake) = shared;
    let mut next = 0usize;
    let mut failures = 0u32;
    loop {
        let (pane, write, read) = {
            let mut guard = lock(state);
            while guard.panes.is_empty() && !guard.stop {
                guard = wake.wait(guard).unwrap_or_else(PoisonError::into_inner);
            }
            if guard.stop {
                return;
            }
            let pane = guard.panes[next % guard.panes.len()].clone();
            next = next.wrapping_add(1);
            (pane, guard.write, guard.read)
        };
        let result = boltty_state::clipboard::handle_events(
            client,
            &pane,
            write,
            read,
            |bytes| {
                // handle_events has checked the text is UTF-8.
                let text = String::from_utf8_lossy(bytes).into_owned();
                requests
                    .send_blocking(ClipboardRequest::Copy(text))
                    .map_err(|_| "the window is gone".to_owned())
            },
            || {
                let (answer, answered) = mpsc::channel();
                requests
                    .send_blocking(ClipboardRequest::Paste(answer))
                    .map_err(|_| "the window is gone".to_owned())?;
                match answered.recv_timeout(READ_TIMEOUT) {
                    Ok(text) => text,
                    Err(RecvTimeoutError::Timeout) => Err("the clipboard did not answer".into()),
                    Err(RecvTimeoutError::Disconnected) => Err("the window is gone".into()),
                }
            },
        );
        let mut guard = lock(state);
        match result {
            Ok(()) => failures = 0,
            // A pane closed between the list and the request is not news.
            Err(_) if !guard.panes.contains(&pane) => (),
            Err(error) => {
                failures += 1;
                if failures >= FAILURES_REPORTED {
                    guard.error = Some(error);
                    failures = 0;
                }
            }
        }
        if client.is_closed() {
            guard.error = Some("the clipboard's connection to the server closed".into());
            return;
        }
        if guard.stop {
            return;
        }
        drop(
            wake.wait_timeout(guard, POLL_INTERVAL)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }
}
