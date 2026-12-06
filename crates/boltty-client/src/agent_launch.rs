//! Start an agent's own command-line tool in a new pane. Boltty makes no AI calls and
//! stores no keys: it opens a terminal running the user's shell and types the
//! configured command into it, so the tool's exit returns to a normal prompt.
use crate::config::AgentTool;
use boltty_api::Client;
use boltty_core::layout::{Axis, Rect};
use serde_json::json;
use std::{ffi::OsStr, path::Path};

/// The program a configured command starts: its first word.
pub fn program(command: &str) -> &str {
    command.split_whitespace().next().unwrap_or("")
}

/// Whether the command's program exists: an executable file at a path, or one on `PATH`.
pub fn installed(command: &str, path: Option<&OsStr>) -> bool {
    let program = program(command);
    let executable = crate::platform::is_executable;
    if program.is_empty() {
        return false;
    }
    if program.contains('/') {
        return executable(Path::new(program));
    }
    path.is_some_and(|path| std::env::split_paths(path).any(|dir| dir.is_absolute() && executable(&dir.join(program))))
}

/// The tool a person named: by name, ignoring case, or by its command.
pub fn find<'a>(agents: &'a [AgentTool], name: &str) -> Option<&'a AgentTool> {
    agents.iter().find(|tool| tool.name.eq_ignore_ascii_case(name))
        .or_else(|| agents.iter().find(|tool| tool.command == name || program(&tool.command) == name))
}

/// The configured tool a command's program belongs to (matched by its file name).
pub fn tool_for_program<'a>(agents: &'a [AgentTool], running: &str) -> Option<&'a AgentTool> {
    let base = |text: &str| Path::new(text).file_name().and_then(OsStr::to_str).map(str::to_owned).unwrap_or_default();
    let running = base(running);
    if running.is_empty() {
        return None;
    }
    agents.iter().find(|tool| base(program(&tool.command)) == running)
}

/// `boltty agent --list`: one line per tool, in config order.
pub fn list(agents: &[AgentTool], path: Option<&OsStr>) -> String {
    agents.iter().map(|tool| format!("{}\t{}\t{}\n", tool.name, tool.command,
        if installed(&tool.command, path) { "found" } else { "not installed" })).collect()
}

/// Open a terminal in `cwd` (or the focused pane's folder), with agent access as
/// configured, and type the tool's command into its shell. Returns the terminal ID.
pub fn start(client: &Client, tool: &AgentTool, focused: Option<&str>, cwd: Option<&str>, allow_agent: bool,
    rows: usize, cols: usize) -> Result<String, String> {
    let id = open(client, tool, focused, cwd, allow_agent, rows, cols)?;
    type_command(client, &id, tool)?;
    Ok(id)
}

/// The first half of `start`: the tool's terminal, running the shell, named for the tool. A window that must not
/// wait for the shell's prompt opens it with this and types the command later with `type_command`.
pub fn open(client: &Client, tool: &AgentTool, focused: Option<&str>, cwd: Option<&str>, allow_agent: bool,
    rows: usize, cols: usize) -> Result<String, String> {
    let id = crate::window_tools::new_terminal_with(client, focused, cwd, allow_agent, rows, cols)?;
    // The window names the pane for the tool (title, amber edge) from this.
    let _ = client.exchange(3, "agent_tool_set", &json!({"tab_id":id,"name":tool.name}));
    Ok(id)
}

/// The second half of `start`: types the tool's command into terminal `id`, closing the terminal when that fails.
pub fn type_command(client: &Client, id: &str, tool: &AgentTool) -> Result<(), String> {
    type_line(client, id, &tool.command, false)
}

/// How long `type_line` waits for a new shell's prompt before it types anyway.
const PROMPT_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

/// Types `line` and Enter into terminal `id` once its shell waits at its prompt (up to 15 s, then anyway), so a slow
/// shell's start-up never reads it and the terminal does not echo it twice; a line of several lines goes as one
/// bracketed paste when the shell has bracketed paste on. With `early` (the planted fault `task-typed-before-prompt`)
/// it waits only for any drawn line, at most 1.5 s, as before. Closes the terminal when typing fails.
pub fn type_line(client: &Client, id: &str, line: &str, early: bool) -> Result<(), String> {
    let started = std::time::Instant::now();
    let mut bracketed = false;
    loop {
        let ready = if early {
            started.elapsed() >= std::time::Duration::from_millis(1500)
                || client.exchange(3, "history", &json!({"tab_id":id,"offset":0,"limit":64})).ok()
                    .is_some_and(|reply| reply["lines"].as_array().is_some_and(|lines| lines.iter()
                        .any(|l| l.as_str().is_some_and(|t| !t.trim().is_empty()))))
        } else {
            let state = client.exchange(4, "input_state", &json!({"tab_id":id})).unwrap_or_default();
            bracketed = state["bracketed_paste"] == true;
            state["evidence"] == "prompt" || started.elapsed() >= PROMPT_WAIT
        };
        if ready { break; }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let bytes = if bracketed && line.contains('\n') {
        format!("\x1b[200~{line}\x1b[201~\r")
    } else {
        format!("{line}\r")
    };
    if let Err(error) = client.input(id, bytes.as_bytes()) {
        let _ = client.request("close_tab", &json!({"tab_id":id}), true);
        return Err(error.message);
    }
    Ok(())
}

/// The planted faults of the task-quoting gate that change how a task is put on the command line.
#[derive(Clone, Copy, Debug, Default)]
pub struct TaskFaults {
    /// Every shell gets POSIX quotes (`task-quote-posix-only`).
    pub posix_only: bool,
    /// A shell whose rules are unknown gets POSIX quotes (`task-quote-unknown-as-posix`).
    pub unknown_as_posix: bool,
    /// A task starting with "-" is typed (`task-dash-typed`).
    pub dash_typed: bool,
    /// Control characters stay in the task (`task-controls-typed`).
    pub controls_typed: bool,
}

/// The agent's command with `task` behind it as exactly one argument, quoted for the shell `shell` that will read the
/// line (its program name or path). Control characters are left out first, Tab included; a newline stays, inside
/// the quotes. Refused, with a reason that says what to do: a task that starts with "-" (the agent would read it as
/// an option, and quoting cannot stop that), and a shell whose quoting rules Boltty does not know.
pub fn task_line(command: &str, task: &str, shell: &str, faults: TaskFaults) -> Result<String, String> {
    let task: String = if faults.controls_typed {
        task.to_owned()
    } else {
        task.chars().filter(|c| !c.is_control() || *c == '\n').collect()
    };
    if !faults.dash_typed && task.trim_start().starts_with('-') {
        return Err("The task starts with \"-\", so the agent would read it as an option. Start it with a word.".into());
    }
    use boltty_core::shell_quote::{Rules, quote, rules_of};
    let rules = if faults.posix_only { Some(Rules::Posix) } else { rules_of(shell) };
    let rules = match rules {
        Some(rules) => rules,
        None if faults.unknown_as_posix => Rules::Posix,
        None => {
            let name = Path::new(shell.trim_start_matches('-')).file_name().and_then(OsStr::to_str).unwrap_or(shell);
            return Err(format!(
                "Boltty cannot quote a task for {name}, the shell that would read it. Start the agent from bash, zsh or fish."
            ));
        }
    };
    Ok(format!("{command} {}", quote(rules, &task)))
}

/// Move a terminal the server opened as its own tab into a split to the right of the
/// focused pane, when that pane is wide enough. Otherwise it stays a new tab, which is
/// made the active one. Returns true when it was split.
pub fn place_right(client: &Client, id: &str) -> Result<bool, String> {
    for _ in 0..3 {
        let mut workspace = client.workspace_get().map_err(|e| e.message)?;
        let Some(target) = workspace.groups.get(workspace.active).map(|g| g.focus.clone()).filter(|t| t != id) else {
            return Ok(false);
        };
        let size = client.exchange(3, "terminal_info", &json!({"tab_id":target})).ok()
            .and_then(|info| Some((info["rows"].as_u64()? as usize, info["cols"].as_u64()? as usize)));
        let index = workspace.groups.iter().position(|g| g.layout.contains(&target));
        let fits = size.is_some_and(|(rows, cols)| cols > 2 * boltty_core::layout::MIN_COLUMNS && rows >= boltty_core::layout::MIN_ROWS);
        let mut layout = match index { Some(index) if fits => workspace.groups[index].layout.clone(), _ => {
            if let Some(own) = workspace.groups.iter().position(|g| g.layout.contains(id)) { workspace.active = own; }
            return client.workspace_set(&workspace).map(|_| false).map_err(|e| e.message);
        } };
        // The window sizes panes itself; a large tree rectangle only checks the target is a leaf.
        let root = Rect { col: 0, row: 0, cols: 4096, rows: 4096 };
        if layout.split(&target, id.to_owned(), Axis::Columns, root).is_err() { return Ok(false); }
        workspace.groups.retain(|g| !g.layout.contains(id));
        let Some(index) = workspace.groups.iter().position(|g| g.layout.contains(&target)) else { return Ok(false); };
        workspace.groups[index].layout = layout;
        workspace.groups[index].focus = id.to_owned();
        workspace.active = index;
        match client.workspace_set(&workspace) {
            Ok(_) => return Ok(true),
            Err(error) if error.code == "conflict" => continue,
            Err(error) => return Err(error.message),
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tools() -> Vec<AgentTool> {
        vec![AgentTool { name: "Claude Code".into(), command: "claude".into(), acp_command: None, resume_command: None },
             AgentTool { name: "Aider".into(), command: "aider --no-auto-commits".into(), acp_command: None, resume_command: None }]
    }
    #[test]
    fn a_task_is_one_argument_for_each_shell_or_refused() {
        let line = |task, shell| task_line("stand-agent --model x", task, shell, TaskFaults::default());
        assert_eq!(line("x\\' ; #", "bash").unwrap(), "stand-agent --model x 'x\\'\\'' ; #'");
        assert_eq!(line("x\\' ; #", "/usr/bin/fish").unwrap(), "stand-agent --model x 'x\\\\\\' ; #'");
        assert_eq!(line("a\tb\u{3}c", "zsh").unwrap(), "stand-agent --model x 'abc'");
        assert!(line("-x", "bash").unwrap_err().contains("\"-\""));
        assert!(line("hello", "nu").unwrap_err().contains("for nu,"));
    }

    #[test]
    fn names_commands_and_programs() {
        let tools = tools();
        assert_eq!(find(&tools, "claude code").map(|t| t.command.as_str()), Some("claude"));
        assert_eq!(find(&tools, "aider").map(|t| t.name.as_str()), Some("Aider"));
        assert_eq!(find(&tools, "codex"), None);
        assert_eq!(tool_for_program(&tools, "/usr/local/bin/aider").map(|t| t.name.as_str()), Some("Aider"));
        assert_eq!(tool_for_program(&tools, "bash"), None);
        assert!(installed("sh -c true", Some(OsStr::new("/usr/bin:/bin"))));
        assert!(!installed("no-such-program-t9", Some(OsStr::new("/usr/bin:/bin"))));
    }
}
