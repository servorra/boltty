//! "Start an agent": the agent picker, opened by Ctrl+Shift+G or the Agent segment of a pane's Shell | Agent switch.
//! It lists the configured agent tools (one not installed is greyed, never hidden), narrowed by what is typed; the
//! arrows move, Enter starts the selected tool in a new pane with its agent access as configured, and Left or Right
//! switches between a split to the right of the focused pane and a new tab. A window started with --post-ai opens
//! no picker. What is listed and the filtering are boltty-state's `agent_picker`; this draws it in the popover.

use boltty_state::config::AgentTool;
use boltty_core::layout::Axis;
use boltty_state::{
    agent_picker::{AgentChoice, AgentPicker},
    keys::{Action, Chord, Key, Mods, action_for},
    list_selection::ListKey,
};
use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Styled, Window, div, point, px,
};
use serde_json::json;

use super::{MainWindow, SCREEN, TOOLS_TOGGLE_ID, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    icons::Icon,
    popover::{Opener, Placement},
    text_field::{Look, TextField},
    tokens as t,
};

/// The picker's screen name in the control record.
const SCREEN_NAME: &str = "agent-picker";
/// Control ids of the tool rows, one per shown tool in order.
const ROW_IDS: u32 = 1;
const ROWS: Group = Group::vertical("agent-picker-tools");
/// What the empty query line says.
const PROMPT: &str = "Start an agent";

/// What the window keeps for the picker: the config's agent tools and their access, the open picker's list, and the
/// tool a new terminal is being started for.
pub(super) struct AgentTools {
    tools: Vec<AgentTool>,
    /// Whether a pane started for an agent gets agent access (read + run in that pane only).
    access: bool,
    picker: AgentPicker,
    /// The picker's filter field.
    field: TextField,
    /// The focused pane's folder when the picker opened, as the footer shows it.
    folder: String,
    /// Set while `new_tab` or `split` starts the terminal for an agent.
    pending: Option<AgentTool>,
    /// The terminal `spawn_terminal` opened for that agent.
    opened: Option<String>,
}

impl AgentTools {
    /// The configured agent tools, after Settings changed them.
    pub(super) fn set_tools(&mut self, tools: Vec<AgentTool>) {
        self.tools = tools;
    }

    pub(super) fn new(tools: Vec<AgentTool>, access: bool) -> Self {
        AgentTools {
            tools,
            access,
            picker: AgentPicker::default(),
            field: TextField::default(),
            folder: String::new(),
            pending: None,
            opened: None,
        }
    }

    /// Whether the next pane started for an agent gets agent access, after the config changed it; panes already
    /// started keep theirs.
    pub(super) fn set_access(&mut self, access: bool) {
        self.access = access;
    }
}

impl MainWindow {
    /// Ctrl+Shift+G opens the picker, or closes it when it is open. True when the key was that one.
    pub(super) fn agent_picker_key(
        &mut self,
        chord: Chord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if action_for(chord) != Some(Action::ToggleAgentPicker) {
            return false;
        }
        if self.kit.record().faults().picker_unbound() {
            return true;
        }
        if self.popover.screen() == Some(SCREEN_NAME) {
            self.close_popover(window, cx);
            return true;
        }
        let pane = self.focused_pane(window, cx);
        let opener = Opener::focused_control(&self.kit, window)
            .or_else(|| {
                Opener::control(&self.kit, SCREEN, TOOLS_TOGGLE_ID).map(|opener| Opener {
                    pane: pane.clone(),
                    control: None,
                    ..opener
                })
            })
            .or_else(|| pane.map(|pane| Opener::point(point(px(0.0), px(0.0)), pane)));
        if let Some(opener) = opener {
            self.open_agent_picker(opener, window, cx);
        }
        true
    }

    /// Whether the input offers Agent mode: not in Post-AI mode (the planted fault `postai-agent-mode` offers it
    /// there too).
    pub(super) fn agent_mode_offered(&self) -> bool {
        self.ai_controls_drawn() || self.kit.record().faults().postai_agent_mode()
    }

    /// The name of configured agent tool `index`.
    pub(super) fn agent_tool_name(&self, index: usize) -> Option<String> {
        self.agent_tools
            .tools
            .get(index)
            .map(|tool| tool.name.clone())
    }

    /// The config's agent tools.
    pub(super) fn agent_tools_list(&self) -> &[AgentTool] {
        &self.agent_tools.tools
    }

    /// How many agent tools the config has.
    pub(super) fn agent_tool_count(&self) -> usize {
        self.agent_tools.tools.len()
    }

    /// Opens the picker with every configured tool, the first installed one selected; nothing with --post-ai.
    fn open_agent_picker(&mut self, opener: Opener, window: &mut Window, cx: &mut Context<Self>) {
        if self.post_ai {
            return;
        }
        let path = std::env::var_os("PATH");
        let choices = self
            .agent_tools
            .tools
            .iter()
            .map(|tool| AgentChoice {
                name: tool.name.clone(),
                command: tool.command.clone(),
                installed: boltty_client::agent_launch::installed(&tool.command, path.as_deref()),
            })
            .collect();
        self.agent_tools.picker = AgentPicker::new(choices);
        self.agent_tools.field = TextField::default();
        self.agent_tools.folder = opener
            .pane
            .as_deref()
            .and_then(|pane| self.pane_folder(pane))
            .unwrap_or_else(|| "the focused pane's folder".into());
        self.popover.open(
            SCREEN_NAME,
            opener,
            Placement::Centred {
                top: t::TITLE_BAR_HEIGHT + t::SPACE_12,
            },
            window,
            cx,
        );
        self.restart_agent_list();
        cx.notify();
    }

    /// The pane's folder as the picker's footer shows it, home written as ~.
    fn pane_folder(&self, pane: &str) -> Option<String> {
        let reply = self
            .client
            .exchange(3, "terminal_cwd", &json!({"tab_id": pane}))
            .ok()?;
        Some(boltty_state::blocks::home_short(
            reply["cwd"].as_str()?,
            self.home_folder().as_deref(),
        ))
    }

    /// After the list changed: its rows counted again, the first installed one selected.
    fn restart_agent_list(&mut self) {
        self.popover
            .restart_list(self.agent_tools.picker.shown().len());
        if let Some(row) = self.agent_tools.picker.first_row() {
            self.popover.select_row(row);
        }
    }

    /// A key while the picker itself has the keyboard (no row has it): the list's keys, Left and Right, typing and
    /// Backspace. True when the picker took it.
    fn agent_picker_typed(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(chord) = chord_of(&event.keystroke) else {
            return false;
        };
        let field = self.agent_tools.field.clone();
        match self.popover.list_key_under(chord, field.is_empty()) {
            ListKey::Moved => return true,
            ListKey::Pick(row) => {
                self.start_agent_row(row, window, cx);
                return true;
            }
            ListKey::Ignored => {}
        }
        // With nothing typed there is no caret to move: the arrows choose where the agent opens.
        if matches!(chord.key, Key::Left | Key::Right) && chord.mods == Mods::NONE && field.is_empty() {
            self.agent_tools.picker.toggle_new_tab();
            return true;
        }
        let Some(told) = field.key(event, cx) else {
            return false;
        };
        if self.field_told(told, cx) {
            self.agent_filtered();
        }
        true
    }

    /// After the filter changed: the list is narrowed to it.
    fn agent_filtered(&mut self) {
        self.agent_tools.picker.set_query(&self.agent_tools.field.text());
        self.restart_agent_list();
    }

    /// Starts the tool on shown row `row`, if it is installed, and closes the picker.
    fn start_agent_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(choice) = self.agent_tools.picker.pick(row) else {
            return;
        };
        if self.worktrees.picker_switch {
            let index = self.agent_tools.tools.iter().position(|tool| tool.name == choice.name);
            self.close_popover(window, cx);
            self.worktree_entry(0, index, window, cx);
            return;
        }
        // The configured tool itself, so a tool with acp_command starts in Blocks.
        let tool = self
            .agent_tools
            .tools
            .iter()
            .find(|tool| tool.name == choice.name && tool.command == choice.command)
            .cloned()
            .unwrap_or_else(|| AgentTool {
                name: choice.name.clone(),
                command: choice.command.clone(),
                ..AgentTool::default()
            });
        let new_tab = self.agent_tools.picker.new_tab();
        self.close_popover(window, cx);
        self.act(window, cx, |this, window, cx| {
            this.start_agent(tool, new_tab, None, window, cx)
        });
    }

    /// Starts an agent tool in a split to the right of the focused pane, or in a new tab, with `task` as its first
    /// prompt when there is one. A tool with `acp_command` starts in Blocks (the session server runs it as the new
    /// pane's ACP agent, in the focused pane's folder); any other has its command typed into the new pane's shell.
    fn start_agent(
        &mut self,
        tool: AgentTool,
        new_tab: bool,
        task: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        check_installed(&tool)?;
        let tool = self.planted_agent_prompt(tool);
        let source = self.focused_pane(window, cx);
        self.agent_tools.pending = Some(tool.clone());
        let result = if new_tab {
            self.new_tab(window, cx)
        } else {
            self.split(Axis::Columns, window, cx)
        };
        self.agent_tools.pending = None;
        if let Some(id) = self.agent_tools.opened.take() {
            if tool.acp_command.is_some() {
                self.start_acp_agent(id, source.unwrap_or_default(), tool, task, window, cx);
            } else {
                // A task reaches a terminal tool on its command line, put there by the caller.
                self.type_agent_command(id, tool, window, cx);
            }
        }
        result
    }

    /// Enter in pane `pane`'s input in Agent mode: its agent tool starts with `text` as the task, in this pane, or in a
    /// split to the right with Alt held (Y42 B). The planted faults `start-in-new-pane` and `alt-enter-same-pane` swap
    /// the two.
    pub(super) fn start_agent_from_input(
        &mut self,
        pane: &str,
        text: String,
        split: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.post_ai {
            return;
        }
        let faults = self.kit.record().faults();
        let split = if split {
            !faults.alt_enter_same_pane()
        } else {
            faults.start_in_new_pane()
        };
        let Some(entity) = self.panes.get(pane).map(|(entity, ..)| entity.clone()) else {
            return;
        };
        let index = entity
            .read(cx)
            .input_shown()
            .map_or(0, |shown| shown.agent_tool);
        let Some(tool) = self.agent_tools.tools.get(index).cloned() else {
            self.notice = Some("No agent tools in the config (\"agents\").".into());
            cx.notify();
            return;
        };
        let mut tool = tool;
        let mut task = Some(text.clone());
        if tool.acp_command.is_none() {
            // The task goes on the command line, quoted for the shell that will read that line: the one at this
            // pane's prompt (a nested shell included), or for a split the shell a new pane starts. Refused, the
            // task stays in the input with the reason.
            let shell = if split || faults.task_quote_env_shell() {
                self.new_pane_shell()
            } else {
                self.reading_program(pane)
            };
            let task_faults = boltty_client::agent_launch::TaskFaults {
                posix_only: faults.task_quote_posix_only(),
                unknown_as_posix: faults.task_quote_unknown_as_posix(),
                dash_typed: faults.task_dash_typed(),
                controls_typed: faults.task_controls_typed(),
            };
            match boltty_client::agent_launch::task_line(&tool.command, &text, &shell, task_faults) {
                Ok(line) => tool.command = line,
                Err(reason) => {
                    entity.update(cx, |pane, cx| pane.refuse_task(&text, reason, cx));
                    return;
                }
            }
            task = None;
        }
        entity.update(cx, |pane, cx| pane.set_agent_mode(false, cx));
        let pane = pane.to_owned();
        self.act(window, cx, move |this, window, cx| {
            if split {
                return this.start_agent(tool, false, task, window, cx);
            }
            check_installed(&tool)?;
            let tool = this.planted_agent_prompt(tool);
            if tool.acp_command.is_some() {
                this.start_acp_agent(pane.clone(), pane, tool, task, window, cx);
            } else {
                this.type_agent_command(pane, tool, window, cx);
            }
            Ok(())
        });
    }

    /// The planted `agent-gets-prompt`: with a global system prompt set, the agent's command lines take
    /// `--append-system-prompt <that text>`. Boltty never does this: a coding agent is started as the user set it up.
    fn planted_agent_prompt(&self, mut tool: AgentTool) -> AgentTool {
        if !self.kit.record().faults().is("agent-gets-prompt") {
            return tool;
        }
        let text = self
            .settings
            .config()
            .and_then(|config| config.ai.system_prompt.text.clone())
            .filter(|text| !text.is_empty());
        if let Some(text) = text {
            let option = format!(" --append-system-prompt '{}'", text.replace('\'', "'\\''"));
            tool.command.push_str(&option);
            if let Some(acp) = tool.acp_command.as_mut() {
                acp.push_str(&option);
            }
        }
        tool
    }

    /// The program that reads pane `pane`'s line now (its shell at the prompt, or a shell started in it), as the
    /// server names it; the shell a new pane starts when the server cannot say.
    fn reading_program(&self, pane: &str) -> String {
        self.client.exchange(3, "terminal_info", &json!({"tab_id": pane}))
            .ok()
            .and_then(|reply| reply["program"].as_str().map(str::to_owned))
            .unwrap_or_else(|| self.new_pane_shell())
    }

    /// The shell the session server starts in a new pane.
    fn new_pane_shell(&self) -> String {
        self.client.exchange(3, "shell_defaults", &json!({}))
            .ok()
            .and_then(|reply| reply["argv"][0].as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    /// Starts `tool`'s ACP command as pane `id`'s agent in pane `source`'s folder, then sends `task`, off the window's
    /// thread. A failure shows in the status line.
    fn start_acp_agent(
        &mut self,
        id: String,
        source: String,
        tool: AgentTool,
        task: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let client = self.client.clone();
        let home = self.home_folder();
        cx.spawn_in(window, async move |this, cx| {
            let started = cx
                .background_executor()
                .spawn(async move {
                    let argv = tool.acp_argv().ok_or_else(|| {
                        format!(
                            "{}: its acp_command has a quote that is not closed",
                            tool.name
                        )
                    })?;
                    let cwd = client
                        .exchange(3, "terminal_cwd", &json!({"tab_id": source}))
                        .ok()
                        .and_then(|reply| reply["cwd"].as_str().map(str::to_owned))
                        .or(home)
                        .unwrap_or_else(|| "/".into());
                    client
                        .exchange(
                            3,
                            "agent_tool_set",
                            &json!({"tab_id": id, "name": tool.name}),
                        )
                        .map_err(|e| e.to_string())?;
                    client
                        .exchange(
                            4,
                            "agent_start",
                            &json!({"tab_id": id, "argv": argv, "cwd": cwd}),
                        )
                        .map_err(|e| format!("{} did not start: {e}", tool.name))?;
                    if let Some(task) = task {
                        client
                            .exchange(4, "agent_prompt", &json!({"tab_id": id, "text": task}))
                            .map_err(|e| format!("{} did not get the task: {e}", tool.name))?;
                    }
                    Ok::<(), String>(())
                })
                .await;
            if let Err(message) = started {
                let _ = this.update(cx, |this, cx| {
                    this.notice = Some(message);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Types the tool's command into its new terminal once the shell has drawn its prompt, off the window's thread,
    /// so the window draws the new pane meanwhile. A failure closes that terminal and shows in the status line.
    fn type_agent_command(
        &mut self,
        id: String,
        tool: AgentTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let client = self.client.clone();
        let early = self.kit.record().faults().task_typed_before_prompt();
        cx.spawn_in(window, async move |this, cx| {
            let typed = cx
                .background_executor()
                .spawn(async move { boltty_client::agent_launch::type_line(&client, &id, &tool.command, early) })
                .await;
            if let Err(message) = typed {
                // A window closed meanwhile has no status line to show the failure in.
                let _ = this.update(cx, |this, cx| {
                    this.notice = Some(message);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// A new terminal for `new_tab` or `split`: for the tool being started, when one is (its command is typed once the
    /// pane is in the workspace), else the shell.
    pub(super) fn spawn_terminal(
        &mut self,
        focused: Option<&str>,
        rows: usize,
        cols: usize,
    ) -> Result<String, String> {
        self.take_new_group()?;
        // The pane is told the window's appearance, on a server that takes it.
        // The planted fault `logo-every-tab` asks for the first-start logo in every new pane.
        let extras = boltty_client::window_tools::RunExtras {
            appearance: self.run_extras.then_some(self.appearance.as_str()),
            logo_first: self.run_extras && self.kit.record().faults().is("logo-every-tab"),
        };
        if let Some(cwd) = self.worktrees.spawn_cwd.clone() {
            return boltty_client::window_tools::new_terminal_extra(
                &self.client,
                focused,
                Some(&cwd),
                false,
                rows,
                cols,
                extras,
            );
        }
        let Some(tool) = &self.agent_tools.pending else {
            return boltty_client::window_tools::new_terminal_extra(
                &self.client,
                focused,
                None,
                false,
                rows,
                cols,
                extras,
            );
        };
        let id = boltty_client::agent_launch::open(
            &self.client,
            tool,
            focused,
            None,
            self.agent_tools.access,
            rows,
            cols,
        )?;
        self.agent_tools.opened = Some(id.clone());
        Ok(id)
    }

    /// The picker: the query line, the tools, and a footer saying where the agent opens, in which folder and with
    /// what access.
    pub(super) fn agent_picker(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = self.colors.clone();
        let hair = t::hairline(window.scale_factor());
        let picker = &self.agent_tools.picker;
        let look = Look {
            text: t::TEXT_TITLE,
            line: (t::TEXT_TITLE * std::f32::consts::GOLDEN_RATIO).round(),
            caret: (t::CARET_WIDTH, t::PALETTE_CARET_HEIGHT),
            placeholder: Some((PROMPT.into(), colors.muted_foreground)),
            ..Look::new("agents", SCREEN_NAME, None, &colors, self.kit.record())
        }
        .typed_with(self.popover.own_focus());
        let tell = Self::field_tell(cx, |this, _, _| this.agent_filtered());
        // The card's top edge and the line under the query are inside the input's height.
        let input = div()
            .relative()
            .flex()
            .items_center()
            .h(px(t::PALETTE_INPUT_HEIGHT - hair))
            .px(px(t::SPACE_12))
            .border_b(px(hair))
            .border_color(paint(colors.border, 1.0))
            .text_size(px(t::TEXT_TITLE))
            .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
            .child(self.agent_tools.field.clone().into_line(look, tell))
            .child(self.kit.record().landmark_with_text("popover-input", 0, picker.query().to_owned()));
        let mut rows = div().flex().flex_col().p(px(t::POPOVER_PADDING));
        let selected = self
            .popover
            .selected_row()
            .filter(|_| self.popover.holds_keyboard(window));
        let shown: Vec<AgentChoice> = picker.shown().into_iter().cloned().collect();
        if shown.is_empty() {
            let empty = if self.agent_tools.tools.is_empty() {
                "No agent tools in the config (\"agents\")."
            } else {
                "No agent tool matches."
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(t::PALETTE_ROW_HEIGHT))
                    .px(px(t::SPACE_8))
                    .text_size(px(t::TEXT_TITLE))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(empty),
            );
        }
        for (index, choice) in shown.iter().enumerate() {
            let this = cx.entity();
            let detail = if choice.installed {
                choice.command.clone()
            } else {
                "not installed".to_owned()
            };
            let row = Control::new(
                Kind::PaletteRow,
                ROW_IDS + index as u32,
                choice.name.clone(),
            )
            .group(ROWS)
            .icon(Icon::Agent)
            .keys(detail)
            .enabled(choice.installed)
            .checked(selected == Some(index))
            .on_click(move |window, cx| {
                this.update(cx, |this, cx| this.start_agent_row(index, window, cx));
            });
            // The pointer selects the installed tool under it, as the keyboard does, so one row is lit at a time.
            let hover = cx.entity();
            let installed = choice.installed;
            let row = div()
                .w_full()
                .on_mouse_move(move |_, _, cx| {
                    hover.update(cx, |this, cx| {
                        if installed && this.popover.selected_row() != Some(index) {
                            this.popover.select_row(index);
                            cx.notify();
                        }
                    });
                })
                .child(self.kit.build(SCREEN_NAME, row, window, cx));
            rows = rows.child(row);
        }
        let opens_in = if picker.new_tab() {
            "Opens in a new tab"
        } else {
            "Opens in a split to the right"
        };
        let access = if self.agent_tools.access {
            "read + run, this pane only"
        } else {
            "off"
        };
        let footer = div()
            .flex()
            .items_center()
            .h(px(t::STATUS_HEIGHT))
            .px(px(t::SPACE_12))
            .border_t(px(hair))
            .border_color(paint(colors.border, 1.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(t::TEXT_STATUS))
            .text_color(paint(colors.muted_foreground, 1.0))
            .child(format!(
                "{opens_in} (\u{2190} \u{2192}) \u{b7} {} \u{b7} Agent access: {access}",
                self.agent_tools.folder
            ));
        // "New git worktree": Enter then opens the New worktree dialog with the selected tool, instead of starting it.
        let switcher = cx.entity();
        let worktree = Control::new(Kind::Switch, 900, "New git worktree")
            .checked(self.worktrees.picker_switch)
            .on_click(move |_, cx| {
                switcher.update(cx, |this, cx| {
                    this.worktrees.picker_switch = !this.worktrees.picker_switch;
                    cx.notify();
                })
            });
        let content = div()
            .flex()
            .flex_col()
            .w(px(t::PALETTE_WIDTH))
            .font_family(interface_font())
            .child(input)
            .child(rows)
            .child(
                div()
                    .flex()
                    .items_center()
                    .px(px(t::SPACE_12))
                    .py(px(t::SPACE_4))
                    .child(self.kit.build(SCREEN_NAME, worktree, window, cx)),
            )
            .child(footer);
        let keys = cx.entity();
        let closer = cx.entity();
        self.popover.element(
            &self.kit,
            &colors,
            content.into_any_element(),
            move |event, window, cx: &mut App| {
                keys.update(cx, |this, cx| {
                    if this.popover.holds_keyboard(window)
                        && this.agent_picker_typed(event, window, cx)
                    {
                        cx.stop_propagation();
                        cx.notify();
                    }
                });
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )
    }
}

/// Whether the tool's program (its ACP command's, when it has one) is installed.
fn check_installed(tool: &AgentTool) -> Result<(), String> {
    let command = tool.acp_command.as_deref().unwrap_or(&tool.command);
    let path = std::env::var_os("PATH");
    if boltty_client::agent_launch::installed(command, path.as_deref()) {
        return Ok(());
    }
    Err(format!(
        "{} is not installed: {} is not on PATH",
        tool.name,
        boltty_client::agent_launch::program(command)
    ))
}
