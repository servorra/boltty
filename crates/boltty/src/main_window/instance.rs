//! A window for a server instance, and a window on a Light server (mockups/instances-windows.html, "Rules: a window
//! on a Light server").
//!
//! The window learns its server's instance and profile from the hello and follows a profile change at the next
//! status look (its reply says `profile`). A window on any instance but `main` is titled `NAME · Boltty` and shows a
//! chip in the title bar, in the place and style of a remote window's host chip: `NAME · Light` on a Light server,
//! `NAME` on a Full one; a window on `main` has none.
//!
//! On a Light server the agent API and AI help are off, so the window shows their controls greyed, each with the
//! reason `Off on the Light server NAME`: Ask and Agent in the input's switch, the help panel button, Agent access,
//! the tools panel's Agents tab, the agent picker and the palette's agent rows. A greyed control takes no click and no
//! key. Files, Changes, the editor, history and every session verb stay. The first-start card about AI features is not
//! shown.

use boltty_state::{command_palette::Command, keys::Action};
use gpui::{AnyElement, IntoElement, ParentElement, Styled, div, px};
use serde_json::Value;

use super::MainWindow;
use crate::{control_look::paint, icons::Icon, tokens as t};

/// The default instance, which carries no chip.
pub(super) const MAIN: &str = "main";

/// The window's server: its instance name and whether it is a Light server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct InstanceLook {
    pub name: String,
    pub light: bool,
}

impl InstanceLook {
    /// From the server's hello: `instance` (main when it says none, as a server older than 2.5) and `profile`.
    pub fn from_hello(hello: &Value) -> Self {
        Self {
            name: hello["instance"].as_str().filter(|name| !name.is_empty()).unwrap_or(MAIN).to_owned(),
            light: hello["profile"] == "light",
        }
    }
}

impl MainWindow {
    /// Why an AI or agent control is greyed: the server is Light. The planted fault `light-window-not-greyed`
    /// greys nothing.
    pub(super) fn light_reason(&self) -> Option<String> {
        let faults = self.kit.record().faults();
        // The planted fault `remote-light-not-greyed` greys nothing for Light in a remote window.
        let remote_off = self.remote.is_some() && faults.is("remote-light-not-greyed");
        (self.instance.light && !faults.is("light-window-not-greyed") && !remote_off)
            .then(|| format!("Off on the Light server {}", self.instance.name))
    }

    /// Why a palette command or a shortcut does nothing on a Light server: the agent and AI ones.
    pub(super) fn light_refusal(&self, command: &Command) -> Option<String> {
        let agent_or_ai = matches!(
            command,
            Command::Action(
                Action::ToggleAsk
                    | Action::ToggleHelp
                    | Action::ToggleAgentPicker
                    | Action::ToggleAgentAccess
            ) | Command::OpenHelpWindow
                | Command::CompactConversation
                | Command::ResumeAgents
                | Command::NewWorktree(true)
        );
        if agent_or_ai { self.light_reason() } else { None }
    }

    /// Whether the AI and agent controls are drawn at all: with AI features on, and on a Light server, whose
    /// profile holds them off, greyed.
    pub(super) fn ai_controls_drawn(&self) -> bool {
        !self.post_ai || self.instance.light
    }

    /// The window's title on an instance but `main`: `NAME · Boltty`. None on `main`, which titles its window by
    /// its tab.
    pub(super) fn instance_title(&self) -> Option<String> {
        (self.instance.name != MAIN).then(|| format!("{} \u{b7} {}", self.instance.name, crate::TITLE))
    }

    /// After a status look: a profile change the server reports shows at once.
    pub(super) fn follow_profile(&mut self) {
        if let Some(light) = self.status.light {
            self.instance.light = light;
        }
        self.settings.set_light(self.instance.light.then(|| self.instance.name.clone()));
        // The help panel does not stay open on a server that has just become Light.
        if self.light_reason().is_some() {
            self.help.open = false;
        }
    }

    /// The title bar's instance chip: `NAME · Light` or `NAME`; none on `main` and in a remote window, whose host
    /// chip names the server.
    pub(super) fn instance_chip(&self) -> Option<AnyElement> {
        let record = self.kit.record();
        if self.instance.name == MAIN || self.remote.is_some() {
            record.landmark_absent("instance-chip", 0);
            return None;
        }
        let text = if self.instance.light {
            format!("{} \u{b7} Light", self.instance.name)
        } else {
            self.instance.name.clone()
        };
        let colors = &self.colors;
        Some(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(t::SPACE_4))
                .h(px(t::BUTTON_HEIGHT_SMALL))
                .px(px(t::SPACE_8))
                .rounded(px(t::RADIUS_ROW))
                .bg(paint(colors.muted, 1.0))
                .text_size(px(t::TEXT_UI))
                .text_color(paint(colors.foreground, 1.0))
                .child(
                    gpui::svg()
                        .flex_none()
                        .data(Icon::Terminal.svg())
                        .size(px(t::ICON_SIZE_ROW))
                        .text_color(paint(colors.muted_foreground, 1.0)),
                )
                .child(text.clone())
                .child(record.landmark_with_text("instance-chip", 0, text))
                .into_any_element(),
        )
    }

    /// The reason beside the command input on a Light server; nothing elsewhere.
    pub(super) fn light_reason_line(&self) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(reason) = self.light_reason() else {
            record.landmark_absent("light-reason", 0);
            return None;
        };
        Some(
            div()
                .relative()
                .flex_none()
                .whitespace_nowrap()
                .text_size(px(t::TEXT_UI))
                .text_color(paint(self.colors.muted_foreground, 1.0))
                .child(reason.clone())
                .child(record.landmark_with_text("light-reason", 0, reason))
                .into_any_element(),
        )
    }
}
