//! Prints the agent view of a transcript as JSON, for the agent-view model gate.
//!
//! Reads a JSON array of transcript entries on stdin, builds `AgentView::from_entries`, and writes
//! `{"strip", "prompt", "rows"}` from `visible(post_ai)`; `--post-ai` asks for `visible(true)`. A bad input exits 2.
use boltty_api::agent::Entry;
use boltty_state::agent_view::{AgentView, Row};
use serde_json::{Value, json};
use std::io::Read;
use std::process::ExitCode;

fn row(row: &Row) -> Value {
    match row {
        Row::You { text } => json!({"kind": "you", "text": text}),
        Row::Say { text } => json!({"kind": "say", "text": text}),
        Row::Tool {
            id,
            title,
            output,
            open,
            ..
        } => {
            json!({"kind": "tool", "id": id, "title": title, "open": open, "output": output})
        }
        Row::Edit {
            id,
            title,
            path,
            added,
            removed,
            ..
        } => json!({
            "kind": "edit", "id": id, "title": title, "path": path, "added": added, "removed": removed,
            "lines": row.shown_lines(), "more": row.more(),
        }),
        Row::Ask {
            id, title, options, ..
        } => json!({
            "kind": "ask", "id": id, "title": title,
            "options": options.iter().map(|o| json!({"id": o.id, "label": o.label})).collect::<Vec<_>>(),
        }),
        Row::Stopped { exit, error } => json!({"kind": "stopped", "exit": exit, "error": error}),
    }
}

fn main() -> ExitCode {
    let post_ai = std::env::args().skip(1).any(|arg| arg == "--post-ai");
    let mut input = String::new();
    if let Err(error) = std::io::stdin().read_to_string(&mut input) {
        eprintln!("agent_view_dump: cannot read stdin: {error}");
        return ExitCode::from(2);
    }
    let entries: Vec<Entry> = match serde_json::from_str(&input) {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("agent_view_dump: not a JSON array of transcript entries: {error}");
            return ExitCode::from(2);
        }
    };
    let view = AgentView::from_entries(&entries);
    let visible = view.visible(post_ai);
    let out = json!({
        "strip": visible.strip,
        "prompt": visible.prompt,
        "rows": visible.rows.iter().map(row).collect::<Vec<_>>(),
    });
    println!("{out}");
    ExitCode::SUCCESS
}
