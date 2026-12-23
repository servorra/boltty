//! Agents that speak the Agent Client Protocol, in the window's side tabs, status line and tools panel (the agent
//! view's step S6). The session server keeps each pane's agent session; the window asks it four times a second for a
//! short summary (`agent_look`) while any pane has an agent, and otherwise takes the summary that came with the
//! status tick's one request (once a second), and shows from it:
//!
//! - on the side tab, the pane's state: needs you while one of its permission requests waits, working while a turn
//!   runs, done after a turn ended (unread until the pane is seen), failed once the agent stopped with an exit code
//!   other than 0; the tab's mark is the agent tool's;
//! - on the status line, how many agent panes need you and how many work;
//! - in the tools panel's Agents tool, the focused pane's agent and its state, and the edits it made.
//!
//! Post-AI mode shows none of it (the server ends every agent session then).

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    time::Duration,
};

use gpui::{AnyElement, App, Context, IntoElement, ParentElement, Styled, Task, Window, div, px};
use serde_json::{Map, Value, json};

use super::{
    MainWindow,
    side_tabs::{RowState, needs_you_words},
};
use crate::{control_look::paint, request_log, tokens as t};

/// How often the window asks the server for the agents' summary: often enough that a state shows within a second.
const POLL: Duration = Duration::from_millis(250);

/// One pane's agent session, as `agent_look` sums it up.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct AcpSession {
    /// The agent tool's name the pane was opened for, when the owner named one.
    pub(super) name: Option<String>,
    running: bool,
    waiting: bool,
    turn: bool,
    turn_ends: usize,
    exit: Option<i32>,
    /// Each edit: its title as the agent named it, lines added, lines removed.
    edits: Vec<(String, u32, u32)>,
}

/// What the window keeps of the agents between looks and frames.
pub(super) struct AgentTabs {
    sessions: BTreeMap<String, AcpSession>,
    /// Each pane's count of ended turns when its tab was last the active one.
    seen: BTreeMap<String, usize>,
    /// The most Changes rows a frame has drawn: the rest are written absent when fewer are drawn.
    most_changes: Cell<u32>,
    /// The planted fault `tools-agent-state-stale`: the state the Agents tool showed when it first showed a pane.
    frozen: RefCell<Option<(String, String)>>,
    /// Bumped whenever `sessions` or `seen` changes, for cheap side-tab cache checks.
    pub(super) rev: u64,
    _poll: Task<()>,
}

impl AgentTabs {
    /// Starts asking the server for the agents' summary, for as long as the window lives.
    pub(super) fn start(window: &mut Window, cx: &mut Context<MainWindow>) -> Self {
        let poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                // The window's own post_ai as the request leaves: a reply is the server's word only if the window
                // has not changed it since.
                // With no agent anywhere, the summary the status tick brought is enough. A pane of this window learns
                // at once that an agent started in it (agent_link.rs), and from then on the window asks itself; an
                // agent in another window's pane shows within a second.
                let Ok((client, asked_with, ticked, quiet)) = this.update(cx, |this, cx| {
                    let quiet = this.ticks_agent_look
                        && this.agent_tabs.sessions.is_empty()
                        && !this
                            .panes
                            .values()
                            .any(|(pane, _)| pane.read(cx).agent_even_in_post_ai().is_some());
                    // A tick's summary is used once, and its post_ai is the one that tick's request left with.
                    let ticked = this.ticked_agent_look.take().filter(|_| quiet);
                    let asked_with = ticked.as_ref().map_or(this.post_ai, |(asked, _)| *asked);
                    (
                        this.client.clone(),
                        asked_with,
                        ticked.map(|(_, look)| look),
                        quiet,
                    )
                }) else {
                    break;
                };
                // A quiet window waits for the next tick's summary rather than asking itself.
                if quiet && ticked.is_none() {
                    cx.background_executor().timer(POLL).await;
                    continue;
                }
                let reply = cx
                    .background_executor()
                    .spawn(async move {
                        if let Some(reply) = ticked {
                            return Ok(reply);
                        }
                        let reply = request_log::exchange(&client, 3, "agent_look", &json!({}));
                        if let Some(delay) = look_delay() {
                            std::thread::sleep(delay);
                        }
                        reply
                    })
                    .await;
                let applied = this.update(cx, |this, cx| {
                    // AI features turned off at the server (by an owner's post_ai): the window follows it. A reply
                    // to a look sent before this window turned them on again is stale and is not followed, or a
                    // quick off and on would leave the window off for good (the planted fault
                    // `stale-look-followed` follows it anyway).
                    let fresh = asked_with == this.post_ai
                        || this.kit.record().faults().stale_look_followed();
                    if let Ok(reply) = &reply
                        && reply["post_ai"] == true
                        && !this.post_ai
                        && fresh
                    {
                        this.follow_post_ai(cx);
                    }
                    // The planted fault `postai-tab-state` keeps the last look once Post-AI mode is on.
                    if this.post_ai && this.kit.record().faults().postai_tab_state() {
                        return;
                    }
                    let sessions = match &reply {
                        Ok(reply) if !this.post_ai => read_sessions(reply),
                        _ => BTreeMap::new(),
                    };
                    if sessions != this.agent_tabs.sessions {
                        this.agent_tabs.sessions = sessions;
                        this.agent_tabs.rev = this.agent_tabs.rev.wrapping_add(1);
                        cx.notify();
                    }
                });
                if applied.is_err() {
                    break;
                }
                cx.background_executor().timer(POLL).await;
            }
        });
        AgentTabs {
            sessions: BTreeMap::new(),
            seen: BTreeMap::new(),
            most_changes: Cell::new(0),
            frozen: RefCell::new(None),
            rev: 0,
            _poll: poll,
        }
    }
}

/// How long each `agent_look` reply is held after the server answered, before the window reads it: the gates'
/// BOLTTY_AGENT_LOOK_DELAY_MS, read once, in a build with control-faults only, so a late reply can be staged.
fn look_delay() -> Option<Duration> {
    #[cfg(feature = "control-faults")]
    {
        static DELAY: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
        *DELAY.get_or_init(|| {
            std::env::var("BOLTTY_AGENT_LOOK_DELAY_MS")
                .ok()
                .and_then(|ms| ms.parse().ok())
                .map(Duration::from_millis)
        })
    }
    #[cfg(not(feature = "control-faults"))]
    {
        None
    }
}

/// The sessions in an `agent_look` reply, by pane id; an unreadable line is left out.
fn read_sessions(reply: &Value) -> BTreeMap<String, AcpSession> {
    reply["sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|session| {
            let edits = session["edits"]
                .as_array()?
                .iter()
                .filter_map(|edit| {
                    Some((
                        edit["title"].as_str()?.to_owned(),
                        u32::try_from(edit["added"].as_u64()?).ok()?,
                        u32::try_from(edit["removed"].as_u64()?).ok()?,
                    ))
                })
                .collect();
            Some((
                session["tab_id"].as_str()?.to_owned(),
                AcpSession {
                    name: session["name"].as_str().map(str::to_owned),
                    running: session["running"].as_bool()?,
                    waiting: session["waiting"].as_bool()?,
                    turn: session["turn"].as_bool()?,
                    turn_ends: usize::try_from(session["turn_ends"].as_u64()?).ok()?,
                    exit: session["exit"]
                        .as_i64()
                        .and_then(|code| i32::try_from(code).ok()),
                    edits,
                },
            ))
        })
        .collect()
}

impl AcpSession {
    /// What the agent is doing, in the words of the close question; None once it has exited.
    pub(super) fn state_line(&self) -> Option<&'static str> {
        if self.exit.is_some() {
            return None;
        }
        Some(if self.waiting {
            "Waiting for your answer"
        } else if self.turn && self.running {
            "Working"
        } else {
            "Waiting at its prompt"
        })
    }
}

impl MainWindow {
    /// The pane's agent session; none in Post-AI mode (the planted fault `postai-tab-state` keeps it).
    pub(super) fn acp_session(&self, pane: &str) -> Option<&AcpSession> {
        if self.post_ai && !self.kit.record().faults().postai_tab_state() {
            return None;
        }
        self.agent_tabs.sessions.get(pane)
    }

    /// The side tab's state for an agent session. Each planted fault breaks one rule.
    pub(super) fn acp_state(&self, session: &AcpSession) -> RowState {
        let faults = self.kit.record().faults();
        if let Some(code) = session.exit.filter(|code| *code != 0)
            && !faults.crash_not_failed()
        {
            return RowState::Failed(i64::from(code));
        }
        if session.waiting {
            return if faults.pending_not_needs_you() {
                RowState::Working
            } else {
                RowState::Waiting
            };
        }
        if session.turn && session.running && !faults.turn_not_working() {
            return RowState::Working;
        }
        if session.turn_ends > 0 {
            RowState::Done
        } else {
            RowState::Quiet
        }
    }

    /// Whether pane `pane` of tab `index` has an ended turn not yet seen: its tab was not the active one when it
    /// ended. The planted fault `done-stays-unread` never counts a turn as seen, the active tab's either.
    pub(super) fn acp_unread(&self, pane: &str, index: usize) -> bool {
        let stays = self.kit.record().faults().done_stays_unread();
        (index != self.workspace.active || stays)
            && self.acp_session(pane).is_some_and(|session| {
                session.turn_ends > self.agent_tabs.seen.get(pane).copied().unwrap_or(0)
            })
    }

    /// At the start of every frame: the active tab's ended turns count as seen, and the Agents tool's landmarks are
    /// written absent (the tools panel measures the ones it draws later in the frame).
    pub(super) fn agent_tabs_frame(&mut self) {
        if !self.kit.record().faults().done_stays_unread()
            && let Some(group) = self.workspace.groups.get(self.workspace.active)
            && !self.agent_tabs.sessions.is_empty()
        {
            for id in group.layout.leaves() {
                if let Some(session) = self.agent_tabs.sessions.get(&id)
                    && self.agent_tabs.seen.get(&id).copied() != Some(session.turn_ends)
                {
                    self.agent_tabs.seen.insert(id, session.turn_ends);
                    self.agent_tabs.rev = self.agent_tabs.rev.wrapping_add(1);
                }
            }
        }
        let record = self.kit.record();
        record.landmark_absent("agent-pane-info", 0);
        for index in 0..self.agent_tabs.most_changes.get() {
            record.landmark_absent("agent-change", index);
        }
    }

    /// The status line's agent counts, "Agents: N need you · N working" (the parts that are not 0; "1 needs you"
    /// for one), over every pane of the window; None while no agent needs you or works. The planted fault
    /// `status-agents-miscounted` counts an agent that needs you as working too.
    fn status_agents_text(&self) -> Option<String> {
        let (needs, working) = self.pane_agent_counts();
        let singular = self.kit.record().faults().status_needs_singular();
        let parts: Vec<String> = [
            (needs > 0).then(|| needs_you_words(needs, singular)),
            (working > 0).then(|| format!("{working} working")),
        ]
        .into_iter()
        .flatten()
        .collect();
        (!parts.is_empty()).then(|| format!("Agents: {}", parts.join(" \u{b7} ")))
    }

    /// How many agents in the window's panes need you and how many work.
    fn pane_agent_counts(&self) -> (usize, usize) {
        if self.agent_tabs.sessions.is_empty() {
            return (0, 0);
        }
        let miscounted = self.kit.record().faults().status_agents_miscounted();
        let (mut needs, mut working) = (0, 0);
        for group in &self.workspace.groups {
            for id in group.layout.leaves() {
                match self.acp_session(&id).map(|session| self.acp_state(session)) {
                    Some(RowState::Waiting) => {
                        needs += 1;
                        if miscounted {
                            working += 1;
                        }
                    }
                    Some(RowState::Working) => working += 1,
                    _ => {}
                }
            }
        }
        (needs, working)
    }

    /// The status line's one agent item and its words: "Agents: ", the counts of the panes' agents that need you and
    /// work (the parts that are not 0, in the agent colour, measured by the `status-agents` landmark), then always
    /// "N with access", the agent programs connected to the window's socket. None with AI features off, when the
    /// `status-agents` landmark is written absent. The planted fault `status-access-miscounted` counts the panes'
    /// agents as having access too; `status-agents-in-post-ai` draws the item with AI features off.
    pub(super) fn status_agents(&self, access: usize) -> Option<(AnyElement, String)> {
        let record = self.kit.record();
        let faults = record.faults();
        let counts = self.status_agents_text();
        if self.post_ai && !faults.status_agents_in_post_ai() {
            record.landmark_absent("status-agents", 0);
            return None;
        }
        let access = if faults.status_access_miscounted() {
            let (needs, working) = self.pane_agent_counts();
            access + needs + working
        } else {
            access
        };
        let with_access = format!("{access} with access");
        let item = match &counts {
            Some(counts) => format!("{counts} \u{b7} {with_access}"),
            None => format!("Agents: {with_access}"),
        };
        let element = match counts {
            Some(counts) => div()
                .flex()
                .flex_none()
                .whitespace_nowrap()
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .text_color(paint(self.colors.agent, 1.0))
                        .child(counts.clone())
                        .child(record.landmark_with_text("status-agents", 0, counts)),
                )
                .child(format!("\u{a0}\u{b7} {with_access}")),
            None => {
                record.landmark_absent("status-agents", 0);
                div().flex_none().child(item.clone())
            }
        };
        Some((element.into_any_element(), item))
    }

    /// The Agents tool's part for the focused pane's agent: its name and state ("This pane's agent"), then its edits
    /// ("Changes"). Nothing when the focused pane has no agent session. The planted fault `changes-miscounted` shows
    /// one line too few added; `tools-agent-state-stale` keeps the state the tool first showed for the pane.
    pub(super) fn pane_agent_rows(&self, window: &Window, cx: &App) -> Vec<AnyElement> {
        let Some(pane) = self.focused_pane(window, cx) else {
            return Vec::new();
        };
        let Some(session) = self.acp_session(&pane) else {
            return Vec::new();
        };
        let faults = self.kit.record().faults();
        let name = session.name.clone().unwrap_or_else(|| "agent".to_owned());
        let mut state = self.acp_state(session).label();
        if faults.tools_agent_state_stale() {
            let mut frozen = self.agent_tabs.frozen.borrow_mut();
            match &*frozen {
                Some((shown, old)) if *shown == pane => state = old.clone(),
                _ => *frozen = Some((pane.clone(), state.clone())),
            }
        }
        let record = self.kit.record();
        let muted = paint(self.colors.muted_foreground, 1.0);
        let line = |text: String| {
            div()
                .relative()
                .px(px(t::SPACE_8))
                .text_size(px(t::TEXT_TREE))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(text)
        };
        let mut info = Map::new();
        info.insert("agent".into(), json!(name));
        info.insert("state".into(), json!(state));
        let shown = if state.is_empty() {
            name.clone()
        } else {
            format!("{name} \u{b7} {state}")
        };
        let mut rows = vec![
            self.section("This pane's agent"),
            line(shown)
                .child(record.landmark_with_fields("agent-pane-info", 0, info))
                .into_any_element(),
            self.section("Changes"),
        ];
        if session.edits.is_empty() {
            rows.push(
                line("No changes yet".into())
                    .text_color(muted)
                    .into_any_element(),
            );
        }
        for (index, (file, added, removed)) in session.edits.iter().enumerate() {
            let added = if faults.changes_miscounted() {
                added.saturating_sub(1)
            } else {
                *added
            };
            let text = format!("{file} +{added} \u{2212}{removed}");
            let mut fields = Map::new();
            fields.insert("file".into(), json!(file));
            fields.insert("added".into(), json!(added));
            fields.insert("removed".into(), json!(removed));
            fields.insert("text".into(), json!(text));
            let index = index as u32;
            rows.push(
                line(text)
                    .child(record.landmark_with_fields("agent-change", index, fields))
                    .into_any_element(),
            );
            self.agent_tabs
                .most_changes
                .set(self.agent_tabs.most_changes.get().max(index + 1));
        }
        rows
    }
}
