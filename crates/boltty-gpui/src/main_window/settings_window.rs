//! Settings in the main window. The title bar's last button, Ctrl+, and the palette's "Settings" open it; the button
//! and Ctrl+, close it again, and so does Escape, which gives the keyboard back to the pane that had it. While it is
//! open its keys come first. Every change it writes is applied to the window at once, and the settings file is
//! looked at every `SETTINGS_POLL_MS` so an edit made outside the window shows too (live reload, as today).

use std::{path::Path, rc::Rc};

use boltty::config::Config;
use boltty_state::{
    cursor_blink::Blink,
    keys::{Action, action_for},
    themes::{Appearance, COLOR_TOKENS},
};
use gpui::{AnyElement, Context, KeyDownEvent, Window};
use serde_json::json;

use super::{LiveSettings, MainWindow, SCREEN as MAIN_SCREEN, chord_of, tools::ToolsData};
use crate::{
    controls::{Control, Kind, set_interface_font},
    editor_pane,
    icons::Icon,
    palette::Palette,
    pane::SharedInput,
    request_log,
    settings::{
        ButtonAction, Changes, Host, KeyOutcome, Request, Sheet, SheetKind,
        pages::themes::{colors_without, theme_choice},
    },
    window_theme::{ThemeLists, chosen_id, window_theme},
};

/// The title bar's Settings button, right of the search box.
pub(super) const SETTINGS_BUTTON_ID: u32 = 3;

impl MainWindow {
    /// The title bar's Settings button: it opens Settings, or closes it while it is open.
    pub(super) fn settings_button(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity();
        let dead = self.kit.record().faults().settings_button_dead();
        let button = Control::new(Kind::IconButton, SETTINGS_BUTTON_ID, "Settings")
            .icon(Icon::Settings)
            .checked(self.settings.is_open())
            .on_click(move |window, cx| {
                if !dead {
                    this.update(cx, |this, cx| this.toggle_settings(window, cx));
                }
            });
        self.kit.build(MAIN_SCREEN, button, window, cx)
    }

    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.open(false, window, cx);
        cx.notify();
    }

    /// The palette's Settings: the same panel in the same place as from the gear or Ctrl+,.
    pub(super) fn open_settings_from_palette(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.open(true, window, cx);
        cx.notify();
    }

    /// Open settings file: Settings closes and the settings file opens in an editor pane beside the focused pane.
    fn open_settings_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.config_file.clone() else {
            self.settings
                .set_problem("there is no settings file to open".into());
            return;
        };
        self.close_settings(window, cx);
        self.open_editor(&path.to_string_lossy(), window, cx);
    }

    pub(super) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.close(window, cx);
        // A theme previewed and not saved goes away with Settings.
        self.end_preview(cx);
        cx.notify();
    }

    /// Puts the saved theme back in the window after a preview, if one shows.
    fn end_preview(&mut self, cx: &mut Context<Self>) {
        if self.theme_preview.take().is_some() {
            self.apply_theme(cx);
        }
    }

    pub(super) fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_open() {
            self.close_settings(window, cx);
        } else {
            self.open_settings(window, cx);
        }
    }

    /// A key while Settings is open and no popover is: Ctrl+, closes it, then Settings' own keys. True when taken.
    pub(super) fn settings_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.settings.is_open() || self.popover.is_open() {
            return false;
        }
        let typed = event.keystroke.key_char.as_deref();
        let Some(chord) = chord_of(&event.keystroke) else {
            let modifiers = &event.keystroke.modifiers;
            let taken = !modifiers.control
                && !modifiers.alt
                && typed.is_some_and(|typed| self.settings.typed(typed, window));
            if taken {
                cx.notify();
            }
            return taken;
        };
        if action_for(chord) == Some(Action::ToggleSettings) {
            self.close_settings(window, cx);
            return true;
        }
        match self.settings.key(chord, typed, &self.kit, window, cx) {
            KeyOutcome::Ignored => false,
            KeyOutcome::Taken => {
                cx.notify();
                true
            }
            KeyOutcome::Close => {
                self.close_settings(window, cx);
                true
            }
            KeyOutcome::Store(changes) => {
                self.store_settings(&changes, cx);
                true
            }
            KeyOutcome::Preview(id) => {
                self.theme_preview = id;
                self.apply_theme(cx);
                true
            }
        }
    }

    /// Writes settings through the store and applies them to the window; a failure goes to Settings' banner. A
    /// theme being previewed ends: what is saved shows.
    pub(super) fn store_settings(&mut self, changes: &Changes, cx: &mut Context<Self>) {
        let previewed = self.theme_preview.take().is_some();
        if let Some((before, after)) = self.settings.store(changes) {
            self.apply_config(&before, &after, cx);
        }
        if previewed {
            self.apply_theme(cx);
        }
        cx.notify();
    }

    /// What a control of Settings asked for.
    fn settings_request(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        match request {
            Request::Page(page) => self.settings.show_page(page, window, cx),
            Request::Store(changes) => self.store_settings(&changes, cx),
            Request::Edit(row) => self.settings.begin_edit(row),
            Request::Slide(row) => {
                if let Some(changes) = self.settings.slide(row, &self.kit, window) {
                    self.store_settings(&changes, cx);
                }
            }
            Request::Scroll(delta) => self.settings.scroll_by(delta, window.scale_factor()),
            Request::Choose(row, item) => {
                if let Some(changes) = self.settings.choose(row, item) {
                    self.store_settings(&changes, cx);
                }
            }
            Request::Close => self.close_settings(window, cx),
            Request::Menu(row) => {
                self.open_font_menu(crate::settings::row_control_id(row), window, cx)
            }
            Request::OpenFile => self.open_settings_file(window, cx),
            Request::Button(ButtonAction::OpenSheet(kind)) => self.settings.open_sheet(Some(kind)),
            Request::Button(ButtonAction::Cancel) => self.settings.open_sheet(None),
            Request::Button(ButtonAction::Apply) => {
                if let Some(sheet) = self.settings.take_sheet()
                    && let Err(why) = self.theme_file(&sheet, cx)
                {
                    self.settings.set_problem(why);
                }
            }
        }
        cx.notify();
    }

    /// The Settings window while it is open, drawn over the window; an edit whose field lost the keyboard is
    /// committed first.
    pub(super) fn settings_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if let Some(changes) = self.settings.frame(window) {
            self.store_settings(&changes, cx);
        }
        let this = cx.entity();
        let host: Host = Rc::new(move |request, window, cx| {
            this.update(cx, |this, cx| this.settings_request(request, window, cx));
        });
        self.settings
            .render(&self.kit, &self.colors, &host, window, cx)
    }

    /// The settings file, looked at for a change made outside the window: new settings are applied, and Settings
    /// is drawn again when what it shows changed.
    pub(super) fn settings_poll(&mut self, cx: &mut Context<Self>) {
        let (changed, shown) = self.settings.poll();
        if let Some((before, after)) = &changed {
            self.apply_config(before, after, cx);
        }
        // A theme file added, changed or taken away in the themes folder shows in the lists and the window.
        let themes = self.themes.reload().unwrap_or(false);
        if themes {
            self.apply_theme(cx);
        }
        if changed.is_some() || shown || themes {
            cx.notify();
        }
    }

    /// Applies new settings to the open window, as today's window does live: Post-AI mode, the tabs along the top
    /// or down the side and their grouping, the tools panel, the status line, animations, the interface theme of
    /// the window's chrome, the fonts and cell shape, the cursor's blink, the command input, agent access for new
    /// agent panes, the opacity, programs' clipboard access and the long-command notice. Every setting takes
    /// effect at the next frame; none needs a restart.
    pub(super) fn apply_config(&mut self, before: &Config, after: &Config, cx: &mut Context<Self>) {
        // The command line's overrides hold over the file, as at start.
        let (mut before, mut after) = (before.clone(), after.clone());
        self.overrides.apply(&mut before);
        self.overrides.apply(&mut after);
        let (before, after) = (&before, &after);
        if after.post_ai != before.post_ai && !self.kit.record().faults().post_ai_ignored() {
            self.apply_post_ai(after.post_ai, cx);
        }
        self.apply_live(LiveSettings::from_config(after), cx);
        // AI help's settings follow the file to the session server, and again once Post-AI mode is off.
        if (after.ai != before.ai || (before.post_ai && !after.post_ai)) && !self.post_ai
            && let Err(error) = request_log::exchange(&self.client, 4, "ai_models_set", &after.ai.to_json())
        {
            eprintln!("boltty: AI help settings: {}", error.message);
        }
        self.agent_tools.set_access(after.agent_pane_access);
        // Agent tools changed in Settings (an acp_command set or taken out) start the new way at once; the planted
        // fault `acp-command-not-applied` leaves the window's tools as they were.
        if after.agents != before.agents && !self.kit.record().faults().acp_command_not_applied() {
            self.agent_tools.set_tools(after.agents.clone());
            self.agent_programs = after.agents.clone();
        }
        self.apply_text(after, cx);
        if after.tab_style != self.tab_style {
            self.tab_style = after.tab_style;
            self.side.folded = false;
        }
        self.tab_groups = after.tab_groups;
        if after.tools_panel != before.tools_panel && after.tools_panel != self.tools.open {
            self.toggle_tools(cx);
        }
        if after.animations != before.animations {
            self.kit.set_motion(after.animations);
        }
        // The colours: a theme chosen, a colour token changed, a terminal colour scheme chosen. The planted faults
        // leave the window's colours as they were for a theme choice or a scheme.
        let faults = self.kit.record().faults();
        let chosen = after.theme != before.theme
            || after.theme_dark != before.theme_dark
            || after.theme_light != before.theme_light;
        let scheme = after.terminal_colors != before.terminal_colors;
        let tokens = after.colors != before.colors;
        let ignored = (chosen && faults.theme_choice_not_applied())
            || (scheme && faults.scheme_not_applied());
        if (chosen || scheme || tokens) && !ignored {
            self.apply_theme(cx);
        }
        cx.notify();
    }

    /// The window's colours from the settings file, the themes folder and any preview: the interface's, every
    /// pane's and editor pane's, and the theme lists and colour tokens Settings shows.
    pub(super) fn apply_theme(&mut self, cx: &mut Context<Self>) {
        let Some(mut config) = self.settings.config().cloned() else {
            return;
        };
        self.overrides.apply(&mut config);
        let named = self.settings.keys_set();
        let is_set = |name: &str| named.iter().any(|set| set == name);
        let theme = match window_theme(
            &config,
            &is_set,
            &self.themes,
            self.theme_preview.as_deref(),
        ) {
            Ok(theme) => theme,
            Err(message) => {
                self.notice = Some(message);
                return;
            }
        };
        self.colors = theme.colors.clone();
        self.kit.set_colors(theme.colors.clone());
        self.palette = Palette::from_config(&config, &theme);
        for (pane, _) in self.panes.values() {
            pane.update(cx, |pane, cx| {
                pane.set_colors(self.palette.clone(), self.colors.clone(), cx);
            });
        }
        self.recolor_editors(editor_pane::syntax_colors(&theme), cx);
        self.settings
            .set_themes(ThemeLists::of(&self.themes), theme.colors);
        cx.notify();
    }

    /// Apply on a theme file sheet: saves the window's colours as a theme of the user's own, imports a theme file,
    /// or exports the theme in use. A theme saved or imported is chosen for its appearance; saving also takes the
    /// colour overrides out of the file, as they are the new theme's own now.
    fn theme_file(&mut self, sheet: &Sheet, cx: &mut Context<Self>) -> Result<(), String> {
        let file = self
            .settings
            .config()
            .cloned()
            .ok_or("there is no settings file")?;
        let named = self.settings.keys_set();
        let is_set = |name: &str| named.iter().any(|set| set == name);
        let field = |place: usize| sheet.values.get(place).map_or("", |value| value.trim());
        let changes = match sheet.kind {
            SheetKind::SaveNew => {
                let mut theme = window_theme(&file, &is_set, &self.themes, None)?;
                if field(0).is_empty() {
                    return Err("Save as new theme: the theme needs a name".into());
                }
                field(0).clone_into(&mut theme.name);
                let id = self.themes.save_new(field(1), &theme)?;
                let mut changes = theme_choice(&file, theme.appearance, &id);
                changes.push(("colors", colors_without(&file, COLOR_TOKENS)));
                changes
            }
            SheetKind::Import => {
                let id = self.themes.import(Path::new(field(0)), field(1))?;
                let appearance = self.themes.get(&id)?.appearance;
                let slot = match appearance {
                    Appearance::Dark => "theme_dark",
                    Appearance::Light => "theme_light",
                };
                vec![(slot, Some(json!(id)))]
            }
            SheetKind::Export => {
                let id = chosen_id(&file, &is_set);
                let destination = Path::new(field(0));
                if self.kit.record().faults().export_overwrites() {
                    let theme = self.themes.get(&id)?;
                    std::fs::write(destination, theme.to_json()?)
                        .map_err(|e| format!("Export: {e}"))?;
                } else {
                    self.themes.export(&id, destination)?;
                }
                return Ok(());
            }
        };
        self.store_settings(&changes, cx);
        self.apply_theme(cx);
        Ok(())
    }

    /// The fonts, cell shape, cursor blink and command input from the config, given to every pane and editor pane.
    /// Each pane draws itself again, so the interface font reaches the blocks' meta text too.
    fn apply_text(&mut self, config: &Config, cx: &mut Context<Self>) {
        let named = self.settings.keys_set();
        let is_set = |name: &str| named.iter().any(|set| set == name);
        set_interface_font(crate::interface_font_family(config, &is_set));
        let (text, font_notice) =
            crate::usable_text(crate::text_settings(config, &is_set), &cx.text_system().all_font_names());
        self.text = text;
        if font_notice.is_some() {
            self.notice = font_notice;
        }
        self.blink = Blink::from_config(config, self.gnome_blink);
        if self.overrides.editor_mode(config) != self.inputs.is_some() {
            self.inputs = self
                .overrides
                .editor_mode(config)
                .then(|| SharedInput::new(&config.line_input_programs));
        }
        if let Some(inputs) = &self.inputs {
            inputs.set_line_editors(&config.line_input_programs);
        }
        for (pane, _) in self.panes.values() {
            pane.update(cx, |pane, cx| {
                pane.configure(&self.text, self.blink, self.inputs.as_ref(), cx);
            });
        }
        self.retext_editors(cx);
    }

    /// Asks the session server for Post-AI mode on or off and follows its answer: the agent controls (each pane's
    /// agent access switch and Agent button, the tools panel's Agents tool, the status line's agent count) go
    /// away or come back with it. The server has the last word: one started with --post-ai keeps it on, which
    /// Settings' banner then says, as today's window does, and from then on the General page shows the switch
    /// locked on.
    fn apply_post_ai(&mut self, requested: bool, cx: &mut Context<Self>) {
        let mut locked = self.settings.post_ai_locked();
        match request_log::exchange(&self.client, 4, "post_ai", &json!({"enabled": requested})) {
            Ok(reply) => {
                // A reply without the flag is read as Post-AI on: hiding agent controls is the safe mistake.
                self.post_ai = reply["post_ai"].as_bool().unwrap_or(true);
                if !requested && self.post_ai {
                    locked = true;
                    self.settings
                        .set_problem("The server keeps Post-AI on until restarted.".into());
                }
            }
            Err(error) => self.notice = Some(format!("Post-AI mode: {}", error.message)),
        }
        self.settings.set_post_ai(self.post_ai, locked);
        // The blocks' actions offer Ask agent only outside Post-AI.
        let post_ai = self.post_ai;
        for (pane, _) in self.panes.values() {
            pane.update(cx, |pane, cx| pane.set_post_ai(post_ai, cx));
        }
        // The panel's data was read for the tools offered before; read it again for the tools offered now.
        self.status.tools = ToolsData::default();
        self.read_now(cx);
    }
}
