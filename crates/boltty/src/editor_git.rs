//! The editor's git marks (editor-plan.md section 7, step G): the buffer's lines against HEAD's, as the gutter's 3 px
//! bar (added, changed, removed) and entries in the marks column, and Ctrl+K Ctrl+R (VS Code's "Revert Selected
//! Ranges"), which puts back HEAD's lines for every mark the selections touch as one undo step.
//!
//! HEAD's blob is read once when the file opens (and again after a reload) through boltty-git: gix, raw bytes, no
//! program run, whatever the repository's configuration names. The marks follow the buffer after each change.

use std::ops::Range;

use boltty_git::{ChangeKind, LineChange, Repo, line_hunks};

use super::*;

/// A file's HEAD and the marks of the buffer against it.
pub(super) struct Head {
    bytes: Vec<u8>,
    /// Each mark with the range of HEAD's lines it replaces.
    hunks: Vec<(LineChange, Range<usize>)>,
    /// Ctrl+K pressed: the next Ctrl+R reverts.
    chord: bool,
}

impl Head {
    /// HEAD's blob for `path`, or None outside a work tree, for a file HEAD lacks, or with `editor_git_marks` off.
    pub(super) fn load(path: &Path, text: &str) -> Option<Self> {
        let repo = Repo::discover(path)?;
        let bytes = repo.head_bytes(path).ok().flatten()?;
        let hunks = line_hunks(&bytes, text);
        Some(Self {
            bytes,
            hunks,
            chord: false,
        })
    }
}

/// One bar in the gutter: the mark's kind and recorded line, and its place in logical px below the gutter's top.
pub(super) struct GitBar {
    kind: ChangeKind,
    line: usize,
    top: f32,
    height: f32,
}

impl GitBar {
    /// The bar in editor-gutter's "git_bars" field, in device px.
    pub(super) fn record(&self, scale: f32) -> Value {
        json!({
            "kind": kind_name(self.kind),
            "line": self.line,
            "top": (self.top * scale).round() as i64,
            "height": (self.height * scale).round() as i64,
        })
    }
}

/// The record's name for a mark's kind.
fn kind_name(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "add",
        ChangeKind::Changed => "mod",
        ChangeKind::Deleted => "del",
    }
}

/// The 1-based line a mark is recorded at: its first line, or for a removal the line after which lines went.
fn mark_line(change: &LineChange) -> usize {
    if change.kind == ChangeKind::Deleted {
        change.start
    } else {
        change.start + 1
    }
}

impl Tab {
    /// The marks again, after an edit or a reload.
    pub(super) fn refresh_git(&mut self) {
        if let Some(head) = &mut self.git {
            head.hunks = line_hunks(&head.bytes, self.editor.text());
        }
    }
}

impl EditorView {
    /// editor-gutter's "git" field: the active file's marks, in line order.
    pub(super) fn git_record(&self) -> Value {
        let Some(head) = &self.tab().git else {
            return Value::Array(Vec::new());
        };
        Value::Array(
            head.hunks
                .iter()
                .map(|(change, _)| json!({"kind": kind_name(change.kind), "line": mark_line(change), "count": change.count}))
                .collect(),
        )
    }

    /// The git marks' entries in editor-marks, at their place in the column (`top` and `height` its box, `count`
    /// the file's lines, in logical px; `scale` to device px).
    pub(super) fn git_mark_records(
        &self,
        top: f32,
        height: f32,
        count: usize,
        scale: f32,
    ) -> Vec<Value> {
        let Some(head) = &self.tab().git else {
            return Vec::new();
        };
        head.hunks
            .iter()
            .map(|(change, _)| {
                let y = top + height * change.start as f32 / count.max(1) as f32;
                json!({"kind": kind_name(change.kind), "line": mark_line(change), "top": (y * scale).round() as i64})
            })
            .collect()
    }

    /// Where the gutter's 3 px bars stand: one per mark that has a drawn line, its place in logical px below the
    /// gutter's top. `drawn` are the lines on screen from the top (folded ones left out), `line` a row's height and
    /// `start` the first row's top. A change is as tall as its drawn lines; a removal is a short wedge across the
    /// boundary between two lines. A mark whose lines are all folded away has none.
    pub(super) fn git_bars(&self, drawn: &[usize], line: f32, start: f32) -> Vec<GitBar> {
        let Some(head) = &self.tab().git else {
            return Vec::new();
        };
        // The planted fault: bars placed by line number, as if nothing were folded.
        let by_number = self.faults.is("bars-ignore-folds");
        head.hunks
            .iter()
            .filter_map(|(change, _)| {
                let deleted = change.kind == ChangeKind::Deleted;
                let (row, rows) = if by_number {
                    (
                        change.start.checked_sub(*drawn.first()?)?,
                        change.count,
                    )
                } else if deleted {
                    // Above the line after the removal, or below the one before it when that line is not drawn.
                    let below = drawn.iter().position(|&n| n == change.start);
                    let above = || drawn.iter().position(|&n| n + 1 == change.start);
                    (below.or_else(|| above().map(|row| row + 1))?, 0)
                } else {
                    let lines = change.start..change.start + change.count;
                    let first = drawn.iter().position(|n| lines.contains(n))?;
                    let rows = drawn[first..].iter().take_while(|&&n| lines.contains(&n));
                    (first, rows.count())
                };
                let top = start + row as f32 * line;
                let (top, height) = if deleted {
                    (top - line / 6.0, line / 3.0)
                } else {
                    (top, rows as f32 * line)
                };
                Some(GitBar {
                    kind: change.kind,
                    line: mark_line(change),
                    top,
                    height: height.max(1.0),
                })
            })
            .collect()
    }

    /// The bars drawn: green for added lines, blue for changed ones, red where lines were removed.
    pub(super) fn git_bar(&self, bars: &[GitBar]) -> Vec<AnyElement> {
        let palette = &self.palette;
        bars.iter()
            .map(|bar| {
                let colour_of = match bar.kind {
                    ChangeKind::Added => palette.ansi[2],
                    ChangeKind::Changed => palette.ansi[4],
                    ChangeKind::Deleted => palette.ansi[1],
                };
                div()
                    .absolute()
                    .left_0()
                    .w(px(t::EDITOR_GIT_BAR_WIDTH))
                    .top(px(bar.top))
                    .h(px(bar.height))
                    .bg(colour(colour_of))
                    .into_any_element()
            })
            .collect()
    }

    /// The git marks' ticks in the marks column, where each sits in the file (`count` its lines), as the find
    /// marks are drawn: green added, blue changed, red removed. The planted `git-ticks-missing` draws none.
    pub(super) fn git_ticks(&self, count: usize) -> Vec<AnyElement> {
        let Some(head) = &self.tab().git else {
            return Vec::new();
        };
        if self.faults.git_ticks_missing() {
            return Vec::new();
        }
        let palette = &self.palette;
        head.hunks
            .iter()
            .map(|(change, _)| {
                let colour_of = match change.kind {
                    ChangeKind::Added => palette.ansi[2],
                    ChangeKind::Changed => palette.ansi[4],
                    ChangeKind::Deleted => palette.ansi[1],
                };
                div()
                    .absolute()
                    .left(px(t::EDITOR_MARK_LEFT))
                    .right(px(t::EDITOR_MARK_RIGHT))
                    .top(gpui::relative(change.start as f32 / count.max(1) as f32))
                    .h(px(t::EDITOR_MARK_HEIGHT))
                    .rounded(px(t::EDITOR_MARK_RADIUS))
                    .bg(colour(colour_of))
                    .into_any_element()
            })
            .collect()
    }

    /// Ctrl+K then Ctrl+R: the git revert. Ctrl+K arms it (and goes on to the editor's own chord); Ctrl+R with it
    /// armed reverts, after the editor has had the key to end its chord. True when the key was the revert.
    pub(super) fn git_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let keystroke = &event.keystroke;
        let m = &keystroke.modifiers;
        let tab = self.tab_mut();
        let Some(head) = &mut tab.git else {
            return false;
        };
        if m.control && !m.shift && !m.alt && keystroke.key == "k" {
            head.chord = true;
            return false;
        }
        if !std::mem::take(&mut head.chord) {
            return false;
        }
        if !(m.control && keystroke.key == "r") {
            return false;
        }
        // The editor's Ctrl+K chord ends with this key (it knows no Ctrl+K Ctrl+R and does nothing with it).
        tab.editor.key("ctrl+r");
        self.git_revert(cx);
        true
    }

    /// Puts back HEAD's lines for every mark a selection's lines touch, as one undo step.
    fn git_revert(&mut self, cx: &mut Context<Self>) {
        let whole = self.faults.revert_whole_file();
        let tab = self.tab_mut();
        let Some(head) = &tab.git else { return };
        let rope = tab.editor.document().rope();
        let newline = tab.editor.text_newline();
        let head_text = String::from_utf8_lossy(&head.bytes).into_owned();
        let head_lines: Vec<&str> = head_text.split_inclusive('\n').collect();
        let edits: Vec<(Range<usize>, String)> = if whole {
            // The planted fault: HEAD's whole file comes back.
            vec![(0..rope.len_bytes(), head_text.clone())]
        } else {
            let selected: Vec<(usize, usize)> = tab
                .editor
                .selections()
                .iter()
                .map(|&(anchor, head)| {
                    let (start, end) = (anchor.min(head), anchor.max(head));
                    (rope.char_to_line(start), rope.char_to_line(end))
                })
                .collect();
            let line_byte = |line: usize| {
                if line >= rope.len_lines() {
                    rope.len_bytes()
                } else {
                    rope.line_to_byte(line)
                }
            };
            head.hunks
                .iter()
                .filter(|(change, _)| {
                    let (first, last) = match change.kind {
                        // A removal touches the lines on either side of where it was.
                        ChangeKind::Deleted => (change.start.saturating_sub(1), change.start),
                        _ => (change.start, change.start + change.count.max(1) - 1),
                    };
                    selected.iter().any(|&(a, b)| a <= last && first <= b)
                })
                .map(|(change, old)| {
                    let range = line_byte(change.start)..line_byte(change.start + change.count);
                    let text: String = head_lines
                        .get(old.clone())
                        .unwrap_or_default()
                        .iter()
                        .map(|line| {
                            if line.ends_with('\n') {
                                (*line).to_owned()
                            } else {
                                format!("{line}{newline}")
                            }
                        })
                        .collect();
                    (range, text)
                })
                .collect()
        };
        if !edits.is_empty() && tab.editor.replace_bytes(&edits) {
            tab.refresh_git();
            self.changed(cx);
        }
    }
}
