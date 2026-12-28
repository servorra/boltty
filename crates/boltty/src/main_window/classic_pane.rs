//! Classic panes: a terminal pane whose commands are typed straight into the shell, which shows its own prompt, as in
//! any other terminal, with no agent support. A Classic pane has no editing line under it, only its slim chip row
//! (folder, branch, Agent access, Classic); Ask, Agent mode and starting an agent are not offered there, and its agent
//! access is turned off and kept off. Turning Classic off brings the editing line back and leaves agent access off
//! until the user turns it on.
//!
//! Each pane is switched on its own and live: the same shell and the same server keep running, and the server's
//! `pane_classic` gives the pane a mode of its own, so the shell prints its own prompt (or none) from its next prompt
//! on. New panes start Classic while the window-wide Command input setting is Classic; switching a pane never writes
//! that setting. The server keeps each pane's mode, so a window started again on it, and the restore after a server
//! restart, bring a Classic pane back Classic.

use std::collections::HashSet;

use boltty_state::keys::Action;
use gpui::Context;
use serde_json::json;

use super::MainWindow;
use crate::{pane::SharedInput, request_log};

/// Why the agent features are not offered in a Classic pane.
pub(super) const CLASSIC_REASON: &str = "Not in a Classic pane: turn Classic off first.";

/// The window's Classic panes, and whether new panes start Classic.
pub(super) struct ClassicPanes {
    panes: HashSet<String>,
    /// The window-wide Command input setting is Classic (or the window was started with the classic input).
    window: bool,
}

impl ClassicPanes {
    pub(super) fn new(window: bool) -> Self {
        Self {
            panes: HashSet::new(),
            window,
        }
    }

    /// Forgets the panes that are no longer in the workspace.
    pub(super) fn keep_only(&mut self, leaves: &[String]) {
        self.panes.retain(|id| leaves.contains(id));
    }
}

impl MainWindow {
    /// Whether pane `id` is Classic.
    pub(super) fn is_classic(&self, id: &str) -> bool {
        self.classic.panes.contains(id)
    }

    /// The command input pane `id` shows: none for a Classic pane.
    pub(super) fn pane_input(&self, id: &str) -> Option<&SharedInput> {
        (!self.is_classic(id)).then_some(&self.inputs)
    }

    /// Why `action` does nothing in pane `id`, when it is one of the agent features a Classic pane does not offer.
    pub(super) fn classic_refuses(&self, action: Action, id: Option<&str>) -> Option<&'static str> {
        let agent = matches!(
            action,
            Action::ToggleAgentPicker | Action::ToggleAsk | Action::ToggleAgentAccess
        );
        // The planted fault `classic-palette-enabled` offers them in a Classic pane as anywhere else.
        (agent
            && id.is_some_and(|id| self.is_classic(id))
            && !self.kit.record().faults().is("classic-palette-enabled"))
        .then_some(CLASSIC_REASON)
    }

    /// Decides whether the pane `tab` the window is about to show starts Classic: the server's own mode for the pane
    /// when it has one (a pane switched before, in this window or one before it, or restored after a restart), else
    /// the window-wide setting. The server is told when its mode for the pane differs, so the shell follows.
    pub(super) fn start_classic(&mut self, tab: &str) {
        let faults = self.kit.record().faults();
        let reply =
            request_log::exchange(&self.client, 3, "pane_classic", &json!({"tab_id": tab})).ok();
        let own = reply.as_ref().filter(|reply| reply["own"] == true);
        let classic = match own {
            // The planted fault `classic-not-restored` forgets a pane's own mode at a restart.
            Some(reply) if !faults.is("classic-not-restored") => reply["classic"] == true,
            // The planted fault `classic-setting-ignored` starts new panes Editor whatever the setting says.
            _ => self.classic.window && !faults.is("classic-setting-ignored"),
        };
        if let Some(reply) = &reply
            && (reply["classic"] == true) != classic
        {
            let _ = request_log::exchange(
                &self.client,
                3,
                "pane_classic",
                &json!({"tab_id": tab, "classic": classic}),
            );
        }
        if classic {
            self.classic.panes.insert(tab.to_owned());
        } else {
            self.classic.panes.remove(tab);
        }
    }

    /// The window-wide Command input setting is now `classic`: when it changed, every pane follows it.
    pub(super) fn follow_command_input(&mut self, classic: bool, cx: &mut Context<Self>) {
        if classic == self.classic.window {
            return;
        }
        self.classic.window = classic;
        let ids: Vec<String> = self.panes.keys().cloned().collect();
        for id in ids {
            self.switch_one(&id, classic, cx);
        }
    }

    /// The pane's Classic switch, the palette's Pane Classic mode and the pane menu's Classic mode: turns pane `id`
    /// Classic (`on`) or back to the editing line.
    pub(super) fn set_classic(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        // The planted fault `classic-window-wide` switches every pane of the window.
        let ids: Vec<String> = if self.kit.record().faults().is("classic-window-wide") {
            self.panes.keys().cloned().collect()
        } else {
            vec![id.to_owned()]
        };
        for id in ids {
            self.switch_one(&id, on, cx);
        }
        // The planted fault `classic-writes-setting` saves the choice as the window-wide setting.
        if self.kit.record().faults().is("classic-writes-setting")
            && let Some(path) = self.config_file.clone()
        {
            let value = if on { "classic" } else { "editor" };
            if boltty_state::config::is_json_path(&path) {
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                if let Ok(mut settings) = serde_json::from_str::<serde_json::Value>(&text) {
                    settings["command_input"] = json!(value);
                    let _ = std::fs::write(&path, settings.to_string());
                }
            } else {
                let _ = boltty_state::config_xml::set_scalar(&path, "command_input", value);
            }
        }
        cx.notify();
    }

    /// Flips the Classic state of pane `id`, the one the palette or the pane menu names.
    pub(super) fn toggle_classic(&mut self, id: &str, cx: &mut Context<Self>) {
        let on = !self.is_classic(id);
        self.set_classic(id, on, cx);
    }

    fn switch_one(&mut self, id: &str, on: bool, cx: &mut Context<Self>) {
        if self.is_classic(id) == on {
            return;
        }
        let faults = self.kit.record().faults();
        if let Err(error) = request_log::exchange(
            &self.client,
            3,
            "pane_classic",
            &json!({"tab_id": id, "classic": on}),
        ) {
            self.notice = Some(format!(
                "switching the pane's Classic mode: {}",
                error.message
            ));
            return;
        }
        if on {
            self.classic.panes.insert(id.to_owned());
            // The planted fault `classic-keeps-access` leaves the pane's agent access as it was.
            if !faults.is("classic-keeps-access") {
                self.set_access(id, false, cx);
            }
            // The planted fault `classic-restarts-shell` starts a new shell in the pane.
            if faults.is("classic-restarts-shell") {
                let _ = self.client.input(id, b"bash\r");
            }
        } else {
            self.classic.panes.remove(id);
            // The planted fault `classic-off-access-on` turns agent access back on with the editing line.
            if faults.is("classic-off-access-on") {
                self.set_access(id, true, cx);
            }
        }
        // The planted fault `classic-line-stays` keeps the editing line, which still takes the keys.
        if on && faults.is("classic-line-stays") {
            return;
        }
        let input = self.pane_input(id).cloned();
        if let Some((pane, _)) = self.panes.get(id) {
            let (text, blink) = (self.text.clone(), self.blink);
            pane.update(cx, |pane, cx| {
                pane.configure(&text, blink, input.as_ref(), cx)
            });
        }
        if !on {
            self.read_saved_recall(super::saved_recall::Why::Focus, cx);
        }
    }
}
