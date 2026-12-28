//! The pane's command input: the model from `boltty-state`, fed with this pane's keys, input-method text and
//! pastes while it takes keys, and the bytes it asks to send. The main window draws it from [`InputShown`].
//!
//! Inside a command it also serves a program that reads a line (python3, psql, `read` in bash, a nested shell
//! without marks): the pane's link asks the server who waits for input while a command runs (`input_state`'s
//! `line_read`), and `pane_input::decide` says whether the input takes the keys for that program. Its lines join
//! the program's own history, kept in memory only. At Enter the evidence is asked for again and nothing is sent when
//! it changed (docs/terminal.md, "Command input").

use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use boltty_core::{MODE_ALT_SCREEN, MODE_BRACKETED_PASTE};
use boltty_state::{
    command_input::Highlighter,
    config::HistoryCtrlR,
    cursor_blink::Blink,
    keys::Key,
    pane_input::{self, Aside, PaneInput, Rules, Step, Target, View},
    recall::{History, Recall, RecallFaults},
    shell_complete::{self, Shell},
};
use gpui::{Context, Keystroke};
use serde_json::{Value, json};

use super::TerminalPane;
use crate::{control_record::Faults, main_window::chord_of};

/// What every pane's input in a window shares: the commands of all its panes and the saved ones, which it recalls and
/// suggests after its own, each program's own history, the programs the config adds to the line editors, and the bash
/// colourer.
#[derive(Clone)]
pub struct SharedInput {
    history: Rc<RefCell<History>>,
    /// The saved commands (main_window/saved_recall.rs), and how many reads of them have ended.
    saved: Rc<RefCell<History>>,
    saved_reads: Rc<std::cell::Cell<u64>>,
    /// Lines sent to programs reading a line, by program (python3, psql): in memory only, never saved.
    programs: Rc<RefCell<HashMap<String, History>>>,
    /// The config's `line_input_programs`.
    line_editors: Rc<RefCell<Vec<String>>>,
    highlighter: Rc<RefCell<Option<Highlighter>>>,
    /// The config's `history_ctrl_r`.
    ctrl_r: Rc<std::cell::Cell<HistoryCtrlR>>,
}

impl SharedInput {
    pub fn new(line_editors: &[String], ctrl_r: HistoryCtrlR) -> Self {
        Self {
            history: Rc::default(),
            saved: Rc::default(),
            saved_reads: Rc::default(),
            programs: Rc::default(),
            line_editors: Rc::new(RefCell::new(line_editors.to_vec())),
            highlighter: Rc::new(RefCell::new(Highlighter::new())),
            ctrl_r: Rc::new(std::cell::Cell::new(ctrl_r)),
        }
    }

    /// The config's `history_ctrl_r` changed.
    pub fn set_history_ctrl_r(&self, ctrl_r: HistoryCtrlR) {
        self.ctrl_r.set(ctrl_r);
    }

    /// The config's `line_input_programs` changed.
    pub fn set_line_editors(&self, line_editors: &[String]) {
        *self.line_editors.borrow_mut() = line_editors.to_vec();
    }

    /// The saved commands as just read.
    pub fn set_saved(&self, saved: History) {
        *self.saved.borrow_mut() = saved;
    }

    /// A read of the saved commands ended, with a list or without.
    pub fn saved_read_ended(&self) {
        self.saved_reads.set(self.saved_reads.get() + 1);
    }

    /// How many saved commands are known, and how many reads of them have ended.
    pub fn saved_known(&self) -> (usize, u64) {
        (self.saved.borrow().len(), self.saved_reads.get())
    }

    /// Takes a deleted command out of the shared lists.
    pub fn forget(&self, command: &str) {
        self.history.borrow_mut().forget(command);
        self.saved.borrow_mut().forget(command);
    }

    /// What an input whose pane ran `own` offers for lines to `target`: at a shell its own commands, then the window's
    /// and the saved ones; in a program that program's lines alone.
    fn recall<R>(&self, own: &History, target: &Target, faults: Faults, use_it: impl FnOnce(&Recall<'_>) -> R) -> R {
        if matches!(target, Target::Program(_)) {
            return self.history(target, faults.shared_history(), |history| use_it(&Recall::only(history)));
        }
        let wrong = RecallFaults {
            own_last: faults.is("recall-saved-first"),
            repeats: faults.is("recall-repeats"),
            live: faults.is("recall-live-walk"),
        };
        use_it(&Recall::pane(own, &self.history.borrow(), &self.saved.borrow(), wrong))
    }

    /// The history for lines sent to `target`: the shell's, or the program's own. The planted fault `shared-history`
    /// puts every program's lines in the shell's.
    fn history<R>(
        &self,
        target: &Target,
        shared: bool,
        use_it: impl FnOnce(&mut History) -> R,
    ) -> R {
        match target {
            Target::Program(name) if !shared => {
                use_it(self.programs.borrow_mut().entry(name.clone()).or_default())
            }
            _ => use_it(&mut self.history.borrow_mut()),
        }
    }
}

/// One pane's input and the blocks it has learnt commands from.
pub struct Input {
    pub(super) model: PaneInput,
    shared: SharedInput,
    /// The commands this pane ran: sent from its input, or by its finished blocks.
    own: History,
    seen: BTreeSet<String>,
    /// The left button went down in the text and a drag selects.
    dragging: bool,
    /// The server's last word on who waits for input while a command runs (`line_read`, null for nobody), and when
    /// it was asked for.
    line: Option<(Value, Instant)>,
    /// When the input last sent a line: evidence asked for before then is stale.
    sent_at: Option<Instant>,
    /// Shift+Tab handed the line to the program: its keys go there until Enter, Ctrl+C or Ctrl+D ends that line.
    handed: bool,
    /// Agent mode (the Agent part of the Shell | Agent | Ask switch): the text is a task for an agent, and Enter
    /// starts one.
    pub(super) agent: bool,
    /// Which configured agent tool Agent mode starts: an index in the config's order.
    pub(super) agent_tool: usize,
    /// Why the last task or question was not sent, while the input keeps it.
    refused: Option<String>,
    /// Ask mode (AI help): the text is a question, and Enter asks the model for a command.
    pub(super) ask: bool,
    /// What Ask shows in this pane.
    pub(super) asking: super::ask::Asking,
}

impl Input {
    pub fn new(shared: SharedInput) -> Self {
        Self {
            model: PaneInput::default(),
            shared,
            own: History::default(),
            seen: BTreeSet::new(),
            dragging: false,
            line: None,
            sent_at: None,
            handed: false,
            agent: false,
            agent_tool: 0,
            refused: None,
            ask: false,
            asking: super::ask::Asking::default(),
        }
    }
}

/// A pane's input as the main window draws it.
pub struct InputShown {
    pub view: View,
    /// Why the input steps aside, when it does: keys go to the program.
    pub aside: Option<Aside>,
    /// The caret shows now (the blink's on phase, or it rests).
    pub caret: bool,
    /// How the caret blinks: the config's blink, when it last restarted (motion time, ms), and whether the window
    /// has the focus (without it the caret stays shown).
    pub blink: (Blink, f64, bool),
    /// The input is in Agent mode.
    pub agent: bool,
    /// The agent tool Agent mode starts, by its place in the config.
    pub agent_tool: usize,
    /// The input is in Ask mode.
    pub ask: bool,
    /// What Ask shows.
    pub asking: super::ask::Asking,
    /// Why the input's task or question was not sent, while it keeps the text.
    pub refused: Option<String>,
}

impl TerminalPane {
    /// Who the input takes keys for now, or why it steps aside; None in a pane without one.
    fn input_target(&self) -> Option<Result<Target, Aside>> {
        let input = self.input.as_ref()?;
        let line = input
            .line
            .as_ref()
            .filter(|(_, asked)| input.sent_at.is_none_or(|sent| *asked > sent))
            .map(|(line, _)| line);
        Some(self.decide_with(line).and_then(|target| match target {
            Target::Program(_) if input.handed => Err(Aside::Running),
            target => Ok(target),
        }))
    }

    /// [`pane_input::decide`] for this pane with the evidence `line`.
    pub(super) fn decide_with(&self, line: Option<&Value>) -> Result<Target, Aside> {
        let faults = self.record.faults();
        let (sent_seq, programs) = self.input.as_ref().map_or((0, Vec::new()), |input| {
            (
                input.model.sent_seq(),
                input.shared.line_editors.borrow().clone(),
            )
        });
        let rules = Rules {
            programs,
            echo_off_taken: faults.echo_off_taken(),
            node_any_argv: faults.node_any_argv(),
        };
        let alternate = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.modes & MODE_ALT_SCREEN != 0);
        let decided =
            pane_input::decide(&self.blocks["prompt"], alternate, sent_seq, line, &rules);
        match &self.input {
            Some(input) => input.model.after_handover(&self.blocks, decided),
            None => decided,
        }
    }

    fn input_aside(&self) -> Option<Aside> {
        self.input_target()?.err()
    }

    /// The link's word on who waits for input (null for nobody), asked for at `asked`; the pane is drawn again when
    /// that changes where its keys go.
    pub(super) fn line_update(&mut self, line: Value, asked: Instant, cx: &mut Context<Self>) {
        let before = self.input_target();
        let Some(input) = self.input.as_mut() else {
            return;
        };
        input.line = Some((line, asked));
        if self.blocks["prompt"]["at_prompt"] == true {
            input.handed = false;
        }
        if self.input_target() != before {
            cx.notify();
        }
    }

    /// Keys sent to the program while the input stepped aside: after Shift+Tab handed it the line, Enter, Ctrl+C or
    /// Ctrl+D ends that line, and the input waits for the program to read again.
    pub(super) fn program_keys(&mut self, bytes: &[u8]) {
        if let Some(input) = self.input.as_mut().filter(|input| input.handed)
            && bytes
                .iter()
                .any(|byte| matches!(byte, b'\r' | b'\n' | 0x03 | 0x04))
        {
            input.handed = false;
            input.sent_at = Some(Instant::now());
        }
    }

    /// Whether the shell's last prompt mark says it is at its prompt (a planted fault of the close question judges
    /// by it).
    pub fn at_prompt(&self) -> bool {
        self.blocks["prompt"]["at_prompt"] == true
    }

    /// While the close question shows, no byte goes to the program (`mouse_open`: only the mouse still does, as
    /// the planted fault `mouse-passes-through` has it).
    pub fn set_blocked(&mut self, blocked: bool, mouse_open: bool) {
        self.blocked = blocked;
        self.mouse_open = mouse_open;
    }

    /// Whether this is the window's pane that last had the keyboard.
    pub fn is_primary(&self) -> bool {
        self.primary
    }

    /// True while the pane's command input takes its keys (it is shown and not stepped aside).
    pub(super) fn input_takes_keys(&self) -> bool {
        self.input.is_some() && self.input_aside().is_none()
    }

    /// True when the pane has no command input or its input holds no text.
    pub(super) fn input_is_empty(&self) -> bool {
        self.input
            .as_ref()
            .is_none_or(|input| input.model.is_empty())
    }

    /// The input as drawn, or None in a pane without one (classic input).
    pub fn input_shown(&self) -> Option<InputShown> {
        let input = self.input.as_ref()?;
        let mut highlighter = input.shared.highlighter.borrow_mut();
        let target = self.input_target()?;
        let faults = self.record.faults();
        let reads = target.as_ref().unwrap_or(&Target::Shell);
        let view = input.shared.recall(&input.own, reads, faults, |recall| {
            input.model.view(recall, highlighter.as_mut())
        });
        Some(InputShown {
            view,
            aside: target.err(),
            caret: !self.window_active || self.blink.visible(self.blink_elapsed()),
            blink: (self.blink, self.blink_start, self.window_active),
            agent: input.agent,
            agent_tool: input.agent_tool,
            ask: input.ask,
            asking: input.asking.clone(),
            refused: input.refused.clone(),
        })
    }

    /// The next of `count` agent tools for Agent mode, after the last the first again.
    pub fn next_agent_tool(&mut self, count: usize, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut()
            && count > 0
        {
            input.agent_tool = (input.agent_tool + 1) % count;
            cx.notify();
        }
    }

    /// Puts the input in Agent mode or back in Shell mode.
    pub fn set_agent_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut()
            && (input.agent != on || input.ask)
        {
            input.agent = on;
            input.ask = false;
            cx.notify();
        }
    }

    /// Enter in Agent mode (or, with the planted fault `shell-mode-starts-agent`, in Shell mode): the text goes to the
    /// window as an agent's task, `split` with Alt held. True when the key was taken that way.
    fn agent_enter(&mut self, chord: boltty_state::keys::Chord, cx: &mut Context<Self>) -> bool {
        let fault = self.record.faults().shell_mode_starts_agent();
        let Some(input) = self.input.as_mut() else {
            return false;
        };
        let enter = chord.key == Key::Enter && !chord.mods.shift && !chord.mods.ctrl;
        if !enter || !(input.agent || fault) {
            return false;
        }
        if let Some(text) = input.model.take_text() {
            cx.emit(super::PaneEvent::StartAgent {
                text,
                split: chord.mods.alt,
            });
        }
        cx.notify();
        true
    }

    /// Enter in Agent or Ask mode while a program (a REPL, `read`, a nested shell) reads the line: the text was meant
    /// for an agent or for Ask, so the program never gets it. The input keeps it and says why; an agent starts from a
    /// shell prompt. The planted fault `agent-text-to-program` sends it to the program as before. True when taken.
    fn mode_enter_in_program(
        &mut self,
        chord: boltty_state::keys::Chord,
        program: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let fault = self.record.faults().agent_text_to_program();
        let Some(input) = self.input.as_mut() else {
            return false;
        };
        let enter = chord.key == Key::Enter && !chord.mods.shift && !chord.mods.ctrl;
        if !enter || !(input.agent || input.ask) || fault {
            return false;
        }
        // The name comes from the process table, which a program sets itself: no control character is kept.
        let name: String = program.chars().filter(|c| !c.is_control()).collect();
        let reason = if input.agent {
            format!("{name} is reading this line, not a shell. Start the agent at a shell prompt.")
        } else {
            format!("{name} is reading this line, not a shell. Ask at a shell prompt.")
        };
        input.model.set_notice(reason.clone());
        input.refused = Some(reason);
        cx.notify();
        true
    }

    /// The window refused the task `text` it took from the input: it goes back into the input, which says why.
    pub(crate) fn refuse_task(&mut self, text: &str, reason: String, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut() {
            input.model.insert_text(text);
            input.model.set_notice(reason.clone());
            input.refused = Some(reason);
            cx.notify();
        }
    }

    /// Ctrl+R in the input's Shell mode at a prompt asks the window for the history panel, searching for the input's
    /// text; the shell gets nothing. In Agent and Ask mode the key does nothing. True when it was Ctrl+R.
    ///
    /// Which Ctrl+R (`history_ctrl_r`): by default the panel opens unless the shell's prompt mark says it binds Ctrl+R
    /// to something of its own (fzf, atuin, a `bind -x`), or does not say; then the typed line is handed to the shell
    /// without Enter,
    /// followed by Ctrl+R, and the input steps aside until the next prompt. Text of several lines cannot be handed
    /// over, so for it the panel opens whatever the shell binds.
    fn history_panel_key(
        &mut self,
        chord: boltty_state::keys::Chord,
        cx: &mut Context<Self>,
    ) -> bool {
        let ctrl_r =
            chord.key == Key::Char('r') && chord.mods.ctrl && !chord.mods.shift && !chord.mods.alt;
        let faults = self.record.faults();
        // Only a prompt mark that says Ctrl+R is the shell's own default search lets the panel open by default; a
        // shell that does not say (fish has no such report) keeps the key, as it would in any terminal.
        let bound = self.blocks["prompt"]["ctrl_r"] != "default";
        let seq = self.blocks["prompt"]["seq"].as_u64().unwrap_or(0);
        let Some(input) = self.input.as_mut().filter(|_| ctrl_r) else {
            return false;
        };
        if input.agent || input.ask {
            return true;
        }
        let several_lines = input.model.text().contains('\n');
        let shell_gets_it = !faults.history_ignores_binding()
            && !several_lines
            && match input.shared.ctrl_r.get() {
                HistoryCtrlR::PanelUnlessBound => bound,
                HistoryCtrlR::Panel => false,
                HistoryCtrlR::Shell => true,
            };
        if !shell_gets_it {
            cx.emit(super::PaneEvent::HistoryPanel {
                query: input.model.text().to_owned(),
            });
            return true;
        }
        // The planted fault `history-handover-enter` sends the line with Enter instead of the shell's Ctrl+R.
        let end: &[u8] = if faults.history_handover_enter() {
            b"\r"
        } else {
            b"\x12"
        };
        let bytes = input.model.hand_over_to_shell(seq, end);
        input.sent_at = Some(Instant::now());
        self.send(&bytes);
        cx.notify();
        true
    }

    /// The planted fault `history-grabs-programs`: Ctrl+R opens the history panel over any program, even while the
    /// input steps aside. True when it did.
    pub(super) fn history_grab(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let m = &keystroke.modifiers;
        let ctrl_r = keystroke.key == "r" && m.control && !m.shift && !m.alt;
        if !ctrl_r || !self.record.faults().history_grabs_programs() {
            return false;
        }
        let Some(input) = self.input.as_ref() else {
            return false;
        };
        cx.emit(super::PaneEvent::HistoryPanel {
            query: input.model.text().to_owned(),
        });
        cx.stop_propagation();
        true
    }

    /// The command input's text ("" with the classic input), which the history panel opens with.
    pub(crate) fn history_query(&self) -> String {
        self.input
            .as_ref()
            .map(|input| input.model.text().to_owned())
            .unwrap_or_default()
    }

    /// A command taken from the history panel. Control characters other than tab and newline are left out first, so
    /// a saved command never presses keys. With the command input it replaces the input's text as one undo step, so
    /// one Ctrl+Z gives the old text back, and with `run` it is sent as Enter sends the input, but only to the shell
    /// at its prompt: over a running program or a password read it waits in the input for the next prompt. With the
    /// classic input it is pasted at the shell's prompt (a bracketed paste), and `run` adds Enter; over a program
    /// nothing is sent.
    pub(crate) fn take_history_command(
        &mut self,
        command: &str,
        run: bool,
        cx: &mut Context<Self>,
    ) {
        let faults = self.record.faults();
        let text = if faults.history_presses_keys() {
            command.to_owned()
        } else {
            boltty_state::history_panel::input_text(command)
        };
        // The planted fault `history-enter-runs` runs whatever is taken, as Enter in the shell's own search does.
        let run = run || faults.history_enter_runs();
        let at_prompt = matches!(self.input_target(), Some(Ok(Target::Shell)));
        if let Some(input) = self.input.as_mut() {
            input.model.replace_text(&text);
            if run && at_prompt {
                self.submit_input();
            }
        } else if self.blocks["prompt"]["at_prompt"] == true {
            let mut bytes = b"\x1b[200~".to_vec();
            bytes.extend_from_slice(text.as_bytes());
            bytes.extend_from_slice(b"\x1b[201~");
            if run {
                bytes.push(b'\r');
            }
            self.send(&bytes);
        }
        cx.notify();
    }

    /// Whether the cursor and the input's caret show now, as today's window blinks them: on and off while the window
    /// has focus, until the blink timeout after the last key; steady without focus. Wakes the pane for the next
    /// change, so a resting blink draws no frames.
    pub(super) fn caret_on(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.window_active {
            return true;
        }
        let elapsed = self.blink_elapsed();
        // On the test clock the blink follows the clock's steps, never the real time.
        if !crate::motion::test_clock() {
            let now = Instant::now();
            let start = now.checked_sub(elapsed).unwrap_or(now);
            let next = self.blink.next_change(start, now);
            if let (None, Some(at)) = (&self.blink_task, next) {
                self.wake_in(at.saturating_duration_since(now), cx);
            }
        }
        self.blink.visible(elapsed)
    }

    /// Draws the pane again after `wait`, unless a wake is already due by then.
    fn wake_in(&mut self, wait: Duration, cx: &mut Context<Self>) {
        if self.blink_task.is_some() {
            return;
        }
        self.blink_task = Some(cx.spawn(async move |pane, cx| {
            cx.background_executor().timer(wait).await;
            let _ = pane.update(cx, |pane, cx| {
                pane.blink_task = None;
                cx.notify();
            });
        }));
    }

    /// Draws the pane (and so its input's caret, whose blink fades) again after `wait` on the real clock: the next
    /// fade's start. A wake already due sooner stands.
    pub(crate) fn wake_caret_in(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let due = Instant::now() + wait;
        if self.caret_task.as_ref().is_some_and(|(at, _)| *at <= due) {
            return;
        }
        let task = cx.spawn(async move |pane, cx| {
            cx.background_executor().timer(wait).await;
            let _ = pane.update(cx, |pane, cx| {
                pane.caret_task = None;
                cx.notify();
            });
        });
        self.caret_task = Some((due, task));
    }

    /// How long ago the blink restarted, in motion time.
    fn blink_elapsed(&self) -> Duration {
        Duration::from_secs_f64(((crate::motion::now() - self.blink_start) / 1000.0).max(0.0))
    }

    /// Commands the pane's finished blocks ran join its own history and the window's.
    pub(super) fn learn_commands(&mut self) {
        if let Some(input) = self.input.as_mut() {
            let mut window = input.shared.history.borrow_mut();
            for (command, at) in pane_input::learn(&mut input.seen, &self.blocks) {
                for history in [&mut input.own, &mut *window] {
                    match at {
                        Some(at) => history.push_at(&command, at),
                        None => history.push(&command),
                    }
                }
            }
        }
    }

    /// `command` was deleted from the saved history: the input no longer offers it.
    pub(crate) fn forget_command(&mut self, command: &str, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut() {
            input.own.forget(command);
            input.model.end_recall();
            cx.notify();
        }
    }

    /// A key while the input takes keys. Typed characters are left to the input method, which delivers them as
    /// text; every other key is the input's, so none reaches the program.
    pub(super) fn input_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        // Insert is no key of the input.
        let Some(chord) = chord_of(keystroke).filter(|chord| chord.key != Key::Insert) else {
            return;
        };
        let typed = !chord.mods.ctrl && !chord.mods.alt && matches!(chord.key, Key::Char(_));
        // Ctrl+Space and Alt+Space are no keys of the input either.
        if typed || chord.key == Key::Char(' ') {
            return;
        }
        cx.stop_propagation();
        self.return_to_newest();
        let Some(Ok(target)) = self.input_target() else {
            return;
        };
        if let Some(input) = self.input.as_mut() {
            input.refused = None;
        }
        if let Target::Program(program) = &target
            && self.mode_enter_in_program(chord, program, cx)
        {
            return;
        }
        if matches!(target, Target::Shell) {
            let plain = !chord.mods.shift && !chord.mods.ctrl && !chord.mods.alt;
            if plain && chord.key == Key::Escape && self.ask_escape(cx) {
                return;
            }
            if plain && chord.key == Key::Enter && self.ask_enter(cx) {
                return;
            }
            if self.agent_enter(chord, cx) {
                return;
            }
            if self.history_panel_key(chord, cx) {
                return;
            }
        }
        let faults = self.record.faults();
        if faults.is("recall-reads-on-key") {
            read_on_key();
        }
        let Some(input) = self.input.as_mut() else {
            return;
        };
        let program = matches!(target, Target::Program(_));
        // Ctrl+R in a program reading a line (a nested shell, python, psql) is the program's own: it gets the typed
        // line and Ctrl+R, and its keys go there until that line ends, as after Shift+Tab.
        if program
            && chord.key == Key::Char('r')
            && chord.mods.ctrl
            && !chord.mods.shift
            && !chord.mods.alt
        {
            let mut bytes = input.model.hand_over().unwrap_or_default();
            // The planted fault `history-handover-enter` sends the line with Enter here too, as at the shell's prompt.
            bytes.push(if self.record.faults().history_handover_enter() {
                b'\r'
            } else {
                0x12
            });
            input.handed = true;
            self.send(&bytes);
            cx.notify();
            return;
        }
        // Shift+Tab in a program hands it the line, so its own completion takes over.
        if program
            && chord.key == Key::Tab
            && chord.mods.shift
            && !chord.mods.ctrl
            && !chord.mods.alt
        {
            if let Some(bytes) = input.model.hand_over() {
                input.handed = true;
                self.send(&bytes);
            }
            cx.notify();
            return;
        }
        let step = input.shared.recall(&input.own, &target, faults, |recall| input.model.key(chord, None, recall));
        match step {
            Step::Ignored | Step::Done => {}
            Step::Submit if program => self.submit_line(&target),
            Step::Submit => {
                self.submit_input();
                self.ask_text_changed();
            }
            Step::Complete if program => self.complete_line(&target),
            Step::Complete => self.complete_input(),
            Step::Shell(bytes) => {
                if let Some(input) = self.input.as_mut() {
                    input.sent_at = Some(Instant::now());
                }
                self.send(bytes);
            }
        }
        self.ask_text_changed();
        cx.notify();
    }

    /// Enter for a program reading a line: the evidence is asked for again first, and when the program no longer
    /// reads a line from the input (it went raw, another program reads, echo went off) nothing is sent and the text
    /// stays. The planted fault `no-enter-recheck` sends without asking.
    pub(super) fn submit_line(&mut self, target: &Target) {
        if !self.record.faults().no_enter_recheck() {
            let asked = Instant::now();
            let fresh = crate::request_log::exchange(
                &self.client,
                4,
                "input_state",
                &json!({"tab_id": self.tab}),
            )
            .map(|reply| reply["line_read"].clone())
            .unwrap_or(Value::Null);
            let still = self.decide_with(Some(&fresh));
            if let Some(input) = self.input.as_mut() {
                input.line = Some((fresh, asked));
            }
            if still.as_ref() != Ok(target) {
                return;
            }
        }
        let bracketed = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.modes & MODE_BRACKETED_PASTE != 0);
        let shared = self.record.faults().shared_history();
        let Some(input) = self.input.as_mut() else {
            return;
        };
        let (text, seq) = (input.model.text().to_owned(), input.model.sent_seq());
        let bytes = input.shared.clone().history(target, shared, |history| {
            input.model.submit_line(bracketed, history)
        });
        if let Some(bytes) = bytes {
            input.sent_at = Some(Instant::now());
            self.trace.borrow_mut().key_event();
            self.send_line(&bytes, &text, seq);
        }
    }

    /// Sends a line from the input bar. When it cannot go (the connection to the session server is down, as during
    /// a reconnect after an update), the line goes back into the bar with a note, for the person to send again: it
    /// is never held and sent later on its own. The planted fault `input-cleared-on-failed-send` leaves the bar empty.
    fn send_line(&mut self, bytes: &[u8], text: &str, seq: u64) {
        let (_, sent) = self.deliver(bytes, false);
        if sent || self.record.faults().is("input-cleared-on-failed-send") {
            return;
        }
        if let Some(input) = self.input.as_mut() {
            input.sent_at = None;
            input.model.unsend(
                text,
                seq,
                "Not sent: the session server is reconnecting. Press Enter to send it again.".to_owned(),
            );
        }
    }

    /// Tab for a program: words from its own history and from the screen.
    fn complete_line(&mut self, target: &Target) {
        let shared = self.record.faults().shared_history();
        let mut words: Vec<String> = Vec::new();
        if let Some(snapshot) = &self.snapshot {
            for row in snapshot.cells.chunks(snapshot.cols.max(1)) {
                let text: String = row.iter().map(|cell| cell.ch).collect();
                words.extend(
                    text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
                        .filter(|word| word.chars().count() >= 3)
                        .map(str::to_owned),
                );
            }
        }
        let Some(input) = self.input.as_mut() else {
            return;
        };
        let mut known: Vec<String> = input.shared.clone().history(target, shared, |history| {
            history
                .newest()
                .flat_map(|line| {
                    line.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).rev()
                })
                .filter(|word| word.chars().count() >= 3)
                .map(str::to_owned)
                .collect()
        });
        known.extend(words);
        input.model.complete_from(&known);
    }

    /// Input-method text or a paste, into the input.
    pub(super) fn input_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.return_to_newest();
        if let Some(input) = self.input.as_mut() {
            input.model.insert_text(text);
            cx.notify();
        }
        self.ask_text_changed();
    }

    pub(super) fn submit_input(&mut self) {
        let bracketed = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.modes & MODE_BRACKETED_PASTE != 0);
        let seq = self.blocks["prompt"]["seq"].as_u64().unwrap_or(0);
        let Some(input) = self.input.as_mut() else {
            return;
        };
        let (text, before) = (input.model.text().to_owned(), input.model.sent_seq());
        let bytes = input.model.submit(bracketed, seq, &mut input.own);
        if let Some(bytes) = bytes {
            input.shared.history.borrow_mut().push(&text);
            input.sent_at = Some(Instant::now());
            self.trace.borrow_mut().key_event();
            self.send_line(&bytes, &text, before);
        }
    }

    /// Tab: asks the pane's shell (fish or bash) for its completions, in the shell's folder and with its program, both
    /// read from the server now; Boltty's own completer answers for the command word and when the shell offers none.
    /// The planted faults turn the shell off (`shell-completion-off`) or the whole of Tab (`tab-completes-nothing`).
    ///
    /// Both completers run here, on the shell and folder the server names. In a window for another machine that would
    /// let the host choose a program and a folder on this computer, so there Tab only says that it does not work (the
    /// planted fault `remote-tab-asks-local-shell` completes there too).
    ///
    /// The shell and the folder are those of the pane's own process, never what a program printed. Two planted faults
    /// take printed text instead: `tab-uses-reported-folder` the folder last reported with OSC 7, and
    /// `tab-uses-titled-shell` the program the pane's title names, when it names a shell.
    fn complete_input(&mut self) {
        let faults = self.record.faults();
        if let Some(host) = self.host.as_ref().filter(|_| !faults.is("remote-tab-asks-local-shell")) {
            if let Some(input) = self.input.as_mut() {
                input.model.set_notice(format!("Tab completion doesn't work in a window connected to {host} yet."));
            }
            return;
        }
        if faults.tab_completes_nothing() {
            return;
        }
        let info = crate::request_log::exchange(
            &self.client,
            3,
            "terminal_info",
            &json!({"tab_id": self.tab}),
        )
        .ok();
        let Some(cwd) = info
            .as_ref()
            .and_then(|info| info["cwd"].as_str().map(PathBuf::from))
        else {
            return;
        };
        let cwd = if faults.is("tab-uses-reported-folder") {
            self.client
                .exchange(3, "terminal_cwd", &json!({"tab_id": self.tab}))
                .ok()
                .and_then(|reply| reply["cwd"].as_str().map(PathBuf::from))
                .unwrap_or(cwd)
        } else {
            cwd
        };
        let named = |field: &str| {
            let program = info.as_ref()?[field].as_str()?;
            Some((Shell::of(program)?, PathBuf::from(program)))
        };
        let titled = faults.is("tab-uses-titled-shell").then(|| named("title")).flatten();
        let shell = titled
            .or_else(|| named("exe"))
            .filter(|_| !faults.shell_completion_off());
        let Some(input) = self.input.as_mut() else {
            return;
        };
        let home = boltty_core::platform::home_dir();
        let path = std::env::var_os("PATH");
        input
            .model
            .complete_asking(&cwd, home.as_deref(), path.as_deref(), |line| {
                shell.map_or_else(Vec::new, |(shell, exe)| {
                    shell_complete::ask(shell, &exe, line, &cwd)
                })
            });
    }

    /// Whether the input shows its completion list now (it takes keys and the list is open).
    pub fn completion_listed(&self) -> bool {
        self.input_takes_keys()
            && self
                .input
                .as_ref()
                .is_some_and(|input| input.model.popup_open())
    }

    /// Row `index` of the completion list goes in place of the word, and the list closes.
    pub fn pick_completion(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut()
            && input.model.pick(index)
        {
            cx.notify();
        }
    }

    /// Closes the completion list, leaving the text as typed.
    pub fn close_completion(&mut self, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut()
            && input.model.close_popup()
        {
            cx.notify();
        }
    }

    /// A press in the input's text: the caret to that line and column (Shift extends the selection), and a drag
    /// from here selects.
    pub fn input_press(&mut self, line: usize, col: usize, extend: bool, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut() {
            input.model.click(line, col, extend);
            input.dragging = true;
            cx.notify();
        }
    }

    /// The pointer moved over the input's text with the button held: the selection follows it, when the press began
    /// in the text.
    pub fn input_drag(&mut self, line: usize, col: usize, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut().filter(|input| input.dragging) {
            input.model.click(line, col, true);
            cx.notify();
        }
    }

    /// A press anywhere else in the pane ends any drag in the input.
    pub(super) fn input_release(&mut self) {
        if let Some(input) = self.input.as_mut() {
            input.dragging = false;
        }
    }
}

/// The planted fault `recall-reads-on-key`'s read: the history file on the drawing thread at every key, as slow as a
/// large file on a slow disk.
fn read_on_key() {
    std::thread::sleep(Duration::from_millis(600));
    if let Some(path) = boltty_core::platform::history_path() {
        let _ = boltty_core::history::saved_page(&path, Duration::ZERO, None);
    }
}
