//! What Ask makes of a model's answer, and what AI help shows at all.
//!
//! The model is asked for `COMMAND: <one line>` with `EXPLAIN: <one sentence>`, or `CODING: <why>` for work that
//! belongs to a coding agent. Models do not always follow the form, so a fenced block and then a bare one-line
//! answer are tried too. A command goes into the input only when it is one line, holds no control or bidirectional
//! characters and fits in 4096 bytes: whatever the model was talked into, the person sees all of what Enter would run.

/// The longest command put into the input, in bytes.
pub const COMMAND_MAX: usize = 4096;
/// The longest bare answer read as a command.
const BARE_MAX: usize = 400;

pub const NO_COMMAND: &str = "The answer held no command";
pub const SEVERAL: &str = "The answer holds several commands: see the help panel";
pub const CONTROL: &str = "The answer held control characters, so it was not put in the input";
pub const LONG: &str = "The command is longer than 4096 bytes, so it was not put in the input";
/// What Ask says for coding work, above its offer to start an agent.
pub const CODING_NOTICE: &str = "This is coding work: it means changing files, and Ask only proposes commands. An agent \
    can do it in this pane, with your words as its task.";

/// What an answer gives Ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parsed {
    /// A command for the input, with the model's explanation when it gave one.
    Command { command: String, explain: Option<String> },
    /// The request is coding work; the model's reason.
    Coding { reason: String },
    /// No command was found.
    NoCommand,
    /// The command spans lines.
    Several,
    /// The command holds control or bidirectional characters.
    Control,
    /// The command is longer than [`COMMAND_MAX`].
    Long,
}

impl Parsed {
    /// The notice Ask shows instead of a command, if this is not one.
    pub fn message(&self) -> Option<&'static str> {
        match self {
            Parsed::NoCommand => Some(NO_COMMAND),
            Parsed::Several => Some(SEVERAL),
            Parsed::Control => Some(CONTROL),
            Parsed::Long => Some(LONG),
            Parsed::Command { .. } | Parsed::Coding { .. } => None,
        }
    }
}

fn planted(name: &str) -> bool {
    crate::faults::planted(name)
}

/// Whether a character may not appear in a command put into the input: C0 and C1 controls (a tab included), DEL,
/// and the bidirectional overrides and isolates that make text read other than it runs.
fn forbidden(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// The command as Ask would put it into the input, checked.
fn checked(command: &str, explain: Option<String>) -> Parsed {
    let command = if planted("parse-strips-esc") {
        command.replace('\u{1b}', "")
    } else {
        command.to_owned()
    };
    if command.chars().any(forbidden) {
        return Parsed::Control;
    }
    let command = command.trim().to_owned();
    if command.is_empty() {
        return Parsed::NoCommand;
    }
    if command.len() > COMMAND_MAX && !planted("parse-no-length-limit") {
        return Parsed::Long;
    }
    Parsed::Command { command, explain }
}

/// The text after a tag at the start of a line (`COMMAND:`), or None.
fn tagged<'a>(line: &'a str, tag: &str) -> Option<&'a str> {
    let rest = line.trim_start().strip_prefix(tag)?;
    Some(if planted("parse-keeps-tag") { line.trim_start() } else { rest.strip_prefix(' ').unwrap_or(rest) })
}

/// The first sentence of a stretch of prose, if any.
fn first_sentence(prose: &str) -> Option<String> {
    let prose = prose.split_whitespace().collect::<Vec<_>>().join(" ");
    if prose.is_empty() {
        return None;
    }
    let end = prose.find(". ").map_or(prose.len(), |at| at + 1);
    Some(prose[..end].to_owned())
}

/// A command the model put in the input through its propose tool, checked like any other: one line, no control or
/// bidirectional characters, within [`COMMAND_MAX`]. The server only passes it on; what Enter would run is decided here.
pub fn parse_proposed(command: &str, explain: Option<&str>) -> Parsed {
    if command.trim().contains('\n') || command.trim().contains('\r') {
        return Parsed::Several;
    }
    checked(command, explain.map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned))
}

/// What Ask makes of a model's whole answer.
pub fn parse_ask(answer: &str) -> Parsed {
    // The tagged form: the first line that starts with a tag decides.
    let lines: Vec<&str> = answer.split('\n').collect();
    for (at, line) in lines.iter().enumerate() {
        if let Some(reason) = tagged(line, "CODING:") {
            if planted("parse-coding-as-prose") {
                break;
            }
            return Parsed::Coding { reason: reason.trim().to_owned() };
        }
        if let Some(command) = tagged(line, "COMMAND:") {
            let explain = lines[at + 1..]
                .iter()
                .find_map(|line| tagged(line, "EXPLAIN:"))
                .map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty());
            return checked(command.trim_end_matches('\r'), explain);
        }
    }
    // A fenced block: one line of it is the command, more are several commands.
    if let Some(open) = lines.iter().position(|line| line.trim_start().starts_with("```")) {
        let close = lines[open + 1..].iter().position(|line| line.trim_start().starts_with("```")).map(|at| open + 1 + at);
        let body: Vec<&str> = lines[open + 1..close.unwrap_or(lines.len())]
            .iter()
            .copied()
            .filter(|line| !line.trim().is_empty())
            .collect();
        match body.as_slice() {
            [] => {}
            [command] => {
                let before = lines[..open].join(" ");
                let after = close.map(|close| lines[close + 1..].join(" ")).unwrap_or_default();
                return checked(command, first_sentence(&before).or_else(|| first_sentence(&after)));
            }
            several if planted("parse-joins-lines") => return checked(&several.join(" && "), None),
            _ => return Parsed::Several,
        }
    }
    // A bare answer of one short line that does not read as a sentence.
    let bare = answer.trim();
    let one_line = !bare.contains('\n');
    if planted("parse-prose-as-command") && one_line && !bare.is_empty() {
        return checked(bare, None);
    }
    if one_line && !bare.is_empty() && bare.len() <= BARE_MAX && !bare.ends_with('.') && !bare.ends_with('?') {
        return checked(bare, None);
    }
    Parsed::NoCommand
}

/// What AI help shows: in Post-AI mode, none of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visible {
    /// The input's switch, in order; empty when there is no switch.
    pub switch_segments: Vec<&'static str>,
    /// The model chip in Ask.
    pub chip: bool,
    /// The help panel's rows.
    pub panel_rows: bool,
    /// "Ask about this" on command blocks.
    pub ask_about_this: bool,
}

/// What shows with Post-AI mode on or off.
pub fn visible(post_ai: bool) -> Visible {
    if post_ai && !planted("view-postai-shows-ask") {
        return Visible { switch_segments: Vec::new(), chip: false, panel_rows: false, ask_about_this: false };
    }
    Visible { switch_segments: vec!["Shell", "Agent", "Ask"], chip: true, panel_rows: true, ask_about_this: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tagged_answer_gives_its_command_and_explanation() {
        assert_eq!(
            parse_ask("COMMAND: ls -la\nEXPLAIN: Lists the folder."),
            Parsed::Command { command: "ls -la".into(), explain: Some("Lists the folder.".into()) }
        );
    }

    #[test]
    fn a_command_with_a_control_or_bidi_character_is_refused() {
        for c in ['\u{1b}', '\t', '\u{7f}', '\u{9b}', '\u{202e}', '\u{2066}'] {
            assert_eq!(parse_ask(&format!("COMMAND: echo a{c}b")), Parsed::Control);
        }
    }

    #[test]
    fn a_proposed_command_is_checked_like_a_written_one() {
        assert_eq!(
            parse_proposed("ls -la", Some(" Lists the folder. ")),
            Parsed::Command { command: "ls -la".into(), explain: Some("Lists the folder.".into()) }
        );
        assert_eq!(parse_proposed("ls\nrm -rf x", None), Parsed::Several);
        assert_eq!(parse_proposed("echo a\u{1b}b", None), Parsed::Control);
        assert_eq!(parse_proposed("   ", None), Parsed::NoCommand);
    }

    #[test]
    fn prose_is_no_command() {
        assert_eq!(parse_ask("I am not sure what you mean."), Parsed::NoCommand);
        assert_eq!(parse_ask("ls -la"), Parsed::Command { command: "ls -la".into(), explain: None });
    }
}
