use super::*;

#[test]
fn masked_command_anchors() {
    let policy = masking::Policy::capture();
    let mask = |lines: &mut [String], wraps: &[bool], cursor| {
        if std::env::var_os("BOLTTY_ANCHOR_FAULT").is_some() { return true; }
        policy.mask_lines(lines, wraps, cursor).is_ok()
    };
    // Generated fixture, never an environment credential. Exact expected output
    // is the assignment with its 40-byte value replaced by 40 stars.
    let secret = format!("ghp_{}", "A".repeat(36));
    policy.add_literal("GENERATED_FIXTURE", &secret).unwrap();
    let mut terminal = Terminal::new(3, 80);
    let input = format!("\x1b]133;A\x07$ \x1b]133;B\x07export KEY={secret};\x1b]133;C\x07\r\nok\x1b]133;D;0\x07");
    terminal.feed_masked("shell", input.as_bytes(), &mask);
    let blocks = terminal.blocks().0;
    // The block holds the command as typed; every read masks it whole.
    let mut read = blocks[0].clone();
    policy.block(&mut read, true).unwrap();
    assert!(read.command.as_deref() == Some(format!("export KEY={};", "*".repeat(40)).as_str()), "command must contain only masked text");
    assert_eq!((blocks[0].prompt_line, blocks[0].command_line, blocks[0].end_line), (Some(0), Some(0), Some(1)));

    let mut wrapped = Terminal::new(3, 16);
    wrapped.feed_masked("shell", b"\x1b]133;A\x07\x1b]133;B\x07echo abcdefghijklmnop\x1b]133;C\x07\r\nok\x1b]133;D;0\x07", &mask);
    let block = &wrapped.blocks().0[0];
    assert_eq!(block.command.as_deref(), Some("echo abcdefghijklmnop"));
    assert_eq!((block.prompt_line, block.command_line, block.end_line), (Some(0), Some(1), Some(2)));
    // Ten scrolls: history grows, absolute anchors do not move.
    wrapped.feed("shell", &b"\r\n".repeat(10));
    assert_eq!(wrapped.blocks().0[0].command_line, Some(1));
    // Beyond the 10,000-line history limit the original lines are gone.
    wrapped.feed("shell", &b"\r\n".repeat(10000));
    assert_eq!(wrapped.blocks().0[0].command_line, None);
    assert!(wrapped.card_metadata()["blocks"].as_array().unwrap().is_empty());

    // Resizing keeps anchors on their logical lines (worked out by hand): at 40 columns
    // the 54-character command line wraps onto two rows, so "ok" and the end move to
    // line 2; widening back to 80 joins them again.
    terminal.resize(3, 40);
    let b = &terminal.blocks().0[0];
    assert_eq!((b.prompt_line, b.command_line, b.end_line), (Some(0), Some(0), Some(2)));
    terminal.resize(3, 80);
    let b = &terminal.blocks().0[0];
    assert_eq!((b.prompt_line, b.command_line, b.end_line), (Some(0), Some(0), Some(1)));
    terminal.feed_masked("shell", b"\r\n\x1b]133;A\x07\x1b]133;B\x07echo ok\x1b]133;C\x07", &mask);
    assert!(terminal.blocks().0.last().unwrap().command_line.is_some());
    let mut plain = Terminal::new(3, 80);
    plain.feed_masked("shell", b"echo ok\r\nok", &mask);
    assert!(plain.blocks().0.is_empty());
    let mut unavailable = Terminal::new(3, 80);
    unavailable.feed("shell", input.as_bytes());
    assert!(unavailable.blocks().0[0].command.is_none());
}

#[test]
fn anchor_eviction_and_duplicate_end() {
    let mut terminal = Terminal::new(3, 80);
    terminal.feed("shell", b"\x1b]133;A\x07\x1b]133;B\x07echo ok\x1b]133;C\x07\r\nok\x1b]133;D;0\x07\r\n\x1b]133;D;0\x07");
    // The second D has no active block, so cannot move the first block's end.
    assert_eq!(terminal.blocks().0[0].end_line, Some(1));
    terminal.feed("shell", &b"\r\n".repeat(10010));
    // Cursor started on absolute line 2. After 10010 line feeds it is 10012;
    // with three visible rows the viewport starts at 10010.
    assert_eq!(terminal.viewport_line(), 10010);
    terminal.feed("shell", b"\x1b]133;B\x07echo next\x1b]133;C\x07");
    assert_eq!(terminal.blocks().0.last().unwrap().command_line, Some(10012));
}


#[test]
fn block_output_starts_after_the_command_line() {
    // What a shell's printf "...C\r\nmenu-block-ok\r\n" reaches the terminal as through the
    // tty's onlcr ("\r\r\n"). Expected by hand: the output is the one line, with no blank
    // line before it (the break ends the typed command's line) and none doubled.
    let mut terminal = Terminal::new(5, 80);
    terminal.feed("shell", b"\x1b]133;A\x07$ \x1b]133;B\x07echo menu-block-ok\x1b]133;C\x07\r\r\nmenu-block-ok\r\r\n\x1b]133;D;0\x07");
    assert_eq!(terminal.blocks().0[0].output, "menu-block-ok");
    // Reset and clear empties the screen; Reset keeps the text and turns mouse reporting off.
    terminal.feed("shell", b"\x1b[?1000;1006hresetword");
    terminal.reset(false);
    assert_eq!(terminal.snapshot().modes & (crate::MODE_MOUSE_REPORT | crate::MODE_MOUSE_SGR), 0);
    assert!(terminal.screen_text().iter().any(|line| line.contains("resetword")));
    terminal.reset(true);
    assert!(!terminal.screen_text().iter().any(|line| line.contains("resetword")));
}

#[test]
fn anchors_survive_the_alternate_screen() {
    // A block on lines 0-1, then a full-screen program (ESC[?1049h ... ESC[?1049l) that writes over its
    // own screen: the normal screen comes back unchanged, so the block keeps lines 0, 0 and 1.
    let mut terminal = Terminal::new(3, 80);
    terminal.feed("shell", b"\x1b]133;A\x07\x1b]133;B\x07echo ok\x1b]133;C\x07\r\nok\x1b]133;D;0\x07\r\n");
    terminal.feed("shell", b"\x1b[?1049h\x1b[2J\x1b[Hfull\r\nscreen\r\n\r\n\r\n\x1b[?1049l");
    let b = &terminal.blocks().0[0];
    assert_eq!((b.prompt_line, b.command_line, b.end_line), (Some(0), Some(0), Some(1)));
}

#[test]
fn a_redrawing_prompt_is_cleared_on_resize() {
    // A 58-character prompt at 80 columns, then 40: reflow puts it on two rows with the cursor on the second.
    // With `redraw=1` the line is emptied with the cursor kept on its row of it (the first, as the prompt fitted on
    // one row), where the shell's own redraw puts one whole prompt; nothing reaches the history. Without it the prompt stays,
    // re-wrapped: alacritty's reflow keeps the cursor on its screen row, so the first 40 columns go to the history.
    let prompt = "p".repeat(58);
    let mut redrawing = Terminal::new(3, 80);
    redrawing.feed("shell", format!("\x1b]133;A;redraw=1\x07{prompt}\x1b]133;B\x07").as_bytes());
    redrawing.resize(3, 40);
    assert!(redrawing.screen_text().iter().all(|row| row.trim().is_empty()));
    assert_eq!(redrawing.snapshot().cursor, Some((0, 0)));
    assert_eq!(redrawing.snapshot().history, 0);
    let mut kept = Terminal::new(3, 80);
    kept.feed("shell", format!("\x1b]133;A\x07{prompt}\x1b]133;B\x07").as_bytes());
    kept.resize(3, 40);
    let rows: Vec<String> = kept.screen_text().iter().map(|row| row.trim_end().to_owned()).collect();
    assert_eq!(rows, ["p".repeat(18), String::new(), String::new()]);
    assert_eq!(kept.snapshot().history, 1);
    // A command running (the C mark came) is not a prompt: its rows are kept too.
    let mut running = Terminal::new(3, 80);
    running.feed("shell", format!("\x1b]133;A;redraw=1\x07{prompt}\x1b]133;B\x07\x1b]133;C\x07").as_bytes());
    running.resize(3, 40);
    assert_eq!(running.screen_text()[0].trim_end(), "p".repeat(18));
}

#[test]
fn a_prompt_inside_a_wrapped_line_keeps_its_command_across_a_resize() {
    // Output with no line break (25 cells at 20 columns: a full row, then 5 cells) and the prompt right after it,
    // as fish leaves it after `printf b2-before`: the prompt and the command's start sit inside a logical line.
    // Widened to 40 columns the line is one row; by hand the command starts at cell 25 + 2 = 27 of row 0, and the
    // typed `pwd` is the block's command. Before anchors inside a line were carried, it was lost (None).
    // `feed` reads no commands (its mask refuses every line); this one lets every line through unmasked.
    let mask = |_: &mut [String], _: &[bool], _| true;
    let mut terminal = Terminal::new(3, 20);
    terminal.feed_masked("shell", format!("{}\x1b]133;A\x07> \x1b]133;B\x07", "x".repeat(25)).as_bytes(), &mask);
    terminal.resize(3, 40);
    terminal.feed_masked("shell", b"pwd\x1b]133;C\x07\r\n/home\r\n\x1b]133;D;0\x07", &mask);
    let blocks = terminal.blocks().0;
    assert_eq!(blocks.last().and_then(|block| block.command.as_deref()), Some("pwd"));
}

#[test]
fn a_prompt_after_padding_keeps_its_column_across_a_resize() {
    // fish after `printf out` at 20 columns: "out", its mark and blanks until the row wraps (21 cells), a carriage
    // return, then the prompt on the wrapped row. Narrowed to 15 columns, by hand: the prompt is a line of its own,
    // so it stays at column 0 with the cursor after it at column 2. Re-wrapped with the output's 20 cells it would
    // start at column 5 (cursor at 7), and the shell would draw its typed text away from it.
    let mut terminal = Terminal::new(4, 20);
    terminal.feed("shell", format!("out%{}\r\x1b]133;A\x07> \x1b]133;B\x07", " ".repeat(17)).as_bytes());
    terminal.resize(4, 15);
    let snapshot = terminal.snapshot();
    let (row, column) = snapshot.cursor.expect("a cursor");
    assert_eq!(column, 2);
    assert_eq!(terminal.screen_text()[row].trim_end(), ">");
}

#[test]
fn readline_redraws_a_two_row_prompt_without_touching_the_output() {
    // An output row, then a 30-character prompt at 20 columns: two rows, the cursor on the second (readline's row
    // 1). Widened to 40, readline redraws as `_rl_redisplay_after_sigwinch` does: CR, clear to the end of the row,
    // one row up (back to its row 0), the prompt. Worked out by hand: the cursor stays on its row of the emptied
    // line, so the move up lands on the prompt's first row and "out" is kept; from the first row it would land on
    // "out" and draw over it.
    let prompt = "p".repeat(30);
    let mut terminal = Terminal::new(5, 20);
    terminal.feed("shell", format!("out\r\n\x1b]133;A;redraw=1\x07{prompt}\x1b]133;B\x07").as_bytes());
    terminal.resize(5, 40);
    terminal.feed("shell", format!("\r\x1b[K\x1b[1A{prompt}").as_bytes());
    let rows: Vec<String> = terminal.screen_text().iter().map(|row| row.trim_end().to_owned()).collect();
    assert_eq!(rows, ["out".to_owned(), prompt, String::new(), String::new(), String::new()]);
}

#[test]
fn programs_send_notifications_with_osc_9_and_777() {
    // Worked out by hand from the formats: OSC 9 is a body with no title, OSC 777 notify a title and a body (a ";"
    // in the body is kept); OSC 9;4 is a progress report, not a notification; control and bidirectional characters
    // are taken out; a payload over 1000 bytes and text that is not UTF-8 are dropped whole.
    let mut terminal = Terminal::new(3, 80);
    terminal.feed("shell", b"\x1b]9;n12-hello\x07\x1b]777;notify;n12-title;n12;body\x1b\\");
    terminal.feed("shell", b"\x1b]9;4;1;50\x07");
    terminal.feed("shell", "\x1b]9;a\u{202e}b\u{2066}c\x07".as_bytes());
    terminal.feed("shell", format!("\x1b]9;{}\x07", "x".repeat(1200)).as_bytes());
    terminal.feed("shell", b"\x1b]9;\xff\xfe\x07");
    let notices = terminal.take_notices();
    let expected = [("", "n12-hello"), ("n12-title", "n12;body"), ("", "abc")];
    let notices: Vec<(&str, &str)> = notices.iter().map(|(t, b)| (t.as_str(), b.as_str())).collect();
    assert_eq!(notices, expected);
    assert_eq!(terminal.attention(), 3);
}

/// A shell started inside a command (marks measured from fish 4.9 in fish, and bash with Boltty's integration): the
/// command that started it stays open while the inner shell's commands are blocks of their own, its card ending on
/// the line the inner shell's first prompt starts, and it finishes with the D that ends it.
#[test]
fn a_nested_shell_keeps_the_command_that_started_it_open() {
    let mask = |_: &mut [String], _: &[bool], _| true;
    let summary = |terminal: &Terminal| -> Vec<(String, bool, Option<i32>, String)> {
        terminal.blocks().0.iter().map(|b| (b.command.clone().unwrap_or_default(), b.complete, b.exit_code, b.output.clone())).collect()
    };
    let owned = |rows: &[(&str, bool, Option<i32>, &str)]| -> Vec<(String, bool, Option<i32>, String)> {
        rows.iter().map(|(c, done, code, out)| (c.to_string(), *done, *code, out.to_string())).collect()
    };
    let prompt = "\x1b]133;A;click_events=1\x07t> \x1b]133;B\x07";
    let mut fish = Terminal::new(10, 80);
    let start = format!("{prompt}fish\x1b]133;C;cmdline_url=fish\x07\r\n{prompt}echo inner\x1b]133;C\x07\r\ninner\r\n\x1b]133;D;0\x07{prompt}");
    fish.feed_masked("shell", start.as_bytes(), &mask);
    assert_eq!(summary(&fish), owned(&[("fish", false, None, ""), ("echo inner", true, Some(0), "inner")]));
    let outer = &fish.blocks().0[0];
    assert_eq!((outer.prompt_line, outer.command_line, outer.end_line), (Some(0), Some(0), Some(1)));
    // fish ends with a D for its own `exit`, then the outer fish's D for `fish`.
    let leave = format!("exit\x1b]133;C\x07\r\n\x1b]133;D;0\x07\x1b]133;D;0\x07{prompt}");
    fish.feed_masked("shell", leave.as_bytes(), &mask);
    assert_eq!(summary(&fish), owned(&[("fish", true, Some(0), ""), ("echo inner", true, Some(0), "inner"), ("exit", true, Some(0), "")]));

    // bash prints C for `exit` and no D: the outer D closes both, with the nested shell's status.
    let mut bash = Terminal::new(10, 80);
    let run = format!("{prompt}bash\x1b]133;C\x07\r\n{prompt}exit 3\x1b]133;C\x07\r\n\x1b]133;D;3\x07{prompt}");
    bash.feed_masked("shell", run.as_bytes(), &mask);
    assert_eq!(summary(&bash), owned(&[("bash", true, Some(3), ""), ("exit 3", true, Some(3), "")]));

    // Ctrl+D at the inner prompt runs no command: the outer D ends `fish`.
    let mut eof = Terminal::new(10, 80);
    let run = format!("{prompt}fish\x1b]133;C\x07\r\n{prompt}\r\n\x1b]133;D;0\x07{prompt}");
    eof.feed_masked("shell", run.as_bytes(), &mask);
    assert_eq!(summary(&eof), owned(&[("fish", true, Some(0), "")]));

    // Without nesting (no inner prompt) nothing changes: one command, one block.
    let mut plain = Terminal::new(10, 80);
    let run = format!("{prompt}echo one\x1b]133;C\x07\r\none\r\n\x1b]133;D;0\x07{prompt}");
    plain.feed_masked("shell", run.as_bytes(), &mask);
    assert_eq!(summary(&plain), owned(&[("echo one", true, Some(0), "one")]));
}

/// With the history full its oldest logical line may have lost its start. Only a command that lies in that line counts as
/// masked for it: the four rows here are all that is kept, and the second command has a line of its own.
#[test]
fn only_a_command_in_the_cut_line_is_starred() {
    let mask = |_: &mut [String], _: &[bool], _| true;
    let last = |terminal: &Terminal| {
        let block = terminal.blocks().0.last().unwrap().clone();
        (block.command.unwrap(), block.command_masked)
    };
    let mut terminal = Terminal::with_history(2, 10, 2);
    let long = format!("echo {}", "a".repeat(30));
    terminal.feed_masked("shell", format!("\x1b]133;A\x07$ \x1b]133;B\x07{long}\x1b]133;C\x07").as_bytes(), &mask);
    assert_eq!(last(&terminal), ("*".repeat(35), true));
    terminal.feed_masked("shell", b"\r\n\x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07make\x1b]133;C\x07", &mask);
    assert_eq!(last(&terminal), ("make".to_owned(), false));
}
