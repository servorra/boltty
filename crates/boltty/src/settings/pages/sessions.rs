//! Sessions: what a session's name may be, what lists show, the size of a pane several clients show, how many
//! terminals may be open, and what another client may do to this window (mockups/sessions.html, Settings).

use boltty_core::{SessionList, SessionNames, SharedPaneSize};
use serde_json::json;

use crate::settings::{PageContext, Row, whole_number};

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

/// The Sessions page's rows.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let config = context.config;
    let sessions = &config.sessions;
    let names = session_names_value(sessions.session_names);
    let names_text = SESSION_NAMES_CHOICES
        .iter()
        .find(|(_, value)| *value == names)
        .map_or(names, |(text, _)| *text);
    vec![
        Row::menu(
            "session_names",
            "Session names",
            "What a name may be. Changing it renames nothing.",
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
    ]
}
