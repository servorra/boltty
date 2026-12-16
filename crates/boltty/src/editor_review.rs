//! An agent's change under review in the editor pane (editor-plan.md, step R): the review bar, one band per hunk of
//! the active file with Accept and Reject, F7 and Shift+F7 through the hunks of every file, and the file-changed
//! bar the pane shows when a file changes on disk.
//!
//! The window hands the pane the hunks ([`EditorView::start_review`]); the pane proposes each in its file's buffer,
//! so the hunk follows the person's edits and goes stale when one touches it. Accepting an asked edit's hunk puts
//! its new lines in the buffer, rejecting one already on disk puts the old lines back, each as one undo step;
//! nothing is written until the person saves. Once every hunk of an edit is decided the pane says so
//! ([`EditorEvent::ReviewDecided`]) and the window answers the agent.

use std::{cell::RefCell, collections::HashMap, time::Duration};

use boltty_edit::{HunkState, NonUtf8, Open};
use boltty_state::agent_review::{Decision, bar_text, position_text};
use gpui::{ElementId, StatefulInteractiveElement, Task};

use super::*;
use crate::controls::Group;

/// Control ids: 100 per pane: the bar's two buttons, the file-changed bar's two, then two per hunk band.
const REVIEW_IDS: u32 = 28_000;
const MAX_BANDS: usize = 44;
/// How often the open files are compared with the disk.
const DISK_POLL: Duration = Duration::from_millis(500);
const DISK_CHANGED: &str = "The file changed on disk.";
/// A save refused after Keep mine: it would overwrite what the other writer put there.
pub(super) const SAVE_REFUSED: &str =
    "The file changed on disk: Reload to take it, or save again after Reload.";

/// One hunk of an agent's edit, as the window gives it.
#[derive(Clone, Debug)]
pub struct ReviewHunk {
    pub path: PathBuf,
    /// The edit (tool call) it belongs to.
    pub edit: String,
    /// The agent already wrote the edit: the buffer holds the new lines, and the hunk proposes the old ones back.
    pub on_disk: bool,
    pub old: Vec<String>,
    pub new: Vec<String>,
    /// The first buffer line (from 0) the hunk covers: its old lines for an asked edit, its new lines on disk.
    pub line: usize,
}

struct Item {
    hunk: ReviewHunk,
    /// The proposal's id in its buffer, while it is pending there.
    proposal: Option<u64>,
    decided: Option<Decision>,
}

/// The review the pane shows.
pub struct Review {
    agent: String,
    edits: usize,
    files: usize,
    items: Vec<Item>,
    current: usize,
    /// The current hunk's band has the keyboard: Enter accepts, Esc rejects.
    focused: bool,
    /// The review is of the folder's uncommitted changes against HEAD, not of an agent's edit: its bands only offer
    /// Revert, and Enter and Esc on a band only let it go.
    uncommitted: bool,
}

/// What the pane knows about a file's bytes on disk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum DiskState {
    #[default]
    Same,
    /// Changed under unsaved edits: the bar asks Reload or Keep mine.
    Changed,
    /// Keep mine was chosen: the buffer stays, and a save is refused until Reload.
    Kept,
}

impl EditorView {
    /// Starts reviewing `hunks` (their files open as tabs of this pane): each is proposed in its buffer, and the
    /// first file's tab is shown. A hunk whose lines are not in the buffer as the diff says starts stale.
    pub fn start_review(&mut self, agent: &str, hunks: Vec<ReviewHunk>, cx: &mut Context<Self>) {
        let mut edits: Vec<&str> = hunks.iter().map(|hunk| hunk.edit.as_str()).collect();
        edits.dedup();
        let edits = edits.len();
        let mut files: Vec<&PathBuf> = hunks.iter().map(|hunk| &hunk.path).collect();
        files.dedup();
        let files = files.len();
        let mut items = Vec::new();
        for hunk in hunks {
            let proposal = self.propose(&hunk);
            items.push(Item {
                decided: proposal.is_none().then_some(Decision::Stale),
                hunk,
                proposal,
            });
        }
        if let Some(first) = items.first() {
            let path = first.hunk.path.clone();
            self.show_path(&path);
        }
        self.review = Some(Review {
            agent: agent.to_owned(),
            edits,
            files,
            items,
            current: 0,
            focused: false,
            uncommitted: false,
        });
        self.changed(cx);
    }

    /// Starts reviewing the uncommitted changes `hunks` against HEAD (their files open as tabs of this pane), the
    /// `current`-th one first. Each is proposed in its buffer as one the person wrote, so Revert puts HEAD's lines
    /// back in the buffer as one undo step and writes nothing.
    pub fn start_uncommitted_review(&mut self, hunks: Vec<ReviewHunk>, current: usize, cx: &mut Context<Self>) {
        let mut files: Vec<&PathBuf> = hunks.iter().map(|hunk| &hunk.path).collect();
        files.dedup();
        let files = files.len();
        let mut items = Vec::new();
        for hunk in hunks {
            let proposal = self.propose(&hunk);
            items.push(Item {
                decided: proposal.is_none().then_some(Decision::Stale),
                hunk,
                proposal,
            });
        }
        let current = current.min(items.len().saturating_sub(1));
        if let Some(item) = items.get(current) {
            let path = item.hunk.path.clone();
            self.show_path(&path);
        }
        self.review = Some(Review {
            agent: String::new(),
            edits: 1,
            files,
            items,
            current,
            focused: false,
            uncommitted: true,
        });
        self.changed(cx);
    }

    /// A hunk of the uncommitted changes that went stale (an edit touched it) is proposed again as soon as its lines
    /// are in the buffer as the diff says: typing a letter in a changed line and undoing it leaves the change as it
    /// was. A hunk already decided stays decided.
    fn refresh_uncommitted(&mut self) {
        let Some(review) = &self.review else { return };
        if !review.uncommitted {
            return;
        }
        let stale: Vec<usize> = (0..review.items.len())
            .filter(|&index| review.items[index].decided.is_none() && self.state_of(index) == Decision::Stale)
            .collect();
        for index in stale {
            let hunk = self.review.as_ref().map(|review| review.items[index].hunk.clone());
            if let Some(hunk) = hunk
                && let Some(id) = self.propose(&hunk)
                && let Some(review) = &mut self.review
            {
                review.items[index].proposal = Some(id);
            }
        }
    }

    /// Ends the review (Post-AI mode, or the agent gone): its bar and bands go; the buffers keep what was decided.
    pub fn end_review(&mut self, cx: &mut Context<Self>) {
        if self.review.take().is_some() {
            cx.notify();
        }
    }

    /// The hunk proposed in its file's buffer; None when the file is not open or its lines differ from the diff.
    fn propose(&mut self, hunk: &ReviewHunk) -> Option<u64> {
        let tab = self.tabs.iter_mut().find(|tab| tab.path == hunk.path)?;
        let (here, there) = if hunk.on_disk {
            (&hunk.new, &hunk.old)
        } else {
            (&hunk.old, &hunk.new)
        };
        let newline = tab.editor.text_newline();
        let rope = tab.editor.document().rope();
        if hunk.line + here.len() > rope.len_lines() {
            return None;
        }
        let start = rope.line_to_byte(hunk.line);
        let end = if hunk.line + here.len() >= rope.len_lines() {
            rope.len_bytes()
        } else {
            rope.line_to_byte(hunk.line + here.len())
        };
        let present: Vec<String> = (hunk.line..hunk.line + here.len())
            .map(|line| {
                rope.line(line)
                    .to_string()
                    .trim_end_matches(['\n', '\r'])
                    .to_owned()
            })
            .collect();
        if present != *here {
            return None;
        }
        let replacement: String = there
            .iter()
            .map(|line| format!("{line}{newline}"))
            .collect();
        tab.editor.propose(start..end, &replacement).ok()
    }

    /// Shows the tab that holds `path`, if one does.
    fn show_path(&mut self, path: &Path) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
            self.active = index;
        }
    }

    /// Where item `index` stands now: decided, or its proposal's state in the buffer.
    fn state_of(&self, index: usize) -> Decision {
        let Some(review) = &self.review else {
            return Decision::Stale;
        };
        let item = &review.items[index];
        if let Some(decided) = item.decided {
            return decided;
        }
        let pending = self
            .tabs
            .iter()
            .find(|tab| tab.path == item.hunk.path)
            .and_then(|tab| {
                tab.editor
                    .hunks()
                    .iter()
                    .find(|hunk| Some(hunk.id) == item.proposal)
                    .map(|hunk| hunk.state)
            });
        match pending {
            Some(HunkState::Pending) => Decision::Waiting,
            Some(HunkState::Accepted) => Decision::Accepted,
            Some(HunkState::Rejected) => Decision::Rejected,
            _ => Decision::Stale,
        }
    }

    /// F7 and Shift+F7 through the hunks; Enter and Esc on the band that has the keyboard. Any other key leaves the
    /// band and goes to the text. True when the key was the review's.
    pub(super) fn review_key(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The git marks' Ctrl+K Ctrl+R shares this first look at every key.
        if self.git_key(event, cx) {
            return true;
        }
        self.refresh_uncommitted();
        let Some(review) = &self.review else {
            return false;
        };
        let key = event.keystroke.key.as_str();
        let count = review.items.len();
        if key == "f7" && count > 0 {
            let back = event.keystroke.modifiers.shift;
            let current = review.current;
            // A walk through the uncommitted changes always steps; an agent's review first puts the band on the
            // change it stands at.
            let next = if !review.focused && !review.uncommitted {
                current
            } else if back {
                (current + count - 1) % count
            } else {
                (current + 1) % count
            };
            let path = review.items[next].hunk.path.clone();
            if let Some(review) = &mut self.review {
                review.current = next;
                review.focused = true;
            }
            self.show_path(&path);
            self.changed(cx);
            return true;
        }
        let focused = review.focused;
        let current = review.current;
        if focused && matches!(key, "enter" | "escape") && !event.keystroke.modifiers.control {
            if review.uncommitted {
                // These lines are the person's own work: no single key throws them away. The band lets go.
                if key == "enter" && self.faults.band_enter_reverts() {
                    self.decide(current, false, cx);
                } else if let Some(review) = &mut self.review {
                    review.focused = false;
                    cx.notify();
                }
                return true;
            }
            self.decide(current, key == "enter", cx);
            return true;
        }
        if key == "enter" && !focused && self.faults.enter_in_text_accepts() {
            // The planted fault: Enter in the text accepts the first waiting hunk as well.
            if let Some(first) = (0..count).find(|&index| self.state_of(index) == Decision::Waiting)
            {
                self.decide(first, true, cx);
            }
            return false;
        }
        if focused && let Some(review) = &mut self.review {
            review.focused = false;
            cx.notify();
        }
        false
    }

    /// Accepts or rejects item `index`: the buffer gets the hunk's new lines (an asked edit accepted) or its old
    /// ones (an edit on disk rejected) as one undo step, and nothing is written. A stale hunk can only be
    /// rejected, which leaves its buffer alone.
    fn decide(&mut self, index: usize, accepted: bool, cx: &mut Context<Self>) {
        self.refresh_uncommitted();
        let state = self.state_of(index);
        let stale_accepts = self.faults.stale_accepts();
        let Some(review) = &self.review else { return };
        let uncommitted = review.uncommitted;
        if uncommitted && state == Decision::Stale {
            // Its lines are not in the buffer as the diff says: nothing to put back.
            return;
        }
        let item = &review.items[index];
        if item.decided.is_some() || (state == Decision::Stale && accepted && !stale_accepts) {
            return;
        }
        let (path, proposal, on_disk, edit) = (
            item.hunk.path.clone(),
            item.proposal,
            item.hunk.on_disk,
            item.hunk.edit.clone(),
        );
        let decision = if accepted {
            Decision::Accepted
        } else {
            Decision::Rejected
        };
        if state == Decision::Waiting
            && let Some(id) = proposal
        {
            self.show_path(&path);
            let apply = if on_disk { !accepted } else { accepted };
            if !self.tab_mut().editor.decide(id, accepted, apply) {
                self.notice =
                    Some("This file is read-only: the change cannot be decided here.".into());
                cx.notify();
                return;
            }
            if apply && on_disk && (self.faults.reject_writes_disk() || (uncommitted && self.faults.revert_writes_disk())) {
                // The planted fault: the old lines go straight to the file.
                let _ = self.tab_mut().editor.save();
            }
        }
        let Some(review) = &mut self.review else {
            return;
        };
        review.items[index].decided = Some(decision);
        let of_edit: Vec<Option<Decision>> = review
            .items
            .iter()
            .filter(|item| item.hunk.edit == edit)
            .map(|item| item.decided)
            .collect();
        if let Some(next) = (0..review.items.len())
            .map(|step| (index + 1 + step) % review.items.len())
            .find(|&at| review.items[at].decided.is_none())
        {
            review.current = next;
        }
        review.focused = false;
        if of_edit.iter().all(Option::is_some) {
            let all = of_edit
                .iter()
                .all(|decided| *decided == Some(Decision::Accepted));
            cx.emit(EditorEvent::ReviewDecided {
                edit,
                accepted: all,
            });
        }
        self.changed(cx);
    }

    /// Accept all (the hunks that are not stale) or Reject all, in order.
    fn decide_all(&mut self, accepted: bool, cx: &mut Context<Self>) {
        let count = self.review.as_ref().map_or(0, |review| review.items.len());
        for index in 0..count {
            let state = self.state_of(index);
            if state == Decision::Waiting || (state == Decision::Stale && !accepted) {
                self.decide(index, accepted, cx);
            }
        }
    }

    /// The review bar and the active file's hunk bands, or None (their landmarks then written absent).
    pub(super) fn review_rows(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record().clone();
        let path = self.tab().path.clone();
        let drawn = self.review.as_ref().map(|review| {
            let states: Vec<Decision> = (0..review.items.len())
                .map(|index| self.state_of(index))
                .collect();
            (
                review.agent.clone(),
                review.edits,
                review.files,
                review.current,
                review.focused,
                states,
                review.uncommitted,
            )
        });
        let Some((agent, edits, files, current, focused, states, uncommitted)) = drawn else {
            record.landmark_absent("editor-review-bar", self.slot);
            for index in 0..MAX_BANDS {
                record.landmark_absent("editor-hunk", band_index(self.slot, index));
            }
            return None;
        };
        let ids = REVIEW_IDS + 100 * self.slot;
        let stale = states.contains(&Decision::Stale);
        let text = if uncommitted { "Uncommitted changes".to_owned() } else { bar_text(&agent, edits, files) };
        let position = if uncommitted {
            format!("{} of {} \u{b7} against HEAD", current + 1, states.len())
        } else {
            position_text(&states, current)
        };
        // When the bar is narrow the position words give way first, to their numbers form with the whole words as a
        // tooltip; only then is the text cut. The room is the last drawn one: a change of it draws again at once.
        let drawn_text = escaped(&text);
        let (shrunk, room) = (
            review_position_shrinks(&self.faults, window, &drawn_text, &position, self.review_room.get()),
            self.review_room.clone(),
        );
        let position_shown = if shrunk { position_numbers(&position) } else { position.clone() };
        let tooltip = (shrunk && !self.faults.is("review-position-no-tooltip")).then(|| position.clone());
        let mut fields = serde_json::Map::new();
        fields.insert("position".into(), json!(position));
        fields.insert("position_shown".into(), json!(position_shown));
        fields.insert("position_tooltip".into(), json!(tooltip.clone().unwrap_or_default()));
        record.set_landmark_fields("editor-review-bar", self.slot, fields);
        let lose_labels = self.faults.is("review-buttons-lose-labels");
        let accept_label = if stale {
            "Accept all others"
        } else {
            "Accept all"
        };
        let entity = cx.entity();
        let mut reject_all = Control::new(Kind::Button, ids, "Reject all")
            .group(Group::horizontal("editor-review-bar"))
            .on_click(move |_, cx| entity.update(cx, |this, cx| this.decide_all(false, cx)));
        let entity = cx.entity();
        let mut accept_all = Control::new(Kind::Button, ids + 1, accept_label)
            .primary()
            .group(Group::horizontal("editor-review-bar"))
            .on_click(move |_, cx| entity.update(cx, |this, cx| this.decide_all(true, cx)));
        // The planted `review-buttons-lose-labels` lets the buttons give way with the text, their labels cut.
        if lose_labels {
            reject_all = reject_all.shrinks();
            accept_all = accept_all.shrinks();
        }
        let mut position_words = div()
            .id(ElementId::NamedInteger("editor-review-position".into(), u64::from(self.slot)))
            .relative()
            .flex_none()
            .text_color(paint(self.colors.muted_foreground, 1.0))
            .child(position_shown)
            .child(record.landmark_box_field("editor-review-bar", self.slot, "position_box"));
        if let Some(words) = tooltip {
            position_words = position_words.tooltip(crate::controls::tip_for(words.into(), &self.colors, record.clone()));
        }
        let mut words = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .child(review_text(
                drawn_text.clone(),
                record.clone(),
                self.slot,
                paint(self.colors.foreground, 1.0),
                self.faults.is("review-text-mid-word"),
            ))
            .child(position_words)
            .child(room_measure(room, cx.entity().downgrade()));
        if lose_labels {
            words = words.flex_basis(px(words_width(window, &drawn_text) + t::SPACE_8 + words_width(window, &position)));
        }
        let bar = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .h(px(t::EDITOR_REVIEW_BAR_HEIGHT))
            .px(px(t::SPACE_12))
            .bg(paint(self.colors.card, 1.0))
            .font_family(crate::controls::interface_font())
            .text_size(px(t::EDITOR_BREADCRUMB_TEXT))
            .text_color(paint(self.colors.foreground, 1.0))
            .child(words)
            .children((!uncommitted).then(|| self.kit.build(SCREEN, reject_all, window, cx)))
            .children((!uncommitted).then(|| self.kit.build(SCREEN, accept_all, window, cx)))
            .child(edge(
                Edge::Bottom,
                t::hairline(window.scale_factor()),
                paint(self.colors.border, 1.0),
            ))
            .child(record.landmark_with_text("editor-review-bar", self.slot, text));
        let mut column = div().flex_none().flex().flex_col().child(bar);
        let mine: Vec<usize> = {
            let review = self.review.as_ref()?;
            let mut mine: Vec<usize> = (0..review.items.len())
                .filter(|&index| review.items[index].hunk.path == path)
                .collect();
            mine.sort_by_key(|&index| review.items[index].hunk.line);
            mine
        };
        let hunk_missing = self.faults.hunk_band_missing();
        for (band, &index) in mine.iter().enumerate().take(MAX_BANDS) {
            if hunk_missing {
                break;
            }
            let item_hunk = self.review.as_ref()?.items[index].hunk.clone();
            let state = states[index];
            let mut fields = serde_json::Map::new();
            fields.insert("file".into(), json!(shown_path(&item_hunk.path)));
            fields.insert("state".into(), json!(if uncommitted && state == Decision::Waiting { "change" } else { state.name() }));
            fields.insert("focused".into(), json!(focused && current == index));
            fields.insert("old".into(), json!(item_hunk.old));
            fields.insert("new".into(), json!(item_hunk.new));
            let at = band_index(self.slot, band);
            record.set_landmark_fields("editor-hunk", at, fields);
            let group = Group::horizontal(band_group(band));
            let entity = cx.entity();
            let accept = Control::new(Kind::ButtonSmall, ids + 10 + 2 * band as u32, "Accept")
                .group(group)
                .enabled(
                    state == Decision::Waiting
                        || (state == Decision::Stale && self.faults.stale_accepts()),
                )
                .on_click(move |_, cx| entity.update(cx, |this, cx| this.decide(index, true, cx)));
            let entity = cx.entity();
            let reject = Control::new(Kind::ButtonSmall, ids + 11 + 2 * band as u32, "Reject")
                .group(group)
                .enabled(matches!(state, Decision::Waiting | Decision::Stale))
                .on_click(move |_, cx| entity.update(cx, |this, cx| this.decide(index, false, cx)));
            let entity = cx.entity();
            let revert = Control::new(Kind::ButtonSmall, ids + 10 + 2 * band as u32, "Revert")
                .group(group)
                .enabled(matches!(state, Decision::Waiting | Decision::Stale))
                .on_click(move |_, cx| entity.update(cx, |this, cx| this.decide(index, false, cx)));
            let summary = format!(
                "Line {}  {} \u{2192} {}",
                item_hunk.line + 1,
                item_hunk.old.first().map_or("", String::as_str).trim(),
                item_hunk.new.first().map_or("", String::as_str).trim()
            );
            let ring = focused && current == index;
            let band_row = div()
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .h(px(t::EDITOR_HUNK_BAND_HEIGHT))
                .px(px(t::SPACE_12))
                .bg(if ring {
                    paint(self.colors.accent, 0.18)
                } else {
                    paint(self.colors.card, 1.0)
                })
                .font_family(crate::controls::interface_font())
                .text_size(px(t::EDITOR_BREADCRUMB_TEXT))
                .text_color(paint(self.colors.foreground, 1.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(escaped(&summary)),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(paint(self.colors.muted_foreground, 1.0))
                        .child(if uncommitted && state == Decision::Waiting { "change" } else { state.name() }),
                )
                .children(if uncommitted { None } else { Some(self.kit.build(SCREEN, reject, window, cx)) })
                .children(if uncommitted { None } else { Some(self.kit.build(SCREEN, accept, window, cx)) })
                .children(uncommitted.then(|| self.kit.build(SCREEN, revert, window, cx)))
                .child(edge(
                    Edge::Bottom,
                    t::hairline(window.scale_factor()),
                    paint(self.colors.border, 1.0),
                ))
                .child(record.landmark("editor-hunk", at));
            column = column.child(band_row);
        }
        for band in mine.len().min(MAX_BANDS)..MAX_BANDS {
            record.landmark_absent("editor-hunk", band_index(self.slot, band));
        }
        if hunk_missing {
            for band in 0..MAX_BANDS {
                record.landmark_absent("editor-hunk", band_index(self.slot, band));
            }
        }
        Some(column.into_any_element())
    }

    // ----- the file on disk -----

    /// Compares every open file with the disk every 500 ms.
    pub(super) fn disk_poll(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(DISK_POLL).await;
                if this.update(cx, |view, cx| view.check_disk(cx)).is_err() {
                    break;
                }
            }
        })
    }

    /// A file changed on disk: a clean buffer (or one that already holds the new bytes) reloads; one with other
    /// unsaved changes shows the bar asking Reload or Keep mine.
    fn check_disk(&mut self, cx: &mut Context<Self>) {
        let no_reload = self.faults.no_reload();
        let mut reloaded = Vec::new();
        let mut changed = false;
        for (index, tab) in self.tabs.iter_mut().enumerate() {
            if tab.disk != DiskState::Same || !tab.editor.disk_changed() {
                continue;
            }
            let disk = std::fs::read_to_string(&tab.path).ok();
            let same_text = disk.as_deref() == Some(tab.editor.text());
            if (!tab.editor.dirty() || same_text) && !no_reload {
                reloaded.push(index);
            } else if tab.editor.dirty() {
                tab.disk = DiskState::Changed;
                changed = true;
            }
        }
        for index in reloaded {
            self.reload_tab(index);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    /// Reads tab `index`'s file again: the text and a clean state; hunks still pending there go stale.
    fn reload_tab(&mut self, index: usize) {
        let tab = &mut self.tabs[index];
        let path = tab.path.clone();
        let options = Open {
            non_utf8: NonUtf8::ReadOnly,
        };
        if tab.editor.reload(&path, options).is_err() {
            return;
        }
        tab.disk = DiskState::Same;
        tab.reopen_syntax();
        tab.git = super::git::Head::load(&path, tab.editor.text());
        let decided: Vec<Option<u64>> = tab
            .editor
            .hunks()
            .iter()
            .map(|hunk| Some(hunk.id))
            .collect();
        if let Some(review) = &mut self.review {
            for item in review
                .items
                .iter_mut()
                .filter(|item| item.hunk.path == path && item.decided.is_none())
            {
                if !decided.contains(&item.proposal) {
                    item.decided = Some(Decision::Stale);
                }
            }
        }
    }

    /// The bar over a file that changed on disk under unsaved changes, or None.
    pub(super) fn disk_bar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // After Keep mine a refused save says why, with Reload still at hand.
        let refused =
            self.tab().disk == DiskState::Kept && self.notice.as_deref() == Some(SAVE_REFUSED);
        if self.tab().disk != DiskState::Changed && !refused {
            return None;
        }
        let text = if refused { SAVE_REFUSED } else { DISK_CHANGED };
        let ids = REVIEW_IDS + 100 * self.slot;
        let entity = cx.entity();
        let reload = Control::new(Kind::Button, ids + 2, "Reload")
            .primary()
            .on_click(move |_, cx| entity.update(cx, |this, cx| this.disk_answer(true, cx)));
        let entity = cx.entity();
        let keep = Control::new(Kind::Button, ids + 3, "Keep mine")
            .on_click(move |_, cx| entity.update(cx, |this, cx| this.disk_answer(false, cx)));
        Some(
            div()
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .min_h(px(t::EDITOR_NOTICE_HEIGHT))
                .px(px(t::SPACE_12))
                .py(px(t::SPACE_4))
                .bg(paint(self.colors.card, 1.0))
                .font_family(crate::controls::interface_font())
                .text_size(px(t::EDITOR_BREADCRUMB_TEXT))
                .text_color(paint(self.colors.foreground, 1.0))
                .child(div().flex_1().min_w_0().child(text))
                .children((!refused).then(|| self.kit.build(SCREEN, keep, window, cx)))
                .child(self.kit.build(SCREEN, reload, window, cx))
                .child(edge(
                    Edge::Bottom,
                    t::hairline(window.scale_factor()),
                    paint(self.colors.border, 1.0),
                ))
                .child(self.kit.record().landmark_with_text(
                    "editor-notice",
                    self.slot,
                    text.to_owned(),
                ))
                .into_any_element(),
        )
    }

    /// Reload takes the disk's bytes; Keep mine keeps the buffer, and a save stays refused until a Reload.
    fn disk_answer(&mut self, reload: bool, cx: &mut Context<Self>) {
        let index = self.active;
        if reload {
            self.reload_tab(index);
            self.notice = None;
        } else {
            self.tabs[index].disk = DiskState::Kept;
        }
        self.changed(cx);
    }

    /// The active tab's save refused because the file changed on disk: the planted `save-over-conflict` writes the
    /// buffer over the other writer's bytes instead. True when the refusal stands.
    pub(super) fn refuse_save_over_conflict(&mut self) -> bool {
        if self.faults.save_over_conflict() {
            let tab = self.tab();
            let _ = std::fs::write(&tab.path, tab.editor.text());
            return false;
        }
        true
    }
}

impl Tab {
    /// The syntax tree made again from the text, after a reload.
    fn reopen_syntax(&mut self) {
        self.syntax = (self.editor.document().len_bytes() <= boltty_syntax::MAX_BYTES)
            .then(|| boltty_syntax::Language::detect(&self.path, self.editor.text()))
            .flatten()
            .map(|language| Syntax::open(language, self.editor.text()));
    }
}

/// The review bar's text in the room the bar leaves it beside the position words and the buttons (the buttons never
/// give way, the position words shrink first): the whole text when it fits, else the most whole words that fit with
/// "…" after them, never a cut word. The
/// line is shaped and fitted while the bar is laid out, so the cut follows the bar's width on every frame. The words
/// drawn and their box are written as the `shown` and `text_box` fields of landmark `editor-review-bar`. With
/// `mid_word` (the planted `review-text-mid-word`) the text is cut at the last character that fits instead.
fn review_text(
    text: String,
    record: ControlRecord,
    slot: u32,
    ink: gpui::Hsla,
    mid_word: bool,
) -> AnyElement {
    gpui::canvas(
        move |bounds, window, _| {
            let system = window.text_system().clone();
            let size = px(t::EDITOR_BREADCRUMB_TEXT);
            let shape = |words: &str| {
                let run = gpui::TextRun {
                    len: words.len(),
                    font: gpui::font(crate::controls::interface_font()),
                    color: ink,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                    letter_spacing: None,
                };
                system.shape_line(gpui::SharedString::from(words.to_owned()), size, &[run])
            };
            let room = f32::from(bounds.size.width);
            let shown = fit_words(&text, room, |words| f32::from(shape(words).width), mid_word);
            (shape(&shown), shown)
        },
        move |bounds, (line, shown), window, cx| {
            let height = bounds.size.height;
            let _ = line.paint(
                bounds.origin,
                height,
                gpui::TextAlign::Start,
                None,
                window,
                cx,
            );
            let drawn = gpui::Bounds::new(
                bounds.origin,
                gpui::size(line.width.min(bounds.size.width), height),
            );
            let measured = crate::control_record::device_box_of(drawn, window.scale_factor());
            record.set_landmark_field("editor-review-bar", slot, "shown", json!(shown));
            record.set_landmark_field("editor-review-bar", slot, "text_box", json!(measured));
        },
    )
    .flex_1()
    .min_w_0()
    .h_full()
    .into_any_element()
}

/// Whether the review bar draws its position words in their numbers form: only when the text and the whole words do
/// not both fit in `room`, the width the text and the position words had when last drawn (0 before the first
/// frame, which draws them whole). The planted `review-position-never-shrinks` never shrinks them, and
/// `review-text-cut-first` shrinks them only once the text has no room left at all.
fn review_position_shrinks(faults: &Faults, window: &Window, text: &str, position: &str, room: f32) -> bool {
    if room <= 0.0 || faults.is("review-position-never-shrinks") {
        return false;
    }
    let position = words_width(window, position);
    if faults.is("review-text-cut-first") {
        return room + 0.5 < t::SPACE_8 + position;
    }
    // One pixel to spare, so that rounding in the layout never cuts the text beside the whole words.
    words_width(window, text) + t::SPACE_8 + position + 1.0 > room
}

/// The numbers form of the review bar's position words: "Edit k of N" and "k of N · against HEAD" become "k/N";
/// counts ("1 stale · 1 waiting") keep their numbers and separators ("1 · 1").
fn position_numbers(position: &str) -> String {
    let edit = position.strip_prefix("Edit ").unwrap_or(position);
    let edit = edit.strip_suffix(" \u{b7} against HEAD").unwrap_or(edit);
    if let Some((k, n)) = edit.split_once(" of ")
        && !k.is_empty()
        && k.chars().all(|c| c.is_ascii_digit())
        && !n.is_empty()
        && n.chars().all(|c| c.is_ascii_digit())
    {
        return format!("{k}/{n}");
    }
    position
        .split(" \u{b7} ")
        .map(|part| part.split(' ').next().unwrap_or(part))
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

/// The width of `words` in the review bar's face and size, in logical pixels.
fn words_width(window: &Window, words: &str) -> f32 {
    let run = gpui::TextRun {
        len: words.len(),
        font: gpui::font(crate::controls::interface_font()),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
        letter_spacing: None,
    };
    let line = window.text_system().shape_line(
        gpui::SharedString::from(words.to_owned()),
        px(t::EDITOR_BREADCRUMB_TEXT),
        &[run],
    );
    f32::from(line.width)
}

/// Measures the review bar's room for its text and position words on every frame, into `room`; when it changed, the
/// editor draws again on the next frame so the position words take the form that fits. (A refresh asked for while
/// the frame is being painted is lost with it.)
fn room_measure(room: Rc<Shared<f32>>, editor: gpui::WeakEntity<EditorView>) -> AnyElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let width = f32::from(bounds.size.width);
            if (room.get() - width).abs() > 0.25 {
                room.set(width);
                let editor = editor.clone();
                window.on_next_frame(move |_, cx| {
                    let _ = editor.update(cx, |_, cx| cx.notify());
                });
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
    .into_any_element()
}

/// The longest start of `text` that is at most `room` wide by `width`: the whole text, or whole words followed by
/// "…" (U+2026), or nothing when not even one word and the ellipsis fit. With `mid_word` the cut falls at the last
/// character that fits, inside a word.
fn fit_words(text: &str, room: f32, width: impl Fn(&str) -> f32, mid_word: bool) -> String {
    if width(text) <= room {
        return text.to_owned();
    }
    let ends: Vec<usize> = if mid_word {
        text.char_indices()
            .map(|(at, _)| at)
            .filter(|&at| at > 0)
            .collect()
    } else {
        text.match_indices(' ').map(|(at, _)| at).collect()
    };
    ends.iter()
        .rev()
        .map(|&end| format!("{}\u{2026}", text[..end].trim_end()))
        .find(|candidate| width(candidate) <= room)
        .unwrap_or_default()
}

/// A band's landmark index: per pane, so two panes never share one.
fn band_index(slot: u32, band: usize) -> u32 {
    slot * 100 + band as u32
}

/// The record group of band `band`'s buttons: `editor-hunk-<band>`.
fn band_group(band: usize) -> &'static str {
    thread_local! {
        static NAMES: RefCell<HashMap<usize, &'static str>> = RefCell::default();
    }
    NAMES.with(|names| {
        *names
            .borrow_mut()
            .entry(band)
            .or_insert_with(|| Box::leak(format!("editor-hunk-{band}").into_boxed_str()))
    })
}
