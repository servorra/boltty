//! Agents: what an agent started in a new pane may do, and for each agent tool whether it starts in Blocks (its
//! `acp_command`, the Agent Client Protocol command, usually an adapter the user installs) or shows its own screen.
//! The page only names an adapter; nothing here installs anything (Marc, Y46 A). A tool is taken out with its Remove
//! button and added with Add agent, whose fields open in place. The Notifications group says how the window tells of
//! agents that need you, are done or stopped.

use std::rc::Rc;

use serde_json::{Map, Value, json};

use boltty_state::config::{AgentTool, Config, NotifyCorner, NotifyWay};

use crate::{
    control_record::Faults,
    settings::{ButtonAction, PageContext, Row, SheetKind, row_group, text, whole_number},
    tokens as t,
};

/// The record's group of the Add agent editor's controls.
pub const EDITOR_GROUP: &str = "agent-editor";

/// The Notifications menus' choices: each way an agent event can be told, as the menu and the file name it.
pub const NOTIFY_CHOICES: [(&str, NotifyWay); 4] = [
    ("Card and desktop", NotifyWay::CardAndDesktop),
    ("Card", NotifyWay::Card),
    ("Desktop", NotifyWay::Desktop),
    ("Nothing", NotifyWay::Nothing),
];

/// The menu text for a way.
fn notify_text(way: NotifyWay) -> &'static str {
    NOTIFY_CHOICES
        .iter()
        .find(|(_, choice)| *choice == way)
        .map_or("Card and desktop", |(text, _)| text)
}

/// The Notifications group (editor-plan 13.4): how each agent event is told, how long a done or stopped card stays,
/// and the corner the cards stack in. A desktop notification goes out only while the window is not focused.
fn notification_rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    vec![
        Row::menu(
            "notify_needs_you",
            "Needs you",
            "When an agent asks for a permission or a hook question waits.",
            notify_text(config.notify_needs_you),
        )
        .stores(json!(config.notify_needs_you.name()))
        .in_group("Notifications"),
        Row::menu(
            "notify_done",
            "Done",
            "When an agent's turn ends.",
            notify_text(config.notify_done),
        )
        .stores(json!(config.notify_done.name())),
        Row::menu(
            "notify_stopped",
            "Stopped",
            "When an agent exits with an error or is stopped.",
            notify_text(config.notify_stopped),
        )
        .stores(json!(config.notify_stopped.name())),
        Row::field(
            "notify_card_seconds",
            "Card stays for",
            "Seconds a done or stopped card stays, 2 to 60; the pointer on it holds it.",
            config.notify_card_seconds.to_string(),
            whole_number,
        ),
        Row::segments(
            "notify_corner",
            "Cards in",
            "The corner of the window the cards stack in.",
            &[
                ("Bottom right", json!("bottom-right")),
                ("Top right", json!("top-right")),
            ],
            &json!(match config.notify_corner {
                NotifyCorner::BottomRight => "bottom-right",
                NotifyCorner::TopRight => "top-right",
            }),
        ),
    ]
}

/// The settings keys of the agent tools' fields, by place in the config's list: one for each of the most tools the
/// file may hold.
const ACP_KEYS: [&str; 32] = [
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
    "agents.16.acp_command",
    "agents.17.acp_command",
    "agents.18.acp_command",
    "agents.19.acp_command",
    "agents.20.acp_command",
    "agents.21.acp_command",
    "agents.22.acp_command",
    "agents.23.acp_command",
    "agents.24.acp_command",
    "agents.25.acp_command",
    "agents.26.acp_command",
    "agents.27.acp_command",
    "agents.28.acp_command",
    "agents.29.acp_command",
    "agents.30.acp_command",
    "agents.31.acp_command",
];

/// One tool as the settings file holds it; a tool without an ACP command has no `acp_command` key.
fn entry(name: &str, command: &str, acp: Option<&str>) -> Value {
    let mut entry = Map::new();
    entry.insert("name".into(), json!(name));
    entry.insert("command".into(), json!(command));
    if let Some(acp) = acp {
        entry.insert("acp_command".into(), json!(acp));
    }
    Value::Object(entry)
}

/// The agent tools list with a tool of `name` and `command` added at its end, or why it cannot be added: a blank
/// field, or the config's own words about a value it refuses.
pub fn with_added(
    tools: &[AgentTool],
    name: &str,
    command: &str,
    faults: Faults,
) -> Result<Value, String> {
    let (mut name, mut command) = (name.trim(), command.trim());
    // The planted fault `agent-blank-written` fills a blank field with the other's text.
    if faults.is("agent-blank-written") {
        if name.is_empty() {
            name = command;
        } else if command.is_empty() {
            command = name;
        }
    }
    if name.is_empty() || command.is_empty() {
        return Err("Give the agent a name and a command.".into());
    }
    // The planted fault `agent-add-drops-acp` writes the other tools without their ACP commands.
    let drops = faults.is("agent-add-drops-acp");
    let mut list: Vec<Value> = tools
        .iter()
        .map(|tool| {
            let acp = tool.acp_command.as_deref().filter(|_| !drops);
            entry(&tool.name, &tool.command, acp)
        })
        .collect();
    list.push(entry(name, command, None));
    let list = Value::Array(list);
    Config::from_json(&json!({ "agents": list }).to_string())?;
    Ok(list)
}

/// The agent tools list without the tool at `place`; None when there is no such tool.
pub fn without(tools: &[AgentTool], place: usize, faults: Faults) -> Option<Value> {
    if place >= tools.len() {
        return None;
    }
    // The planted fault `agent-remove-wrong-row` takes out the neighbouring tool.
    let place = if faults.is("agent-remove-wrong-row") {
        if place + 1 < tools.len() {
            place + 1
        } else {
            place.saturating_sub(1)
        }
    } else {
        place
    };
    let list = tools
        .iter()
        .enumerate()
        .filter(|(at, _)| *at != place)
        .map(|(_, tool)| entry(&tool.name, &tool.command, tool.acp_command.as_deref()))
        .collect();
    Some(Value::Array(list))
}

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

/// The Add agent row, while another tool fits, and under it the editor it opens.
fn add_rows(context: &PageContext<'_>) -> Vec<Row> {
    let mut rows = Vec::new();
    if context.config.agents.len() >= ACP_KEYS.len() {
        return rows;
    }
    rows.push(
        Row::buttons(
            "Add agent",
            "Another tool for Ctrl+Shift+G and Agent mode.",
            vec![(
                "Add agent".into(),
                ButtonAction::OpenSheet(SheetKind::AddAgent),
            )],
        )
        .record_group("agent-tools")
        .user_data(),
    );
    let editor = context
        .sheet
        .filter(|sheet| sheet.kind == SheetKind::AddAgent);
    let Some(editor) = editor else {
        return rows;
    };
    let descriptions = [
        "The name the agent picker lists.",
        "What is typed into the new pane's shell to start it.",
    ];
    for (place, (label, description)) in editor.kind.fields().iter().zip(descriptions).enumerate() {
        rows.push(
            Row::field("", *label, description, editor.values[place].clone(), text)
                .sheet_field(place)
                .record_group(EDITOR_GROUP)
                .field_width(t::AI_MODEL_FIELD_WIDTH)
                .user_data(),
        );
    }
    rows.push(
        Row::buttons(
            "New agent",
            "Added at the end of the list.",
            vec![("Done".into(), ButtonAction::AddAgent)],
        )
        .record_group(EDITOR_GROUP)
        .user_data(),
    );
    rows
}

/// The page's rows, in order: the access of new agent panes, the notifications, then one row per agent tool and Add
/// agent (neither tools nor Add agent in Post-AI mode, as the Keys page leaves out the agent shortcuts).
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
    rows.extend(notification_rows(context));
    // The planted fault `agent-rows-capped-16` shows only the first 16 tools.
    let shown = if faults.is("agent-rows-capped-16") {
        16
    } else {
        ACP_KEYS.len()
    };
    for (index, tool) in config.agents.iter().enumerate().take(shown) {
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
                    let acp = if place == index {
                        Some(text)
                    } else {
                        agent.acp_command.as_deref()
                    };
                    let acp = acp.filter(|acp| !acp.is_empty() || empty_kept);
                    entry(&agent.name, &agent.command, acp)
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
        row = row
            .landmark("agent-tool-row", index as u32, fields)
            .removable(index)
            .user_data();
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
    let mut add = add_rows(context);
    if config.agents.is_empty()
        && let Some(first) = add.first_mut()
    {
        first.group = Some("Agent tools");
    }
    rows.extend(add);
    rows
}
