//! Server-owned workspace, shared by all attached clients.
use crate::{layout::Layout, tab_name};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub revision: u64,
    pub groups: Vec<WorkspaceGroup>,
    pub active: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceGroup {
    pub layout: Layout,
    pub focus: String,
    /// The name the user gave the tab; None while it goes by its automatic title. Left out of the JSON while there is
    /// none, so a session server older than tab names, which refuses keys it does not know, still takes the workspace
    /// a window sends (and with it every tab switch, split and close).
    #[serde(default, skip_serializing_if = "name_left_out")]
    pub name: Option<String>,
}

/// Whether a group's name stays out of the JSON: while it has none, unless the planted fault `workspace-name-null`
/// writes it as null, as windows did before.
#[allow(clippy::ref_option)] // serde's skip_serializing_if hands the field by reference
fn name_left_out(name: &Option<String>) -> bool {
    name.is_none() && !crate::faults::workspace_name_null()
}

impl Workspace {
    pub(crate) fn empty() -> Self {
        Self {
            revision: 0,
            groups: Vec::new(),
            active: 0,
        }
    }

    pub(crate) fn add(&mut self, id: String) {
        self.groups.push(WorkspaceGroup {
            layout: Layout::leaf(id.clone()),
            focus: id,
            name: None,
        });
        self.revision += 1;
    }

    pub(crate) fn remove(&mut self, id: &str) {
        let active_id = self.groups.get(self.active).map(|g| g.focus.clone());
        for group in &mut self.groups {
            // The closed pane's neighbour takes the keyboard, not the tab's first pane (the planted fault
            // `close-focus-first-leaf`).
            let neighbour = group.layout.neighbour(id).filter(|_| !crate::faults::close_focus_first_leaf());
            if group.layout.remove(id) && !group.layout.contains(&group.focus) {
                group.focus = neighbour
                    .filter(|next| group.layout.contains(next))
                    .or_else(|| group.layout.leaves().into_iter().next())
                    .unwrap_or_default();
            }
        }
        self.groups.retain(|g| !g.focus.is_empty());
        self.active = active_id
            .and_then(|id| self.groups.iter().position(|g| g.layout.contains(&id)))
            .unwrap_or_else(|| self.active.min(self.groups.len().saturating_sub(1)));
        self.revision += 1;
    }

    pub(crate) fn valid<'a>(&self, live: impl Iterator<Item = &'a String>) -> bool {
        if self.groups.len() > crate::engine::sessions::MAX_TERMINALS_CAP
            || (self.groups.is_empty() && self.active != 0)
            || (!self.groups.is_empty() && self.active >= self.groups.len())
        {
            return false;
        }
        let mut seen = BTreeSet::new();
        let mut nodes = 0;
        for group in &self.groups {
            // A name is stored as `tab_name::clean` leaves it, so no client can store a control or bidi character.
            if group.name.as_deref().is_some_and(|name| tab_name::clean(name).as_deref() != Some(name)) {
                return false;
            }
            let mut pending = vec![(&group.layout, 1)];
            let mut focused = false;
            while let Some((node, depth)) = pending.pop() {
                nodes += 1;
                // A tree of n panes has 2n - 1 nodes.
                if nodes > 2 * crate::engine::sessions::MAX_TERMINALS_CAP - 1 || depth > 16 {
                    return false;
                }
                match node {
                    Layout::Leaf(id) => {
                        focused |= id == &group.focus;
                        if id.is_empty() || !seen.insert(id) {
                            return false;
                        }
                    }
                    Layout::Split { first, second, ratio, .. } => {
                        if !ratio.is_finite() || !(0.0..=1.0).contains(ratio) { return false; }
                        pending.push((first, depth + 1));
                        pending.push((second, depth + 1));
                    }
                }
            }
            if !focused {
                return false;
            }
        }
        seen == live.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Workspace, WorkspaceGroup};
    use crate::layout::{Axis, Layout};

    fn split(axis: Axis, first: Layout, second: Layout) -> Layout {
        Layout::Split { axis, ratio: 0.5, first: Box::new(first), second: Box::new(second) }
    }

    /// A | (B / C), with `focus` focused.
    fn three(focus: &str) -> Workspace {
        let layout = split(
            Axis::Columns,
            Layout::leaf("A"),
            split(Axis::Rows, Layout::leaf("B"), Layout::leaf("C")),
        );
        Workspace {
            revision: 0,
            groups: vec![WorkspaceGroup { layout, focus: focus.to_owned(), name: None }],
            active: 0,
        }
    }

    #[test]
    fn a_closed_pane_hands_the_keyboard_to_its_neighbour() {
        // C was split from B: closing C focuses B, not the tab's first pane A.
        let mut workspace = three("C");
        workspace.remove("C");
        assert_eq!(workspace.groups[0].focus, "B");
        // Closing the first half of a split focuses the second half's nearest leaf.
        let mut workspace = three("B");
        workspace.remove("B");
        assert_eq!(workspace.groups[0].focus, "C");
        let mut workspace = three("A");
        workspace.remove("A");
        assert_eq!(workspace.groups[0].focus, "B");
        // A pane that did not have the keyboard closes without moving it.
        let mut workspace = three("A");
        workspace.remove("C");
        assert_eq!(workspace.groups[0].focus, "A");
    }
}
