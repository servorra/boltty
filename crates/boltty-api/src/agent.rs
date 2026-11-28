//! The transcript of an agent session as the session server hands it to clients.
//!
//! The server talks to an agent over the Agent Client Protocol and turns what it hears into these entries; windows
//! and other clients read them through `agent_transcript` and `agent_update` without depending on the protocol
//! crate. The types are plain data. Names follow the protocol's own (`tool_call` kinds, statuses, permission option
//! kinds and stop reasons) so the server's conversion stays a field-for-field copy.
use serde::{Deserialize, Serialize};

/// One entry of an agent session's transcript, in the order it happened.
///
/// Entries with an `id` (tools, edits, permission requests) are updated in place: an `agent_update` carrying an
/// entry whose kind and id match an earlier one replaces it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    /// A prompt the user sent.
    User { text: String },
    /// Text the agent wrote.
    Text { text: String },
    /// A tool the agent ran by itself (a search, a read, a command).
    Tool {
        id: String,
        tool: ToolKind,
        title: String,
        status: ToolStatus,
        output: String,
    },
    /// A change to a file the agent reported, with its unified diff lines. It is a tool call with a diff, so it
    /// has a tool's title and status and can still be running or have failed.
    Edit {
        id: String,
        title: String,
        status: ToolStatus,
        path: String,
        added: u32,
        removed: u32,
        diff: Vec<String>,
    },
    /// The agent asks for permission and waits for the user's answer.
    Permission {
        id: String,
        title: String,
        options: Vec<PermissionOption>,
        state: PermissionState,
    },
    /// The agent's process ended or the session broke; `error` says why when it was not a plain exit.
    Stopped {
        exit: Option<i32>,
        error: Option<String>,
    },
    /// The agent finished its turn.
    TurnEnd { stop_reason: StopReason },
}

/// What kind of tool the agent ran. Unknown kinds read as `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    #[serde(other)]
    Other,
}

/// How far a tool has got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
}

/// One answer the agent offers to a permission request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionOption {
    pub id: String,
    pub kind: OptionKind,
    pub label: String,
}

/// What an answer does, so a client can draw allow and reject differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

/// Where a permission request stands. Only an owner's click moves it from `Waiting` to `Answered`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PermissionState {
    Waiting,
    Answered {
        option: String,
    },
    /// The turn was cancelled (the stop key, Post-AI mode, or the user) before an answer.
    Cancelled,
    /// The agent went away before an answer, so none will be sent.
    Withdrawn,
}

/// Why the agent ended its turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    MaxTurnRequests,
    Refusal,
    Cancelled,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_have_their_wire_form() {
        let entries = vec![
            Entry::User { text: "hi".into() },
            Entry::Tool {
                id: "t1".into(),
                tool: ToolKind::Search,
                title: "status-count".into(),
                status: ToolStatus::Completed,
                output: String::new(),
            },
            Entry::Permission {
                id: "p1".into(),
                title: "Run cargo test?".into(),
                options: vec![PermissionOption {
                    id: "o1".into(),
                    kind: OptionKind::AllowOnce,
                    label: "Allow once".into(),
                }],
                state: PermissionState::Answered {
                    option: "o1".into(),
                },
            },
            Entry::Edit {
                id: "e1".into(),
                title: "Edit status.rs".into(),
                status: ToolStatus::InProgress,
                path: "status.rs".into(),
                added: 1,
                removed: 0,
                diff: vec!["+x".into()],
            },
            Entry::Stopped {
                exit: Some(1),
                error: None,
            },
            Entry::TurnEnd {
                stop_reason: StopReason::EndTurn,
            },
        ];
        let expected = concat!(
            r#"[{"kind":"user","text":"hi"},"#,
            r#"{"kind":"tool","id":"t1","tool":"search","title":"status-count","status":"completed","output":""},"#,
            r#"{"kind":"permission","id":"p1","title":"Run cargo test?","options":[{"id":"o1","kind":"allow_once","label":"Allow once"}],"state":{"state":"answered","option":"o1"}},"#,
            r#"{"kind":"edit","id":"e1","title":"Edit status.rs","status":"in_progress","path":"status.rs","added":1,"removed":0,"diff":["+x"]},"#,
            r#"{"kind":"stopped","exit":1,"error":null},"#,
            r#"{"kind":"turn_end","stop_reason":"end_turn"}]"#,
        );
        assert_eq!(serde_json::to_string(&entries).unwrap(), expected);
        assert_eq!(
            serde_json::from_str::<Vec<Entry>>(expected).unwrap(),
            entries
        );
    }

    #[test]
    fn an_unknown_tool_kind_reads_as_other() {
        let entry: Entry = serde_json::from_str(
            r#"{"kind":"tool","id":"t","tool":"switch_mode","title":"","status":"pending","output":""}"#,
        )
        .unwrap();
        assert!(matches!(
            entry,
            Entry::Tool {
                tool: ToolKind::Other,
                ..
            }
        ));
    }
}
