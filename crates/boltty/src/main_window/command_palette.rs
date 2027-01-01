//! The command palette: a search line, the commands it finds, and a footer, centred near the top of the window. It
//! opens with Ctrl+Shift+P or a click on the title bar's search box and lists what boltty-state's palette model finds
//! for what is typed (`boltty_state::command_palette`, which holds the matching rule). The arrows, Home and End move
//! the selection, Enter or a click runs the command, and Esc closes it; either way the keyboard goes back to the pane
//! that had it, which is also where a typed command runs.

use boltty_core::layout::Axis;
use boltty_state::{
    command_palette::{Command, Context as PaletteContext, Entry, QUERY_LIMIT, entries, rank, scroll_to_show},
    field_paste::Rule,
    keys::{Action, Chord, Key, action_for, chords_for},
    line_field::LineField,
    list_selection::ListKey,
};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, Keystroke,
    Modifiers, ParentElement, Styled, Window, div, px, svg,
};

use super::{MainWindow, SCREEN as MAIN_SCREEN, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    popover::{Area, Opener, Placement},
    text_field::{Look, TextField},
    tokens as t,
};

/// The palette's name in the control record.
pub(super) const SCREEN: &str = "palette";
/// The title bar's search box, a control of the main window (3 is the Settings button beside it).
pub(super) const SEARCH_BOX_ID: u32 = 4;
/// The rows' control ids: this plus the row's place in the list.
const FIRST_ROW_ID: u32 = 100;
const ROWS: Group = Group::vertical("palette-rows");
const PLACEHOLDER: &str = "Type a command or search\u{2026}";
const SEARCH_BOX_LABEL: &str = "Search or run a command";
const FOOTER: &str = "Enter runs \u{b7} Esc closes";
const NOTHING_FOUND: &str = "No matching commands.";
/// The pane the palette opened over, as a "Run" row names it.
const PANE_NAME: &str = "this pane";

/// What the open palette keeps: what was typed, the pane it opened over, and the first row in view.
#[derive(Default)]
pub(super) struct PaletteState {
    query: TextField,
    pane: Option<String>,
    first: usize,
}

/// A command's icon, by what it does.
fn icon_of(command: &Command) -> Icon {
    match command {
        Command::NewTab => Icon::Plus,
        Command::SplitRight => Icon::SplitRight,
        Command::SplitDown => Icon::SplitDown,
        Command::ClosePane | Command::HideEditor => Icon::Close,
        Command::ShowEditor => Icon::File,
        Command::ToggleToolsPanel | Command::ToggleSideTabs => Icon::Sidebar,
        Command::OpenSettings => Icon::Settings,
        Command::OpenAccounts => Icon::Shield,
        Command::OpenServers => Icon::Terminal,
        Command::CompactConversation | Command::OpenHelpWindow => Icon::Message,
        Command::About => Icon::Agent,
        Command::ResumeAgents => Icon::Shield,
        Command::RestartServer | Command::ResetServer | Command::UpdateServer => Icon::Reset,
        Command::MoveProject(_) | Command::PlaceTab | Command::PlaceTabBack => Icon::Folder,
        Command::StopServer | Command::StopRemoteServer | Command::Disconnect => Icon::Close,
        Command::ConnectHost => Icon::Plus,
        Command::MoveTabToNewWindow
        | Command::MoveTabToWindow(_)
        | Command::MoveProjectToNewWindow
        | Command::MoveProjectToWindow(_)
        | Command::MergeWindows => Icon::Sidebar,
        Command::ReopenClosedWindow => Icon::Reset,
        Command::SearchHistory => Icon::Search,
        Command::NewWorktree(_) | Command::Worktrees => Icon::Folder,
        Command::GoToTab(_) | Command::Run(_) | Command::ToggleClassic => Icon::Terminal,
        Command::Action(action) => match action {
            Action::FindInScrollback => Icon::Search,
            Action::OpenFile => Icon::File,
            Action::Copy | Action::CopyMode => Icon::Copy,
            Action::Paste => Icon::Paste,
            Action::ZoomReset => Icon::Reset,
            Action::ToggleAgentPicker | Action::ToggleAgentAccess | Action::ToggleAsk => {
                Icon::Agent
            }
            Action::ToggleHelp => Icon::Message,
            Action::ToggleSideShell => Icon::Terminal,
            Action::StopAgents => Icon::Shield,
            _ => Icon::Terminal,
        },
    }
}

/// The key press that a chord stands for, as gpui would report it: a palette command replays its shortcut with it.
fn keystroke_of(chord: Chord) -> Keystroke {
    let key = match chord.key {
        Key::Char(ch) => ch.to_string(),
        Key::Enter => "enter".into(),
        Key::Escape => "escape".into(),
        Key::Tab => "tab".into(),
        Key::Backspace => "backspace".into(),
        Key::Delete => "delete".into(),
        Key::Insert => "insert".into(),
        Key::Up => "up".into(),
        Key::Down => "down".into(),
        Key::Left => "left".into(),
        Key::Right => "right".into(),
        Key::Home => "home".into(),
        Key::End => "end".into(),
        Key::PageUp => "pageup".into(),
        Key::PageDown => "pagedown".into(),
        Key::F(number) => format!("f{number}"),
    };
    Keystroke {
        modifiers: Modifiers {
            control: chord.mods.ctrl,
            alt: chord.mods.alt,
            shift: chord.mods.shift,
            ..Modifiers::default()
        },
        key,
        key_char: None,
    }
}

impl MainWindow {
    /// Ctrl+Shift+P opens the palette, or closes it when it is open. True when the key was that one.
    pub(super) fn palette_key(
        &mut self,
        chord: boltty_state::keys::Chord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if action_for(chord) != Some(Action::ToggleCommandPalette) {
            return false;
        }
        if self.popover.screen() == Some(SCREEN) {
            self.close_popover(window, cx);
        } else {
            self.open_palette(window, cx);
        }
        true
    }

    /// The title bar's search box: a field that opens the palette when clicked.
    pub(super) fn search_box(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.entity();
        let mut field = Control::new(Kind::Field, SEARCH_BOX_ID, SEARCH_BOX_LABEL)
            .icon(Icon::Search)
            .width(t::SEARCH_BOX_WIDTH)
            .on_click(move |window, cx| {
                this.update(cx, |this, cx| this.open_palette_from_box(window, cx));
            });
        if let Some(chord) = chords_for(Action::ToggleCommandPalette).next() {
            field = field.keys(chord.label());
        }
        self.kit.build(MAIN_SCREEN, field, window, cx)
    }

    /// A click on the search box: the press gave the box the keyboard, but the box only stands for the palette, so
    /// the pane gets it back first and the palette returns it there when it closes.
    fn open_palette_from_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self
            .focused_pane(window, cx)
            .and_then(|id| self.panes.get(&id))
            .map(|pane| pane.0.read(cx).focus_handle().clone());
        if let Some(handle) = pane {
            window.focus(&handle, cx);
        }
        self.open_palette(window, cx);
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.focused_pane(window, cx);
        let area = self
            .kit
            .bounds_of(MAIN_SCREEN, SEARCH_BOX_ID)
            .map_or_else(Area::default, Area::of);
        let opener = Opener {
            area,
            control: None,
            pane: pane.clone(),
        };
        self.palette_state = PaletteState {
            query: TextField::new(LineField::new(Rule::search(QUERY_LIMIT))),
            pane,
            ..PaletteState::default()
        };
        // The other windows the move rows name are the server's now.
        self.windows.refresh(&self.client);
        self.popover.open(
            SCREEN,
            opener,
            Placement::Centred {
                top: t::PALETTE_TOP,
            },
            window,
            cx,
        );
        self.popover.restart_list(self.palette_entries().len());
        cx.notify();
    }

    fn palette_entries(&self) -> Vec<Entry> {
        let context = PaletteContext {
            tabs: (0..self.workspace.groups.len())
                .map(|index| (self.tab_title(index), index == self.workspace.active))
                .collect(),
            pane: self
                .palette_state
                .pane
                .as_ref()
                .map(|_| PANE_NAME.to_owned()),
            side_tabs: self.vertical(),
            // A Light server's window lists the agent rows, greyed (instance.rs).
            post_ai: !self.ai_controls_drawn(),
            editor_shown: self.editor_shown(),
            editor_hidden: self.editor_hidden(),
            remote: self.remote_host().map(str::to_owned),
            windows: (self.windows.entries() == super::windows::Entries::Shown).then(|| {
                self.windows
                    .others()
                    .into_iter()
                    .map(|group| (group.id.clone(), group.title.clone()))
                    .collect()
            }),
            places: self.places_known().then(|| self.tab_placed(self.workspace.active)),
            project_moves: self.projects_move() && self.tab_project(self.workspace.active).is_some(),
        };
        let query = self.palette_state.query.text();
        let query = query.as_str();
        let mut found = entries(&context, query);
        // The help panel's own window, with AI features on: after the Help panel row when that is listed, else
        // before the offer to run the query.
        if !self.post_ai && rank(super::help_panel::OPEN_WINDOW, query).is_some() {
            let entry = Entry { label: super::help_panel::OPEN_WINDOW.to_owned(), keys: None, command: Command::OpenHelpWindow };
            let at = found
                .iter()
                .position(|entry| entry.command == Command::Action(Action::ToggleHelp))
                .map(|at| at + 1)
                .or_else(|| found.iter().position(|entry| matches!(entry.command, Command::Run(_))))
                .unwrap_or(found.len());
            found.insert(at, entry);
        }
        if self.kit.record().faults().palette_no_run() {
            found.retain(|entry| !matches!(entry.command, Command::Run(_)));
        }
        if self.kit.record().faults().is("classic-palette-row-missing") {
            found.retain(|entry| entry.command != Command::ToggleClassic);
        }
        if self.kit.record().faults().palette_no_about() {
            found.retain(|entry| entry.command != Command::About);
        }
        // With Keyboard copy mode off the window has no copy mode, so the palette does not offer it.
        if !self.window_copy_mode() {
            found.retain(|entry| entry.command != Command::Action(Action::CopyMode));
        }
        if self.kit.record().faults().palette_drops_find() {
            found.retain(|entry| entry.command != Command::Action(Action::FindInScrollback));
        }
        // The planted fault `connect-shortcut` shows a shortcut on Connect to host…, which has none.
        if self.kit.record().faults().is("connect-shortcut") {
            for entry in &mut found {
                if entry.command == Command::ConnectHost {
                    entry.keys = Some("Ctrl+Shift+J".to_owned());
                }
            }
        }
        found
    }

    /// A key while the palette's own line has the keyboard: the list's keys, then the field's. True when the key was
    /// taken.
    fn palette_typed(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.popover.holds_keyboard(window) {
            return false;
        }
        let field = self.palette_state.query.clone();
        if let Some(chord) = chord_of(&event.keystroke) {
            match self.popover.list_key_under(chord, field.is_empty()) {
                ListKey::Moved => {
                    cx.notify();
                    return true;
                }
                ListKey::Pick(index) => {
                    self.pick_palette(index, window, cx);
                    return true;
                }
                ListKey::Ignored => {}
            }
        }
        let Some(told) = field.key(event, cx) else {
            return false;
        };
        if self.field_told(told, cx) {
            self.palette_filtered(cx);
        }
        true
    }

    /// After the query changed: the list starts again at its first row.
    fn palette_filtered(&mut self, cx: &mut Context<Self>) {
        self.palette_state.first = 0;
        self.popover.restart_list(self.palette_entries().len());
        cx.notify();
    }

    /// Runs the row at `index` of the list, after closing the palette, which gives the pane back its keyboard.
    fn pick_palette(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.palette_entries().into_iter().nth(index) else {
            return;
        };
        let pane = self.palette_state.pane.take();
        self.close_popover(window, cx);
        match entry.command {
            Command::NewTab => self.act(window, cx, Self::new_tab),
            Command::SplitRight => self.act(window, cx, |this, window, cx| {
                this.split(Axis::Columns, window, cx)
            }),
            Command::SplitDown => self.act(window, cx, |this, window, cx| {
                this.split(Axis::Rows, window, cx)
            }),
            Command::ClosePane => self.act(window, cx, |this, window, cx| {
                this.close_pane(super::close_guard::Route::Palette, window, cx)
            }),
            Command::HideEditor => self.hide_editors(window, cx),
            Command::ShowEditor => self.show_hidden_editors(window, cx),
            Command::ToggleToolsPanel => self.toggle_tools(cx),
            Command::ToggleSideTabs => self.toggle_side_tabs(cx),
            Command::OpenSettings => self.open_settings_from_palette(window, cx),
            Command::OpenAccounts => self.open_accounts(window, cx),
            Command::OpenServers => self.open_servers(window, cx),
            Command::CompactConversation => self.compact_focused(window, cx),
            Command::OpenHelpWindow => self.open_help_window(window, cx),
            Command::About => self.open_about(window, cx),
            Command::ResumeAgents => self.resume_agents(cx),
            Command::ToggleClassic => match pane {
                Some(pane) => self.toggle_classic(&pane, cx),
                None => {
                    self.notice =
                        Some("No pane had the keyboard to switch its Classic mode".to_owned());
                    cx.notify();
                }
            },
            Command::RestartServer => self.restart_server(window, cx),
            Command::ResetServer => self.ask_server(true, window, cx),
            Command::MoveProject(up) => self.move_shown_project(up, window, cx),
            Command::StopServer => self.ask_server(false, window, cx),
            Command::UpdateServer => self.update_server(window, cx),
            Command::NewWorktree(agent) => self.worktree_entry(0, agent.then_some(0), window, cx),
            Command::Worktrees => self.worktree_entry(1, None, window, cx),
            Command::ConnectHost => self.open_host_picker(window, cx),
            Command::Disconnect => self.disconnect(cx),
            Command::StopRemoteServer => self.ask_stop_remote(window, cx),
            Command::PlaceTab => self.open_places_for_shown(window, cx),
            Command::PlaceTabBack => self.put_tab_back(self.workspace.active, window, cx),
            Command::MoveTabToNewWindow => self.move_shown_tab(None, window, cx),
            Command::MoveTabToWindow(id) => self.move_shown_tab(Some(&id), window, cx),
            Command::MoveProjectToNewWindow => self.move_project_of(self.workspace.active, None, window, cx),
            Command::MoveProjectToWindow(id) => self.move_project_of(self.workspace.active, Some(&id), window, cx),
            Command::MergeWindows => self.merge_windows_here(window, cx),
            Command::ReopenClosedWindow => self.open_closed_windows(window, cx),
            Command::SearchHistory => {
                if let Some(pane) = pane {
                    let query = self
                        .panes
                        .get(&pane)
                        .map(|(entity, _)| entity.read(cx).history_query())
                        .unwrap_or_default();
                    self.open_history_panel(&pane, query, window, cx);
                }
            }
            Command::GoToTab(tab) => self.act(window, cx, move |this, _, _| this.select_tab(tab)),
            Command::Run(text) => self.act(window, cx, move |this, _, _| {
                let pane = pane.ok_or("no pane had the keyboard to run the command in")?;
                this.client
                    .input(&pane, format!("{text}\r").as_bytes())
                    .map_err(|e| format!("running the command in the pane: {}", e.message))
            }),
            // The shortcut itself, pressed once the palette has closed and the pane has its keyboard back: it takes
            // the same way through the window as the key does, so the command does exactly what its shortcut does
            // and runs once. Deferred, because the press reaches this window, which is being updated now.
            Command::Action(action) => {
                // What a remote window or a Classic pane does not offer is greyed in the list; picked anyway, it does
                // nothing.
                if self.palette_refusal(&Command::Action(action), pane.as_deref()).is_some() {
                    return;
                }
                let faults = self.kit.record().faults();
                if (action == Action::StopAgents && faults.palette_stop_noop())
                    || (action == Action::ToggleAgentAccess && faults.palette_access_noop())
                {
                    return;
                }
                if let Some(chord) = chords_for(action).next() {
                    let stroke = keystroke_of(chord);
                    window.defer(cx, move |window, cx| {
                        window.dispatch_keystroke(stroke, cx);
                    });
                }
            }
        }
    }

    /// Why a palette command does nothing here: what a remote window does not offer yet, or an agent feature in a
    /// Classic `pane`.
    /// On a Light server the agent and AI commands are listed greyed with the Light reason, which wins over a remote
    /// window's.
    fn palette_refusal(&self, command: &Command, pane: Option<&str>) -> Option<String> {
        if let Some(reason) = self.light_refusal(command) {
            return Some(reason);
        }
        self.remote_refusal(command)
            .or_else(|| match command {
                Command::Action(action) => self.classic_refuses(*action, pane),
                _ => None,
            })
            .map(str::to_owned)
    }

    /// How many rows the palette shows: up to `PALETTE_VISIBLE_ROWS`, fewer when the window has less room below the
    /// palette's top for its line, footer and padding.
    fn palette_room(window: &Window) -> usize {
        let height = f32::from(window.viewport_size().height);
        let fixed = t::PALETTE_TOP
            + t::POPOVER_WINDOW_MARGIN
            + t::PALETTE_INPUT_HEIGHT
            + t::STATUS_HEIGHT
            + 2.0 * t::POPOVER_PADDING;
        let fits = ((height - fixed) / t::PALETTE_ROW_HEIGHT).floor().max(1.0) as usize;
        fits.min(t::PALETTE_VISIBLE_ROWS)
    }

    /// The open palette, drawn in the window's popover.
    pub(super) fn command_palette(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let found = self.palette_entries();
        let holds = self.popover.holds_keyboard(window);
        let room = Self::palette_room(window);
        let first = scroll_to_show(
            self.palette_state.first,
            self.popover.selected_row(),
            found.len(),
            room,
        );
        self.palette_state.first = first;
        let selected = self.popover.selected_row().filter(|_| holds);
        let mut rows = div().flex().flex_col().p(px(t::POPOVER_PADDING));
        for (index, entry) in found.iter().enumerate().skip(first).take(room) {
            let this = cx.entity();
            let mut row = Control::new(
                Kind::PaletteRow,
                FIRST_ROW_ID + index as u32,
                entry.label.clone(),
            )
            .icon(icon_of(&entry.command))
            .group(ROWS)
            .checked(selected == Some(index))
            .on_click(move |window, cx| {
                this.update(cx, |this, cx| this.pick_palette(index, window, cx));
            });
            if let Some(keys) = &entry.keys {
                row = row.keys(keys.clone());
            }
            if let Some(reason) = self.palette_refusal(&entry.command, self.palette_state.pane.as_deref()) {
                row = row.enabled(false).tooltip(reason);
            }
            let mut fields = serde_json::Map::new();
            fields.insert("text".into(), serde_json::json!(entry.label));
            fields.insert(
                "tab".into(),
                match &entry.command {
                    Command::GoToTab(tab) => serde_json::json!(tab),
                    _ => serde_json::Value::Null,
                },
            );
            // The pointer selects the row it moves over, so one row is lit at a time, as in today's palette.
            let pointer = cx.entity();
            rows = rows.child(
                div()
                    .w_full()
                    .on_mouse_move(move |_, _, cx| {
                        pointer.update(cx, |this, cx| {
                            if this.popover.selected_row() != Some(index) {
                                this.popover.select_row(index);
                                cx.notify();
                            }
                        });
                    })
                    .child(self.kit.build(SCREEN, row, window, cx))
                    .child(self.kit.record().landmark_with_fields("palette-row", (index - first) as u32, fields)),
            );
        }
        for place in found.len().saturating_sub(first).min(room)..t::PALETTE_VISIBLE_ROWS {
            self.kit.record().landmark_absent("palette-row", place as u32);
        }
        if found.is_empty() {
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .h(px(t::PALETTE_ROW_HEIGHT))
                    .text_size(px(t::TEXT_TITLE))
                    .text_color(paint(self.colors.muted_foreground, 1.0))
                    .child(NOTHING_FOUND),
            );
        }
        let hair = t::hairline(window.scale_factor());
        let content = div()
            .flex()
            .flex_col()
            .w(px(t::PALETTE_WIDTH))
            .max_w(window.viewport_size().width - px(2.0 * t::POPOVER_WINDOW_MARGIN))
            .child(self.palette_line(hair, cx))
            .child(rows)
            .child(self.palette_footer(hair));
        let keys = cx.entity();
        let closer = cx.entity();
        self.popover.element(
            &self.kit,
            &self.colors,
            content,
            move |event, window, cx| {
                keys.update(cx, |this, cx| {
                    if this.palette_typed(event, window, cx) {
                        cx.stop_propagation();
                    }
                });
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )
    }

    /// The search line: the icon, what was typed (or the placeholder) and the caret while the line has the keyboard.
    /// Its bottom edge is the line between it and the rows, inside its `PALETTE_INPUT_HEIGHT`.
    fn palette_line(&self, hair: f32, cx: &Context<Self>) -> AnyElement {
        let colors = &self.colors;
        let line = t::PALETTE_INPUT_HEIGHT - hair;
        let field = self.palette_state.query.clone();
        let typed = field.text();
        let look = Look {
            text: t::TEXT_TITLE,
            line,
            caret: (t::CARET_WIDTH, t::PALETTE_CARET_HEIGHT),
            gap: t::SPACE_2,
            placeholder: Some((PLACEHOLDER.into(), colors.muted_foreground)),
            ..Look::new("palette", SCREEN, None, colors, self.kit.record())
        }
        .typed_with(self.popover.own_focus());
        let tell = Self::field_tell(cx, |this, _, cx| this.palette_filtered(cx));
        // The text fills the line's height, so the landmark the design gate measures it in is the whole line.
        let text = div()
            .relative()
            .flex_1()
            .min_w_0()
            .font_weight(FontWeight(f32::from(t::WEIGHT_REGULAR)))
            .child(field.into_line(look, tell))
            .child(self.kit.record().landmark_with_text("popover-input", 0, typed));
        let mut row = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(line))
            .px(px(t::SPACE_16))
            .gap(px(t::SPACE_12))
            .border_b(px(hair))
            .border_color(paint(colors.border, 1.0))
            .child(
                svg()
                    .flex_none()
                    .data(Icon::Search.svg())
                    .size(px(t::ICON_SIZE_ROW))
                    .text_color(paint(colors.muted_foreground, 1.0)),
            );
        row = row.child(text);
        row.into_any_element()
    }

    /// The footer: how to run and close, in the status text. Its top edge is the line above it.
    fn palette_footer(&self, hair: f32) -> AnyElement {
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(t::STATUS_HEIGHT - hair))
            .px(px(t::SPACE_12))
            .border_t(px(hair))
            .border_color(paint(self.colors.border, 1.0))
            .text_size(px(t::TEXT_STATUS))
            .text_color(paint(self.colors.muted_foreground, 1.0))
            .child(FOOTER)
            .child(self.kit.record().landmark("popover-footer", 0))
            .into_any_element()
    }
}
