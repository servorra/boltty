//! Agents: what an agent started in a new pane may do, and for each agent tool whether it starts in Blocks (its
//! `acp_command`, the Agent Client Protocol command, usually an adapter the user installs) or shows its own screen.
//! The page only names an adapter; nothing here installs anything (Marc, Y46 A).

use std::rc::Rc;

use serde_json::{Map, Value, json};

use crate::settings::{ButtonAction, PageContext, Row, row_group};

/// The settings keys of the agent tools' fields, by place in the config's list; the page shows this many tools.
const ACP_KEYS: [&str; 16] = [
    "agents.0.acp_command",
    "agents.1.acp_command",
    "agents.2.acp_command",
    "agents.3.acp_command",
    "agents.4.acp_command",
    "agents.5.acp_command",
    "agents.6.acp_command",
    "agents.7.acp_command",
    "agents.8.acp_command",
    "agents.9.acp_command",
    "agents.10.acp_command",
    "agents.11.acp_command",
    "agents.12.acp_command",
    "agents.13.acp_command",
    "agents.14.acp_command",
    "agents.15.acp_command",
];

/// What a tool's row says while the tool shows its own screen: the adapter to install, by the tool's program.
fn hint(command: &str) -> &'static str {
    let program = command
        .split_whitespace()
        .next()
        .and_then(|first| first.rsplit('/').next())
        .unwrap_or_default();
    match program {
        "claude" => {
            "Shows its own screen. For Blocks, install the adapter @agentclientprotocol/claude-agent-acp and put \
             its command here."
        }
        "codex" => {
            "Shows its own screen. For Blocks, install the adapter codex-acp and put its command here."
        }
        _ => "Shows its own screen. For Blocks, put the command of its ACP adapter here.",
    }
}

/// The field's text as an acp_command: trimmed; empty takes the tool out of Blocks.
fn acp_text(text: &str) -> Result<Value, String> {
    if text.chars().any(char::is_control) {
        return Err("the command cannot hold control characters".into());
    }
    Ok(Value::String(text.trim().to_owned()))
}

/// The page's rows, in order: the access of new agent panes, then one row per agent tool (none in Post-AI mode, as
/// the Keys page leaves out the agent shortcuts).
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    let faults = context.faults;
    // The config holds the access as a flag; the file spells it "read+run" or "off".
    let access = if config.agent_pane_access {
        "read+run"
    } else {
        "off"
    };
    let mut rows = vec![
        Row::segments(
            "agent_pane_access",
            "New agent panes",
            "What an agent started in a new pane may do.",
            &[("Read + run", json!("read+run")), ("Off", json!("off"))],
            &json!(access),
        )
        .in_group("New panes"),
    ];
    if context.post_ai && !faults.postai_agent_tool_rows() {
        return rows;
    }
    for (index, tool) in config.agents.iter().enumerate().take(ACP_KEYS.len()) {
        let key = ACP_KEYS[index];
        let blocks = tool.acp_command.is_some();
        let hint = if blocks { "" } else { hint(&tool.command) };
        // The planted fault `agent-row-mode-swapped` names the other mode.
        let mode = if blocks != faults.agent_row_mode_swapped() {
            "blocks"
        } else {
            "terminal"
        };
        let description = if blocks {
            "Starts in Blocks: Boltty draws its turns. Empty the field to show its own screen instead."
        } else {
            hint
        };
        let agents = config.agents.clone();
        let empty_kept = faults.acp_command_empty_kept();
        let mut row = Row::field(
            key,
            tool.name.clone(),
            description,
            tool.acp_command.clone().unwrap_or_default(),
            acp_text,
        );
        row.record_group = Some(row_group(key));
        // The field writes the whole agents list, this tool's acp_command changed; an emptied field takes it out
        // (the planted fault `acp-command-empty-kept` writes it empty instead).
        row.writes = Some(Rc::new(move |value: &Value| {
            let text = value.as_str().unwrap_or_default();
            let list: Vec<Value> = agents
                .iter()
                .enumerate()
                .map(|(place, agent)| {
                    let mut entry = Map::new();
                    entry.insert("name".into(), json!(agent.name));
                    entry.insert("command".into(), json!(agent.command));
                    let acp = if place == index {
                        Some(text)
                    } else {
                        agent.acp_command.as_deref()
                    };
                    match acp {
                        Some("") if !empty_kept => {}
                        Some(acp) => {
                            entry.insert("acp_command".into(), json!(acp));
                        }
                        None => {}
                    }
                    Value::Object(entry)
                })
                .collect();
            vec![("agents", Some(Value::Array(list)))]
        }));
        let mut fields = Map::new();
        // "agent", not "name": a landmark line's "name" is the landmark's own.
        fields.insert("agent".into(), json!(tool.name));
        fields.insert("mode".into(), json!(mode));
        fields.insert("hint".into(), json!(hint));
        // An agent tool is the user's own data: no default, no Reset.
        row = row.landmark("agent-tool-row", index as u32, fields).user_data();
        if index == 0 {
            row = row.in_group("Agent tools");
        }
        rows.push(row);
        // The planted fault `adapter-install-button`: a button that offers to install the adapter.
        if !blocks && faults.adapter_install_button() {
            rows.push(Row::buttons(
                "Adapter",
                "Installs the adapter.",
                vec![("Install adapter".into(), ButtonAction::Cancel)],
            ));
        }
    }
    rows
}
