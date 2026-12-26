// Modified by the Boltty project; see FORK.md in this crate.
//! Saving a whole terminal and reading it back in another process.
//!
//! Boltty's session server hands its terminals to a newer build of itself without ending the programs in them;
//! this is the terminal's part. [`Term::save`] takes every field apart with no `..`, so a field added later does
//! not compile until it is saved or its omission is explained here.
//!
//! Not saved: the selection (the session server never makes one; a window keeps its own), the damage (the
//! restored terminal starts fully damaged, as a new one does), the configuration and the event proxy (both
//! belong to the process that restores and are passed to [`Term::restore`]).

use std::ops::Range;

use super::{
    Config, KEYBOARD_MODE_STACK_MAX_DEPTH, TITLE_STACK_MAX_DEPTH, TabStops, Term, TermDamageState, TermMode,
};
use crate::faults;
use crate::grid::Dimensions;
use crate::grid::snapshot::{
    charset_index_code, restore_charset_index, restore_grid, restore_point, restore_rgb, save_grid,
    save_point, save_rgb,
};
use crate::index::{Column, Line};
use crate::term::color::{COUNT, Colors};
use crate::vi_mode::ViModeCursor;
use crate::vte::ansi::{CursorShape, CursorStyle, KeyboardModes};
use crate::vte::snapshot::{Reader, Result, Writer, error};

fn shape_code(shape: CursorShape) -> u8 {
    match shape {
        CursorShape::Block => 0,
        CursorShape::Underline => 1,
        CursorShape::Beam => 2,
        CursorShape::HollowBlock => 3,
        CursorShape::Hidden => 4,
    }
}

fn restore_shape(r: &mut Reader<'_>) -> Result<CursorShape> {
    Ok(match r.u8()? {
        0 => CursorShape::Block,
        1 => CursorShape::Underline,
        2 => CursorShape::Beam,
        3 => CursorShape::HollowBlock,
        4 => CursorShape::Hidden,
        code => return Err(error(format!("{code} is not a cursor shape"))),
    })
}

fn save_keyboard_modes(w: &mut Writer, stack: &[KeyboardModes]) {
    w.seq(stack.iter(), |w, modes| w.u8(modes.bits()));
}

fn restore_keyboard_modes(r: &mut Reader<'_>) -> Result<Vec<KeyboardModes>> {
    let stack = r.seq(1, |r| {
        let bits = r.u8()?;
        KeyboardModes::from_bits(bits).ok_or_else(|| error(format!("{bits:#x} holds unknown keyboard modes")))
    })?;
    if stack.len() > KEYBOARD_MODE_STACK_MAX_DEPTH {
        return Err(error("the keyboard mode stack is deeper than its limit"));
    }
    Ok(stack)
}

impl<T> Term<T> {
    /// The options the terminal was made with, so a restored terminal can be given the same ones.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Writes the terminal's whole state: both screens with their history and cursors, modes, character sets,
    /// tab stops, scroll region, colours the program changed, cursor style, title and title stack, and the
    /// keyboard mode stacks.
    pub fn save(&self, w: &mut Writer) {
        let Term {
            is_focused,
            vi_mode_cursor,
            selection: _,
            grid,
            inactive_grid,
            active_charset,
            tabs,
            mode,
            scroll_region,
            colors,
            cursor_style,
            event_proxy: _,
            title,
            title_stack,
            keyboard_mode_stack,
            inactive_keyboard_mode_stack,
            damage: _,
            config: _,
        } = self;
        w.bool(*is_focused);
        let ViModeCursor { point } = vi_mode_cursor;
        save_point(w, *point);
        save_grid(w, grid);
        save_grid(w, inactive_grid);
        w.u8(charset_index_code(*active_charset));
        let TabStops { tabs } = tabs;
        w.seq(tabs.iter(), |w, stop| w.bool(*stop));
        w.u32(mode.bits());
        let Range { start: Line(start), end: Line(end) } = scroll_region;
        w.i32(*start);
        w.i32(*end);
        for index in 0..COUNT {
            w.option(colors[index], save_rgb);
        }
        w.option(*cursor_style, |w, CursorStyle { shape, blinking }| {
            w.u8(shape_code(shape));
            w.bool(blinking);
        });
        w.option(title.as_deref(), Writer::str);
        w.seq(title_stack.iter(), |w, title| w.option(title.as_deref(), Writer::str));
        save_keyboard_modes(w, keyboard_mode_stack);
        save_keyboard_modes(w, inactive_keyboard_mode_stack);
    }

    /// Reads what [`Term::save`] wrote into a terminal with the given configuration and event proxy, checking
    /// that every size, position and stack fits, so the restored terminal cannot index out of bounds.
    pub fn restore(r: &mut Reader<'_>, config: Config, event_proxy: T) -> Result<Term<T>> {
        let is_focused = r.bool()?;
        let mut vi_point = restore_point(r)?;
        let grid = restore_grid(r)?;
        let inactive_grid = restore_grid(r)?;
        let (lines, columns) = (grid.screen_lines(), grid.columns());
        if inactive_grid.screen_lines() != lines || inactive_grid.columns() != columns {
            return Err(error("the two screens differ in size"));
        }
        // Builds up to 2.6.5 could leave the vi mode cursor and the scroll region outside the terminal: both are put
        // inside it. The planted `old-limits-refused` refuses such a state, as those builds do.
        let refuse = faults::planted("old-limits-refused");
        let history = grid.history_size() as i64;
        if !refuse {
            let top = i32::try_from(history).map_or(i32::MIN, |history| -history);
            vi_point.line = Line(vi_point.line.0.clamp(top, lines as i32 - 1));
            vi_point.column = vi_point.column.min(Column(columns - 1));
        }
        if vi_point.column >= Column(columns)
            || i64::from(vi_point.line.0) < -history
            || vi_point.line.0 as i64 >= lines as i64
        {
            return Err(error("the keyboard selection cursor lies outside the terminal"));
        }
        let active_charset = restore_charset_index(r)?;
        let tabs = r.seq(1, Reader::bool)?;
        if tabs.len() != columns {
            return Err(error("the tab stops do not match the width"));
        }
        let bits = r.u32()?;
        let mode = TermMode::from_bits(bits).ok_or_else(|| error(format!("{bits:#x} holds unknown modes")))?;
        let (mut start, mut end) = (r.i32()?, r.i32()?);
        if !refuse && (start < 0 || start >= end || end as usize > lines) {
            (start, end) = (0, lines as i32);
        }
        if start < 0 || start >= end || end as usize > lines {
            return Err(error("the scroll region lies outside the screen"));
        }
        let mut colors = Colors::default();
        for index in 0..COUNT {
            colors[index] = r.option(restore_rgb)?;
        }
        let cursor_style = r.option(|r| Ok(CursorStyle { shape: restore_shape(r)?, blinking: r.bool()? }))?;
        let title = r.option(Reader::string)?;
        let title_stack = r.seq(1, |r| r.option(Reader::string))?;
        if title_stack.len() > TITLE_STACK_MAX_DEPTH {
            return Err(error("the title stack is deeper than its limit"));
        }
        let keyboard_mode_stack = restore_keyboard_modes(r)?;
        let inactive_keyboard_mode_stack = restore_keyboard_modes(r)?;

        let mut damage = TermDamageState::new(columns, lines);
        damage.full = true;
        Ok(Term {
            is_focused,
            vi_mode_cursor: ViModeCursor { point: vi_point },
            selection: None,
            grid,
            inactive_grid,
            active_charset,
            tabs: TabStops { tabs },
            mode,
            scroll_region: Line(start)..Line(end),
            colors,
            cursor_style,
            event_proxy,
            title,
            title_stack,
            keyboard_mode_stack,
            inactive_keyboard_mode_stack,
            damage,
            config,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::VoidListener;
    use crate::index::Point;
    use crate::term::test::TermSize;
    use crate::vte::ansi::Processor;

    fn saved<T>(term: &Term<T>) -> Vec<u8> {
        let mut w = Writer::new();
        term.save(&mut w);
        w.into_bytes()
    }

    fn handed_over(term: &Term<VoidListener>) -> Term<VoidListener> {
        let bytes = saved(term);
        let mut r = Reader::new(&bytes);
        let restored = Term::restore(&mut r, term.config.clone(), VoidListener).unwrap();
        r.finish().unwrap();
        restored
    }

    /// Output that sets most of what a terminal keeps: colours of three kinds, attributes, a hyperlink,
    /// zero-width characters, wide characters, a changed palette entry, line drawing, tab stops, a scroll
    /// region, a saved cursor, a title and the title stack, keyboard modes, bracketed paste, application
    /// cursor keys, mouse reporting, and enough lines to scroll into the history.
    fn busy_output() -> Vec<u8> {
        let mut out = Vec::new();
        for n in 0..300 {
            out.extend(format!("\x1b[3{}mline {n} \x1b[38;2;10;20;{}m rgb \x1b[48;5;{}m idx\x1b[0m\r\n", n % 8, n % 256, n % 256).bytes());
        }
        out.extend(
            "\x1b]8;id=a;https://example.com\x1b\\link\x1b]8;;\x1b\\ e\u{301} 漢字 \x1b[4:3;58:2::255:0:0mcurl\x1b[0m\r\n"
                .bytes(),
        );
        out.extend(b"\x1b]4;1;rgb:12/34/56\x1b\\\x1b(0lqk\x1b(B\x1bH\x1b[5;20r\x1b7\x1b[10;10H\x1b]0;first\x07\x1b[22;0t");
        out.extend(b"\x1b]0;second\x07\x1b[>5u\x1b[?2004h\x1b[?1h\x1b[?1000h\x1b[?1006h\x1b[6 q\x1b[3g\x1b[1;8H\x1bH");
        out
    }

    #[test]
    fn restored_terminal_equals_the_saved_one_and_goes_on_alike() {
        let mut term = Term::new(Config::default(), &TermSize::new(80, 24), VoidListener);
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, &busy_output());
        // A resize leaves rows of the old width in the spare part of the ring buffer.
        term.resize(TermSize::new(100, 30));
        processor.advance(&mut term, b"\x1b[?1049hon the alternate screen\x1b[2;3H");

        let mut restored = handed_over(&term);
        assert_eq!(saved(&restored), saved(&term));
        // On the alternate screen the history belongs to the inactive primary grid.
        assert!(restored.inactive_grid.history_size() > 200);
        assert!(restored.mode().contains(TermMode::BRACKETED_PASTE | TermMode::ALT_SCREEN | TermMode::APP_CURSOR));

        // Both go on in step: leaving the alternate screen, scrolling, a resize and a title pop.
        let more = b"\x1b[?1049l\x1b8back\x1b[r\x1b[23;0t\x1b[<u\r\nafter\r\n";
        let mut other: Processor = Processor::new();
        processor.advance(&mut term, more);
        other.advance(&mut restored, more);
        term.resize(TermSize::new(60, 20));
        restored.resize(TermSize::new(60, 20));
        assert_eq!(saved(&restored), saved(&term));
    }

    #[test]
    fn damaged_terminal_state_is_refused() {
        let mut term = Term::new(Config::default(), &TermSize::new(20, 5), VoidListener);
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, b"hello\r\nworld");
        let good = saved(&term);
        // Every shorter input is an error, never a panic.
        for len in 0..good.len() {
            let result = Term::restore(&mut Reader::new(&good[..len]), Config::default(), VoidListener);
            assert!(result.is_err(), "length {len}");
        }
    }

    /// A terminal of 10 lines by 20 columns whose view is scrolled back to the top of its history.
    fn scrolled_back() -> (Term<VoidListener>, Processor) {
        let mut term = Term::new(Config::default(), &TermSize::new(20, 10), VoidListener);
        let mut parser = Processor::new();
        parser.advance(&mut term, &b"line\r\n".repeat(30));
        term.scroll_display(crate::grid::Scroll::Top);
        assert_eq!(term.grid().display_offset(), 21);
        (term, parser)
    }

    #[test]
    fn a_region_below_the_screen_is_ignored() {
        let (mut term, mut parser) = scrolled_back();
        parser.advance(&mut term, b"\x1b[2;8r\x1b[30;40r");
        assert_eq!(term.scroll_region, Line(1)..Line(8));
        handed_over(&term);
    }

    #[test]
    fn scrolling_part_of_the_screen_leaves_the_view() {
        let (mut term, mut parser) = scrolled_back();
        parser.advance(&mut term, b"\x1b[4;10r\x1b[10;1H\r\n\r\n");
        assert_eq!(term.grid().display_offset(), 21);
        handed_over(&term);
    }

    #[test]
    fn the_vi_cursor_stays_inside_when_the_screens_are_swapped() {
        let (mut term, mut parser) = scrolled_back();
        parser.advance(&mut term, &b"more\r\n".repeat(20));
        assert!(term.vi_mode_cursor.point.line < Line(0));
        parser.advance(&mut term, b"\x1b[?1049h");
        assert_eq!(term.vi_mode_cursor.point.line, Line(0));
        handed_over(&term);
    }

    #[test]
    fn a_state_past_its_limits_is_put_inside_them() {
        let (mut term, _) = scrolled_back();
        term.scroll_region = Line(10)..Line(10);
        term.vi_mode_cursor.point = Point::new(Line(-90), Column(50));
        let read = handed_over(&term);
        assert_eq!(read.scroll_region, Line(0)..Line(10));
        assert_eq!(read.vi_mode_cursor.point, Point::new(Line(-21), Column(19)));
    }
}
