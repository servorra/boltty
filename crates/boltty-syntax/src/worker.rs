//! Parsing on a thread of its own, from the buffer's rope, so typing never waits for a parse.
//!
//! The window hands the worker each new rope with the edits since the last one (`update`) and returns at once; the
//! rope is shared, not copied. The worker replays the edits on its newest tree and re-parses incrementally. A newer
//! update cancels a parse still running, so the worker only ever finishes the parse for the newest text it has.

use std::{
    ops::{ControlFlow, Range},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use boltty_edit::{Rope, TextEdit};
use tree_sitter::{Node, ParseOptions, ParseState, Parser, Point, Tree};

use crate::{Language, Span, collect, faults, grammar, input_edit, paint, short_pieces, too_big};

/// The newest tree the worker has, with the version and the text it was parsed from.
#[derive(Clone)]
struct Parsed {
    version: u64,
    tree: Option<Tree>,
    rope: Rope,
}

struct State {
    /// The newest text asked for, not yet parsed.
    job: Option<(u64, Rope)>,
    /// Under the planted fault `no-cancel`: every text asked for, parsed in turn, as a worker that never cancels does.
    queue: std::collections::VecDeque<(u64, Rope)>,
    /// The edits since `parsed`'s text, each with the version that brought it, oldest first.
    edits: Vec<(u64, TextEdit)>,
    parsed: Option<Parsed>,
}

struct Shared {
    lang: Language,
    state: Mutex<State>,
    changed: Condvar,
    /// The newest version asked for: a parse for an older one stops.
    latest: AtomicU64,
    stop: AtomicBool,
    finished: AtomicU64,
}

/// A parse thread for one document.
pub struct ParseWorker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl ParseWorker {
    /// Starts the thread and its first parse, of `rope` as version 0.
    pub fn spawn(lang: Language, rope: Rope) -> Self {
        let shared = Arc::new(Shared {
            lang,
            state: Mutex::new(State {
                job: Some((0, rope)),
                queue: std::collections::VecDeque::new(),
                edits: Vec::new(),
                parsed: None,
            }),
            changed: Condvar::new(),
            latest: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            finished: AtomicU64::new(0),
        });
        let worker = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name("boltty-parse".into())
            .spawn(move || run(&worker))
            .ok();
        Self { shared, thread }
    }

    /// Hands the worker a newer text, `version`, with the edits since the last update; returns at once.
    pub fn update(&self, version: u64, rope: Rope, edits: Vec<TextEdit>) {
        let shared = &self.shared;
        let mut state = shared.state.lock().unwrap();
        state
            .edits
            .extend(edits.into_iter().map(|edit| (version, edit)));
        if faults::on("parse-on-window") {
            // The planted fault: the re-parse runs here, on the caller's thread.
            drop(state);
            shared.latest.store(version, Ordering::Release);
            let mut parser = Parser::new();
            let _ = parser.set_language(&grammar(shared.lang).language);
            let (old, applied) = edited_tree(&shared.state.lock().unwrap(), version);
            let tree = parse_rope(&mut parser, &rope, old.as_ref(), || false);
            let mut state = shared.state.lock().unwrap();
            state.edits.drain(..applied);
            state.parsed = Some(Parsed {
                version,
                tree,
                rope,
            });
            shared.changed.notify_all();
            return;
        }
        if faults::on("no-cancel") {
            state.queue.push_back((version, rope));
        } else {
            state.job = Some((version, rope));
        }
        shared.latest.store(version, Ordering::Release);
        shared.changed.notify_all();
    }

    /// Waits up to `timeout` for the tree of `version` (or a newer one); true once it is in.
    pub fn wait_for(&self, version: u64, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut state = self.shared.state.lock().unwrap();
        loop {
            if state.parsed.as_ref().is_some_and(|p| p.version >= version) {
                return true;
            }
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            state = self
                .shared
                .changed
                .wait_timeout(state, deadline - now)
                .unwrap()
                .0;
        }
    }

    /// The version of the newest tree, if any.
    pub fn version(&self) -> Option<u64> {
        self.shared
            .state
            .lock()
            .unwrap()
            .parsed
            .as_ref()
            .map(|p| p.version)
    }

    /// How many parses ran to their end (a cancelled one does not count).
    pub fn finished_parses(&self) -> u64 {
        self.shared.finished.load(Ordering::Acquire)
    }

    /// The newest tree as an S-expression.
    pub fn sexp(&self) -> Option<String> {
        let parsed = self.shared.state.lock().unwrap().parsed.clone()?;
        parsed.tree.map(|tree| tree.root_node().to_sexp())
    }

    /// Coloured runs inside `range` (bytes of the newest tree's text), as `Syntax::spans` gives them.
    pub fn spans(&self, range: Range<usize>) -> Vec<Span> {
        let Some(Parsed {
            tree: Some(tree),
            rope,
            ..
        }) = self.shared.state.lock().unwrap().parsed.clone()
        else {
            return Vec::new();
        };
        let len = rope.len_bytes();
        let range = range.start.min(len)..range.end.min(len);
        if range.is_empty() {
            return Vec::new();
        }
        let line_of = |at: usize| {
            let line = rope.byte_to_line(at);
            let start = rope.line_to_byte(line);
            let end = if line + 1 < rope.len_lines() {
                rope.line_to_byte(line + 1) - 1
            } else {
                len
            };
            start..end
        };
        let pieces = short_pieces(range.clone(), line_of);
        let source = |node: Node| {
            rope.byte_slice(node.byte_range())
                .chunks()
                .map(str::as_bytes)
                .collect::<Vec<_>>()
                .into_iter()
        };
        let mut layer = Vec::new();
        for piece in &pieces {
            layer.extend(collect(
                grammar(self.shared.lang),
                &tree,
                source,
                piece.clone(),
            ));
        }
        paint(layer, &pieces, range)
    }
}

impl Drop for ParseWorker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.latest.fetch_add(1, Ordering::AcqRel);
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The newest tree with the edits up to `version` replayed on it, and how many edits that was.
fn edited_tree(state: &State, version: u64) -> (Option<Tree>, usize) {
    let applied = state
        .edits
        .iter()
        .take_while(|(v, _)| *v <= version)
        .count();
    let tree = state
        .parsed
        .as_ref()
        .and_then(|p| p.tree.clone())
        .map(|mut tree| {
            for (_, edit) in &state.edits[..applied] {
                tree.edit(&input_edit(edit));
            }
            tree
        });
    (tree, applied)
}

fn parse_rope(
    parser: &mut Parser,
    rope: &Rope,
    old: Option<&Tree>,
    cancelled: impl Fn() -> bool,
) -> Option<Tree> {
    if too_big(rope.len_bytes()) {
        return None;
    }
    let len = rope.len_bytes();
    let mut read = |byte: usize, _: Point| -> &[u8] {
        if byte >= len {
            return &[];
        }
        let (chunk, start, _, _) = rope.chunk_at_byte(byte);
        &chunk.as_bytes()[byte - start..]
    };
    let mut progress = |_: &ParseState| {
        if cancelled() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    parser.reset();
    parser.parse_with_options(
        &mut read,
        old,
        Some(ParseOptions::new().progress_callback(&mut progress)),
    )
}

fn run(shared: &Shared) {
    let mut parser = Parser::new();
    if parser.set_language(&grammar(shared.lang).language).is_err() {
        return;
    }
    loop {
        let (version, rope, old, applied) = {
            let mut state = shared.state.lock().unwrap();
            loop {
                if shared.stop.load(Ordering::Acquire) {
                    return;
                }
                if state.job.is_some() || !state.queue.is_empty() {
                    break;
                }
                state = shared.changed.wait(state).unwrap();
            }
            let (version, rope) = match state.job.take() {
                Some(job) => job,
                None => state.queue.pop_front().unwrap_or((0, Rope::new())),
            };
            let (old, applied) = edited_tree(&state, version);
            (version, rope, old, applied)
        };
        let no_cancel = faults::on("no-cancel");
        let cancelled = || !no_cancel && shared.latest.load(Ordering::Acquire) != version;
        let big = too_big(rope.len_bytes());
        let tree = parse_rope(&mut parser, &rope, old.as_ref(), cancelled);
        if tree.is_none() && !big {
            // Cancelled by a newer version: its job is already waiting.
            continue;
        }
        let mut state = shared.state.lock().unwrap();
        state.edits.drain(..applied);
        state.parsed = Some(Parsed {
            version,
            tree,
            rope,
        });
        shared.finished.fetch_add(1, Ordering::AcqRel);
        shared.changed.notify_all();
    }
}
