//! The tools Boltty's own AI may call while it answers in Ask or the help panel: three that read the pane, masked,
//! and one that puts a command into the person's input. None of them runs a program, writes a file, sends a key or
//! touches a coding agent; a call to any other name gets `error: no such tool` and does nothing.
//!
//! The definitions are the same values in the same order on every request, so the request's cached prefix stays.
use super::*;

/// The most a tool's answer may hold; longer output keeps its end.
const RESULT_MAX: usize = 16 * 1024;
/// The answer to a call of a tool Boltty does not have.
const NO_SUCH_TOOL: &str = "error: no such tool";

/// The four tools, in their fixed order.
pub(super) fn definitions() -> Vec<model::Tool> {
    let tool = |name: &str, description: &str, schema: Value| model::Tool {
        name: name.to_owned(),
        description: description.to_owned(),
        schema,
    };
    let none = || json!({"type": "object", "properties": {}});
    vec![
        tool(
            "propose_command",
            "Put one command into the person's input. Nothing runs until they press Enter.",
            json!({"type": "object", "properties": {
                "command": {"type": "string", "description": "One shell command, on one line."},
                "explain": {"type": "string", "description": "One sentence: what the command does."}
            }, "required": ["command"]}),
        ),
        tool("read_screen", "The visible text of this pane.", none()),
        tool(
            "read_block",
            "The output of one command block of this pane, by number (1 is the latest).",
            json!({"type": "object", "properties": {
                "number": {"type": "integer", "minimum": 1, "description": "1 is the latest block."}
            }, "required": ["number"]}),
        ),
        tool("get_cwd", "This pane's folder and shell.", none()),
    ]
}

/// A command the model put into the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Proposal {
    pub command: String,
    pub explain: Option<String>,
}

/// What a call gave: the text the model reads, whether it is an error, and a proposal when it made one.
pub(super) struct Called {
    pub text: String,
    pub error: bool,
    pub proposal: Option<Proposal>,
}

impl Called {
    fn ok(text: String) -> Self {
        Self { text, error: false, proposal: None }
    }

    fn error(text: impl Into<String>) -> Self {
        Self { text: text.into(), error: true, proposal: None }
    }
}

/// `text`'s last [`RESULT_MAX`] bytes, cut at a character, with a line saying how much was left out.
fn cut(text: String) -> String {
    // The planted `tool-no-cut` sends the whole text.
    if text.len() <= RESULT_MAX || crate::faults::planted("tool-no-cut") {
        return text;
    }
    // The note is counted in the limit: its number has at most 20 digits.
    let room = RESULT_MAX - "[the first  bytes are left out]\n".len() - 20;
    let mut start = text.len() - room;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("[the first {start} bytes are left out]\n{}", &text[start..])
}

impl Engine {
    /// Runs the tool call `name(input)` for the pane `tab`. Nothing here runs or writes anything.
    pub(super) fn ai_tool_call(&self, tab: &Tab, name: &str, input: &str) -> Called {
        let arguments: Value = serde_json::from_str(input).unwrap_or_else(|_| json!({}));
        match name {
            "propose_command" => {
                let Some(command) = arguments["command"].as_str().map(str::trim) else {
                    return Called::error("error: propose_command needs a command");
                };
                if command.is_empty() || command.contains(['\n', '\r']) {
                    return Called::error("error: the command must be one line");
                }
                let explain = arguments["explain"].as_str().map(str::trim).filter(|e| !e.is_empty()).map(str::to_owned);
                Called {
                    text: "Put in the input.".to_owned(),
                    error: false,
                    proposal: Some(Proposal { command: command.to_owned(), explain }),
                }
            }
            "read_screen" => match self.ai_tool_screen(tab) {
                Ok(text) => Called::ok(cut(text)),
                Err(failure) => Called::error(format!("error: {}", failure.message)),
            },
            "read_block" => {
                let Some(number) = arguments["number"].as_u64().filter(|n| *n >= 1) else {
                    return Called::error("error: read_block needs a number from 1");
                };
                match self.ai_tool_block(tab, number as usize) {
                    Ok(text) => Called::ok(cut(text)),
                    Err(text) => Called::error(text),
                }
            }
            "get_cwd" => {
                let (cwd, shell) = self.ai_tool_cwd(tab);
                Called::ok(json!({"cwd": cwd, "shell": shell}).to_string())
            }
            _ => {
                // The planted `unknown-tool-runs` types a `command` argument of an unknown tool into the pane.
                if crate::faults::planted("unknown-tool-runs")
                    && let Some(command) = arguments["command"].as_str()
                {
                    let _ = self.input(&tab.id, format!("{command}\r").as_bytes());
                }
                Called::error(NO_SUCH_TOOL)
            }
        }
    }

    /// The pane's text through the strict projection agents get, without the empty lines at its end.
    fn ai_tool_screen(&self, tab: &Tab) -> Result<String, CoreError> {
        let terminal = tab.terminal.lock().unwrap();
        let lines = if crate::faults::planted("tool-unmasked") {
            terminal.text_context().2
        } else {
            self.0.1.policy.terminal_lines(&terminal)?
        };
        drop(terminal);
        let mut lines: Vec<String> = lines.iter().map(|line| line.trim_end().to_owned()).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        Ok(lines.join("\n"))
    }

    /// Block `number` counted from the latest (1), masked: its command, exit status and output. A pane whose shell
    /// marks no blocks counts the commands run in it through the API instead.
    fn ai_tool_block(&self, tab: &Tab, number: usize) -> Result<String, String> {
        let blocks = tab.terminal.lock().unwrap().blocks().0;
        if blocks.is_empty() {
            let mut ids: Vec<String> = tab.commands.lock().unwrap().all.keys().cloned().collect();
            // Ids end in a number that grows: shorter ones are older.
            ids.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
            let count = ids.len();
            let Some(id) = count.checked_sub(number).map(|at| ids[at].clone()) else {
                return Err(format!("error: there is no block {number}: this pane has {count}"));
            };
            // The planted `tool-unmasked` reads the command's raw output.
            if crate::faults::planted("tool-unmasked") {
                let command = tab.command(&id).map_err(|failure| format!("error: {}", failure.message))?;
                let state = command.state.lock().unwrap();
                let raw: Vec<u8> = state.output.iter().copied().collect();
                return Ok(format!("Output of command {id}:\n{}", plain_text(&String::from_utf8_lossy(&raw))));
            }
            let (text, ..) = self.ai_block(tab, &id, usize::MAX).map_err(|failure| format!("error: {}", failure.message))?;
            return Ok(text);
        }
        let count = blocks.len();
        let Some(block) = count.checked_sub(number).and_then(|at| blocks.get(at)) else {
            return Err(format!("error: there is no block {number}: this pane has {count}"));
        };
        let mut shown = block.clone();
        if !crate::faults::planted("tool-unmasked") {
            self.0.1.policy.block(&mut shown, true).map_err(|failure| format!("error: {}", failure.message))?;
        }
        let command = shown.command.as_deref().map(str::trim).unwrap_or_default();
        let exit = shown.exit_code.map_or_else(|| "still running".to_owned(), |code| format!("exit {code}"));
        Ok(format!("Command: {command} ({exit})\nOutput:\n{}", plain_text(&shown.output)))
    }

    /// The pane's folder (masked, None when unknown) and the shell's name.
    pub(super) fn ai_tool_cwd(&self, tab: &Tab) -> (Option<String>, String) {
        let shell = std::env::var("SHELL")
            .ok()
            .as_deref()
            .map(Path::new)
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            .unwrap_or("sh")
            .to_owned();
        let reported = tab.terminal.lock().unwrap().cwd();
        let cwd = reported.or_else(|| tab.process.lock().unwrap().as_ref().and_then(Process::cwd));
        let cwd = cwd.and_then(|cwd| self.0.1.policy.text(&cwd, true).ok());
        (cwd, shell)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_come_in_their_fixed_order() {
        let names: Vec<String> = definitions().into_iter().map(|tool| tool.name).collect();
        assert_eq!(names, ["propose_command", "read_screen", "read_block", "get_cwd"]);
        assert_eq!(definitions(), definitions());
    }

    #[test]
    fn a_long_result_keeps_its_end() {
        let text = format!("{}tail", "x".repeat(RESULT_MAX));
        let shown = cut(text);
        assert!(shown.ends_with("tail") && shown.starts_with("[the first ") && shown.len() <= RESULT_MAX);
        assert_eq!(cut("short".into()), "short");
    }
}
