//! An agent's edits under review in the editor: which edits of an agent's transcript wait for the person, the hunks
//! of each (from the whole-file diff the agent reports), and what the review bar says.
//!
//! Two kinds of edit come under review:
//! - **asked**: an edit whose permission request is still open. The file on disk is as it was; the hunks are the
//!   agent's change proposed against the buffer, and the permission is answered once every hunk is decided.
//! - **on disk**: an edit the agent made and reported without asking. The file already holds it; the hunks show the
//!   change, and rejecting one puts the old lines back into the buffer, which the person then saves.

use std::collections::BTreeSet;

use boltty_api::agent::{Entry, OptionKind, PermissionState, ToolStatus};

/// One hunk of a whole-file diff: where its old lines start in the old text, and where its new ones start in the
/// new, both 0-based, with the lines themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffHunk {
    pub old_start: usize,
    pub old: Vec<String>,
    pub new_start: usize,
    pub new: Vec<String>,
}

/// The hunks of a diff given as lines prefixed with ' ', '-' or '+' (every line of the file, in order).
pub fn hunks(diff: &[String]) -> Vec<DiffHunk> {
    let mut out = Vec::new();
    let (mut old_line, mut new_line) = (0, 0);
    let mut open: Option<DiffHunk> = None;
    for line in diff {
        let (sign, text) = line.split_at(line.chars().next().map_or(0, char::len_utf8));
        match sign {
            "-" | "+" => {
                let hunk = open.get_or_insert_with(|| DiffHunk {
                    old_start: old_line,
                    old: Vec::new(),
                    new_start: new_line,
                    new: Vec::new(),
                });
                if sign == "-" {
                    hunk.old.push(text.to_owned());
                    old_line += 1;
                } else {
                    hunk.new.push(text.to_owned());
                    new_line += 1;
                }
            }
            _ => {
                out.extend(open.take());
                old_line += 1;
                new_line += 1;
            }
        }
    }
    out.extend(open);
    out
}

/// An edit of the transcript that waits for review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewEdit {
    /// The tool call's id, which its permission request shares.
    pub id: String,
    /// The file, as the agent named it (absolute, or relative to the agent's folder).
    pub path: String,
    /// The agent already wrote it (an edit reported without asking).
    pub on_disk: bool,
    pub hunks: Vec<DiffHunk>,
    /// The options that answer its permission: allow once and reject once (an asked edit only).
    pub allow: Option<String>,
    pub reject: Option<String>,
}

/// The edits of `entries` under review, in transcript order: those with a waiting permission, and completed ones
/// the agent reported without asking that are not yet in `decided`.
pub fn under_review(entries: &[Entry], decided: &BTreeSet<String>) -> Vec<ReviewEdit> {
    let permission = |id: &str| {
        entries.iter().find_map(|entry| match entry {
            Entry::Permission { id: asked, options, state, .. } if asked == id => Some((options, state)),
            _ => None,
        })
    };
    let mut out = Vec::new();
    for entry in entries {
        let Entry::Edit { id, status, path, diff, .. } = entry else { continue };
        if decided.contains(id) {
            continue;
        }
        let edit_hunks = hunks(diff);
        if edit_hunks.is_empty() {
            continue;
        }
        match permission(id) {
            Some((options, PermissionState::Waiting)) => {
                let find = |kind: OptionKind| options.iter().find(|o| o.kind == kind).map(|o| o.id.clone());
                out.push(ReviewEdit {
                    id: id.clone(),
                    path: path.clone(),
                    on_disk: false,
                    hunks: edit_hunks,
                    allow: find(OptionKind::AllowOnce),
                    reject: find(OptionKind::RejectOnce),
                });
            }
            Some(_) => {}
            None if *status == ToolStatus::Completed => out.push(ReviewEdit {
                id: id.clone(),
                path: path.clone(),
                on_disk: true,
                hunks: edit_hunks,
                allow: None,
                reject: None,
            }),
            None => {}
        }
    }
    out
}

/// "Review N changes": N counts hunks.
pub fn review_label(count: usize) -> String {
    if count == 1 { "Review 1 change".to_owned() } else { format!("Review {count} changes") }
}

/// The review bar's text: "<agent> proposed N edits in M files".
pub fn bar_text(agent: &str, edits: usize, files: usize) -> String {
    let edits_word = if edits == 1 { "edit" } else { "edits" };
    let files_word = if files == 1 { "file" } else { "files" };
    format!("{agent} proposed {edits} {edits_word} in {files} {files_word}")
}

/// Where a hunk stands in its review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Waiting,
    Accepted,
    Rejected,
    Stale,
}

impl Decision {
    pub fn name(self) -> &'static str {
        match self {
            Decision::Waiting => "waiting",
            Decision::Accepted => "accepted",
            Decision::Rejected => "rejected",
            Decision::Stale => "stale",
        }
    }
}

/// The bar's position: "Edit k of N" while every hunk waits (`current` the 0-based hunk the review is at), else
/// the counts of each state, accepted first: "1 accepted · 1 waiting".
pub fn position_text(states: &[Decision], current: usize) -> String {
    if states.iter().all(|state| *state == Decision::Waiting) {
        return format!("Edit {} of {}", current.min(states.len().saturating_sub(1)) + 1, states.len());
    }
    [Decision::Accepted, Decision::Rejected, Decision::Stale, Decision::Waiting]
        .into_iter()
        .filter_map(|kind| {
            let count = states.iter().filter(|state| **state == kind).count();
            (count > 0).then(|| format!("{count} {}", kind.name()))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &[&str]) -> Vec<String> {
        text.iter().map(|line| (*line).to_owned()).collect()
    }

    #[test]
    fn a_whole_file_diff_gives_its_hunks() {
        let diff = lines(&[" fn main() {", "-    bta;", "+    beta;", " }", "+// end"]);
        assert_eq!(
            hunks(&diff),
            vec![
                DiffHunk { old_start: 1, old: lines(&["    bta;"]), new_start: 1, new: lines(&["    beta;"]) },
                DiffHunk { old_start: 3, old: Vec::new(), new_start: 3, new: lines(&["// end"]) },
            ]
        );
    }

    #[test]
    fn the_bar_counts_each_state() {
        use Decision::*;
        assert_eq!(position_text(&[Waiting, Waiting], 0), "Edit 1 of 2");
        assert_eq!(position_text(&[Accepted, Waiting], 0), "1 accepted · 1 waiting");
        assert_eq!(position_text(&[Stale, Waiting], 0), "1 stale · 1 waiting");
        assert_eq!(position_text(&[Accepted, Rejected], 1), "1 accepted · 1 rejected");
        assert_eq!(bar_text("Fake ACP", 2, 2), "Fake ACP proposed 2 edits in 2 files");
        assert_eq!(review_label(1), "Review 1 change");
    }
}
