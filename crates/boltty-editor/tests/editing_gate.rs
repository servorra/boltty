//! Gates E1 to E10 for the editing core (the editor plan, sections 6 and 12): multiple cursors, column selection, undo
//! grouping, line operations, comments, find, a bad pattern, brackets, CRLF and the clipboard. All on fixed texts;
//! results are compared exactly. `scripts/editor/gate_editing.py` runs each test in a process of its own.
//!
//! The contract these tests set for `boltty-editor` (no gpui in it):
//!
//! - `Clock::manual()` is a clock that moves only by `clock.advance(Duration)`; clones share it. The editor reads the
//!   time from it for undo grouping, so no test sleeps.
//! - `Editor::from_text(text, Language, Clock)` and `Editor::open(path, Clock)` (language from the file name);
//!   `save()`, `text()`, `selections()` and `set_selections(&[(anchor, head)])`, every position in characters, the
//!   selections sorted by position. `key("ctrl+d")` presses a key, written as VS Code's Linux key names in lower case
//!   joined by `+`, and returns whether the editor took it (a key that stays Boltty's returns false and changes
//!   nothing). `type_text("x")` types characters as keys do, one key each. `run("Editor: Delete line")` runs a command
//!   palette action. `clipboard()` is the text a cut or copy put on the clipboard.
//! - `find(&FindQuery)` returns `Ok(FindCount { count, capped })`, `count` at most 10,000 and `capped` when there were
//!   more, or `Err(message)` with the text shown under the field. `replace_all(&FindQuery, replacement)` replaces every
//!   match as one undo step and returns how many it replaced. In a regular expression `$1` takes a group.
//!
//! Expected values, fixed before the run:
//!
//! - E1 Ctrl+D: `foo bar foo baz foo`, the cursor at 1: Ctrl+D selects the word (0-3), again adds 8-11, again adds
//!   16-19. Typing `x` gives `x bar x baz x`; one Ctrl+Z gives the original text and the three selections back.
//! - E2 column: `abc\nabc\nabc`, the cursor at 1 (line 1, column 2): Shift+Alt+Down twice gives cursors at 1, 5 and 9;
//!   Backspace gives `bc\nbc\nbc` with cursors at 0, 3 and 6. On `abcd\na\nabcd` from 3 (line 1, column 4): cursors at
//!   3, at 6 (the short line's end) and at 10 (column 4 again).
//! - E3 undo grouping: `hello world` typed, the clock moved 1.2 s, `!` typed: Ctrl+Z gives `hello world`, then
//!   `hello `, then the empty text.
//! - E4 line operations, each on `a\nb\nc` with the cursor on line 1 unless said: Alt+Down gives `b\na\nc`;
//!   Ctrl+Shift+Alt+Down gives `a\na\nb\nc`; "Editor: Delete line" gives `b\nc`; Ctrl+Shift+K is not the editor's and
//!   changes nothing; Ctrl+X with no selection gives `b\nc` and puts `a\n` on the clipboard; Alt+Up on line 3 gives
//!   `a\nc\nb`.
//! - E5 comments: Ctrl+/ on both lines of the Rust text `    let a = 1;\n  let b = 2;\n` gives
//!   `  //   let a = 1;\n  // let b = 2;\n` and again the original; Python's `    a = 1\n  b = 2\n` gives
//!   `  #   a = 1\n  # b = 2\n` and again the original.
//! - E6 find, on the corpus's `lines.rs`, each count and the replaced text worked out by the runner with Python's `re`
//!   on the same file (its JSON in `BOLTTY_EDITOR_E6`): the regular expression `fn [a-z_]+\(` (capped); `ENTRY_ZZ`
//!   with match case off, and on; `entry_bc` whole word, and not; `fn [a-z_]+\(` within a selection of the first
//!   1,100 lines; and replace all of `fn (entry_[a-z]+)\(` by `fn renamed_$1(`, as Python's `re.sub` with `\1`,
//!   undone in one step.
//! - E7 bad pattern: the regular expression `(` gives `Err("unclosed group")`, the `regex` crate's own words; the
//!   editor then still takes typed text.
//! - E8 brackets: `(` typed before a space gives `()` with the cursor between, `)` then steps over it; at the end of
//!   the text `(` gives `()`; before a letter `(` stays alone.
//! - E9 CRLF: in the corpus's `crlf.txt`, Enter at the end of line 1 and a save give the bytes
//!   `one\r\n\r\ntwo\r\nthree\r\n`.
//! - E10 clipboard: in `ab\ncd\nef\n`, Ctrl+C on `a`, `c` and `e` (three selections), then Ctrl+V with cursors at the
//!   three line ends gives `aba\ncdc\nefe\n`; with one cursor at the end it gives `ab\ncd\nef\na\nc\ne`. In
//!   `ab\r\ncd\r\nef\r\n` the one-cursor paste joins the three with `\r\n`.
//! - E10 from elsewhere: `x\ry\r\nz\n` pasted at the start gives `x\ny\nz\n` before `ab\n`, and `x\r\ny\r\nz\r\n` before
//!   `ab\r\n`.

use std::{
    env, fs,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use boltty_editor::{Clock, Editor, FindCount, FindQuery, Language};

fn editor(text: &str, language: Language) -> (Editor, Clock) {
    let clock = Clock::manual();
    (Editor::from_text(text, language, clock.clone()), clock)
}

fn cursors(positions: &[usize]) -> Vec<(usize, usize)> {
    positions.iter().map(|&p| (p, p)).collect()
}

fn corpora() -> PathBuf {
    PathBuf::from(
        env::var_os("BOLTTY_EDITOR_CORPORA")
            .expect("BOLTTY_EDITOR_CORPORA is not set: run scripts/editor/gate_editing.py"),
    )
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = env::temp_dir().join(format!(
            "boltty-edit-gate-{name}-{}-{stamp}",
            std::process::id()
        ));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn e1_ctrl_d() {
    let original = "foo bar foo baz foo";
    let (mut ed, _clock) = editor(original, Language::Plain);
    ed.set_selections(&[(1, 1)]);
    assert!(ed.key("ctrl+d"));
    assert_eq!(
        ed.selections(),
        vec![(0, 3)],
        "E1: the first Ctrl+D selects the word"
    );
    assert!(ed.key("ctrl+d"));
    assert_eq!(
        ed.selections(),
        vec![(0, 3), (8, 11)],
        "E1: the second adds the next match"
    );
    assert!(ed.key("ctrl+d"));
    let three = vec![(0, 3), (8, 11), (16, 19)];
    assert_eq!(ed.selections(), three, "E1: the third adds the last match");
    ed.type_text("x");
    assert_eq!(ed.text(), "x bar x baz x", "E1: typing replaces all three");
    assert!(ed.key("ctrl+z"));
    assert_eq!(
        ed.text(),
        original,
        "E1: one undo step brings back the original"
    );
    assert_eq!(
        ed.selections(),
        three,
        "E1: undo brings back the selections"
    );
}

#[test]
fn e2_column() {
    let (mut ed, _clock) = editor("abc\nabc\nabc", Language::Plain);
    ed.set_selections(&[(1, 1)]);
    assert!(ed.key("shift+alt+down"));
    assert!(ed.key("shift+alt+down"));
    assert_eq!(
        ed.selections(),
        cursors(&[1, 5, 9]),
        "E2: three cursors at column 2"
    );
    assert!(ed.key("backspace"));
    assert_eq!(
        ed.text(),
        "bc\nbc\nbc",
        "E2: Backspace removes column 1 of each line"
    );
    assert_eq!(
        ed.selections(),
        cursors(&[0, 3, 6]),
        "E2: the cursors after Backspace"
    );

    let (mut ed, _clock) = editor("abcd\na\nabcd", Language::Plain);
    ed.set_selections(&[(3, 3)]);
    assert!(ed.key("shift+alt+down"));
    assert!(ed.key("shift+alt+down"));
    assert_eq!(
        ed.selections(),
        cursors(&[3, 6, 10]),
        "E2: a short middle line keeps its cursor, at its end"
    );
}

#[test]
fn e3_undo_grouping() {
    let (mut ed, clock) = editor("", Language::Plain);
    ed.type_text("hello world");
    clock.advance(Duration::from_millis(1200));
    ed.type_text("!");
    assert_eq!(ed.text(), "hello world!");
    assert!(ed.key("ctrl+z"));
    assert_eq!(
        ed.text(),
        "hello world",
        "E3: the first undo takes the `!` typed after the pause"
    );
    assert!(ed.key("ctrl+z"));
    assert_eq!(ed.text(), "hello ", "E3: the second takes the word `world`");
    assert!(ed.key("ctrl+z"));
    assert_eq!(ed.text(), "", "E3: the third takes `hello `");
}

#[test]
fn e4_line_operations() {
    let fresh = |at: usize| {
        let (mut ed, clock) = editor("a\nb\nc", Language::Plain);
        ed.set_selections(&[(at, at)]);
        (ed, clock)
    };
    let (mut ed, _c) = fresh(0);
    assert!(ed.key("alt+down"));
    assert_eq!(ed.text(), "b\na\nc", "E4: Alt+Down moves line 1 down");

    let (mut ed, _c) = fresh(0);
    assert!(ed.key("ctrl+shift+alt+down"));
    assert_eq!(
        ed.text(),
        "a\na\nb\nc",
        "E4: Ctrl+Shift+Alt+Down copies line 1 down"
    );

    let (mut ed, _c) = fresh(0);
    ed.run("Editor: Delete line").unwrap();
    assert_eq!(ed.text(), "b\nc", "E4: the palette's Delete line");

    let (mut ed, _c) = fresh(0);
    assert!(
        !ed.key("ctrl+shift+k"),
        "E4: Ctrl+Shift+K stays Ask, not the editor's"
    );
    assert_eq!(
        ed.text(),
        "a\nb\nc",
        "E4: Ctrl+Shift+K changes nothing in the editor"
    );

    let (mut ed, _c) = fresh(0);
    assert!(ed.key("ctrl+x"));
    assert_eq!(
        ed.text(),
        "b\nc",
        "E4: Ctrl+X with no selection cuts the line"
    );
    assert_eq!(ed.clipboard(), "a\n", "E4: the cut line with its newline");

    let (mut ed, _c) = fresh(4);
    assert!(ed.key("alt+up"));
    assert_eq!(
        ed.text(),
        "a\nc\nb",
        "E4: Alt+Up moves the last line up, its text kept"
    );
}

#[test]
fn e5_comments() {
    for (language, original, commented) in [
        (
            Language::Rust,
            "    let a = 1;\n  let b = 2;\n",
            "  //   let a = 1;\n  // let b = 2;\n",
        ),
        (
            Language::Python,
            "    a = 1\n  b = 2\n",
            "  #   a = 1\n  # b = 2\n",
        ),
    ] {
        let (mut ed, _clock) = editor(original, language);
        let end = original.chars().count() - 1;
        ed.set_selections(&[(0, end)]);
        assert!(ed.key("ctrl+/"));
        assert_eq!(
            ed.text(),
            commented,
            "E5: the comment goes at the smaller indent"
        );
        assert!(ed.key("ctrl+/"));
        assert_eq!(ed.text(), original, "E5: again takes it out exactly");
    }
}

/// The runner's expected values for E6, from Python's `re` on the same file: `key=value` lines.
struct Expected(std::collections::HashMap<String, String>);

impl Expected {
    fn load() -> Self {
        let path = env::var_os("BOLTTY_EDITOR_E6")
            .expect("BOLTTY_EDITOR_E6 is not set: run scripts/editor/gate_editing.py");
        let text = fs::read_to_string(path).unwrap();
        Self(
            text.lines()
                .filter_map(|line| line.split_once('='))
                .map(|(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        )
    }

    fn get(&self, key: &str) -> &str {
        self.0
            .get(key)
            .unwrap_or_else(|| panic!("E6: no {key} in the runner's values"))
    }

    fn count(&self, key: &str) -> FindCount {
        let n: usize = self.get(key).parse().unwrap();
        FindCount {
            count: n.min(10_000),
            capped: n > 10_000,
        }
    }
}

#[test]
fn e6_find() {
    let expected = Expected::load();
    let text = fs::read_to_string(corpora().join("lines.rs")).unwrap();
    let (mut ed, _clock) = editor(&text, Language::Rust);
    let query = |pattern: &str, regex: bool, match_case: bool, whole_word: bool| FindQuery {
        pattern: pattern.to_owned(),
        regex,
        match_case,
        whole_word,
        in_selection: false,
    };
    let cases = [
        ("regex", query(r"fn [a-z_]+\(", true, true, false)),
        ("case_off", query("ENTRY_ZZ", false, false, false)),
        ("case_on", query("ENTRY_ZZ", false, true, false)),
        ("word_on", query("entry_bc", false, true, true)),
        ("word_off", query("entry_bc", false, true, false)),
    ];
    for (name, q) in &cases {
        assert_eq!(
            ed.find(q),
            Ok(expected.count(name)),
            "E6: {name} ({q:?}) against Python's re"
        );
    }
    let end: usize = expected.get("selection_end").parse().unwrap();
    ed.set_selections(&[(0, end)]);
    let within = FindQuery {
        in_selection: true,
        ..query(r"fn [a-z_]+\(", true, true, false)
    };
    assert_eq!(
        ed.find(&within),
        Ok(expected.count("in_selection")),
        "E6: in the selection of the first 1,100 lines"
    );

    ed.set_selections(&[(0, 0)]);
    let renamed = query(r"fn (entry_[a-z]+)\(", true, true, false);
    let replaced = ed.replace_all(&renamed, "fn renamed_$1(").unwrap();
    assert_eq!(
        replaced.to_string(),
        expected.get("replaced"),
        "E6: replace all counts Python's re.sub"
    );
    let want = fs::read_to_string(expected.get("replaced_file")).unwrap();
    assert!(
        ed.text() == want,
        "E6: replace all with $1 gives Python's re.sub text"
    );
    assert!(ed.key("ctrl+z"));
    assert!(ed.text() == text, "E6: replace all is one undo step");
}

#[test]
fn e7_bad_pattern() {
    let (mut ed, _clock) = editor("abc", Language::Plain);
    let bad = FindQuery {
        pattern: "(".to_owned(),
        regex: true,
        match_case: true,
        whole_word: false,
        in_selection: false,
    };
    assert_eq!(
        ed.find(&bad),
        Err("unclosed group".to_owned()),
        "E7: the regex crate's words"
    );
    ed.set_selections(&[(3, 3)]);
    ed.type_text("d");
    assert_eq!(ed.text(), "abcd", "E7: the editor still takes keys");
}

#[test]
fn e8_brackets() {
    let (mut ed, _clock) = editor(" x", Language::Plain);
    ed.set_selections(&[(0, 0)]);
    ed.type_text("(");
    assert_eq!(ed.text(), "() x", "E8: before a space the pair is typed");
    assert_eq!(
        ed.selections(),
        cursors(&[1]),
        "E8: the cursor between the pair"
    );
    ed.type_text(")");
    assert_eq!(ed.text(), "() x", "E8: the closing bracket steps over");
    assert_eq!(
        ed.selections(),
        cursors(&[2]),
        "E8: the cursor after the pair"
    );

    let (mut ed, _clock) = editor("", Language::Plain);
    ed.type_text("(");
    assert_eq!(
        ed.text(),
        "()",
        "E8: at the end of the text the pair is typed"
    );

    let (mut ed, _clock) = editor("x", Language::Plain);
    ed.set_selections(&[(0, 0)]);
    ed.type_text("(");
    assert_eq!(
        ed.text(),
        "(x",
        "E8: before a letter the bracket stays alone"
    );
}

#[test]
fn e9_crlf_enter() {
    let scratch = Scratch::new("e9");
    let path = scratch.0.join("crlf.txt");
    fs::copy(corpora().join("crlf.txt"), &path).unwrap();
    let mut ed = Editor::open(&path, Clock::manual()).unwrap();
    ed.set_selections(&[(3, 3)]);
    assert!(ed.key("enter"));
    ed.save().unwrap();
    assert_eq!(
        fs::read(&path).unwrap(),
        b"one\r\n\r\ntwo\r\nthree\r\n",
        "E9: Enter in a CRLF file inserts CRLF"
    );
}

#[test]
fn e10_clipboard() {
    let (mut ed, _clock) = editor("ab\ncd\nef\n", Language::Plain);
    ed.set_selections(&[(0, 1), (3, 4), (6, 7)]);
    assert!(ed.key("ctrl+c"));
    ed.set_selections(&cursors(&[2, 5, 8]));
    assert!(ed.key("ctrl+v"));
    assert_eq!(
        ed.text(),
        "aba\ncdc\nefe\n",
        "E10: three pieces, one per cursor"
    );

    let (mut ed, _clock) = editor("ab\ncd\nef\n", Language::Plain);
    ed.set_selections(&[(0, 1), (3, 4), (6, 7)]);
    assert!(ed.key("ctrl+c"));
    ed.set_selections(&cursors(&[9]));
    assert!(ed.key("ctrl+v"));
    assert_eq!(
        ed.text(),
        "ab\ncd\nef\na\nc\ne",
        "E10: one cursor gets the three joined"
    );

    let (mut ed, _clock) = editor("ab\r\ncd\r\nef\r\n", Language::Plain);
    ed.set_selections(&[(0, 1), (4, 5), (8, 9)]);
    assert!(ed.key("ctrl+c"));
    ed.set_selections(&cursors(&[12]));
    assert!(ed.key("ctrl+v"));
    assert_eq!(
        ed.text(),
        "ab\r\ncd\r\nef\r\na\r\nc\r\ne",
        "E10: joined by the file's own newline"
    );

    for (text, wanted) in [("ab\n", "x\ny\nz\nab\n"), ("ab\r\n", "x\r\ny\r\nz\r\nab\r\n")] {
        let (mut ed, _clock) = editor(text, Language::Plain);
        ed.set_clipboard("x\ry\r\nz\n");
        assert!(ed.key("ctrl+v"));
        assert_eq!(ed.text(), wanted, "E10: pasted line ends become the file's own");
    }
}
