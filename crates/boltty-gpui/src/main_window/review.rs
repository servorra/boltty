//! Opening an agent's change for review in the editor, and answering the agent once it is decided (editor-plan.md,
//! step R). The agent's Blocks pane offers "Review N changes"; a click opens each file the edits touch as a tab of
//! the editor pane beside it and hands that pane the hunks. When every hunk of an asked edit is decided, the window
//! answers its permission as the Blocks card would: allow once when all were accepted, reject once otherwise. An
//! edit the agent wrote without asking needs no answer; it leaves the review the same way.

use boltty_state::agent_review::ReviewEdit;
use gpui::{Context, Entity, Window};

use super::MainWindow;
use crate::{
    editor_pane::{EditorView, ReviewHunk},
    pane::TerminalPane,
};

/// The review open in the editor: whose edits they are.
pub(super) struct Link {
    pane: Entity<TerminalPane>,
    edits: Vec<ReviewEdit>,
}

impl MainWindow {
    /// "Review N changes" clicked in an agent's pane: its files open in the editor beside it, with their hunks.
    pub(super) fn open_review(
        &mut self,
        pane: &Entity<TerminalPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.post_ai && !self.kit.record().faults().postai_review() {
            return;
        }
        let (edits, agent) = {
            let pane = pane.read(cx);
            (
                pane.review_edits(),
                pane.agent()
                    .map(|agent| agent.name().to_owned())
                    .unwrap_or_default(),
            )
        };
        if edits.is_empty() {
            return;
        }
        let mut files: Vec<String> = Vec::new();
        let mut hunks = Vec::new();
        for edit in &edits {
            if !files.contains(&edit.path) {
                files.push(edit.path.clone());
            }
            for hunk in &edit.hunks {
                hunks.push(ReviewHunk {
                    path: edit.path.clone().into(),
                    edit: edit.id.clone(),
                    on_disk: edit.on_disk,
                    old: hunk.old.clone(),
                    new: hunk.new.clone(),
                    line: if edit.on_disk {
                        hunk.new_start
                    } else {
                        hunk.old_start
                    },
                });
            }
        }
        // Each file as a lasting tab of the editor pane beside the agent's pane (the click gave the keyboard to the
        // button, so the pane takes it back first); the first is shown.
        let focus = pane.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        for file in files.iter().rev() {
            self.open_editor(file, window, cx);
        }
        let Some(view) = files.first().and_then(|file| self.editor_for(file, cx)) else {
            return;
        };
        view.update(cx, |view, cx| view.start_review(&agent, hunks, cx));
        self.editors.review = Some(Link {
            pane: pane.clone(),
            edits,
        });
    }

    /// Every hunk of edit `edit` is decided: the agent's permission is answered (an asked edit), and the edit leaves
    /// the review.
    pub(super) fn review_decided(&mut self, edit: &str, accepted: bool, cx: &mut Context<Self>) {
        let Some(link) = &self.editors.review else {
            return;
        };
        let Some(found) = link.edits.iter().find(|candidate| candidate.id == edit) else {
            return;
        };
        let option = if accepted {
            found.allow.clone()
        } else {
            found.reject.clone()
        };
        let pane = link.pane.clone();
        let id = found.id.clone();
        pane.update(cx, |pane, cx| {
            if let Some(option) = option {
                pane.review_answer(&id, &option, cx);
            }
            pane.review_done(&id, cx);
        });
    }

    /// Post-AI mode went on: every review in the editor ends (the planted `postai-review` keeps them).
    pub(super) fn reviews_post_ai(&mut self, cx: &mut Context<Self>) {
        if self.kit.record().faults().postai_review() {
            return;
        }
        self.editors.review = None;
        for view in self.editor_views() {
            view.update(cx, |view: &mut EditorView, cx| view.end_review(cx));
        }
    }
}
