//! Saving one terminal (the grid, its escape parser and the shell-integration observer) for a server update; see
//! `crate::handover`.
//!
//! Not carried: clipboard requests waiting for the window (their reply formatters are closures; the program asks
//! again), the focus tracker (the engine sets it on the restored terminal, as on a new one) and the reply channel
//! (a new one is made; replies are drained to the program before every save).

use super::{Block, ClipboardState, KeyScan, Listener, Observer, Size, Terminal};
use crate::handover::{
    Reader, Result, Writer, error, restore_ago_opt, restore_string_opt, save_ago_opt, save_string_opt,
};
use crate::kitty::Kitty;
use boltty_vt::{Term, grid::Dimensions, vte::{self, ansi}};
use std::sync::atomic::Ordering;

/// Blocks a saved terminal may hold, and their output: the observer keeps 1024 blocks.
const MAX_BLOCKS: usize = 4096;

fn save_block(w: &mut Writer, block: &Block) {
    let Block {
        block_id,
        command_id,
        command,
        command_masked,
        prompt_line,
        command_line,
        end_line,
        output,
        complete,
        exit_code,
        duration_ms,
        focused_tab_at_completion,
        truncated,
        started_unix_ms,
        reported_cwd,
        origin,
    } = block;
    w.str(block_id);
    w.str(command_id);
    save_string_opt(w, command.as_deref());
    w.bool(*command_masked);
    for line in [prompt_line, command_line, end_line] {
        w.option(*line, Writer::u64);
    }
    w.str(output);
    w.bool(*complete);
    w.option(*exit_code, Writer::i32);
    w.option(*duration_ms, Writer::u64);
    save_string_opt(w, focused_tab_at_completion.as_deref());
    w.bool(*truncated);
    w.i64(*started_unix_ms);
    save_string_opt(w, reported_cwd.as_deref());
    w.option(origin.as_ref(), |w, (cwd, actor)| {
        save_string_opt(w, cwd.as_deref());
        w.str(actor);
    });
}

fn restore_block(r: &mut Reader<'_>) -> Result<Block> {
    Ok(Block {
        block_id: r.string()?,
        command_id: r.string()?,
        command: restore_string_opt(r)?,
        command_masked: r.bool()?,
        prompt_line: r.option(Reader::u64)?,
        command_line: r.option(Reader::u64)?,
        end_line: r.option(Reader::u64)?,
        output: r.string()?,
        complete: r.bool()?,
        exit_code: r.option(Reader::i32)?,
        duration_ms: r.option(Reader::u64)?,
        focused_tab_at_completion: restore_string_opt(r)?,
        truncated: r.bool()?,
        started_unix_ms: r.i64()?,
        reported_cwd: restore_string_opt(r)?,
        origin: r.option(|r| Ok((restore_string_opt(r)?, r.string()?)))?,
    })
}

fn restore_blocks(r: &mut Reader<'_>) -> Result<Vec<Block>> {
    let blocks = r.seq(32, restore_block)?;
    if blocks.len() > MAX_BLOCKS {
        return Err(error("too many command blocks"));
    }
    Ok(blocks)
}

fn ctrl_r_code(said: Option<&'static str>) -> u8 {
    match said {
        None => 0,
        Some("default") => 1,
        Some(_) => 2,
    }
}

fn ctrl_r_from(code: u8) -> Result<Option<&'static str>> {
    match code {
        0 => Ok(None),
        1 => Ok(Some("default")),
        2 => Ok(Some("bound")),
        _ => Err(error(format!("{code} is not a Ctrl+R answer"))),
    }
}

impl Observer {
    fn save(&self, w: &mut Writer) {
        let Observer {
            cwd,
            blocks,
            active,
            started,
            focus: _,
            next,
            evicted,
            command_id,
            cr,
            after_command,
            prompt_waiting,
            notices,
            // Taken with the output that brought them.
            reports: _,
            prompt_redraws,
            prompt_ctrl_r,
            prompt_number,
            counted_number,
            prompted,
            prompt_seq,
            nested,
            nest_closed,
            nest_line,
            integrated,
            marker,
            prompt_start,
            command_start,
            command_starts,
            // Lasts for one paste; a key is not pasted across an update.
            in_key: _,
            hide_output: _,
            kitty,
            at,
            cursor,
            viewport,
            responses: _,
            history,
            sealed,
        } = self;
        save_string_opt(w, cwd.as_deref());
        w.seq(blocks.iter(), save_block);
        w.option(active.as_ref(), save_block);
        save_ago_opt(w, *started);
        w.u64(*next);
        w.u64(*evicted);
        w.str(command_id);
        w.bool(*cr);
        w.bool(*after_command);
        w.bool(*prompt_waiting);
        w.seq(notices.iter(), |w, (title, body)| {
            w.str(title);
            w.str(body);
        });
        w.bool(*prompt_redraws);
        w.u8(ctrl_r_code(*prompt_ctrl_r));
        w.option(prompt_number.as_deref(), Writer::bytes);
        w.option(counted_number.as_deref(), Writer::bytes);
        w.bool(*prompted);
        w.u64(*prompt_seq);
        w.seq(nested.iter(), |w, (block_id, started)| {
            w.str(block_id);
            save_ago_opt(w, *started);
        });
        w.bool(*nest_closed);
        w.bool(*nest_line);
        w.bool(*integrated);
        w.option(*marker, Writer::u8);
        w.option(*prompt_start, Writer::u64);
        w.option(*command_start, |w, (line, column)| {
            w.u64(line);
            w.usize(column);
        });
        w.seq(command_starts.iter(), |w, program| w.str(program));
        kitty.save(w);
        crate::kitty::handover::save_at(w, at);
        w.usize(cursor.0);
        w.usize(cursor.1);
        w.usize(viewport.0);
        w.usize(viewport.1);
        w.bool(*history);
        w.seq(sealed.iter(), save_block);
    }

    /// Reads what [`Observer::save`] wrote into `self`, a new terminal's observer whose reply channel stays.
    fn restore_into(&mut self, r: &mut Reader<'_>) -> Result<()> {
        self.cwd = restore_string_opt(r)?;
        self.blocks = restore_blocks(r)?.into();
        self.active = r.option(restore_block)?;
        self.started = restore_ago_opt(r)?;
        self.next = r.u64()?;
        self.evicted = r.u64()?;
        self.command_id = r.string()?;
        self.cr = r.bool()?;
        self.after_command = r.bool()?;
        self.prompt_waiting = r.bool()?;
        self.notices = r.seq(16, |r| Ok((r.string()?, r.string()?)))?;
        self.prompt_redraws = r.bool()?;
        self.prompt_ctrl_r = ctrl_r_from(r.u8()?)?;
        self.prompt_number = r.option(|r| r.bytes().map(<[u8]>::to_vec))?;
        self.counted_number = r.option(|r| r.bytes().map(<[u8]>::to_vec))?;
        self.prompted = r.bool()?;
        self.prompt_seq = r.u64()?;
        self.nested = r.seq(9, |r| Ok((r.string()?, restore_ago_opt(r)?)))?;
        if self.nested.len() > 8 {
            return Err(error("too many nested shells"));
        }
        self.nest_closed = r.bool()?;
        self.nest_line = r.bool()?;
        self.integrated = r.bool()?;
        self.marker = r.option(Reader::u8)?;
        self.prompt_start = r.option(Reader::u64)?;
        self.command_start = r.option(|r| Ok((r.u64()?, r.usize()?)))?;
        self.command_starts = r.seq(8, Reader::string)?.into();
        self.kitty = Kitty::restore(r)?;
        self.at = crate::kitty::handover::restore_at(r)?;
        self.cursor = (r.usize()?, r.usize()?);
        self.viewport = (r.usize()?, r.usize()?);
        self.history = r.bool()?;
        self.sealed = restore_blocks(r)?;
        Ok(())
    }
}

impl KeyScan {
    fn save(&self, w: &mut Writer) {
        let KeyScan { size, revision, scanned, open, carry, line_start } = self;
        w.usize(size.0);
        w.usize(size.1);
        w.u64(*revision);
        w.u64(*scanned);
        w.option(*open, Writer::u64);
        w.str(carry);
        w.u64(*line_start);
    }

    fn restore(r: &mut Reader<'_>) -> Result<KeyScan> {
        Ok(KeyScan {
            size: (r.usize()?, r.usize()?),
            revision: r.u64()?,
            scanned: r.u64()?,
            open: r.option(Reader::u64)?,
            carry: r.string()?,
            line_start: r.u64()?,
        })
    }
}

impl Terminal {
    /// The planted fault `handover-drop-parser`: the restored terminal forgets a sequence cut off by the update.
    pub(crate) fn drop_parsers(&mut self) {
        self.processor = ansi::Processor::new();
    }

    /// Writes the whole terminal. Replies the program is owed are drained first by every feed, so none is lost.
    pub(crate) fn save(&self, w: &mut Writer) {
        let Terminal {
            term,
            processor,
            second_parse: _,
            observer,
            size,
            generation,
            responses: _,
            clipboard,
            bells,
            bells_answered,
            notices_sent,
            title,
            key_scan,
            history_lines,
            // A count for one notice; the next build starts at none.
            sealed_dropped: _,
            // The next build gives a synchronized update still open its whole limit again.
            held_since: _,
            // The windows connect anew to the next build and are told its generation at once.
            untold: _,
        } = self;
        let Size(rows, cols) = size;
        w.usize(*rows);
        w.usize(*cols);
        // The history limit the terminal was opened with: an open terminal keeps its own, whatever the setting is now.
        w.usize(*history_lines);
        term.save(w);
        processor.save(w);
        observer.save(w);
        w.u64(*generation);
        let clipboard = clipboard.lock().unwrap();
        // Copies not yet fetched and the clients' cursors are dropped with the connections they belong to.
        let ClipboardState { command, next, queue: _, pending: _, writes: _, seen: _ } = &*clipboard;
        w.str(command);
        w.u64(*next);
        w.u64(bells.load(Ordering::Acquire));
        w.u64(*bells_answered);
        w.u64(*notices_sent);
        save_string_opt(w, title.lock().unwrap().as_deref());
        key_scan.save(w);
    }

    /// Reads what [`Terminal::save`] wrote. The terminal is first made as a new one of the saved size, so its
    /// channels and shared counters are wired exactly as `Terminal::new` wires them, and then given the saved
    /// state. A state written before version 3 also holds the observer's own parser, which the observer no longer
    /// has (it watches the grid's parse, which went through the same bytes): it is read and dropped.
    pub(crate) fn restore(r: &mut Reader<'_>, version: u32) -> Result<Terminal> {
        let rows = r.usize_max(1000, "the row count")?;
        let cols = r.usize_max(1000, "the column count")?;
        if rows == 0 || cols == 0 {
            return Err(error("a terminal has no rows or no columns"));
        }
        let history_lines = r.usize_max(crate::SCROLLBACK_CAP, "the history limit")?;
        let mut terminal = Terminal::with_history(rows, cols, history_lines);
        let responses = terminal.observer.responses.clone().ok_or_else(|| error("a new terminal has no reply channel"))?;
        let listener = Listener(responses, terminal.clipboard.clone(), terminal.bells.clone(), terminal.title.clone());
        let config = terminal.term.config().clone();
        terminal.term = Term::restore(r, config, listener)?;
        if terminal.term.screen_lines() != rows || terminal.term.columns() != cols {
            return Err(error("a terminal's screen does not match its size"));
        }
        // The planted `extended-keys-handover-drop`: the restored terminal forgets the keys its program asked for.
        if crate::faults::planted("extended-keys-handover-drop") {
            use ansi::Handler;
            terminal.term.pop_keyboard_modes(u16::MAX);
            terminal.term.set_modify_other_keys(ansi::ModifyOtherKeys::Reset);
        }
        terminal.processor = ansi::Processor::restore(r)?;
        terminal.held_since = terminal.holds_output().then(std::time::Instant::now);
        if version < 3 {
            vte::Parser::restore(r)?;
        }
        terminal.observer.restore_into(r)?;
        terminal.generation = r.u64()?;
        {
            let mut clipboard = terminal.clipboard.lock().unwrap();
            clipboard.command = r.string()?;
            clipboard.next = r.u64()?;
        }
        terminal.bells.store(r.u64()?, Ordering::Release);
        terminal.bells_answered = r.u64()?;
        terminal.notices_sent = r.u64()?;
        *terminal.title.lock().unwrap() = restore_string_opt(r)?;
        terminal.key_scan = KeyScan::restore(r)?;
        Ok(terminal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A save with every instant written as "now", for comparing two terminals byte for byte.
    fn saved(terminal: &Terminal) -> Vec<u8> {
        crate::handover::FROZEN.with(|frozen| frozen.set(true));
        let mut w = Writer::new();
        terminal.save(&mut w);
        crate::handover::FROZEN.with(|frozen| frozen.set(false));
        w.into_bytes()
    }

    fn handed_over(terminal: &Terminal) -> Terminal {
        let mut w = Writer::new();
        terminal.save(&mut w);
        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        let restored = Terminal::restore(&mut r, crate::handover::VERSION).unwrap();
        r.finish().unwrap();
        restored
    }

    /// A shell session with Boltty's prompt marks: two finished commands, a third running, a title, a bell, a
    /// notification and a small image.
    fn session() -> Vec<u8> {
        let mut out = Vec::new();
        for (n, code) in [(1, 0), (2, 3)] {
            out.extend(format!("\x1b]133;A;n=7.{n}\x07$ \x1b]133;B\x07echo {n}\r\n\x1b]133;C\x07out {n}\r\n\x1b]133;D;{code}\x07").bytes());
        }
        out.extend(b"\x1b]7;file://host/tmp\x07\x1b]0;my title\x07\x07\x1b]9;done\x07");
        out.extend(b"\x1b_Ga=T,f=24,s=1,v=1,i=5;AAAA\x1b\\");
        out.extend(b"\x1b]133;A;n=7.3\x07$ \x1b]133;B\x07sleep 9\r\n\x1b]133;C\x07partial \x1b[3");
        out
    }

    #[test]
    fn restored_terminal_keeps_screen_blocks_and_parser() {
        let mut terminal = Terminal::new(24, 80);
        terminal.record_history(true);
        terminal.feed("cmd-1", &session());
        // The running command has an age before the save, far above what the save and the feeds take.
        std::thread::sleep(std::time::Duration::from_millis(200));
        let since_save = std::time::Instant::now();
        let mut restored = handed_over(&terminal);
        assert_eq!(saved(&restored), saved(&terminal));
        assert_eq!(serde_json::to_value(restored.snapshot()).unwrap(), serde_json::to_value(terminal.snapshot()).unwrap());
        // Two finished commands and the running one.
        let blocks = restored.blocks().0;
        assert_eq!(blocks.iter().map(|b| (b.complete, b.exit_code)).collect::<Vec<_>>(),
            [(true, Some(0)), (true, Some(3)), (false, None)]);
        assert_eq!(restored.title().as_deref(), Some("my title"));
        assert_eq!(restored.cwd(), terminal.cwd());

        // The escape cut off before the save ends after it: both turn the rest red and close the block alike.
        let rest = b"1mred\x1b[0m\r\n\x1b]133;D;0\x07";
        terminal.feed("cmd-1", rest);
        restored.feed("cmd-1", rest);
        // The restored command goes on from its real start, not from the save: both durations hold its age, and they
        // differ by no more than the time that passed here since the save, however busy the machine is.
        let passed = since_save.elapsed().as_millis() as u64 + 1;
        let (mut ours, mut theirs) = (restored.blocks().0, terminal.blocks().0);
        let (a, b) = (ours[2].duration_ms.take().unwrap(), theirs[2].duration_ms.take().unwrap());
        assert!(a >= 199 && b >= 200, "{a} {b}");
        assert!(a.abs_diff(b) <= passed, "{a} {b}, {passed} ms passed");
        let json = |blocks: &[Block]| blocks.iter().map(|b| serde_json::to_value(b).unwrap()).collect::<Vec<_>>();
        assert_eq!(json(&ours), json(&theirs));
        assert_eq!(serde_json::to_value(restored.snapshot()).unwrap(), serde_json::to_value(terminal.snapshot()).unwrap());
        let last = restored.blocks().0.pop().unwrap();
        assert_eq!((last.complete, last.exit_code, last.output.as_str()), (true, Some(0), "partial red"));
    }

    #[test]
    fn damaged_terminal_state_is_refused() {
        let mut terminal = Terminal::new(5, 20);
        terminal.feed("cmd-1", b"hello");
        let good = saved(&terminal);
        for len in (0..good.len()).step_by(7) {
            assert!(Terminal::restore(&mut Reader::new(&good[..len]), crate::handover::VERSION).is_err(), "length {len}");
        }
    }
}
