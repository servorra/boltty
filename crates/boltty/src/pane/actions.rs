//! The actions on a command block: a bar that floats over the block under the pointer (or the newest block, after
//! Ctrl+Shift+F6 gives the keyboard to its actions), with Copy output, Copy command, Run again, Ask agent and ⋯ for
//! quiet blocks, and Copy, Rerun and Ask agent for cards. Ask agent is left out in Post-AI mode.
//!
//! What each does is what the pane's right-click menu row of the same name does: Copy output puts the server's copy
//! of the output on the clipboard, secrets masked; Copy command the command as the server keeps it, masked too; Run
//! again types the command and Enter into the pane, which runs it at once; Ask agent queues the block for agents with
//! the server's `send`; ⋯ opens the right-click menu at the bar.
//!
//! The bar is the rulebook's block toolbar: `BLOCK_TOOLBAR_HEIGHT` high, its icon buttons `BLOCK_TOOLBAR_BUTTON_WIDTH`
//! wide, at `BLOCK_TOOLBAR_REST_OPACITY` until the pointer is on it. On quiet blocks its right edge is the pane's
//! padding in from the pane's right edge, centred on the block's meta row; on cards it sits in the header band, its
//! right edge `CARD_DURATION_GAP` left of the duration.

use boltty_state::context_menu;
use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement, Styled,
    Window, div, point, px,
};
use serde_json::json;

use super::{PaneEvent, TerminalPane};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    tokens as t,
};

/// The main window's screen, where the bar's controls are listed.
const SCREEN: &str = "main-window";
/// The bar's controls in the record and for the keyboard's arrows.
pub(super) const GROUP: Group = Group::horizontal("block-actions");
/// Control ids of the bar's actions, one per action from here.
const FIRST_ID: u32 = 9000;
/// What the bar asks the server to queue for agents with the block.
const ASK_LABEL: &str = "Look at this command and its output";

/// An action on a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockAction {
    CopyOutput,
    CopyCommand,
    RunAgain,
    AskAgent,
    /// AI help: the help panel with this block attached.
    AskAbout,
    More,
}

impl BlockAction {
    /// The action's label (the record's) for quiet blocks or cards, and its icon.
    fn look(self, cards: bool) -> (&'static str, Icon) {
        match self {
            BlockAction::CopyOutput if cards => ("Copy", Icon::Copy),
            BlockAction::CopyOutput => ("Copy output", Icon::Copy),
            BlockAction::CopyCommand => ("Copy command", Icon::Terminal),
            BlockAction::RunAgain if cards => ("Rerun", Icon::RunAgain),
            BlockAction::RunAgain => ("Run again", Icon::RunAgain),
            BlockAction::AskAgent => ("Ask agent", Icon::Agent),
            BlockAction::AskAbout => ("Ask about this", Icon::Message),
            BlockAction::More => ("\u{22ef}", Icon::More),
        }
    }
}

/// The actions a bar offers: quiet blocks have Copy command and ⋯ besides; Post-AI mode leaves Ask agent out (the
/// planted `ask-agent-in-post-ai` fault keeps it).
pub fn actions(cards: bool, post_ai: bool, ask_in_post_ai: bool) -> Vec<BlockAction> {
    let mut actions = vec![BlockAction::CopyOutput];
    if !cards {
        actions.push(BlockAction::CopyCommand);
    }
    actions.push(BlockAction::RunAgain);
    if !post_ai || ask_in_post_ai {
        actions.push(BlockAction::AskAgent);
    }
    if !cards {
        actions.push(BlockAction::More);
    }
    actions
}

/// The bar's width in logical px for this many actions.
pub fn bar_width(count: usize) -> f32 {
    count as f32 * t::BLOCK_TOOLBAR_BUTTON_WIDTH + count.saturating_sub(1) as f32 * BUTTON_GAP
}

/// Between two drawn buttons: room for each one's hit area of the smallest hit size, side by side, without overlap.
const BUTTON_GAP: f32 = t::MIN_HIT_SIZE - t::BLOCK_TOOLBAR_BUTTON_WIDTH;

/// Where a block's bar goes, in device px from the pane's top-left corner: the vertical centre it sits on and its right
/// edge.
#[derive(Clone, Debug, PartialEq)]
pub struct BarPlace {
    pub block: String,
    pub first_row: usize,
    pub last_row: usize,
    pub centre_y: f32,
    pub right: f32,
}

impl TerminalPane {
    /// The block whose actions show: the one the keyboard was given to with Ctrl+Shift+F6, else the one under the
    /// pointer.
    pub(super) fn shown_actions(&self) -> Option<&BarPlace> {
        let block = self.actions_for.as_ref().or(self.hovered_block.as_ref())?;
        self.bar_places.iter().find(|place| place.block == *block)
    }

    /// The pointer moved to `row`: the block it is over shows its actions.
    pub(super) fn hover_row(&mut self, row: Option<usize>, cx: &mut Context<Self>) {
        let block = row.and_then(|row| {
            self.bar_places
                .iter()
                .find(|place| (place.first_row..=place.last_row).contains(&row))
                .map(|place| place.block.clone())
        });
        if block != self.hovered_block {
            self.hovered_block = block;
            cx.notify();
        }
    }

    /// The pointer left the pane: no block's actions show (the planted `actions-stay` fault leaves them).
    pub(super) fn hover_left(&mut self, cx: &mut Context<Self>) {
        if self.record.faults().actions_stay() {
            return;
        }
        if self.hovered_block.take().is_some() {
            cx.notify();
        }
    }

    /// Ctrl+Shift+F6: the newest block's actions show, the keyboard on the first of them once they are drawn (the
    /// planted `card-keys-dead` fault does nothing).
    pub fn show_block_actions(&mut self, cx: &mut Context<Self>) {
        if self.record.faults().card_keys_dead() {
            return;
        }
        let Some(newest) = self.bar_places.last() else {
            return;
        };
        self.actions_for = Some(newest.block.clone());
        self.focus_actions = true;
        cx.notify();
    }

    /// The bar for the block whose actions show, over the pane; None when no block's do.
    pub(super) fn actions_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Actions given to the keyboard go once the keyboard is back in the pane (Escape gives it back).
        if self.actions_for.is_some() && !self.focus_actions && self.focus.is_focused(window) {
            self.actions_for = None;
        }
        // Only the window's pane that last had the keyboard names its bar in the record.
        let writes = self.primary || self.focus.is_focused(window);
        let Some(place) = self.shown_actions().cloned() else {
            if writes {
                self.record.landmark_absent("block-actions", 0);
            }
            return None;
        };
        let m = self.metrics.get();
        let s = m.scale;
        let faults = self.record.faults();
        let mut actions = actions(self.cards, self.post_ai, faults.ask_agent_in_post_ai());
        // Ask about this, on every block (Y56 B), before ⋯; none in Post-AI mode.
        let failed = self.block_exit(&place.block).unwrap_or(0) != 0;
        if (!self.post_ai || faults.postai_shows_help())
            && (failed || !faults.ask_about_failed_only())
        {
            let at = actions
                .iter()
                .position(|a| *a == BlockAction::More)
                .unwrap_or(actions.len());
            actions.insert(at, BlockAction::AskAbout);
        }
        let width = bar_width(actions.len());
        let height = t::BLOCK_TOOLBAR_HEIGHT;
        let left = place.right / s - width;
        let top = (place.centre_y / s - height / 2.0).round();
        let shadow = t::SHADOW_TOOLBAR;
        let mut bar = div()
            .id("block-actions")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .rounded_surface(&self.record, "block-actions", t::RADIUS_MEDIUM)
            .bg(paint(self.colors.card, 1.0))
            .shadow(vec![gpui::BoxShadow {
                color: paint(shadow.color(), 1.0).into(),
                offset: point(px(0.0), px(shadow.offset_y)),
                blur_radius: px(shadow.sigma()),
                spread_radius: px(0.0),
                inset: false,
            }])
            .opacity(t::BLOCK_TOOLBAR_REST_OPACITY)
            .hover_style(|bar| bar.opacity(1.0))
            // A press on the bar is the bar's, not the start of a selection in the grid under it.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // The pointer on the bar keeps it: the rows under it are not looked up for another block.
            .on_mouse_move(|_, _, cx| cx.stop_propagation());
        // The buttons' hit areas, each the smallest hit size and centred on its drawn button, side by side: the
        // row reaches past the bar's ends and edges by the difference.
        let (out_x, out_y) = (
            (t::MIN_HIT_SIZE - t::BLOCK_TOOLBAR_BUTTON_WIDTH) / 2.0,
            (t::MIN_HIT_SIZE - height) / 2.0,
        );
        let mut row = div()
            .id("block-actions-hits")
            .absolute()
            .left(px(-out_x))
            .top(px(-out_y))
            .flex()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(|_, _, cx| cx.stop_propagation());
        let block = place.block.clone();
        for (index, action) in actions.iter().copied().enumerate() {
            let (label, icon) = action.look(self.cards);
            let this = cx.entity();
            let block = block.clone();
            let button = Control::new(Kind::IconButton, FIRST_ID + index as u32, label)
                .icon(icon)
                .height(height)
                .width(t::BLOCK_TOOLBAR_BUTTON_WIDTH)
                .group(GROUP)
                .on_click(move |window, cx| {
                    this.update(cx, |pane, cx| pane.run_action(action, &block, window, cx));
                });
            row = row.child(self.kit.build(SCREEN, button, window, cx));
        }
        bar = bar.child(row);
        // The border is drawn over the buttons, so the end buttons reach the bar's edges and its box is the landmark's.
        bar = bar
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(t::painted_now(t::RADIUS_MEDIUM)))
                    .border(px(t::hairline(s)))
                    .border_color(paint(self.colors.border, 1.0)),
            )
            .children(writes.then(|| self.record.landmark("block-actions", 0)));
        // The keyboard goes to the first action once this frame has built the bar's controls.
        if std::mem::take(&mut self.focus_actions) {
            let kit = self.kit.clone();
            window.defer(cx, move |window, cx| {
                kit.focus_first(SCREEN, GROUP, window, cx);
            });
        }
        Some(bar.into_any_element())
    }

    /// Runs an action on block `block`; a failure goes to the pane's notice.
    fn run_action(
        &mut self,
        action: BlockAction,
        block: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let faults = self.record.faults();
        let listed = self.blocks["blocks"].as_array().and_then(|blocks| {
            blocks
                .iter()
                .find(|b| b["block_id"].as_str() == Some(block))
                .cloned()
        });
        let command = listed
            .as_ref()
            .and_then(|b| b["command"].as_str())
            .map(str::to_owned);
        let result: Result<(), String> = match action {
            // Both copies come from the server, which masks them. Under the planted `copy-unmasked` fault the server
            // keeps the command unmasked, and Copy output reads the command's raw output (the owner's get_output).
            BlockAction::CopyOutput if faults.copy_unmasked() => self
                .client
                .request("list_blocks", &json!({"tab_id": self.tab, "limit": 64}), true)
                .map_err(|e| format!("reading the command's output: {}", e.message))
                .and_then(|listing| {
                    listing["blocks"]
                        .as_array()
                        .and_then(|blocks| blocks.iter().find(|b| b["block_id"].as_str() == Some(block)))
                        .and_then(|b| b["command_id"].as_str())
                        .map(str::to_owned)
                        .ok_or_else(|| "this command is no longer on screen".to_owned())
                })
                .and_then(|command_id| {
                    self.client
                        .request(
                            "get_output",
                            &json!({"tab_id": self.tab, "command_id": command_id, "offset": 0,
                                "limit": 65536, "encoding": "utf8"}),
                            true,
                        )
                        .map_err(|e| format!("reading the command's output: {}", e.message))
                })
                .map(|reply| {
                    // The command's whole raw stream, its control characters dropped so the clipboard takes it.
                    let raw: String = reply["data"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .filter(|c| *c == '\n' || !c.is_control())
                        .collect();
                    cx.write_to_clipboard(ClipboardItem::new_string(raw.trim_end().to_owned()));
                }),
            BlockAction::CopyOutput => {
                context_menu::block_output(&self.client, &self.tab, block).map(|bytes| {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        String::from_utf8_lossy(&bytes).into_owned(),
                    ));
                })
            }
            BlockAction::CopyCommand => {
                let text = command.map(|command| command.trim().to_owned());
                match text {
                    Some(text) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                        Ok(())
                    }
                    None => Err("this command is no longer on screen".into()),
                }
            }
            BlockAction::RunAgain => {
                if faults.run_again_dead() {
                    Ok(())
                } else {
                    command
                        .ok_or_else(|| "this command is no longer on screen".to_owned())
                        .and_then(|command| run_again(&self.client, &self.tab, block, &command))
                }
            }
            BlockAction::AskAgent => {
                if faults.ask_agent_not_sent() {
                    Ok(())
                } else {
                    self.ask_agent(block)
                }
            }
            BlockAction::AskAbout => {
                cx.emit(PaneEvent::AskAbout {
                    block: block.to_owned(),
                    command: command.unwrap_or_default().trim().to_owned(),
                    exit: listed.as_ref().and_then(|b| b["exit_code"].as_i64()),
                });
                Ok(())
            }
            BlockAction::More => {
                cx.emit(PaneEvent::Menu(window.mouse_position()));
                Ok(())
            }
        };
        if let Err(message) = result {
            self.notice = Some(message);
        }
        cx.notify();
    }

    /// A block's exit status, as the pane's blocks list it.
    pub(crate) fn block_exit(&self, block: &str) -> Option<i64> {
        self.blocks["blocks"]
            .as_array()?
            .iter()
            .find(|b| b["block_id"].as_str() == Some(block))?["exit_code"]
            .as_i64()
    }

    /// "Ask about this" from the pane's menu: the help panel with the block attached.
    pub fn ask_about_block(&mut self, block: &str, cx: &mut Context<Self>) {
        let command = self.blocks["blocks"].as_array().and_then(|blocks| {
            blocks
                .iter()
                .find(|b| b["block_id"].as_str() == Some(block))
                .and_then(|b| b["command"].as_str())
        });
        cx.emit(PaneEvent::AskAbout {
            block: block.to_owned(),
            command: command.unwrap_or_default().trim().to_owned(),
            exit: self.block_exit(block),
        });
    }

    /// Queues the block for agents: its output selected whole on the server, then sent with the bar's label.
    fn ask_agent(&self, block: &str) -> Result<(), String> {
        let view = self
            .client
            .palette_action("view", &json!({"tab_id": self.tab, "limit": 64}), true)
            .map_err(|e| format!("reading the command's output: {}", e.message))?;
        let len = view["blocks"]
            .as_array()
            .and_then(|blocks| {
                blocks
                    .iter()
                    .find(|b| b["block_id"].as_str() == Some(block))
            })
            .and_then(|b| b["output"].as_str())
            .ok_or("this command is no longer on screen")?
            .len();
        self.client
            .palette_action(
                "select",
                &json!({"tab_id": self.tab, "block_id": block, "start": 0, "end": len}),
                true,
            )
            .map_err(|e| format!("selecting the command's output: {}", e.message))?;
        self.client
            .palette_action(
                "send",
                &json!({"tab_id": self.tab, "block_id": block, "label": ASK_LABEL}),
                true,
            )
            .map(|_| ())
            .map_err(|e| format!("asking an agent: {}", e.message))
    }
}

/// Runs block `id` of pane `tab` again. The server types the command, since the window shows it masked; `shown` is what
/// the window has, for a server older than that: it is typed from here, unless a secret in it is masked.
pub fn run_again(client: &boltty_api::Client, tab: &str, id: &str, shown: &str) -> Result<(), String> {
    match client.exchange(3, "run_again", &json!({"tab_id": tab, "block_id": id})) {
        Ok(_) => Ok(()),
        Err(e) if e.code == "unknown_operation" => client
            .input(tab, &context_menu::rerun_bytes(shown)?)
            .map_err(|e| format!("running the command again: {}", e.message)),
        Err(e) => Err(format!("running the command again: {}", e.message)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_blocks_and_cards_offer_their_own_actions() {
        use BlockAction::{AskAgent, CopyCommand, CopyOutput, More, RunAgain};
        assert_eq!(
            actions(false, false, false),
            [CopyOutput, CopyCommand, RunAgain, AskAgent, More]
        );
        assert_eq!(
            actions(true, false, false),
            [CopyOutput, RunAgain, AskAgent]
        );
        // Post-AI leaves Ask agent out.
        assert_eq!(
            actions(false, true, false),
            [CopyOutput, CopyCommand, RunAgain, More]
        );
        assert_eq!(actions(true, true, false), [CopyOutput, RunAgain]);
        // Five 22 px buttons with 2 px between them, so each 24 px hit area fits without overlap.
        assert_eq!(bar_width(5), 118.0);
    }
}
