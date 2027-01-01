//! Window-local URL hit testing and server-directed shell creation.
use boltty_api::Client;
use boltty_core::TerminalSnapshot;
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UrlHit {
    pub url: String,
    pub row: usize,
    pub start_col: usize,
    /// Exclusive end of the URL's visible cell span.
    pub end_col: usize,
}

pub fn valid_url(url: &str) -> bool {
    boltty_core::platform::valid_http_url(url)
}

pub fn url_at(snapshot: &TerminalSnapshot, row: usize, col: usize) -> Option<UrlHit> {
    if row >= snapshot.rows || col >= snapshot.cols { return None; }
    let offset = row.checked_mul(snapshot.cols)?;
    let cells = snapshot.cells.get(offset..offset.checked_add(snapshot.cols)?)?;
    let boundary = |c: char| c.is_whitespace() || c.is_control();
    if boundary(cells[col].ch) { return None; }
    let mut start = col;
    let mut end = col + 1;
    while start > 0 && !boundary(cells[start - 1].ch) { start -= 1; }
    while end < cells.len() && !boundary(cells[end].ch) { end += 1; }
    while start < end && matches!(cells[start].ch, '(' | '[' | '{' | '<' | '"' | '\'' | '`' | '“' | '‘') {
        start += 1;
    }
    // Remove prose punctuation, but keep balanced parentheses/brackets in the URL.
    loop {
        if start >= end { return None; }
        let last = cells[end - 1].ch;
        let excess_closer = match last {
            ')' => Some('('), ']' => Some('['), '}' => Some('{'), _ => None,
        }.is_some_and(|open| {
            cells[start..end].iter().filter(|c| c.ch == last).count()
                > cells[start..end].iter().filter(|c| c.ch == open).count()
        });
        if excess_closer || matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '>' | '"' | '\'' | '`' | '”' | '’') {
            end -= 1;
        } else { break; }
    }
    if col < start || col >= end { return None; }
    let url: String = cells[start..end].iter().map(|c| c.ch).collect();
    valid_url(&url).then_some(UrlHit { url, row, start_col: start, end_col: end })
}

pub fn url_click(
    hit: Option<&UrlHit>,
    control: bool,
    open: impl FnOnce(&str) -> Result<(), String>,
) -> Result<bool, String> {
    let Some(hit) = hit else { return Ok(false); };
    if !valid_url(&hit.url) { return Ok(false); }
    if control { open(&hit.url)?; }
    Ok(true)
}

pub fn new_terminal(
    client: &Client,
    focused: Option<&str>,
    rows: usize,
    cols: usize,
) -> Result<String, String> {
    new_terminal_with(client, focused, None, false, rows, cols)
}

/// What `run` may carry besides the command, for a session server whose hello offers it (`logo_first`): the window's
/// appearance, which the server puts in the pane's BOLTTY_APPEARANCE, and the first-start logo before the shell. An
/// older server refuses arguments it does not know, so a window sends none of these to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunExtras {
    /// "dark" or "light".
    pub appearance: Option<&'static str>,
    /// Boltty's logo first, then the shell.
    pub logo_first: bool,
}

/// A new terminal running the server's shell. `cwd` overrides the focused pane's
/// folder; `allow_agent` sets the new terminal's agent access from the start.
pub fn new_terminal_with(
    client: &Client,
    focused: Option<&str>,
    cwd: Option<&str>,
    allow_agent: bool,
    rows: usize,
    cols: usize,
) -> Result<String, String> {
    new_terminal_extra(client, focused, cwd, allow_agent, rows, cols, RunExtras::default())
}

/// [`new_terminal_with`], with `extras` sent along with the shell's command.
pub fn new_terminal_extra(
    client: &Client,
    focused: Option<&str>,
    cwd: Option<&str>,
    allow_agent: bool,
    rows: usize,
    cols: usize,
    extras: RunExtras,
) -> Result<String, String> {
    // Resolve everything on the server before creating anything. Never consult GUI cwd/HOME.
    let defaults = client.exchange(3, "shell_defaults", &json!({})).map_err(|e| e.message)?;
    let reported = match (cwd, focused) {
        (Some(cwd), _) => json!({"cwd":cwd}),
        (None, Some(tab)) => client.exchange(3, "terminal_cwd", &json!({"tab_id":tab})).map_err(|e| e.message)?,
        (None, None) => json!({"cwd":null}),
    };
    let cwd = reported.get("cwd").ok_or("Missing terminal directory")?;
    let cwd = if cwd.is_null() {
        defaults.get("home").filter(|v| !v.is_null()).ok_or("Server home directory unavailable")?
    } else { cwd };
    // A nonnull reported directory is authoritative, including a directory run will reject.
    let cwd = cwd.as_str().ok_or("Invalid server directory")?;
    let argv = defaults.get("argv").and_then(Value::as_array).filter(|a| {
        !a.is_empty() && a.iter().all(|v| v.as_str().is_some())
    }).ok_or("Invalid server shell arguments")?;
    let tab = client.request("open_tab", &json!({"rows":rows,"cols":cols,"allow_agent":allow_agent}), true)
        .map_err(|e| e.message)?;
    let id = tab["tab_id"].as_str().ok_or("Missing tab ID")?.to_owned();
    let mut run_args = json!({"tab_id":id,"argv":argv,"cwd":cwd});
    if let Some(appearance) = extras.appearance { run_args["appearance"] = json!(appearance); }
    if extras.logo_first { run_args["logo_first"] = json!(true); }
    if let Err(run) = client.request("run", &run_args, true) {
        if let Err(close) = client.request("close_tab", &json!({"tab_id":id}), true) {
            return Err(format!("{}; closing new tab failed: {}", run.message, close.message));
        }
        return Err(run.message);
    }
    // It belongs where the tab it was opened from was put. A server from before places refuses the request, and there no
    // tab was put anywhere.
    if let Some(from) = focused {
        let _ = client.exchange(3, "tab_place", &json!({"tab_id": id, "like": from}));
    }
    Ok(id)
}
