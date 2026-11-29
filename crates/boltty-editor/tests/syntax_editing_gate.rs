//! Gates S7 and S9 (the editor plan, sections 4 and 12): indentation from the syntax tree, and structural selection,
//! driven by keys through the editor's contract (see `editing_gate.rs`). `scripts/editor/gate_syntax.py` runs them.
//!
//! Expected values, fixed before the run:
//!
//! - S7 indent: in Rust, Enter at the end of `fn a() {` gives `fn a() {\n    ` (one level, 4 spaces), and `}` typed
//!   there gives `fn a() {\n}` (outdented to column 0). In Python, Enter at the end of `def a():` gives
//!   `def a():\n    `.
//! - S9 structural selection: in `fn f() {\n    foo(bar(x), y);\n}\n` with the cursor at the `x` (21), Shift+Alt+Right
//!   grows the selection each time to the smallest named node that is larger: `x` (21-22), `(x)` (20-23), `bar(x)`
//!   (17-23), `(bar(x), y)` (16-27), `foo(bar(x), y)` (13-27). Shift+Alt+Left then shrinks it back along the same
//!   path, to `x` again.

use boltty_editor::{Clock, Editor, Language};

fn editor(text: &str, language: Language) -> Editor {
    Editor::from_text(text, language, Clock::manual())
}

#[test]
fn s7_indent() {
    let mut ed = editor("fn a() {", Language::Rust);
    ed.set_selections(&[(8, 8)]);
    assert!(ed.key("enter"));
    assert_eq!(
        ed.text(),
        "fn a() {\n    ",
        "S7: Enter after an opening brace adds one level"
    );
    ed.type_text("}");
    assert_eq!(
        ed.text(),
        "fn a() {\n}",
        "S7: a closing brace alone on its line outdents"
    );

    let mut ed = editor("def a():", Language::Python);
    ed.set_selections(&[(8, 8)]);
    assert!(ed.key("enter"));
    assert_eq!(
        ed.text(),
        "def a():\n    ",
        "S7: Enter after a Python colon adds one level"
    );
}

#[test]
fn s9_structural_selection() {
    let mut ed = editor("fn f() {\n    foo(bar(x), y);\n}\n", Language::Rust);
    ed.set_selections(&[(21, 21)]);
    let path = [(21, 22), (20, 23), (17, 23), (16, 27), (13, 27)];
    for (step, want) in path.iter().enumerate() {
        assert!(ed.key("shift+alt+right"));
        assert_eq!(
            ed.selections(),
            vec![*want],
            "S9: grow step {}",
            step + 1
        );
    }
    for (step, want) in path.iter().rev().skip(1).enumerate() {
        assert!(ed.key("shift+alt+left"));
        assert_eq!(
            ed.selections(),
            vec![*want],
            "S9: shrink step {}",
            step + 1
        );
    }
}
