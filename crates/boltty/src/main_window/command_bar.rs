//! The command input under each terminal pane (mockup sections 1 and 2, `.input`): a hairline, a row of chips (folder,
//! git branch, shell) with the Agent access and Classic switches and the Shell | Agent | Ask switch at its right, then
//! the line being written in the terminal font with bash colours, the caret and grey ghost text from history; after Tab
//! the completion list opens above it (`completion_list.rs`). While a command runs, a full-screen program has the keys
//! or the shell sets no marks, the line says where keys go and the chips dim. A Classic pane (`classic_pane.rs`) keeps
//! only a slim chip row: folder, branch and the two switches.

use std::{cell::Cell, collections::BTreeMap, ops::Range, path::Path, rc::Rc, time::Duration};

use boltty_state::{
    command_input::Tok,
    cursor_blink::Blink,
    pane_input::{self, View},
};
use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, Entity, HighlightStyle, Hsla,
    InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Styled, StyledText,
    Window, canvas, div, px, svg,
};
use serde_json::Value;

use super::{
    MainWindow, SCREEN,
    chip_row::{Facts, Giving, Switches, chip_face, facts_side},
    worktree_tabs,
};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, Switcher, interface_font},
    grid_element::colour,
    icons::Icon,
    pane::TerminalPane,
    tokens as t,
};

/// Control ids of the inputs: each pane's input takes ten from here, by the pane's place in the window.
const INPUT_IDS: u32 = 6000;
/// The input shows at most this many lines of text; more scroll.
const MAX_LINES: usize = 8;
/// The most rows a wrapped input shows: a proposed command of 4096 bytes on a narrow pane.
const WRAP_ROWS: usize = 64;

/// What a pane's chips show, read from the server once a second.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Chips {
    folder: String,
    branch: Option<String>,
    shell: String,
    access: bool,
}

impl Chips {
    pub(super) fn set_access(&mut self, allowed: bool) {
        self.access = allowed;
    }

    /// Whether the pane's Agent access switch shows on.
    pub(super) fn access(&self) -> bool {
        self.access
    }
}

/// The fields of a pane's `pane-chips` and `pane-editing-line` landmarks: the pane's id and, for the chip row,
/// whether it is Classic.
fn pane_fields(id: &str, classic: Option<bool>) -> serde_json::Map<String, Value> {
    let mut fields = serde_json::Map::new();
    fields.insert("pane".into(), Value::String(id.to_owned()));
    if let Some(classic) = classic {
        fields.insert("classic".into(), Value::Bool(classic));
    }
    fields
}

/// Each pane's chips: its shell's folder and git branch, the shell's name and the pane's agent access. `infos` holds
/// each pane's `terminal_info` reply from this look, shared with the side tabs so a pane is asked once; `access`
/// says whether a pane's agent access is on; `home` is the home folder where the panes run.
pub(super) fn read_chips(
    ids: &[String],
    infos: &BTreeMap<String, Value>,
    access: &dyn Fn(&str) -> bool,
    home: Option<&str>,
    local_disk: bool,
) -> BTreeMap<String, Chips> {
    ids.iter()
        .map(|id| {
            let info = infos.get(id).cloned().unwrap_or_default();
            let cwd = info["cwd"].as_str().unwrap_or_default();
            let chips = Chips {
                folder: if cwd.is_empty() {
                    String::new()
                } else {
                    boltty_state::blocks::home_short(cwd, home)
                },
                // A host's folder is not on this computer's disk: its branch is not read here.
                branch: (!cwd.is_empty() && local_disk)
                    .then(|| pane_input::git_branch(Path::new(cwd)))
                    .flatten(),
                shell: info["exe"]
                    .as_str()
                    .and_then(|exe| Path::new(exe).file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                access: access(id),
            };
            (id.clone(), chips)
        })
        .collect()
}

impl MainWindow {
    /// The command input under pane `id`, the `place`-th pane of the window; None for a pane without one.
    pub(super) fn command_bar(
        &self,
        id: &str,
        place: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pane = self.panes.get(id)?.0.clone();
        let shown = pane.read(cx).input_shown();
        let Some(shown) = shown else {
            return Some(self.classic_bar(id, place, &pane, window, cx));
        };
        let (focused, primary) = {
            let read = pane.read(cx);
            (read.focus_handle().is_focused(window), read.is_primary())
        };
        // Before any pane has had the keyboard, the first pane's input speaks for the window (its landmarks).
        let speaks = primary
            || (place == 0
                && !self
                    .panes
                    .values()
                    .any(|(pane, _)| pane.read(cx).is_primary()));
        let chips = self.status.chips.get(id).cloned().unwrap_or_default();
        let dim = if shown.aside.is_some() {
            t::DISABLED_OPACITY
        } else {
            1.0
        };
        let line = match shown.aside {
            Some(aside) => div()
                .h(px(self.line_height()))
                .flex()
                .items_center()
                .font_family(interface_font())
                .text_size(px(t::TEXT_UI))
                .text_color(paint(self.colors.muted_foreground, dim))
                .child(aside.text())
                .into_any_element(),
            None => {
                let wrap = shown.asking.proposed.is_some()
                    && !self.kit.record().faults().input_scrolls_command();
                let caret = (focused, shown.caret, place, shown.blink);
                self.text_lines(&shown.view, caret, wrap, &pane, window, cx)
            }
        };
        let focus_pane = pane.clone();
        let (paste_pane, paste_dead) =
            (pane.clone(), self.kit.record().faults().middle_click_dead());
        let measured = super::completion_list::Measured::default();
        let bar = div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .px(px(t::PANE_PADDING))
            .pt(px(t::SPACE_8))
            .pb(px(t::PANE_PADDING))
            .border_t(px(t::hairline(window.scale_factor())))
            .border_color(paint(self.colors.border, 1.0))
            // The input is a text field: the I-beam, except over its chips and switch, which set their own.
            .cursor(CursorStyle::IBeam)
            // A click in the input gives the pane the keyboard.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let handle = focus_pane.read(cx).focus_handle().clone();
                window.focus(&handle, cx);
            })
            // A middle click pastes the primary selection into the text, as on every X11 text field
            // (docs/shortcuts.md, command input), and gives the pane the keyboard.
            .on_mouse_down(MouseButton::Middle, move |_, window, cx| {
                if paste_dead {
                    return;
                }
                // The pane's own middle click (on its output) must not paste a second time.
                cx.stop_propagation();
                let handle = paste_pane.read(cx).focus_handle().clone();
                window.focus(&handle, cx);
                paste_pane.update(cx, |pane, cx| pane.paste_primary(cx));
            })
            .child(self.chips_row(id, place, &chips, Some(&shown), dim, window, cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_start()
                    .gap(px(t::SPACE_8))
                    .child(self.kit.record().landmark_with_fields(
                        "pane-editing-line",
                        place,
                        pane_fields(id, None),
                    ))
                    .child(
                        // The prompt mark (mockup ❯) as the chevron icon, so it never depends on the terminal
                        // font having the glyph; in the terminal's blue.
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .h(px(self.line_height()))
                            .child(
                                svg()
                                    .data(Icon::ChevronRight.svg())
                                    .size(px(t::ICON_SIZE_BAR))
                                    .text_color(paint_rgb(self.palette.ansi[4], dim)),
                            ),
                    )
                    .child(div().flex_1().min_w_0().overflow_hidden().child(line)),
            )
            .children(self.ask_rows(id, place, &shown, speaks, window, cx))
            .child(Self::measure_bar(&measured));
        // Before any pane has had the keyboard, the first pane's input speaks for the window.
        let primary = speaks;
        let bar = if primary {
            bar.child(self.input_landmark(&shown, &pane, cx))
        } else {
            bar
        };
        let listed = shown.view.popup.is_some() && shown.aside.is_none();
        self.follow_completion_list(id, listed, focused, &measured, window, cx);
        Some(bar.into_any_element())
    }

    /// The slim bar under a Classic pane: its chip row alone (folder, branch, Agent access, Classic), no editing line.
    fn classic_bar(
        &self,
        id: &str,
        place: u32,
        pane: &Entity<TerminalPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let record = self.kit.record();
        record.set_landmark_fields("pane-editing-line", place, pane_fields(id, None));
        record.landmark_absent("pane-editing-line", place);
        let chips = self.status.chips.get(id).cloned().unwrap_or_default();
        let focus_pane = pane.clone();
        div()
            .flex_none()
            .flex()
            .flex_col()
            .px(px(t::PANE_PADDING))
            .py(px(t::SPACE_4))
            .border_t(px(t::hairline(window.scale_factor())))
            .border_color(paint(self.colors.border, 1.0))
            // A click on the row gives the pane the keyboard.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                let handle = focus_pane.read(cx).focus_handle().clone();
                window.focus(&handle, cx);
            })
            .child(self.chips_row(id, place, &chips, None, 1.0, window, cx))
            .into_any_element()
    }

    /// The `command-input` landmark of the pane that last had the keyboard (scripts/window-chrome/RECORD.md): whether
    /// the input takes keys, why it steps aside, its text and its ghost text.
    fn input_landmark(
        &self,
        shown: &crate::pane::InputShown,
        pane: &Entity<TerminalPane>,
        cx: &App,
    ) -> AnyElement {
        let text: Vec<String> = shown
            .view
            .lines
            .iter()
            .map(|line| line.iter().map(|(ch, _, _)| *ch).collect())
            .collect();
        let aside = shown.aside.map(|aside| match aside {
            pane_input::Aside::Running => "running",
            pane_input::Aside::FullScreen => "full-screen",
            pane_input::Aside::NoMarks => "no-marks",
            pane_input::Aside::Secret => "secret",
            pane_input::Aside::ShellSearch => "shell-search",
        });
        let mut fields = serde_json::Map::new();
        fields.insert(
            "takes_keys".into(),
            serde_json::Value::Bool(shown.aside.is_none()),
        );
        fields.insert(
            "aside".into(),
            aside.map_or(serde_json::Value::Null, |a| {
                serde_json::Value::String(a.into())
            }),
        );
        fields.insert(
            "aside_text".into(),
            shown.aside.map_or(serde_json::Value::Null, |aside| {
                serde_json::Value::String(aside.text().into())
            }),
        );
        fields.insert("text".into(), serde_json::Value::String(text.join("\n")));
        fields.insert(
            "ghost".into(),
            serde_json::Value::String(shown.view.ghost.clone()),
        );
        let (saved, reads) = self.inputs.saved_known();
        fields.insert("saved".into(), saved.into());
        fields.insert("saved_reads".into(), reads.into());
        let agent = shown.agent && self.agent_mode_offered();
        let mode = if shown.ask && self.ask_offered() {
            "ask"
        } else if agent {
            "agent"
        } else {
            "shell"
        };
        fields.insert("mode".into(), serde_json::Value::String(mode.into()));
        // The rows as drawn, so a gate sees whether all of a long command is in sight.
        let wrap =
            shown.asking.proposed.is_some() && !self.kit.record().faults().input_scrolls_command();
        let columns = Self::input_columns(pane, cx);
        let wraps: Vec<serde_json::Value> = input_rows(&shown.view, columns, wrap)
            .into_iter()
            .map(|(line, start, end)| {
                let end = if wrap {
                    end
                } else {
                    end.min(start.saturating_add(columns))
                };
                serde_json::Value::String(
                    shown.view.lines[line][start..end]
                        .iter()
                        .map(|(ch, _, _)| *ch)
                        .collect(),
                )
            })
            .collect();
        fields.insert("wraps".into(), serde_json::Value::Array(wraps));
        let record = self.kit.record();
        // While a task or question is refused, the reason, for the gates (agent-task-refused); absent otherwise.
        let refused = match &shown.refused {
            Some(reason) => {
                let mut why = serde_json::Map::new();
                why.insert("text".into(), serde_json::Value::String(reason.clone()));
                record.set_landmark_fields("agent-task-refused", 0, why);
                record.landmark("agent-task-refused", 0)
            }
            None => {
                record.landmark_absent("agent-task-refused", 0);
                div().into_any_element()
            }
        };
        div()
            .absolute()
            .inset_0()
            .child(record.landmark_with_fields("command-input", 0, fields))
            .child(refused)
            .into_any_element()
    }

    /// One terminal row's height in logical pixels, as the grid draws it.
    pub(super) fn line_height(&self) -> f32 {
        self.text.size * self.text.line_height
    }

    /// A pane's chip row: the facts (folder, branch and, under an editing line, the shell and the change chip), then
    /// the switches Agent access and Classic, outside any chip, then for an editing line (`shown`) the agent chip, Ask's
    /// model chip and the Shell | Agent | Ask switch. A Classic pane (`shown` None) has only the facts and switches.
    #[allow(clippy::too_many_arguments)]
    fn chips_row(
        &self,
        id: &str,
        place: u32,
        chips: &Chips,
        shown: Option<&crate::pane::InputShown>,
        dim: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = INPUT_IDS + place * 10;
        let classic = self.is_classic(id);
        let mut row = div()
            .relative()
            .flex()
            .items_center()
            .gap(px(t::SPACE_6))
            .h(px(t::CHIP_HEIGHT))
            .min_w_0()
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .child(self.kit.record().landmark_with_fields(
                "pane-chips",
                place,
                pane_fields(id, Some(classic)),
            ));
        // The left side takes the room the switches and the agent and mode controls leave, and its fact chips give way
        // inside it (`chip_row.rs`), so the switches and the Shell | Agent switch always stay inside the pane.
        // A closed compose box's draft comes first, so it never gives way.
        let lead = self
            .compose_chip(id, place, window, cx)
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect();
        let faults = self.kit.record().faults();
        // A folder, branch or program name comes from the disk or a program: none may reorder or break the row.
        let raw = faults.bidi_raw() || faults.is("chips-bidi-raw");
        let shown_text = |text: &str| worktree_tabs::shown(text, raw);
        // The planted fault `pane-switches-overflow` puts the switches after the facts with no room kept for them.
        let overflow = faults.is("pane-switches-overflow");
        let facts = Facts {
            texts: [
                (!chips.folder.is_empty()).then(|| shown_text(&chips.folder)),
                chips
                    .branch
                    .as_ref()
                    .map(|branch| format!("⎇ {}", shown_text(branch))),
                (shown.is_some() && !chips.shell.is_empty()).then(|| shown_text(&chips.shell)),
            ],
            colors: self.colors.clone(),
            dim,
            record: self.kit.record().clone(),
            place,
            giving: if faults.chips_overflow() || overflow {
                Giving::Never
            } else if faults.chips_stub() {
                Giving::Together
            } else {
                Giving::Rule
            },
        };
        let mut after: Vec<AnyElement> = Vec::new();
        // The change chip: how many files the folder's work tree has changed and by how many lines; a click opens the
        // Changes tool. Written absent for a pane without one.
        let change_text = if shown.is_some() {
            self.pane_chip_text(id)
        } else {
            String::new()
        };
        if change_text.is_empty() {
            self.kit.record().landmark_absent("change-chip", place);
        } else {
            let this = cx.entity();
            let opened = id.to_owned();
            let chip = Control::new(Kind::Chip, base + 6, change_text.clone())
                .icon(Icon::Edit)
                .on_click(move |window, cx| {
                    let opened = opened.clone();
                    this.update(cx, |this, cx| this.open_changes_tool(&opened, window, cx));
                });
            let mut fields = serde_json::Map::new();
            fields.insert("text".into(), serde_json::json!(change_text));
            after.push(
                div()
                    .relative()
                    .flex_none()
                    .child(self.kit.build(SCREEN, chip, window, cx))
                    .child(
                        self.kit
                            .record()
                            .landmark_with_fields("change-chip", place, fields),
                    )
                    .into_any_element(),
            );
        }
        let switches = Switches {
            pairs: self.pane_switches(id, base, chips, classic, dim, window, cx),
            keep_room: !overflow,
            words_go_first: faults.is("chip-words-go-first"),
        };
        let notice = shown.and_then(|shown| shown.view.notice.clone());
        row = row.child(facts_side(lead, facts, after, switches, notice));
        let Some(shown) = shown else {
            return row.into_any_element();
        };
        let agent = shown.agent && self.agent_mode_offered();
        if agent && let Some(tool) = self.agent_tool_name(shown.agent_tool) {
            // The agent Enter starts; a click on it takes the next configured tool.
            let entity = self.panes.get(id).map(|(entity, ..)| entity.clone());
            let count = self.agent_tool_count();
            let chip = Control::new(Kind::Chip, base + 3, tool)
                .group(Group::horizontal("agent-chip"))
                .icon(Icon::Agent)
                .on_click(move |_, cx| {
                    if let Some(entity) = &entity {
                        entity.update(cx, |pane, cx| pane.next_agent_tool(count, cx));
                    }
                });
            row = row.child(self.kit.build(SCREEN, chip, window, cx));
        }
        let ask = self.ask_offered() && !self.kit.record().faults().ask_segment_missing();
        // A remote window shows Ask greyed with its reason (the approved mockup).
        let ask_off = self.remote_refuses_action(boltty_state::keys::Action::ToggleAsk);
        // On a Light server Agent and Ask are greyed with the Light reason, which wins over a remote window's.
        let light = self.light_reason();
        let off: Vec<(usize, &str)> = match &light {
            Some(reason) => vec![(1, reason.as_str()), (2, reason.as_str())],
            None => ask_off.map(|reason| (2, reason)).into_iter().collect(),
        };
        if ask && shown.ask {
            row = row.child(self.ask_chip(id, base + 4, &shown.asking, window, cx));
        }
        if self.agent_mode_offered() {
            // Shell | Agent | Ask (Y42 B, Y52): in Agent mode the input takes an agent's task and Enter starts it; in
            // Ask it takes a question and Enter asks the model for a command.
            let mut segments = vec![(base + 1, "Shell"), (base + 2, "Agent")];
            if ask {
                segments.push((base + 5, "Ask"));
            }
            let entity = self.panes.get(id).map(|(entity, ..)| entity.clone());
            let selected = if shown.ask && ask {
                2
            } else {
                usize::from(agent)
            };
            let switcher = Switcher {
                narrow: false,
                off: &off,
                group: Group::horizontal("command-mode"),
                segments: &segments,
                selected,
                choose: Rc::new(move |index, window, cx: &mut App| {
                    if let Some(entity) = &entity {
                        entity.update(cx, |pane, cx| {
                            if index == 2 {
                                pane.set_ask_mode(true, cx);
                            } else {
                                pane.set_agent_mode(index == 1, cx);
                            }
                        });
                        let handle = entity.read(cx).focus_handle().clone();
                        window.focus(&handle, cx);
                    }
                }),
            };
            row = row.child(self.kit.segmented(SCREEN, &switcher, window, cx));
        }
        // The Light reason beside the first pane's input.
        if place == 0 {
            row = row.children(self.light_reason_line());
        }
        row.into_any_element()
    }

    /// The pane's two switches, each after its words and outside any chip: Agent access (not with AI features off;
    /// off and greyed in a Classic pane, with the reason as its tooltip) and Classic. The words give way when the row
    /// is short (`chip_row.rs`), never the switches.
    #[allow(clippy::too_many_arguments)]
    fn pane_switches(
        &self,
        id: &str,
        base: u32,
        chips: &Chips,
        classic: bool,
        dim: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<(Option<AnyElement>, AnyElement)> {
        let faults = self.kit.record().faults();
        let words = |text: &'static str| {
            div()
                .flex_none()
                .whitespace_nowrap()
                .text_color(paint(self.colors.muted_foreground, dim))
                .child(text)
                .into_any_element()
        };
        let mut pairs = Vec::new();
        if self.ai_controls_drawn() {
            let this = cx.entity();
            let (pane, allowed) = (id.to_owned(), chips.access);
            let mut switch = Control::new(Kind::Switch, base, "Agent access")
                .checked(allowed)
                .on_click(move |_, cx| {
                    let pane = pane.clone();
                    this.update(cx, |this, cx| this.set_access(&pane, !allowed, cx));
                });
            // The planted fault `classic-access-enabled` leaves the switch live in a Classic pane.
            if let Some(reason) = self.light_reason() {
                switch = switch.checked(false).enabled(false).tooltip(reason);
            } else if classic && !faults.is("classic-access-enabled") {
                switch = switch
                    .enabled(false)
                    .tooltip(super::classic_pane::CLASSIC_REASON);
            }
            let switch = self.kit.build(SCREEN, switch, window, cx);
            // The planted fault `switch-in-chip` draws it inside a chip face again.
            pairs.push(if faults.is("switch-in-chip") {
                let chip = chip_face(&self.colors, dim, self.kit.record())
                    .gap(px(t::SPACE_8))
                    .child("Agent access")
                    .child(switch);
                (None, chip.into_any_element())
            } else {
                (Some(words("Agent access")), switch)
            });
        }
        // The planted fault `classic-switch-missing` leaves the Classic switch out.
        if !faults.is("classic-switch-missing") {
            let this = cx.entity();
            let pane = id.to_owned();
            let switch = Control::new(Kind::Switch, base + 7, "Classic")
                .checked(classic)
                .on_click(move |_, cx| {
                    let pane = pane.clone();
                    this.update(cx, |this, cx| this.set_classic(&pane, !classic, cx));
                });
            pairs.push((
                Some(words("Classic")),
                self.kit.build(SCREEN, switch, window, cx),
            ));
        }
        pairs
    }

    /// The text's lines in the terminal font, coloured by bash role, with the selection, the caret (in the focused
    /// pane) and the ghost text after the last line. With `wrap` (a command Ask proposed) each line wraps onto as many
    /// rows as it needs, so all of what Enter would run is in sight; otherwise a long line scrolls sideways.
    fn text_lines(
        &self,
        view: &View,
        (focused, caret_on, input_place, blink): (bool, bool, u32, (Blink, f64, bool)),
        wrap: bool,
        pane: &Entity<TerminalPane>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let last_line = view.lines.len().saturating_sub(1);
        // A click places the caret at the cell under it (Shift extends the selection); the text's box is measured
        // as it is drawn.
        let cell = pane.read(cx).cell_size();
        let columns = Self::input_columns(pane, cx);
        let rows = input_rows(view, columns, wrap);
        let shown: Vec<Vec<char>> = rows
            .iter()
            .map(|&(line, start, end)| {
                view.lines[line][start..end]
                    .iter()
                    .map(|(ch, _, _)| *ch)
                    .collect()
            })
            .collect();
        let starts: Vec<(usize, usize)> =
            rows.iter().map(|&(line, start, _)| (line, start)).collect();
        let measured: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
        let keep = Rc::clone(&measured);
        // The text's line and column under a point, from the box measured as the text was drawn: the character
        // whose cell starts at the cell boundary nearest the point.
        let place = Rc::new(move |position: gpui::Point<Pixels>| {
            let (bounds, (width, height)) = (measured.get()?, cell?);
            let at = position - bounds.origin;
            let row =
                ((f32::from(at.y) / height).max(0.0) as usize).min(shown.len().saturating_sub(1));
            let boundary = (f32::from(at.x) / width).round().max(0.0) as usize;
            let chars = shown.get(row).map_or(&[][..], Vec::as_slice);
            let (line, start) = starts.get(row).copied().unwrap_or((0, 0));
            Some((line, start + column_at(chars, boundary)))
        });
        let (press_pane, drag_pane) = (pane.clone(), pane.clone());
        let drag_place = Rc::clone(&place);
        let mut lines = div()
            .relative()
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                if let Some((line, col)) = place(event.position) {
                    let extend = event.modifiers.shift;
                    press_pane.update(cx, |pane, cx| pane.input_press(line, col, extend, cx));
                }
            })
            // Dragging with the button held selects, as in today's input.
            .on_mouse_move(move |event, _, cx| {
                let held = event.pressed_button == Some(MouseButton::Left);
                match drag_place(event.position) {
                    Some((line, col)) if held => {
                        drag_pane.update(cx, |pane, cx| pane.input_drag(line, col, cx));
                    }
                    _ => {}
                }
            })
            .child(
                canvas(move |bounds, _, _| keep.set(Some(bounds)), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .flex()
            .flex_col()
            .font_family(self.text.family.clone())
            .text_size(px(self.text.size))
            .whitespace_nowrap();
        let cell_width = cell.map(|(width, _)| width);
        // Once the cells are measured the caret is drawn over the text, where it can glide and fade: its row, the
        // cells before it on that row, and the character it covers.
        let mut caret_at: Option<(usize, usize, char)> = None;
        for (at, &(index, start, end)) in rows.iter().enumerate() {
            let line = &view.lines[index];
            let last_row_of_line = rows.get(at + 1).is_none_or(|next| next.0 != index);
            let caret = (focused && view.caret.0 == index)
                .then_some(view.caret.1)
                .filter(|&col| col >= start && (col < end || (last_row_of_line && col >= end)))
                .map(|col| col - start);
            let ghost = (index == last_line && last_row_of_line).then_some(view.ghost.as_str());
            let chars = if wrap {
                &line[start..end]
            } else {
                line.get(start..).unwrap_or_default()
            };
            match (caret, cell_width) {
                (Some(col), Some(_)) => {
                    let before = chars.iter().take(col).map(|(ch, _, _)| cells_of(*ch)).sum();
                    let covered = chars
                        .get(col)
                        .map(|(ch, _, _)| if ch.is_control() { ' ' } else { *ch })
                        .or_else(|| ghost.and_then(|ghost| ghost.chars().next()))
                        .unwrap_or(' ');
                    caret_at = Some((at, before, covered));
                    lines = lines.child(self.text_line(chars, None, ghost, cell_width));
                }
                _ => {
                    let caret = caret.filter(|_| caret_on);
                    lines = lines.child(self.text_line(chars, caret, ghost, cell_width));
                }
            }
        }
        if let (Some((row, before, covered)), Some((width, _))) = (caret_at, cell) {
            let line_height = self.line_height();
            let scale = window.scale_factor();
            // The text's cells and rows are laid out at their sizes snapped to whole device pixels, so the caret
            // steps by the snapped sizes too; the unsnapped cell width drifts off the text along a long line.
            // The planted `caret-cell-drift` fault steps by the unsnapped sizes.
            let (cell_step, row_step) = if self.kit.record().faults().is("caret-cell-drift") {
                (width, line_height)
            } else {
                (laid_out(width, scale), laid_out(line_height, scale))
            };
            let target = (before as f32 * cell_step, row as f32 * row_step);
            let key = format!("command-input:{input_place}");
            let ((x, y), blinking) = self
                .kit
                .caret(&key, (target, cell_step), Some(blink), window);
            // On the real clock the pane wakes for the blink's next fade; the frames of a fade come by themselves.
            if !blinking.resting && !blinking.fading && !crate::motion::test_clock() {
                let wait = Duration::from_secs_f64(blinking.next_ms.max(0.0) / 1000.0);
                pane.update(cx, |pane, cx| pane.wake_caret_in(wait, cx));
            }
            // On whole device pixels, so the character it covers stays sharp while it glides.
            let whole = |value: f32| (value * scale).round() / scale;
            let span = cells_of(covered).max(1) as f32;
            lines = lines.child(
                div()
                    .absolute()
                    .left(px(whole(x)))
                    .top(px(whole(y)))
                    .w(px(width * span))
                    .h(px(line_height))
                    .flex()
                    .justify_center()
                    .items_center()
                    .overflow_hidden()
                    .opacity(blinking.opacity)
                    .bg(colour(self.palette.foreground))
                    .text_color(colour(self.palette.background))
                    .child(covered.to_string())
                    .child(self.kit.record().motion_place("caret", key)),
            );
        }
        lines.into_any_element()
    }

    /// How many cells of text the pane's input has across, or effectively no limit before the pane is measured.
    fn input_columns(pane: &Entity<TerminalPane>, cx: &App) -> usize {
        let pane = pane.read(cx);
        pane.width()
            .zip(pane.cell_size())
            .map_or(usize::MAX, |(width, (cell_width, _))| {
                let text = width - 2.0 * t::PANE_PADDING - t::SPACE_8 - cell_width;
                ((text / cell_width).floor() as usize).max(1)
            })
    }

    /// One line of the input on the terminal's cell grid: bash colours, the selection, the caret as a block over its
    /// character, and the ghost text after the line, whose first character the caret covers when it rests at the end
    /// (as in today's input). With the pane's cell width known, each character gets a cell of that width, as the grid
    /// draws them, so a space is one cell whatever font the family falls back to (a family that is not installed
    /// falls back to a proportional font, whose space is narrower); before the grid is measured the line is one
    /// shaped text.
    fn text_line(
        &self,
        line: &[(char, Tok, bool)],
        caret: Option<usize>,
        ghost: Option<&str>,
        cell_width: Option<f32>,
    ) -> AnyElement {
        let caret_look = HighlightStyle {
            color: Some(colour(self.palette.background)),
            background_color: Some(colour(self.palette.foreground)),
            ..HighlightStyle::default()
        };
        let mut text = String::new();
        let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut push = |text: &mut String, ch: char, look: HighlightStyle| {
            let at = text.len();
            text.push(ch);
            match highlights.last_mut() {
                Some((range, last)) if range.end == at && *last == look => range.end = text.len(),
                _ => highlights.push((at..text.len(), look)),
            }
        };
        for (col, (ch, tok, selected)) in line.iter().enumerate() {
            let shown = if ch.is_control() { ' ' } else { *ch };
            let look = if caret == Some(col) {
                caret_look
            } else {
                HighlightStyle {
                    color: Some(self.token_colour(*tok)),
                    background_color: selected.then(|| colour(self.palette.selection)),
                    ..HighlightStyle::default()
                }
            };
            push(&mut text, shown, look);
        }
        let ghost_look = HighlightStyle {
            color: Some(paint(self.colors.muted_foreground, 1.0)),
            ..HighlightStyle::default()
        };
        let mut ghost = ghost.unwrap_or_default().chars();
        if caret.is_some_and(|col| col >= line.len()) {
            push(&mut text, ghost.next().unwrap_or(' '), caret_look);
        }
        for ch in ghost {
            push(&mut text, ch, ghost_look);
        }
        if let Some(width) = cell_width {
            return self.cell_line(&text, &highlights, width);
        }
        div()
            .flex()
            .h(px(self.line_height()))
            .items_center()
            .child(StyledText::new(text).with_highlights(highlights))
            .into_any_element()
    }

    /// `text` on cells of `width`, as the grid lays it out: each character in as many cells as `cells_of` gives it,
    /// a zero-width one (a combining mark) joined to the character before; each in the colours of its highlight.
    fn cell_line(
        &self,
        text: &str,
        highlights: &[(Range<usize>, HighlightStyle)],
        width: f32,
    ) -> AnyElement {
        let mut cells: Vec<(String, usize, Option<HighlightStyle>)> = Vec::new();
        for (at, ch) in text.char_indices() {
            let span = cells_of(ch);
            if span == 0
                && let Some(last) = cells.last_mut()
            {
                last.0.push(ch);
                continue;
            }
            let look = highlights
                .iter()
                .find(|(range, _)| range.contains(&at))
                .map(|(_, look)| *look);
            cells.push((ch.to_string(), span.max(1), look));
        }
        let mut row = div().flex().h(px(self.line_height())).items_center();
        for (glyph, span, look) in cells {
            let mut cell = div()
                .flex_none()
                .flex()
                .justify_center()
                .items_center()
                .w(px(width * span as f32))
                .h_full()
                .overflow_hidden()
                .child(glyph);
            if let Some(colour) = look.and_then(|look| look.color) {
                cell = cell.text_color(colour);
            }
            if let Some(fill) = look.and_then(|look| look.background_color) {
                cell = cell.bg(fill);
            }
            row = row.child(cell);
        }
        row.into_any_element()
    }

    fn token_colour(&self, tok: Tok) -> Hsla {
        let ansi = &self.palette.ansi;
        match tok {
            Tok::Plain => colour(self.palette.foreground),
            Tok::Function => colour(ansi[4]),
            Tok::Str => colour(ansi[2]),
            Tok::Property => colour(ansi[6]),
            Tok::Constant | Tok::Keyword => colour(ansi[5]),
            Tok::Number => colour(ansi[1]),
            Tok::Comment | Tok::Operator => paint(self.colors.muted_foreground, 1.0),
        }
    }
}

/// A terminal colour at `alpha` opacity.
fn paint_rgb(rgb: [u8; 3], alpha: f32) -> Hsla {
    let mut colour = colour(rgb);
    colour.alpha *= alpha;
    colour
}

/// A box's `logical` length as layout draws it at `scale`: snapped to whole device pixels, a half rounded toward
/// zero, as gpui snaps every explicit width and height before it lays the boxes out.
fn laid_out(logical: f32, scale: f32) -> f32 {
    ((logical * scale).abs() - 0.5).ceil().copysign(logical) / scale
}

/// How many terminal cells a character takes, as the grid lays it out: unicode-width's width, 2 for wide characters
/// and 0 for zero-width ones; a control character, which the input shows as a space, takes 1.
fn cells_of(ch: char) -> usize {
    unicode_width::UnicodeWidthChar::width(ch).unwrap_or(1)
}

/// The input's rows as drawn: (line, first character, end) of each. Wrapped, every line takes as many rows of
/// `columns` cells as it needs (up to [`WRAP_ROWS`] rows in all). Otherwise a line is one row from the column that
/// keeps the caret in view, and at most [`MAX_LINES`] lines show, ending at the caret's.
fn input_rows(view: &View, columns: usize, wrap: bool) -> Vec<(usize, usize, usize)> {
    if wrap {
        let mut rows = Vec::new();
        for (index, line) in view.lines.iter().enumerate() {
            let mut start = 0;
            loop {
                let (mut end, mut used) = (start, 0);
                while end < line.len() && used + cells_of(line[end].0).max(1) <= columns.max(1) {
                    used += cells_of(line[end].0).max(1);
                    end += 1;
                }
                rows.push((index, start, end));
                if end >= line.len() || rows.len() >= WRAP_ROWS {
                    break;
                }
                start = end;
            }
            if rows.len() >= WRAP_ROWS {
                break;
            }
        }
        return rows;
    }
    let first = view.caret.0.saturating_sub(MAX_LINES - 1);
    let caret_line: Vec<char> = view.lines.get(view.caret.0).map_or(Vec::new(), |line| {
        line.iter().map(|(ch, _, _)| *ch).collect()
    });
    let left = scroll_left(&caret_line, view.caret.1, columns);
    view.lines
        .iter()
        .enumerate()
        .skip(first)
        .take(MAX_LINES)
        .map(|(index, line)| (index, left.min(line.len()), line.len()))
        .collect()
}

/// The first character to show so the caret (before character `caret` of `line`) sits in the last of `columns`
/// cells at most: as many characters before it as fit, counted in cells.
fn scroll_left(line: &[char], caret: usize, columns: usize) -> usize {
    let mut left = caret.min(line.len());
    let mut used = 1;
    while left > 0 && used + cells_of(line[left - 1]) <= columns {
        used += cells_of(line[left - 1]);
        left -= 1;
    }
    left
}

/// The character of `chars` whose cell starts at cell boundary `boundary` or the first after it; the end of the line
/// past its last character.
fn column_at(chars: &[char], boundary: usize) -> usize {
    let mut start = 0;
    for (index, ch) in chars.iter().enumerate() {
        if start >= boundary {
            return index;
        }
        start += cells_of(*ch);
    }
    chars.len()
}

#[cfg(test)]
mod tests {
    use super::{cells_of, column_at, scroll_left};

    #[test]
    fn characters_take_the_cells_the_grid_gives_them() {
        // ASCII 1, CJK and emoji 2, a combining acute accent 0, a control shown as a space 1.
        let widths: Vec<usize> = ['a', ' ', '漢', '😀', '\u{301}', '\u{7}']
            .iter()
            .map(|c| cells_of(*c))
            .collect();
        assert_eq!(widths, [1, 1, 2, 2, 0, 1]);
    }

    #[test]
    fn a_click_finds_the_character_by_cells() {
        let line: Vec<char> = "a漢b".chars().collect();
        // Cells: a at 0, 漢 at 1-2, b at 3.
        let found: Vec<usize> = (0..=5).map(|boundary| column_at(&line, boundary)).collect();
        assert_eq!(found, [0, 1, 2, 2, 3, 3]);
    }

    #[test]
    fn the_line_scrolls_by_cells() {
        let line: Vec<char> = "漢漢漢漢".chars().collect();
        // Caret after the 4 wide characters (8 cells) in 5 columns: 2 of them (4 cells) and the caret's cell fit.
        assert_eq!(scroll_left(&line, 4, 5), 2);
        assert_eq!(scroll_left(&line, 4, 100), 0);
    }
}
