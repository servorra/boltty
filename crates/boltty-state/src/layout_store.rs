//! Private, command-free layout snapshots and fresh-shell restoration.
use boltty_api::Client;
use boltty_core::{layout::Layout, platform, Engine, Workspace, WorkspaceGroup};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet}, fs, io::{Read, Write}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};

const LIMIT: u64 = 1024 * 1024;

pub fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").filter(|v| !v.is_empty()).map(|v| PathBuf::from(v).join(".config")))?;
    Some(base.join("boltty/layout.json"))
}

/// The owner of a session server the layout is saved from and restored into: a window's client over the socket, or
/// the server's own engine (a server with no window saves and restores its layout itself).
pub trait Owner {
    /// An owner request; `v3.` names an owner-only operation.
    fn call(&self, op: &str, args: Value) -> Result<Value, String>;
    fn workspace_get(&self) -> Result<Workspace, String>;
    fn workspace_set(&self, workspace: &Workspace) -> Result<Workspace, String>;
}

impl Owner for Client {
    fn call(&self, op: &str, args: Value) -> Result<Value, String> {
        self.request(op, &args, true).map_err(|e| e.message)
    }
    fn workspace_get(&self) -> Result<Workspace, String> {
        Client::workspace_get(self).map_err(|e| e.message)
    }
    fn workspace_set(&self, workspace: &Workspace) -> Result<Workspace, String> {
        Client::workspace_set(self, workspace).map_err(|e| e.message)
    }
}

impl Owner for Engine {
    fn call(&self, op: &str, args: Value) -> Result<Value, String> {
        match op.strip_prefix("v3.") {
            Some(op) => self.owner_request(op, &args),
            None => self.request(op, &args, true),
        }
        .map_err(|e| e.message)
    }
    fn workspace_get(&self) -> Result<Workspace, String> {
        // The planted fault `layout-save-not-held` reads the workspace even while the server stops.
        if boltty_core::faults::layout_save_not_held() {
            return Ok(self.workspace_unchecked());
        }
        serde_json::from_value(self.call("v3.workspace_get", json!({}))?).map_err(|e| e.to_string())
    }
    fn workspace_set(&self, workspace: &Workspace) -> Result<Workspace, String> {
        let args = json!({"revision": workspace.revision, "groups": workspace.groups, "active": workspace.active});
        serde_json::from_value(self.call("v3.workspace_set", args)?).map_err(|e| e.to_string())
    }
}

fn call(owner: &impl Owner, op: &str, args: Value) -> Result<Value, String> {
    owner.call(op, args)
}

fn inspect_layout(layout: &Layout, ids: &mut BTreeSet<String>, depth: usize) -> Result<(), String> {
    if depth > 16 { return Err("saved layout too deep".into()); }
    match layout {
        Layout::Leaf(id) => {
            if id.is_empty() || !ids.insert(id.clone()) || ids.len() > boltty_core::MAX_TERMINALS_CAP { return Err("invalid saved terminal IDs".into()); }
        }
        Layout::Split { first, second, .. } => {
            inspect_layout(first, ids, depth + 1)?;
            inspect_layout(second, ids, depth + 1)?;
        }
    }
    Ok(())
}

/// A checked saved layout: its groups, the active group, the terminals by id and the sessions' handles by id.
type Validated = (Vec<WorkspaceGroup>, usize, BTreeMap<String, (String, usize, usize)>, BTreeMap<String, String>);

fn validate(value: &Value) -> Result<Validated, String> {
    let object = value.as_object().ok_or("saved layout must be an object")?;
    // `handles` (each session's handle by a terminal id of it) is left out while there are none.
    let fields = if object.contains_key("handles") { 5 } else { 4 };
    if object.len() != fields || value["version"] != 1 { return Err("invalid saved layout version or fields".into()); }
    let mut groups: Vec<WorkspaceGroup> = serde_json::from_value(value["groups"].clone()).map_err(|_| "invalid saved groups")?;
    // A saved name is cleaned as a new one is, so a hand-edited file cannot put a control or bidi character in a tab's name.
    for group in &mut groups { group.name = group.name.take().and_then(|name| boltty_core::tab_name::clean(&name)); }
    for group in &mut groups { group.place = group.place.take().filter(|place| boltty_core::valid_place(place)); }
    let active = value["active"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("invalid saved active group")?;
    if groups.len() > boltty_core::MAX_TERMINALS_CAP || (groups.is_empty() && active != 0) || (!groups.is_empty() && active >= groups.len()) { return Err("invalid saved active group".into()); }
    let mut ids = BTreeSet::new();
    for group in &groups {
        inspect_layout(&group.layout, &mut ids, 1)?;
        if !group.layout.contains(&group.focus) { return Err("invalid saved focus".into()); }
    }
    let values = value["terminals"].as_object().ok_or("invalid saved terminals")?;
    if values.keys().cloned().collect::<BTreeSet<_>>() != ids { return Err("saved terminal IDs differ from layout".into()); }
    let mut terminals = BTreeMap::new();
    for (id, v) in values {
        let fields = v.as_object().ok_or("invalid saved terminal")?;
        if fields.len() != 3 { return Err("invalid saved terminal fields".into()); }
        let cwd = v["cwd"].as_str().ok_or("invalid saved directory")?;
        if !Path::new(cwd).is_absolute() || !Path::new(cwd).is_dir() || cwd.contains('\0') { return Err("saved directory is unavailable".into()); }
        let rows = v["rows"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("invalid saved rows")?;
        let cols = v["cols"].as_u64().and_then(|n| usize::try_from(n).ok()).ok_or("invalid saved columns")?;
        if rows == 0 || cols == 0 || rows > 1000 || cols > 1000 || rows * cols > 250_000 { return Err("invalid saved dimensions".into()); }
        terminals.insert(id.clone(), (cwd.to_owned(), rows, cols));
    }
    let mut handles = BTreeMap::new();
    if let Some(saved) = object.get("handles") {
        for (id, handle) in saved.as_object().ok_or("invalid saved handles")? {
            let handle = handle.as_str().filter(|h| boltty_core::plain_name(h)).ok_or("invalid saved handle")?;
            if !terminals.contains_key(id) { return Err("saved handle of no terminal".into()); }
            handles.insert(id.clone(), handle.to_owned());
        }
    }
    Ok((groups, active, terminals, handles))
}

/// A saved layout with each terminal id replaced by the new id the restore gave it.
pub fn remap(layout: &Layout, ids: &BTreeMap<String, String>) -> Result<Layout, String> {
    Ok(match layout {
        Layout::Leaf(id) => Layout::Leaf(ids.get(id).ok_or("missing restored ID")?.clone()),
        Layout::Split { axis, ratio, first, second } => Layout::Split { axis: *axis, ratio: *ratio, first: Box::new(remap(first, ids)?), second: Box::new(remap(second, ids)?) },
    })
}

/// Restore only after a caller has proved this is a freshly started local server.
pub fn restore(client: &impl Owner, path: &Path, fresh: bool) -> Result<bool, String> {
    if !fresh { return Ok(false); }
    let mut file = match platform::read_private_file(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("cannot read saved layout: {e}")),
    };
    if file.metadata().map_err(|e| e.to_string())?.len() > LIMIT { return Err("saved layout too large".into()); }
    let mut bytes = Vec::new();
    Read::by_ref(&mut file).take(LIMIT + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT { return Err("saved layout too large".into()); }
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| format!("invalid saved layout: {e}"))?;
    let (groups, active, terminals, handles) = validate(&value)?;
    if groups.is_empty() { return Ok(false); }
    if !client.workspace_get()?.groups.is_empty() { return Ok(false); }
    let defaults = call(client, "v3.shell_defaults", json!({}))?;
    let mut created = Vec::new();
    let result = (|| {
        let mut ids = BTreeMap::new();
        for group in &groups {
            for old in group.layout.leaves() {
                let (cwd, rows, cols) = terminals.get(&old).ok_or("missing saved terminal")?;
                let tab = call(client, "open_tab", json!({"rows":rows,"cols":cols,"allow_agent":false}))?;
                let id = tab["tab_id"].as_str().ok_or("missing new tab ID")?.to_owned();
                created.push(id.clone());
                call(client, "run", json!({"tab_id":id,"argv":defaults["argv"],"cwd":cwd}))?;
                ids.insert(old, id);
            }
        }
        let workspace = client.workspace_get()?;
        let groups = groups.iter().map(|g| Ok(WorkspaceGroup { layout: remap(&g.layout, &ids)?, focus: ids.get(&g.focus).ok_or("missing focus")?.clone(), name: g.name.clone(), place: g.place.clone() })).collect::<Result<Vec<_>, String>>()?;
        client.workspace_set(&Workspace { revision: workspace.revision, groups, active })?;
        for (old, handle) in &handles {
            let id = ids.get(old).ok_or("missing restored ID")?;
            call(client, "v3.tab_rename", json!({"tab_id": id, "handle": handle}))?;
        }
        Ok(true)
    })();
    if result.is_err() {
        for id in created { let _ = call(client, "close_tab", json!({"tab_id":id})); }
    }
    result
}

fn shell_finished(client: &impl Owner, id: &str) -> bool {
    call(client, "v3.finished_shells", json!({})).ok()
        .is_some_and(|v| v["tab_ids"].as_array().is_some_and(|ids| ids.iter().any(|t| t.as_str() == Some(id))))
}

/// Persist only a complete, current snapshot. Never include command or output.
pub fn save(client: &impl Owner, path: &Path) -> Result<(), String> {
    let workspace = client.workspace_get()?;
    let mut terminals = serde_json::Map::new();
    for group in &workspace.groups {
        for id in group.layout.leaves() {
            // A pane whose shell just exited has no folder left to read; the window closes it
            // and saves the layout again then.
            let info = match call(client, "v3.terminal_info", json!({"tab_id":id})) {
                Ok(info) => info,
                Err(_) if shell_finished(client, &id) => return Ok(()),
                Err(e) => return Err(e),
            };
            terminals.insert(id, json!({"cwd":info["cwd"],"rows":info["rows"],"cols":info["cols"]}));
        }
    }
    // A server older than handles has none to save.
    let handles = call(client, "v3.session_handles", json!({})).map(|v| v["handles"].clone()).unwrap_or(Value::Null);
    if client.workspace_get()?.revision != workspace.revision { return Err("workspace changed during save".into()); }
    let mut value = json!({"version":1,"active":workspace.active,"groups":workspace.groups,"terminals":terminals});
    if handles.as_object().is_some_and(|handles| !handles.is_empty()) { value["handles"] = handles; }
    validate(&value)?;
    let bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT { return Err("saved layout too large".into()); }
    let dir = path.parent().ok_or("invalid layout path")?;
    let base = dir.parent().ok_or("invalid layout directory")?;
    fs::create_dir_all(base).map_err(|e| e.to_string())?;
    platform::create_private_directory(dir).map_err(|e| e.to_string())?;
    match fs::symlink_metadata(path) {
        Ok(m) if !m.file_type().is_file() => return Err("unsafe saved layout path".into()),
        Ok(_) => {
            let file = platform::read_private_file(path).map_err(|e| e.to_string())?;
            let mut old = Vec::new();
            file.take(LIMIT + 1).read_to_end(&mut old).map_err(|e| e.to_string())?;
            if old == bytes { return Ok(()); }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
    let temp = dir.join(format!(".layout-{}-{stamp}.tmp", std::process::id()));
    let result = (|| {
        let mut file = platform::create_private_file(&temp).map_err(|e| e.to_string())?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        if client.workspace_get()?.revision != workspace.revision { return Err("workspace changed during save".into()); }
        fs::rename(&temp, path).map_err(|e| e.to_string())?;
        Ok(())
    })();
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result
}
