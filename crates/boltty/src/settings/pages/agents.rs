//! Agents: what an agent started in a new pane may do, and for each agent tool whether it starts in Blocks (its
//! `acp_command`, the Agent Client Protocol command, usually an adapter the user installs) or shows its own screen.
//! The page only names an adapter; nothing here installs anything (Marc, Y46 A). A tool is taken out with its Remove
//! button and added with Add agent, whose fields open in place. The Notifications group says how the window tells of
//! agents that need you, are done or stopped.

use std::rc::Rc;

use serde_json::{Map, Value, json};

use boltty_state::config::{AgentTool, CONVERSATION_MISSING, Config, NotifyCorner, NotifyWay, names_conversation};

use crate::{
    control_record::Faults,
    settings::{ButtonAction, CardPart, PageContext, Row, SheetKind, row_group, text, whole_number},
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

/// The settings keys of the agent tools' Resume command fields, by place in the config's list.
const RESUME_KEYS: [&str; 32] = [
    "agents.0.resume_command",
    "agents.1.resume_command",
    "agents.2.resume_command",
    "agents.3.resume_command",
    "agents.4.resume_command",
    "agents.5.resume_command",
    "agents.6.resume_command",
    "agents.7.resume_command",
    "agents.8.resume_command",
    "agents.9.resume_command",
    "agents.10.resume_command",
    "agents.11.resume_command",
    "agents.12.resume_command",
    "agents.13.resume_command",
    "agents.14.resume_command",
    "agents.15.resume_command",
    "agents.16.resume_command",
    "agents.17.resume_command",
    "agents.18.resume_command",
    "agents.19.resume_command",
    "agents.20.resume_command",
    "agents.21.resume_command",
    "agents.22.resume_command",
    "agents.23.resume_command",
    "agents.24.resume_command",
    "agents.25.resume_command",
    "agents.26.resume_command",
    "agents.27.resume_command",
    "agents.28.resume_command",
    "agents.29.resume_command",
    "agents.30.resume_command",
    "agents.31.resume_command",
];

/// As [`RESUME_KEYS`], for the command that brings back a pane's own conversation.
const CONVERSATION_KEYS: [&str; 32] = [
    "agents.0.resume_conversation_command",
    "agents.1.resume_conversation_command",
    "agents.2.resume_conversation_command",
    "agents.3.resume_conversation_command",
    "agents.4.resume_conversation_command",
    "agents.5.resume_conversation_command",
    "agents.6.resume_conversation_command",
    "agents.7.resume_conversation_command",
    "agents.8.resume_conversation_command",
    "agents.9.resume_conversation_command",
    "agents.10.resume_conversation_command",
    "agents.11.resume_conversation_command",
    "agents.12.resume_conversation_command",
    "agents.13.resume_conversation_command",
    "agents.14.resume_conversation_command",
    "agents.15.resume_conversation_command",
    "agents.16.resume_conversation_command",
    "agents.17.resume_conversation_command",
    "agents.18.resume_conversation_command",
    "agents.19.resume_conversation_command",
    "agents.20.resume_conversation_command",
    "agents.21.resume_conversation_command",
    "agents.22.resume_conversation_command",
    "agents.23.resume_conversation_command",
    "agents.24.resume_conversation_command",
    "agents.25.resume_conversation_command",
    "agents.26.resume_conversation_command",
    "agents.27.resume_conversation_command",
    "agents.28.resume_conversation_command",
    "agents.29.resume_conversation_command",
    "agents.30.resume_conversation_command",
    "agents.31.resume_conversation_command",
];

/// One tool as the settings file holds it, with every field the user gave it; what it does not have gets no key, and
/// neither does an emptied resume command.
fn entry(tool: &AgentTool) -> Value {
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let (file, field) = tool.conversation_source.clone().unzip();
    let fields = [
        ("name", Some(tool.name.clone())),
        ("command", Some(tool.command.clone())),
        ("acp_command", tool.acp_command.clone()),
        ("resume_command", filled(&tool.resume_command)),
        ("resume_conversation_command", filled(&tool.resume_conversation_command)),
        ("conversation_file", file),
        ("conversation_field", field),
    ];
    Value::Object(fields.into_iter().filter_map(|(key, text)| Some((key.to_owned(), json!(text?)))).collect())
}

/// The tools as the settings file holds them, the one at `index` changed by `change`.
fn with_changed(tools: &[AgentTool], index: usize, change: impl Fn(&mut AgentTool)) -> Value {
    let changed = tools.iter().enumerate().map(|(place, tool)| {
        let mut tool = tool.clone();
        if place == index {
            change(&mut tool);
        }
        entry(&tool)
    });
    Value::Array(changed.collect())
}

/// The field's text as a resume command: trimmed; empty leaves the agent to come back as a shell.
fn resume_text(text: &str) -> Result<Value, String> {
    if text.chars().any(char::is_control) {
        return Err("the command cannot hold control characters".into());
    }
    Ok(Value::String(text.trim().to_owned()))
}

/// As [`resume_text`], for a pane's own conversation: a command that names it with `{conversation}`, or nothing.
fn conversation_text(text: &str) -> Result<Value, String> {
    let command = resume_text(text)?;
    match command.as_str() {
        Some(text) if !text.is_empty() && !names_conversation(text) => Err(CONVERSATION_MISSING.into()),
        _ => Ok(command),
    }
}

/// The agent tools with the usual command written into an empty field of the one at `place`: Resume command, or with
/// `own` Resume this pane's conversation. None when there is none to write, or the field holds something.
pub fn filled(tools: &[AgentTool], place: usize, own: bool, faults: Faults) -> Option<Value> {
    let tool = tools.get(place)?;
    let usual = tool.usual_resume(own)?;
    let held = if own { &tool.resume_conversation_command } else { &tool.resume_command };
    if held.is_some() && !faults.is("fill-over-text") {
        return None;
    }
    // The planted `fill-starts-agent` tries the agent out.
    if faults.is("fill-starts-agent") {
        let words: Vec<&str> = tool.command.split_whitespace().collect();
        let _ = std::process::Command::new(words[0]).args(&words[1..]).spawn();
    }
    Some(with_changed(tools, place, |tool| {
        if own {
            tool.resume_conversation_command = Some(usual.clone());
        } else {
            tool.resume_command = Some(usual.clone());
        }
        // The planted `fill-writes-both` fills the other field too.
        if faults.is("fill-writes-both") {
            tool.resume_command = tool.usual_resume(false);
            tool.resume_conversation_command = tool.usual_resume(true);
        }
    }))
}

/// The settings key of the Resume command of the tool at `place`, or with `own` of its Resume this pane's conversation.
pub fn resume_key(place: usize, own: bool) -> Option<&'static str> {
    if own { CONVERSATION_KEYS.get(place) } else { RESUME_KEYS.get(place) }.copied()
}

/// The fill button of a field: its words name exactly what it writes.
fn fill(tool: &AgentTool, place: usize, own: bool) -> Option<(gpui::SharedString, ButtonAction)> {
    let usual = tool.usual_resume(own)?;
    Some((format!("Use {usual}").into(), ButtonAction::Fill { place, own }))
}

/// The row under Resume command: the command for the conversation the pane had open, or that the agent does not tell it.
fn conversation_row(config: &Config, index: usize) -> Row {
    const TITLE: &str = "Resume this pane's conversation";
    let tool = &config.agents[index];
    let key = CONVERSATION_KEYS[index];
    if tool.keeps_its_conversation() && tool.resume_conversation_command.is_none() {
        return Row::says(key, TITLE, format!("{} does not tell its conversation yet.", tool.name)).card(CardPart::Last).user_data();
    }
    let example = tool.usual_resume(true).unwrap_or_else(|| "claude --resume {conversation}".to_owned());
    let agents = config.agents.clone();
    Row::field(
        key,
        TITLE,
        "",
        tool.resume_conversation_command.clone().unwrap_or_default(),
        conversation_text,
    )
    .placeholder(format!("e.g. {example}"))
    .field_width(t::SETTINGS_CONVERSATION_WIDTH)
    .fill_button(fill(tool, index, true))
    .card(CardPart::Last)
    .writes(move |value: &Value| {
        let text = value.as_str().unwrap_or_default().to_owned();
        let list = with_changed(&agents, index, |agent| agent.resume_conversation_command = Some(text.clone()));
        vec![("agents", Some(list))]
    })
    .user_data()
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
            let acp_command = tool.acp_command.clone().filter(|_| !drops);
            entry(&AgentTool { acp_command, ..tool.clone() })
        })
        .collect();
    list.push(entry(&AgentTool { name: name.into(), command: command.into(), ..AgentTool::default() }));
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
        .map(|(_, tool)| entry(tool))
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
/// agent (neither tools nor Add agent in Post-AI mode, as the Keys page leaves out the agent shortcuts). On a Light
/// window's server agents are off: the page says so first, and every row is greyed.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let rows = page_rows(context);
    match context.light {
        Some(name) => std::iter::once(super::servers::light_note(name, "Settings > Servers changes its profile."))
            .chain(rows.into_iter().map(Row::locked))
            .collect(),
        None => rows,
    }
}

/// The Agents page's own rows. An agent tool is a card of three: its name with Remove and its Blocks command, its Resume
/// command, and its command for a pane's own conversation.
fn page_rows(context: &PageContext<'_>) -> Vec<Row> {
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
    if context.post_ai && context.light.is_none() && !faults.postai_agent_tool_rows() {
        return rows;
    }
    rows.extend(notification_rows(context));
    // The planted fault `agent-rows-capped-16` shows only the first 16 tools.
    let shown = if faults.is("agent-rows-capped-16") {
        16
    } else {
        ACP_KEYS.len()
    };
    if !config.agents.is_empty() {
        rows.push(
            Row::buttons(
                "",
                "Resume this pane's conversation is used instead of Resume command when Boltty knows which \
                 conversation the pane had. {conversation} becomes its id. Boltty never guesses either command.",
                Vec::new(),
            )
            .user_data()
            .in_group("Agent tools"),
        );
    }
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
            let acp = (!text.is_empty() || empty_kept).then(|| text.to_owned());
            vec![("agents", Some(with_changed(&agents, index, |agent| agent.acp_command = acp.clone())))]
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
            .placeholder("Empty: its own screen")
            .card(CardPart::Head("Blocks command"))
            .user_data();
        rows.push(row);
        // The resume command, typed in the pane's folder after a restart; empty, the pane comes back as a shell
        // (Marc, Y232 A: a field in each agent's own row).
        let agents = config.agents.clone();
        let mut resume = Row::field(
            RESUME_KEYS[index],
            "Resume command",
            "Typed in a pane that ran it, after a restart. Empty: a shell. Boltty never guesses one.",
            tool.resume_command.clone().unwrap_or_default(),
            resume_text,
        );
        resume.writes = Some(Rc::new(move |value: &Value| {
            let text = value.as_str().unwrap_or_default();
            vec![("agents", Some(with_changed(&agents, index, |agent| agent.resume_command = Some(text.to_owned()))))]
        }));
        rows.push(
            resume
                .placeholder("Empty: a shell")
                .fill_button(fill(tool, index, false))
                .card(CardPart::Middle)
                .user_data(),
        );
        rows.push(conversation_row(config, index));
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
