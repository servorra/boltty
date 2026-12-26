//! The terminal `boltty-cli attach` runs in: raw mode while attached, and put back as it was on every way out
//! (leaving, the session ending, a signal, a panic or a lost server); the size it has; and a writer that never lets a
//! slow terminal hold the client up.
//!
//! Frames are written without blocking. What the terminal has not taken yet is replaced by the next frame, so nothing
//! piles up however slowly the terminal reads, and leaving is never stuck behind a frame.

use std::{
    collections::VecDeque,
    io,
    os::fd::RawFd,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicI32, Ordering},
    },
    time::{Duration, Instant},
};

const INPUT: RawFd = libc::STDIN_FILENO;
const OUTPUT: RawFd = libc::STDOUT_FILENO;

/// What leaving writes after [`keyboard_back`]: the alternate screen left, every mode the client may have turned on
/// turned off again, colours and the cursor's shape reset, the cursor shown.
const RESTORE: &[u8] = b"\x1b[0m\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1004l\x1b[?2004l\
\x1b[?1l\x1b[0 q\x1b[?25h\x1b[?1049l";

/// The terminal's settings before attaching and its file status flags, kept where the signal and panic paths reach
/// them.
static SAVED: Mutex<Option<(libc::termios, i32)>> = Mutex::new(None);
/// Whether the terminal has been put back already: it is done once, whichever way out comes first.
static RESTORED: AtomicBool = AtomicBool::new(false);
/// The last signal that asks the client to end (SIGTERM, SIGHUP, SIGINT, SIGQUIT), 0 for none.
pub(super) static SIGNALLED: AtomicI32 = AtomicI32::new(0);
/// Set when the terminal's size changed (SIGWINCH).
pub(super) static RESIZED: AtomicBool = AtomicBool::new(false);
/// The planted fault `attach-no-restore`: only a plain leave puts the terminal back.
static NO_RESTORE: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(signal: libc::c_int) {
    if signal == libc::SIGWINCH {
        RESIZED.store(true, Ordering::Release);
    } else {
        SIGNALLED.store(signal, Ordering::Release);
    }
}

/// Whether the terminal holds keyboard flags the client pushed, and a modifyOtherKeys level it set.
static FLAGS_PUSHED: AtomicBool = AtomicBool::new(false);
static OTHER_KEYS_SET: AtomicBool = AtomicBool::new(false);
/// Whether the client ever asked the terminal for either.
static KEYBOARD_ASKED: AtomicBool = AtomicBool::new(false);
/// The planted fault `attach-keys-left`: the terminal keeps the pane's keyboard mode on every way out.
pub(super) static KEYS_LEFT: AtomicBool = AtomicBool::new(false);
/// How long leaving waits for the terminal to read what is queued before it is dropped, when a keyboard mode the
/// client asked for may be in it: dropping that would leave the client's undoing one step too many.
const KEYBOARD_WAIT: Duration = Duration::from_secs(1);

/// The bytes leaving starts with: CAN, which ends any sequence a frame left half written, then what undoes the
/// keyboard mode the client asked for. The flags are popped, never set to 0: the terminal's shell may have its own.
/// That happens on the alternate screen, where they were pushed, since some terminals keep them per screen.
fn keyboard_back() -> Vec<u8> {
    let mut bytes = b"\x18".to_vec();
    if KEYS_LEFT.load(Ordering::Acquire) {
        return bytes;
    }
    if FLAGS_PUSHED.load(Ordering::Acquire) {
        bytes.extend_from_slice(KeyboardStep::Pop.bytes().as_slice());
    }
    if OTHER_KEYS_SET.load(Ordering::Acquire) {
        bytes.extend_from_slice(KeyboardStep::OtherKeys(0).bytes().as_slice());
    }
    bytes
}

/// One change of the terminal's keyboard mode.
#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyboardStep {
    /// Kitty's flags pushed on the terminal's stack.
    Push(u8),
    /// The flags the client pushed taken off again.
    Pop,
    /// xterm's modifyOtherKeys; 0 gives the terminal its own level back.
    OtherKeys(u8),
}

impl KeyboardStep {
    fn bytes(self) -> Vec<u8> {
        match self {
            Self::Push(flags) => format!("\x1b[>{flags}u").into_bytes(),
            Self::Pop => b"\x1b[<u".to_vec(),
            Self::OtherKeys(0) => b"\x1b[>4m".to_vec(),
            Self::OtherKeys(level) => format!("\x1b[>4;{level}m").into_bytes(),
        }
    }

    /// Notes that the terminal has been sent this whole step, for every way out.
    fn sent(self) {
        KEYBOARD_ASKED.store(true, Ordering::Release);
        match self {
            Self::Push(_) => FLAGS_PUSHED.store(true, Ordering::Release),
            Self::Pop => FLAGS_PUSHED.store(false, Ordering::Release),
            Self::OtherKeys(level) => OTHER_KEYS_SET.store(level != 0, Ordering::Release),
        }
    }
}

/// Whether standard input and output are both a terminal.
pub(super) fn is_terminal() -> bool {
    // SAFETY: isatty only inspects the descriptors.
    unsafe { libc::isatty(INPUT) == 1 && libc::isatty(OUTPUT) == 1 }
}

/// The terminal's size in (rows, columns).
pub(super) fn size() -> (usize, usize) {
    // SAFETY: TIOCGWINSZ fills the winsize it is given.
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::ioctl(OUTPUT, libc::TIOCGWINSZ, &mut size) } == 0;
    if ok && size.ws_row > 0 && size.ws_col > 0 { (usize::from(size.ws_row), usize::from(size.ws_col)) } else { (24, 80) }
}

/// Whether the terminal is set up for the client and not yet put back.
pub(super) fn entered() -> bool {
    SAVED.lock().unwrap_or_else(|e| e.into_inner()).is_some() && !RESTORED.load(Ordering::Acquire)
}

/// Puts the terminal in raw mode on the alternate screen, with the cursor hidden, after saving how it was; installs
/// the signal handlers and the panic hook that put it back. `no_restore` plants `attach-no-restore`.
pub(super) fn enter(no_restore: bool) -> io::Result<()> {
    NO_RESTORE.store(no_restore, Ordering::Release);
    // SAFETY: tcgetattr fills the termios it is given; fcntl reads the flags.
    let mut saved: libc::termios = unsafe { std::mem::zeroed() };
    if unsafe { libc::tcgetattr(INPUT, &mut saved) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let flags = unsafe { libc::fcntl(OUTPUT, libc::F_GETFL) };
    *SAVED.lock().unwrap() = Some((saved, flags));
    for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGWINCH] {
        // SAFETY: the handler only stores into atomics, which is async-signal-safe.
        unsafe { libc::signal(signal, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
    // The hook replaces Rust's own panic output, which would land after the client's last line: where the panic
    // happened goes on one line of its own, after the terminal is put back, and the client's line stays last.
    std::panic::set_hook(Box::new(|info| {
        let place = info.to_string().replace('\n', " ");
        restore_after(Way::Failed, &format!("boltty-cli {place}\r\n[boltty-cli stopped: an internal error]"));
    }));
    let mut raw = saved;
    // SAFETY: cfmakeraw edits the copy; tcsetattr applies it.
    unsafe { libc::cfmakeraw(&mut raw) };
    if unsafe { libc::tcsetattr(INPUT, libc::TCSANOW, &raw) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // Frames are written without blocking (see Writer).
    unsafe { libc::fcntl(OUTPUT, libc::F_SETFL, flags | libc::O_NONBLOCK) };
    write_all_blocking(b"\x1b[?1049h\x1b[?25l\x1b[H\x1b[2J");
    Ok(())
}

/// How the client leaves: a plain leave always puts the terminal back; a signal, a panic or a lost server do too,
/// unless the planted fault `attach-no-restore` is set.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Way {
    Left,
    Failed,
}

/// Puts the terminal back as it was and prints `line` under the restored screen. Done once.
pub(super) fn restore_after(way: Way, line: &str) {
    if RESTORED.swap(true, Ordering::AcqRel) {
        return;
    }
    if way == Way::Failed && NO_RESTORE.load(Ordering::Acquire) {
        return;
    }
    let saved = *SAVED.lock().unwrap_or_else(|e| e.into_inner());
    let Some((termios, flags)) = saved else {
        if !line.is_empty() {
            write_all(format!("{line}\r\n").as_bytes(), false);
        }
        return;
    };
    // The writes stay non-blocking until the end: a blocked write to a pseudo-terminal sleeps until its reader has
    // taken nearly all that is queued, which for a slow reader is far longer than the room the poll finds.
    // The restore and the last line go as one piece while the terminal is still raw, so `\r\n` is written as it is.
    // SAFETY: the saved values are the terminal's own from before.
    unsafe { libc::fcntl(OUTPUT, libc::F_SETFL, flags | libc::O_NONBLOCK) };
    let mut bytes = keyboard_back();
    bytes.extend_from_slice(RESTORE);
    if !line.is_empty() {
        bytes.extend_from_slice(format!("{line}\r\n").as_bytes());
    }
    write_all(&bytes, true);
    unsafe { libc::tcsetattr(INPUT, libc::TCSANOW, &termios) };
    unsafe { libc::fcntl(OUTPUT, libc::F_SETFL, flags) };
}

/// Writes `bytes` whole, waiting for the terminal as long as it takes.
fn write_all_blocking(bytes: &[u8]) {
    write_all(bytes, false);
}

/// Writes `all` whole. With `drop_stale`, the first time the terminal takes no more, the output queued for it is
/// dropped (frames it has not read yet, made useless by leaving) and `all` is written again from its start, since
/// the drop may have taken its first part too; CAN at its start ends a sequence the drop cut. So leaving does not wait
/// for a slow reader to catch up, except for [`KEYBOARD_WAIT`] when the client changed the keyboard mode.
fn write_all(all: &[u8], mut drop_stale: bool) {
    let mut bytes = all;
    let patience = if KEYBOARD_ASKED.load(Ordering::Acquire) { KEYBOARD_WAIT } else { Duration::ZERO };
    let drop_from = Instant::now() + patience;
    while !bytes.is_empty() {
        // SAFETY: writes from a live slice.
        let n = unsafe { libc::write(OUTPUT, bytes.as_ptr().cast(), bytes.len()) };
        if n > 0 {
            bytes = &bytes[n as usize..];
            continue;
        }
        let error = io::Error::last_os_error();
        match error.kind() {
            io::ErrorKind::Interrupted => {}
            io::ErrorKind::WouldBlock if drop_stale && Instant::now() >= drop_from => {
                drop_stale = false;
                // SAFETY: discards output queued on the client's own terminal.
                unsafe { libc::tcflush(OUTPUT, libc::TCOFLUSH) };
                bytes = all;
            }
            io::ErrorKind::WouldBlock => {
                let mut poll = libc::pollfd { fd: OUTPUT, events: libc::POLLOUT, revents: 0 };
                // SAFETY: polls one live descriptor.
                unsafe { libc::poll(&mut poll, 1, 10) };
            }
            _ => return,
        }
    }
}

/// One row (or the cursor's place) as the client sends it: whole, or the row is drawn again.
struct Piece {
    /// The screen row it draws, or None for the trailing cursor and mode bytes.
    row: Option<usize>,
    bytes: Vec<u8>,
    /// Sent even when a newer frame comes first: a program's copy passed on, a keyboard mode.
    keep: bool,
    /// The keyboard step it is.
    keyboard: Option<KeyboardStep>,
}

/// Sends frames to the terminal without blocking. It knows the rows the terminal has whole, so a frame sends only
/// rows that differ; a frame not yet taken is dropped for the next one.
#[derive(Default)]
pub(super) struct Writer {
    /// The bytes of each row the terminal has whole; None for a row it may show only in part.
    shown: Vec<Option<Vec<u8>>>,
    queue: VecDeque<Piece>,
    /// How much of the front piece is written.
    written: usize,
    /// The keyboard mode last asked for: Kitty's flags and the modifyOtherKeys level.
    keyboard: (u8, u8),
    /// The planted fault `attach-queues-frames`: every frame is queued in full and nothing is dropped.
    pub(super) keep_all: bool,
}

impl Writer {
    /// Makes `rows` (each one row's bytes, starting with its cursor move) and then `tail` the next thing to send.
    pub(super) fn frame(&mut self, rows: Vec<Vec<u8>>, tail: Vec<u8>) {
        if self.shown.len() != rows.len() {
            self.shown = vec![None; rows.len()];
        }
        if !self.keep_all {
            // A piece begun is finished first (CAN would end its sequence, but its row would then be unknown).
            let begun = (self.written > 0).then(|| self.queue.pop_front()).flatten();
            let kept: Vec<Piece> = self.queue.drain(..).filter(|piece| piece.keep).collect();
            self.queue.extend(begun);
            self.queue.extend(kept);
        }
        for (row, bytes) in rows.into_iter().enumerate() {
            if self.keep_all || self.shown[row].as_ref() != Some(&bytes) {
                self.queue.push_back(Piece { row: Some(row), bytes, keep: false, keyboard: None });
            }
        }
        self.queue.push_back(Piece { row: None, bytes: tail, keep: false, keyboard: None });
    }

    /// Queues the client's own sequence that no newer frame may drop (a program's copy passed on).
    pub(super) fn keep(&mut self, bytes: Vec<u8>) {
        self.queue.push_back(Piece { row: None, bytes, keep: true, keyboard: None });
    }

    /// Asks the terminal for the keyboard mode `flags` (Kitty's) and `other` (modifyOtherKeys), unless it was asked
    /// for already. Values the protocols do not have are cut to those they do.
    pub(super) fn keyboard(&mut self, flags: u8, other: u8) {
        let (flags, other) = (flags & 31, other.min(2));
        let (old_flags, old_other) = std::mem::replace(&mut self.keyboard, (flags, other));
        let mut steps = Vec::new();
        if flags != old_flags {
            steps.extend((old_flags != 0).then_some(KeyboardStep::Pop));
            steps.extend((flags != 0).then_some(KeyboardStep::Push(flags)));
        }
        steps.extend((other != old_other).then_some(KeyboardStep::OtherKeys(other)));
        for step in steps {
            self.queue.push_back(Piece { row: None, bytes: step.bytes(), keep: true, keyboard: Some(step) });
        }
    }

    /// Forgets what the terminal shows, so the next frame draws every row (after the terminal was cleared).
    pub(super) fn forget(&mut self) {
        self.shown.iter_mut().for_each(|row| *row = None);
    }

    /// Whether anything waits to be sent.
    pub(super) fn busy(&self) -> bool {
        !self.queue.is_empty()
    }

    /// Writes what the terminal takes now. Err when the terminal is gone.
    pub(super) fn flush(&mut self) -> io::Result<()> {
        while let Some(piece) = self.queue.front() {
            let rest = &piece.bytes[self.written..];
            if rest.is_empty() {
                if let Some(row) = piece.row {
                    let bytes = self.queue.front().map(|p| p.bytes.clone());
                    if let Some(slot) = self.shown.get_mut(row) {
                        *slot = bytes;
                    }
                }
                if let Some(step) = piece.keyboard {
                    step.sent();
                }
                self.queue.pop_front();
                self.written = 0;
                continue;
            }
            if let Some(row) = piece.row
                && self.written == 0
                && let Some(slot) = self.shown.get_mut(row)
            {
                *slot = None;
            }
            // SAFETY: writes from a live slice.
            let n = unsafe { libc::write(OUTPUT, rest.as_ptr().cast(), rest.len()) };
            if n > 0 {
                self.written += n as usize;
                continue;
            }
            let error = io::Error::last_os_error();
            return match error.kind() {
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(()),
                _ => Err(error),
            };
        }
        Ok(())
    }

    /// Before leaving: sends everything still queued, as the planted fault `attach-queues-frames` does, or nothing.
    pub(super) fn finish(&mut self) {
        if self.keep_all {
            for piece in self.queue.drain(..) {
                write_all_blocking(&piece.bytes[self.written..]);
                if let Some(step) = piece.keyboard {
                    step.sent();
                }
                self.written = 0;
            }
        }
    }
}

/// Reads what the terminal sends, waiting at most `timeout_ms`; empty when nothing came, Err at end of input.
pub(super) fn read_input(timeout_ms: i32) -> io::Result<Vec<u8>> {
    let mut poll = libc::pollfd { fd: INPUT, events: libc::POLLIN, revents: 0 };
    // SAFETY: polls one live descriptor.
    let ready = unsafe { libc::poll(&mut poll, 1, timeout_ms) };
    if ready <= 0 {
        return Ok(Vec::new());
    }
    let mut buffer = vec![0u8; 4096];
    // SAFETY: reads into a live buffer of its length.
    let n = unsafe { libc::read(INPUT, buffer.as_mut_ptr().cast(), buffer.len()) };
    match n {
        0 => Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
        n if n < 0 => {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted { Ok(Vec::new()) } else { Err(error) }
        }
        n => {
            buffer.truncate(n as usize);
            Ok(buffer)
        }
    }
}

/// The computer's name, for the status line.
pub(super) fn host_name() -> String {
    let mut buffer = [0u8; 256];
    // SAFETY: gethostname writes at most the buffer's length.
    if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) } != 0 {
        return String::new();
    }
    let end = buffer.iter().position(|b| *b == 0).unwrap_or(buffer.len());
    String::from_utf8_lossy(&buffer[..end]).into_owned()
}
