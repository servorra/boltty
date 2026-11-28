//! Turns the protocol's session updates and permission requests into transcript entries.
//!
//! The transcript keeps one entry per tool call: a `tool_call_update` changes the entry its id names and never adds
//! one, and a tool call that carries a diff is an `Edit` rather than a `Tool`. Consecutive message chunks join into
//! one `Text` entry.
use agent_client_protocol::v1::schema::{
    ContentBlock, PermissionOptionKind, RequestPermissionRequest, SessionUpdate,
    StopReason as AcpStopReason, ToolCall, ToolCallContent, ToolCallStatus, ToolCallUpdate,
    ToolKind as AcpToolKind,
};
use boltty_transcript::{
    Entry, OptionKind, PermissionOption, PermissionState, StopReason, ToolKind, ToolStatus,
};

/// Applies one `session/update` to the transcript and returns the index of the entry it added or changed, or None
/// when the update shows nothing in the transcript (plans, mode changes, thoughts and the like).
pub(crate) fn apply(
    entries: &mut Vec<Entry>,
    update: SessionUpdate,
    drop_tool_updates: bool,
) -> Option<usize> {
    match update {
        SessionUpdate::AgentMessageChunk(chunk) => {
            let ContentBlock::Text(text) = chunk.content else {
                return None;
            };
            if let Some(Entry::Text { text: last }) = entries.last_mut() {
                last.push_str(&text.text);
            } else {
                entries.push(Entry::Text { text: text.text });
            }
            Some(entries.len() - 1)
        }
        SessionUpdate::ToolCall(call) => {
            let entry = tool_entry(call);
            let id = entry_id(&entry).map(str::to_owned);
            match entries
                .iter()
                .position(|e| id.is_some() && entry_id(e) == id.as_deref() && !is_permission(e))
            {
                Some(index) => {
                    entries[index] = entry;
                    Some(index)
                }
                None => {
                    entries.push(entry);
                    Some(entries.len() - 1)
                }
            }
        }
        SessionUpdate::ToolCallUpdate(update) if !drop_tool_updates => {
            apply_tool_update(entries, update)
        }
        _ => None,
    }
}

fn apply_tool_update(entries: &mut [Entry], update: ToolCallUpdate) -> Option<usize> {
    let id = update.tool_call_id.0.to_string();
    let index = entries
        .iter()
        .position(|e| entry_id(e) == Some(&id) && !is_permission(e))?;
    let slot = &mut entries[index];
    let fields = update.fields;
    // A diff arriving in an update turns the tool into an edit.
    if let Some(diff) = fields.content.as_deref().and_then(find_diff)
        && let Entry::Tool { title, status, .. } = slot
    {
        let edit = edit_entry(id.clone(), title.clone(), *status, diff);
        *slot = edit;
    }
    match slot {
        Entry::Tool {
            tool,
            title,
            status,
            output,
            ..
        } => {
            if let Some(kind) = fields.kind {
                *tool = tool_kind(kind);
            }
            if let Some(new) = fields.title {
                *title = new;
            }
            if let Some(new) = fields.status {
                *status = tool_status(new);
            }
            if let Some(content) = &fields.content {
                *output = content_text(content);
            }
        }
        Entry::Edit {
            title,
            status,
            path,
            added,
            removed,
            diff,
            ..
        } => {
            if let Some(new) = fields.title {
                *title = new;
            }
            if let Some(new) = fields.status {
                *status = tool_status(new);
            }
            if let Some(found) = fields.content.as_deref().and_then(find_diff) {
                let (lines, plus, minus) =
                    crate::diff::unified(found.old_text.as_deref().unwrap_or(""), &found.new_text);
                *path = found.path.display().to_string();
                *added = plus;
                *removed = minus;
                *diff = lines;
            }
        }
        _ => {}
    }
    Some(index)
}

/// A permission request as a transcript entry, waiting for an answer. Its id is the tool call it asks about.
pub(crate) fn permission_entry(
    request: &RequestPermissionRequest,
    tool_title: Option<String>,
) -> Entry {
    let title = request
        .tool_call
        .fields
        .title
        .clone()
        .or(tool_title)
        .unwrap_or_default();
    Entry::Permission {
        id: request.tool_call.tool_call_id.0.to_string(),
        title,
        options: request
            .options
            .iter()
            .map(|option| PermissionOption {
                id: option.option_id.0.to_string(),
                kind: option_kind(option.kind),
                label: option.name.clone(),
            })
            .collect(),
        state: PermissionState::Waiting,
    }
}

pub(crate) fn stop_reason(reason: AcpStopReason) -> StopReason {
    match reason {
        AcpStopReason::MaxTokens => StopReason::MaxTokens,
        AcpStopReason::MaxTurnRequests => StopReason::MaxTurnRequests,
        AcpStopReason::Refusal => StopReason::Refusal,
        AcpStopReason::Cancelled => StopReason::Cancelled,
        // End of turn, and any reason a newer protocol version adds.
        _ => StopReason::EndTurn,
    }
}

/// The id of a tool, edit or permission entry.
pub(crate) fn entry_id(entry: &Entry) -> Option<&str> {
    match entry {
        Entry::Tool { id, .. } | Entry::Edit { id, .. } | Entry::Permission { id, .. } => Some(id),
        _ => None,
    }
}

/// The title of the tool or edit entry with this id, for a permission request that names none.
pub(crate) fn tool_title(entries: &[Entry], id: &str) -> Option<String> {
    entries.iter().find_map(|entry| match entry {
        Entry::Tool {
            id: tool, title, ..
        }
        | Entry::Edit {
            id: tool, title, ..
        } if tool == id => Some(title.clone()),
        _ => None,
    })
}

fn is_permission(entry: &Entry) -> bool {
    matches!(entry, Entry::Permission { .. })
}

fn tool_entry(call: ToolCall) -> Entry {
    let id = call.tool_call_id.0.to_string();
    let status = tool_status(call.status);
    if let Some(diff) = find_diff(&call.content) {
        return edit_entry(id, call.title, status, diff);
    }
    Entry::Tool {
        id,
        tool: tool_kind(call.kind),
        title: call.title,
        status,
        output: content_text(&call.content),
    }
}

fn edit_entry(
    id: String,
    title: String,
    status: ToolStatus,
    diff: &agent_client_protocol::v1::schema::Diff,
) -> Entry {
    let (lines, added, removed) =
        crate::diff::unified(diff.old_text.as_deref().unwrap_or(""), &diff.new_text);
    Entry::Edit {
        id,
        title,
        status,
        path: diff.path.display().to_string(),
        added,
        removed,
        diff: lines,
    }
}

fn find_diff(content: &[ToolCallContent]) -> Option<&agent_client_protocol::v1::schema::Diff> {
    content.iter().find_map(|item| match item {
        ToolCallContent::Diff(diff) => Some(diff),
        _ => None,
    })
}

/// The text blocks of a tool's content, in order. Other blocks (images, terminals) have no text to show.
fn content_text(content: &[ToolCallContent]) -> String {
    content
        .iter()
        .filter_map(|item| match item {
            ToolCallContent::Content(block) => match &block.content {
                ContentBlock::Text(text) => Some(text.text.as_str()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn tool_kind(kind: AcpToolKind) -> ToolKind {
    match kind {
        AcpToolKind::Read => ToolKind::Read,
        AcpToolKind::Edit => ToolKind::Edit,
        AcpToolKind::Delete => ToolKind::Delete,
        AcpToolKind::Move => ToolKind::Move,
        AcpToolKind::Search => ToolKind::Search,
        AcpToolKind::Execute => ToolKind::Execute,
        AcpToolKind::Think => ToolKind::Think,
        AcpToolKind::Fetch => ToolKind::Fetch,
        _ => ToolKind::Other,
    }
}

fn tool_status(status: ToolCallStatus) -> ToolStatus {
    match status {
        ToolCallStatus::InProgress => ToolStatus::InProgress,
        ToolCallStatus::Completed => ToolStatus::Completed,
        ToolCallStatus::Failed => ToolStatus::Failed,
        _ => ToolStatus::Pending,
    }
}

fn option_kind(kind: PermissionOptionKind) -> OptionKind {
    match kind {
        PermissionOptionKind::AllowOnce => OptionKind::AllowOnce,
        PermissionOptionKind::AllowAlways => OptionKind::AllowAlways,
        PermissionOptionKind::RejectAlways => OptionKind::RejectAlways,
        // A kind a newer protocol version adds is drawn as the cautious one.
        _ => OptionKind::RejectOnce,
    }
}
