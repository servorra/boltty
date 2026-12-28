//! Settings in the main window. The title bar's last button, Ctrl+, and the palette's "Settings" open it; the button
//! and Ctrl+, close it again, and so does Escape, which gives the keyboard back to the pane that had it. While it is
//! open its keys come first. Every change it writes is applied to the window at once, and the settings file is
//! looked at every `SETTINGS_POLL_MS` so an edit made outside the window shows too (live reload, as today).

use std::{path::Path, rc::Rc};

use boltty_state::config::{Config, ThemePreference};
use boltty_state::{
    cursor_blink::Blink,
    keys::{Action, action_for},
    themes::{Appearance, COLOR_TOKENS, format_color},
};
use gpui::{AnyElement, Context, KeyDownEvent, Window};
use serde_json::{Value, json};

use super::{LiveSettings, MainWindow, SCREEN as MAIN_SCREEN, chord_of, tools::ToolsData};
use crate::{
    controls::{Control, Kind, set_interface_font},
    editor_pane,
    icons::Icon,
    palette::Palette,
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
                && typed.is_some_and(|typed| self.settings.typed(typed, window, cx));
            if taken {
                cx.notify();
            }
            return taken;
        };
        if action_for(chord) == Some(Action::ToggleSettings) {
            self.close_settings(window, cx);
            return true;
        }
        // Escape on a sign-in dialog closes the dialog (Cancel or Close), not Settings.
        if self.settings.accounts().dialog.is_some() && chord.key == boltty_state::keys::Key::Escape
        {
            self.close_signin_dialog(cx);
            cx.notify();
            return true;
        }
        // Escape or Enter on a Remove or Sign out question keeps (Keep it has the keyboard), and does not close
        // Settings.
        if matches!(
            chord.key,
            boltty_state::keys::Key::Escape | boltty_state::keys::Key::Enter
        ) {
            let page = self.settings.accounts();
            if page.confirm.take().is_some() || std::mem::take(&mut page.confirm_sign_out) {
                cx.notify();
                return true;
            }
        }
        let outcome = self.settings.key(chord, typed, &self.kit, window, cx);
        // Enter in the Key field hands its secret over: it goes to the keyring.
        match outcome {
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
                // The planted fault leaves the previewed theme showing after Escape.
                if id.is_none() && self.kit.record().faults().is("omarchy-preview-sticks") {
                    return true;
                }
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
        let changes = self.keeping_omarchy(changes);
        if let Some((before, after)) = self.settings.store(&changes) {
            self.apply_config(&before, &after, cx);
        }
        // A value of "Commands typed in a pane" chosen here is the window's yes to it: the server applies it also
        // where it allows more than before (an edit of the file alone would wait for that yes).
        // A reset removes the key, which chooses the default.
        // The planted fault `settings-no-confirm` writes the key and sends no yes.
        if let Some((_, value)) = changes.iter().find(|(key, _)| *key == "pane_commands")
            && !self.kit.record().faults().is("settings-no-confirm")
        {
            let value = value
                .clone()
                .unwrap_or_else(|| json!(boltty_core::PaneCommands::default().name()));
            let _ = crate::request_log::exchange(
                &self.client,
                3,
                "pane_commands_confirm",
                &json!({"value": value}),
            );
        }
        // Turning "Pass copies to the outer terminal" on here is the window's yes to it, in the same way.
        if changes
            .iter()
            .any(|(key, value)| *key == "attach_forward_clipboard" && *value == Some(json!(true)))
            && !self.kit.record().faults().is("settings-no-confirm")
        {
            let _ = crate::request_log::exchange(
                &self.client,
                3,
                "pane_commands_confirm",
                &json!({"forward_clipboard": true}),
            );
        }
        if previewed {
            self.apply_theme(cx);
        }
        cx.notify();
    }

    /// `changes` as they are written. A colour picked while the window follows Omarchy by default changes only that
    /// colour: a file that chooses a colour would stop following, so `theme` "omarchy" is written with it. The
    /// planted faults `omarchy-terminal-pick-leaves` and `omarchy-window-pick-leaves` write the colour alone.
    fn keeping_omarchy(&self, changes: &Changes) -> Changes {
        let faults = self.kit.record().faults();
        let picks = changes.iter().any(|(key, value)| {
            value.is_some()
                && match *key {
                    "terminal_colors" => !faults.is("omarchy-terminal-pick-leaves"),
                    "colors" => !faults.is("omarchy-window-pick-leaves"),
                    _ => false,
                }
        });
        let mut changes = changes.clone();
        if picks
            && !changes.iter().any(|(key, _)| *key == "theme")
            && self.follows_omarchy_by_default()
        {
            changes.push(("theme", Some(json!("omarchy"))));
        }
        changes
    }

    /// Whether the window follows Omarchy only because the settings file chooses no colours.
    fn follows_omarchy_by_default(&self) -> bool {
        let Some(mut config) = self.settings.config().cloned() else {
            return false;
        };
        self.overrides.apply(&mut config);
        let named = self.settings.keys_set();
        let is_set = |name: &str| named.iter().any(|set| set == name);
        config.theme != ThemePreference::Omarchy
            && self
                .omarchy
                .in_use(&config, &is_set, self.kit.record().faults())
    }

    /// What a control of Settings asked for.
    fn settings_request(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        match request {
            Request::Page(page) => {
                self.settings.show_page(page, window, cx);
                // Accounts & models asks what the keyring holds; it sends nothing to a provider.
                if page == crate::settings::Page::Accounts {
                    self.refresh_accounts(window, cx);
                }
                // Settings > Servers reads every server's state when it opens, then every 2 s while it shows.
                if page == crate::settings::Page::Servers {
                    self.read_servers(cx);
                }
            }
            Request::Store(changes) => {
                // A server's profile switches that server too, and may ask first (servers_page.rs).
                if !self.server_store(&changes, window, cx) {
                    self.store_settings(&changes, cx);
                }
            }
            Request::Edit(row) => {
                if let Some(changes) = self.settings.move_edit(row) {
                    self.store_settings(&changes, cx);
                }
            }
            Request::Typed(row, told) => {
                if let Some(changes) = self.settings.field_told(row, told) {
                    self.store_settings(&changes, cx);
                }
            }
            Request::Pasted(told) => self.settings.accounts().paste_told(told),
            Request::Slide(row) => {
                if let Some(changes) = self.settings.slide(row, &self.kit, window) {
                    self.store_settings(&changes, cx);
                }
            }
            Request::Scroll(delta, notch) => {
                self.settings.scroll_by(delta, notch, window.scale_factor());
            }
            Request::Choose(row, item) => {
                if let Some(changes) = self.settings.choose(row, item) {
                    self.settings.follow_choice(window, cx);
                    self.store_settings(&changes, cx);
                }
            }
            Request::Close => self.close_settings(window, cx),
            // An AI help model choice opens the model menu; the Terminal font row opens the font menu.
            Request::Menu(row) => match self.settings.row_key(row) {
                Some(key)
                    if key.starts_with("ai_")
                        || key.starts_with("notify_")
                        || key == "tools_panel_side"
                        || key == "session_names"
                        || key == "restore_agents"
                        || key == "pane_commands" =>
                {
                    self.open_model_menu(row, window, cx)
                }
                Some(key) => {
                    self.open_font_menu(crate::settings::row_control_id(row), key, window, cx)
                }
                None => {}
            },
            Request::ResetRow(row) => {
                if let Some(changes) = self.settings.reset_row(row)
                    && !self.server_store(&changes, window, cx)
                {
                    self.store_settings(&changes, cx);
                }
            }
            Request::ResetPage => self.open_reset_confirm(window, cx),
            Request::OpenFile => self.open_settings_file(window, cx),
            Request::Button(ButtonAction::OpenSheet(kind)) => {
                self.settings.open_sheet(Some(kind));
                if kind == SheetKind::AddAgent {
                    self.settings.focus_sheet(window, cx);
                    self.settings.reveal_editor();
                }
            }
            Request::Button(ButtonAction::AddAgent) => {
                if let Some(changes) = self.settings.add_agent() {
                    self.store_settings(&changes, cx);
                }
            }
            Request::Button(ButtonAction::Remove(list, place)) => {
                // A field being typed in is saved first: taking a row out moves the ones under it.
                if let Some(changes) = self.settings.finish_edit() {
                    self.store_settings(&changes, cx);
                }
                let changes = match list {
                    crate::settings::Removes::Agent => self.settings.remove_agent(place),
                    crate::settings::Removes::Program => self.settings.remove_program(place),
                };
                if let Some(changes) = changes {
                    self.store_settings(&changes, cx);
                }
            }
            Request::Button(ButtonAction::Cancel) => self.settings.open_sheet(None),
            Request::Button(ButtonAction::Apply) => {
                if let Some(sheet) = self.settings.take_sheet()
                    && let Err(why) = self.theme_file(&sheet, cx)
                {
                    self.settings.set_problem(why);
                }
            }
            Request::Button(ButtonAction::OpenFile) => self.open_settings_file(window, cx),
            Request::Button(ButtonAction::OpenPage(page)) => {
                self.settings.show_page(page, window, cx);
                if page == crate::settings::Page::Servers {
                    self.read_servers(cx);
                }
            }
            Request::Button(ButtonAction::Fill { place, own }) => {
                // A field being typed in is saved first.
                if let Some(changes) = self.settings.finish_edit() {
                    self.store_settings(&changes, cx);
                }
                if let Some(changes) = self.settings.fill_agent(place, own) {
                    self.store_settings(&changes, cx);
                }
                if let Some(key) = crate::settings::pages::agents::resume_key(place, own) {
                    self.settings.focus_field(key, window, cx);
                }
            }
            Request::Button(ButtonAction::SetInAgents(place)) => {
                self.settings.show_page(crate::settings::Page::Agents, window, cx);
                if let Some(key) = crate::settings::pages::agents::resume_key(place, false) {
                    self.settings.focus_field(key, window, cx);
                    self.settings.reveal_field();
                }
            }
            Request::Button(ButtonAction::Server(button)) => self.server_button(button, window, cx),
            Request::Button(ButtonAction::Account(action)) => {
                let to_accounts = action == crate::settings::pages::accounts::Action::OpenAccounts;
                self.account_action(action, window, cx);
                if to_accounts {
                    self.refresh_accounts(window, cx);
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
        let look = self.dialog_motion("settings", self.settings.is_open(), window);
        self.settings
            .render(&self.kit, &self.colors, &host, look, window, cx)
    }

    /// The settings file, looked at for a change made outside the window: new settings are applied, and Settings
    /// is drawn again when what it shows changed.
    pub(super) fn settings_poll(&mut self, cx: &mut Context<Self>) {
        self.servers_tick(cx);
        let named = self.settings.unknown_notice();
        let (changed, shown) = self.settings.poll();
        if let Some((before, after)) = &changed {
            self.apply_config(before, after, cx);
            self.unknown_keys_changed(named);
        }
        if self.settings_problem_changed() {
            cx.notify();
        }
        if self.settings_open_changed() {
            cx.notify();
        }
        // A theme file added, changed or taken away in the themes folder shows in the lists and the window, and so
        // does a change of Omarchy's current theme (its card comes and goes with its file).
        let faults = self.kit.record().faults();
        let themes = self.themes.reload().unwrap_or(false) | self.omarchy.look(faults);
        if themes {
            self.apply_theme(cx);
        }
        if changed.is_some() || shown || themes {
            cx.notify();
        }
        self.watch_plan(cx);
    }

    /// After an outside edit: the status line names the keys the file now has that Boltty ignores, and stops
    /// naming `before`'s once they are gone.
    fn unknown_keys_changed(&mut self, before: Option<String>) {
        let now = self.settings.unknown_notice();
        if now == before {
            return;
        }
        if let Some(sentence) = &now {
            eprintln!("boltty: {sentence}");
            self.notice = now;
        } else if self.notice == before {
            self.notice = None;
        }
    }

    /// Takes a sentence that is no longer true out of the notice, also when it stands there joined with others.
    pub(super) fn take_from_notice(&mut self, sentence: &str) {
        let Some(notice) = self.notice.take() else {
            return;
        };
        let left = notice
            .replacen(&format!("{sentence}. "), "", 1)
            .replacen(&format!(". {sentence}"), "", 1);
        self.notice = Some(left).filter(|left| left != sentence);
    }

    /// Adds a sentence to the notice, after what it says already.
    pub(super) fn add_to_notice(&mut self, sentence: &str) {
        self.notice = Some(match self.notice.take() {
            Some(notice) if notice.contains(sentence) => notice,
            Some(notice) => format!("{notice}. {sentence}"),
            None => sentence.to_owned(),
        });
    }

    /// Says a new problem of the settings file in the notice, and stops saying one that is gone. A problem is said
    /// once it stands at two looks in a row: a file being written is broken for a moment. True when the notice changed.
    fn settings_problem_changed(&mut self) -> bool {
        let now = self.settings.problem_notice();
        if now == self.settings_problem {
            self.settings_problem_seen = None;
            return false;
        }
        if now.is_some() && now != self.settings_problem_seen {
            self.settings_problem_seen = now;
            return false;
        }
        self.settings_problem_seen = None;
        let was = std::mem::replace(&mut self.settings_problem, now.clone());
        if self.kit.record().faults().is("config-problem-silent") {
            return false;
        }
        // The one said before goes, also from the start notice, where it is joined with others.
        if let Some(was) = was {
            self.take_from_notice(&was);
        }
        if let Some(sentence) = now {
            eprintln!("boltty: {sentence}");
            // The keys ignored in the same file stay named beside it.
            let ignored = self.settings.unknown_notice().filter(|ignored| self.notice.as_ref() == Some(ignored));
            self.notice = Some(ignored.map_or(sentence.clone(), |ignored| format!("{sentence}. {ignored}")));
        }
        true
    }

    /// Says in the notice that others can change the settings file or its folder, from the first look on, and stops
    /// saying it once they cannot. True when the notice changed. The planted `open-settings-folder-unsaid` says nothing.
    fn settings_open_changed(&mut self) -> bool {
        let now = self.settings.open_notice();
        if now == self.settings_open || self.kit.record().faults().is("open-settings-folder-unsaid") {
            return false;
        }
        if let Some(was) = std::mem::replace(&mut self.settings_open, now.clone()) {
            self.take_from_notice(&was);
        }
        if let Some(sentence) = now {
            eprintln!("boltty: {sentence}");
            self.add_to_notice(&sentence);
        }
        true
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
        // Whether the file turns AI features off, a file without post_ai counting as on (first_start.rs), against
        // what it said before: only a change of the file's answer reaches the server.
        let faults = self.kit.record().faults();
        let named = self.settings.keys_set();
        let is_set = |name: &str| named.iter().any(|set| set == name);
        let was_off = self.file_ai_off;
        let now_off = super::first_start::file_ai_off(after, &is_set, faults);
        self.file_ai_off = now_off;
        if now_off != was_off && !faults.post_ai_ignored() {
            self.apply_post_ai(now_off, cx);
        }
        self.apply_live(LiveSettings::from_config(after), cx);
        // AI help's settings follow the file to the session server, and again once AI features are on. The planted
        // fault `timeout-ignores-config` keeps the server on the settings it had.
        if (after.ai != before.ai || (was_off && !now_off))
            && !self.post_ai
            && !self.kit.record().faults().timeout_ignores_config()
            && let Err(error) =
                request_log::exchange(&self.client, 4, "ai_models_set", &after.ai.to_json())
        {
            eprintln!("boltty: AI help settings: {}", error.message);
        }
        self.agent_tools.set_access(after.agent_pane_access);
        // Agent tools changed in Settings (an acp_command set or taken out) start the new way at once; the planted
        // fault `acp-command-not-applied` leaves the window's tools as they were.
        if after.agents != before.agents && !self.kit.record().faults().acp_command_not_applied() {
            self.agent_tools.set_tools(after.agents.clone());
            self.agent_programs = after.agents.clone();
            self.settings_rev = self.settings_rev.wrapping_add(1);
        }
        if after.history != before.history {
            self.saved_history_switched(after.history, cx);
        }
        self.close_quiet.clone_from(&after.close_without_asking);
        self.apply_text(after, cx);
        if after.tab_style != self.tab_style {
            self.tab_style = after.tab_style;
            self.side.folded = false;
        }
        self.tab_groups = after.tab_groups;
        self.tools.lines.side_tabs = after.side_tab_lines;
        self.tools.lines.files_tree = after.files_tree_lines;
        // The editor's settings and language servers apply to the open editor panes at once.
        if after.editor != before.editor
            || after.lsp != before.lsp
            || after.language_servers != before.language_servers
        {
            self.apply_editor_settings(after, cx);
        }
        self.sides = super::side_panels::Sides::of(after);
        if after.tools != before.tools {
            self.set_listed_tools(after.tools.clone(), cx);
        }
        if after.tools_panel != before.tools_panel && after.tools_panel != self.tools.open {
            self.toggle_tools(cx);
        }
        if after.animations != before.animations {
            self.kit.set_motion(after.animations);
        }
        crate::smooth_scroll::configure(after.smooth_scrolling, after.animations);
        crate::window_frame::configure(after.window_buttons);
        // The planted fault `corner-not-live` keeps the corners the window started with.
        if !faults.is("corner-not-live") {
            self.apply_corners(after);
            // The side tabs are kept between frames and drawn with the corners: a new step redraws them (the planted
            // `corner-step-unseen` does not tell them).
            if after.corner_roundness != before.corner_roundness
                && !faults.is("corner-step-unseen")
            {
                self.colors_rev = self.colors_rev.wrapping_add(1);
            }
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
        let faults = self.kit.record().faults();
        let following = self.omarchy.in_use(&config, &is_set, faults);
        let omarchy = following.then(|| self.omarchy.theme());
        // The planted fault lays none of the file's colour overrides over Omarchy's theme.
        if following && faults.is("omarchy-override-ignored") {
            config.colors.clear();
        }
        let theme = match window_theme(
            &config,
            &is_set,
            &self.themes,
            self.theme_preview.as_deref(),
            omarchy.as_ref(),
        ) {
            Ok(theme) => theme,
            Err(message) => {
                self.notice = Some(message);
                return;
            }
        };
        let id = match (&self.theme_preview, following) {
            (Some(id), _) => id.clone(),
            (None, true) => "omarchy".to_owned(),
            (None, false) => chosen_id(&config, &is_set),
        };
        self.colors = theme.colors.clone();
        self.colors_rev = self.colors_rev.wrapping_add(1);
        self.appearance = theme.appearance;
        self.kit.set_colors(theme.colors.clone());
        self.palette = Palette::from_config(&config, &theme);
        for (pane, _) in self.panes.values() {
            pane.update(cx, |pane, cx| {
                pane.set_colors(self.palette.clone(), self.colors.clone(), cx);
            });
        }
        self.recolor_editors(editor_pane::syntax_colors(&theme), cx);
        self.tools.lines.colours = crate::tree_lines::Colours::of(&theme);
        self.record_theme(&id, &theme);
        let card = self.omarchy.card(following, faults);
        self.settings.set_terminal_theme(theme.clone());
        self.settings.set_themes(
            ThemeLists::of(&self.themes),
            theme.colors,
            card,
            following.then_some(theme.appearance),
        );
        self.omarchy_notice_changed(self.omarchy.notice(following, faults));
        cx.notify();
    }

    /// The record's theme line: the theme shown, its appearance, the window tokens and the terminal's colours.
    fn record_theme(&self, id: &str, theme: &boltty_state::themes::Theme) {
        let hex = |rgb: [u8; 3]| format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
        let tokens: serde_json::Map<String, Value> = COLOR_TOKENS
            .iter()
            .filter_map(|token| {
                Some((
                    (*token).to_owned(),
                    json!(format_color(theme.colors.get(token)?)),
                ))
            })
            .collect();
        let palette = &self.palette;
        self.kit.record().theme(json!({
            "record": "theme",
            "id": id,
            "appearance": theme.appearance.as_str(),
            "tokens": tokens,
            "terminal": {
                "background": hex(palette.background),
                "foreground": hex(palette.foreground),
                "cursor": hex(palette.cursor),
                "selection": hex(palette.selection),
                "ansi": palette.ansi.iter().map(|rgb| hex(*rgb)).collect::<Vec<_>>(),
            },
        }));
    }

    /// The corner step every frame draws at, from the settings; a value that is none of the four draws Default and
    /// is named in the notice (and on the error output) once.
    pub(super) fn apply_corners(&mut self, config: &Config) {
        let faults = self.kit.record().faults();
        crate::tokens::set_corners(crate::tokens::Corners {
            step: config.corner_roundness,
            faults,
        });
        // The planted fault `corner-bad-silent` says nothing about an unknown value.
        let now = config
            .corner_roundness_unknown
            .as_deref()
            .filter(|_| !faults.is("corner-bad-silent"))
            .map(boltty_state::config::roundness_notice);
        if now == self.corners_notice {
            return;
        }
        let before = std::mem::replace(&mut self.corners_notice, now.clone());
        if let Some(sentence) = &now {
            eprintln!("boltty: {sentence}");
            self.notice = now;
        } else if self.notice == before {
            self.notice = None;
        }
    }

    /// The notice about Omarchy's theme: a new sentence shows (and goes to the error output once); none takes the
    /// last one back, unless another notice has replaced it since.
    fn omarchy_notice_changed(&mut self, now: Option<String>) {
        if now == self.omarchy_notice {
            return;
        }
        let before = std::mem::replace(&mut self.omarchy_notice, now.clone());
        if let Some(sentence) = &now {
            eprintln!("boltty: {sentence}");
            self.notice = now;
        } else if self.notice == before {
            self.notice = None;
        }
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
                // The colours as shown, Omarchy's too: the saved theme no longer follows it.
                let faults = self.kit.record().faults();
                let omarchy = self
                    .omarchy
                    .in_use(&file, &is_set, faults)
                    .then(|| self.omarchy.theme());
                let mut theme = window_theme(&file, &is_set, &self.themes, None, omarchy.as_ref())?;
                if field(0).is_empty() {
                    return Err("Save as new theme: the theme needs a name".into());
                }
                field(0).clone_into(&mut theme.name);
                let id = self.themes.save_new(field(1), &theme)?;
                let mut changes = theme_choice(&file, theme.appearance, &id);
                // Saved from Omarchy's colours, the window shows the saved theme in its mode from now on (the planted
                // fault keeps following Omarchy).
                if omarchy.is_some() {
                    changes.retain(|(key, _)| *key != "theme");
                    let mode = if faults.is("omarchy-saved-theme-follows") {
                        "omarchy"
                    } else {
                        theme.appearance.as_str()
                    };
                    changes.push(("theme", Some(json!(mode))));
                }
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
            // The Add agent editor has its own Done and no Apply.
            SheetKind::AddAgent => return Ok(()),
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
        crate::ensure_config_fonts(config, &is_set, cx);
        let (text, font_notice) = crate::usable_text(
            crate::text_settings(config, &is_set),
            &cx.text_system().all_font_names(),
        );
        self.text = text;
        if font_notice.is_some() {
            self.notice = font_notice;
        }
        self.blink = Blink::from_config(config, self.gnome_blink);
        // The planted fault `line-programs-not-followed` leaves the panes on the programs they had.
        if !self.kit.record().faults().is("line-programs-not-followed") {
            self.inputs.set_line_editors(&config.line_input_programs);
        }
        self.inputs.set_history_ctrl_r(config.history_ctrl_r);
        self.compose
            .configure(crate::pane::compose_settings(config));
        self.worktree_template = config.worktree_folder.clone();
        // The window-wide Command input changed: every pane follows it, as new panes will.
        self.follow_command_input(!self.overrides.editor_mode(config), cx);
        for (id, (pane, _)) in &self.panes {
            let input = self.pane_input(id);
            pane.update(cx, |pane, cx| {
                pane.configure(&self.text, self.blink, input, cx);
            });
        }
        self.retext_editors(cx);
    }

    /// Asks the session server for Post-AI mode on or off and follows its answer: the agent controls (each pane's
    /// agent access switch and Agent button, the tools panel's Agents tool, the status line's agent count) go
    /// away or come back with it. The server has the last word: one started with --post-ai keeps it on, which
    /// Settings' banner then says, as today's window does, and from then on the General page shows the switch
    /// locked on.
    pub(super) fn apply_post_ai(&mut self, requested: bool, cx: &mut Context<Self>) {
        let mut locked = self.settings.post_ai_locked();
        match request_log::exchange(&self.client, 4, "post_ai", &json!({"enabled": requested})) {
            Ok(reply) => {
                // A reply without the flag is read as Post-AI on: hiding agent controls is the safe mistake.
                self.post_ai = reply["post_ai"].as_bool().unwrap_or(true);
                if !requested && self.post_ai {
                    locked = true;
                    self.settings
                        .set_problem("The server keeps AI features off until restarted.".into());
                }
            }
            Err(error) => self.notice = Some(format!("AI features: {}", error.message)),
        }
        self.post_ai_changed(locked, cx);
    }

    /// Post-AI mode went on at the session server (an owner's post_ai, not this window's Settings): the window
    /// hides what the mode hides, as when Settings turns it on. The planted fault `postai-shows-help` leaves the
    /// window as it was.
    pub(super) fn follow_post_ai(&mut self, cx: &mut Context<Self>) {
        if self.kit.record().faults().postai_shows_help() {
            return;
        }
        self.post_ai = true;
        let locked = self.settings.post_ai_locked();
        self.post_ai_changed(locked, cx);
        cx.notify();
    }

    /// What follows a change of Post-AI mode: Settings' switch, the panes' block actions and the tools panel.
    fn post_ai_changed(&mut self, locked: bool, cx: &mut Context<Self>) {
        self.settings.set_post_ai(self.post_ai, locked);
        // The blocks' actions offer Ask agent only outside Post-AI.
        let post_ai = self.post_ai;
        for (pane, _) in self.panes.values() {
            pane.update(cx, |pane, cx| pane.set_post_ai(post_ai, cx));
        }
        if post_ai {
            self.reviews_post_ai(cx);
            // The help panel's own window goes with AI features (the planted `helpwin-survives-postai` keeps it).
            if !self.kit.record().faults().is("helpwin-survives-postai") {
                self.close_help_window(cx);
            }
        }
        // The panel's data was read for the tools offered before; read it again for the tools offered now.
        self.status.tools = ToolsData::default();
        self.read_now(cx);
    }
}
