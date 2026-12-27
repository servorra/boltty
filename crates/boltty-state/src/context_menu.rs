//! The menu a right-click opens over a terminal pane, as in the mockup Marc approved on 2026-11-13: Ptyxis's rows
//! (links, copy and paste, find, reset) plus Boltty's own (splits, the agent, agent access, close pane). This holds
//! which rows it shows for what is under the pointer and which row the keyboard has selected; the window draws it and
//! runs the rows.
//!
//! Keys: the menu opens with no row selected. Down selects the next row and Up the previous one; from no selection,
//! Down selects the first row and Up the last. Greyed rows are skipped, and the selection stops at either end, as
//! every list of the window does. Enter picks the selected row.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use boltty_api::Client;
use serde_json::json;

use crate::{
    keys::Chord,
    list_selection::{ListKey, ListSelection, ListStep},
};

/// What a row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    OpenLink,
    CopyLink,
    Copy,
    Paste,
    SelectAll,
    CopyCommand,
    CopyOutput,
    RunAgain,
    /// AI help: the help panel with this block attached.
    AskAbout,
    Find,
    /// The compose box over this pane.
    Compose,
    SplitRight,
    SplitBelow,
    StartAgent,
    AgentAccess,
    /// The pane's Classic mode: the shell's own prompt, no editing line, no agent support.
    ClassicMode,
    /// Puts the running command on `restore_programs`, or takes it off.
    StartAgain,
    Reset,
    ResetClear,
    ClosePane,
}

/// Whether the pane's running command starts again after a restart, and whether that can be changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartAgain {
    /// The command as `restore_programs` holds it, when it has one line to hold.
    pub command: Option<String>,
    /// It is on the list.
    pub on: bool,
    /// Why it cannot go on the list.
    pub why: Option<&'static str>,
}

impl StartAgain {
    /// From the server's answer to `restore_program_check` and the list in the settings.
    pub fn of(answer: &serde_json::Value, programs: &[String]) -> Self {
        let command = answer["command"].as_str().map(str::to_owned);
        let on = command.as_ref().is_some_and(|command| programs.contains(command));
        let why = if on { None } else { answer["reason"].as_str().map(reason_text) };
        // Without a command there is nothing to put on the list, whatever the answer.
        let why = why.or((command.is_none() && !on).then(|| reason_text("line_unknown")));
        StartAgain { command, on, why }
    }
}

/// A reason of `restore_program_check` as the menu words it.
fn reason_text(reason: &str) -> &'static str {
    match reason {
        "nothing_running" => "Nothing is running here.",
        "agent" => "Agents come back by their Resume command.",
        "several_lines" => "More than one line, so it cannot be saved.",
        "control_character" => "It holds a control character, so it cannot be saved.",
        "too_long" => "Longer than 256 bytes, so it cannot be saved.",
        "secret" => "It holds a secret, so it is not saved.",
        "list_full" => "The list already holds 32 programs.",
        _ => "Boltty cannot tell how this was typed.",
    }
}

/// A finished command block under the pointer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub id: String,
    pub command: String,
}

/// What is under the pointer when the menu opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// A web address under the pointer.
    pub link: Option<String>,
    pub block: Option<Block>,
    /// The pane holds a selection with text in it.
    pub selection: bool,
    /// Post-AI mode: no agent rows.
    pub post_ai: bool,
    /// Agents may use this pane.
    pub access: bool,
    /// The pane is Classic: no agent is started there and its agent access stays off.
    pub classic: bool,
    /// The running command's place on Programs to start again; None when the server cannot say.
    pub again: Option<StartAgain>,
}

/// One row: what it does, its label, the shortcut shown at its right end (empty for none), and whether it can act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub item: Item,
    pub label: &'static str,
    pub keys: &'static str,
    pub enabled: bool,
    /// Why a greyed row cannot act, shown under it.
    pub why: Option<&'static str>,
}

/// Rows drawn together, with a line between sections; some have a heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub heading: Option<&'static str>,
    pub rows: Vec<Row>,
}

fn row(item: Item, label: &'static str, keys: &'static str, enabled: bool) -> Row {
    Row {
        item,
        label,
        keys,
        enabled,
        why: None,
    }
}

fn section(rows: Vec<Row>) -> Section {
    Section {
        heading: None,
        rows,
    }
}

/// The menu's sections, top to bottom, for what is under the pointer.
pub fn sections(context: &Context) -> Vec<Section> {
    let mut sections = Vec::new();
    if context.link.is_some() {
        sections.push(section(vec![
            row(Item::OpenLink, "Open link", "Ctrl+click", true),
            row(Item::CopyLink, "Copy link", "", true),
        ]));
    }
    sections.push(section(vec![
        row(Item::Copy, "Copy", "Ctrl+Shift+C", context.selection),
        row(Item::Paste, "Paste", "Ctrl+Shift+V", true),
        row(Item::SelectAll, "Select all", "", true),
    ]));
    if context.block.is_some() {
        let mut rows = vec![
            row(Item::CopyCommand, "Copy command", "", true),
            row(Item::CopyOutput, "Copy output", "", true),
            row(Item::RunAgain, "Run again", "", true),
        ];
        // Ask about this, on every block (AI help, Y56 B); none in Post-AI mode.
        if !context.post_ai {
            rows.push(row(Item::AskAbout, "Ask about this", "", true));
        }
        sections.push(Section {
            heading: Some("This command"),
            rows,
        });
    }
    let mut tools = vec![
        row(Item::Find, "Find…", "Ctrl+Shift+F", true),
        row(Item::Compose, "Compose", "Ctrl+Shift+Enter", true),
        row(Item::SplitRight, "Split right", "Ctrl+Shift+D", true),
        row(Item::SplitBelow, "Split below", "Ctrl+Shift+E", true),
    ];
    if !context.post_ai {
        tools.push(row(
            Item::StartAgent,
            "Start an agent here…",
            "Ctrl+Shift+G",
            !context.classic,
        ));
        tools.push(row(
            Item::AgentAccess,
            "Agent access",
            if context.access { "On" } else { "Off" },
            !context.classic,
        ));
    }
    tools.push(row(
        Item::ClassicMode,
        "Classic mode",
        if context.classic { "On" } else { "Off" },
        true,
    ));
    if let Some(again) = &context.again {
        let state = if again.on { "On" } else { "Off" };
        let row = row(Item::StartAgain, "Start this again after a restart", state, again.why.is_none());
        tools.push(Row { why: again.why, ..row });
    }
    sections.push(section(tools));
    sections.push(section(vec![
        row(Item::Reset, "Reset terminal", "", true),
        row(Item::ResetClear, "Reset and clear", "", true),
    ]));
    sections.push(section(vec![row(
        Item::ClosePane,
        "Close pane",
        "Ctrl+Shift+W",
        true,
    )]));
    sections
}

/// An open menu: its sections and the row the keyboard selected, counted over all sections top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub context: Context,
    sections: Vec<Section>,
    selection: ListSelection,
}

impl Menu {
    pub fn new(context: Context) -> Self {
        let sections = sections(&context);
        let len = sections.iter().map(|section| section.rows.len()).sum();
        Menu {
            context,
            sections,
            selection: ListSelection::new(len),
        }
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The row at a place counted over all sections.
    pub fn row(&self, index: usize) -> Option<&Row> {
        self.sections
            .iter()
            .flat_map(|section| &section.rows)
            .nth(index)
    }

    pub fn selected(&self) -> Option<usize> {
        self.selection.selected()
    }

    /// A key while the menu has the keyboard: the arrows, Home and End move the selection over the rows that can
    /// act, and Enter picks the selected row.
    pub fn key(&mut self, chord: Chord) -> ListKey {
        let Some(step) = ListStep::of(chord) else {
            return match self.selection.key(chord) {
                ListKey::Pick(index) if !self.enabled(index) => ListKey::Ignored,
                other => other,
            };
        };
        let onward = match step {
            ListStep::First | ListStep::Down => ListStep::Down,
            ListStep::Last | ListStep::Up => ListStep::Up,
        };
        let mut probe = self.selection;
        probe.step(step);
        // A greyed row is passed over in the same direction; with none past it, the selection stays where it was.
        while let Some(index) = probe.selected() {
            if self.enabled(index) {
                self.selection = probe;
                break;
            }
            probe.step(onward);
            if probe.selected() == Some(index) {
                break;
            }
        }
        ListKey::Moved
    }

    fn enabled(&self, index: usize) -> bool {
        self.row(index).is_some_and(|row| row.enabled)
    }
}

/// The largest output the menu copies at once, as today's window: anything longer is copied by a byte range through the
/// API, so one reply stays well inside the socket's line limit.
const MAX_COPY_BYTES: usize = 64 * 1024;

/// A finished block's output, as the server copies it (with secrets masked): it is selected whole on the server first,
/// as the block's own Copy does, through the owner's palette requests. Large or cut-short output has to be copied by a
/// byte range through the API instead.
pub fn block_output(client: &Client, tab: &str, block: &str) -> Result<Vec<u8>, String> {
    let view = client
        .palette_action("view", &json!({"tab_id": tab, "limit": 64}), true)
        .map_err(|e| format!("reading the command's output: {}", e.message))?;
    let listed = view["blocks"]
        .as_array()
        .and_then(|blocks| {
            blocks
                .iter()
                .find(|b| b["block_id"].as_str() == Some(block))
        })
        .ok_or("this command is no longer on screen")?;
    let len = listed["output"]
        .as_str()
        .ok_or("the server sent no output for this command")?
        .len();
    if listed["truncated"].as_bool().unwrap_or(false) || len > MAX_COPY_BYTES {
        return Err(
            "this output is too long to copy from the menu; copy a byte range through the API"
                .into(),
        );
    }
    let args = json!({"tab_id": tab, "block_id": block, "start": 0, "end": len});
    client
        .palette_action("select", &args, true)
        .map_err(|e| format!("selecting the command's output: {}", e.message))?;
    let copied = client
        .palette_action("copy", &json!({"tab_id": tab, "block_id": block}), true)
        .map_err(|e| format!("copying the command's output: {}", e.message))?;
    STANDARD
        .decode(
            copied["data"]
                .as_str()
                .ok_or("the server sent no copied output")?,
        )
        .map_err(|e| format!("reading the copied output: {e}"))
}

/// The bytes that type a block's command again and run it, for a server that does not do it itself; an error for one
/// that cannot be typed (empty, or with control characters that would do something else in the shell) or that is shown
/// with a secret masked, which would run with stars in its place.
pub fn rerun_bytes(command: &str) -> Result<Vec<u8>, String> {
    if command.trim().is_empty() || command.chars().any(char::is_control) {
        return Err("this command cannot be typed again".into());
    }
    if command.contains("****") {
        return Err("This command holds a secret; type it again.".into());
    }
    Ok(format!("{command}\r").into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Key, Mods};

    fn press(menu: &mut Menu, keys: &[Key]) -> ListKey {
        let mut last = ListKey::Ignored;
        for key in keys {
            last = menu.key(Chord::new(Mods::NONE, *key));
        }
        last
    }

    fn picked(menu: &Menu, result: ListKey) -> Option<Item> {
        match result {
            ListKey::Pick(index) => menu.row(index).map(|row| row.item),
            _ => None,
        }
    }

    #[test]
    fn keys_skip_greyed_rows_and_post_ai_drops_the_agent_rows() {
        use Key::{Down as D, Enter as E, Up as U};
        // Worked out from the approved rows with Compose after Find…: with nothing selected, Copy is greyed, so
        // Down x4 is Paste, Select all, Find…, Compose and Down x5 Split right; Up from no selection is Close pane.
        let mut menu = Menu::new(Context::default());
        let result = press(&mut menu, &[D, D, D, D, E]);
        assert_eq!(picked(&menu, result), Some(Item::Compose));
        let mut menu = Menu::new(Context::default());
        let result = press(&mut menu, &[D, D, D, D, D, E]);
        assert_eq!(picked(&menu, result), Some(Item::SplitRight));
        let mut menu = Menu::new(Context::default());
        let result = press(&mut menu, &[U, E]);
        assert_eq!(picked(&menu, result), Some(Item::ClosePane));
        let block = Block {
            id: "b1".into(),
            command: "echo hi".into(),
        };
        let mut menu = Menu::new(Context {
            selection: true,
            block: Some(block),
            ..Context::default()
        });
        let result = press(&mut menu, &[D, D, D, D, D, E]);
        assert_eq!(picked(&menu, result), Some(Item::CopyOutput));
        // Post-AI: Paste, Select all, Find…, Compose, Split right, Split below, Classic mode, Reset terminal, Reset and
        // clear.
        let mut menu = Menu::new(Context {
            post_ai: true,
            ..Context::default()
        });
        let result = press(&mut menu, &[D, D, D, D, D, D, D, D, D, E]);
        assert_eq!(picked(&menu, result), Some(Item::ResetClear));
    }

    #[test]
    fn the_selection_stops_at_the_ends_and_never_rests_on_a_greyed_row() {
        use Key::{Down, End, Enter, Home, Up};
        let mut menu = Menu::new(Context::default());
        // Copy (row 0) is greyed: Home goes to Paste (1), and Up from there stays on Paste.
        press(&mut menu, &[Home]);
        assert_eq!(menu.selected(), Some(1));
        press(&mut menu, &[Up]);
        assert_eq!(menu.selected(), Some(1));
        // 13 rows without a link or block; End and Down stop on Close pane (12).
        press(&mut menu, &[End, Down]);
        assert_eq!(menu.selected(), Some(12));
        assert_eq!(menu.key(Chord::new(Mods::NONE, Enter)), ListKey::Pick(12));
    }

    #[test]
    fn a_link_and_a_block_add_their_rows_and_access_shows_its_state() {
        let menu = Menu::new(Context {
            link: Some("https://example.invalid/".into()),
            block: Some(Block::default()),
            access: true,
            ..Context::default()
        });
        let labels: Vec<&str> = menu
            .sections()
            .iter()
            .flat_map(|section| section.rows.iter().map(|row| row.label))
            .collect();
        assert_eq!(
            labels,
            [
                "Open link",
                "Copy link",
                "Copy",
                "Paste",
                "Select all",
                "Copy command",
                "Copy output",
                "Run again",
                "Ask about this",
                "Find…",
                "Compose",
                "Split right",
                "Split below",
                "Start an agent here…",
                "Agent access",
                "Classic mode",
                "Reset terminal",
                "Reset and clear",
                "Close pane"
            ]
        );
        assert_eq!(menu.sections()[2].heading, Some("This command"));
        assert_eq!(menu.row(14).map(|row| row.keys), Some("On"));
    }

    #[test]
    fn start_again_follows_classic_mode_and_a_listed_command_is_never_greyed() {
        let programs = ["make watch".to_owned()];
        let row = |answer: serde_json::Value| {
            let again = Some(StartAgain::of(&answer, &programs));
            let menu = Menu::new(Context { again, ..Context::default() });
            let rows: Vec<Row> = menu.sections().iter().flat_map(|section| section.rows.clone()).collect();
            let at = rows.iter().position(|row| row.item == Item::ClassicMode).unwrap();
            assert_eq!(rows[at + 1].item, Item::StartAgain);
            (rows[at + 1].keys, rows[at + 1].enabled, rows[at + 1].why)
        };
        assert_eq!(row(json!({"command": "make", "reason": null})), ("Off", true, None));
        assert_eq!(row(json!({"command": "make watch", "reason": "list_full"})), ("On", true, None));
        assert_eq!(row(json!({"command": null, "reason": "nothing_running"})), ("Off", false, Some("Nothing is running here.")));
        assert_eq!(row(json!({"command": "a", "reason": "secret"})), ("Off", false, Some("It holds a secret, so it is not saved.")));
    }

    #[test]
    fn a_classic_pane_greys_the_agent_rows_and_its_classic_row_says_on() {
        let menu = Menu::new(Context { classic: true, ..Context::default() });
        let rows: Vec<(&str, &str, bool)> = menu
            .sections()
            .iter()
            .flat_map(|section| section.rows.iter().map(|row| (row.label, row.keys, row.enabled)))
            .filter(|(label, ..)| ["Start an agent here…", "Agent access", "Classic mode"].contains(label))
            .collect();
        assert_eq!(
            rows,
            [
                ("Start an agent here…", "Ctrl+Shift+G", false),
                ("Agent access", "Off", false),
                ("Classic mode", "On", true)
            ]
        );
    }

    #[test]
    fn a_command_with_control_characters_is_not_typed_again() {
        assert_eq!(rerun_bytes("echo ok"), Ok(b"echo ok\r".to_vec()));
        assert!(rerun_bytes("echo a\nrm -rf x").is_err());
        assert!(rerun_bytes("   ").is_err());
        assert!(rerun_bytes("deploy --token ****************").is_err());
    }
}
