//! The newest part of a command's output, in memory that never outgrows it.

use super::{Command, CoreError, Engine, ResultState, Tab, error};
use std::{
    collections::VecDeque,
    ops::Deref,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// How much of a command's output is kept, raw and masked each: the newest 8 MiB.
pub(super) const KEPT_MOST: usize = 8 * 1024 * 1024;
const MIB: usize = 1024 * 1024;

/// The sizes `shell_output_mib` takes, in MiB: up to what every other command keeps.
pub const SHELL_OUTPUT_MIB: std::ops::RangeInclusive<usize> = 1..=KEPT_MOST / MIB;
/// The sizes `finished_output_mib` takes beside 0 (no limit), in MiB. The least holds one command's two full copies, so
/// the output of a command that has just ended can always be read.
pub const FINISHED_OUTPUT_MIB: std::ops::RangeInclusive<usize> = 2 * KEPT_MOST / MIB..=4096;

/// How much output the panes keep, as the settings say now.
pub(super) struct Limits {
    /// The most of a user's own shell, whose pane has its scrollback beside it, raw and masked each
    /// (`shell_output_mib`).
    shell: AtomicUsize,
    /// The most of a pane's finished commands, raw and masked together (`finished_output_mib`); the largest number is no
    /// limit.
    finished: AtomicUsize,
}

impl Limits {
    /// The limits of a server that has not read its settings: the defaults.
    pub(super) fn new() -> Self {
        let limits = Self::before_settings();
        limits.set(&super::sessions::SessionSettings::default());
        limits
    }

    /// The limits of a server that takes over from an earlier build, until it has read its settings: nothing goes that
    /// they might keep.
    pub(super) fn before_settings() -> Self {
        Self { shell: AtomicUsize::new(KEPT_MOST), finished: AtomicUsize::new(usize::MAX) }
    }

    /// Takes the limits from the settings; true when one changed.
    fn set(&self, settings: &super::sessions::SessionSettings) -> bool {
        let shell = (settings.shell_output_mib * MIB).min(KEPT_MOST);
        let finished = match settings.finished_output_mib {
            0 => usize::MAX,
            mib => mib * MIB,
        };
        let before = (self.shell.swap(shell, Ordering::AcqRel), self.finished.swap(finished, Ordering::AcqRel));
        before != (shell, finished)
    }

    pub(super) fn shell(&self) -> usize {
        self.shell.load(Ordering::Acquire)
    }

    fn finished(&self) -> usize {
        self.finished.load(Ordering::Acquire)
    }
}

impl ResultState {
    /// The bytes of output kept, raw and masked together.
    fn kept(&self) -> usize {
        self.output.len() + self.safe.len()
    }

    /// Whether the command's output was let go of for the pane's limit. Only that empties the output of a command that
    /// printed something, so an update carries it without a mark of its own.
    fn let_go(&self) -> bool {
        self.total > 0 && self.output.is_empty()
    }
}

impl Command {
    /// Refuses a reader when the command's output, whose state is `s`, was let go of. The planted fault
    /// `gone-output-reads-empty` lets it read nothing instead.
    pub(super) fn still_kept(&self, s: &ResultState) -> Result<(), CoreError> {
        if !s.let_go() || crate::faults::planted("gone-output-reads-empty") {
            return Ok(());
        }
        let limit = match self.safety.kept.finished() {
            usize::MAX => String::new(),
            most => format!(": a pane keeps {} MiB of its finished commands", most / MIB),
        };
        Err(error("output_evicted", format!("the output of command {} is no longer kept{limit}", self.id)))
    }
}

impl Tab {
    /// The pane's commands, oldest first.
    pub(super) fn commands_in_order(&self) -> Vec<Arc<Command>> {
        let mut commands: Vec<Arc<Command>> = self.commands.lock().unwrap().all.values().cloned().collect();
        // Ids end in a number that grows: shorter ones are older.
        commands.sort_by(|a, b| (a.id.len(), &a.id).cmp(&(b.id.len(), &b.id)));
        commands
    }

    /// The output of the pane's current command was read to its end. The older commands' output makes room before
    /// anyone is told of the end.
    pub(crate) fn command_drained(&self, command: &Command) {
        let commands = self.commands_in_order();
        command.drained(|kept| self.limit_finished(&commands, Some((&command.id, kept))));
    }

    /// Lets go of the output of the oldest finished ones of `commands`, given oldest first, until the rest is within the
    /// pane's limit. `ending` is a command that ends now, whose state the caller holds, with the bytes it keeps. Output
    /// that has no masked copy yet stays: the copy is made from its first byte. The runs of a runner session are not
    /// limited: `run_output` promises each its 8 MiB.
    ///
    /// The planted faults: `finished-output-kept` lets nothing go, `newest-output-goes-first` starts at the other end,
    /// `running-output-counts` counts a command that still runs, `runs-cut-too` limits runs as well.
    pub(super) fn limit_finished(&self, commands: &[Arc<Command>], ending: Option<(&str, usize)>) {
        let planted = crate::faults::planted;
        let most = self.safety.kept.finished();
        let runs = self.runs.load(Ordering::Acquire) && !planted("runs-cut-too");
        if most == usize::MAX || runs || planted("finished-output-kept") {
            return;
        }
        let mut newest_first: Vec<&Arc<Command>> = commands.iter().rev().collect();
        if planted("newest-output-goes-first") {
            newest_first.reverse();
        }
        let mut kept = ending.map_or(0, |(_, kept)| kept);
        for command in newest_first {
            if ending.is_some_and(|(id, _)| id == command.id) {
                continue;
            }
            let mut s = command.state.lock().unwrap();
            if !s.done() && !planted("running-output-counts") {
                continue;
            }
            // Once one has gone every older one goes, also a small one that would still fit.
            kept = kept.saturating_add(s.kept());
            if kept > most && s.done() && s.copied() {
                s.output.keep_at_most(0);
                s.safe.keep_at_most(0);
            }
        }
    }
}

impl Engine {
    /// Takes the limits for kept output from the settings and applies a change to the open panes. A smaller limit gives
    /// memory back at once; a larger one holds for the output from now on. The planted fault `kept-limits-not-live`
    /// leaves the open panes alone.
    pub(super) fn configure_kept(&self, settings: &super::sessions::SessionSettings) {
        if !self.0.1.kept.set(settings) || crate::faults::planted("kept-limits-not-live") {
            return;
        }
        let tabs: Vec<Arc<Tab>> = {
            let state = self.0.0.lock().unwrap();
            state.tabs.values().chain(state.sides.values()).cloned().collect()
        };
        for tab in tabs {
            let commands = tab.commands_in_order();
            for command in &commands {
                command.limit_shell();
            }
            tab.limit_finished(&commands, None);
        }
    }
}

/// The newest bytes of an output, [`KEPT_MOST`] until [`KeptOutput::keep_at_most`] says less. It reads as the deque it
/// holds; only [`KeptOutput::add`] writes to it.
pub(super) struct KeptOutput {
    bytes: VecDeque<u8>,
    most: usize,
}

impl Default for KeptOutput {
    fn default() -> Self {
        Self::carried(VecDeque::new())
    }
}

impl KeptOutput {
    /// What a server update carried over: at most [`KEPT_MOST`] bytes.
    pub(super) fn carried(bytes: VecDeque<u8>) -> Self {
        Self { bytes, most: KEPT_MOST }
    }

    /// Keeps the newest `most` bytes from now on, and gives back the memory beyond them. The planted fault
    /// `kept-memory-held` keeps the memory.
    pub(super) fn keep_at_most(&mut self, most: usize) {
        self.most = most;
        self.bytes.drain(..self.bytes.len().saturating_sub(most));
        if !crate::faults::planted("kept-memory-held") {
            self.bytes.shrink_to(most);
        }
    }

    /// Adds `bytes` at the end and lets go of the oldest beyond the limit. Room is made before anything is added: a
    /// deque that grows past the limit first doubles its memory, and its contents then wander through all of it.
    pub(super) fn add(&mut self, bytes: &[u8]) {
        let bytes = &bytes[bytes.len().saturating_sub(self.most)..];
        let excess = (self.bytes.len() + bytes.len()).saturating_sub(self.most);
        self.bytes.drain(..excess);
        let needed = self.bytes.len() + bytes.len();
        if needed > self.bytes.capacity() {
            // Doubling keeps the copying small while the output grows, up to the limit and no further.
            let room = needed.max(self.bytes.capacity() * 2).min(self.most);
            self.bytes.reserve_exact(room - self.bytes.len());
        }
        self.bytes.extend(bytes);
    }
}

impl Deref for KeptOutput {
    type Target = VecDeque<u8>;

    fn deref(&self) -> &VecDeque<u8> {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Command, Engine, Launch};
    use super::*;
    use serde_json::{Value, json};
    use std::{path::Path, sync::Arc};

    /// Adds `pieces` pieces of `size` bytes to `kept` and to a plain deque that adds first and cuts afterwards. Both must
    /// hold the same bytes, and `kept` must stay within its memory after every piece.
    fn same_as_cutting_afterwards(mut kept: KeptOutput, size: usize, pieces: usize) {
        let mut plain = kept.bytes.clone();
        let most = kept.most;
        let mut next = 0u32;
        for piece in 0..pieces {
            let bytes: Vec<u8> = std::iter::repeat_with(|| {
                next = next.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (next >> 24) as u8
            })
            .take(size)
            .collect();
            kept.add(&bytes);
            plain.extend(&bytes);
            plain.drain(..plain.len().saturating_sub(most));
            // A page more for an allocator that rounds up.
            assert!(kept.capacity() <= most + 4096, "{} bytes of memory after piece {piece} of {size}", kept.capacity());
            assert_eq!(kept.len(), plain.len(), "after piece {piece} of {size}");
        }
        assert!(*kept == plain, "pieces of {size} read back differently");
    }

    #[test]
    fn output_of_any_piece_size_reads_the_same_in_8_mib() {
        // Up to the limit, over it, and round the whole deque at least once more.
        for size in [997, 4_096, 65_536, 100_003, 3 << 20, KEPT_MOST - 1, KEPT_MOST, KEPT_MOST + 1, 20 << 20] {
            same_as_cutting_afterwards(KeptOutput::default(), size, (20 << 20) / size + 3);
        }
        same_as_cutting_afterwards(KeptOutput::default(), 0, 2);
    }

    #[test]
    fn output_carried_over_an_update_stays_in_8_mib() {
        for carried in [1, 5_000_000, KEPT_MOST - 1, KEPT_MOST] {
            let mut bytes = VecDeque::with_capacity(carried);
            bytes.extend((0..carried).map(|at| (at % 251) as u8));
            same_as_cutting_afterwards(KeptOutput::carried(bytes), 65_537, 200);
        }
    }

    #[test]
    fn a_smaller_limit_keeps_the_newest_and_gives_the_memory_back() {
        for (before, left) in [(0, 0), (1_048_575, 1_048_575), (1_048_576, 1_048_576), (1_048_577, 1_048_576), (9 << 20, 1_048_576)] {
            let mut kept = KeptOutput::default();
            for piece in (0..before).collect::<Vec<usize>>().chunks(100_003) {
                kept.add(&piece.iter().map(|at| (at % 251) as u8).collect::<Vec<_>>());
            }
            kept.keep_at_most(1_048_576);
            assert!(kept.iter().copied().eq((before - left..before).map(|at| (at % 251) as u8)), "{before} bytes before");
            assert!(kept.capacity() <= 1_048_576 + 4096, "{} bytes of memory after {before}", kept.capacity());
            same_as_cutting_afterwards(kept, 100_003, 30);
        }
    }

    use super::super::sessions::SessionSettings;

    struct Session(Engine);
    impl Drop for Session {
        fn drop(&mut self) {
            self.0.shutdown();
        }
    }

    fn pane(engine: &Engine) -> String {
        let opened = engine.request("open_tab", &json!({"rows": 8, "cols": 80, "allow_agent": true}), true).unwrap();
        opened["tab_id"].as_str().unwrap().to_owned()
    }

    /// Runs a program that prints 3,000,000 letters in a new pane, as the user's shell or as any other command, and
    /// waits for its end.
    fn printed(engine: &Engine, shell: bool) -> (String, Arc<Command>) {
        let id = pane(engine);
        let command = print_in(engine, &id, 3_000_000, shell);
        (id, command)
    }

    /// The same with `count` letters in the pane `id`; the command exits with 7.
    fn print_in(engine: &Engine, id: &str, count: usize, shell: bool) -> Arc<Command> {
        let tab = engine.tab(id, true).unwrap();
        let script = format!("head -c {count} /dev/zero | tr '\\0' a; exit 7");
        let argv = ["sh", "-c", &script].map(str::to_owned).to_vec();
        let launch = Launch { argv, cwd: Path::new("/"), logo_first: false, appearance: None, env: Vec::new(), owner: false, shell };
        let command = engine.start_command(&tab, id, engine.lease(&tab), true, launch).unwrap();
        let wait = json!({"tab_id": id, "command_id": command, "timeout_ms": 30_000});
        assert_eq!(engine.request("wait", &wait, true).unwrap()["done"], true);
        tab.command(&command).unwrap()
    }

    fn settings(shell: usize, finished: usize) -> SessionSettings {
        SessionSettings { shell_output_mib: shell, finished_output_mib: finished, ..SessionSettings::default() }
    }

    /// The bytes each of `commands` keeps, raw and masked together.
    fn sizes(commands: &[Arc<Command>]) -> Vec<usize> {
        commands.iter().map(|command| command.state.lock().unwrap().kept()).collect()
    }

    /// The bytes kept, raw and masked, and all that were printed.
    fn kept(command: &Command) -> (usize, usize, u64) {
        let s = command.state.lock().unwrap();
        for copy in [&s.output, &s.safe] {
            assert!(copy.capacity() <= copy.most + 4096, "{} bytes of memory", copy.capacity());
        }
        (s.output.len(), s.safe.len(), s.total)
    }

    fn read(engine: &Engine, tab: &str, command: &Command, offset: u64, owner: bool) -> Result<Value, super::super::CoreError> {
        let args = json!({"tab_id": tab, "command_id": command.id, "offset": offset, "limit": 65_536, "encoding": "utf8"});
        engine.request("get_output", &args, owner)
    }

    #[test]
    fn a_shell_keeps_1_mib_and_any_other_command_8_mib() {
        let session = Session(Engine::new());
        let engine = &session.0;
        let (tab, command) = printed(engine, true);
        assert_eq!(kept(&command), (1_048_576, 1_048_576, 3_000_000));
        for owner in [true, false] {
            // 3,000,000 - 1,048,576.
            let gone = read(engine, &tab, &command, 1_951_423, owner).unwrap_err();
            assert_eq!((gone.code.as_str(), gone.message.as_str()), ("output_evicted", "earliest available offset: 1951424"));
            let page = read(engine, &tab, &command, 1_951_424, owner).unwrap();
            assert_eq!(page["data"], "a".repeat(65_536));
            assert_eq!((&page["retained_start"], &page["total_bytes"]), (&json!(1_951_424), &json!(3_000_000)));
        }
        let (tab, command) = printed(engine, false);
        assert_eq!(kept(&command), (3_000_000, 3_000_000, 3_000_000));
        assert_eq!(read(engine, &tab, &command, 0, false).unwrap()["retained_start"], 0);
        // As an update from a build that kept 8 MiB of it brings a shell back.
        command.carried_shell();
        assert_eq!(kept(&command), (1_048_576, 1_048_576, 3_000_000));
    }

    #[test]
    fn a_shell_keeps_8_mib_while_the_stored_secrets_are_unknown() {
        let session = Session(Engine::new());
        let engine = &session.0;
        engine.0.1.policy.hold();
        let (tab, command) = printed(engine, true);
        command.carried_shell();
        assert_eq!(kept(&command), (3_000_000, 0, 3_000_000));
        assert_eq!(read(engine, &tab, &command, 0, false).unwrap_err().code, "secrets_pending");
        engine.0.1.policy.release();
        engine.tab(&tab, true).unwrap().release_held();
        assert_eq!(kept(&command), (1_048_576, 1_048_576, 3_000_000));
        assert_eq!(read(engine, &tab, &command, 1_951_424, false).unwrap()["data"], "a".repeat(65_536));
    }

    #[test]
    fn a_shells_limit_follows_the_setting() {
        let session = Session(Engine::new());
        let engine = &session.0;
        engine.configure_sessions(settings(2, 64));
        let id = pane(engine);
        // A shell that goes on running.
        let tab = engine.tab(&id, true).unwrap();
        let first = Arc::new(Command::new("c0".into(), id.clone(), &tab, true, true).unwrap());
        tab.commands.lock().unwrap().all.insert("c0".into(), first.clone());
        first.append(&[b'a'; 3_000_000]);
        assert_eq!(kept(&first), (2_097_152, 2_097_152, 3_000_000));
        engine.configure_sessions(settings(1, 64));
        assert_eq!(kept(&first), (1_048_576, 1_048_576, 3_000_000));
        // What has gone does not come back; the next output has the room.
        engine.configure_sessions(settings(8, 64));
        assert_eq!(kept(&first), (1_048_576, 1_048_576, 3_000_000));
        first.append(&[b'a'; 1_000_000]);
        assert_eq!(kept(&first), (2_048_576, 2_048_576, 4_000_000));
        assert_eq!(kept(&print_in(engine, &id, 3_000_000, true)), (3_000_000, 3_000_000, 3_000_000));
    }

    #[test]
    fn the_oldest_finished_commands_of_a_pane_let_go_of_their_output() {
        let session = Session(Engine::new());
        let engine = &session.0;
        engine.configure_sessions(settings(1, 16));
        let id = pane(engine);
        // 6,000,000 bytes each with the masked copy; two are within 16,777,216, three are not.
        let mut commands: Vec<Arc<Command>> = (0..4).map(|_| print_in(engine, &id, 3_000_000, false)).collect();
        assert_eq!(sizes(&commands), [0, 0, 6_000_000, 6_000_000]);
        let command = &commands[1];
        for owner in [true, false] {
            let gone = read(engine, &id, command, 0, owner).unwrap_err();
            let says = format!("the output of command {} is no longer kept: a pane keeps 16 MiB of its finished commands", command.id);
            assert_eq!((gone.code.as_str(), gone.message), ("output_evicted", says));
            let end = read(engine, &id, command, 3_000_000, owner).unwrap();
            assert_eq!((&end["data"], &end["eof"], &end["total_bytes"]), (&json!(""), &json!(true), &json!(3_000_000)));
        }
        let status = engine.request("get_exit_code", &json!({"tab_id": id, "command_id": command.id}), true).unwrap();
        assert_eq!(status["exit_code"], 7);
        let tab = engine.tab(&id, true).unwrap();
        assert_eq!(engine.ai_block(&tab, &command.id, 10).unwrap_err().code, "output_evicted");
        let attached = json!([{"tab_id": id, "command_id": command.id}]);
        assert_eq!(engine.prompt_text("look", Some(&attached)).unwrap_err().code, "output_evicted");

        // No limit, then one again: it holds for the open pane at once, by the commands' age and not by their names.
        engine.configure_sessions(settings(1, 0));
        commands.extend((0..8).map(|_| print_in(engine, &id, 1_000_000, false)));
        assert_eq!((commands[8].id.as_str(), commands[9].id.as_str()), ("c9", "c10"));
        assert_eq!(sizes(&commands)[2..4], [6_000_000; 2]);
        assert_eq!(sizes(&commands)[4..], [2_000_000; 8]);
        engine.configure_sessions(settings(1, 16));
        assert_eq!(sizes(&commands)[..4], [0; 4]);
        assert_eq!(sizes(&commands)[4..], [2_000_000; 8]);
        // A small command does not outlive a newer one that went.
        let small = [print_in(engine, &id, 10, false), print_in(engine, &id, 8_388_608, false), print_in(engine, &id, 3_000_000, false)];
        assert_eq!(sizes(&small), [0, 0, 6_000_000]);
    }

    #[test]
    fn a_command_without_its_masked_copy_keeps_its_output() {
        let session = Session(Engine::new());
        let engine = &session.0;
        engine.configure_sessions(settings(1, 16));
        engine.0.1.policy.hold();
        let id = pane(engine);
        let commands: Vec<Arc<Command>> = (0..7).map(|_| print_in(engine, &id, 3_000_000, false)).collect();
        assert_eq!(sizes(&commands), [3_000_000; 7]);
        engine.0.1.policy.release();
        engine.tab(&id, true).unwrap().release_held();
        assert_eq!(sizes(&commands), [0, 0, 0, 0, 0, 6_000_000, 6_000_000]);
        assert_eq!(read(engine, &id, &commands[0], 0, false).unwrap_err().code, "output_evicted");
        assert_eq!(read(engine, &id, &commands[6], 0, false).unwrap()["data"], "a".repeat(65_536));
    }

    #[test]
    fn an_update_keeps_what_the_settings_keep() {
        let session = Session(Engine::new());
        let engine = &session.0;
        engine.configure_sessions(settings(8, 16));
        let id = pane(engine);
        let mut old: Vec<Arc<Command>> = (0..3).map(|_| print_in(engine, &id, 3_000_000, false)).collect();
        engine.configure_sessions(settings(8, 0));
        old.push(print_in(engine, &id, 3_000_000, false));
        assert_eq!(sizes(&old), [0, 6_000_000, 6_000_000, 6_000_000]);
        // A run session's output is not a finished command's.
        let run = json!({"session": "job", "new": true, "cwd": "/", "argv": ["sh", "-c", "head -c 9000000 /dev/zero | tr '\\0' a"]});
        let runs: Vec<Value> = (0..2).map(|_| {
            let run = engine.owner_request("run_start", &run).unwrap();
            let wait = json!({"session": "job", "run": run["run"], "timeout_ms": 30_000});
            assert_eq!(engine.owner_request("run_wait", &wait).unwrap()["done"], true);
            run["run"].clone()
        }).collect();
        engine.hold_runs(false).unwrap();
        let (state, mut fds) = engine.handover_save().unwrap().for_exec();

        let new = Session(Engine::handover_restore(&mut crate::handover::Reader::new(&state), &mut fds).unwrap());
        let restored = new.0.tab(&id, true).unwrap().commands_in_order();
        assert_eq!(sizes(&restored), [0, 6_000_000, 6_000_000, 6_000_000]);
        // Nothing is limited before the settings are read.
        assert_eq!((new.0.0.1.kept.shell(), new.0.0.1.kept.finished()), (KEPT_MOST, usize::MAX));
        assert_eq!(read(&new.0, &id, &restored[0], 0, false).unwrap_err().code, "output_evicted");
        new.0.configure_sessions(settings(8, 16));
        new.0.adopt_handed_runners();
        assert_eq!(sizes(&restored), [0, 0, 6_000_000, 6_000_000]);
        for run in runs {
            let page = new.0.owner_request("run_output", &json!({"session": "job", "run": run, "offset": 0, "limit": 10})).unwrap();
            assert_eq!((&page["start"], &page["total"]), (&json!(611_392), &json!(9_000_000)));
        }
    }
}
