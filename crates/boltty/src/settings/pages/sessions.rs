//! Sessions: what a session's name may be, what lists show, the size of a pane several clients show, how many
//! terminals may be open, and what another client may do to this window (mockups/sessions.html, Settings); and what
//! comes back after a restart (mockups/restore.html): the layout, each pane's saved output, the programs to start
//! again and when they start.

use std::rc::Rc;

use boltty_core::{SessionList, SessionNames, SharedPaneSize};
use boltty_state::attach::{Chord, PrefixKeys, SplitPane, StatusLine};
use boltty_state::config::{
    Config, RESTORE_PROGRAM_BYTES, RESTORE_PROGRAMS_MOST, RestoreAgents, RestoreWhen, WindowTabs, finished_output_takes,
};
use serde_json::{Value, json};

use crate::control_record::Faults;
use crate::settings::{ButtonAction, Note, PageContext, Removes, Row, RowControl, whole_number};

/// The settings keys of the programs' rows, by place in `restore_programs`: one for each of the most it may hold.
const PROGRAM_KEYS: [&str; 32] = [
    "restore_programs.0",
    "restore_programs.1",
    "restore_programs.2",
    "restore_programs.3",
    "restore_programs.4",
    "restore_programs.5",
    "restore_programs.6",
    "restore_programs.7",
    "restore_programs.8",
    "restore_programs.9",
    "restore_programs.10",
    "restore_programs.11",
    "restore_programs.12",
    "restore_programs.13",
    "restore_programs.14",
    "restore_programs.15",
    "restore_programs.16",
    "restore_programs.17",
    "restore_programs.18",
    "restore_programs.19",
    "restore_programs.20",
    "restore_programs.21",
    "restore_programs.22",
    "restore_programs.23",
    "restore_programs.24",
    "restore_programs.25",
    "restore_programs.26",
    "restore_programs.27",
    "restore_programs.28",
    "restore_programs.29",
    "restore_programs.30",
    "restore_programs.31",
];

/// The programs list without the one at `place`; None when there is no such program.
pub fn without_program(programs: &[String], place: usize) -> Option<Value> {
    (place < programs.len()).then(|| {
        json!(programs.iter().enumerate().filter(|(at, _)| *at != place).map(|(_, p)| p.clone()).collect::<Vec<_>>())
    })
}

/// A program's field text as an entry: trimmed, without control characters, as the config takes it.
fn program_text(text: &str) -> Result<Value, String> {
    if text.chars().any(char::is_control) {
        return Err("A program cannot hold control characters.".into());
    }
    if text.trim().len() > RESTORE_PROGRAM_BYTES {
        return Err(format!("A program holds at most {RESTORE_PROGRAM_BYTES} bytes."));
    }
    Ok(Value::String(text.trim().to_owned()))
}

/// The choices of "Bring back coding agents", as the menu and the file name them.
pub const RESTORE_AGENTS_CHOICES: [(&str, &str); 3] =
    [("Off", "off"), ("Only those started from Boltty", "boltty"), ("Also those I typed", "typed")];

/// The value `restore_agents` stores for `which`.
pub fn restore_agents_value(which: RestoreAgents) -> &'static str {
    match which {
        RestoreAgents::Off => "off",
        RestoreAgents::Boltty => "boltty",
        RestoreAgents::Typed => "typed",
    }
}

/// "Bring back coding agents", and under it the agents that have no command to come back with (none while no agent
/// comes back).
fn restore_agents_row(config: &Config) -> Row {
    let now = restore_agents_value(config.restore_agents);
    let text = RESTORE_AGENTS_CHOICES.iter().find(|(_, value)| *value == now).map_or(now, |(text, _)| *text);
    let without = config.agents.iter().enumerate().filter(|(_, agent)| {
        agent.resume_command.is_none() && agent.resume_conversation_command.is_none()
    });
    let notes = if config.restore_layout && config.restore_agents != RestoreAgents::Off {
        without
            .map(|(place, agent)| Note {
                about: agent.name.clone(),
                says: "No Resume command: comes back as a shell",
                button: "Set in Agents",
                action: ButtonAction::SetInAgents(place),
            })
            .collect()
    } else {
        Vec::new()
    };
    Row::menu("restore_agents", "Bring back coding agents", "Each comes back through its Resume command.", text)
        .stores(json!(now))
        .notes(notes)
}

/// Restore layout's switch: on Sessions, first in "After a restart" (General under a planted fault).
pub fn restore_layout_row(config: &Config) -> Row {
    Row::switch("restore_layout", "Restore layout", "Bring back tabs, splits, names and folders.", config.restore_layout)
}

/// The "After a restart" group (mockups/restore.html): Restore layout, the saved lines and how often, the programs
/// to start again and when. With Restore layout off the others cannot change.
fn restore_rows(config: &Config, faults: Faults) -> Vec<Row> {
    let on = config.restore_layout;
    // The planted `restore-layout-in-general` leaves Restore layout on General.
    let in_general = faults.is("restore-layout-in-general");
    let mut rows = Vec::new();
    if !in_general {
        rows.push(restore_layout_row(config));
    }
    rows.extend([
        Row::field(
            "restore_scrollback_lines",
            "Saved lines per pane",
            "0 to 10,000; 0 saves no output. Known secrets are masked before saving; one Boltty does not recognise is \
             saved as printed.",
            config.restore_scrollback_lines.to_string(),
            whole_number,
        )
        .within_saying(0, 10_000, "Saved lines takes a number from 0 to 10,000."),
        Row::field(
            "restore_save_seconds",
            "Save every",
            "Seconds, 5 to 600. Also when you leave and when the server stops.",
            config.restore_save_seconds.to_string(),
            whole_number,
        )
        .within_saying(5, 600, "Save every takes a number from 5 to 600."),
    ]);
    rows.push(restore_agents_row(config));
    let first = rows.remove(0);
    rows.insert(0, first.in_group("After a restart"));
    // The programs: one row each, its text editable (emptied, it goes), with Remove; then Add a program.
    for (index, program) in config.restore_programs.iter().enumerate().take(PROGRAM_KEYS.len()) {
        let programs = config.restore_programs.clone();
        let mut row = Row::field(
            PROGRAM_KEYS[index],
            if index == 0 { "Programs to start again" } else { "" },
            if index == 0 { "A pane running exactly one of these gets it typed at its new prompt. A pane's menu adds to this list." } else { "" },
            program.clone(),
            program_text,
        );
        row.writes = Some(Rc::new(move |value: &Value| {
            let text = value.as_str().unwrap_or_default();
            let list: Vec<Value> = programs
                .iter()
                .enumerate()
                .filter_map(|(at, p)| if at == index { (!text.is_empty()).then(|| json!(text)) } else { Some(json!(p)) })
                .collect();
            vec![("restore_programs", Some(Value::Array(list)))]
        }));
        rows.push(row.removes(Removes::Program, index).user_data());
    }
    if config.restore_programs.len() < RESTORE_PROGRAMS_MOST {
        let programs = config.restore_programs.clone();
        let empty = programs.is_empty();
        let mut add = Row::field(
            "restore_programs.add",
            if empty { "Programs to start again" } else { "Add a program" },
            if empty {
                "None. A restored pane starts nothing. Exactly as typed, e.g. cargo watch -x check."
            } else {
                "Exactly as typed, e.g. cargo watch -x check."
            },
            String::new(),
            program_text,
        );
        add.writes = Some(Rc::new(move |value: &Value| {
            let text = value.as_str().unwrap_or_default();
            if text.is_empty() {
                return Vec::new();
            }
            let mut list: Vec<Value> = programs.iter().map(|p| json!(p)).collect();
            list.push(json!(text));
            vec![("restore_programs", Some(Value::Array(list)))]
        }));
        rows.push(add.user_data());
    }
    rows.push(Row::segments(
        "restore_when",
        "Start programs and agents",
        "Typed into the new shells.",
        &[("When you first connect", json!("connect")), ("As the server starts", json!("start"))],
        &json!(match config.restore_when {
            RestoreWhen::Connect => "connect",
            RestoreWhen::Start => "start",
        }),
    ));
    if !on {
        for row in rows.iter_mut().skip(usize::from(!in_general)) {
            row.enabled = false;
        }
    }
    // The planted `restore-row-not-written` shows each row's value and writes nothing.
    if faults.is("restore-row-not-written") {
        for row in &mut rows {
            row.writes = Some(Rc::new(|_: &Value| Vec::new()));
        }
    }
    rows
}

/// The Session names menu's choices: what each says and the value it stores.
pub const SESSION_NAMES_CHOICES: [(&str, &str); 3] = [
    ("Title: any name, unique", "title"),
    ("Title and a unique handle", "title_and_handle"),
    ("Plain: letters, digits, - _ .", "plain"),
];

/// The value `session_names` stores for `names`.
pub fn session_names_value(names: SessionNames) -> &'static str {
    match names {
        SessionNames::Title => "title",
        SessionNames::TitleAndHandle => "title_and_handle",
        SessionNames::Plain => "plain",
    }
}

/// The "Commands typed in a pane" row. While the file asks for more than the server applies, the row shows the value
/// in force and says what the file asks; the line under the title bar answers.
fn pane_commands_row(applied: Option<&str>, file: &str) -> Row {
    let label = crate::main_window::sessions::pane_commands_label;
    let waiting = applied.filter(|applied| *applied != file);
    let description = match waiting {
        Some(applied) => format!(
            "The settings file says \u{201c}{}\u{201d}. \u{201c}{}\u{201d} stays until you answer.",
            label(file),
            label(applied)
        ),
        None => "The basic actions: list, rename this tab, create, switch, detach. Never your full rights. With \
                 Nothing, such a command counts as an agent."
            .to_owned(),
    };
    Row::menu("pane_commands", "Commands typed in a pane", description, label(waiting.unwrap_or(file)))
}

/// A Ctrl chord typed into a field, as the file stores it (`ctrl+space`), or why it is refused; `none` too when
/// `allow_none`.
fn chord(text: &str, allow_none: bool) -> Result<Value, String> {
    let lower = text.trim().to_ascii_lowercase();
    if allow_none && lower == "none" {
        return Ok(json!("none"));
    }
    if lower == "ctrl+i" || lower == "ctrl+m" {
        let sent = if lower == "ctrl+i" { "Tab" } else { "Enter" };
        return Err(format!("A terminal sends {} as {sent}. Choose another.", text.trim()));
    }
    match Chord::parse(&lower) {
        Some(_) => Ok(json!(lower)),
        None if allow_none => Err("Takes Ctrl with a letter, Space or \\, or none.".to_owned()),
        None => Err("Takes Ctrl with a letter, Space or \\.".to_owned()),
    }
}

fn prefix_chord(text: &str) -> Result<Value, String> {
    chord(text, true)
}

fn detach_chord(text: &str) -> Result<Value, String> {
    chord(text, false)
}

/// The Session names row's description, with the `count` of sessions that have a title and no handle.
fn names_description(count: u64) -> String {
    let base = "What a name may be. Changing it renames nothing.";
    match count {
        0 => base.to_owned(),
        1 => format!("{base} 1 session has no handle: only its id finds it."),
        _ => format!("{base} {count} sessions have no handle: only their ids find them."),
    }
}

/// The Sessions page's rows.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    let sessions = &config.sessions;
    let attach = &config.attach;
    let names = session_names_value(sessions.session_names);
    let names_text = SESSION_NAMES_CHOICES
        .iter()
        .find(|(_, value)| *value == names)
        .map_or(names, |(text, _)| *text);
    vec![
        Row::menu(
            "session_names",
            "Session names",
            names_description(if names == "title_and_handle" { context.without_handle } else { 0 }),
            names_text,
        )
        .stores(json!(names))
        .in_group("Sessions"),
        Row::segments(
            "session_list",
            "Session lists show",
            "In boltty-cli ls and the pickers.",
            &[("Named", json!("named")), ("Every tab", json!("all"))],
            &json!(match sessions.session_list {
                SessionList::Named => "named",
                SessionList::All => "all",
            }),
        ),
        Row::segments(
            "shared_pane_size",
            "Size with several clients",
            "Which client sets a pane's size.",
            &[
                ("Last typed", json!("latest")),
                ("Smallest", json!("smallest")),
                ("Largest", json!("largest")),
            ],
            &json!(match sessions.shared_pane_size {
                SharedPaneSize::Latest => "latest",
                SharedPaneSize::Smallest => "smallest",
                SharedPaneSize::Largest => "largest",
            }),
        ),
        Row::field(
            "max_terminals",
            "Terminals at most",
            "8 to 256. Lowering it closes nothing.",
            sessions.max_terminals.to_string(),
            whole_number,
        )
        .within(8, 256),
        Row::segments(
            "detached_window",
            "Detached windows",
            "When another client detaches this window from a session: cover it with Show here, or never detach.",
            &[("Cover", json!("cover")), ("Never", json!("never"))],
            &json!(if sessions.detach_others { "cover" } else { "never" }),
        ),
        pane_commands_row(context.pane_commands_applied, sessions.pane_commands.name())
        .stores(json!(sessions.pane_commands.name()))
        .in_group("From inside a pane"),
        Row::switch(
            "session_menu_entries",
            "Session entries in a tab's menu",
            "Copy attach command and Detach other clients.",
            config.session_menu_entries,
        ),
        Row::field(
            "attach_prefix",
            "Prefix in an attached terminal",
            "A Ctrl chord, or none. From the next attach.",
            attach.prefix.map_or_else(|| "none".to_owned(), Chord::label),
            prefix_chord,
        )
        .in_group("Attached terminals"),
        {
            let row = Row::field(
                "attach_detach_key",
                "Detach key without a prefix",
                "Used only when the prefix is none.",
                attach.detach_key.label(),
                detach_chord,
            );
            if attach.prefix.is_some() { row.locked() } else { row }
        },
        Row::segments(
            "attach_split_pane",
            "Attaching to splits shows",
            "An attached terminal draws one pane at a time.",
            &[("Last focused pane", json!("focused")), ("Picker first", json!("picker"))],
            &json!(match attach.split_pane {
                SplitPane::Focused => "focused",
                SplitPane::Picker => "picker",
            }),
        ),
        Row::segments(
            "attach_status_line",
            "Status line",
            "Where an attached terminal shows the session, its flags and the computer's name.",
            &[("Top", json!("top")), ("Bottom", json!("bottom"))],
            &json!(match attach.status_line {
                StatusLine::Top => "top",
                StatusLine::Bottom => "bottom",
            }),
        ),
        Row::segments(
            "attach_prefix_keys",
            "Keys after the prefix",
            "tmux's adds o and the arrows for the session's other panes, and ? for the keys.",
            &[("tmux's", json!("tmux")), ("Fewer", json!("minimal"))],
            &json!(match attach.prefix_keys {
                PrefixKeys::Tmux => "tmux",
                PrefixKeys::Minimal => "minimal",
            }),
        ),
        Row::switch(
            "attach_forward_clipboard",
            "Pass copies to the outer terminal",
            "Lets a program's copy reach the clipboard of the terminal you attached from. Reading it is never passed on.",
            sessions.forward_clipboard,
        ),
        Row::switch(
            "keep_shells_on_upgrade",
            "Keep shells across a server upgrade",
            "Off: an update ends every shell, after a warning.",
            config.keep_shells_on_upgrade,
        )
        .in_group("Session server"),
    ]
    .into_iter()
    .chain(window_rows(config))
    .chain(log_rows(config))
    .chain(kept_output_rows(config, context.faults))
    .chain(restore_rows(config, context.faults))
    .collect()
}

/// A log folder as typed: an absolute folder, or nothing for the default one.
fn log_folder(text: &str) -> Result<Value, String> {
    let folder = text.trim();
    if folder.is_empty() {
        return Ok(Value::Null);
    }
    if std::path::Path::new(folder).is_absolute() {
        Ok(json!(folder))
    } else {
        Err("Log folder takes an absolute folder, such as /srv/boltty-logs.".to_owned())
    }
}

/// The "Logs" group: what every server's logs share (where, how big a file grows, how long they are kept). Whether a
/// server logs, and what, is its own Logs row on Settings > Servers.
fn log_rows(config: &Config) -> Vec<Row> {
    let folder = config.log_folder.as_ref().map(|folder| folder.display().to_string()).unwrap_or_default();
    vec![
        Row::field(
            "log_folder",
            "Log folder",
            "Each server logs in a folder of its own under it. Empty: the state folder's boltty/logs.",
            folder,
            log_folder,
        )
        // An empty field takes the key out of the file: the default folder.
        .writes(|value| vec![("log_folder", (!value.is_null()).then(|| value.clone()))])
        .in_group("Logs"),
        Row::field(
            "log_file_mib",
            "Log file size",
            "MiB. A file that reaches it moves aside as .1, .2 and so on; nothing is deleted.",
            config.log_file_mib.to_string(),
            whole_number,
        )
        .within_saying(1, 4096, "Log file size takes a number from 1 to 4096."),
        Row::field(
            "log_keep_days",
            "Keep logs for",
            "Days. 0 keeps every log; otherwise older session folders go when the server starts.",
            config.log_keep_days.to_string(),
            whole_number,
        )
        .within_saying(0, 36_500, "Keep logs for takes a number from 0 to 36,500."),
    ]
}

/// What the banner says to a size Finished commands' output does not take.
const FINISHED_OUTPUT_PROBLEM: &str = "Finished commands' output takes 0 (no limit) or a number from 16 to 4096.";

/// The text of Finished commands' output as its number: 0, or from the size that holds a whole command.
fn finished_output(text: &str) -> Result<Value, String> {
    whole_number(text).and_then(|value| {
        if value.as_u64().is_some_and(finished_output_takes) { Ok(value) } else { Err(FINISHED_OUTPUT_PROBLEM.to_owned()) }
    })
}

/// The "Kept output" group: how much of what programs print the session server keeps in memory for scripts and agents,
/// beside the lines a pane shows. The planted faults: `kept-rows-ungrouped` leaves out the group's label,
/// `kept-rows-not-written` writes nothing, `kept-rows-take-any` passes every whole number on to the settings file.
fn kept_output_rows(config: &Config, faults: Faults) -> Vec<Row> {
    let mut rows = vec![
        Row::field(
            "shell_output_mib",
            "Shell output",
            "MiB, 1 to 8, for each pane with your shell. More lets scripts and agents read further back and takes more \
             memory. Your scrollback is not part of it.",
            config.sessions.shell_output_mib.to_string(),
            whole_number,
        )
        .within_saying(1, 8, "Shell output takes a number from 1 to 8.")
        .in_group("Kept output"),
        Row::field(
            "finished_output_mib",
            "Finished commands' output",
            "MiB for each pane, 16 to 4096; 0 is no limit. For commands scripts and agents start in a pane: past it the \
             oldest output goes and can no longer be read, exit codes stay.",
            config.sessions.finished_output_mib.to_string(),
            finished_output,
        )
        .within_saying(0, 4096, FINISHED_OUTPUT_PROBLEM),
    ];
    for row in &mut rows {
        if faults.is("kept-rows-ungrouped") {
            row.group = None;
        }
        if faults.is("kept-rows-not-written") {
            row.writes = Some(Rc::new(|_: &Value| Vec::new()));
        }
        if faults.is("kept-rows-take-any") {
            row.range = None;
            row.range_problem = None;
            if let RowControl::Field { parse, .. } = &mut row.control {
                *parse = whole_number;
            }
        }
    }
    rows
}

/// The "Windows" group (mockups/instances-windows.html): which tabs a window shows, and whether starting Boltty with
/// no window open brings back the windows of the last session. A window takes either at its next start.
fn window_rows(config: &Config) -> Vec<Row> {
    vec![
        Row::segments(
            "window_tabs",
            "Windows show",
            "Own tabs: each window its own, as GNOME Terminal does. Every tab: every window shows all of them.",
            &[("Own tabs", json!("own")), ("Every tab", json!("all"))],
            &json!(match config.window_tabs {
                WindowTabs::Own => "own",
                WindowTabs::All => "all",
            }),
        )
        .in_group("Windows"),
        Row::switch(
            "reopen_windows",
            "Reopen windows at start",
            "Starting Boltty with no window open brings back the windows that were open when the last one closed.",
            config.reopen_windows,
        ),
    ]
}
