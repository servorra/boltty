mod search;
#[path = "handover/terminal.rs"]
mod handover;

use crate::{Cell, CellColorSource, ColorSource, TerminalSnapshot};
use boltty_vt::{
    Term,
    event::{Event, EventListener},
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point},
    term::{ClipboardType, Config, Osc52, TermMode, cell::Flags},
    vte::{
        self,
        ansi::{self, Color},
    },
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}, mpsc::{self, Receiver, SyncSender}},
    time::Instant,
};
#[derive(Clone, Copy)]
pub(crate) struct Size(pub usize, pub usize);
impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.0
    }
    fn screen_lines(&self) -> usize {
        self.0
    }
    fn columns(&self) -> usize {
        self.1
    }
}
type ClipboardFormatter = Arc<dyn Fn(&str) -> String + Sync + Send + 'static>;
enum ClipboardRequest {
    Write(String),
    Read(ClipboardFormatter),
}
#[derive(Default)]
struct ClipboardState {
    command: String,
    next: u64,
    /// Requests to read the clipboard, each answered once, by the window.
    queue: VecDeque<(u64, String, ClipboardRequest)>,
    pending: BTreeMap<u64, (String, ClipboardFormatter)>,
    /// The last copies programs made (id, command, text): every client gets each of them, from its own cursor.
    writes: VecDeque<(u64, String, String)>,
    /// The newest copy each client has been given, by client id.
    seen: BTreeMap<String, u64>,
}

/// Copies kept for clients that have not fetched them yet, and the most clients a pane keeps a cursor for.
const CLIPBOARD_WRITES_KEPT: usize = 8;
const CLIPBOARD_CLIENTS_KEPT: usize = 64;
/// The grid's events: replies to the program, clipboard requests, the bells it rang (a count) and the window title
/// it set (OSC 0 or 2), which the side tabs show for a pane.
#[derive(Clone)]
struct Listener(SyncSender<Vec<u8>>, Arc<Mutex<ClipboardState>>, Arc<AtomicU64>, Arc<Mutex<Option<String>>>);
impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let request = match event {
            Event::PtyWrite(s) => {
                let _ = self.0.try_send(s.into_bytes());
                return;
            }
            Event::Bell => {
                self.2.fetch_add(1, Ordering::AcqRel);
                return;
            }
            Event::Title(title) => {
                *self.3.lock().unwrap() = Some(title);
                return;
            }
            Event::ResetTitle => {
                *self.3.lock().unwrap() = None;
                return;
            }
            Event::ClipboardStore(ClipboardType::Clipboard, s) if s.len() <= 1024 * 1024 => ClipboardRequest::Write(s),
            Event::ClipboardLoad(ClipboardType::Clipboard, formatter) => ClipboardRequest::Read(formatter),
            _ => return,
        };
        let mut state = self.1.lock().unwrap();
        if state.command.is_empty() { return; }
        if let ClipboardRequest::Write(data) = request {
            let Some(id) = state.next.checked_add(1) else { return; };
            state.next = id;
            if state.writes.len() >= CLIPBOARD_WRITES_KEPT { state.writes.pop_front(); }
            let command = state.command.clone();
            state.writes.push_back((id, command, data));
            return;
        }
        if state.queue.len() >= 8 { return; }
        let Some(id) = state.next.checked_add(1) else { return; };
        state.next = id;
        let command = state.command.clone();
        state.queue.push_back((id, command, request));
    }
}
#[derive(Clone, Serialize)]
pub(crate) struct Block {
    pub block_id: String,
    pub command_id: String,
    pub command: Option<String>,
    /// The command's own text was replaced by stars when it was read off the screen: the start of its line may have left
    /// a full history, or it is a line of a pasted private key (saved history's `masked`).
    #[serde(skip)]
    pub command_masked: bool,
    /// Absolute retained-grid lines; null means absent, evicted or invalidated.
    pub prompt_line: Option<u64>,
    pub command_line: Option<u64>,
    pub end_line: Option<u64>,
    pub output: String,
    pub complete: bool,
    pub exit_code: Option<i32>,
    /// Monotonic C..D elapsed time; null for active or interrupted blocks.
    pub duration_ms: Option<u64>,
    #[serde(skip)]
    pub focused_tab_at_completion: Option<String>,
    pub truncated: bool,
    /// Wall clock at the C marker (Unix ms), for saved history.
    #[serde(skip)]
    pub started_unix_ms: i64,
    /// OSC 7 directory reported before the C marker, if any.
    #[serde(skip)]
    pub reported_cwd: Option<String>,
    /// (cwd, actor) for saved history, filled by the tab when it first sees the block.
    #[serde(skip)]
    pub origin: Option<(Option<String>, String)>,
}
#[derive(Serialize)]
pub(crate) struct BlockEvent {
    pub block_id: String,
    pub complete: bool,
    pub exit_code: Option<i32>,
    pub duration_ms: Option<u64>,
    pub focused_tab_at_completion: Option<String>,
}
/// The focused window's connection and its focused tab, shared with the engine.
pub(crate) type FocusTracker = Arc<Mutex<Option<(u64, String)>>>;
/// Masks the logical lines in place (with each line's wrap flag and the live cursor, if any); false withholds them.
pub(crate) type LineMask<'a> = dyn Fn(&mut [String], &[bool], Option<(usize, usize)>) -> bool + 'a;
#[derive(Default)]
struct Observer {
    cwd: Option<String>,
    blocks: VecDeque<Block>,
    active: Option<Block>,
    started: Option<Instant>,
    focus: Option<FocusTracker>,
    next: u64,
    evicted: u64,
    command_id: String,
    cr: bool,
    /// OSC 133;C came mid-line, at the end of the typed command: the line break that
    /// ends that line is not output.
    after_command: bool,
    prompt_waiting: bool,
    /// Notifications the program sent (OSC 9 or OSC 777 notify), title and body, not yet taken by the tab.
    notices: Vec<(String, String)>,
    /// Resume reports a program sent (OSC 7577), what follows `7577;`, until the tab takes them with the same output.
    reports: Vec<Vec<u8>>,
    /// The last prompt's A mark said `redraw=1`: the shell draws its prompt line again after a resize (bash's
    /// readline and zsh's line editor do, from the row the cursor is on), so a resize clears that line first.
    prompt_redraws: bool,
    /// What the last prompt's A mark said of Ctrl+R (`ctrl_r=default` or `ctrl_r=bound`): whether the shell still
    /// binds it to its own history search. None when the mark did not say.
    prompt_ctrl_r: Option<&'static str>,
    /// Which prompt the last A mark belongs to (`n=PID.COUNT`, set once per prompt by Boltty's shell scripts), and the
    /// one the prompt count last counted: readline and zle draw a prompt again with the same marks (after a `bind -x`
    /// or a widget), and a prompt drawn again is not a new one.
    prompt_number: Option<Vec<u8>>,
    counted_number: Option<Vec<u8>>,
    /// An A or B mark came since the last C: a C now starts a new block. bash prints PS0 (and
    /// so C) once per command of a multi-line submission; only the first starts a block.
    prompted: bool,
    /// B marks seen since this program started (the window's command input counts prompts).
    prompt_seq: u64,
    /// Blocks of shells started inside a command, outermost first: the command that started each one (its block id,
    /// already in `blocks`, open) and when it started. A prompt mark while a command runs is that program's own shell
    /// prompting (fish, zsh, a bash with Boltty's integration, an ssh session to an integrated shell); the command
    /// stays open, its card ending where the inner shell begins, until the D that ends it.
    nested: Vec<(String, Option<Instant>)>,
    /// The last D closed a nested shell's command: fish ends with a D for its own `exit` and then the outer shell's
    /// D for the command that ran fish; the second closes nothing more.
    nest_closed: bool,
    /// The A or B mark just opened a nesting level: its line ends the outer command's card.
    nest_line: bool,
    integrated: bool,
    marker: Option<u8>,
    prompt_start: Option<u64>,
    command_start: Option<(u64, usize)>,
    command_starts: VecDeque<String>,
    /// The last command was a line of a private key pasted at the prompt, and the key has not ended yet.
    in_key: bool,
    /// The running command is a line of a pasted private key: the shell's answer repeats the line, so its block keeps
    /// stars for it.
    hide_output: bool,
    kitty: crate::kitty::Kitty,
    /// Where the terminal stands for an image command: the screen's top line, the screen, the window's cell size.
    at: crate::kitty::At,
    cursor: (usize, usize),
    viewport: (usize, usize),
    responses: Option<SyncSender<Vec<u8>>>,
    /// Sealed blocks kept for saved history until the tab takes them.
    history: bool,
    sealed: Vec<Block>,
}
impl Observer {
    /// Whether `command` is a line of a private key pasted at a prompt, where a shell runs it line by line. A line of the
    /// key's body looks like no secret by itself, so the lines are followed from the BEGIN line on: a line of base64 or
    /// an old key's header goes on, the END line is the last, and any other command ends the key too.
    fn key_line(&mut self, command: &str) -> bool {
        let line = command.trim();
        if line.starts_with(KEY_BEGIN) && line.contains(KEY_NAME) {
            self.in_key = !line.contains(KEY_END);
            return true;
        }
        if !self.in_key {
            return false;
        }
        let base64 = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=');
        self.in_key = line.bytes().all(base64) || line.starts_with("Proc-Type:") || line.starts_with("DEK-Info:");
        self.in_key || line.starts_with(KEY_END)
    }
    fn seal(&mut self, code: Option<i32>, complete: bool) {
        let started = self.started.take();
        if let Some(mut b) = self.active.take() {
            if b.output.ends_with('\n') {
                b.output.pop();
            }
            b.complete = complete;
            b.exit_code = code;
            if complete {
                b.focused_tab_at_completion = self.focus.as_ref().and_then(|focus| focus.lock().ok().and_then(|v| v.as_ref().map(|(_, tab)| tab.clone())));
            }
            b.duration_ms = if complete {
                started.map(|start| start.elapsed().as_millis().min(u64::MAX as u128) as u64)
            } else {
                None
            };
            if self.history { self.sealed.push(b.clone()); }
            self.blocks.push_back(b);
            while self.blocks.len() > 1024 {
                self.blocks.pop_front();
                self.evicted += 1;
            }
        }
        self.cr = false;
    }
    /// A prompt mark while a command runs: that command started a shell. Its block goes to `blocks` still open, and
    /// the inner shell's commands are blocks of their own after it. Eight levels at most; deeper, or with the planted
    /// fault `nested-depth-off`, the mark ends the command as an interrupted one, as a mark from a shell that sends
    /// no D does.
    fn nest(&mut self) -> bool {
        if self.active.is_none() || self.nested.len() >= 8 || crate::faults::planted("nested-depth-off") {
            return false;
        }
        let started = self.started.take();
        let Some(mut block) = self.active.take() else { return false; };
        if block.output.ends_with('\n') {
            block.output.pop();
        }
        self.nested.push((block.block_id.clone(), started));
        self.blocks.push_back(block);
        while self.blocks.len() > 1024 {
            self.blocks.pop_front();
            self.evicted += 1;
        }
        self.nest_line = true;
        self.cr = false;
        true
    }
    /// The innermost nested shell's command finished with `code`.
    fn close_nested(&mut self, code: Option<i32>) {
        let Some((id, started)) = self.nested.pop() else { return; };
        self.nest_closed = true;
        let focus = self.focus.as_ref().and_then(|focus| focus.lock().ok().and_then(|v| v.as_ref().map(|(_, tab)| tab.clone())));
        let Some(block) = self.blocks.iter_mut().rev().find(|block| block.block_id == id) else { return; };
        block.complete = true;
        block.exit_code = code;
        block.focused_tab_at_completion = focus;
        block.duration_ms = started.map(|start| start.elapsed().as_millis().min(u64::MAX as u128) as u64);
        if self.history { self.sealed.push(block.clone()); }
    }
    fn push(&mut self, ch: char) {
        if std::mem::take(&mut self.after_command) && ch == '\n' && self.active.as_ref().is_some_and(|b| b.output.is_empty()) {
            return;
        }
        if let Some(b) = &mut self.active {
            if b.output.len() + ch.len_utf8() <= 1024 * 1024 {
                b.output.push(if self.hide_output && ch != '\n' { '*' } else { ch });
            } else {
                b.truncated = true;
            }
        }
    }
}
/// What the observer does with the items the terminal's parse shows it (see [`Watch`]).
impl Observer {
    fn on_apc(&mut self, bytes: &[u8]) {
        if let Some(reply) = self.kitty.dispatch(bytes, self.cursor, self.viewport, self.at)
            && let Some(tx) = &self.responses
        {
            let _ = tx.try_send(reply);
        }
    }
    fn on_print(&mut self, ch: char) {
        self.cr = false;
        self.push(ch);
    }
    fn on_execute(&mut self, byte: u8) {
        match byte {
            // The tty's onlcr makes a program's "\r\n" arrive as "\r\r\n": one line break.
            b'\r' => {
                if !self.cr {
                    self.push('\n');
                }
                self.cr = true;
            }
            b'\n' => {
                if !self.cr {
                    self.push('\n');
                }
                self.cr = false;
            }
            b'\t' => {
                self.cr = false;
                self.push('\t');
            }
            _ => (),
        }
    }
    fn on_osc(&mut self, params: &[&[u8]]) {
        if params.first() == Some(&b"1337".as_slice()) {
            // An image that does not decode, or does not fit the store's limits, draws nothing.
            if let Some(inline) = crate::iterm::parse(params) {
                let _ = self.kitty.place_inline(inline, self.cursor, self.viewport, self.at);
            }
            return;
        }
        if let Some(notice) = program_notice(params) {
            if self.notices.len() < MAX_PENDING_NOTICES {
                self.notices.push(notice);
            }
            return;
        }
        if params.first() == Some(&b"7577".as_slice()) {
            self.reports.push(params[1..].join(&b';'));
            return;
        }
        if params.first() == Some(&b"7".as_slice()) {
            // vte splits OSC parameters at semicolons, which can also occur
            // literally in a file URL path. Reassemble only this OSC payload.
            let payload = params[1..].join(&b';');
            if let Some(cwd) = crate::platform::local_osc7_cwd(&payload) {
                self.cwd = Some(cwd);
            }
            return;
        }
        if params.first() != Some(&b"133".as_slice()) {
            return;
        }
        self.marker = match params.get(1).copied() {
            Some(b"A") => Some(b'A'), Some(b"B") => Some(b'B'),
            Some(b"C") => Some(b'C'),
            Some(b"D") if self.active.is_some() => Some(b'D'), _ => None,
        };
        if params.get(1).copied() == Some(b"C".as_slice()) && self.active.is_some() && !self.prompted {
            self.marker = None;
            return;
        }
        match params.get(1).copied() {
            Some(b"C") => {
                self.nest_closed = false;
                self.prompted = false;
                self.prompt_waiting = false;
                self.prompt_ctrl_r = None;
                self.seal(None, false);
                while self.blocks.len() >= 1024 {
                    self.blocks.pop_front();
                    self.evicted += 1;
                }
                self.next += 1;
                self.active = Some(Block {
                    block_id: format!("b{}", self.next),
                    command_id: self.command_id.clone(),
                    command: None,
                    command_masked: false,
                    prompt_line: None,
                    command_line: None,
                    end_line: None,
                    output: String::new(),
                    complete: false,
                    exit_code: None,
                    duration_ms: None,
                    focused_tab_at_completion: None,
                    truncated: false,
                    started_unix_ms: crate::history::now_ms(),
                    reported_cwd: self.cwd.clone(),
                    origin: None,
                });
                self.hide_output = false;
                self.started = Some(Instant::now());
                self.after_command = self.cursor.1 != 0;
            }
            Some(b"D") => {
                self.prompt_waiting = false;
                self.prompt_ctrl_r = None;
                let code = params
                    .get(2)
                    .and_then(|p| std::str::from_utf8(p).ok())
                    .and_then(|s| s.parse().ok());
                if let Some(block) = &self.active {
                    // A nested shell's `exit` (or `logout`) also ends the command that started it: bash prints C for
                    // `exit` and no D, so the outer shell's D is the only one, and closes both.
                    let leaves = block.command.as_deref().and_then(|c| c.split_whitespace().next())
                        .is_some_and(|word| word == "exit" || word == "logout");
                    self.seal(code, true);
                    if leaves && !self.nested.is_empty() {
                        self.close_nested(code);
                    }
                } else if !std::mem::take(&mut self.nest_closed) && !self.nested.is_empty() {
                    // Ctrl+D at the inner prompt: no command ran, the outer shell's D ends the one that started it.
                    self.close_nested(code);
                }
            }
            Some(mark @ (b"A" | b"B")) => {
                if mark == b"A" {
                    self.prompt_redraws = params[2..].iter().any(|param| *param == b"redraw=1");
                    // Kept from the last mark that said it (fish writes marks of its own beside Boltty's), and
                    // forgotten when a command starts or ends, so a shell that does not say is not taken for one that did.
                    if let Some(said) = params[2..].iter().find_map(|param| match *param {
                        b"ctrl_r=default" => Some("default"),
                        b"ctrl_r=bound" => Some("bound"),
                        _ => None,
                    }) {
                        self.prompt_ctrl_r = Some(said);
                    }
                    self.prompt_number = params[2..].iter().find_map(|param| param.strip_prefix(b"n=")).map(<[u8]>::to_vec);
                }
                self.nest_closed = false;
                self.prompted = true;
                if mark == b"B" {
                    let again = self.prompt_number.is_some() && self.prompt_number == self.counted_number;
                    if !again {
                        self.prompt_seq += 1;
                        self.counted_number = self.prompt_number.clone();
                    }
                    self.integrated = true;
                }
                self.prompt_waiting = true;
                if !self.nest() {
                    self.seal(None, false);
                }
            }
            _ => (),
        }
    }
}
/// Output smaller than this is told at once: a key's echo, a moved cursor. More of it may be the beginning of a redraw.
const LARGE_PIECE: usize = 128;
/// How long a larger output waits to be told, for the rest that may follow. A terminal hands over one write in pieces of
/// any size, so no piece says that it is the last.
const REST_WAIT: std::time::Duration = std::time::Duration::from_millis(4);

pub(crate) struct Terminal {
    term: Term<Listener>,
    processor: ansi::Processor,
    /// Since when the parser holds output back for a synchronized update that has not ended.
    pub(crate) held_since: Option<Instant>,
    observer: Observer,
    /// The planted fault `observer-parse`: a second parser walks every byte again, as before the observer watched
    /// the terminal's own parse. It drives nothing.
    second_parse: Option<vte::Parser>,
    pub size: Size,
    pub generation: u64,
    /// While the rest of a large output is waited for: the generation told before it, and until when it waits.
    pub(crate) untold: Option<(u64, Instant)>,
    responses: Receiver<Vec<u8>>,
    clipboard: Arc<Mutex<ClipboardState>>,
    /// Bells the program rang, and how many of them had rung at the last input (a key answers a bell).
    bells: Arc<AtomicU64>,
    bells_answered: u64,
    /// Notifications the program sent since it started.
    notices_sent: u64,
    /// Finished blocks `keep_sealed` dropped, until they are asked for.
    sealed_dropped: usize,
    /// The window title the program set last, unmasked: the caller masks it.
    title: Arc<Mutex<Option<String>>>,
    /// Where an unclosed private key starts in the history, for masking the live view without the whole history.
    key_scan: KeyScan,
    /// The most lines of history this terminal keeps (`scrollback_lines` when it was opened).
    history_lines: usize,
}
impl Terminal {
    /// A terminal of `rows` by `cols` with the default history (10,000 lines).
    pub fn new(rows: usize, cols: usize) -> Self {
        Self::with_history(rows, cols, Config::default().scrolling_history)
    }
    /// A terminal of `rows` by `cols` that keeps at most `history_lines` lines of history.
    pub fn with_history(rows: usize, cols: usize, history_lines: usize) -> Self {
        Self::with_options(rows, cols, history_lines, false)
    }

    /// A terminal keeping `history_lines` lines of history, which lets a program ask for Kitty's keyboard protocol and
    /// modifyOtherKeys when `extended_keys` (it keeps that for its life, across a hand-over too).
    pub fn with_options(rows: usize, cols: usize, history_lines: usize, extended_keys: bool) -> Self {
        let (tx, responses) = mpsc::sync_channel(64);
        let clipboard = Arc::new(Mutex::new(ClipboardState::default()));
        let bells = Arc::new(AtomicU64::new(0));
        let title = Arc::new(Mutex::new(None));
        Self {
            term: Term::new(
                Config {
                    osc52: Osc52::CopyPaste,
                    scrolling_history: history_lines,
                    kitty_keyboard: extended_keys,
                    report_asked_flags: crate::faults::planted("extended-flags-claimed"),
                    ..Config::default()
                },
                &Size(rows, cols),
                Listener(tx.clone(), clipboard.clone(), bells.clone(), title.clone())),
            processor: ansi::Processor::new(),
            held_since: None,
            second_parse: crate::faults::planted("observer-parse").then(vte::Parser::new),
            observer: Observer {
                responses: Some(tx),
                viewport: (rows, cols),
                at: crate::kitty::At { line_base: 0, alt: false, cell: DEFAULT_CELL },
                ..Observer::default()
            },
            size: Size(rows, cols),
            generation: 0,
            untold: None,
            responses,
            clipboard,
            bells,
            bells_answered: 0,
            notices_sent: 0,
            sealed_dropped: 0,
            title,
            key_scan: KeyScan::default(),
            history_lines,
        }
    }
    /// The terminal's size as (rows, columns).
    pub(crate) fn size_cells(&self) -> (usize, usize) {
        (self.size.0, self.size.1)
    }
    /// The window title the program set last (OSC 0 or 2), unmasked; None when it set none or reset it.
    pub(crate) fn title(&self) -> Option<String> {
        self.title.lock().unwrap().clone()
    }
    /// The resume reports the program sent since the last call, as they came.
    pub(crate) fn take_reports(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.observer.reports)
    }
    /// The notifications the program sent since the last call, title and body, unmasked: the caller masks them.
    pub(crate) fn take_notices(&mut self) -> Vec<(String, String)> {
        let taken = std::mem::take(&mut self.observer.notices);
        self.notices_sent += taken.len() as u64;
        taken
    }
    /// Bells rung and notifications sent since the program started: each asks for the person at the keyboard, and
    /// the window counts one as answered by a key typed into the pane after it.
    pub(crate) fn attention(&self) -> u64 {
        self.bells.load(Ordering::Acquire) + self.notices_sent
    }
    /// The window's cell size in logical pixels, for laying out images sized in pixels or percent.
    pub(crate) fn set_cell_size(&mut self, width: f32, height: f32) {
        self.observer.at.cell = (width, height);
    }
    /// Input reached the program: the bells rung so far count as answered.
    pub(crate) fn note_input(&mut self) {
        self.bells_answered = self.bells.load(Ordering::Acquire);
    }
    /// The program rang the bell since the last input (it asks for the person at the keyboard).
    pub(crate) fn bell_unanswered(&self) -> bool {
        self.bells.load(Ordering::Acquire) > self.bells_answered
    }
    /// The program draws on the alternate screen (a full-screen program: an editor, a pager, htop).
    pub(crate) fn alternate_screen(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }
    /// The next clipboard event for client `client`: a copy a program made since this client's last one (every
    /// client gets each copy), else a request to read the clipboard (each answered once). A client that has never
    /// asked starts from the copies made after it first asks. The planted fault `clipboard-one-queue` gives every
    /// client one shared cursor, so a copy one client took is gone for the others.
    pub fn clipboard_events(&mut self, current: Option<&str>, write: bool, read: bool, client: &str,
        mask: &dyn Fn(&str) -> Result<String, String>) -> Result<serde_json::Value, String> {
        use base64::Engine as _;
        let mut state = self.clipboard.lock().unwrap();
        state.pending.retain(|_, (origin, _)| Some(origin.as_str()) == current);
        if write {
            let key = if crate::faults::planted("clipboard-one-queue") { "" } else { client };
            let newest = state.writes.back().map_or(0, |(id, _, _)| *id);
            if !state.seen.contains_key(key) && state.seen.len() >= CLIPBOARD_CLIENTS_KEPT {
                state.seen.clear();
            }
            let cursor = *state.seen.entry(key.to_owned()).or_insert(newest);
            let next = state.writes.iter().find(|(id, origin, _)| *id > cursor && Some(origin.as_str()) == current)
                .map(|(id, _, data)| (*id, data.clone()));
            let last = state.writes.back().map_or(cursor, |(id, _, _)| *id);
            match next {
                Some((id, data)) => {
                    state.seen.insert(key.to_owned(), id);
                    let data = mask(&data)?;
                    return Ok(serde_json::json!({"events":[{"id":id,"kind":"write",
                        "data":base64::engine::general_purpose::STANDARD.encode(data.as_bytes())}]}));
                }
                None => { state.seen.insert(key.to_owned(), last.max(cursor)); }
            }
        }
        if read {
            while let Some((id, origin, request)) = state.queue.pop_front() {
                if Some(origin.as_str()) != current { continue; }
                let ClipboardRequest::Read(formatter) = request else { continue };
                // A missing desktop helper must not permanently fill the queue.
                if state.pending.len() >= 8
                    && let Some(oldest) = state.pending.keys().next().copied()
                {
                    state.pending.remove(&oldest);
                }
                state.pending.insert(id, (origin, formatter));
                return Ok(serde_json::json!({"events":[{"id":id,"kind":"read"}]}));
            }
        }
        Ok(serde_json::json!({"events":[]}))
    }
    pub fn clipboard_reply(&mut self, current: Option<&str>, id: u64, data: &str,
        mask: &dyn Fn(&str) -> Result<String, String>) -> Result<Vec<u8>, String> {
        use base64::Engine as _;
        // Consume before validation: even malformed or expired replies are one-use.
        let (origin, formatter) = self.clipboard.lock().unwrap().pending.remove(&id)
            .ok_or_else(|| "Unknown or expired clipboard request".to_owned())?;
        if Some(origin.as_str()) != current { return Err("Clipboard command changed".into()); }
        if data.len() > 65536usize.div_ceil(3) * 4 { return Err("Clipboard reply exceeds 64 KiB".into()); }
        let bytes = base64::engine::general_purpose::STANDARD.decode(data)
            .map_err(|_| "Invalid clipboard reply base64".to_owned())?;
        if bytes.len() > 65536 { return Err("Clipboard reply exceeds 64 KiB".into()); }
        let text = std::str::from_utf8(&bytes).map_err(|_| "Clipboard reply is not UTF-8".to_owned())?;
        Ok(formatter(&mask(text)?).into_bytes())
    }
    pub fn feed(&mut self, command: &str, bytes: &[u8]) -> Vec<Vec<u8>> {
        self.feed_masked(command, bytes, &|_, _, _| false)
    }
    pub(crate) fn feed_masked(
        &mut self, command: &str, bytes: &[u8],
        mask: &LineMask<'_>,
    ) -> Vec<Vec<u8>> {
        let was_held = self.held_since.is_some();
        let held = self.processor.sync_bytes_count();
        self.observer.command_id = command.into();
        {
            let mut state = self.clipboard.lock().unwrap();
            if state.command != command {
                // Do not complete a previous process's partial escape sequence.
                self.observer.command_start = None;
                self.observer.prompt_start = None;
                self.observer.integrated = false;
                self.processor = ansi::Processor::new();
                state.queue.clear();
                state.pending.clear();
                state.command = command.into();
            }
        }
        let items = self.watched(mask, |processor, term, watch| processor.advance_watched(term, watch, bytes));
        // An update that goes on keeps its time, also when the program begins it again without an end; one that began
        // in these bytes, perhaps right after another's end, starts its own.
        let goes_on = self.held_since.is_some() && self.processor.sync_bytes_count() == held + bytes.len();
        if !self.holds_output() {
            self.held_since = None;
        } else if !goes_on {
            self.held_since = Some(Instant::now());
        }
        // Output that is all held back changes nothing yet, and neither does the sequence that begins the holding. The
        // planted `held-redraw-is-a-change` counts every piece.
        let only_began = !was_held && self.holds_output();
        if items > usize::from(only_began) || (crate::faults::planted("held-redraw-is-a-change") && !bytes.is_empty()) {
            self.changed(bytes.len());
        }
        crate::parse_count::note(command, bytes.len(), "grid");
        if let Some(parser) = &mut self.second_parse {
            parser.advance(&mut Unwatched, bytes);
            crate::parse_count::note(command, bytes.len(), "observer");
        }
        self.observer.kitty.prune(self.term.grid().evicted_lines());
        self.responses.try_iter().collect()
    }
    /// Counts a change by a piece of output of `size` bytes. A large one is told after [`REST_WAIT`], together with all
    /// that comes until then, so that a redraw is drawn once and whole. The planted `large-piece-told-at-once` never
    /// waits, and `every-piece-waits` waits after small ones too.
    fn changed(&mut self, size: usize) {
        let told = self.told();
        self.generation += 1;
        let large = size >= LARGE_PIECE || crate::faults::planted("every-piece-waits");
        let begins = large && !crate::faults::planted("large-piece-told-at-once");
        // A wait that has run out does not go on: what came before this piece is told, and a large one begins another.
        let running = self.untold.filter(|(_, until)| Instant::now() < *until);
        self.untold = running.or_else(|| begins.then(|| (told, Instant::now() + REST_WAIT)));
    }
    /// The generation that waiting windows are told: the terminal's, but while the rest of a large output is waited
    /// for, the one before it.
    pub(crate) fn told(&self) -> u64 {
        match self.untold {
            Some((told, until)) if Instant::now() < until || crate::faults::planted("piece-waits-without-end") => told,
            _ => self.generation,
        }
    }
    /// The generation the windows were last woken for: one whose wait has run out since is not among them.
    pub(crate) fn woken_for(&self) -> u64 {
        self.untold.map_or(self.generation, |(told, _)| told)
    }
    /// Until when the rest of a large output is waited for, if it is.
    pub(crate) fn untold_until(&self) -> Option<Instant> {
        self.untold.map(|(_, until)| until)
    }
    /// Whether the parser holds output back for a synchronized update (`CSI ? 2026 h`) that has not ended.
    pub(crate) fn holds_output(&self) -> bool {
        self.processor.sync_timeout().sync_timeout().is_some()
    }
    /// When the output held back must show, whether or not its synchronized update has ended by then; None while
    /// nothing is held. The planted `open-redraw-never-shown` has no such time.
    pub(crate) fn held_until(&self) -> Option<Instant> {
        self.held_since
            .filter(|_| self.holds_output() && !crate::faults::planted("open-redraw-never-shown"))
            .map(|since| since + ansi::SYNC_UPDATE_TIMEOUT)
    }
    /// Ends a synchronized update the program has not ended, and shows what it held back. Returns the replies the
    /// program is owed. The planted `limit-loses-marks` does not look at the shell marks in it.
    pub(crate) fn release_held(&mut self, mask: &LineMask<'_>) -> Vec<Vec<u8>> {
        self.held_since = None;
        if self.holds_output() {
            self.generation += 1;
            self.untold = None;
            self.watched(mask, |processor, term, watch| {
                if crate::faults::planted("limit-loses-marks") {
                    processor.stop_sync(term);
                } else {
                    processor.stop_sync_watched(term, watch);
                }
            });
            self.observer.kitty.prune(self.term.grid().evicted_lines());
        }
        self.responses.try_iter().collect()
    }
    /// Runs one parse and returns how many items it had. The observer watches the processor's, each item right after the grid has taken it, so an image
    /// command sees the cursor where it stands and a shell mark reads the screen as it is at the mark.
    fn watched(
        &mut self,
        mask: &LineMask<'_>,
        parse: impl FnOnce(&mut ansi::Processor, &mut Term<Listener>, &mut Watch<'_, '_>),
    ) -> usize {
        let Terminal { term, processor, observer, size, history_lines, .. } = self;
        let mut watch = Watch {
            revision: term.grid().anchor_revision(),
            alternate: term.mode().contains(TermMode::ALT_SCREEN),
            observer,
            size: *size,
            history_lines: *history_lines,
            mask,
            late_marks: crate::faults::planted("marks-at-chunk-end").then(Vec::new),
            items: 0,
        };
        parse(processor, term, &mut watch);
        if let Some(marks) = watch.late_marks.take() {
            for marker in marks {
                record_marker(term, watch.observer, watch.size, watch.history_lines, marker, mask);
            }
        }
        watch.items
    }
    /// The window's Reset terminal and Reset and clear, as VTE's vte_terminal_reset.
    /// Reset turns off the modes a crashed program can leave on (mouse reporting,
    /// bracketed paste, application keys, the alternate screen, a scroll region,
    /// colours and character sets) and keeps the text and the cursor where they are.
    /// Reset and clear is a full reset (RIS): the screen and the history go too.
    pub fn reset(&mut self, clear: bool) {
        self.processor = ansi::Processor::new();
        let alternate = self.term.mode().contains(TermMode::ALT_SCREEN);
        if clear {
            self.processor.advance(&mut self.term, b"\x1bc");
        } else {
            let point = self.term.grid().cursor.point;
            let mut seq = b"\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?1004l\x1b[?2004l\x1b[?1007l\x1b[?1l\x1b>\x1b[?6l\x1b[?7h\x1b[?25h\x1b[4l\x1b[0m\x1b[r\x1b(B\x1b)B\x0f\x1b[?1049l".to_vec();
            // DECSTBM homes the cursor; put it back unless the alternate screen restored its own.
            if !alternate { seq.extend(format!("\x1b[{};{}H", point.line.0.max(0) + 1, point.column.0 + 1).bytes()); }
            self.processor.advance(&mut self.term, &seq);
        }
        if clear || alternate { self.invalidate_anchors(); }
        self.generation += 1;
    }
    fn invalidate_anchors(&mut self) {
        invalidate_anchors(&mut self.observer);
    }
}
/// Forgets every block's lines and the prompt's: lines moved under them.
fn invalidate_anchors(observer: &mut Observer) {
    observer.prompt_start = None;
    observer.command_start = None;
    for block in observer.blocks.iter_mut().chain(observer.active.iter_mut()) {
        block.prompt_line = None;
        block.command_line = None;
        block.end_line = None;
    }
}
/// A shell mark (OSC 133 A, B, C or D) at the cursor: places the prompt and command, and reads the typed command off
/// the screen (masked by `mask`) when it starts.
fn record_marker(term: &mut Term<Listener>, observer: &mut Observer, size: Size, history_lines: usize, marker: u8,
    mask: &LineMask<'_>,
) {
        let nest = std::mem::take(&mut observer.nest_line);
        if term.mode().contains(TermMode::ALT_SCREEN) { return; }
        let Some((row, byte)) = text_cursor(term, size) else { return; };
        let base = term.grid().evicted_lines();
        let line = base + row as u64;
        match marker {
            b'A' => {
                observer.prompt_start = Some(line);
                observer.command_start = None;
                end_wrap_before_prompt(term, size);
            }
            b'B' => {
                observer.prompt_start.get_or_insert(line);
                observer.command_start = Some((line, byte));
            }
            b'C' => {
                let command = observer.command_start.and_then(|(start, column)| {
                    let start = usize::try_from(start.checked_sub(base)?).ok()?;
                    if start > row { return None; }
                    let (_, _, mut lines, wraps, truncated) = text_context(term, size, history_lines);
                    // The command's part of the lines, from the prompt's end to the cursor.
                    let command = |lines: &[String]| {
                        let mut command = String::new();
                        // `i` indexes both `lines` and `wraps`, and is compared with `start` and `row`.
                        #[allow(clippy::needless_range_loop)]
                        for i in start..=row {
                            let first = if i == start { column } else { 0 };
                            let last = if i == row { byte } else { lines.get(i)?.len() };
                            let part = lines.get(i)?.get(first..last)?;
                            if command.len().saturating_add(part.len()) > 65536 { return None; }
                            command.push_str(if wraps[i] { part } else { part.trim_end_matches(' ') });
                            if i < row && !wraps[i] { command.push('\n'); }
                        }
                        Some(command.trim_end_matches([' ', '\n']).to_owned())
                    };
                    let typed = command(&lines)?;
                    // The command is kept as typed and masked whole whenever it is read, as a block's output is.
                    // Masking it here, off the screen, would mask it as unfinished text, which holds back the end of
                    // the last word in case a secret goes on past it, and so hide the command's last letter.
                    let from_screen = crate::faults::planted("command-from-screen") || crate::faults::command_mask_cursor();
                    if from_screen {
                        let cursor = crate::faults::command_mask_cursor().then_some((row, byte));
                        if !crate::faults::command_mask_skipped() && !crate::faults::copy_unmasked() && !mask(&mut lines, &wraps, cursor) { return None; }
                    } else if !mask(&mut [], &[], None) {
                        // No masking policy: no command is kept, so none can reach a reader later.
                        return None;
                    }
                    if truncated {
                        for (i, text) in lines.iter_mut().enumerate() {
                            *text = "*".repeat(text.len());
                            if !wraps[i] { break; }
                        }
                    }
                    let mut shown = command(&lines)?;
                    if observer.key_line(&typed) {
                        shown = "*".repeat(typed.len());
                        observer.hide_output = true;
                    }
                    // Only the command's own text counts: a full history or a secret in the prompt says nothing of it.
                    let masked = shown != typed;
                    Some((shown, masked))
                });
                let (command, masked) = command.map_or((None, false), |(text, masked)| (Some(text), masked));
                if let Some(text)=command.as_ref().filter(|text|!text.trim().is_empty()) {
                    observer.command_starts.push_back(text.clone());
                    while observer.command_starts.len()>20{observer.command_starts.pop_front();}
                }
                if let Some(block) = &mut observer.active {
                    block.command = command;
                    block.command_masked = masked;
                    block.prompt_line = observer.prompt_start;
                    // No A/B means no card, even if a shell emits C alone.
                    block.command_line = observer.prompt_start.map(|_| line);
                }
                observer.command_start = None;
                observer.prompt_start = None;
            }
            b'D' => {
                if let Some(block) = observer.blocks.back_mut().filter(|b| b.complete) {
                    block.end_line = block.command_line.map(|_| line);
                }
            }
            _ => (),
        }
        if nest
            && let Some(block) = observer.blocks.back_mut()
        {
            block.end_line = block.command_line.map(|_| line);
        }
    }
impl Terminal {
    pub fn eof(&mut self) {
        self.observer.prompt_waiting = false;
        self.observer.seal(None, false);
    }
    pub(crate) fn prompt_waiting(&self) -> bool {
        self.observer.prompt_waiting
    }
    /// Whether a typed command runs now: the shell marked its start (OSC 133 C) and not yet its end (D).
    pub(crate) fn command_running(&self) -> bool {
        self.observer.active.is_some()
    }
    /// Whether the shell has shown OSC 133 marks: a prompt, or a command block.
    pub(crate) fn shell_marked(&self) -> bool {
        self.observer.prompt_waiting || self.observer.active.is_some() || !self.observer.blocks.is_empty()
    }
    /// Clear stale prompt evidence when input is submitted, before the shell
    /// has had an opportunity to emit its next OSC marker.
    pub(crate) fn input_submitted(&mut self) {
        self.observer.prompt_waiting = false;
    }
    pub(crate) fn key_bytes(&self, key: &str) -> Result<Vec<u8>, String> {
        let application = self.term.mode().contains(TermMode::APP_CURSOR);
        let bytes: &[u8] = match key {
            "Enter" => b"\r",
            "Ctrl-C" => b"\x03",
            "Escape" => b"\x1b",
            "Tab" => b"\t",
            "Backspace" => b"\x7f",
            "Up" if application => b"\x1bOA",
            "Down" if application => b"\x1bOB",
            "Right" if application => b"\x1bOC",
            "Left" if application => b"\x1bOD",
            "Home" if application => b"\x1bOH",
            "End" if application => b"\x1bOF",
            "Up" => b"\x1b[A",
            "Down" => b"\x1b[B",
            "Right" => b"\x1b[C",
            "Left" => b"\x1b[D",
            "Home" => b"\x1b[H",
            "End" => b"\x1b[F",
            "Delete" => b"\x1b[3~",
            "PageUp" => b"\x1b[5~",
            "PageDown" => b"\x1b[6~",
            _ => return Err("unsupported key".into()),
        };
        Ok(bytes.to_vec())
    }
    pub(crate) fn bracketed_paste(&self) -> bool {
        self.term.mode().contains(TermMode::BRACKETED_PASTE)
    }
    pub(crate) fn paste_bytes(&self, text: &str) -> Vec<u8> {
        if self.bracketed_paste() {
            let mut bytes = Vec::with_capacity(text.len() + 12);
            bytes.extend_from_slice(b"\x1b[200~");
            bytes.extend_from_slice(text.as_bytes());
            bytes.extend_from_slice(b"\x1b[201~");
            bytes
        } else {
            text.as_bytes().to_vec()
        }
    }
    /// Current display viewport, matching snapshot coordinates. Policy and
    /// masking belong to the caller, before it slices or paginates text.
    #[cfg(test)]
    pub(crate) fn screen_text(&self) -> Vec<String> {
        let offset = self.term.grid().display_offset();
        (0..self.size.0)
            .map(|row| {
                let mut text = String::new();
                for col in 0..self.size.1 {
                    let cell = &self.term.grid()
                        [Point::new(Line(row as i32 - offset as i32), Column(col))];
                    if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                        continue;
                    }
                    if cell.flags.contains(Flags::HIDDEN) {
                        text.push(' ');
                    } else {
                        text.push(cell.c);
                        if let Some(extra) = cell.zerowidth() {
                            text.extend(extra.iter().copied());
                        }
                    }
                }
                text.trim_end_matches(' ').to_owned()
            })
            .collect()
    }
    /// How many rows the history holds, without copying any.
    pub(crate) fn history_size(&self) -> usize {
        self.term.grid().history_size()
    }
    /// Trims the history lines that scrolled out since the last call; how many rows gave memory back.
    pub(crate) fn trim_history(&mut self) -> usize {
        self.term.trim_history()
    }
    /// How many rows the view is scrolled back into the history.
    pub(crate) fn display_offset(&self) -> usize {
        self.term.grid().display_offset()
    }
    /// True means this row continues into the next without a newline.
    /// Callers masking logical text must join these rows before matching.
    /// Full raw-grid logical context; keep padding until masking has decided
    /// whether it belongs to a literal. Never feed replacement bytes to a grid.
    pub(crate) fn text_context(&self) -> (usize, usize, Vec<String>, Vec<bool>, bool) {
        text_context(&self.term, self.size, self.history_lines)
    }
    /// The text context's rows from index `from` (0 is the oldest line of the history) to the end of the screen,
    /// with each row's wrap flag.
    fn text_rows(&self, from: usize) -> (Vec<String>, Vec<bool>) {
        text_rows(&self.term, self.size, from)
    }
    /// One grid row's text as the text context holds it, and whether it wraps into the next row.
    fn row_text(&self, row: i32) -> (String, bool) {
        row_text(&self.term, self.size, row)
    }
    /// Reads the history lines added since the last call for private key BEGIN and END lines, so the start of a
    /// key that is still open is known without reading the whole history again. The history is read again from its
    /// start after a resize (which rewraps it) or when it shrank (cleared).
    fn scan_keys(&mut self) {
        let total = self.term.grid().history_size();
        let evicted = self.term.grid().evicted_lines();
        let end = evicted + total as u64;
        let revision = self.term.grid().anchor_revision();
        let scan = &mut self.key_scan;
        // A clear or a scroll that moves rows under the history's numbering (the grid's anchor revision) may have
        // changed lines already read, as a resize does: read the history again.
        if scan.size != (self.size.0, self.size.1) || scan.scanned > end || scan.revision != revision {
            *scan = KeyScan { size: (self.size.0, self.size.1), revision, scanned: evicted, open: None,
                carry: String::new(), line_start: evicted };
        }
        let from = scan.scanned.max(evicted);
        if from > scan.line_start && from != scan.scanned {
            // Lines left the history before they were read: what follows starts a fresh logical line.
            scan.carry.clear();
            scan.line_start = from;
        }
        let mut scan = std::mem::take(&mut self.key_scan);
        for absolute in from..end {
            let (text, wrapped) = self.row_text((absolute - evicted) as i32 - total as i32);
            let joined = std::mem::take(&mut scan.carry) + &text;
            let mut marks: Vec<(usize, bool)> = joined.match_indices(KEY_BEGIN).map(|(at, _)| (at, true))
                .chain(joined.match_indices(KEY_END).map(|(at, _)| (at, false)))
                .filter(|(at, _)| joined[*at..].chars().take(KEY_NAME_WITHIN).collect::<String>().contains(KEY_NAME))
                .collect();
            marks.sort_unstable();
            for (_, begin) in marks {
                scan.open = begin.then_some(scan.line_start);
            }
            if wrapped {
                // A marker can be split between this row and the next: the row's end goes with the next.
                let mut cut = joined.len().saturating_sub(KEY_CARRY);
                while !joined.is_char_boundary(cut) { cut += 1; }
                scan.carry = joined[cut..].to_owned();
            } else {
                scan.line_start = absolute + 1;
            }
        }
        scan.scanned = end;
        self.key_scan = scan;
    }
    /// The owner's live view as [`Terminal::display_copy`] takes it, but with only the text the masker needs for
    /// the rows shown: from the start of the logical line holding the first shown row, or from the line where a
    /// private key that is not closed yet begins, when that is further up. Masking the shown screen then costs the
    /// same however long the history is. With `whole` (a masking policy that could match across lines in another
    /// way, or the planted fault `mask-whole-scrollback`) the whole history is copied, as `display_copy` does; with
    /// `screen_only` (the planted fault `mask-screen-only`) an open key above the screen is not looked for.
    pub(crate) fn display_window(&mut self, whole: bool, screen_only: bool) -> (TextCopy, ScreenCopy) {
        if whole || self.term.mode().contains(TermMode::ALT_SCREEN) {
            // The alternate screen has no history: its copy is the screen already.
            return self.display_copy();
        }
        let total = self.term.grid().history_size();
        let offset = self.term.grid().display_offset();
        let mut start = total - offset.min(total);
        if !screen_only {
            self.scan_keys();
            let evicted = self.term.grid().evicted_lines();
            if let Some(open) = self.key_scan.open {
                start = start.min(open.saturating_sub(evicted) as usize);
            }
        }
        // Back to the start of the logical line: a secret can run on across wrapped rows.
        while start > 0 && self.row_text(start as i32 - 1 - total as i32).1 {
            start -= 1;
        }
        let (lines, wraps) = self.text_rows(start);
        let truncated = start == 0 && total >= self.history_lines;
        let cursor = self.text_cursor().and_then(|(row, byte)| Some((row.checked_sub(start)?, byte)));
        let text = TextCopy { lines, wraps, truncated, cursor };
        let mut screen = self.screen_copy();
        screen.first_row -= start;
        (text, screen)
    }
    /// Rows of the history and the screen by absolute line number (the first line the terminal ever had is 0), for
    /// copy mode: up to `count` rows from `from`, with the text the masker needs to mask them, as
    /// [`Terminal::display_window`] takes it for the screen. The terminal's view (`display_offset`) is left alone.
    pub(crate) fn rows_window(&mut self, from: u64, count: usize, whole: bool) -> (TextCopy, RowsCopy) {
        let alternate = self.term.mode().contains(TermMode::ALT_SCREEN);
        let total = self.term.grid().history_size();
        let evicted = self.term.grid().evicted_lines();
        let next = evicted + (total + self.size.0) as u64;
        let first = from.clamp(evicted, next);
        let last = first.saturating_add(count as u64).min(next);
        let wanted = (first - evicted) as usize..(last - evicted) as usize;
        let mut start = if whole { 0 } else { wanted.start };
        if !whole && !alternate {
            self.scan_keys();
            if let Some(open) = self.key_scan.open {
                start = start.min(open.saturating_sub(evicted) as usize);
            }
        }
        // Back to the start of the logical line: a secret can run on across wrapped rows.
        while start > 0 && self.row_text(start as i32 - 1 - total as i32).1 {
            start -= 1;
        }
        // Up to the end of the last asked row's logical line: what lies below cannot change how these rows are masked
        // (a private key whose end is not in the text is masked to the text's end, which only hides more).
        let mut end = wanted.end;
        while end > wanted.start && end < total + self.size.0 && self.row_text(end as i32 - 1 - total as i32).1 {
            end += 1;
        }
        let (mut lines, mut wraps) = (Vec::with_capacity(end - start), Vec::with_capacity(end - start));
        for index in start..end {
            let (text, wrapped) = self.row_text(index as i32 - total as i32);
            lines.push(text);
            wraps.push(wrapped);
        }
        let truncated = start == 0 && total >= self.history_lines;
        let cursor = self
            .text_cursor()
            .and_then(|(row, byte)| Some((row.checked_sub(start)?, byte)))
            .filter(|(row, _)| *row < lines.len());
        let grid = self.term.grid();
        let rows = wanted
            .clone()
            .map(|index| {
                let row = index as i32 - total as i32;
                let cells = (0..self.size.1)
                    .filter_map(|col| {
                        let cell = &grid[Point::new(Line(row), Column(col))];
                        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                            return None;
                        }
                        let shown: String = if cell.flags.contains(Flags::HIDDEN) {
                            " ".into()
                        } else {
                            std::iter::once(cell.c).chain(cell.zerowidth().into_iter().flatten().copied()).collect()
                        };
                        Some(ShownCell { col, wide: cell.flags.contains(Flags::WIDE_CHAR), text: shown })
                    })
                    .collect();
                let wrapped = grid[Point::new(Line(row), Column(self.size.1 - 1))].flags.contains(Flags::WRAPLINE);
                (index - start, cells, wrapped)
            })
            .collect();
        let point = grid.cursor.point;
        let live_cursor = (self.term.mode().contains(TermMode::SHOW_CURSOR) && point.line.0 >= 0)
            .then(|| (evicted + (total + point.line.0 as usize) as u64, point.column.0));
        let text = TextCopy { lines, wraps, truncated, cursor };
        (text, RowsCopy { first_kept: evicted, next, first, alternate, cols: self.size.1, cursor: live_cursor, rows })
    }

    /// Turns extended keys on or off in a running terminal: only the planted fault `extended-keys-live` does this.
    pub(crate) fn set_extended_keys(&mut self, on: bool) {
        self.term.set_extended_keys(on);
    }

    /// Byte position of the live cursor in text_context (not the scrolled view).
    pub(crate) fn text_cursor(&self) -> Option<(usize, usize)> {
        text_cursor(&self.term, self.size)
    }
}
/// Byte position of the live cursor in the text context (not the scrolled view).
fn text_cursor(term: &Term<Listener>, size: Size) -> Option<(usize, usize)> {
        let cursor = &term.grid().cursor;
        let row = usize::try_from(cursor.point.line.0).ok()?;
        if row >= size.0 {
            return None;
        }
        let end = (cursor.point.column.0 + usize::from(cursor.input_needs_wrap)).min(size.1);
        let mut bytes = 0;
        for col in 0..end {
            let cell = &term.grid()[Point::new(Line(row as i32), Column(col))];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            if cell.flags.contains(Flags::HIDDEN) {
                bytes += 1;
            } else {
                bytes += cell.c.len_utf8();
                if let Some(extra) = cell.zerowidth() {
                    bytes += extra.iter().map(|c| c.len_utf8()).sum::<usize>();
                }
            }
        }
        Some((term.grid().history_size() + row, bytes))
    }
impl Terminal {
    pub fn resize(&mut self, rows: usize, cols: usize) {
        if self.size.0 == rows && self.size.1 == cols {
            return;
        }
        self.generation += 1;
        // Reflow re-wraps rows but keeps logical lines and the cursor: carry each anchor
        // as "n logical lines above the cursor's line, k cells into it" and find that cell
        // again after. An anchor inside a logical line (a prompt after a soft-wrapped line,
        // the command after the prompt) moves with its cell, not just with the line start.
        let alternate = self.term.mode().contains(TermMode::ALT_SCREEN);
        // Before reflow, while the prompt is still drawn where the shell left it.
        if !alternate && self.observer.prompt_waiting && self.observer.prompt_redraws {
            self.clear_prompt_line();
        }
        let before = (!alternate).then(|| self.logical_layout());
        let old_cols = self.size.1;
        let mut carried = Vec::new();
        if let Some(layout) = &before {
            let place = |line: Option<u64>, column: usize| line.and_then(|line| layout.place(line, column, old_cols));
            for block in self.observer.blocks.iter().chain(self.observer.active.iter()) {
                carried.push([place(block.prompt_line, 0), place(block.command_line, 0), place(block.end_line, 0)]);
            }
            carried.push([place(self.observer.prompt_start, 0), None, None]);
        }
        // Images on the normal screen keep their cell in their logical line, as the block anchors do.
        let images: Vec<Option<(usize, usize)>> = match &before {
            Some(layout) => self.observer.kitty.anchors_mut().map(|(line, column)| layout.place(*line, column, old_cols)).collect(),
            None => Vec::new(),
        };
        // The command's start is on the cursor's line, at or before the cursor (nothing typed yet, or what the shell
        // echoed of a line being typed): carry it as the cells between it and the cursor. Counted from the line's
        // start instead, the blanks a shell pads a line with (fish's PROMPT_SP) would throw it off, as reflow does
        // not keep trailing blanks cell for cell.
        let cursor_before = self.cursor_cell();
        let command_back = self.observer.command_start.zip(before.as_ref()).and_then(|((line, column), layout)| {
            layout.place(line, column, old_cols).filter(|(distance, _)| *distance == 0)?;
            let (cursor_line, cursor_column) = cursor_before;
            let cursor = cursor_line.checked_mul(old_cols as u64)? + cursor_column as u64;
            cursor.checked_sub(line.checked_mul(old_cols as u64)? + column as u64)
        });
        self.invalidate_anchors();
        self.size = Size(rows, cols);
        self.term.resize(self.size);
        self.observer.viewport = (rows, cols);
        if before.is_some() && !self.term.mode().contains(TermMode::ALT_SCREEN) {
            let after = self.logical_layout();
            for ((line, _), place) in self.observer.kitty.anchors_mut().zip(&images) {
                if let Some((moved, _)) = place.and_then(|place| after.find(place, cols)) {
                    *line = moved;
                }
            }
            let line = |place: Option<(usize, usize)>| place.and_then(|place| after.find(place, cols)).map(|(line, _)| line);
            let mut carried = carried.into_iter();
            for block in self.observer.blocks.iter_mut().chain(self.observer.active.iter_mut()) {
                let Some([prompt, command, end]) = carried.next() else { break; };
                block.prompt_line = line(prompt);
                block.command_line = line(command);
                block.end_line = line(end);
            }
            if let Some([prompt, _, _]) = carried.next() {
                self.observer.prompt_start = line(prompt);
                let (cursor_line, cursor_column) = self.cursor_cell();
                self.observer.command_start = command_back.and_then(|back| {
                    let cell = (cursor_line.checked_mul(cols as u64)? + cursor_column as u64).checked_sub(back)?;
                    Some((cell / cols as u64, usize::try_from(cell % cols as u64).ok()?))
                });
            }
        }
    }
    /// Empties the cursor's logical line and everything below it, for a shell that draws its prompt line again after
    /// a resize (`redraw=1` on its A mark). Left to reflow, the old drawing would be re-wrapped (or pushed into the
    /// history) and stay beside the shell's new one; emptied first, there is nothing to re-wrap. The cursor stays on
    /// its row of the line, column 0: readline goes back to the line's first row by moving up as many rows as it
    /// put the cursor below it, and from the first row it would move into the output above.
    fn clear_prompt_line(&mut self) {
        let grid = self.term.grid();
        let last = Column(self.size.1.saturating_sub(1));
        let oldest = -i32::try_from(grid.history_size()).unwrap_or(i32::MAX);
        let cursor = grid.cursor.point.line.0;
        let mut line = cursor;
        while line > oldest && grid[Point::new(Line(line - 1), last)].flags.contains(Flags::WRAPLINE) {
            line -= 1;
        }
        // A line that began in the history is cleared from the top of the screen down.
        let first = line.max(0) + 1;
        let row = cursor.max(0) + 1;
        self.processor.advance(&mut self.term, format!("\x1b[{first};1H\x1b[J\x1b[{row};1H").as_bytes());
    }
    /// A prompt that starts at column 0 starts a logical line of its own. After output with no line break, fish
    /// pads the line with blanks until it wraps and draws its prompt on the wrapped row (PROMPT_SP), which leaves
    /// that row joined to the output: a reflow would then move the prompt along the output's line, while the shell
    /// still draws its typed text where the prompt was.
    /// The cursor's line, counted as anchors count lines (from the oldest line ever written), and its column.
    fn cursor_cell(&self) -> (u64, usize) {
        let grid = self.term.grid();
        let point = grid.cursor.point;
        let line = grid.evicted_lines() + grid.history_size() as u64 + u64::try_from(point.line.0.max(0)).unwrap_or(0);
        (line, point.column.0)
    }
    /// Where logical lines start in the retained grid, and the cursor's logical line.
    fn logical_layout(&self) -> LogicalLayout {
        let grid = self.term.grid();
        let history = grid.history_size();
        let cols = self.size.1;
        let mut starts = Vec::new();
        let mut wrapped_before = false;
        for row in -(history as i32)..self.size.0 as i32 {
            if !wrapped_before { starts.push((row + history as i32) as u64); }
            wrapped_before = cols > 0 && grid[Point::new(Line(row), Column(cols - 1))].flags.contains(Flags::WRAPLINE);
        }
        let cursor_row = history as u64 + grid.cursor.point.line.0.max(0) as u64;
        let cursor = starts.partition_point(|start| *start <= cursor_row).saturating_sub(1);
        LogicalLayout { evicted: grid.evicted_lines(), starts, cursor }
    }
    pub fn cwd(&self) -> Option<String> {
        self.observer.cwd.clone()
    }
    pub fn set_focus_tracker(&mut self, focus: FocusTracker) {
        self.observer.focus = Some(focus);
    }
    /// Saved history: turn recording of sealed blocks on or off.
    pub(crate) fn record_history(&mut self, on: bool) {
        self.observer.history = on;
        if !on { self.observer.sealed.clear(); }
    }
    /// Give each block seen for the first time its origin, then hand over the
    /// blocks sealed since the last call.
    pub(crate) fn take_sealed(&mut self, mut origin: impl FnMut(&Block) -> (Option<String>, String)) -> Vec<Block> {
        for block in self.observer.sealed.iter_mut().chain(self.observer.active.iter_mut()) {
            if block.origin.is_none() { block.origin = Some(origin(block)); }
        }
        self.tell_origins();
        std::mem::take(&mut self.observer.sealed)
    }
    /// While finished blocks cannot be taken: notes where each came from, as [`Terminal::take_sealed`] does, and keeps at
    /// most `most` bytes of them, dropping the oldest.
    pub(crate) fn keep_sealed(&mut self, mut origin: impl FnMut(&Block) -> (Option<String>, String), most: usize) {
        for block in self.observer.sealed.iter_mut().chain(self.observer.active.iter_mut()) {
            if block.origin.is_none() { block.origin = Some(origin(block)); }
        }
        self.tell_origins();
        let size = |block: &Block| block.output.len() + block.command.as_ref().map_or(0, String::len) + 256;
        let mut total: usize = self.observer.sealed.iter().map(size).sum();
        let mut drop = 0;
        while total > most {
            total -= size(&self.observer.sealed[drop]);
            drop += 1;
        }
        self.observer.sealed.drain(..drop);
        self.sealed_dropped += drop;
    }
    /// The blocks the terminal keeps learn where they came from too: one that began and ended in the same read had no
    /// origin when it was sealed, and a screen's metadata names who ran it.
    fn tell_origins(&mut self) {
        for sealed in &self.observer.sealed {
            let kept = self.observer.blocks.iter_mut().rev().find(|block| block.block_id == sealed.block_id);
            if let Some(block) = kept.filter(|block| block.origin.is_none()) {
                block.origin.clone_from(&sealed.origin);
            }
        }
    }
    /// How many blocks `keep_sealed` dropped since this was last asked.
    pub(crate) fn take_sealed_dropped(&mut self) -> usize {
        std::mem::take(&mut self.sealed_dropped)
    }
    pub(crate) fn needs_origin(&self) -> bool {
        self.observer.sealed.iter().chain(self.observer.active.iter()).any(|b| b.origin.is_none())
    }
    /// Seal a running block as interrupted (server shutdown).
    pub(crate) fn interrupt(&mut self) {
        self.observer.seal(None, false);
    }
    pub(crate) fn take_command_starts(&mut self)->Vec<String>{self.observer.command_starts.drain(..).collect()}
    pub fn block_events(&self) -> Vec<BlockEvent> {
        self.observer.blocks.iter().chain(self.observer.active.iter()).map(|b| BlockEvent {
            block_id: b.block_id.clone(), complete: b.complete, exit_code: b.exit_code, duration_ms: b.duration_ms,
            focused_tab_at_completion: b.focused_tab_at_completion.clone(),
        }).collect()
    }
    /// The command line of the last block and from when to when it ran, in Unix milliseconds, once the shell's marks
    /// ended it.
    pub(crate) fn last_command(&self) -> Option<(&str, std::ops::Range<i64>)> {
        let block = self.observer.blocks.back().filter(|block| block.complete && self.observer.active.is_none())?;
        let ended = block.started_unix_ms.saturating_add(i64::try_from(block.duration_ms?).ok()?);
        Some((block.command.as_deref()?, block.started_unix_ms..ended))
    }
    /// The command line of the block running now, the innermost one when a shell runs inside another's command. None
    /// when no block is open or its command is not known. Copies no block's output, which `blocks` does.
    pub(crate) fn running_command(&self) -> Option<&str> {
        let open = |block: &&Block| !block.complete;
        let mut blocks = self.observer.blocks.iter().chain(self.observer.active.iter());
        // The planted `running-command-outermost` names the outer command of a nested shell.
        let block = if crate::faults::planted("running-command-outermost") {
            blocks.find(open)
        } else {
            blocks.rev().find(open)
        };
        block?.command.as_deref()
    }
    pub fn blocks(&self) -> (Vec<Block>, u64) {
        let mut b: Vec<_> = self.observer.blocks.iter().cloned().collect();
        if let Some(active) = &self.observer.active {
            b.push(active.clone());
        }
        let oldest = self.term.grid().evicted_lines();
        for block in &mut b {
            for anchor in [&mut block.prompt_line, &mut block.command_line, &mut block.end_line] {
                if anchor.is_some_and(|line| line < oldest) { *anchor = None; }
            }
        }
        (b, self.observer.evicted)
    }
    /// The command line of block `id` as it was typed; None when the terminal no longer holds the block or knows no
    /// command of it.
    pub(crate) fn command_of(&self, id: &str) -> Option<&str> {
        self.observer.blocks.iter().chain(self.observer.active.iter()).find(|block| block.block_id == id)?.command.as_deref()
    }
    /// Presentation metadata captured under the same lock as the snapshot. Its commands are as typed: the caller masks
    /// them.
    pub(crate) fn card_metadata(&self) -> serde_json::Value {
        let top = self.viewport_line();
        let oldest = self.term.grid().evicted_lines();
        // Anchors are lines of the normal screen: the alternate screen shows none of them.
        let normal = !self.term.mode().contains(TermMode::ALT_SCREEN);
        let blocks: Vec<_> = self.observer.blocks.iter().chain(self.observer.active.iter())
            .filter(|_| normal)
            .filter(|b| b.prompt_line.is_some_and(|p| p >= oldest)
                && b.command_line.is_some_and(|c| c >= top && c < top + self.size.0 as u64))
            .take(64).map(Self::card_json).collect();
        // The block whose command row has scrolled above the viewport while its output still shows
        // at the top (the window's sticky command line).
        let sticky = self.observer.blocks.iter().chain(self.observer.active.iter()).rev().filter(|_| normal)
            .find(|b| b.prompt_line.is_some_and(|p| p >= oldest) && b.command_line.is_some_and(|c| c < top)
                && (!b.complete || b.end_line.is_some_and(|end| end > top)))
            .map(Self::card_json);
        // The shell's prompt as the marks tell it: the window's command input takes keys only at a prompt.
        let prompt = serde_json::json!({"integrated":self.observer.integrated,"seq":self.observer.prompt_seq,
            "at_prompt":self.observer.prompt_waiting && self.observer.integrated,"ctrl_r":self.observer.prompt_ctrl_r});
        serde_json::json!({"viewport_line":top,"blocks":blocks,"sticky":sticky,"prompt":prompt})
    }
    fn card_json(b: &Block) -> serde_json::Value {
        let cwd = b.origin.as_ref().and_then(|(cwd, _)| cwd.clone()).or_else(|| b.reported_cwd.clone());
        let actor = b.origin.as_ref().map(|(_, actor)| actor);
        serde_json::json!({
            "block_id":b.block_id,"command":b.command,"prompt_line":b.prompt_line,
            "command_line":b.command_line,"end_line":b.end_line,
            "complete":b.complete,"exit_code":b.exit_code,"duration_ms":b.duration_ms,
            "started_unix_ms":(b.started_unix_ms > 0).then_some(b.started_unix_ms),"cwd":cwd,
            "actor":actor,"masked":b.command_masked
        })
    }
    /// Absolute line at the top of the displayed viewport.
    pub(crate) fn viewport_line(&self) -> u64 {
        self.term.grid().evicted_lines()
            + (self.term.grid().history_size() - self.term.grid().display_offset()) as u64
    }
    pub fn scroll(&mut self, delta: i32) -> usize {
        let before = self.term.grid().display_offset();
        // Clamp first: the upstream Delta implementation adds using i32.
        let target = (before as i64 + delta as i64).clamp(0, self.term.grid().history_size() as i64)
            as usize;
        self.term
            .scroll_display(Scroll::Delta(target as i32 - before as i32));
        if before != target {
            self.generation += 1;
        }
        target
    }
    /// Replace secret-bearing cells using full masked logical context. Keep the
    /// raw grid, widths, colours and cursor intact; never parse replacement stars.
    pub(crate) fn masked_snapshot(&self, lines: &[String]) -> TerminalSnapshot {
        self.screen_copy().masked(lines)
    }
    /// The owner's live view as two copies taken at one instant: the text context for the masker and the screen
    /// it will be applied to. Masking the whole history is slow, so it runs on these copies after the terminal's
    /// lock is released, and the PTY feed is not held up by it.
    pub(crate) fn display_copy(&self) -> (TextCopy, ScreenCopy) {
        let (_, _, lines, wraps, truncated) = self.text_context();
        let text = TextCopy { lines, wraps, truncated, cursor: self.text_cursor() };
        (text, self.screen_copy())
    }
    fn screen_copy(&self) -> ScreenCopy {
        let grid = self.term.grid();
        let offset = grid.display_offset();
        let rows = (0..self.size.0)
            .map(|row| {
                (0..self.size.1)
                    .filter_map(|col| {
                        let cell = &grid[Point::new(Line(row as i32 - offset as i32), Column(col))];
                        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                            return None;
                        }
                        let shown: String = if cell.flags.contains(Flags::HIDDEN) {
                            " ".into()
                        } else {
                            std::iter::once(cell.c).chain(cell.zerowidth().into_iter().flatten().copied()).collect()
                        };
                        Some(ShownCell { col, wide: cell.flags.contains(Flags::WIDE_CHAR), text: shown })
                    })
                    .collect()
            })
            .collect();
        ScreenCopy { snapshot: self.snapshot(), first_row: grid.history_size() - offset, cols: self.size.1, rows }
    }
    pub fn snapshot(&self) -> TerminalSnapshot {
        let mut cells = Vec::with_capacity(self.size.0 * self.size.1);
        let offset = self.term.grid().display_offset();
        for r in 0..self.size.0 {
            for c in 0..self.size.1 {
                let cell = &self.term.grid()[Point::new(Line(r as i32 - offset as i32), Column(c))];
                let mut fg = color(cell.fg, true);
                let mut bg = color(cell.bg, false);
                if cell.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                cells.push(Cell {
                    ch: if cell
                        .flags
                        .intersects(Flags::HIDDEN | Flags::WIDE_CHAR_SPACER)
                    {
                        ' '
                    } else {
                        cell.c
                    },
                    fg,
                    bg,
                    color_source: Some(CellColorSource {
                        fg: color_source(cell.fg), bg: color_source(cell.bg),
                        inverse: cell.flags.contains(Flags::INVERSE),
                    }),
                    style: style_bits(cell.flags),
                });
            }
        }
        let point = self.term.grid().cursor.point;
        let cursor =
            if offset == 0 && self.term.mode().contains(TermMode::SHOW_CURSOR) && point.line.0 >= 0
            {
                Some((point.line.0 as usize, point.column.0))
            } else {
                None
            };
        TerminalSnapshot {
            rows: self.size.0,
            cols: self.size.1,
            cells,
            cursor,
            images: {
                let grid = self.term.grid();
                let top = grid.evicted_lines() + (grid.history_size() - offset) as u64;
                let alternate = self.term.mode().contains(TermMode::ALT_SCREEN);
                self.observer.kitty.snapshot(self.size.0, self.size.1, top, alternate)
            },
            app_cursor: self.term.mode().contains(TermMode::APP_CURSOR),
            cursor_shape: match self.term.cursor_style().shape {
                ansi::CursorShape::Underline => crate::CURSOR_UNDERLINE,
                ansi::CursorShape::Beam => crate::CURSOR_BAR,
                _ => crate::CURSOR_BLOCK,
            },
            modes: self.modes(),
            keyboard: self.keyboard(),
            history: self.term.grid().history_size(),
            display_offset: offset,
            wrapped: (0..self.size.0)
                .filter(|r| {
                    let line = Line(*r as i32 - offset as i32);
                    self.term.grid()[Point::new(line, Column(self.size.1 - 1))].flags.contains(Flags::WRAPLINE)
                })
                .collect(),
        }
    }
    /// The key encodings the program asked for, None while it asked for nothing.
    fn keyboard(&self) -> Option<crate::Keyboard> {
        let mode = self.term.mode();
        let kitty = [
            (TermMode::DISAMBIGUATE_ESC_CODES, 1),
            (TermMode::REPORT_EVENT_TYPES, 2),
            (TermMode::REPORT_ALTERNATE_KEYS, 4),
            (TermMode::REPORT_ALL_KEYS_AS_ESC, 8),
            (TermMode::REPORT_ASSOCIATED_TEXT, 16),
        ]
        .iter()
        .filter(|(bit, _)| mode.contains(*bit))
        .map(|(_, flag)| flag)
        .sum::<u8>();
        let modify_other_keys = if mode.contains(TermMode::MODIFY_OTHER_KEYS_2) {
            2
        } else if mode.contains(TermMode::MODIFY_OTHER_KEYS_1) {
            1
        } else {
            0
        };
        (kitty != 0 || modify_other_keys != 0).then_some(crate::Keyboard { kitty, modify_other_keys })
    }
    fn modes(&self) -> u32 {
        let mode = self.term.mode();
        [
            (TermMode::MOUSE_REPORT_CLICK, crate::MODE_MOUSE_CLICK),
            (TermMode::MOUSE_DRAG, crate::MODE_MOUSE_DRAG),
            (TermMode::MOUSE_MOTION, crate::MODE_MOUSE_MOTION),
            (TermMode::SGR_MOUSE, crate::MODE_MOUSE_SGR),
            (TermMode::UTF8_MOUSE, crate::MODE_MOUSE_UTF8),
            (TermMode::ALTERNATE_SCROLL, crate::MODE_ALTERNATE_SCROLL),
            (TermMode::FOCUS_IN_OUT, crate::MODE_FOCUS),
            (TermMode::ALT_SCREEN, crate::MODE_ALT_SCREEN),
            (TermMode::BRACKETED_PASTE, crate::MODE_BRACKETED_PASTE),
        ]
        .into_iter()
        .filter(|(flag, _)| mode.contains(*flag))
        .fold(0, |bits, (_, bit)| bits | bit)
    }
}
fn cell_text_len(cell: &boltty_vt::term::cell::Cell) -> usize {
    if cell.flags.contains(Flags::HIDDEN) { 1 } else {
        cell.c.len_utf8() + cell.zerowidth().into_iter().flatten().map(|c| c.len_utf8()).sum::<usize>()
    }
}
/// One grid row's text as the text context holds it, and whether it wraps into the next row.
fn row_text(term: &Term<Listener>, size: Size, row: i32) -> (String, bool) {
        let grid = term.grid();
        let mut text = String::new();
        for col in 0..size.1 {
            let cell = &grid[Point::new(Line(row), Column(col))];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            if cell.flags.contains(Flags::HIDDEN) {
                text.push(' ');
            } else {
                text.push(cell.c);
                if let Some(extra) = cell.zerowidth() {
                    text.extend(extra.iter().copied());
                }
            }
        }
        (text, grid[Point::new(Line(row), Column(size.1 - 1))].flags.contains(Flags::WRAPLINE))
    }

/// The text context of the whole retained grid: (history lines, display offset, rows, wrap flags, whether the history
/// is full so its oldest line may have lost its start).
fn text_context(term: &Term<Listener>, size: Size, history_lines: usize) -> (usize, usize, Vec<String>, Vec<bool>, bool) {
    let total = term.grid().history_size();
    let (lines, wraps) = text_rows(term, size, 0);
    (total, term.grid().display_offset(), lines, wraps, total >= history_lines)
}
/// The text context's rows from index `from` (0 is the oldest line of the history) to the end of the screen, with
/// each row's wrap flag.
fn text_rows(term: &Term<Listener>, size: Size, from: usize) -> (Vec<String>, Vec<bool>) {
    let total = term.grid().history_size();
    let first = from.min(total + size.0);
    let mut lines = Vec::with_capacity(total + size.0 - first);
    let mut wraps = Vec::with_capacity(total + size.0 - first);
    for index in first..total + size.0 {
        let (text, wrapped) = row_text(term, size, index as i32 - total as i32);
        lines.push(text);
        wraps.push(wrapped);
    }
    (lines, wraps)
}
/// A prompt that starts at column 0 starts a logical line of its own. After output with no line break, fish pads the
/// line with blanks until it wraps and draws its prompt on the wrapped row (PROMPT_SP), which leaves that row joined
/// to the output: a reflow would then move the prompt along the output's line, while the shell still draws its typed
/// text where the prompt was.
fn end_wrap_before_prompt(term: &mut Term<Listener>, size: Size) {
    let cols = size.1;
    let grid = term.grid_mut();
    let point = grid.cursor.point;
    let oldest = -i32::try_from(grid.history_size()).unwrap_or(i32::MAX);
    if cols == 0 || point.column.0 != 0 || point.line.0 <= oldest {
        return;
    }
    grid[Point::new(Line(point.line.0 - 1), Column(cols - 1))].flags.remove(Flags::WRAPLINE);
}

/// Watches the terminal's one parse for the shell-integration observer (see [`Terminal::feed_masked`]): each item
/// after the grid has taken it, as a byte-by-byte loop over a second parser saw them before.
struct Watch<'a, 'm> {
    observer: &'a mut Observer,
    size: Size,
    history_lines: usize,
    mask: &'a LineMask<'m>,
    /// The grid's anchor revision and whether the alternate screen was shown, after the last item.
    revision: u64,
    alternate: bool,
    /// The planted fault `marks-at-chunk-end`: shell marks are kept here and handled after the chunk, not where they
    /// occur.
    late_marks: Option<Vec<u8>>,
    /// How many items the parse has had.
    items: usize,
}
impl Watch<'_, '_> {
    /// After each item: a change inside one grid (a clear, a scroll that does not keep lines) moves lines under the
    /// anchors; a switch to or from the alternate screen leaves the normal screen's lines where they were.
    fn check(&mut self, term: &Term<Listener>) {
        self.items += 1;
        let revision = term.grid().anchor_revision();
        let alternate = term.mode().contains(TermMode::ALT_SCREEN);
        if alternate == self.alternate && revision != self.revision {
            invalidate_anchors(self.observer);
        }
        if self.alternate && !alternate {
            self.observer.kitty.leave_alternate();
        }
        self.revision = revision;
        self.alternate = alternate;
    }
    /// Where the cursor and the screen stand, for an image command.
    fn place(&mut self, term: &Term<Listener>) {
        let grid = term.grid();
        let point = grid.cursor.point;
        self.observer.cursor = (point.line.0.max(0) as usize, point.column.0);
        self.observer.at.line_base = grid.evicted_lines() + grid.history_size() as u64;
        self.observer.at.alt = self.alternate;
    }
    /// An image placement moves the cursor past the image, as the terminal's own text would. The lines it scrolls
    /// do not count as moved under the anchors.
    fn moved(&mut self, term: &mut Term<Listener>) {
        use ansi::Handler as _;
        match self.observer.kitty.take_move() {
            Some(crate::kitty::Move::After { down, right }) => {
                (0..down).for_each(|_| term.linefeed());
                if right > 0 {
                    term.move_forward(right);
                }
            }
            Some(crate::kitty::Move::Below { down }) => {
                (0..down).for_each(|_| term.linefeed());
                term.carriage_return();
            }
            None => return,
        }
        self.revision = term.grid().anchor_revision();
    }
    fn mark(&mut self, term: &mut Term<Listener>) {
        if let Some(marker) = self.observer.marker.take() {
            match &mut self.late_marks {
                Some(late) => late.push(marker),
                None => record_marker(term, self.observer, self.size, self.history_lines, marker, self.mask),
            }
        }
    }
}
impl ansi::Watcher<Term<Listener>> for Watch<'_, '_> {
    fn print(&mut self, term: &mut Term<Listener>, c: char) {
        self.check(term);
        self.observer.on_print(c);
    }
    fn execute(&mut self, term: &mut Term<Listener>, byte: u8) {
        self.check(term);
        self.observer.on_execute(byte);
    }
    fn dispatched(&mut self, term: &mut Term<Listener>) {
        self.check(term);
    }
    fn osc(&mut self, term: &mut Term<Listener>, params: &[&[u8]], _bell_terminated: bool) {
        self.check(term);
        self.place(term);
        self.observer.on_osc(params);
        self.moved(term);
        self.mark(term);
    }
    fn apc(&mut self, term: &mut Term<Listener>, bytes: &[u8]) {
        self.check(term);
        self.place(term);
        self.observer.on_apc(bytes);
        self.moved(term);
        self.mark(term);
    }
}
/// The planted fault `observer-parse`'s second parser: it walks the bytes and drives nothing.
struct Unwatched;
impl vte::Perform for Unwatched {}
/// The private key markers the masker knows (boltty-mask's PEM blocks), assembled so a scan for secrets does not
/// take this file for one: a BEGIN or END marker counts when "PRIVATE KEY-----" follows within KEY_NAME_WITHIN
/// characters (the longest is "-----BEGIN ENCRYPTED PRIVATE KEY-----").
const KEY_BEGIN: &str = concat!("-----", "BEGIN ");
const KEY_END: &str = concat!("-----", "END ");
const KEY_NAME: &str = concat!("PRIVATE ", "KEY-----");
const KEY_NAME_WITHIN: usize = 40;
/// How much of a wrapped row's end is read again with the next row: more than the longest marker.
const KEY_CARRY: usize = 64;

/// What [`Terminal::scan_keys`] knows of the history, for one screen size and grid anchor revision: the lines read so far (absolute numbers, counting lines that
/// have left the history), the first line of the logical line that holds an unclosed private key BEGIN, and the
/// unfinished logical line at the end (its first line, and the end of its last row when that row wraps).
#[derive(Default)]
struct KeyScan {
    size: (usize, usize),
    revision: u64,
    scanned: u64,
    open: Option<u64>,
    carry: String,
    line_start: u64,
}

/// The terminal's logical text with what the masker needs beside it, copied out of the terminal.
pub(crate) struct TextCopy {
    pub(crate) lines: Vec<String>,
    pub(crate) wraps: Vec<bool>,
    pub(crate) truncated: bool,
    pub(crate) cursor: Option<(usize, usize)>,
}
/// The visible screen, unmasked, with each visible cell's text, waiting for the masked lines.
pub(crate) struct ScreenCopy {
    snapshot: TerminalSnapshot,
    /// The index in the text context of the first visible row.
    first_row: usize,
    cols: usize,
    /// Each visible row's cells, wide-character spacers left out.
    rows: Vec<Vec<ShownCell>>,
}
struct ShownCell {
    col: usize,
    wide: bool,
    /// What the cell shows: its character and any zero-width ones, or a space when hidden.
    text: String,
}
impl ScreenCopy {
    /// The snapshot with a star in every cell whose text differs from the masked lines.
    pub(crate) fn masked(self, lines: &[String]) -> TerminalSnapshot {
        let mut snapshot = self.snapshot;
        for (row, cells) in self.rows.iter().enumerate() {
            let safe = lines[self.first_row + row].as_bytes();
            let mut byte = 0;
            for cell in cells {
                let len = cell.text.len();
                if safe.get(byte..byte + len) != Some(cell.text.as_bytes()) {
                    snapshot.cells[row * self.cols + cell.col].ch = '*';
                    if cell.wide && cell.col + 1 < self.cols {
                        snapshot.cells[row * self.cols + cell.col + 1].ch = '*';
                    }
                }
                byte += len;
            }
        }
        snapshot
    }
}
/// Rows asked for by line number, unmasked, waiting for the masked lines (see [`Terminal::rows_window`]).
pub(crate) struct RowsCopy {
    first_kept: u64,
    next: u64,
    first: u64,
    alternate: bool,
    cols: usize,
    /// The live cursor's line number and column.
    cursor: Option<(u64, usize)>,
    /// Each row's index in the text copy, its cells (wide-character spacers left out) and its wrap flag.
    rows: Vec<(usize, Vec<ShownCell>, bool)>,
}
impl RowsCopy {
    /// The `rows` reply: each row as one string per column (a character and any zero-width ones after it, `""` for
    /// the right half of a wide character); every cell whose text differs from the masked lines shows a star, a wide
    /// one two.
    pub(crate) fn masked(self, lines: &[String], unmasked: bool) -> serde_json::Value {
        let rows: Vec<serde_json::Value> = self
            .rows
            .iter()
            .enumerate()
            .map(|(place, (index, cells, wrapped))| {
                let safe = lines.get(*index).map_or(&[][..], |line| line.as_bytes());
                let mut byte = 0;
                let mut shown = vec![String::new(); self.cols];
                for cell in cells {
                    let len = cell.text.len();
                    let hidden = !unmasked && safe.get(byte..byte + len) != Some(cell.text.as_bytes());
                    byte += len;
                    if hidden {
                        shown[cell.col] = "*".into();
                        if cell.wide && cell.col + 1 < self.cols {
                            shown[cell.col + 1] = "*".into();
                        }
                    } else {
                        shown[cell.col] = cell.text.clone();
                    }
                }
                serde_json::json!({"line": self.first + place as u64, "cells": shown, "wrapped": wrapped})
            })
            .collect();
        let cursor = self.cursor.map(|(line, col)| serde_json::json!({"line": line, "col": col}));
        serde_json::json!({"first_kept": self.first_kept, "next": self.next, "cursor": cursor,
            "alternate": self.alternate, "rows": rows})
    }
}
fn color_source(color: Color) -> ColorSource {
    match color {
        Color::Spec(_) => ColorSource::Truecolor,
        Color::Indexed(index) => ColorSource::Indexed(index),
        Color::Named(name) if (name as usize) < 256 => ColorSource::Indexed(name as u8),
        Color::Named(_) => ColorSource::Default,
    }
}
/// The snapshot's STYLE_* bits for one cell's flags.
fn style_bits(flags: Flags) -> u8 {
    let bit = |flag: Flags, style: u8| if flags.intersects(flag) { style } else { 0 };
    bit(Flags::BOLD, crate::STYLE_BOLD)
        | bit(Flags::DIM, crate::STYLE_FAINT)
        | bit(Flags::ITALIC, crate::STYLE_TERMINAL_ITALIC)
        | bit(Flags::UNDERLINE | Flags::DOTTED_UNDERLINE | Flags::DASHED_UNDERLINE, crate::STYLE_UNDERLINE)
        | bit(Flags::DOUBLE_UNDERLINE, crate::STYLE_DOUBLE_UNDERLINE)
        | bit(Flags::UNDERCURL, crate::STYLE_UNDERCURL)
        | bit(Flags::STRIKEOUT, crate::STYLE_STRIKEOUT)
}

fn color(c: Color, foreground: bool) -> [u8; 3] {
    match c {
        Color::Spec(rgb) => [rgb.r, rgb.g, rgb.b],
        Color::Named(n) => indexed(n as usize, foreground),
        Color::Indexed(i) => indexed(i as usize, foreground),
    }
}
fn indexed(i: usize, foreground: bool) -> [u8; 3] {
    const PALETTE: [[u8; 3]; 16] = [
        [0, 0, 0],
        [255, 0, 0],
        [0, 205, 0],
        [205, 205, 0],
        [0, 0, 238],
        [205, 0, 205],
        [0, 205, 205],
        [229, 229, 229],
        [127, 127, 127],
        [255, 0, 0],
        [0, 255, 0],
        [255, 255, 0],
        [92, 92, 255],
        [255, 0, 255],
        [0, 255, 255],
        [255, 255, 255],
    ];
    match i {
        0..=15 => PALETTE[i],
        16..=231 => {
            let v = i - 16;
            let f = |x: usize| if x == 0 { 0 } else { 55 + x as u8 * 40 };
            [f(v / 36), f(v / 6 % 6), f(v % 6)]
        }
        232..=255 => [8 + (i as u8 - 232) * 10; 3],
        256 | 258 => [229, 229, 229],
        257 => [0, 0, 0],
        _ => {
            if foreground {
                [229, 229, 229]
            } else {
                [0, 0, 0]
            }
        }
    }
}
pub fn fixture() -> TerminalSnapshot {
    let mut t = Terminal::new(24, 80);
    t.feed("", "\x1b[31m█\x1b[?25l".as_bytes());
    t.snapshot()
}

/// The cell size images are laid out with until the window sends its own, in logical pixels (Kitty's default).
const DEFAULT_CELL: (f32, f32) = (10.0, 20.0);
/// Notifications a program may queue before the tab takes them (it takes them after every read of output).
const MAX_PENDING_NOTICES: usize = 16;
/// A notification's OSC payload longer than this is dropped whole: real ones are a line or two.
const MAX_NOTICE_PAYLOAD: usize = 1000;
/// A title or body is cut to this many characters.
const MAX_NOTICE_CHARS: usize = 200;

/// The notification an OSC sequence carries, as (title, body): OSC 9 (`9;BODY`, the title left empty) or OSC 777
/// (`777;notify;TITLE;BODY`). None for any other OSC, for OSC 9's numbered subcommands (`9;4;...` is a progress
/// report, and ConEmu numbers its others the same way), for text that is not UTF-8, for an oversized payload and for
/// an empty body. Control characters and bidirectional marks are taken out, so the text cannot reorder or move what
/// is drawn around it, and each part is cut to MAX_NOTICE_CHARS.
fn program_notice(params: &[&[u8]]) -> Option<(String, String)> {
    if params.iter().map(|param| param.len() + 1).sum::<usize>() > MAX_NOTICE_PAYLOAD {
        return None;
    }
    let text = |parts: &[&[u8]]| -> Option<String> {
        let joined = std::str::from_utf8(&parts.join(&b';')).ok()?.to_owned();
        let clean: String = joined
            .chars()
            .filter(|c| !c.is_control() && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            .take(MAX_NOTICE_CHARS)
            .collect();
        Some(clean.trim().to_owned())
    };
    let (title, body) = match params {
        [b"9", first, ..] if !first.is_empty() && first.iter().all(u8::is_ascii_digit) => return None,
        [b"9", rest @ ..] => (String::new(), text(rest)?),
        [b"777", b"notify", title, rest @ ..] => (text(&[*title])?, text(rest)?),
        _ => return None,
    };
    (!body.is_empty()).then_some((title, body))
}

/// Logical-line view of the retained grid used to carry anchors across a resize.
struct LogicalLayout { evicted: u64, starts: Vec<u64>, cursor: usize }
impl LogicalLayout {
    /// Where an anchor's cell sits, for carrying it across a reflow: its logical line (as a
    /// distance above the cursor's) and how many cells into that line it is at `cols`
    /// columns. None for a line no longer retained or below the cursor's.
    fn place(&self, line: u64, column: usize, cols: usize) -> Option<(usize, usize)> {
        let row = line.checked_sub(self.evicted)?;
        let index = self.starts.partition_point(|start| *start <= row).checked_sub(1)?;
        let distance = self.cursor.checked_sub(index)?;
        let rows_in = usize::try_from(row - self.starts[index]).ok()?;
        Some((distance, rows_in * cols + column))
    }
    /// The line and column a placed cell lands on at `cols` columns, if its logical line still
    /// has that many cells' worth of rows (a cell past the line's last row is not carried).
    fn find(&self, (distance, cells): (usize, usize), cols: usize) -> Option<(u64, usize)> {
        let index = self.cursor.checked_sub(distance)?;
        let start = *self.starts.get(index)?;
        let row = start + u64::try_from(cells.checked_div(cols)?).ok()?;
        if self.starts.get(index + 1).is_some_and(|next| row >= *next) {
            return None;
        }
        Some((self.evicted + row, cells % cols))
    }
}

#[cfg(test)]
mod title_tests {
    use super::Terminal;

    /// OSC 0 and OSC 2 set the window title the server keeps for the pane, the later one replacing the earlier.
    #[test]
    fn the_title_a_program_sets_is_kept() {
        let mut terminal = Terminal::new(24, 80);
        assert_eq!(terminal.title(), None);
        terminal.feed("", b"\x1b]0;cargo-watch\x07");
        assert_eq!(terminal.title().as_deref(), Some("cargo-watch"));
        terminal.feed("", b"\x1b]2;make serve\x1b\\");
        assert_eq!(terminal.title().as_deref(), Some("make serve"));
    }
}

#[cfg(test)]
mod held_output_tests {
    use super::{Terminal, ansi};
    use std::time::Instant;

    /// The terminal's text, blank rows left out.
    fn shown(terminal: &Terminal) -> Vec<String> {
        let rows = terminal.text_context().2;
        rows.iter().map(|row| row.trim_end().to_owned()).filter(|row| !row.is_empty()).collect()
    }

    #[test]
    fn an_update_without_an_end_shows_at_its_limit() {
        let mut terminal = Terminal::new(5, 20);
        terminal.feed("", b"before\r\n\x1b[?2026hheld");
        assert_eq!(shown(&terminal), ["before"]);
        let until = terminal.held_until().expect("output is held back");
        assert!(until <= Instant::now() + ansi::SYNC_UPDATE_TIMEOUT);
        // Beginning it again without an end gives it no more time.
        std::thread::sleep(std::time::Duration::from_millis(5));
        terminal.feed("", b" more\x1b[?2026h and more");
        assert_eq!(terminal.held_until(), Some(until));
        terminal.release_held(&|_, _, _| true);
        assert_eq!(shown(&terminal), ["before", "held more and more"]);
        assert_eq!(terminal.held_until(), None);
        // The end comes late, then ordinary output.
        terminal.feed("", b"\x1b[?2026l\r\nafter");
        assert_eq!(shown(&terminal), ["before", "held more and more", "after"]);
    }

    #[test]
    fn an_update_right_after_another_has_its_own_time() {
        let mut terminal = Terminal::new(5, 20);
        terminal.feed("", b"\x1b[?2026hone");
        let first = terminal.held_until().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        terminal.feed("", b"\x1b[?2026l\x1b[?2026h\r\ntwo");
        assert_eq!(shown(&terminal), ["one"]);
        assert!(terminal.held_until().unwrap() > first);
        terminal.feed("", b"\x1b[?2026l");
        assert_eq!(shown(&terminal), ["one", "two"]);
        assert_eq!(terminal.held_until(), None);
    }

    #[test]
    fn shell_marks_in_an_update_count_when_its_limit_ends_it() {
        let mut terminal = Terminal::new(5, 20);
        terminal.feed("", b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07\x1b[?2026hout\r\n\x1b]133;D;3\x07\x1b]133;A\x07$ \x1b]133;B\x07");
        assert!(terminal.command_running());
        terminal.release_held(&|_, _, _| true);
        assert!(!terminal.command_running());
        assert!(terminal.prompt_waiting());
    }

    #[test]
    fn output_held_back_is_no_change() {
        let mut terminal = Terminal::new(5, 20);
        terminal.feed("", b"before");
        let before = terminal.generation;
        // The marks cut anywhere, one byte at a time.
        for byte in b"\x1b[?2026h\x1b[Hone two" {
            terminal.feed("", &[*byte]);
        }
        assert_eq!((terminal.generation, terminal.told()), (before, before));
        for byte in b"\x1b[?2026l" {
            terminal.feed("", &[*byte]);
        }
        assert_eq!((terminal.generation, terminal.told()), (before + 1, before + 1));
        // What comes before the mark in the same piece shows at once.
        terminal.feed("", b"!\x1b[?2026hheld");
        assert_eq!(terminal.told(), before + 2);
    }

    #[test]
    fn a_large_output_is_told_once_with_its_rest() {
        let mut terminal = Terminal::new(5, 20);
        let large = [b'x'; super::LARGE_PIECE];
        terminal.feed("", &large);
        assert_eq!((terminal.generation, terminal.told()), (1, 0));
        // Small pieces belong to it as well.
        terminal.feed("", b"\r\n");
        terminal.feed("", b"rest");
        assert_eq!((terminal.generation, terminal.told()), (3, 0));
        std::thread::sleep(super::REST_WAIT);
        assert_eq!(terminal.told(), 3);
        // A small output of its own waits for nothing.
        terminal.feed("", b"k");
        assert_eq!((terminal.told(), terminal.untold_until()), (4, None));
        terminal.feed("", &large);
        assert_eq!(terminal.told(), 4);
        std::thread::sleep(super::REST_WAIT);
        assert_eq!(terminal.told(), 5);
        // In a flood the next large piece begins a new wait, and the windows are woken for the one that ran out.
        let woken_for = terminal.woken_for();
        terminal.feed("", &large);
        assert_eq!((woken_for, terminal.told(), terminal.generation), (4, 5, 6));
    }
}
