//! The side shell: commands behind a coding agent, or behind any program a pane runs (Marc, 2026-12-16, Y300 A to
//! Y303 A, D15 to D19 A, and 2026-12-17, Y314 A; the mockup `side-shell.html`).
//!
//! While a program runs in a pane, Ctrl+Shift+S opens a bar at the pane's foot with a shell of the pane's own, in the
//! program's folder: a second terminal of the session server (`side_shell_open`) that no agent can reach, list or
//! read. What it runs shows as blocks in a drawer above the bar (masked by the server, as an agent would see them),
//! which folds into a strip. Nothing of it reaches the program unless the person presses Send to agent (Paste into
//! pane when the program is not an agent), which pastes the command, a failed exit status and the masked output and
//! never presses Enter. While the side shell reads with echo
//! off (sudo's password) the field shows nothing and the keys go straight to the shell: never drawn, recorded, logged
//! or sent. Logging is off by default, a switch per pane, and writes the masked blocks only.

use std::collections::BTreeSet;
use std::io::Write as _;
use std::time::Duration;

use boltty_state::{
    field_paste::{COMMAND, paste},
    line_field::LineField,
};
use boltty_state::keys::Key;
use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Styled, Window, div, px,
};
use serde_json::{Value, json};

use super::{MainWindow, SCREEN, chord_of};
use crate::request_log;
use crate::{
    clipboard_text::{self, is_paste},
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    text_field::{self, TextField},
    tokens as t,
};

/// Control ids: the drawer's buttons, then two per block.
const SIDE_IDS: u32 = 9600;
const FOLD_ID: u32 = SIDE_IDS;
const OPEN_ID: u32 = SIDE_IDS + 1;
const DISMISS_ID: u32 = SIDE_IDS + 2;
const LOG_ID: u32 = SIDE_IDS + 3;
const SYNC_ID: u32 = SIDE_IDS + 4;
const STRIP_ID: u32 = SIDE_IDS + 5;
const BLOCK_IDS: u32 = SIDE_IDS + 10;
/// The drawer's controls and the blocks' buttons, as the record names their groups.
const GROUP: Group = Group::horizontal("side-shell");
const BLOCK_GROUP: Group = Group::horizontal("side-shell-block");
/// The folded strip's height (logical px), as the mockup draws it.
const FOLDED_HEIGHT: f32 = 30.0;
/// The drawer's height at most (logical px): the agent's terminal keeps the rest.
const DRAWER_MAX: f32 = 220.0;
/// How often an open side shell is looked at: its blocks, folder and whether it reads a password.
const POLL: Duration = Duration::from_millis(250);
/// The side shell's terminal: wide, so output is rarely wrapped before it becomes a block.
const SIDE_ROWS: u64 = 24;
const SIDE_COLS: u64 = 200;
/// The landmark of the bar's line, with what the record says of a field.
const LINE_LANDMARK: &str = "side-shell-input";
/// The words beside the hidden password field.
const SECRET_WORDS: &str = "Hidden \u{b7} not logged \u{b7} not sent";
/// Output lines a block shows (the last ones).
const OUTPUT_LINES: usize = 12;

/// One command the side shell ran, as the server gives it: masked.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SideBlock {
    id: String,
    command: String,
    output: String,
    exit_code: Option<i32>,
    complete: bool,
}

impl SideBlock {
    fn failed(&self) -> bool {
        self.complete && self.exit_code.is_some_and(|code| code != 0)
    }
}

/// What the server says about a side shell, read by the poll.
#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    blocks: Vec<SideBlock>,
    /// The side shell reads a line with echo off: a password.
    secret: bool,
    /// Its folder, and the agent's.
    cwd: Option<String>,
    agent_cwd: Option<String>,
    /// The pane's terminal takes a bracketed paste.
    bracketed: bool,
    /// A program runs in the pane (in its foreground, not its shell at a prompt).
    program: bool,
}

/// A pane's side shell in the window.
pub(super) struct SideShell {
    /// The server's id of the shell (`<pane>~side`).
    side: String,
    /// The bar is shown.
    open: bool,
    /// The drawer is folded into its strip.
    folded: bool,
    /// The pane's program (an agent or any other) has exited: only the folded strip stays, until Dismiss.
    agent_gone: bool,
    /// Per-pane logging (off by default).
    log: bool,
    /// The bar's field. A password never goes into it.
    text: TextField,
    /// The planted `side-shell-password-leaks`: what was typed during a password, shown.
    leaked: String,
    look: Look,
    /// The lines typed into the bar, as typed (the planted faults that skip the masker use them).
    sent: Vec<String>,
    /// Blocks already written to the log.
    logged: BTreeSet<String>,
    /// A password read was seen and not yet answered: the server sees the read only while the terminal is quiet,
    /// so while the person types it the bar keeps treating every key as part of the password, until Enter or until
    /// the command ends.
    secret_held: bool,
    focus: FocusHandle,
    /// The polling task; dropping it stops the poll.
    _poll: Option<gpui::Task<()>>,
}

/// What the last frame recorded, so a frame that draws less writes the rest absent.
#[derive(Default)]
pub(super) struct SideFrame {
    /// The pane whose side shell is recorded this frame, and the block landmarks written.
    pane: Option<String>,
    blocks: u32,
    last_blocks: u32,
    drawn_last: bool,
}

/// Whether a `close_info` reply names a process in the pane's foreground besides its shell (the side shell's own
/// processes, marked `side`, left out).
fn foreground_program(info: &Value) -> bool {
    info["members"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|member| member["foreground"] == true && member["side"] != true)
}

/// A word quoted for a POSIX shell.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// The block's text as Send to agent pastes it, and the log keeps it: the command, `exit N` when it failed, then the
/// output.
fn payload(command: &str, block: &SideBlock) -> String {
    let mut text = format!("$ {command}\n");
    if let Some(code) = block.exit_code.filter(|code| *code != 0) {
        text.push_str(&format!("exit {code}\n"));
    }
    text.push_str(block.output.trim_end_matches('\n'));
    text
}

/// Reads the blocks of a `list_blocks` reply.
fn read_blocks(reply: &Value) -> Vec<SideBlock> {
    reply["blocks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|block| {
            Some(SideBlock {
                id: block["block_id"].as_str()?.to_owned(),
                command: block["command"].as_str().unwrap_or_default().to_owned(),
                output: block["output"].as_str().unwrap_or_default().to_owned(),
                exit_code: block["exit_code"].as_i64().map(|code| code as i32),
                complete: block["complete"] == true,
            })
        })
        // A prompt that ran nothing is no block.
        .filter(|block| !block.command.trim().is_empty())
        .collect()
}

/// The side shell's log file for a pane, its folder made private.
fn log_file(pane: &str) -> Option<std::path::PathBuf> {
    let folder = boltty_state::platform::state_folder()?.join("side-shell");
    std::fs::create_dir_all(&folder).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    let name: String = pane.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    Some(folder.join(format!("{name}.log")))
}

/// Appends text to a log file readable by its owner alone.
fn append_log(path: &std::path::Path, text: &str) {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    if let Ok(mut file) = options.open(path) {
        let _ = writeln!(file, "{text}");
    }
}

impl MainWindow {
    /// Whether pane `id` runs an agent the side shell may sit behind: a terminal agent tool or an ACP agent's view,
    /// with AI features on.
    fn side_agent(&self, id: &str, cx: &gpui::App) -> bool {
        if self.post_ai {
            return false;
        }
        self.status.agent.panes.contains_key(id) || self.shows_agent(id, cx)
    }

    /// Whether a program runs in pane `id`'s foreground, rather than its shell at a prompt: the test the close
    /// question uses (`close_info`), its side shell's own processes left out. Asked of the server, so only on a key.
    fn side_program_runs(&self, id: &str) -> bool {
        request_log::exchange(&self.client, 3, "close_info", &json!({"tab_id": id}))
            .ok()
            .is_some_and(|info| foreground_program(&info))
    }

    /// Whether the side shell may open over pane `id`: an agent runs there (with AI features on), or any other
    /// program (Marc, Y314 A); never over a shell at its prompt. The planted `side-shell-missing` opens it nowhere,
    /// `side-shell-agent-only` only over an agent, and `side-shell-opens-at-prompt` over a shell at its prompt too.
    fn side_shell_allowed(&self, id: &str, cx: &gpui::App) -> bool {
        let faults = self.kit.record().faults();
        if faults.is("side-shell-missing") {
            return false;
        }
        if faults.is("side-shell-opens-at-prompt") {
            return true;
        }
        if faults.is("side-shell-agent-only") {
            return self.side_agent(id, cx);
        }
        self.side_agent(id, cx) || self.side_program_runs(id)
    }

    /// The pane the keyboard belongs to: the focused one, or the active tab's focus while the side bar has it.
    fn side_target(&self, window: &Window, cx: &gpui::App) -> Option<String> {
        if let Some((pane, _)) = self
            .side_shells
            .iter()
            .find(|(_, shell)| shell.focus.is_focused(window))
        {
            return Some(pane.clone());
        }
        // The pane with the keyboard; when it runs no agent, the active tab's focused pane (they differ for a moment
        // after a pane closes, before the keyboard follows).
        let focused = self.focused_pane(window, cx);
        let workspace = self
            .workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.focus.clone());
        match (focused, workspace) {
            (Some(focused), Some(workspace))
                if !self.side_agent(&focused, cx) && !self.side_shells.contains_key(&focused) =>
            {
                Some(workspace)
            }
            (focused, workspace) => focused.or(workspace),
        }
    }

    /// Ctrl+Shift+S: over a running program (an agent or any other), opens the side shell with the keyboard in its
    /// bar; with the bar open elsewhere, gives it the keyboard; with the keyboard in it, hides it (a running command
    /// goes on, D18 A). At a shell prompt it does nothing.
    pub(super) fn toggle_side_shell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.side_target(window, cx) else {
            return;
        };
        // An agent started a moment ago may not be in the window's last look yet: the server is asked now.
        if !self.side_agent(&pane, cx)
            && !self.post_ai
            && let Ok(look) = request_log::exchange(&self.client, 3, "look_state", &json!({}))
        {
            self.status.agent = super::agent_fallback::read_agent_look(&look);
            self.status_rev = self.status_rev.wrapping_add(1);
        }
        // A side shell already open over the pane answers the key whatever runs there now.
        let open = self
            .side_shells
            .get(&pane)
            .is_some_and(|shell| shell.open && !shell.agent_gone);
        if !open && !self.side_shell_allowed(&pane, cx) {
            return;
        }
        if let Some(shell) = self.side_shells.get_mut(&pane)
            && shell.open
            && !shell.agent_gone
        {
            if shell.focus.is_focused(window) {
                shell.open = false;
                // The planted `side-shell-hide-kills` ends the running command with the bar.
                if self.kit.record().faults().is("side-shell-hide-kills") {
                    let _ = self.client.input(&shell.side, b"\x03");
                }
                self.focus_pane(&pane, window, cx);
            } else {
                let focus = shell.focus.clone();
                window.focus(&focus, cx);
            }
            cx.notify();
            return;
        }
        self.open_side_shell(&pane, window, cx);
    }

    /// Opens pane `pane`'s side shell (started on the server the first time, in the agent's folder) with the
    /// keyboard in its bar.
    fn open_side_shell(&mut self, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(shell) = self.side_shells.get_mut(pane) {
            shell.open = true;
            shell.agent_gone = false;
            let focus = shell.focus.clone();
            window.focus(&focus, cx);
            cx.notify();
            return;
        }
        let defaults = request_log::exchange(&self.client, 3, "shell_defaults", &json!({}))
            .unwrap_or_default();
        let argv = defaults["argv"].clone();
        let cwd =
            request_log::exchange(&self.client, 3, "side_shell_cwds", &json!({"tab_id": pane}))
                .ok()
                .and_then(|cwds| cwds["agent"].as_str().map(str::to_owned))
                .or_else(|| {
                    request_log::exchange(&self.client, 3, "terminal_cwd", &json!({"tab_id": pane}))
                        .ok()
                        .and_then(|reply| reply["cwd"].as_str().map(str::to_owned))
                })
                .or_else(|| defaults["home"].as_str().map(str::to_owned));
        let opened = request_log::exchange(
            &self.client,
            3,
            "side_shell_open",
            &json!({"tab_id": pane, "argv": argv, "cwd": cwd, "rows": SIDE_ROWS, "cols": SIDE_COLS}),
        );
        let side = match opened {
            Ok(reply) => reply["side_id"].as_str().unwrap_or_default().to_owned(),
            Err(error) => {
                self.notice = Some(format!("Side shell: {}", error.message));
                cx.notify();
                return;
            }
        };
        let focus = cx.focus_handle();
        let log = self
            .kit
            .record()
            .faults()
            .is("side-shell-log-on-by-default");
        let poll = self.side_poll(pane.to_owned(), side.clone(), cx);
        self.side_shells.insert(
            pane.to_owned(),
            SideShell {
                side,
                open: true,
                folded: false,
                agent_gone: false,
                log,
                text: TextField::new(LineField::new(COMMAND)),
                leaked: String::new(),
                // It opened over a running program; the first look says whether it still runs.
                look: Look {
                    program: true,
                    ..Look::default()
                },
                sent: Vec::new(),
                logged: BTreeSet::new(),
                secret_held: false,
                focus: focus.clone(),
                _poll: Some(poll),
            },
        );
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Looks at a side shell every `POLL` while it lives: its blocks, folder, password reads and the agent's
    /// bracketed paste. The window draws again only when one of them changed.
    fn side_poll(&self, pane: String, side: String, cx: &mut Context<Self>) -> gpui::Task<()> {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let (pane_id, side_id, client) = (pane.clone(), side.clone(), client.clone());
                let look = cx
                    .background_executor()
                    .spawn(async move {
                        let blocks = client.request(
                            "list_blocks",
                            &json!({"tab_id": side_id, "limit": 64}),
                            true,
                        );
                        let input = client.exchange(4, "input_state", &json!({"tab_id": side_id}));
                        let cwds =
                            client.exchange(3, "side_shell_cwds", &json!({"tab_id": pane_id}));
                        let agent = client.exchange(4, "input_state", &json!({"tab_id": pane_id}));
                        let info = client.exchange(3, "close_info", &json!({"tab_id": pane_id}));
                        let blocks = blocks.ok()?;
                        let input = input.unwrap_or_default();
                        let cwds = cwds.unwrap_or_default();
                        let line = &input["line_read"];
                        Some(Look {
                            blocks: read_blocks(&blocks),
                            secret: line["canonical"] == true && line["echo"] == false,
                            cwd: cwds["side"].as_str().map(str::to_owned),
                            agent_cwd: cwds["agent"].as_str().map(str::to_owned),
                            bracketed: agent.is_ok_and(|agent| agent["bracketed_paste"] == true),
                            program: info.is_ok_and(|info| foreground_program(&info)),
                        })
                    })
                    .await;
                let keep = this
                    .update(cx, |this, cx| match look {
                        Some(look) => this.side_looked(&pane, look, cx),
                        // The server no longer has it (its pane closed): the window forgets it.
                        None => {
                            this.side_shells.remove(&pane);
                            cx.notify();
                            false
                        }
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
                cx.background_executor().timer(POLL).await;
            }
        })
    }

    /// A poll's look at a side shell: kept, logged, followed by the planted auto-cd; draws again when it changed.
    /// False once the side shell is gone from the window.
    fn side_looked(&mut self, pane: &str, look: Look, cx: &mut Context<Self>) -> bool {
        let faults = self.kit.record().faults();
        let Some(shell) = self.side_shells.get_mut(pane) else {
            return false;
        };
        // Logging: each finished block once, masked (the planted `side-shell-log-unmasked` writes the command as
        // typed). Typed keys are never logged.
        if shell.log {
            let finished: Vec<(usize, SideBlock)> = look
                .blocks
                .iter()
                .enumerate()
                .filter(|(_, block)| block.complete && !shell.logged.contains(&block.id))
                .map(|(at, block)| (at, block.clone()))
                .collect();
            if !finished.is_empty()
                && let Some(path) = log_file(pane)
            {
                for (at, block) in finished {
                    let command = if faults.is("side-shell-log-unmasked") {
                        shell
                            .sent
                            .get(at)
                            .cloned()
                            .unwrap_or_else(|| block.command.clone())
                    } else {
                        block.command.clone()
                    };
                    append_log(&path, &payload(&command, &block));
                    shell.logged.insert(block.id.clone());
                }
            }
        } else {
            // Blocks that finished while logging was off are never written later.
            shell.logged.extend(
                look.blocks
                    .iter()
                    .filter(|block| block.complete)
                    .map(|block| block.id.clone()),
            );
        }
        // The planted `side-shell-auto-cd` follows the agent's folder without asking.
        if faults.is("side-shell-auto-cd")
            && let (Some(side), Some(agent)) = (&look.cwd, &look.agent_cwd)
            && side != agent
            && !look.secret
        {
            let _ = self
                .client
                .input(&shell.side, format!("cd -- {}\r", quoted(agent)).as_bytes());
        }
        let mut look = look;
        let running = look.blocks.last().is_some_and(|block| !block.complete);
        if look.secret {
            if !shell.look.secret {
                shell.text.forget();
            }
            shell.secret_held = true;
        } else if shell.secret_held && running {
            look.secret = true;
        } else {
            shell.secret_held = false;
        }
        if shell.look != look {
            shell.look = look;
            cx.notify();
        }
        true
    }

    /// Gives the keyboard to pane `pane`'s terminal.
    fn focus_pane(&self, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((entity, ..)) = self.panes.get(pane) {
            let handle = entity.read(cx).focus_handle().clone();
            window.focus(&handle, cx);
        }
    }

    /// A key while the side bar has the keyboard: typed text, Backspace, Enter runs the line, Esc gives the keyboard
    /// back to the agent, Ctrl+C interrupts the side shell's command. During a password read every key goes straight
    /// to the shell and nothing is kept.
    fn side_typed(
        &mut self,
        pane: &str,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let faults = self.kit.record().faults();
        let Some(shell) = self.side_shells.get_mut(pane) else {
            return;
        };
        if !shell.focus.is_focused(window) {
            return;
        }
        let secret = shell.look.secret;
        let side = shell.side.clone();
        let chord = chord_of(&event.keystroke);
        // The bar's own keys are Enter and Escape, and Ctrl+C with nothing selected, which the field leaves alone.
        if !secret
            && !chord.is_some_and(|chord| matches!(chord.key, Key::Enter | Key::Escape))
            && let Some(told) = shell.text.clone().key(event, cx)
        {
            self.field_told(told, cx);
            cx.stop_propagation();
            return;
        }
        let Some(chord) = chord else {
            if !secret {
                return;
            }
            let modifiers = &event.keystroke.modifiers;
            let Some(text) = event
                .keystroke
                .key_char
                .clone()
                .filter(|_| !modifiers.control && !modifiers.alt)
            else {
                return;
            };
            let _ = self.client.input(&side, text.as_bytes());
            if faults.is("side-shell-password-leaks") {
                shell.leaked.push_str(&text);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        };
        let plain = !chord.mods.ctrl && !chord.mods.alt;
        match chord.key {
            // Never a line break, so a paste does not answer a password.
            _ if secret && is_paste(chord) => {
                let mut typed = String::new();
                let outcome = paste(&mut typed, &mut false, &clipboard_text::read(cx), &COMMAND);
                if outcome == Ok(true) {
                    if faults.is("side-shell-password-leaks") {
                        shell.leaked.push_str(&typed);
                    }
                    // The planted `side-shell-paste-answers` presses Enter after a pasted password.
                    if faults.is("side-shell-paste-answers") {
                        typed.push('\r');
                    }
                    let _ = self.client.input(&side, typed.as_bytes());
                }
                self.paste_outcome(outcome, cx);
            }
            Key::Enter if plain && !chord.mods.shift => {
                if secret {
                    let _ = self.client.input(&side, b"\r");
                    shell.leaked.clear();
                    // The answer is sent: the next look says whether another password is asked.
                    shell.secret_held = false;
                    shell.look.secret = false;
                } else {
                    let line = shell.text.text();
                    shell.text.set("");
                    // The planted `side-shell-runs-in-agent` types the line into the agent's terminal instead.
                    let target = if faults.is("side-shell-runs-in-agent") {
                        pane.to_owned()
                    } else {
                        side.clone()
                    };
                    let _ = self.client.input(&target, format!("{line}\r").as_bytes());
                    if !line.trim().is_empty() {
                        shell.sent.push(line);
                    }
                    shell.folded = false;
                }
            }
            Key::Escape => {
                let pane = pane.to_owned();
                self.focus_pane(&pane, window, cx);
            }
            Key::Char('c') if chord.mods.ctrl && !chord.mods.shift && !chord.mods.alt => {
                let _ = self.client.input(&side, b"\x03");
                // The planted `side-shell-sigint-hits-agent` interrupts the agent too.
                if faults.is("side-shell-sigint-hits-agent") {
                    let _ = self.client.input(pane, b"\x03");
                }
            }
            _ if !secret => return,
            Key::Backspace => {
                let _ = self.client.input(&side, b"\x7f");
                shell.leaked.pop();
            }
            _ => match event.keystroke.key_char.clone().filter(|_| plain) {
                Some(text) => {
                    let _ = self.client.input(&side, text.as_bytes());
                    if faults.is("side-shell-password-leaks") {
                        shell.leaked.push_str(&text);
                    }
                }
                None => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Send to agent (or Paste into pane) on block `at` of pane `pane`'s side shell: one bracketed paste into the
    /// pane's terminal, never Enter, or the text into an ACP agent's prompt box without sending it.
    fn side_send(&mut self, pane: &str, at: usize, cx: &mut Context<Self>) {
        if !self.side_send_enabled(pane, cx) {
            return;
        }
        let faults = self.kit.record().faults();
        let Some(shell) = self.side_shells.get(pane) else {
            return;
        };
        let Some(block) = shell.look.blocks.get(at) else {
            return;
        };
        // The planted `side-shell-send-unmasked` sends the command as it was typed.
        let command = if faults.is("side-shell-send-unmasked") {
            shell
                .sent
                .get(at)
                .cloned()
                .unwrap_or_else(|| block.command.clone())
        } else {
            block.command.clone()
        };
        let text = payload(&command, block);
        if self.side_agent(pane, cx) && self.shows_agent(pane, cx) {
            if let Some((entity, ..)) = self.panes.get(pane) {
                let submit = faults.is("side-shell-acp-submits");
                entity.update(cx, |pane, cx| pane.agent_prompt_insert(text, submit, cx));
            }
            return;
        }
        let mut bytes = b"\x1b[200~".to_vec();
        bytes.extend_from_slice(text.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
        bytes.extend_from_slice(b"\x1b[201~");
        // The planted `side-shell-send-presses-enter` presses Enter after the paste into an agent, and
        // `side-shell-paste-presses-enter` after Paste into pane.
        let agent = self.side_agent(pane, cx);
        if (agent && faults.is("side-shell-send-presses-enter"))
            || (!agent && faults.is("side-shell-paste-presses-enter"))
        {
            bytes.push(b'\r');
        }
        let _ = self.client.input(pane, &bytes);
    }

    /// Whether Send to agent may paste now: not during a password read, not while the agent's question bar shows
    /// (the planted `side-shell-send-during-question` lets it), and only into a terminal that takes a bracketed
    /// paste (an ACP agent's prompt box always takes it).
    fn side_send_enabled(&self, pane: &str, cx: &gpui::App) -> bool {
        let Some(shell) = self.side_shells.get(pane) else {
            return false;
        };
        if shell.look.secret || shell.agent_gone {
            return false;
        }
        let asking = self.side_agent(pane, cx)
            && self
                .shown_question()
                .is_some_and(|question| question.pane == pane);
        if asking
            && !self
                .kit
                .record()
                .faults()
                .is("side-shell-send-during-question")
        {
            return false;
        }
        (self.side_agent(pane, cx) && self.shows_agent(pane, cx)) || shell.look.bracketed
    }

    /// The agent left pane `pane`: its side shell's drawer stays as a folded strip until Dismiss (D19 A; the planted
    /// `side-shell-closes-on-agent-exit` closes it at once).
    pub(super) fn side_shells_follow_agents(&mut self, cx: &mut Context<Self>) {
        let gone: Vec<String> = self
            .side_shells
            .iter()
            .filter(|(pane, shell)| {
                !shell.agent_gone
                    && !shell.look.program
                    && !self.status.agent.panes.contains_key(*pane)
                    && !self.shows_agent(pane, cx)
            })
            .map(|(pane, _)| pane.clone())
            .collect();
        for pane in gone {
            if self
                .kit
                .record()
                .faults()
                .is("side-shell-closes-on-agent-exit")
            {
                self.dismiss_side_shell(&pane, cx);
                continue;
            }
            if let Some(shell) = self.side_shells.get_mut(&pane) {
                shell.agent_gone = true;
                shell.open = false;
                shell.folded = true;
            }
            cx.notify();
        }
    }

    /// Folds every open side shell's drawer (the planted `side-shell-steals-split` does this for Ctrl+Shift+D).
    /// True when one was folded.
    pub(super) fn fold_side_shells(&mut self, cx: &mut Context<Self>) -> bool {
        let mut folded = false;
        for shell in self
            .side_shells
            .values_mut()
            .filter(|shell| shell.open && !shell.folded)
        {
            shell.folded = true;
            folded = true;
        }
        if folded {
            cx.notify();
        }
        folded
    }

    /// Dismiss: the side shell ends and its strip goes.
    fn dismiss_side_shell(&mut self, pane: &str, cx: &mut Context<Self>) {
        if self.side_shells.remove(pane).is_some() {
            let _ = request_log::exchange(
                &self.client,
                3,
                "side_shell_close",
                &json!({"tab_id": pane}),
            );
            cx.notify();
        }
    }

    /// The strip's Shell button over pane `id`: the side shell's bar shown (checked) or not; "Shell · running" while
    /// it is hidden with a command running (D18 A).
    pub(super) fn side_shell_strip_button(
        &self,
        id: &str,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.kit.record().faults().is("side-shell-missing") || !self.side_agent(id, cx) {
            return None;
        }
        let shell = self.side_shells.get(id);
        let open = shell.is_some_and(|shell| shell.open);
        let running = shell.is_some_and(|shell| {
            shell
                .look
                .blocks
                .last()
                .is_some_and(|block| !block.complete)
        });
        let label = if running && !open {
            "Shell \u{b7} running"
        } else {
            "Shell"
        };
        let mut fields = serde_json::Map::new();
        fields.insert("running".into(), json!(running));
        let me = cx.entity().downgrade();
        let pane = id.to_owned();
        let button = Control::new(Kind::Button, STRIP_ID + index * 1000, label)
            .height(t::TAB_HEIGHT)
            .checked(open)
            .fields(fields)
            .group(crate::pane::agent::STRIP_GROUP)
            .on_click(move |window, cx| {
                let pane = pane.clone();
                let _ = me.update(cx, |this, cx| match this.side_shells.get_mut(&pane) {
                    Some(shell) if shell.open => {
                        shell.open = false;
                        this.focus_pane(&pane, window, cx);
                        cx.notify();
                    }
                    _ => this.open_side_shell(&pane, window, cx),
                });
            });
        Some(self.kit.build(SCREEN, button, window, cx))
    }

    /// Pane `id`'s side shell at its foot: the drawer (or its folded strip) and the bar; None when it has none shown.
    pub(super) fn side_shell(
        &self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let shell = self.side_shells.get(id)?;
        if !shell.open && !shell.agent_gone {
            return None;
        }
        let faults = self.kit.record().faults();
        let record = self.kit.record();
        // One side shell is recorded a frame: the first drawn.
        let recorded = {
            let mut frame = self.side_frame.borrow_mut();
            if frame.pane.is_none() {
                frame.pane = Some(id.to_owned());
                true
            } else {
                frame.pane.as_deref() == Some(id)
            }
        };
        let colors = &self.colors;
        let muted = paint(colors.muted_foreground, 1.0);
        let me = cx.entity().downgrade();
        let pane_field = |mut fields: serde_json::Map<String, Value>| {
            fields.insert("pane".into(), json!(id));
            fields
        };
        let blocks = &shell.look.blocks;
        let last_exit = blocks
            .iter()
            .rev()
            .find(|block| block.failed())
            .and_then(|block| block.exit_code);
        let count = match blocks.len() {
            1 => "1 block".to_owned(),
            n => format!("{n} blocks"),
        };
        let mut column = div().flex_none().flex().flex_col().w_full();
        let hair = t::hairline(window.scale_factor());
        let divider = || {
            div()
                .flex_none()
                .w_full()
                .h(px(hair))
                .bg(paint(colors.border, 1.0))
        };

        if shell.folded {
            // The folded strip: the count and the last failure, Open drawer, and Dismiss once the agent has gone.
            let summary = match last_exit {
                Some(code) => format!("{count} \u{b7} last: exit {code}"),
                None => count.clone(),
            };
            let height = if faults.is("side-shell-fold-broken") {
                FOLDED_HEIGHT + 1.0
            } else {
                FOLDED_HEIGHT
            };
            let open_me = me.clone();
            let open_pane = id.to_owned();
            let open = Control::new(Kind::Button, OPEN_ID, "Open drawer")
                .height(22.0)
                .group(GROUP)
                .on_click(move |_, cx| {
                    let pane = open_pane.clone();
                    let _ = open_me.update(cx, |this, cx| {
                        if let Some(shell) = this.side_shells.get_mut(&pane) {
                            shell.folded = false;
                            cx.notify();
                        }
                    });
                });
            let mut strip = div()
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .h(px(height))
                .px(px(t::PANE_PADDING))
                .bg(paint(colors.card, 1.0))
                .font_family(interface_font())
                .text_size(px(t::TEXT_STATUS))
                .text_color(muted)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .child(summary.clone()),
                )
                .child(self.kit.build(SCREEN, open, window, cx));
            if shell.agent_gone {
                let dismiss_me = me.clone();
                let dismiss_pane = id.to_owned();
                let dismiss = Control::new(Kind::Button, DISMISS_ID, "Dismiss")
                    .height(22.0)
                    .group(GROUP)
                    .on_click(move |_, cx| {
                        let pane = dismiss_pane.clone();
                        let _ =
                            dismiss_me.update(cx, |this, cx| this.dismiss_side_shell(&pane, cx));
                    });
                strip = strip.child(self.kit.build(SCREEN, dismiss, window, cx));
            }
            // A click on the strip itself opens the drawer too.
            let unfold_me = me.clone();
            let unfold_pane = id.to_owned();
            let strip = strip.on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let pane = unfold_pane.clone();
                let _ = unfold_me.update(cx, |this, cx| {
                    if let Some(shell) = this.side_shells.get_mut(&pane)
                        && !shell.agent_gone
                    {
                        shell.folded = false;
                        cx.notify();
                    }
                });
            });
            if recorded {
                record.set_landmark_fields(
                    "side-shell-folded",
                    0,
                    pane_field(serde_json::Map::new()),
                );
            }
            let strip = strip.children(
                recorded.then(|| record.landmark_with_text("side-shell-folded", 0, summary)),
            );
            column = column.child(divider()).child(strip);
            if recorded {
                record.landmark_absent("side-shell-drawer", 0);
                self.side_blocks_absent(0);
            }
        } else {
            column = column
                .child(divider())
                .child(self.side_drawer(id, shell, recorded, &count, window, cx));
            if recorded {
                record.landmark_absent("side-shell-folded", 0);
            }
        }
        if shell.open && !shell.agent_gone {
            column = column
                .child(divider())
                .child(self.side_bar(id, shell, recorded, window, cx));
        } else if recorded {
            record.landmark_absent("side-shell-bar", 0);
            record.landmark_absent("side-shell-secret", 0);
            record.landmark_absent("side-shell-secret-input", 0);
            record.landmark_absent(LINE_LANDMARK, 0);
        }
        Some(column.into_any_element())
    }

    /// The drawer: Fold, the Log switch, Sync folder while the agent is in another folder, and the blocks.
    fn side_drawer(
        &self,
        id: &str,
        shell: &SideShell,
        recorded: bool,
        count: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let faults = self.kit.record().faults();
        let record = self.kit.record();
        let colors = &self.colors;
        let muted = paint(colors.muted_foreground, 1.0);
        let me = cx.entity().downgrade();
        let fold_me = me.clone();
        let fold_pane = id.to_owned();
        let fold = Control::new(Kind::Button, FOLD_ID, "Fold")
            .height(22.0)
            .group(GROUP)
            .on_click(move |_, cx| {
                let pane = fold_pane.clone();
                let _ = fold_me.update(cx, |this, cx| {
                    if let Some(shell) = this.side_shells.get_mut(&pane) {
                        shell.folded = true;
                        cx.notify();
                    }
                });
            });
        let log_me = me.clone();
        let log_pane = id.to_owned();
        let log = Control::new(
            Kind::Switch,
            LOG_ID,
            if shell.log { "Log: masked" } else { "Log: off" },
        )
        .checked(shell.log)
        .group(GROUP)
        .on_click(move |_, cx| {
            let pane = log_pane.clone();
            let _ = log_me.update(cx, |this, cx| {
                if let Some(shell) = this.side_shells.get_mut(&pane) {
                    shell.log = !shell.log;
                    cx.notify();
                }
            });
        });
        let mut header = div()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .px(px(t::PANE_PADDING))
            .py(px(t::SPACE_4))
            .font_family(interface_font())
            .text_size(px(t::TEXT_STATUS))
            .text_color(muted)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(count.to_owned()),
            );
        // Sync folder (D16 A): the side shell stays where it is until asked.
        let differs = match (&shell.look.cwd, &shell.look.agent_cwd) {
            (Some(side), Some(agent)) => side != agent,
            _ => false,
        };
        if differs && !faults.is("side-shell-auto-cd") {
            let sync_me = me.clone();
            let sync_pane = id.to_owned();
            let sync = Control::new(Kind::Button, SYNC_ID, "Sync folder")
                .height(22.0)
                .group(GROUP)
                .on_click(move |_, cx| {
                    let pane = sync_pane.clone();
                    let _ = sync_me.update(cx, |this, cx| {
                        if let Some(shell) = this.side_shells.get(&pane)
                            && let Some(agent) = shell.look.agent_cwd.clone()
                        {
                            let _ = this.client.input(
                                &shell.side,
                                format!("cd -- {}\r", quoted(&agent)).as_bytes(),
                            );
                            cx.notify();
                        }
                    });
                });
            header = header.child(self.kit.build(SCREEN, sync, window, cx));
        }
        header = header
            .child(self.kit.build(SCREEN, log, window, cx))
            .child(self.kit.build(SCREEN, fold, window, cx));
        let send_enabled = self.side_send_enabled(id, cx);
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_6))
            .px(px(t::PANE_PADDING));
        let shown = shell.look.blocks.len();
        // The newest blocks fit the drawer; older ones scroll out of it at the top.
        for (at, block) in shell.look.blocks.iter().enumerate() {
            list = list.child(self.side_block(id, at, block, recorded, send_enabled, window, cx));
        }
        if recorded {
            self.side_blocks_absent(shown as u32);
            let mut fields = serde_json::Map::new();
            fields.insert("pane".into(), json!(id));
            record.set_landmark_fields("side-shell-drawer", 0, fields);
        }
        div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .max_h(px(DRAWER_MAX))
            .overflow_hidden()
            .bg(paint(colors.card, 1.0))
            // The blocks above, the drawer's own controls at its foot: they stay put above the bar as blocks come.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .pt(px(t::SPACE_6))
                    .child(list),
            )
            .child(header)
            .children(
                recorded
                    .then(|| record.landmark_with_text("side-shell-drawer", 0, count.to_owned())),
            )
            .into_any_element()
    }

    /// One block: the command, its state, the last lines of its output, Stop while it runs and Send to agent.
    #[allow(clippy::too_many_arguments)]
    fn side_block(
        &self,
        id: &str,
        at: usize,
        block: &SideBlock,
        recorded: bool,
        send_enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let record = self.kit.record();
        let colors = &self.colors;
        let muted = paint(colors.muted_foreground, 1.0);
        let me = cx.entity().downgrade();
        let running = !block.complete;
        let meta = if running {
            "running".to_owned()
        } else {
            match block.exit_code {
                Some(0) | None => "exit 0".to_owned(),
                Some(code) => format!("exit {code}"),
            }
        };
        let lines: Vec<&str> = block.output.lines().collect();
        let tail = lines[lines.len().saturating_sub(OUTPUT_LINES)..].join("\n");
        let at_id = (at as u32).min(150);
        let mut buttons = div().flex().gap(px(t::SPACE_6));
        if running {
            let stop_me = me.clone();
            let stop_pane = id.to_owned();
            let stop = Control::new(Kind::Button, BLOCK_IDS + 2 * at_id, "Stop")
                .height(22.0)
                .group(BLOCK_GROUP)
                .on_click(move |_, cx| {
                    let pane = stop_pane.clone();
                    let _ = stop_me.update(cx, |this, _| {
                        if let Some(shell) = this.side_shells.get(&pane) {
                            let _ = this.client.input(&shell.side, b"\x03");
                        }
                    });
                });
            buttons = buttons.child(self.kit.build(SCREEN, stop, window, cx));
        }
        let send_me = me.clone();
        let send_pane = id.to_owned();
        let mut fields = serde_json::Map::new();
        fields.insert("disabled".into(), json!(!send_enabled));
        // Send to agent over an agent; over any other program the same paste reads Paste into pane (Y314 A; the
        // planted `side-shell-label-says-agent` keeps Send to agent there).
        let label = if self.side_agent(id, cx)
            || self.kit.record().faults().is("side-shell-label-says-agent")
        {
            "Send to agent"
        } else {
            "Paste into pane"
        };
        let send = Control::new(Kind::Button, BLOCK_IDS + 2 * at_id + 1, label)
            .height(22.0)
            .enabled(send_enabled)
            .fields(fields)
            .group(BLOCK_GROUP)
            .on_click(move |_, cx| {
                let pane = send_pane.clone();
                let _ = send_me.update(cx, |this, cx| this.side_send(&pane, at, cx));
            });
        buttons = buttons.child(self.kit.build(SCREEN, send, window, cx));
        let text = format!(
            "$ {}\n{meta}\n{}",
            block.command,
            block.output.trim_end_matches('\n')
        );
        if recorded {
            let mut fields = serde_json::Map::new();
            fields.insert("pane".into(), json!(id));
            fields.insert(
                "exit_code".into(),
                json!(block.exit_code.filter(|_| block.complete)),
            );
            fields.insert("running".into(), json!(running));
            fields.insert("failed".into(), json!(block.failed()));
            record.set_landmark_fields("side-shell-block", at as u32, fields);
        }
        let failed = block.failed();
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_2))
            .p(px(t::SPACE_6))
            .rounded(px(t::RADIUS_MEDIUM))
            .border(px(t::hairline(window.scale_factor())))
            .border_color(paint(if failed { colors.err } else { colors.border }, 1.0))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(t::SPACE_8))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .font_family(self.text.family.clone())
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(paint(colors.foreground, 1.0))
                            .child(format!("$ {}", block.command)),
                    )
                    .child(div().flex_none().text_color(muted).child(meta))
                    .child(buttons),
            )
            .children((!tail.is_empty()).then(|| {
                div()
                    .font_family(self.text.family.clone())
                    .text_color(paint(colors.foreground, 1.0))
                    .child(tail)
            }))
            .children(
                recorded.then(|| record.landmark_with_text("side-shell-block", at as u32, text)),
            )
            .into_any_element()
    }

    /// Writes the block landmarks from `from` on absent, as many as the last frame wrote.
    fn side_blocks_absent(&self, from: u32) {
        let mut frame = self.side_frame.borrow_mut();
        let record = self.kit.record();
        for index in from..frame.last_blocks.max(from) {
            record.landmark_absent("side-shell-block", index);
        }
        frame.blocks = from;
    }

    /// The bar: the side shell's folder and its field; while it reads a password, the badge and an empty field.
    fn side_bar(
        &self,
        id: &str,
        shell: &SideShell,
        recorded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let faults = self.kit.record().faults();
        let record = self.kit.record();
        let colors = &self.colors;
        let muted = paint(colors.muted_foreground, 1.0);
        let focused = shell.focus.is_focused(window);
        let secret = shell.look.secret;
        // The folder as the pane's own folder chip names it: "~" for the home folder (the planted
        // `side-folder-full-path` writes it in full).
        let cwd = shell.look.cwd.clone().unwrap_or_default();
        let cwd = if faults.is("side-folder-full-path") {
            cwd
        } else {
            let home = self.home_folder();
            boltty_state::blocks::home_short(&cwd, home.as_deref())
        };
        // During a password the field shows nothing (the planted `side-shell-password-leaks` shows what was typed).
        let leaked = if faults.is("side-shell-password-leaks") {
            shell.leaked.clone()
        } else {
            String::new()
        };
        let line = if secret {
            div().child(leaked.clone()).into_any_element()
        } else {
            let look = text_field::Look {
                landmark: recorded.then_some(LINE_LANDMARK),
                placeholder: (!focused)
                    .then(|| ("Run a command beside the agent".into(), colors.muted_foreground)),
                ..text_field::Look::new("side-shell", super::SCREEN, None, colors, record)
            }
            .typed_with(Some(shell.focus.clone()));
            shell.text.clone().into_line(look, Self::field_tell(cx, |_, _, _| ()))
        };
        let typer = cx.entity().downgrade();
        let pane = id.to_owned();
        let focus = shell.focus.clone();
        let click_focus = shell.focus.clone();
        let mut field = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(t::TAB_HEIGHT))
            .flex()
            .items_center()
            .px(px(t::SPACE_8))
            .rounded(px(t::RADIUS_MEDIUM))
            .border(px(t::hairline(window.scale_factor())))
            .border_color(paint(
                if focused { colors.ring } else { colors.border },
                1.0,
            ))
            .font_family(self.text.family.clone())
            .text_color(paint(colors.foreground, 1.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .child(line);
        if secret && recorded {
            field =
                field.child(record.landmark_with_text("side-shell-secret-input", 0, leaked));
            record.landmark_absent(LINE_LANDMARK, 0);
        } else if recorded {
            field = field.child(record.landmark(LINE_LANDMARK, 0));
            record.landmark_absent("side-shell-secret-input", 0);
        }
        let mut row = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .px(px(t::PANE_PADDING))
            .py(px(t::SPACE_6))
            .bg(paint(colors.card, 1.0))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .track_focus(&focus)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&click_focus, cx)
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let pane = pane.clone();
                let _ = typer.update(cx, |this, cx| this.side_typed(&pane, event, window, cx));
            })
            .child(
                div()
                    .flex_none()
                    .max_w(px(t::SIDE_SHELL_FOLDER_MAX_WIDTH))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(muted)
                    .child(super::side_tabs::escape(&cwd)),
            )
            .child(field);
        if secret {
            let badge = div()
                .relative()
                .flex_none()
                .text_size(px(t::TEXT_STATUS))
                .text_color(muted)
                .child(SECRET_WORDS)
                .children(recorded.then(|| {
                    record.landmark_with_text("side-shell-secret", 0, SECRET_WORDS.into())
                }));
            row = row.child(badge);
        } else if recorded {
            record.landmark_absent("side-shell-secret", 0);
        }
        if recorded {
            let mut fields = serde_json::Map::new();
            fields.insert("pane".into(), json!(id));
            fields.insert("focused".into(), json!(focused));
            record.set_landmark_fields("side-shell-bar", 0, fields);
        }
        row.children(recorded.then(|| record.landmark_with_text("side-shell-bar", 0, cwd)))
            .into_any_element()
    }

    /// The start of a frame: no side shell recorded yet.
    pub(super) fn side_shell_frame_start(&self) {
        let mut frame = self.side_frame.borrow_mut();
        frame.pane = None;
        frame.blocks = 0;
    }

    /// The end of a frame: a side shell recorded last frame and none now has its landmarks written absent.
    pub(super) fn side_shell_frame_end(&self) {
        let record = self.kit.record();
        let mut frame = self.side_frame.borrow_mut();
        let drawn = frame.pane.is_some();
        if !drawn && frame.drawn_last {
            for name in [
                "side-shell-bar",
                "side-shell-drawer",
                "side-shell-folded",
                "side-shell-secret",
                "side-shell-secret-input",
                LINE_LANDMARK,
            ] {
                record.landmark_absent(name, 0);
            }
            for index in 0..frame.last_blocks {
                record.landmark_absent("side-shell-block", index);
            }
            frame.blocks = 0;
        }
        frame.drawn_last = drawn;
        frame.last_blocks = frame.blocks;
    }
}
