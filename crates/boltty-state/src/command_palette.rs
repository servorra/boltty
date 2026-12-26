//! The command palette's model: the commands it lists, which of them a typed query finds and in what order, and the
//! query itself. The window draws the list and runs the command picked.
//!
//! The matching rule, case ignored and the query trimmed:
//! - an empty query lists every command, in the list's own order;
//! - otherwise a command is listed when its label starts with the query (best), when one of its words starts with it
//!   (next), or when the query appears anywhere inside it (last); commands of one rank keep the list's order;
//! - a command whose label holds the query's letters only scattered (in order, but apart) is not listed: "spl" finds
//!   "Split right", never "Show or hide the tools panel";
//! - a query that is not empty and has no control characters also offers, last, to run it as a command in the pane
//!   that had the keyboard when the palette opened, when one had it.

use crate::field_paste;
use crate::keys::{Action, chords_for};

/// What a palette entry does when it is picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    NewTab,
    SplitRight,
    SplitDown,
    ClosePane,
    /// Hide the editor pane (its tabs and unsaved edits stay).
    HideEditor,
    /// Bring back the hidden editor pane, as it was.
    ShowEditor,
    ToggleToolsPanel,
    /// Switch between top tabs and side tabs, and save the choice (`tab_style`).
    ToggleSideTabs,
    /// Open the Settings window.
    OpenSettings,
    /// Open Settings on Accounts & models.
    OpenAccounts,
    /// Summarise the focused pane's AI help conversation now (Compact now), keeping its latest messages.
    CompactConversation,
    /// Move the help panel into a window of its own (the window adds this row while AI features are on).
    OpenHelpWindow,
    /// Show the About Boltty dialog.
    About,
    /// Show the tab at this place in the tab list.
    GoToTab(usize),
    /// Type this text and Enter into the pane the palette opened over.
    Run(String),
    /// Do what this action's shortcut does, as if it had been pressed in the pane the palette opened over.
    Action(Action),
    /// Let new agents start again after Stop agents; pane access is granted again pane by pane.
    ResumeAgents,
    /// Switch Classic mode (the shell's own prompt, no editing line, no agent support) for the pane the palette opened
    /// over.
    ToggleClassic,
    /// Open the history panel over the pane the palette opened over, whatever its shell binds Ctrl+R to.
    SearchHistory,
    /// The New worktree dialog, with the shell (false) or the first agent (true) chosen.
    NewWorktree(bool),
    /// The repository's worktrees.
    Worktrees,
    /// Restart the session server: it hands its shells over to the installed build, so nothing ends and nothing asks.
    RestartServer,
    /// Reset the session server: ends every shell and agent and starts it afresh (asks first).
    ResetServer,
    /// Move the session server to the installed build, keeping its shells (asks first when that ends them).
    UpdateServer,
    /// Stop the session server, which ends every shell and agent (asks first).
    StopServer,
    /// Move the shown tab's project one place up (true) or down in the side tabs.
    MoveProject(bool),
    /// Pick a host and open a window for its session server, over ssh.
    ConnectHost,
    /// A remote window: leave the host, with everything there left running.
    Disconnect,
    /// A remote window: stop the host's session server, which ends its shells (asks first).
    StopRemoteServer,
    /// Settings on its Servers page: the session server instances.
    OpenServers,
    /// Windows that own their tabs: move the shown tab into a new window of its own.
    MoveTabToNewWindow,
    /// Windows that own their tabs: move the shown tab into the open window of this id.
    MoveTabToWindow(String),
    /// Windows that own their tabs: move every other open window's tabs into this window.
    MergeWindows,
    /// Windows that own their tabs: the list of closed windows, to reopen one or end its shells.
    ReopenClosedWindow,
}

/// One row of the palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub label: String,
    /// The shortcut that runs the same command, as the key table spells it.
    pub keys: Option<String>,
    pub command: Command,
}

/// What the window knows when the palette lists its commands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// The tabs in tab order: each one's title, and whether it is the active one.
    pub tabs: Vec<(String, bool)>,
    /// The name of the pane that had the keyboard when the palette opened, if a pane had it.
    pub pane: Option<String>,
    /// Whether the window shows side tabs now, which names the switch's direction.
    pub side_tabs: bool,
    /// Post-AI mode: the agent commands are not offered, as Settings' Keys page leaves out their shortcuts.
    pub post_ai: bool,
    /// Whether an editor pane is shown in the active tab: Hide editor is offered only then.
    pub editor_shown: bool,
    /// Whether an editor pane of the active tab is hidden: Show editor is offered only then.
    pub editor_hidden: bool,
    /// The host of a remote window: its server is left or stopped there, and this computer's session server and
    /// worktrees are not offered.
    pub remote: Option<String>,
    /// The window entries (moving tabs between windows, merging, reopening), when the window offers them: the other
    /// open windows by id and title, most recently used first. None while it shows every tab or its server keeps no
    /// window groups.
    pub windows: Option<Vec<(String, String)>>,
}

/// Every other action that has a shortcut, so the palette offers all of them: its name, as Settings' Keys page
/// names it, and whether it belongs to the agent features that Post-AI mode turns off. The palette's own shortcut is
/// left out (it would only close the palette), and so are the actions listed above with commands of their own.
const SHORTCUT_COMMANDS: &[(Action, &str, bool)] = &[
    (Action::NextTab, "Next session", false),
    (Action::RenameTab, "Rename tab", false),
    (Action::MoveTabUp, "Move tab up", false),
    (Action::MoveTabDown, "Move tab down", false),
    (Action::NewWindow, "New window", false),
    (Action::SwitchProject, "Switch project", false),
    (Action::FocusLeft, "Pane to the left", false),
    (Action::FocusRight, "Pane to the right", false),
    (Action::FocusUp, "Pane above", false),
    (Action::FocusDown, "Pane below", false),
    (Action::Copy, "Copy", false),
    (Action::Paste, "Paste", false),
    (Action::CopyMode, "Copy mode", false),
    (Action::FindInScrollback, "Find", false),
    (Action::OpenFile, "Open file", false),
    (Action::OpenCompose, "Compose", false),
    (Action::ZoomIn, "Larger text", false),
    (Action::ZoomOut, "Smaller text", false),
    (Action::ZoomReset, "Reset zoom", false),
    (Action::CycleCardFocus, "Block cards", false),
    (Action::EnterControls, "Window controls", false),
    (Action::ToggleAgentPicker, "Start an agent", true),
    (Action::ToggleAsk, "Ask for a command", true),
    (Action::ToggleHelp, "Help panel", true),
    (Action::ToggleSideShell, "Side shell", false),
    (Action::ToggleAgentAccess, "Pane agent access", true),
    (Action::StopAgents, "Stop agents", true),
];

/// The longest query the palette takes, in bytes; more typing is dropped.
pub const QUERY_LIMIT: usize = 256;

/// The commands the window can run, in the list's order: the window's own commands, then a "Go to" entry for every
/// tab but the active one.
fn commands(context: &Context) -> Vec<Entry> {
    let entry = |label: &str, action, command| Entry {
        label: label.to_owned(),
        keys: chords_for(action).next().map(|chord| chord.label()),
        command,
    };
    let mut out = vec![
        entry("New tab", Action::NewTab, Command::NewTab),
        entry("Split right", Action::SplitRight, Command::SplitRight),
        entry("Split down", Action::SplitDown, Command::SplitDown),
        entry("Close pane", Action::ClosePane, Command::ClosePane),
        entry(
            "Show or hide the tools panel",
            Action::ToggleToolsPanel,
            Command::ToggleToolsPanel,
        ),
        Entry {
            label: if context.side_tabs {
                "Switch to top tabs"
            } else {
                "Switch to side tabs"
            }
            .to_owned(),
            keys: None,
            command: Command::ToggleSideTabs,
        },
        entry("Settings", Action::ToggleSettings, Command::OpenSettings),
        Entry { label: "Accounts & models\u{2026}".to_owned(), keys: None, command: Command::OpenAccounts },
        // No default shortcut (the servers mockup).
        Entry { label: "Servers\u{2026}".to_owned(), keys: None, command: Command::OpenServers },
        Entry { label: "Compact the conversation".to_owned(), keys: None, command: Command::CompactConversation },
        // Ctrl+R is the command input's key, not a window shortcut, so it is named here.
        Entry {
            label: "Search history".to_owned(),
            keys: Some("Ctrl+R".to_owned()),
            command: Command::SearchHistory,
        },
        Entry { label: "New worktree tab".to_owned(), keys: None, command: Command::NewWorktree(false) },
        Entry { label: "Worktrees".to_owned(), keys: None, command: Command::Worktrees },
        // No default shortcut (Marc, 2026-12-05).
        Entry { label: "Connect to host\u{2026}".to_owned(), keys: None, command: Command::ConnectHost },
        Entry {
            label: "About Boltty".to_owned(),
            keys: None,
            command: Command::About,
        },
    ];
    // Accounts & models is an AI page: none with AI features off (the planted `palette-entry-missing` leaves it out
    // always).
    if context.post_ai || crate::faults::planted("palette-entry-missing") {
        out.retain(|entry| entry.command != Command::OpenAccounts);
    }
    // The AI help conversation lives in this computer's session server, and is not there with AI features off.
    if context.post_ai || context.remote.is_some() {
        out.retain(|entry| entry.command != Command::CompactConversation);
    }
    // The editor pane's own pair: Ctrl+Shift+W hides it while it has the keyboard, and the palette brings it back.
    let mut at = 4;
    if context.editor_shown {
        out.insert(at, entry("Hide editor", Action::ClosePane, Command::HideEditor));
        at += 1;
    }
    if context.editor_hidden {
        out.insert(
            at,
            Entry { label: "Show editor".to_owned(), keys: None, command: Command::ShowEditor },
        );
    }
    // Starting an agent in a new worktree is an agent command: none with AI features off.
    if !context.post_ai {
        out.insert(
            out.len() - 3,
            Entry {
                label: "Start an agent in a new worktree".to_owned(),
                keys: None,
                command: Command::NewWorktree(true),
            },
        );
    }
    for &(action, label, agent) in SHORTCUT_COMMANDS {
        if !(agent && context.post_ai) {
            out.push(entry(label, action, Command::Action(action)));
        }
    }
    // Resume agents has no shortcut: it follows Stop agents, the command it undoes.
    if !context.post_ai {
        out.push(Entry {
            label: "Resume agents".to_owned(),
            keys: None,
            command: Command::ResumeAgents,
        });
    }
    // A pane's Classic mode has no default shortcut.
    out.push(Entry {
        label: "Pane Classic mode".to_owned(),
        keys: None,
        command: Command::ToggleClassic,
    });
    // Moving a project has no key of its own: the tab keys move it while its header has the keyboard.
    out.push(Entry {
        label: "Move project up".to_owned(),
        keys: None,
        command: Command::MoveProject(true),
    });
    out.push(Entry {
        label: "Move project down".to_owned(),
        keys: None,
        command: Command::MoveProject(false),
    });
    if let Some(host) = &context.remote {
        // A host's worktrees would be made on this computer's disk: not offered.
        out.retain(|entry| !matches!(entry.command, Command::NewWorktree(_) | Command::Worktrees));
        out.push(Entry { label: format!("Disconnect from {host}"), keys: None, command: Command::Disconnect });
        out.push(Entry {
            label: format!("Stop server on {host}\u{2026}"),
            keys: None,
            command: Command::StopRemoteServer,
        });
    } else {
        out.push(Entry {
            label: "Restart session server".to_owned(),
            keys: None,
            command: Command::RestartServer,
        });
        out.push(Entry {
            label: "Reset session server\u{2026}".to_owned(),
            keys: None,
            command: Command::ResetServer,
        });
        out.push(Entry {
            label: "Update the session server".to_owned(),
            keys: None,
            command: Command::UpdateServer,
        });
        out.push(Entry {
            label: "Stop session server".to_owned(),
            keys: None,
            command: Command::StopServer,
        });
    }
    if let Some(others) = &context.windows {
        out.push(Entry { label: "Move tab to new window".to_owned(), keys: None, command: Command::MoveTabToNewWindow });
        for (id, title) in others {
            out.push(Entry {
                label: format!("Move tab to window: {title}"),
                keys: None,
                command: Command::MoveTabToWindow(id.clone()),
            });
        }
        out.push(Entry {
            label: "Merge all windows into this one".to_owned(),
            keys: None,
            command: Command::MergeWindows,
        });
        out.push(Entry {
            label: "Reopen closed window\u{2026}".to_owned(),
            keys: None,
            command: Command::ReopenClosedWindow,
        });
    }
    for (index, (title, active)) in context.tabs.iter().enumerate() {
        if !active {
            out.push(Entry {
                label: format!("Go to {title}"),
                keys: None,
                command: Command::GoToTab(index),
            });
        }
    }
    out
}

/// How well a label matches a query: 0 the label starts with it, 1 one of its words does, 2 it appears inside; None
/// when it does not match. The query is trimmed and case is ignored; an empty query matches everything at 0.
pub fn rank(label: &str, query: &str) -> Option<u8> {
    let label = label.to_lowercase();
    let query = query.trim().to_lowercase();
    if query.is_empty() || label.starts_with(&query) {
        return Some(0);
    }
    if label
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.starts_with(&query))
    {
        return Some(1);
    }
    label.contains(&query).then_some(2)
}

/// Words a command is also found by, beside its label: Accounts & models by what people look for there.
fn also(command: &Command) -> &'static [&'static str] {
    match command {
        Command::OpenAccounts => &["keys", "api keys", "sign in", "chatgpt", "providers"],
        Command::CompactConversation => &["compact", "summarise", "summarize", "context window", "ask", "help"],
        _ => &[],
    }
}

/// The palette's rows for a query, best match first and in the list's order within a rank, then the offer to run the
/// query in the pane.
pub fn entries(context: &Context, query: &str) -> Vec<Entry> {
    let mut ranked: Vec<(u8, Entry)> = commands(context)
        .into_iter()
        .filter_map(|entry| {
            let by_words = also(&entry.command).iter().filter_map(|word| rank(word, query).map(|r| r.max(1))).min();
            [rank(&entry.label, query), by_words].into_iter().flatten().min().map(|rank| (rank, entry))
        })
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    let mut out: Vec<Entry> = ranked.into_iter().map(|(_, entry)| entry).collect();
    let typed = query.trim();
    if let Some(pane) = &context.pane
        && !typed.is_empty()
        && !typed.chars().any(char::is_control)
    {
        out.push(Entry {
            label: format!("Run \u{201c}{typed}\u{201d} in {pane}"),
            keys: None,
            command: Command::Run(typed.to_owned()),
        });
    }
    out
}

/// What has been typed into the palette.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    text: String,
}

impl Query {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Adds typed text. Text with a control character, or that would pass `QUERY_LIMIT`, is dropped; false then.
    pub fn insert(&mut self, typed: &str) -> bool {
        if typed.is_empty()
            || typed.chars().any(char::is_control)
            || self.text.len() + typed.len() > QUERY_LIMIT
        {
            return false;
        }
        self.text.push_str(typed);
        true
    }

    /// The clipboard's text after what is typed; see [`field_paste::paste`].
    pub fn paste(&mut self, text: &str) -> Result<bool, String> {
        field_paste::paste(&mut self.text, &mut false, text, &field_paste::Rule::search(QUERY_LIMIT))
    }

    /// Removes the last character; false when there was none.
    pub fn backspace(&mut self) -> bool {
        self.text.pop().is_some()
    }

    pub fn clear(&mut self) {
        self.text.clear();
    }
}

/// The first row shown when at most `room` rows fit: the list scrolls by whole rows just far enough to keep the
/// selected row in view, starting from where it was.
pub fn scroll_to_show(first: usize, selected: Option<usize>, len: usize, room: usize) -> usize {
    let room = room.max(1);
    let mut first = first.min(len.saturating_sub(room));
    if let Some(row) = selected {
        if row < first {
            first = row;
        } else if row >= first + room {
            first = row + 1 - room;
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(context: &Context, query: &str) -> Vec<String> {
        entries(context, query)
            .into_iter()
            .map(|entry| entry.label)
            .collect()
    }

    #[test]
    fn a_remote_window_leaves_and_stops_its_host_and_offers_no_worktrees() {
        let local = labels(&two_tabs(), "");
        assert!(local.iter().any(|label| label == "Connect to host\u{2026}"));
        let remote = Context { remote: Some("vps".into()), ..two_tabs() };
        let found = labels(&remote, "");
        assert!(found.iter().any(|label| label == "Connect to host\u{2026}"));
        assert!(found.iter().any(|label| label == "Disconnect from vps"));
        assert!(found.iter().any(|label| label == "Stop server on vps\u{2026}"));
        for gone in ["New worktree tab", "Worktrees", "Start an agent in a new worktree", "Restart session server",
            "Update the session server", "Stop session server"]
        {
            assert!(!found.iter().any(|label| label == gone), "{gone} is offered in a remote window");
        }
    }

    fn two_tabs() -> Context {
        Context {
            tabs: vec![("boltty".into(), true), ("lotus".into(), false)],
            pane: Some("boltty \u{b7} pane 1".into()),
            side_tabs: false,
            post_ai: false,
            ..Context::default()
        }
    }

    #[test]
    fn the_editor_commands_are_offered_only_when_they_can_act() {
        // No pane had the keyboard, so no "Run it in the pane" row follows the matches.
        let mut context = Context {
            pane: None,
            ..two_tabs()
        };
        let plain = labels(&context, "editor");
        assert!(plain.is_empty(), "{plain:?}");
        context.editor_shown = true;
        assert_eq!(labels(&context, "editor"), ["Hide editor"]);
        context.editor_hidden = true;
        assert_eq!(labels(&context, "editor"), ["Hide editor", "Show editor"]);
        context.editor_shown = false;
        assert_eq!(labels(&context, "editor"), ["Show editor"]);
        // They sit right after Close pane, and Hide editor names the key that hides an editor pane.
        context.editor_shown = true;
        let all = entries(&context, "");
        let place = all.iter().position(|entry| entry.label == "Close pane").unwrap();
        assert_eq!(all[place + 1].label, "Hide editor");
        assert_eq!(all[place + 1].keys.as_deref(), Some("Ctrl+Shift+W"));
        assert_eq!(all[place + 2].label, "Show editor");
        assert_eq!(all[place + 2].keys, None);
    }

    // Every expected list below was worked out by hand from the rule in this file's comment and the command list.

    #[test]
    fn an_empty_query_lists_every_command_but_the_active_tab() {
        assert_eq!(
            labels(&two_tabs(), "  "),
            [
                "New tab",
                "Split right",
                "Split down",
                "Close pane",
                "Show or hide the tools panel",
                "Switch to side tabs",
                "Settings",
                "Accounts & models\u{2026}",
                "Servers\u{2026}",
                "Compact the conversation",
                "Search history",
                "New worktree tab",
                "Start an agent in a new worktree",
                "Worktrees",
                "Connect to host\u{2026}",
                "About Boltty",
                "Next session",
                "Rename tab",
                "Move tab up",
                "Move tab down",
                "New window",
                "Switch project",
                "Pane to the left",
                "Pane to the right",
                "Pane above",
                "Pane below",
                "Copy",
                "Paste",
                "Copy mode",
                "Find",
                "Open file",
                "Compose",
                "Larger text",
                "Smaller text",
                "Reset zoom",
                "Block cards",
                "Window controls",
                "Start an agent",
                "Ask for a command",
                "Help panel",
                "Side shell",
                "Pane agent access",
                "Stop agents",
                "Resume agents",
                "Pane Classic mode",
                "Move project up",
                "Move project down",
                "Restart session server",
                "Reset session server\u{2026}",
                "Update the session server",
                "Stop session server",
                "Go to lotus"
            ]
        );
    }

    #[test]
    fn typing_finds_commands_and_offers_to_run_the_rest() {
        let context = two_tabs();
        // Scattered letters do not match: "Show or hide the tools panel" holds s, p, l in order but is not listed.
        assert_eq!(
            labels(&context, "spl"),
            [
                "Split right",
                "Split down",
                "Run \u{201c}spl\u{201d} in boltty \u{b7} pane 1"
            ]
        );
        assert_eq!(
            labels(&context, "lotus"),
            [
                "Go to lotus",
                "Run \u{201c}lotus\u{201d} in boltty \u{b7} pane 1"
            ]
        );
        assert_eq!(
            labels(&context, "git log"),
            ["Run \u{201c}git log\u{201d} in boltty \u{b7} pane 1"]
        );
    }

    #[test]
    fn word_starts_come_before_letters_inside_and_ties_keep_the_list_order() {
        // "t": no label starts with it; "tab", "the"/"tools", "to"/"tabs", "tab" (New worktree tab), "to" (Connect to
        // host), "tab" (Rename tab),
        // "to"/"the", "text", "the" (Update the session server) and "to" start words;
        // "split", "settings", "accounts", "history", "start", "worktrees", "about", "next", "switch"/"project", "paste", "reset", "controls", "start", "agent",
        // "stop", "restart", "reset" (Reset session server…) and "stop" (Stop session server) only hold one.
        assert_eq!(
            labels(&two_tabs(), "t"),
            [
                "New tab",
                "Show or hide the tools panel",
                "Switch to side tabs",
                "Compact the conversation",
                "New worktree tab",
                "Connect to host\u{2026}",
                "Rename tab",
                "Move tab up",
                "Move tab down",
                "Pane to the left",
                "Pane to the right",
                "Larger text",
                "Smaller text",
                "Update the session server",
                "Go to lotus",
                "Split right",
                "Split down",
                "Settings",
                "Accounts & models\u{2026}",
                "Search history",
                "Start an agent in a new worktree",
                "Worktrees",
                "About Boltty",
                "Next session",
                "Switch project",
                "Paste",
                "Reset zoom",
                "Window controls",
                "Start an agent",
                "Pane agent access",
                "Stop agents",
                "Resume agents",
                "Move project up",
                "Move project down",
                "Restart session server",
                "Reset session server\u{2026}",
                "Stop session server",
                "Run \u{201c}t\u{201d} in boltty \u{b7} pane 1"
            ]
        );
        // "ne": "New tab", "New worktree tab", "Next session" and "New window" start with it, "new" in "Start an agent
        // in a new worktree" starts a word; "pane", "panel" and "Connect" only hold it.
        assert_eq!(
            labels(&two_tabs(), "NE"),
            [
                "New tab",
                "New worktree tab",
                "Next session",
                "New window",
                "Start an agent in a new worktree",
                "Close pane",
                "Show or hide the tools panel",
                "Connect to host\u{2026}",
                "Pane to the left",
                "Pane to the right",
                "Pane above",
                "Pane below",
                "Help panel",
                "Pane agent access",
                "Pane Classic mode",
                "Run \u{201c}NE\u{201d} in boltty \u{b7} pane 1"
            ]
        );
    }

    #[test]
    fn the_tab_switch_names_the_layout_it_switches_to() {
        // Without a pane, so no "Run" entry follows.
        let top = Context {
            pane: None,
            ..two_tabs()
        };
        assert_eq!(labels(&top, "side"), ["Side shell", "Switch to side tabs"]);
        let side = Context {
            side_tabs: true,
            ..top
        };
        assert_eq!(
            labels(&side, "switch"),
            ["Switch to top tabs", "Switch project"]
        );
        assert_eq!(labels(&side, "side"), ["Side shell"]);
    }

    #[test]
    fn settings_is_found_first_by_its_name() {
        let found = entries(&two_tabs(), "settings");
        assert_eq!(found[0].label, "Settings");
        assert_eq!(found[0].command, Command::OpenSettings);
        assert_eq!(found[0].keys.as_deref(), Some("Ctrl+,"));
    }

    #[test]
    fn without_a_pane_nothing_is_offered_to_run() {
        let context = Context {
            pane: None,
            ..two_tabs()
        };
        assert_eq!(
            labels(&context, "tab"),
            ["New tab", "Switch to side tabs", "New worktree tab", "Rename tab", "Move tab up", "Move tab down"]
        );
        assert_eq!(
            labels(&context, "agent"),
            [
                "Start an agent in a new worktree",
                "Start an agent",
                "Pane agent access",
                "Stop agents",
                "Resume agents"
            ]
        );
    }

    #[test]
    fn post_ai_mode_offers_no_agent_command() {
        let context = Context {
            pane: None,
            post_ai: true,
            ..two_tabs()
        };
        assert_eq!(labels(&context, "agent"), Vec::<String>::new());
        // Stopping the session server is not an agent command: it stays.
        assert_eq!(labels(&context, "stop"), ["Stop session server"]);
        assert_eq!(labels(&context, "resume"), Vec::<String>::new());
    }

    /// Every shortcut of the key table but the palette's own is offered, showing that shortcut: a binding added
    /// without a palette entry fails here.
    #[test]
    fn every_shortcut_has_a_command() {
        let found = entries(&two_tabs(), "");
        for binding in crate::keys::BINDINGS {
            if binding.action == Action::ToggleCommandPalette {
                continue;
            }
            let first = chords_for(binding.action).next().map(|chord| chord.label());
            assert!(
                found.iter().any(|entry| entry.keys == first),
                "no palette command shows {:?} ({:?})",
                first,
                binding.action
            );
        }
    }

    #[test]
    fn commands_show_the_shortcut_that_runs_them() {
        let found = entries(&two_tabs(), "");
        let keys: Vec<Option<&str>> = found.iter().map(|entry| entry.keys.as_deref()).collect();
        assert_eq!(
            keys,
            [
                Some("Ctrl+Shift+T"),
                Some("Ctrl+Shift+D"),
                Some("Ctrl+Shift+E"),
                Some("Ctrl+Shift+W"),
                Some("Ctrl+Shift+B"),
                None,
                Some("Ctrl+,"),
                None,
                None,
                None,
                Some("Ctrl+R"),
                None,
                None,
                None,
                None,
                None,
                Some("Ctrl+Tab"),
                Some("Ctrl+Shift+R"),
                Some("Ctrl+Shift+Page Up"),
                Some("Ctrl+Shift+Page Down"),
                Some("Ctrl+Shift+N"),
                Some("Ctrl+Alt+P"),
                Some("Ctrl+Alt+Left"),
                Some("Ctrl+Alt+Right"),
                Some("Ctrl+Alt+Up"),
                Some("Ctrl+Alt+Down"),
                Some("Ctrl+Shift+C"),
                Some("Ctrl+Shift+V"),
                Some("Ctrl+Shift+X"),
                Some("Ctrl+Shift+F"),
                Some("Ctrl+Shift+O"),
                Some("Ctrl+Shift+Enter"),
                Some("Ctrl+="),
                Some("Ctrl+-"),
                Some("Ctrl+0"),
                Some("Ctrl+Shift+F6"),
                Some("Ctrl+F6"),
                Some("Ctrl+Shift+G"),
                Some("Ctrl+Shift+K"),
                Some("Ctrl+Shift+H"),
                Some("Ctrl+Shift+S"),
                Some("Ctrl+Shift+A"),
                Some("Ctrl+Shift+Escape"),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
            ]
        );
    }

    #[test]
    fn picking_a_tab_names_its_place_and_the_run_entry_its_trimmed_text() {
        let found = entries(&two_tabs(), " lotus ");
        assert_eq!(found[0].command, Command::GoToTab(1));
        assert_eq!(found[1].command, Command::Run("lotus".into()));
    }

    #[test]
    fn the_query_drops_control_characters_and_text_past_its_limit() {
        let mut query = Query::default();
        assert!(query.insert("ls"));
        assert!(!query.insert("\u{1b}[A"), "an escape sequence is not text");
        assert!(!query.insert(&"x".repeat(QUERY_LIMIT - 1)));
        assert!(query.insert(&"x".repeat(QUERY_LIMIT - 2)));
        assert_eq!(query.text().len(), QUERY_LIMIT);
        assert!(query.backspace());
        assert_eq!(query.text().len(), QUERY_LIMIT - 1);
        query.clear();
        assert!(!query.backspace());
    }

    #[test]
    fn the_list_scrolls_just_far_enough_to_show_the_selected_row() {
        // Twelve rows, ten fit: row 11 selected shows rows 2 to 11; back up to row 1 shows rows 1 to 10.
        assert_eq!(scroll_to_show(0, Some(11), 12, 10), 2);
        assert_eq!(scroll_to_show(2, Some(1), 12, 10), 1);
        assert_eq!(scroll_to_show(2, Some(5), 12, 10), 2);
        // The list shrank under the first row shown.
        assert_eq!(scroll_to_show(5, Some(0), 3, 10), 0);
    }
}
