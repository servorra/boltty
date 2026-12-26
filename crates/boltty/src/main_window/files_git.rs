//! The Files tree's git states (editor-plan.md section 7, step G): each row's file as `git status` would mark it, read
//! through boltty-git (gix, raw bytes, no program run), at most every 2 seconds per folder and less often
//! after a slow read.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use boltty_git::{FileStatus, Repo, StatusMemory};
use boltty_state::files_tree::TreeRow;

/// How long a folder's status is kept before it is read again, at least and at most.
const FRESH_FOR: Duration = Duration::from_secs(2);
const FRESH_AT_MOST: Duration = Duration::from_secs(60);
/// Multiplier on a read's own duration before reading the same folder again.
const SLOW_FACTOR: u32 = 10;

/// Each canonical file path's state in the work tree that holds `root`.
type States = BTreeMap<PathBuf, &'static str>;

/// The last status read, and what the next read of the same folder builds on.
#[derive(Default)]
struct Kept {
    root: PathBuf,
    /// When the status is read again; None before the first read.
    due: Option<Instant>,
    states: Arc<States>,
    memory: StatusMemory,
}

/// The record's word for a state.
fn word(status: FileStatus) -> &'static str {
    match status {
        FileStatus::Modified => "M",
        FileStatus::Untracked => "U",
        FileStatus::Added => "A",
        FileStatus::Deleted => "D",
        FileStatus::Ignored => "ignored",
    }
}

/// The states of the work tree holding `root`, from the last read while that is fresh.
fn states(root: &Path) -> Arc<States> {
    static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);
    let mut kept = KEPT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if kept.root != root {
        *kept = Kept {
            root: root.to_path_buf(),
            ..Kept::default()
        };
    }
    if kept.due.is_some_and(|due| Instant::now() < due) {
        return Arc::clone(&kept.states);
    }
    let started = Instant::now();
    let repo = Repo::discover(root);
    if kept.due.is_some()
        && repo
            .as_ref()
            .is_some_and(|repo| repo.status_unchanged(&mut kept.memory))
    {
        kept.due = Some(Instant::now() + FRESH_FOR);
        return Arc::clone(&kept.states);
    }
    let states: States = repo
        .and_then(|repo| {
            let listed = repo.status_with(&mut kept.memory).ok()?;
            Some(
                listed
                    .into_iter()
                    .map(|(path, status)| (repo.root().join(path), word(status)))
                    .collect(),
            )
        })
        .unwrap_or_default();
    let wait = started
        .elapsed()
        .saturating_mul(SLOW_FACTOR)
        .clamp(FRESH_FOR, FRESH_AT_MOST);
    kept.due = Some(Instant::now() + wait);
    kept.states = Arc::new(states);
    Arc::clone(&kept.states)
}

/// Each row's state, in the rows' order: a file's own; a folder's "ignored" when every entry listed under it is
/// ignored; and "ignored" for anything inside an ignored folder, which the status lists once instead of its files.
///
/// The planted `ignored-children-plain` (`children_plain`) leaves the rows inside an ignored folder without a state.
pub(super) fn row_states(
    root: &Path,
    rows: &[TreeRow],
    children_plain: bool,
) -> Vec<Option<&'static str>> {
    let states = states(root);
    if states.is_empty() {
        return vec![None; rows.len()];
    }
    let canonical =
        |path: &str| std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    let in_ignored = |path: &Path| {
        path.ancestors()
            .skip(1)
            .any(|folder| states.get(folder) == Some(&"ignored"))
    };
    rows.iter()
        .map(|row| {
            let path = canonical(&row.path);
            if let Some(state) = states.get(&path) {
                return Some(*state);
            }
            if !children_plain && in_ignored(&path) {
                return Some("ignored");
            }
            if !row.dir {
                return None;
            }
            // Paths are ordered part by part, so what is below a folder follows it without a gap.
            let mut inside = states
                .range(path.clone()..)
                .take_while(|(file, _)| file.starts_with(&path))
                .peekable();
            inside.peek()?;
            inside
                .all(|(_, state)| *state == "ignored")
                .then_some("ignored")
        })
        .collect()
}

impl super::MainWindow {
    /// A Files row with its git state: the files-status landmark over it, and an ignored row dimmed. A row with no
    /// state has its landmark written absent.
    pub(super) fn files_git_row(
        &self,
        index: usize,
        state: Option<&'static str>,
        name: &str,
        row: gpui::AnyElement,
    ) -> gpui::AnyElement {
        use gpui::{IntoElement, ParentElement, Styled};
        let record = self.kit.record();
        let Some(state) = state else {
            record.landmark_absent("files-status", index as u32);
            return row;
        };
        let mut fields = serde_json::Map::new();
        fields.insert("file".into(), serde_json::json!(name));
        fields.insert("status".into(), serde_json::json!(state));
        record.set_landmark_fields("files-status", index as u32, fields);
        let shown = gpui::div()
            .relative()
            .child(row)
            .child(record.landmark("files-status", index as u32));
        if state == "ignored" {
            shown.opacity(0.55).into_any_element()
        } else {
            shown.into_any_element()
        }
    }
}
