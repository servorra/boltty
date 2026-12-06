//! Saving a pane's block actions (selection, collapsed blocks, tasks) for a server update; see `crate::handover`.

use super::{ActionState, Selection, Task};
use crate::handover::{Reader, Result, Writer};

impl ActionState {
    pub(crate) fn save(&self, w: &mut Writer) {
        let ActionState { selection, collapsed, tasks, next_task } = self;
        w.option(selection.as_ref(), |w, selection| {
            let Selection { block_id, start, end } = selection;
            w.str(block_id);
            w.usize(*start);
            w.usize(*end);
        });
        w.seq(collapsed.iter(), |w, id| w.str(id));
        w.seq(tasks.iter(), |w, task| {
            let Task { task_id, state, tab_id, block_id, command_id, safe_payload, safe_label } = task;
            for text in [task_id, state, tab_id, block_id, command_id] {
                w.str(text);
            }
            w.bytes(safe_payload);
            w.str(safe_label);
        });
        w.u64(*next_task);
    }

    pub(crate) fn restore(r: &mut Reader<'_>) -> Result<ActionState> {
        let selection =
            r.option(|r| Ok(Selection { block_id: r.string()?, start: r.usize()?, end: r.usize()? }))?;
        let collapsed = r.seq(8, Reader::string)?.into_iter().collect();
        let tasks = r.seq(56, |r| {
            Ok(Task {
                task_id: r.string()?,
                state: r.string()?,
                tab_id: r.string()?,
                block_id: r.string()?,
                command_id: r.string()?,
                safe_payload: r.bytes()?.to_vec(),
                safe_label: r.string()?,
            })
        })?;
        Ok(ActionState { selection, collapsed, tasks, next_task: r.u64()? })
    }
}
