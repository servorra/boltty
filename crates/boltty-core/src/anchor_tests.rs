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
    assert!(blocks[0].command.as_deref() == Some(format!("export KEY={};", "*".repeat(40)).as_str()), "command must contain only masked text");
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
