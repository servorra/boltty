//! Gate S2 (the editor plan, sections 4 and 12): every grammar parses its sample in `scripts/editor/samples/` with no
//! error node, and fixed bytes of each sample get the tokens `samples/tokens.txt` lists, all from today's eight.
//!
//! It uses only today's calls (`Language::detect`, `Syntax::open`, `sexp`, `spans`), so it measures today's crate and
//! the one with every grammar alike. Expected values, fixed before the run: each of the 25 files below is detected by
//! its name, its tree holds no `ERROR` or `MISSING` node, and each line of `tokens.txt` holds. Every failure is listed
//! before the test fails, so the output names each language that is short.

use std::{fs, path::Path};

use boltty_syntax::{Language, Syntax, Token};

/// One sample per language of the plan's table, by the file name the editor detects it from.
const SAMPLES: [&str; 25] = [
    "sample.rs",
    "sample.py",
    "sample.js",
    "sample.ts",
    "sample.json",
    "sample.toml",
    "sample.yaml",
    "sample.md",
    "sample.sh",
    "sample.c",
    "sample.go",
    "sample.java",
    "sample.kt",
    "sample.cpp",
    "sample.cs",
    "sample.rb",
    "sample.php",
    "sample.html",
    "sample.css",
    "sample.sql",
    "sample.lua",
    "sample.swift",
    "sample.zig",
    "Dockerfile",
    "Makefile",
];

fn samples() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scripts/editor/samples"
    ))
}

fn token(name: &str) -> Token {
    match name {
        "Keyword" => Token::Keyword,
        "Function" => Token::Function,
        "Type" => Token::Type,
        "String" => Token::String,
        "Number" => Token::Number,
        "Constant" => Token::Constant,
        "Comment" => Token::Comment,
        "Plain" => Token::Plain,
        other => panic!("tokens.txt names no token {other}"),
    }
}

/// The token painted on byte `at`, `Plain` where no span covers it.
fn token_at(spans: &[(std::ops::Range<usize>, Token)], at: usize) -> Token {
    spans
        .iter()
        .find(|(range, _)| range.contains(&at))
        .map_or(Token::Plain, |(_, token)| *token)
}

#[test]
fn s2_every_grammar() {
    let checks = fs::read_to_string(samples().join("tokens.txt")).unwrap();
    let mut failures = Vec::new();
    for name in SAMPLES {
        let path = samples().join(name);
        let text = fs::read_to_string(&path).unwrap();
        let Some(language) = Language::detect(Path::new(name), &text) else {
            failures.push(format!("{name}: no language detected"));
            continue;
        };
        let mut syntax = Syntax::open(language, &text);
        match syntax.sexp() {
            None => failures.push(format!("{name}: not parsed")),
            Some(tree) if tree.contains("ERROR") || tree.contains("MISSING") => {
                failures.push(format!("{name}: the tree has an error node: {tree}"))
            }
            Some(_) => {}
        }
        let spans = syntax.spans(&text, 0..text.len());
        for line in checks
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            let mut fields = line.split('\t');
            let (file, piece, want) = (
                fields.next().unwrap(),
                fields.next().unwrap(),
                fields.next().unwrap(),
            );
            if file != name {
                continue;
            }
            let at = text
                .find(piece)
                .unwrap_or_else(|| panic!("{name} holds no {piece:?}"));
            let got = token_at(&spans, at);
            if got != token(want) {
                failures.push(format!(
                    "{name}: {piece:?} at byte {at}: expected {want}, observed {got:?}"
                ));
            }
        }
    }
    for failure in &failures {
        println!("S2 {failure}");
    }
    assert!(
        failures.is_empty(),
        "S2: {} of the checks failed (listed above)",
        failures.len()
    );
}
