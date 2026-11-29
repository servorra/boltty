//! Gate C1 (editor-plan.md sections 8, 12 and 13.1, step C): the editor's config keys and `language_servers`, in
//! JSON and in the XML form, with errors that say how to fix them. `scripts/editor/gate_config.py` runs it and adds
//! the window's part (C2).
//!
//! The contract these tests set for `boltty_state::config`:
//!
//! - `Config.editor: EditorSettings` with the fields, from the keys `editor_<field>`: `font_family: Option<String>`,
//!   `font_size: Option<f32>`, `soft_wrap: bool`, `line_numbers: LineNumbers` (`On`, `Relative`, `Off`; keys
//!   "on", "relative", "off"), `tab_size: u32` (1 to 16), `insert_spaces: bool`, `detect_indentation: bool`,
//!   `auto_close: bool`, `undo_group_ms: u64`, `format_on_save: bool`, `format_timeout_ms: u64`,
//!   `trim_trailing_spaces: bool`, `final_newline: bool`, `non_utf8: NonUtf8Setting` (`ReadOnly`, `Refuse`; keys
//!   "read-only", "refuse"), `syntax_limit_mib: u32`, `long_line_bytes: u32`, `git_marks: bool`.
//! - `Config.lsp: LspSettings` with `restarts: u32`, `restart_minutes: u32`, `completion_delay_ms: u64`,
//!   `hover_delay_ms: u64`, `idle_stop_s: u64`, from the keys `lsp_restarts`, `lsp_restart_minutes`,
//!   `lsp_completion_delay_ms`, `lsp_hover_delay_ms`, `lsp_idle_stop_s`.
//! - `Config.language_servers: BTreeMap<String, LanguageServer>`: Boltty's defaults with the user's entries of
//!   `language_servers` put over them language by language. `LanguageServer { command: Vec<String>, root_markers:
//!   Vec<String>, initialization_options: Option<serde_json::Value>, settings: Option<serde_json::Value> }`. An empty
//!   `command` turns that language's server off (the entry stays, with an empty command).
//!
//! Expected values, fixed before the run (defaults from editor-plan.md 13.1 and section 8):
//!
//! - C1a defaults: `{}` gives tab_size 4, insert_spaces true, detect_indentation true, auto_close true,
//!   undo_group_ms 1000, format_on_save true, format_timeout_ms 2000, trim_trailing_spaces true, final_newline true,
//!   non_utf8 ReadOnly, syntax_limit_mib 8, long_line_bytes 20000, git_marks true, soft_wrap false, line_numbers On,
//!   font_family None, font_size None; lsp restarts 5, restart_minutes 3, completion_delay_ms 50, hover_delay_ms 500,
//!   idle_stop_s 60; language_servers["rust"] command ["rust-analyzer"], root_markers ["Cargo.toml"], and
//!   language_servers["python"] command ["pyright-langserver", "--stdio"].
//! - C1b JSON: a document setting every editor and lsp key to a value other than its default (below, `CHANGED`) and
//!   `language_servers` {"rust": {"command": ["ra-custom", "--x"], "root_markers": ["x.toml"]}, "nim": {"command":
//!   ["nimlangserver"], "root_markers": ["nim.cfg"]}, "python": {"command": []}} gives exactly those values; rust is
//!   replaced, nim added, python's command empty, and go still Boltty's default ["gopls"].
//! - C1c XML: the same values written in the XML form load to the same Config; `config_xml::write` of that document
//!   and loading the result again give the same values once more.
//! - C1d errors, from `Config::from_json`, exact: `"language_servers": {"rust": {"command": "rust-analyzer"}}`
//!   gives `language_servers.rust.command must be a list of strings, for example ["rust-analyzer"]`;
//!   `{"rust": {"cmd": ["x"]}}` gives `language_servers.rust has no key "cmd"; its keys are command, root_markers,
//!   initialization_options, settings`; `"editor_tab_size": 0` gives `editor_tab_size must be between 1 and 16`;
//!   `"editor_non_utf8": "latin1"` gives `editor_non_utf8 must be "read-only" or "refuse"`.

use boltty_state::config::{Config, LineNumbers, NonUtf8Setting};

const CHANGED: &str = r#"{
  "editor_font_family": "DejaVu Sans Mono",
  "editor_font_size": 13.5,
  "editor_soft_wrap": true,
  "editor_line_numbers": "relative",
  "editor_tab_size": 2,
  "editor_insert_spaces": false,
  "editor_detect_indentation": false,
  "editor_auto_close": false,
  "editor_undo_group_ms": 700,
  "editor_format_on_save": false,
  "editor_format_timeout_ms": 4000,
  "editor_trim_trailing_spaces": false,
  "editor_final_newline": false,
  "editor_non_utf8": "refuse",
  "editor_syntax_limit_mib": 16,
  "editor_long_line_bytes": 5000,
  "editor_git_marks": false,
  "lsp_restarts": 2,
  "lsp_restart_minutes": 10,
  "lsp_completion_delay_ms": 120,
  "lsp_hover_delay_ms": 900,
  "lsp_idle_stop_s": 300,
  "language_servers": {
    "rust": {"command": ["ra-custom", "--x"], "root_markers": ["x.toml"]},
    "nim": {"command": ["nimlangserver"], "root_markers": ["nim.cfg"]},
    "python": {"command": []}
  }
}"#;

const CHANGED_XML: &str = r#"<?xml version="1.0"?>
<boltty version="1">
  <editor_font_family>DejaVu Sans Mono</editor_font_family>
  <editor_font_size>13.5</editor_font_size>
  <editor_soft_wrap>true</editor_soft_wrap>
  <editor_line_numbers>relative</editor_line_numbers>
  <editor_tab_size>2</editor_tab_size>
  <editor_insert_spaces>false</editor_insert_spaces>
  <editor_detect_indentation>false</editor_detect_indentation>
  <editor_auto_close>false</editor_auto_close>
  <editor_undo_group_ms>700</editor_undo_group_ms>
  <editor_format_on_save>false</editor_format_on_save>
  <editor_format_timeout_ms>4000</editor_format_timeout_ms>
  <editor_trim_trailing_spaces>false</editor_trim_trailing_spaces>
  <editor_final_newline>false</editor_final_newline>
  <editor_non_utf8>refuse</editor_non_utf8>
  <editor_syntax_limit_mib>16</editor_syntax_limit_mib>
  <editor_long_line_bytes>5000</editor_long_line_bytes>
  <editor_git_marks>false</editor_git_marks>
  <lsp_restarts>2</lsp_restarts>
  <lsp_restart_minutes>10</lsp_restart_minutes>
  <lsp_completion_delay_ms>120</lsp_completion_delay_ms>
  <lsp_hover_delay_ms>900</lsp_hover_delay_ms>
  <lsp_idle_stop_s>300</lsp_idle_stop_s>
  <language_servers>
    <rust><command><arg>ra-custom</arg><arg>--x</arg></command><root_markers><marker>x.toml</marker></root_markers></rust>
    <nim><command><arg>nimlangserver</arg></command><root_markers><marker>nim.cfg</marker></root_markers></nim>
    <python><command></command></python>
  </language_servers>
</boltty>
"#;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn assert_changed(config: &Config, how: &str) {
    let e = &config.editor;
    assert_eq!(e.font_family.as_deref(), Some("DejaVu Sans Mono"), "{how}: font_family");
    assert_eq!(e.font_size, Some(13.5), "{how}: font_size");
    assert!(e.soft_wrap, "{how}: soft_wrap");
    assert_eq!(e.line_numbers, LineNumbers::Relative, "{how}: line_numbers");
    assert_eq!(e.tab_size, 2, "{how}: tab_size");
    assert!(!e.insert_spaces, "{how}: insert_spaces");
    assert!(!e.detect_indentation, "{how}: detect_indentation");
    assert!(!e.auto_close, "{how}: auto_close");
    assert_eq!(e.undo_group_ms, 700, "{how}: undo_group_ms");
    assert!(!e.format_on_save, "{how}: format_on_save");
    assert_eq!(e.format_timeout_ms, 4000, "{how}: format_timeout_ms");
    assert!(!e.trim_trailing_spaces, "{how}: trim_trailing_spaces");
    assert!(!e.final_newline, "{how}: final_newline");
    assert_eq!(e.non_utf8, NonUtf8Setting::Refuse, "{how}: non_utf8");
    assert_eq!(e.syntax_limit_mib, 16, "{how}: syntax_limit_mib");
    assert_eq!(e.long_line_bytes, 5000, "{how}: long_line_bytes");
    assert!(!e.git_marks, "{how}: git_marks");
    let l = &config.lsp;
    assert_eq!(
        (l.restarts, l.restart_minutes, l.completion_delay_ms, l.hover_delay_ms, l.idle_stop_s),
        (2, 10, 120, 900, 300),
        "{how}: lsp"
    );
    let servers = &config.language_servers;
    assert_eq!(servers["rust"].command, strings(&["ra-custom", "--x"]), "{how}: rust command");
    assert_eq!(servers["rust"].root_markers, strings(&["x.toml"]), "{how}: rust root_markers");
    assert_eq!(servers["nim"].command, strings(&["nimlangserver"]), "{how}: nim added");
    assert_eq!(servers["python"].command, Vec::<String>::new(), "{how}: python turned off");
    assert_eq!(servers["go"].command, strings(&["gopls"]), "{how}: go keeps Boltty's default");
}

#[test]
fn c1a_defaults() {
    let config = Config::from_json("{}").unwrap();
    let e = &config.editor;
    assert_eq!(
        (e.tab_size, e.insert_spaces, e.detect_indentation, e.auto_close, e.undo_group_ms),
        (4, true, true, true, 1000),
        "C1a: indentation and typing"
    );
    assert_eq!(
        (e.format_on_save, e.format_timeout_ms, e.trim_trailing_spaces, e.final_newline),
        (true, 2000, true, true),
        "C1a: saving"
    );
    assert_eq!(
        (e.non_utf8, e.syntax_limit_mib, e.long_line_bytes, e.git_marks),
        (NonUtf8Setting::ReadOnly, 8, 20000, true),
        "C1a: files"
    );
    assert_eq!(
        (e.soft_wrap, e.line_numbers, e.font_family.clone(), e.font_size),
        (false, LineNumbers::On, None, None),
        "C1a: text"
    );
    let l = &config.lsp;
    assert_eq!(
        (l.restarts, l.restart_minutes, l.completion_delay_ms, l.hover_delay_ms, l.idle_stop_s),
        (5, 3, 50, 500, 60),
        "C1a: lsp"
    );
    assert_eq!(config.language_servers["rust"].command, strings(&["rust-analyzer"]), "C1a: rust");
    assert_eq!(config.language_servers["rust"].root_markers, strings(&["Cargo.toml"]), "C1a: rust roots");
    assert_eq!(
        config.language_servers["python"].command,
        strings(&["pyright-langserver", "--stdio"]),
        "C1a: python"
    );
}

#[test]
fn c1b_json() {
    let config = Config::from_json(CHANGED).unwrap();
    assert_changed(&config, "C1b JSON");
}

#[test]
fn c1c_xml_round_trip() {
    let (config, document) = boltty_state::config_xml::load(CHANGED_XML).unwrap();
    assert_changed(&config, "C1c XML");
    let written = boltty_state::config_xml::write(&document);
    let (again, _) = boltty_state::config_xml::load(&written).unwrap();
    assert_changed(&again, "C1c XML written and loaded again");
}

#[test]
fn c1d_errors() {
    let cases = [
        (
            r#"{"language_servers": {"rust": {"command": "rust-analyzer"}}}"#,
            r#"language_servers.rust.command must be a list of strings, for example ["rust-analyzer"]"#,
        ),
        (
            r#"{"language_servers": {"rust": {"cmd": ["x"]}}}"#,
            r#"language_servers.rust has no key "cmd"; its keys are command, root_markers, initialization_options, settings"#,
        ),
        (r#"{"editor_tab_size": 0}"#, "editor_tab_size must be between 1 and 16"),
        (
            r#"{"editor_non_utf8": "latin1"}"#,
            r#"editor_non_utf8 must be "read-only" or "refuse""#,
        ),
    ];
    for (document, message) in cases {
        let error = Config::from_json(document).err();
        assert_eq!(error.as_deref(), Some(message), "C1d: {document}");
    }
}
