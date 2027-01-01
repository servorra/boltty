//! Commands typed inside a pane (`pane_commands`).
//!
//! A command run by the person in a pane and one run by an agent there look the same to the server, so neither is
//! ever the owner. What a pane's program may do is narrow and tied to the pane P its processes come from, proved by
//! their ancestry when the connection was admitted: five verbs (list the sessions, rename P's own session, create a
//! session, switch or detach the window whose keyboard focus is in P), and, asked in the window and answered only by
//! the window's owner connection, rights over P's own session (read the other panes, type into them, split, close).
//! A program that left its pane has no P and gets none of it. Nothing the caller says names P.
//!
//! An edit of `pane_commands` in the config file applies at once only when it allows nothing new; any other change
//! waits until the window's owner connection confirms it, since any program of the user can write the file.

use super::sessions::PaneCommands;
use super::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The operations a pane's program may send (protocol v4). They work with AI features off too.
pub const PANE_OPS: [&str; 10] = [
    "session_list",
    "session_rename_own",
    "session_new",
    "session_switch",
    "session_detach_own",
    "session_access",
    "session_screen",
    "session_send",
    "session_split",
    "session_close",
];

/// How long a question waits for the window's answer.
const QUESTION_MS: u64 = 60_000;
/// After a no, or no answer, a pane may ask again only after this long.
const COOLDOWN: Duration = Duration::from_secs(60);
/// Sessions all panes together may create in a minute, and the terminals kept free of them for the owner.
const NEW_PER_MINUTE: usize = 8;
const KEPT_FOR_OWNER: usize = 8;
/// The most bytes one `session_send` carries.
const SEND_LIMIT: usize = 64 * 1024;

/// Rights over its own session that pane `pane` holds.
#[derive(Clone)]
struct Grant {
    /// The other panes of the session when it was given: the session is the tab that still holds them.
    anchors: Vec<String>,
    /// The revoke epoch then: Ctrl+Shift+Escape ends every grant.
    epoch: u64,
}

/// The pane door's state.
#[derive(Default)]
pub(super) struct PaneDoor {
    /// The value in force; None until the config has been read once (a starting server takes the file as it is).
    effective: Option<PaneCommands>,
    /// A loosening read from the file, waiting for the window's yes.
    pending: Option<PaneCommands>,
    /// A value the window confirmed before the file said it (Settings writes the file and confirms at once).
    confirmed: Option<PaneCommands>,
    grants: BTreeMap<String, Grant>,
    /// Panes with a question open, and when each was last refused.
    asking: BTreeSet<String>,
    refused: BTreeMap<String, Instant>,
    /// When panes created sessions, the last minute's.
    created: VecDeque<Instant>,
    /// Sessions a pane created, by their id: the pane they were started from.
    pub(super) started_from: BTreeMap<String, String>,
    /// `attach_forward_clipboard` in force, and a turning on read from the file that waits for the window's yes.
    clipboard: Option<bool>,
    clipboard_pending: bool,
    clipboard_confirmed: bool,
}

impl PaneDoor {
    /// What a server update carries (state version 2 on): which pane started each session. Everything else ends with
    /// the server that held it.
    pub(super) fn save_carried(&self, w: &mut crate::handover::Writer) {
        let PaneDoor {
            // The settings file is read again by the new build, which applies it as a starting server does.
            effective: _,
            pending: _,
            confirmed: _,
            // Rights over a session end with the server that gave them, as at a restart.
            grants: _,
            // An open question is dropped; the program asks again if it still wants an answer.
            asking: _,
            refused: _,
            // The rate of new sessions starts afresh.
            created: _,
            started_from,
            // The clipboard's loosening state goes back to the default, as at a restart.
            clipboard: _,
            clipboard_pending: _,
            clipboard_confirmed: _,
        } = self;
        // The planted fault `started-from-dropped` writes none.
        let dropped = crate::faults::planted("started-from-dropped");
        let kept: Vec<(&String, &String)> = if dropped { Vec::new() } else { started_from.iter().collect() };
        w.seq(kept.into_iter(), |w, (session, pane)| {
            w.str(session);
            w.str(pane);
        });
    }

    /// The pane door after an update: `started_from` as saved (empty from a version 1 state), the rest new.
    pub(super) fn restore_carried(r: &mut crate::handover::Reader<'_>, version: u32) -> crate::handover::Result<Self> {
        let started_from = if version >= 2 {
            r.seq(16, |r| Ok((r.string()?, r.string()?)))?.into_iter().collect()
        } else {
            BTreeMap::new()
        };
        Ok(PaneDoor { started_from, ..PaneDoor::default() })
    }

    fn effective(&self) -> PaneCommands {
        self.effective.unwrap_or_default()
    }

    /// Sets the value in force; a value without rights over a session ends every grant.
    fn set(&mut self, value: PaneCommands) {
        self.effective = Some(value);
        self.pending = None;
        self.confirmed = None;
        if !value.grants() {
            self.grants.clear();
        }
    }
}

fn denied(message: impl Into<String>) -> CoreError {
    error("permission_denied", message)
}

impl Engine {
    /// The file says `value`: it applies at once at the first read and when it allows nothing new, and otherwise
    /// waits for the window's yes (`pane_commands_confirm`). The planted fault `loose-from-file` applies it at once.
    pub(super) fn pane_commands_from_file(s: &mut State, value: PaneCommands) {
        let door = &mut s.pane_door;
        match door.effective {
            None => door.set(value),
            Some(now)
                if now.tightens_to(value) || door.confirmed == Some(value) || faults::planted("loose-from-file") =>
            {
                door.set(value);
            }
            Some(now) => door.pending = (value != now).then_some(value),
        }
    }

    /// The file says `attach_forward_clipboard` is `on`: at the first read, or confirmed in the window first, it
    /// applies; otherwise it waits for the window's yes. Off applies at once. The planted fault
    /// `clipboard-loose-from-file` applies on at once.
    pub(super) fn forward_clipboard_from_file(s: &mut State, on: bool) {
        let door = &mut s.pane_door;
        let loosens = on && door.clipboard == Some(false);
        if loosens && !door.clipboard_confirmed && !faults::planted("clipboard-loose-from-file") {
            door.clipboard_pending = true;
            return;
        }
        door.clipboard = Some(on);
        door.clipboard_pending = false;
        door.clipboard_confirmed = false;
    }

    /// Whether an attached terminal passes a program's copy on now.
    pub fn forward_clipboard(&self) -> bool {
        self.0.0.lock().unwrap().pane_door.clipboard == Some(true)
    }

    /// Owner `pane_commands_state`: the values in force and the loosenings that wait for the window.
    pub(super) fn pane_commands_state(&self) -> Value {
        let s = self.0.0.lock().unwrap();
        let door = &s.pane_door;
        json!({"effective": door.effective().name(), "pending": door.pending.map(PaneCommands::name),
            "forward_clipboard": door.clipboard == Some(true), "forward_clipboard_pending": door.clipboard_pending})
    }

    /// Owner `pane_commands_confirm {value}`: the window's yes to `value`, which applies now if the file already
    /// says it, or as soon as it does.
    /// `{forward_clipboard: true}` is the window's yes to passing copies on, in the same way.
    pub(super) fn pane_commands_confirm(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["value", "forward_clipboard"])?;
        if let Some(on) = args.get("forward_clipboard") {
            let on = on.as_bool().ok_or_else(|| invalid("forward_clipboard must be a boolean"))?;
            let mut s = self.0.0.lock().unwrap();
            let door = &mut s.pane_door;
            if on && door.clipboard_pending {
                door.clipboard = Some(true);
                door.clipboard_pending = false;
                door.clipboard_confirmed = false;
            } else if on {
                door.clipboard_confirmed = true;
            }
            drop(s);
            self.0.1.window_signal.notify();
            return Ok(self.pane_commands_state());
        }
        let value = PaneCommands::from_name(string(args, "value")?)
            .ok_or_else(|| invalid("value must be \"verbs_and_ask\", \"verbs\", \"ask_every_time\" or \"off\""))?;
        let mut s = self.0.0.lock().unwrap();
        let door = &mut s.pane_door;
        if door.pending == Some(value) {
            door.set(value);
        } else {
            door.confirmed = Some(value);
        }
        drop(s);
        Ok(self.pane_commands_state())
    }

    /// Owner `session_access_list`: the panes holding rights over their session, for the window's mark.
    pub(super) fn session_access_list(&self) -> Value {
        let panes: Vec<String> = {
            let s = self.0.0.lock().unwrap();
            s.pane_door.grants.keys().cloned().collect()
        };
        let live: Vec<String> = panes.into_iter().filter(|pane| self.grant_holds(pane)).collect();
        json!({"panes": live})
    }

    /// Owner `session_access_end {tab_id}`: takes pane `tab_id`'s rights back.
    pub(super) fn session_access_end(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["tab_id"])?;
        let pane = string(args, "tab_id")?;
        let ended = self.0.0.lock().unwrap().pane_door.grants.remove(pane).is_some();
        self.0.1.window_signal.notify();
        Ok(json!({"ended": ended}))
    }

    /// Whether pane `pane` still holds its rights: given, not revoked since, the pane alive and still in the tab that
    /// holds the session's other panes. A grant that no longer holds is dropped.
    fn grant_holds(&self, pane: &str) -> bool {
        if faults::planted("grant-survives-revoke") {
            return self.0.0.lock().unwrap().pane_door.grants.contains_key(pane);
        }
        let epoch = self.0.1.epoch.load(Ordering::Acquire);
        let mut s = self.0.0.lock().unwrap();
        let Some(grant) = s.pane_door.grants.get(pane).cloned() else { return false };
        let group = s.workspace.groups.iter().find(|g| g.layout.contains(pane));
        let holds = grant.epoch == epoch
            && s.pane_door.effective().grants()
            && group.is_some_and(|group| {
                grant.anchors.iter().filter(|a| s.tabs.contains_key(*a)).all(|a| group.layout.contains(a))
            });
        if !holds {
            s.pane_door.grants.remove(pane);
        }
        holds
    }

    /// The program connection `connection` belongs to, as a question names it: its name (masked) and process id.
    fn asker_parts(&self, connection: u64) -> (String, Option<u32>) {
        let pid = self.connection_pid(connection);
        let name = pid.and_then(platform::process_name).map_or_else(|| "a program".into(), |n| self.0.1.policy.owner_label(&n));
        (name, pid)
    }

    /// The program as a question's text names it: "name (pid N)".
    fn asker(&self, connection: u64) -> String {
        match self.asker_parts(connection) {
            (name, Some(pid)) => format!("{name} (pid {pid})"),
            (name, None) => name,
        }
    }

    /// The card parts of a question about pane `pane` from connection `connection`: `kind` is `access` or the verb.
    fn card(&self, connection: u64, pane: &str, kind: &str, extra: Value) -> Value {
        let (program, pid) = self.asker_parts(connection);
        let session = {
            let s = self.0.0.lock().unwrap();
            s.workspace
                .groups
                .iter()
                .find(|g| g.layout.contains(pane))
                .and_then(|g| g.name.clone())
                .unwrap_or_else(|| pane.to_owned())
        };
        let mut card = json!({"kind": kind, "program": program, "pid": pid, "session": session});
        if let (Some(card), Some(extra)) = (card.as_object_mut(), extra.as_object()) {
            card.extend(extra.clone());
        }
        card
    }

    /// Asks the person on pane `pane`: one question at a time per pane, and none for a minute after a no. True only
    /// for a click on allow.
    fn ask_on_pane(&self, pane: &str, text: &str, card: Value) -> Result<bool, CoreError> {
        {
            let mut s = self.0.0.lock().unwrap();
            let door = &mut s.pane_door;
            if door.asking.contains(pane) {
                return Err(error("resource_limit", "a question is already open in this pane"));
            }
            if door.refused.get(pane).is_some_and(|at| at.elapsed() < COOLDOWN) {
                return Err(error("resource_limit", "asked too recently; try again in a minute"));
            }
            door.asking.insert(pane.to_owned());
        }
        let answer = self.tab(pane, true).map(|tab| {
            let options = ["allow".to_owned(), "deny".to_owned()];
            self.pose_question(&tab, pane, text, &options, QUESTION_MS, Some(card))
        });
        let mut s = self.0.0.lock().unwrap();
        s.pane_door.asking.remove(pane);
        let yes = matches!(answer, Ok(Some(ref option)) if option == "allow");
        if !yes {
            s.pane_door.refused.insert(pane.to_owned(), Instant::now());
        }
        answer.map(|_| yes)
    }

    /// A request from a pane's program on connection `connection` (protocol v4, one of [`PANE_OPS`]).
    pub fn pane_request(&self, connection: u64, op: &str, args: &Value) -> Result<Value, CoreError> {
        let allowed: &[&str] = match op {
            "session_list" | "session_detach_own" | "session_access" => &[],
            "session_rename_own" => &["name", "current"],
            "session_new" => &["name", "cwd", "argv"],
            "session_switch" => &["name"],
            "session_screen" | "session_close" => &["tab_id"],
            "session_send" => &["tab_id", "data"],
            "session_split" => &["tab_id", "direction"],
            _ => return Err(error("unknown_operation", "unknown operation")),
        };
        fields(args, allowed)?;
        // The planted fault `pane-detached-gets-verbs` takes the pane the connection last named, as the agent API's
        // binding does, instead of the one its ancestry proved.
        // Every request proves the pane again: a program that left the pane's session after it connected (`setsid`)
        // is refused as one outside every pane is. The planted fault skips that check too.
        let detached_fault = faults::planted("pane-detached-gets-verbs");
        let pane = if detached_fault { self.connection_tab(connection) } else { self.connection_pane(connection) };
        let pane = pane
            .filter(|pane| detached_fault || self.connection_still_in(connection, pane))
            .ok_or_else(|| denied("this program runs in no pane of this server"))?;
        self.tab(&pane, true)?;
        // `current` (the command line's OLD) must name this pane's own session.
        if op == "session_rename_own"
            && let Some(current) = args.get("current").and_then(Value::as_str)
        {
            let s = self.0.0.lock().unwrap();
            let own = s.workspace.groups.iter().position(|g| g.layout.contains(&pane));
            if self.find_session(&s, current) != own || own.is_none() {
                return Err(denied("a pane may rename only its own session"));
            }
        }
        let mode = self.0.0.lock().unwrap().pane_door.effective();
        if mode == PaneCommands::Off {
            return Err(denied("pane_commands is \"off\""));
        }
        let verb = matches!(
            op,
            "session_list" | "session_rename_own" | "session_new" | "session_switch" | "session_detach_own"
        );
        if verb && mode == PaneCommands::AskEveryTime {
            self.verb_allowed_here(connection, &pane, op, args)?;
            let name = || self.0.1.policy.owner_label(args["name"].as_str().unwrap_or(""));
            let what = match op {
                "session_list" => "list the sessions".to_owned(),
                "session_rename_own" => format!("rename this session to {}", name()),
                "session_new" => format!("start the session {}", name()),
                "session_switch" => format!("switch this window to {}", name()),
                _ => "detach this window".to_owned(),
            };
            let text = format!("{} in this pane asks to {what}.", self.asker(connection));
            let kind = op.trim_start_matches("session_");
            let mut extra = json!({"name": args.get("name")});
            if op == "session_new" {
                // The card shows the command, masked like any text the window draws.
                let argv: Option<Vec<String>> = args.get("argv").and_then(Value::as_array).map(|argv| {
                    argv.iter().map(|word| self.0.1.policy.owner_label(word.as_str().unwrap_or(""))).collect()
                });
                extra["argv"] = json!(argv);
                extra["cwd"] = args.get("cwd").cloned().unwrap_or(Value::Null);
            }
            let card = self.card(connection, &pane, kind, extra);
            if !self.ask_on_pane(&pane, &text, card)? {
                return Err(denied("the window did not allow it"));
            }
        }
        match op {
            "session_list" => {
                let list = self.session_list(false);
                Ok(if faults::facts_to_panes() { self.session_list_facts(list) } else { list })
            }
            "session_rename_own" => self.tab_rename(&json!({"tab_id": pane, "name": args.get("name")})),
            "session_new" => self.pane_session_new(&pane, args),
            "session_switch" | "session_detach_own" => self.pane_move_window(&pane, op, args),
            "session_access" => self.pane_access(connection, &pane, mode),
            _ => self.pane_granted(&pane, op, args),
        }
    }

    /// Under `ask_every_time` a verb whose own condition fails is refused without a question.
    fn verb_allowed_here(&self, _connection: u64, pane: &str, op: &str, _args: &Value) -> Result<(), CoreError> {
        if matches!(op, "session_switch" | "session_detach_own") {
            self.focused_client(pane)?;
        }
        Ok(())
    }

    /// The client whose keyboard focus is in pane `pane` (its window's focus claim). The planted fault
    /// `no-focus-check` takes the last focused window whatever it focuses.
    fn focused_client(&self, pane: &str) -> Result<String, CoreError> {
        let claim = self.0.3.lock().map_err(|_| error("internal", "focus state unavailable"))?.clone();
        let (connection, focused) = claim.ok_or_else(|| denied("only the focused pane may switch its window"))?;
        if focused != pane && !faults::planted("no-focus-check") {
            return Err(denied("only the focused pane may switch its window"));
        }
        let s = self.0.0.lock().unwrap();
        Ok(s.clients_of_connection(connection))
    }

    /// `session_switch` and `session_detach_own`: the window whose focus is in `pane` moves to the named session, or
    /// gets `pane`'s session detached.
    fn pane_move_window(&self, pane: &str, op: &str, args: &Value) -> Result<Value, CoreError> {
        // The planted fault `unfocused-pane-moves-tab` pulls the session into the pane's window before the focus
        // check.
        if op == "session_switch" && faults::planted("unfocused-pane-moves-tab") {
            let mut s = self.0.0.lock().unwrap();
            if let Some(name) = args["name"].as_str()
                && let Some(index) = self.find_session(&s, name)
                && let Some(window) = Self::window_of_pane(&s, pane)
            {
                Self::pull_into_window(&mut s, index, &window);
            }
        }
        let client = self.focused_client(pane)?;
        let mut s = self.0.0.lock().unwrap();
        if op == "session_switch" {
            let name = string(args, "name")?;
            let index = self.find_session(&s, name).ok_or_else(|| error("not_found", format!("no session named {name}")))?;
            // A session in another window, open or closed, joins this pane's window first (D11).
            if let Some(window) = Self::window_of_pane(&s, pane) {
                Self::pull_into_window(&mut s, index, &window);
            }
            s.set_client_active(&client, index);
        } else {
            if !Self::sessions_settings(&s).detach_others {
                return Err(invalid("detached_window is \"never\""));
            }
            let index = s.workspace.groups.iter().position(|g| g.layout.contains(pane)).ok_or_else(|| error("not_found", "unknown pane"))?;
            s.detach_client(&client, index)?;
        }
        s.workspace.revision += 1;
        Self::view_moved(&mut s, &client);
        drop(s);
        self.apply_sizes();
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        Ok(json!({}))
    }

    /// `session_new` from a pane: within the minute's limit and never into the terminals kept for the owner; the new
    /// session is marked as started from `pane` and has agent access off.
    fn pane_session_new(&self, pane: &str, args: &Value) -> Result<Value, CoreError> {
        {
            let mut s = self.0.0.lock().unwrap();
            let limit = Self::terminal_limit(&s);
            let open = s.tabs.len();
            let door = &mut s.pane_door;
            while door.created.front().is_some_and(|at| at.elapsed() >= Duration::from_secs(60)) {
                door.created.pop_front();
            }
            if !faults::planted("pane-unbounded-new") {
                if door.created.len() >= NEW_PER_MINUTE {
                    return Err(error("resource_limit", "panes may start 8 sessions a minute"));
                }
                if open + KEPT_FOR_OWNER >= limit {
                    return Err(error("resource_limit", "the last 8 terminals are kept for the owner"));
                }
            }
            door.created.push_back(Instant::now());
        }
        let reply = self.session_new(args)?;
        if let Some(id) = reply["tab_id"].as_str() {
            let mut s = self.0.0.lock().unwrap();
            s.pane_door.started_from.insert(id.to_owned(), pane.to_owned());
            // What is started from a tab belongs where the user put that tab.
            let place = s.workspace.groups.iter().find(|group| group.layout.contains(pane)).and_then(|group| group.place.clone());
            if place.is_some()
                && let Some(group) = s.workspace.groups.iter_mut().find(|group| group.layout.contains(id))
            {
                group.place = place;
                s.workspace.revision += 1;
            }
            // The new session joins the window of the pane that asked for it.
            if let Some(window) = Self::window_of_pane(&s, pane) {
                Self::place_tab_in(&mut s, id, &window);
            }
        }
        Ok(reply)
    }

    /// `session_access`: asks the window for rights over `pane`'s session; the reply says whether it gave them.
    fn pane_access(&self, connection: u64, pane: &str, mode: PaneCommands) -> Result<Value, CoreError> {
        if !mode.grants() {
            return Err(denied(format!("pane_commands is \"{}\"", mode.name())));
        }
        let text = format!(
            "{} in this pane asks to read and type into the other panes of this session, split it and close its \
             panes. Anything else running in this pane gets the same rights.",
            self.asker(connection)
        );
        let card = self.card(connection, pane, "access", json!({}));
        if !self.ask_on_pane(pane, &text, card)? {
            return Ok(json!({"granted": false}));
        }
        let epoch = self.0.1.epoch.load(Ordering::Acquire);
        let mut s = self.0.0.lock().unwrap();
        let anchors = s
            .workspace
            .groups
            .iter()
            .find(|g| g.layout.contains(pane))
            .map(|g| g.layout.leaves().into_iter().filter(|leaf| leaf != pane).collect())
            .unwrap_or_default();
        s.pane_door.grants.insert(pane.to_owned(), Grant { anchors, epoch });
        drop(s);
        self.0.1.window_signal.notify();
        Ok(json!({"granted": true}))
    }

    /// The operations a grant allows, on a pane `target` of `pane`'s session other than `pane` itself.
    fn pane_granted(&self, pane: &str, op: &str, args: &Value) -> Result<Value, CoreError> {
        if !self.grant_holds(pane) {
            return Err(denied("this pane has no access to its session; ask with session_access"));
        }
        let target = string(args, "tab_id")?;
        let same = {
            let s = self.0.0.lock().unwrap();
            s.workspace.groups.iter().any(|g| g.layout.contains(pane) && g.layout.contains(target))
        };
        if !same {
            return Err(denied("outside this pane's session"));
        }
        if target == pane && !faults::planted("grant-own-input") {
            return Err(denied("a pane may not type into or close itself"));
        }
        match op {
            "session_screen" => {
                let snapshot = self.snapshot(target)?;
                let lines: Vec<String> = snapshot
                    .cells
                    .chunks(snapshot.cols.max(1))
                    .map(|row| row.iter().map(|cell| cell.ch).collect::<String>().trim_end().to_owned())
                    .collect();
                Ok(json!({"lines": lines}))
            }
            "session_send" => {
                let data = string(args, "data")?;
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .map_err(|_| invalid("data must be base64"))?;
                if bytes.len() > SEND_LIMIT {
                    return Err(error("resource_limit", "input exceeds 64 KiB"));
                }
                self.input(target, &bytes)?;
                Ok(json!({}))
            }
            "session_close" => self.request("close_tab", &json!({"tab_id": target}), true),
            _ => self.pane_split(target, args),
        }
    }

    /// `session_split`: a new pane beside `target`, running the user's shell in `target`'s folder.
    fn pane_split(&self, target: &str, args: &Value) -> Result<Value, CoreError> {
        let axis = match string(args, "direction")? {
            "right" => crate::layout::Axis::Columns,
            "down" => crate::layout::Axis::Rows,
            _ => return Err(invalid("direction must be \"right\" or \"down\"")),
        };
        let (rows, cols) = self.tab(target, true)?.terminal.lock().unwrap().size_cells();
        let cwd = self.owner_request("terminal_cwd", &json!({"tab_id": target}))?["cwd"]
            .as_str()
            .map(str::to_owned);
        let defaults = self.owner_request("shell_defaults", &json!({}))?;
        let cwd = cwd.or_else(|| defaults["home"].as_str().map(str::to_owned)).unwrap_or_else(|| "/".into());
        let id = {
            let mut s = self.0.0.lock().unwrap();
            let id = self.add_tab(&mut s, rows, cols, false)?;
            // add_tab gave it a tab of its own: move it into the target's tab instead.
            s.workspace.groups.retain(|g| !g.layout.contains(&id));
            let group = s
                .workspace
                .groups
                .iter_mut()
                .find(|g| g.layout.contains(target))
                .ok_or_else(|| error("not_found", "unknown pane"))?;
            let rect = crate::layout::Rect { col: 0, row: 0, cols: 1000, rows: 1000 };
            group.layout.split(target, id.clone(), axis, rect).map_err(invalid)?;
            s.workspace.revision += 1;
            id
        };
        self.0.1.workspace_signal.notify();
        self.0.1.window_signal.notify();
        if let Err(err) = self.request("run", &json!({"tab_id": id, "argv": defaults["argv"], "cwd": cwd}), true) {
            let _ = self.request("close_tab", &json!({"tab_id": id}), true);
            return Err(err);
        }
        Ok(json!({"tab_id": id}))
    }
}
