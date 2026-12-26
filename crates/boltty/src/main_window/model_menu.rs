//! Settings' model menu: an AI help model choice's button opens it under itself, in the window's popover over
//! Settings. It lists the user's models, and for Ask and the help panel first "Same as default"; the arrows move the
//! selection, and Enter or a click writes the choice (Same as default takes the key out of the file). General's Tools
//! panel row opens the same menu with the panel's places: Auto, Left and Right; Settings > Agents' Notifications rows
//! open it with the ways an agent event can be told.

use boltty_state::keys::Chord;
use boltty_state::list_selection::ListKey;
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled,
    Window, div, px,
};
use serde_json::json;

use super::{MainWindow, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    popover::{Opener, Placement},
    settings::{self, pages::ai_help::SAME_AS_DEFAULT},
    tokens as t,
};

/// The menu's screen name in the control record.
pub(super) const SCREEN: &str = "model-menu";
const ROWS: Group = Group::vertical("model-menu-rows");
/// Row ids in the record: the first choice's, counting on down the menu.
const FIRST_ROW_ID: u32 = 1;

/// An open model menu: the setting it writes and its choices, each a label and the model it names (None for Same
/// as default).
pub(super) struct ModelMenu {
    key: &'static str,
    choices: Vec<(String, Option<String>)>,
    chosen: Option<String>,
}

impl MainWindow {
    /// Opens the menu of model choice row `row` under its button, the choice now selected.
    pub(super) fn open_model_menu(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.settings.row_key(row) else {
            return;
        };
        // What the planted `ai-help-lists-all-models` adds: the models a Test listed.
        let listed: Vec<String> = if self.kit.record().faults().is("ai-help-lists-all-models") {
            self.settings.accounts().listed.values().flatten().cloned().collect()
        } else {
            Vec::new()
        };
        let Some(config) = self.settings.config() else {
            return;
        };
        let ai = &config.ai;
        let (chosen, choices): (Option<String>, Vec<(String, Option<String>)>) =
            if key == "tools_panel_side" {
                // General's Tools panel row: the same menu, with the panel's three places.
                use boltty_state::config::ToolsSide;
                let now = match config.tools_panel_side {
                    ToolsSide::Auto => "auto",
                    ToolsSide::Left => "left",
                    ToolsSide::Right => "right",
                };
                let choices = settings::pages::general::TOOLS_SIDE_CHOICES
                    .iter()
                    .map(|(label, value)| ((*label).to_owned(), Some((*value).to_owned())))
                    .collect();
                (Some(now.to_owned()), choices)
            } else if key == "pane_commands" {
                // Settings > Sessions' Commands typed in a pane row.
                let choices = ["verbs_and_ask", "verbs", "ask_every_time", "off"]
                    .iter()
                    .map(|value| (super::sessions::pane_commands_label(value).to_owned(), Some((*value).to_owned())))
                    .collect();
                (Some(config.sessions.pane_commands.name().to_owned()), choices)
            } else if key == "session_names" {
                // Settings > Sessions' Session names row: what a name may be.
                let choices = settings::pages::sessions::SESSION_NAMES_CHOICES
                    .iter()
                    .map(|(label, value)| ((*label).to_owned(), Some((*value).to_owned())))
                    .collect();
                let now = settings::pages::sessions::session_names_value(config.sessions.session_names);
                (Some(now.to_owned()), choices)
            } else if key == "restore_agents" {
                // Settings > Sessions' Bring back coding agents row.
                let choices = settings::pages::sessions::RESTORE_AGENTS_CHOICES
                    .iter()
                    .map(|(label, value)| ((*label).to_owned(), Some((*value).to_owned())))
                    .collect();
                let now = settings::pages::sessions::restore_agents_value(config.restore_agents);
                (Some(now.to_owned()), choices)
            } else if let Some(now) = match key {
                "notify_needs_you" => Some(config.notify_needs_you),
                "notify_done" => Some(config.notify_done),
                "notify_stopped" => Some(config.notify_stopped),
                _ => None,
            } {
                // Settings > Agents' Notifications rows: how each agent event is told.
                let choices = settings::pages::agents::NOTIFY_CHOICES
                    .iter()
                    .map(|(label, way)| ((*label).to_owned(), Some(way.name().to_owned())))
                    .collect();
                (Some(now.name().to_owned()), choices)
            } else {
                let chosen = match key {
                    "ai_default" => ai.default.clone(),
                    "ai_ask_model" => ai.ask_model.clone(),
                    _ => ai.panel_model.clone(),
                };
                let mut choices: Vec<(String, Option<String>)> = Vec::new();
                if key != "ai_default" {
                    choices.push((SAME_AS_DEFAULT.to_owned(), None));
                }
                // Each model as Accounts & models names where it runs: "<id> · <Provider>", or "<id> · Local
                // endpoints, this computer".
                choices.extend(ai.models.iter().map(|model| (choice_label(model), Some(model.name.clone()))));
                for id in listed {
                    if !ai.models.iter().any(|model| model.model == id) {
                        choices.push((id.clone(), Some(id)));
                    }
                }
                (chosen, choices)
            };
        let Some(opener) =
            Opener::control(&self.kit, settings::SCREEN, settings::row_control_id(row))
        else {
            return;
        };
        let selected = choices.iter().position(|(_, name)| *name == chosen);
        self.popover
            .open(SCREEN, opener, Placement::Beside, window, cx);
        self.popover.restart_list(choices.len());
        if let Some(row) = selected {
            self.popover.select_row(row);
        }
        self.model_menu = Some(ModelMenu {
            key,
            choices,
            chosen,
        });
        cx.notify();
    }

    /// The menu's rows in the popover, over a backdrop that closes it on a press outside.
    pub(super) fn model_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.model_menu.as_ref()?;
        let selected = self.popover.selected_row();
        let mut rows = div()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .text_size(px(t::TEXT_UI));
        for (index, (label, name)) in menu.choices.iter().enumerate() {
            let this = cx.entity();
            let control = Control::new(Kind::MenuItem, FIRST_ROW_ID + index as u32, label.clone())
                .group(ROWS)
                .checked(*name == menu.chosen)
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.pick_model(index, window, cx));
                });
            let row_radius = t::radius(t::RADIUS_ROW, window.scale_factor());
            let mut row = div()
                .rounded(px(t::painted(row_radius, t::RADIUS_ROW)))
                .child(self.kit.record().surface("model-menu", row_radius))
                .child(self.kit.build(SCREEN, control, window, cx));
            if selected == Some(index) {
                row = row.bg(paint(self.colors.accent, 1.0));
            }
            rows = rows.child(row);
        }
        let keys = cx.entity();
        let closer = cx.entity();
        let card = self.popover.element(
            &self.kit,
            &self.colors,
            rows.into_any_element(),
            move |event, window, cx| {
                let Some(chord) = chord_of(&event.keystroke) else {
                    return;
                };
                keys.update(cx, |this, cx| this.model_menu_key(chord, window, cx));
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )?;
        let backdrop = cx.entity();
        let dismiss = move |window: &mut Window, cx: &mut App| {
            backdrop.update(cx, |this, cx| this.close_popover(window, cx));
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
                .child(card)
                .into_any_element(),
        )
    }

    /// A key the menu's own focus gets: the arrows move its selection, Enter writes the selected choice.
    fn model_menu_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
        match self.popover.list_key(chord) {
            ListKey::Moved => {
                cx.stop_propagation();
                cx.notify();
            }
            ListKey::Pick(index) => {
                cx.stop_propagation();
                self.pick_model(index, window, cx);
            }
            ListKey::Ignored => {}
        }
    }

    /// Closes the menu, which gives the keyboard back to Settings, and writes the choice.
    fn pick_model(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popover(window, cx);
        let Some(menu) = self.model_menu.take() else {
            return;
        };
        // The planted `restore-agents-row-not-written` writes nothing for that row.
        if menu.key == "restore_agents" && self.kit.record().faults().is("restore-agents-row-not-written") {
            return;
        }
        if let Some((_, name)) = menu.choices.get(index) {
            self.store_settings(&vec![(menu.key, name.as_ref().map(|name| json!(name)))], cx);
        }
    }
}

/// A model as the model choices name it: its full name (`key/anthropic/<model>`); a name the user wrote by
/// hand is shown as written, with where it runs.
fn choice_label(model: &boltty_state::ai_config::AiModel) -> String {
    use boltty_state::ai_config::Kind;
    if model.name.contains('/') {
        return model.name.clone();
    }
    match model.kind {
        Kind::Local => format!("{} \u{b7} Local endpoints, this computer", model.name),
        Kind::Cloud => {
            let provider = model
                .provider
                .as_deref()
                .and_then(boltty_state::accounts::provider)
                .map_or("Cloud", |provider| provider.name);
            match model.auth.as_deref() {
                Some(_) => format!("{} \u{b7} {provider} (ChatGPT plan)", model.name),
                None => format!("{} \u{b7} {provider}", model.name),
            }
        }
    }
}
