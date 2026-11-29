//! The agent view's model: the rows a pane draws for an agent that speaks the Agent Client Protocol, built from the
//! transcript entries the session server reports, with no drawing library and no agent.
//!
//! Every string an agent sends reaches a row through [`display_text`], so control bytes show as visible pictures and
//! an escape sequence (OSC 52 and the like) is text, never acted on. In Post-AI mode [`AgentView::visible`] gives
//! nothing to draw: no rows, no prompt box and no strip.
use boltty_api::agent::{Entry, OptionKind, PermissionState, ToolKind, ToolStatus};

/// How many lines of a diff an edit card shows before the row that offers the rest.
pub const DIFF_ROWS: usize = 200;

/// Columns a tab advances to, counted in characters from the start of its line.
const TAB_STOP: usize = 8;

/// One drawn row of an agent's turn, in reading order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// What the user sent.
    You { text: String },
    /// What the agent wrote.
    Say { text: String },
    /// A tool the agent ran; `open` is true while its block shows the output.
    Tool {
        id: String,
        tool: ToolKind,
        title: String,
        status: ToolStatus,
        output: String,
        open: bool,
    },
    /// A file edit with its diff, cut at [`DIFF_ROWS`] lines (see [`Row::shown_lines`] and [`Row::more`]).
    Edit {
        id: String,
        title: String,
        status: ToolStatus,
        path: String,
        added: u32,
        removed: u32,
        diff: Vec<String>,
    },
    /// A permission request: the card with the agent's options.
    Ask {
        id: String,
        title: String,
        options: Vec<AskOption>,
        state: PermissionState,
    },
    /// The agent's process ended or the session broke.
    Stopped {
        exit: Option<i32>,
        error: Option<String>,
    },
}

/// One button of a permission card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskOption {
    pub id: String,
    pub kind: OptionKind,
    pub label: String,
}

impl Row {
    /// The diff lines an edit card shows: all of them up to [`DIFF_ROWS`], else the first [`DIFF_ROWS`]. Empty for
    /// every other row.
    pub fn shown_lines(&self) -> &[String] {
        match self {
            Row::Edit { diff, .. } if diff.len() > DIFF_ROWS && !fault("view-diff-uncut") => {
                &diff[..DIFF_ROWS]
            }
            Row::Edit { diff, .. } => diff,
            _ => &[],
        }
    }

    /// The output lines an open tool row shows: all of them up to [`DIFF_ROWS`], else the first [`DIFF_ROWS`], as a
    /// long diff is cut. A final newline ends the last line and starts none. Empty for every other row.
    pub fn output_lines(&self) -> Vec<&str> {
        match self {
            Row::Tool { output, .. } => {
                let lines = output_lines(output);
                lines.into_iter().take(DIFF_ROWS).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The text of the row under a cut diff or tool output, `Show 4 800 more lines`, or `None` when all of it shows.
    pub fn more(&self) -> Option<String> {
        let hidden = match self {
            Row::Edit { diff, .. } => diff.len() - self.shown_lines().len(),
            Row::Tool { output, .. } => output_lines(output).len().saturating_sub(DIFF_ROWS),
            _ => 0,
        };
        (hidden > 0).then(|| format!("Show {} more lines", group_thousands(hidden)))
    }

    /// The id of a tool, edit or permission row, which later updates of the same entry replace.
    fn id(&self) -> Option<&str> {
        match self {
            Row::Tool { id, .. } | Row::Edit { id, .. } | Row::Ask { id, .. } => Some(id),
            _ => None,
        }
    }
}

/// Who gets Enter while the agent's pane has the keyboard. A card gets it only when the user gives it (Tab, a click
/// or the block-actions key), never by arriving, so typing in the prompt box can never answer a card.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Keyboard {
    #[default]
    Prompt,
    Card(String),
}

/// The agent view of one pane.
#[derive(Clone, Debug, Default)]
pub struct AgentView {
    rows: Vec<Row>,
    keyboard: Keyboard,
    prompt: String,
    /// For each transcript index [`AgentView::apply`] has seen, the row it draws (none for the end of a turn).
    entry_rows: Vec<Option<usize>>,
}

/// What [`AgentView::apply`] did to the rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Applied {
    /// Row `n` is new, at the end.
    Added(usize),
    /// Row `n` changed in place.
    Replaced(usize),
    /// Nothing to draw changed (the end of a turn).
    Unchanged,
    /// The entry's index is past the end of what the view holds: an update was missed, so the whole transcript is
    /// to be read again ([`AgentView::reset`]).
    Missed,
}

/// What the window draws: [`AgentView::visible`]'s answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visible<'a> {
    pub rows: &'a [Row],
    /// The prompt box's text, or `None` when there is no prompt box.
    pub prompt: Option<&'a str>,
    pub strip: bool,
}

impl AgentView {
    /// The view of a whole transcript, as `agent_transcript` returns it.
    pub fn from_entries(entries: &[Entry]) -> Self {
        let mut view = Self::default();
        for entry in entries {
            view.push(entry);
        }
        view
    }

    /// Adds one entry, as `agent_update` reports it. An entry of the same kind and id as an earlier one replaces its
    /// row in place; a tool keeps whether it was open.
    pub fn push(&mut self, entry: &Entry) {
        let Some(row) = row_of(entry) else { return };
        let same = |old: &Row| {
            std::mem::discriminant(old) == std::mem::discriminant(&row)
                && old.id().is_some()
                && old.id() == row.id()
        };
        match self.rows.iter_mut().find(|old| same(old)) {
            Some(old) => {
                let mut row = row;
                if let (Row::Tool { open: was, .. }, Row::Tool { open, .. }) = (&*old, &mut row) {
                    *open = *was;
                }
                *old = row;
            }
            None => self.rows.push(row),
        }
        if let Keyboard::Card(id) = &self.keyboard
            && !self.waiting(id)
        {
            self.keyboard = Keyboard::Prompt;
        }
    }

    /// The view of a whole transcript read again (`agent_transcript`), keeping which tools were open, where the
    /// keyboard is and the prompt box's text.
    pub fn reset(&mut self, entries: &[Entry]) {
        let opened: Vec<String> = self
            .rows
            .iter()
            .filter_map(|row| match row {
                Row::Tool { id, open: true, .. } => Some(id.clone()),
                _ => None,
            })
            .collect();
        self.rows.clear();
        self.entry_rows.clear();
        for (index, entry) in entries.iter().enumerate() {
            self.apply(index, entry);
        }
        for row in &mut self.rows {
            if let Row::Tool { id, open, .. } = row
                && open_ids_hold(&opened, id)
            {
                *open = true;
            }
        }
        self.settle_keyboard();
    }

    /// Takes the entry at transcript `index`, as an `agent_update` event reports it: a new index adds its row at
    /// the end, a known one replaces its row in place (a tool keeps whether it was open).
    pub fn apply(&mut self, index: usize, entry: &Entry) -> Applied {
        if index > self.entry_rows.len() {
            return Applied::Missed;
        }
        let row = row_of(entry);
        let applied = if index == self.entry_rows.len() {
            match row {
                Some(row) => {
                    self.rows.push(row);
                    self.entry_rows.push(Some(self.rows.len() - 1));
                    Applied::Added(self.rows.len() - 1)
                }
                None => {
                    self.entry_rows.push(None);
                    Applied::Unchanged
                }
            }
        } else {
            match (self.entry_rows[index], row) {
                (Some(at), Some(mut row)) => {
                    if let (Row::Tool { open: was, .. }, Row::Tool { open, .. }) =
                        (&self.rows[at], &mut row)
                    {
                        *open = *was;
                    }
                    self.rows[at] = row;
                    Applied::Replaced(at)
                }
                // An entry that drew no row and now draws one (or the other way round) never happens in a
                // transcript; reading it all again puts the rows in order.
                (None, Some(_)) | (Some(_), None) => Applied::Missed,
                (None, None) => Applied::Unchanged,
            }
        };
        self.settle_keyboard();
        applied
    }

    /// How many transcript entries [`AgentView::apply`] has taken.
    pub fn entries_seen(&self) -> usize {
        self.entry_rows.len()
    }

    /// The rows, whatever the mode; [`AgentView::visible`] says what to draw.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The prompt box's text.
    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    /// A card that no longer waits gives the keyboard back to the prompt box.
    fn settle_keyboard(&mut self) {
        if let Keyboard::Card(id) = &self.keyboard
            && !self.waiting(id)
        {
            self.keyboard = Keyboard::Prompt;
        }
    }

    /// Opens a closed tool block or closes an open one.
    pub fn toggle_tool(&mut self, id: &str) {
        for row in &mut self.rows {
            if let Row::Tool {
                id: row_id, open, ..
            } = row
                && row_id == id
            {
                *open = !*open;
            }
        }
    }

    /// Gives the keyboard to the permission card `id` if it still waits for an answer. Returns whether it did.
    pub fn focus_card(&mut self, id: &str) -> bool {
        let waits = self.waiting(id);
        if waits {
            self.keyboard = Keyboard::Card(id.to_owned());
        }
        waits
    }

    /// Gives the keyboard back to the prompt box.
    pub fn focus_prompt(&mut self) {
        self.keyboard = Keyboard::Prompt;
    }

    pub fn keyboard(&self) -> &Keyboard {
        &self.keyboard
    }

    /// Whether Enter answers a card now: only while a card holds the keyboard.
    pub fn enter_answers(&self) -> bool {
        matches!(self.keyboard, Keyboard::Card(_))
    }

    pub fn set_prompt(&mut self, text: String) {
        self.prompt = text;
    }

    /// What to draw. With `post_ai` nothing is: no rows, no prompt box, no strip.
    pub fn visible(&self, post_ai: bool) -> Visible<'_> {
        if post_ai && !fault("view-postai-rows") {
            return Visible {
                rows: &[],
                prompt: None,
                strip: false,
            };
        }
        if post_ai {
            return Visible {
                rows: &self.rows,
                prompt: None,
                strip: false,
            };
        }
        Visible {
            rows: &self.rows,
            prompt: Some(&self.prompt),
            strip: true,
        }
    }

    fn waiting(&self, id: &str) -> bool {
        self.rows.iter().any(|row| matches!(row, Row::Ask { id: ask, state: PermissionState::Waiting, .. } if ask == id))
    }
}

fn open_ids_hold(open: &[String], id: &str) -> bool {
    open.iter().any(|open| open == id)
}

/// The row an entry draws, or `None` for an entry that draws none (the end of a turn). Every text an agent sends
/// (its messages, tool titles and output, paths, diffs, permission titles and options) and the prompts typed to it are
/// masked as the agent connection masks output, before anything draws or records them: a secret an agent shows never
/// lands on screen or in the control record.
fn row_of(entry: &Entry) -> Option<Row> {
    // The planted fault `record-unmasked`: the texts go through unmasked, as before the record leak was found.
    let unmasked = crate::faults::planted("record-unmasked");
    let text = |s: &str| {
        if unmasked {
            display_text(s)
        } else {
            display_text(&masked(s))
        }
    };
    Some(match entry {
        Entry::User { text: t } => Row::You { text: text(t) },
        Entry::Text { text: t } => Row::Say { text: text(t) },
        Entry::Tool {
            id,
            tool,
            title,
            status,
            output,
        } => Row::Tool {
            id: id.clone(),
            tool: *tool,
            title: text(title),
            status: *status,
            // Tool output was masked before the leak was found, so the fault keeps it masked.
            output: if unmasked { text(&masked(output)) } else { text(output) },
            open: fault("view-tools-open"),
        },
        Entry::Edit {
            id,
            title,
            status,
            path,
            added,
            removed,
            diff,
        } => Row::Edit {
            id: id.clone(),
            title: text(title),
            status: *status,
            path: text(path),
            added: *added,
            removed: *removed,
            diff: diff.iter().map(|line| text(line)).collect(),
        },
        Entry::Permission {
            id,
            title,
            options,
            state,
        } => Row::Ask {
            id: id.clone(),
            title: text(title),
            options: options
                .iter()
                .map(|option| AskOption {
                    id: option.id.clone(),
                    kind: option.kind,
                    label: text(&option.label),
                })
                .collect(),
            state: state.clone(),
        },
        Entry::Stopped { exit, error } => Row::Stopped {
            exit: *exit,
            error: error.as_deref().map(text),
        },
        Entry::TurnEnd { .. } => return None,
    })
}

/// The text the window draws for a string an agent sent.
///
/// A CR right before a newline goes; a tab becomes spaces to the next multiple of 8 columns, counted in characters
/// from the start of its line; DEL and every other character below 0x20 except the newline become their Unicode
/// control picture (ESC `␛`, BEL `␇`, a lone CR `␍`). Nothing an agent sends can then reach the window as a control
/// character.
pub fn display_text(raw: &str) -> String {
    if fault("view-raw-control-bytes") {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut column = 0;
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\n' => {
                out.push('\n');
                column = 0;
                continue;
            }
            '\r' if chars.peek() == Some(&'\n') => continue,
            '\t' => {
                let next = (column / TAB_STOP + 1) * TAB_STOP;
                out.extend(std::iter::repeat_n(' ', next - column));
                column = next;
                continue;
            }
            c if (c as u32) < 0x20 => {
                out.push(char::from_u32(0x2400 + c as u32).unwrap_or('\u{fffd}'))
            }
            '\u{7f}' => out.push('\u{2421}'),
            c => out.push(c),
        }
        column += 1;
    }
    out
}

/// The lines of a tool's output; a final newline ends the last line and starts none.
fn output_lines(output: &str) -> Vec<&str> {
    if output.is_empty() {
        return Vec::new();
    }
    output.strip_suffix('\n').unwrap_or(output).split('\n').collect()
}

/// What a tool row shows in place of output the masker could not read: nothing of the output itself.
const UNMASKABLE: &str = "(output hidden: it could not be checked for secrets)";

/// A tool's output with its secrets masked as the window masks a copied block's output: the values of environment
/// variables named like secrets (KEY, TOKEN, SECRET, PASSWORD, PASSWD) and the masker's token patterns, one star per
/// byte. Output the masker fails on is hidden rather than shown unmasked.
fn masked(output: &str) -> String {
    let secrets: Vec<(String, String)> = std::env::vars()
        .filter(|(name, _)| {
            let upper = name.to_ascii_uppercase();
            ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD"]
                .iter()
                .any(|word| upper.contains(word))
        })
        .collect();
    let env: Vec<(&str, &str)> = secrets.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    match boltty_mask::Masker::mask_display(&env, &[], output.as_bytes()) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => UNMASKABLE.to_owned(),
    }
}

/// `n` with its digits grouped in threes from the right by a no-break space (U+00A0), which never lets the number
/// break across two lines and is in both bundled fonts.
fn group_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(digit);
    }
    out
}

/// Whether the planted fault `name` is on (`BOLTTY_AGENT_VIEW_FAULT`), for proving the gate's checks.
fn fault(name: &str) -> bool {
    std::env::var("BOLTTY_AGENT_VIEW_FAULT").is_ok_and(|value| value == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use boltty_api::agent::PermissionOption;

    fn ask(state: PermissionState) -> Entry {
        Entry::Permission {
            id: "p1".into(),
            title: "Run cargo test?".into(),
            options: vec![PermissionOption {
                id: "o1".into(),
                kind: OptionKind::AllowOnce,
                label: "Allow once".into(),
            }],
            state,
        }
    }

    #[test]
    fn a_card_takes_the_keyboard_only_when_given_and_loses_it_once_answered() {
        let mut view = AgentView::from_entries(&[ask(PermissionState::Waiting)]);
        assert_eq!(view.keyboard(), &Keyboard::Prompt);
        assert!(!view.enter_answers());
        assert!(view.focus_card("p1"));
        assert!(view.enter_answers());
        view.push(&ask(PermissionState::Answered {
            option: "o1".into(),
        }));
        assert_eq!(view.keyboard(), &Keyboard::Prompt);
        assert!(!view.focus_card("p1"));
        assert_eq!(view.visible(false).rows.len(), 1);
    }
}
