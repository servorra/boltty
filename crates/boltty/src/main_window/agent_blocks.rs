//! The strip over a pane that shows an ACP agent's Blocks view (pane/agent.rs): the agent tool's name, the pane's
//! place, the agent's state and the Blocks/Terminal switch (Y45 A). Post-AI mode shows none of it.

use std::rc::Rc;

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Window, div, px};

use super::{MainWindow, SCREEN};
use crate::{
    control_look::paint,
    controls::{Switcher, interface_font},
    pane::agent::{BLOCKS_ID, STRIP_GROUP, Side, TERMINAL_ID},
    tokens as t,
};

impl MainWindow {
    /// Whether pane `id` shows an ACP agent's view now (it then has no command bar or fallback strip).
    pub(super) fn shows_agent(&self, id: &str, cx: &gpui::App) -> bool {
        self.panes
            .get(id)
            .is_some_and(|pane| pane.0.read(cx).shows_agent())
    }

    /// The strip over pane `id` (reading-order `index`) while it shows an ACP agent; None otherwise. The planted
    /// fault `postai-shows-agent-strip` keeps it in Post-AI mode, and `agent-strip-39` draws it a pixel short.
    pub(super) fn agent_blocks_strip(
        &self,
        id: &str,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record();
        let faults = record.faults();
        let entity = self.panes.get(id)?.0.clone();
        let (name, side, state, ids) = {
            let pane = entity.read(cx);
            let agent = if faults.postai_shows_agent_strip() {
                pane.agent_even_in_post_ai()
            } else {
                pane.agent()
            }?;
            (
                agent.name().to_owned(),
                agent.side(),
                agent.state_label(),
                agent.ids(),
            )
        };
        let height = if faults.agent_strip_39() {
            t::AGENT_STRIP_HEIGHT - 1.0
        } else {
            t::AGENT_STRIP_HEIGHT
        };
        let muted = paint(self.colors.muted_foreground, 1.0);
        let place = self.pane_place(id).map(super::side_tabs::escape);
        let switcher = Switcher {
            narrow: false,
            off: &[],
            group: STRIP_GROUP,
            segments: &[(ids + BLOCKS_ID, "Blocks"), (ids + TERMINAL_ID, "Terminal")],
            selected: usize::from(side == Side::Terminal),
            choose: Rc::new(move |index, _, cx| {
                let side = if index == 0 {
                    Side::Blocks
                } else {
                    Side::Terminal
                };
                entity.update(cx, |pane, cx| pane.set_agent_side(side, cx));
            }),
        };
        let mut strip = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .h(px(height))
            .px(px(t::PANE_PADDING))
            .bg(paint(self.colors.card, 1.0))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(paint(self.colors.foreground, 1.0))
                    .child(super::side_tabs::escape(&name)),
            );
        if let Some(place) = place {
            strip = strip.child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(muted)
                    .child(place),
            );
        }
        strip = strip.child(div().flex_1());
        strip = strip.children(self.compose_strip_button(id, index, window, cx));
        if !state.is_empty() {
            strip = strip.child(
                div()
                    .flex_none()
                    .text_color(paint(self.colors.agent, 1.0))
                    .child(state),
            );
        }
        let switch = self.kit.segmented(SCREEN, &switcher, window, cx);
        // The hairline under the strip is drawn over its bottom edge, so the strip keeps its whole height.
        let hair = t::hairline(window.scale_factor());
        let rule = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(hair))
            .bg(paint(self.colors.border, 1.0));
        Some(
            strip
                .child(switch)
                .child(rule)
                .child(record.landmark_with_text("agent-strip", index, name))
                .into_any_element(),
        )
    }
}
