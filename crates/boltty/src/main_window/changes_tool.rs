//! The Changes tool of the tools panel, between Files and Recent: the uncommitted changes of the focused pane's work
//! tree, one row per file. A click or Enter on a row opens the file in the editor at its first change. It reads the
//! same outcome as the side tabs' badge and the input's chip, so the three cannot disagree.

use std::{os::unix::ffi::OsStrExt, path::{Path, PathBuf}};

use boltty_git::changes::{ChangedFile, Changes, Status};
use boltty_state::{change_counts, config::Tool};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled, Window, div, px,
};
use serde_json::{Map, json};

use super::{MainWindow, SCREEN, side_tabs::escape};
use crate::editor_pane::ReviewHunk;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    grid_element::colour,
    tokens as t,
};

/// The first id of the file rows on the main window's screen.
const FIRST_FILE_ID: u32 = 9100;
const FILES: Group = Group::vertical("changes-files");
/// The most rows a frame draws; the rest are listed only in the count.
const MOST_ROWS: usize = 300;

/// The status letter a row shows: M changed, A added to the index, D deleted, U untracked.
fn letter(status: Status) -> &'static str {
    match status {
        Status::Modified => "M",
        Status::Added => "A",
        Status::Deleted => "D",
        Status::Untracked => "U",
    }
}

/// A row's count words: "+3 −1", "−2" or "binary".
fn row_text(file: &ChangedFile) -> String {
    if file.binary {
        "binary".to_owned()
    } else {
        change_counts::lines(file.added, file.removed)
    }
}

impl MainWindow {
    /// The tree the Changes tool lists: the focused pane's. The planted `list-not-following-focus` keeps the first
    /// one it listed.
    fn changes_subject(&self) -> Option<PathBuf> {
        let focused = self.shown_pane().and_then(|pane| self.tree_of_pane(&pane).cloned());
        if self.kit.record().faults().list_not_following_focus() {
            let mut listed = self.changes.listed.borrow_mut();
            return listed.get_or_insert(focused).clone();
        }
        focused
    }

    /// Opens the Changes tool for the tree of pane `pane` (a click on its chip or on a row's count).
    pub(super) fn open_changes_tool(&mut self, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.offered_tools().contains(&Tool::Changes) {
            return;
        }
        if !self.tools.open {
            self.toggle_tools(cx);
        }
        self.show_pane_of(pane);
        self.choose_tool(Tool::Changes, cx);
        let _ = window;
        cx.notify();
    }

    /// Makes `pane`'s tab the shown one when it is not already, so the tool lists the tree the click was about.
    fn show_pane_of(&mut self, pane: &str) {
        if let Some(index) = self.workspace.groups.iter().position(|group| group.layout.contains(pane))
            && index != self.workspace.active
        {
            let _ = self.show_pane(pane);
        }
    }

    /// The tool's body: its head and a row per changed file, or the sentence that says why there are none.
    pub(super) fn changes_body(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let record = self.kit.record().clone();
        let subject = self.changes_subject();
        let home = boltty_core::platform::home_dir().and_then(|home| home.to_str().map(str::to_owned));
        let mut message = String::new();
        let mut changes: Option<Changes> = None;
        match &subject {
            None => "This folder is not in a git repository.".clone_into(&mut message),
            Some(top) => {
                if let Some(why) = self.tree_unreadable(top) {
                    message = escape(why);
                } else if let Some(found) = self.tree_changes(top) {
                    changes = Some(found.clone());
                } else {
                    "No uncommitted changes.".clone_into(&mut message);
                }
            }
        }
        let top_text = subject.as_ref().map_or(String::new(), |top| {
            boltty_state::blocks::home_short(&top.display().to_string(), home.as_deref())
        });
        let (files, added, removed) = changes.as_ref().map_or((0, 0, 0), Changes::totals);
        let head_text = match (&subject, files) {
            (Some(_), 0) => escape(&top_text),
            (Some(_), n) => format!("{} \u{b7} {n} {}", escape(&top_text), if n == 1 { "file" } else { "files" }),
            (None, _) => String::new(),
        };
        let mut fields = Map::new();
        fields.insert("text".into(), json!(head_text));
        fields.insert("total".into(), json!(change_counts::lines(added, removed)));
        fields.insert("message".into(), json!(message));
        let head = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(t::BUTTON_HEIGHT_DEFAULT))
            .px(px(t::SPACE_8))
            .text_size(px(t::TEXT_TREE))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(head_text),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(paint(self.colors.muted_foreground, 1.0))
                    .child(change_counts::lines(added, removed)),
            )
            .child(record.landmark_with_fields("changes-head", 0, fields))
            .on_mouse_down(MouseButton::Left, {
                let this = cx.entity();
                move |_, window, cx| {
                    this.update(cx, |this, cx| {
                        this.kit.focus_in_group(SCREEN, FILES, 0, window, cx);
                        cx.notify();
                    });
                }
            });
        let mut list = div().flex().flex_col().gap(px(t::SPACE_2)).child(head);
        if !message.is_empty() {
            list = list.child(
                div()
                    .px(px(t::SPACE_8))
                    .text_size(px(t::TEXT_TREE))
                    .text_color(paint(self.colors.muted_foreground, 1.0))
                    .child(message),
            );
        }
        let raw = self.kit.record().faults().raw_file_names();
        let shown_rows = if let Some(changes) = &changes {
            let mut place = 0usize;
            for file in changes.files.iter().take(MOST_ROWS) {
                list = list.child(self.change_row(file, place, raw, window, cx));
                place += 1;
            }
            place
        } else {
            0
        };
        for place in shown_rows..self.changes.most_rows.get().max(shown_rows) {
            record.landmark_absent("change-file", place as u32);
        }
        self.changes.most_rows.set(self.changes.most_rows.get().max(shown_rows));
        list.into_any_element()
    }

    /// One file's row: its status letter, name, folder and count; a click opens the file.
    fn change_row(
        &self,
        file: &ChangedFile,
        place: usize,
        raw: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let text = String::from_utf8_lossy(&file.path).into_owned();
        let shown_path = if raw { text.clone() } else { escape(&text) };
        let (folder, name) = match shown_path.rsplit_once('/') {
            Some((folder, name)) => (format!("{folder}/"), name.to_owned()),
            None => (String::new(), shown_path.clone()),
        };
        let count = row_text(file);
        let id = FIRST_FILE_ID + place as u32;
        let handle = {
            let mut handles = self.changes.row_focus.borrow_mut();
            while handles.len() <= place {
                handles.push(cx.focus_handle());
            }
            handles[place].clone()
        };
        let focused = handle.is_focused(window);
        let this = cx.entity();
        let names = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(name.clone()),
            )
            // A file at the top of the tree has no folder line, so its name sits in the row's middle.
            .children((!folder.is_empty()).then(|| {
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(paint(self.colors.muted_foreground, 1.0))
                    .text_size(px(t::TEXT_STATUS))
                    .child(folder.clone())
            }));
        let height = if self.kit.record().faults().change_rows_short() {
            t::SIDE_PANE_ROW_HEIGHT
        } else {
            t::CHANGE_ROW_HEIGHT
        };
        // The status letter and the counts in the editor gutter's colours (the terminal palette's ANSI 2 added, 1
        // removed, 4 changed); the planted `change-colours-plain` draws them in the plain text colours.
        let record = self.kit.record();
        let plain = record.faults().is("change-colours-plain");
        let muted = paint(self.colors.muted_foreground, 1.0);
        let [added_ink, removed_ink, changed_ink] =
            [self.palette.ansi[2], self.palette.ansi[1], self.palette.ansi[4]].map(colour);
        let letter_ink = match file.status {
            _ if plain => paint(self.colors.foreground, 1.0),
            Status::Modified => changed_ink,
            Status::Added | Status::Untracked => added_ink,
            Status::Deleted => removed_ink,
        };
        let word = |text: String, ink, field: &'static str| {
            div()
                .relative()
                .flex_none()
                .text_color(if plain { muted } else { ink })
                .child(text)
                .child(record.landmark_box_field("change-file", place as u32, field))
        };
        let mut counts = div().flex().flex_none().gap(px(t::SPACE_4));
        if file.binary {
            counts = counts.child(div().text_color(muted).child(count.clone()));
        } else {
            if file.added > 0 {
                counts = counts.child(word(format!("+{}", change_counts::number(file.added)), added_ink, "added_box"));
            }
            if file.removed > 0 {
                counts = counts.child(word(
                    format!("\u{2212}{}", change_counts::number(file.removed)),
                    removed_ink,
                    "removed_box",
                ));
            }
        }
        let content = div()
            .flex()
            .items_center()
            .w_full()
            .gap(px(t::SPACE_8))
            .px(px(t::SPACE_8))
            .text_size(px(t::TEXT_TREE))
            .child(
                div().flex_none().w(px(t::SPACE_12)).child(
                    div()
                        .relative()
                        .text_color(letter_ink)
                        .child(letter(file.status))
                        .child(record.landmark_box_field("change-file", place as u32, "status_box")),
                ),
            )
            .child(names)
            .child(counts);
        let control = Control::new(Kind::ListRow, id, shown_path.clone())
            .group(FILES)
            .focus(handle)
            .height(height)
            .content(content)
            .on_click(move |window, cx| {
                this.update(cx, |this, cx| this.open_change_at(place, window, cx));
            });
        let mut fields = Map::new();
        fields.insert("status".into(), json!(letter(file.status)));
        fields.insert("path".into(), json!(shown_path));
        fields.insert("file_name".into(), json!(name));
        fields.insert("text".into(), json!(count));
        fields.insert("focused".into(), json!(focused));
        // Written over by each part's measured box as it is painted; a part the row does not draw stays empty.
        for part in ["status_box", "added_box", "removed_box"] {
            fields.insert(part.into(), json!([0, 0, 0, 0]));
        }
        div()
            .relative()
            .flex_none()
            .child(self.kit.build(SCREEN, control, window, cx))
            .child(self.kit.record().landmark_with_fields("change-file", place as u32, fields))
            .into_any_element()
    }

    /// Opens row `place`'s file in the editor with the cursor at its first change, and starts the review of every
    /// listed text file's changes against HEAD there: F7 walks them, Revert on a band puts HEAD's lines back in the
    /// buffer.
    fn open_change_at(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(top) = self.changes_subject() else {
            return;
        };
        let Some(changes) = self.tree_changes(&top).cloned() else {
            return;
        };
        let Some(clicked) = changes.files.get(place) else {
            return;
        };
        let clicked_path = top.join(std::ffi::OsStr::from_bytes(&clicked.path));
        let mut hunks: Vec<ReviewHunk> = Vec::new();
        let mut current = 0;
        let mut opened: Vec<PathBuf> = Vec::new();
        for file in &changes.files {
            let path = top.join(std::ffi::OsStr::from_bytes(&file.path));
            let found = review_hunks(&path, file);
            if found.is_empty() {
                continue;
            }
            if path == clicked_path {
                current = hunks.len();
            }
            hunks.extend(found);
            opened.push(path);
        }
        let line = first_changed_line(&clicked_path, clicked).unwrap_or(1);
        for path in opened.iter().filter(|path| **path != clicked_path) {
            self.open_editor(&path.display().to_string(), window, cx);
        }
        self.open_editor_at(&clicked_path, line, 1, false, window, cx);
        if hunks.is_empty() {
            return;
        }
        if let Some(view) = self.editor_for(&clicked_path.display().to_string(), cx) {
            view.update(cx, |view, cx| view.start_uncommitted_review(hunks, current, cx));
        }
    }
}

/// The review hunks of one changed file against HEAD: none for a binary, a deleted or a very large file, one per
/// change otherwise (an untracked or newly added file is one hunk of all its lines).
fn review_hunks(path: &Path, file: &ChangedFile) -> Vec<ReviewHunk> {
    if file.binary || file.status == Status::Deleted {
        return Vec::new();
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return Vec::new();
    };
    if meta.len() > 2 * 1024 * 1024 {
        return Vec::new();
    }
    let Ok(new) = std::fs::read(path) else {
        return Vec::new();
    };
    let head = match file.status {
        Status::Modified => boltty_git::Repo::discover(path)
            .and_then(|repo| repo.head_bytes(path).ok().flatten())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let (old_lines, new_lines) = (split_lines(&head), split_lines(&new));
    boltty_git::line_hunks_bytes(&head, &new)
        .into_iter()
        .map(|(change, old)| ReviewHunk {
            path: path.to_path_buf(),
            edit: "uncommitted".to_owned(),
            on_disk: true,
            old: old_lines[old.start.min(old_lines.len())..old.end.min(old_lines.len())].to_vec(),
            new: new_lines[change.start.min(new_lines.len())..(change.start + change.count).min(new_lines.len())]
                .to_vec(),
            line: change.start,
        })
        .collect()
}

/// A text's lines without their line ends (a CR before the LF is dropped, as the editor's buffer reads them).
fn split_lines(bytes: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines: Vec<String> = text.split('\n').map(|line| line.trim_end_matches('\r').to_owned()).collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

/// The 1-based line of the file's first change against HEAD: the first line of its first hunk.
fn first_changed_line(path: &Path, file: &ChangedFile) -> Option<usize> {
    if file.binary || file.status == Status::Untracked || file.status == Status::Deleted {
        return None;
    }
    let repo = boltty_git::Repo::discover(path)?;
    let head = repo.head_bytes(path).ok()??;
    let new = std::fs::read(path).ok()?;
    let hunks = boltty_git::line_hunks_bytes(&head, &new);
    hunks.first().map(|(change, _)| change.start + 1)
}
