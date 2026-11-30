//! A document's structure from its tree: fold ranges, the outline and the nodes structural selection grows through.

use std::{collections::BTreeSet, ops::Range, sync::OnceLock};

use tree_sitter::{Node, Query, QueryCursor, StreamingIterator, Tree};

use crate::{Language, faults, grammar};

/// The nodes that fold, per language: definitions and the blocks inside them. A language without a query folds by
/// its multi-line named nodes of the kinds in `FOLD_KINDS`.
fn fold_query(lang: Language) -> Option<&'static str> {
    Some(match lang {
        Language::Rust => {
            "[(function_item) (impl_item) (trait_item) (struct_item) (enum_item) (mod_item) (macro_definition)
              (match_expression) (block) (use_declaration)] @fold"
        }
        Language::Python => "[(function_definition) (class_definition) (block)] @fold",
        Language::JavaScript | Language::TypeScript | Language::Tsx => {
            "[(function_declaration) (class_declaration) (statement_block) (object) (array)] @fold"
        }
        Language::Go => "[(function_declaration) (method_declaration) (block) (composite_literal)] @fold",
        Language::C | Language::Cpp => "[(function_definition) (compound_statement)] @fold",
        Language::Java => "[(class_declaration) (method_declaration) (block)] @fold",
        _ => return None,
    })
}

/// Node kinds that fold where a language has no fold query.
const FOLD_KINDS: &[&str] = &[
    "block",
    "body",
    "class",
    "function",
    "object",
    "array",
    "table",
    "declaration",
];

fn compiled(lang: Language) -> Option<&'static Query> {
    static CELLS: [OnceLock<Option<Query>>; 26] = [const { OnceLock::new() }; 26];
    let index = Language::ALL.iter().position(|&l| l == lang).unwrap_or(0);
    CELLS[index]
        .get_or_init(|| {
            let source = fold_query(lang)?;
            Query::new(&grammar(lang).language, source).ok()
        })
        .as_ref()
}

/// The fold ranges, as (first, last) lines from 1: every folding node over two or more lines, each range once.
pub(crate) fn folds(lang: Language, tree: &Tree, text: &str) -> Vec<(usize, usize)> {
    let late = usize::from(faults::on("fold-off-by-one"));
    let mut found = BTreeSet::new();
    let mut add = |node: Node| {
        let (first, last) = (node.start_position().row + 1, node.end_position().row + 1);
        if last > first {
            found.insert((first, last + late));
        }
    };
    if let Some(query) = compiled(lang) {
        let mut cursor = QueryCursor::new();
        let mut matches = cursor.matches(query, tree.root_node(), text.as_bytes());
        while let Some(m) = matches.next() {
            for capture in m.captures() {
                add(capture.node);
            }
        }
    } else {
        walk(tree.root_node(), &mut |node| {
            if node.is_named() && FOLD_KINDS.iter().any(|kind| node.kind().contains(kind)) {
                add(node);
            }
        });
    }
    found.into_iter().collect()
}

fn walk(node: Node, visit: &mut impl FnMut(Node)) {
    visit(node);
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk(child, visit);
    }
}

fn name_of(node: Node, text: &str) -> Option<String> {
    let name = node.child_by_field_name("name")?;
    text.get(name.byte_range()).map(str::to_owned)
}

/// The outline: (name, line from 1) in document order. In Rust a function in an `impl` or `trait` is named
/// `Type::function`; elsewhere a definition by its own name.
pub(crate) fn outline(lang: Language, tree: &Tree, text: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    if lang == Language::Rust {
        rust_outline(tree.root_node(), text, None, &mut out);
    } else {
        walk(tree.root_node(), &mut |node| {
            let kind = node.kind();
            let named = kind.ends_with("_definition")
                || kind.ends_with("_declaration")
                || kind == "function_item"
                || kind == "method";
            if named
                && !kind.starts_with("variable")
                && !kind.starts_with("lexical")
                && let Some(name) = name_of(node, text)
            {
                out.push((name, node.start_position().row + 1));
            }
        });
    }
    out
}

fn rust_outline(node: Node, text: &str, owner: Option<&str>, out: &mut Vec<(String, usize)>) {
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        let line = child.start_position().row + 1;
        match child.kind() {
            "function_item" | "function_signature_item" => {
                if let Some(name) = name_of(child, text) {
                    let name = owner.map_or(name.clone(), |owner| format!("{owner}::{name}"));
                    out.push((name, line));
                }
            }
            "struct_item" | "enum_item" | "union_item" | "type_item" => {
                if let Some(name) = name_of(child, text) {
                    out.push((name, line));
                }
            }
            "trait_item" => {
                if let Some(name) = name_of(child, text) {
                    out.push((name.clone(), line));
                    if let Some(body) = child.child_by_field_name("body") {
                        rust_outline(body, text, Some(&name), out);
                    }
                }
            }
            "impl_item" => {
                if faults::on("outline-drops-impl") {
                    // The planted fault: functions in an impl are left out.
                    continue;
                }
                let owner = child
                    .child_by_field_name("type")
                    .and_then(|ty| text.get(ty.byte_range()))
                    .map(str::to_owned);
                if let (Some(owner), Some(body)) = (owner, child.child_by_field_name("body")) {
                    rust_outline(body, text, Some(&owner), out);
                }
            }
            "mod_item" => {
                if let Some(name) = name_of(child, text) {
                    out.push((name, line));
                    if let Some(body) = child.child_by_field_name("body") {
                        rust_outline(body, text, None, out);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The smallest named node whose bytes hold `range` and are more than it; None when no node is larger.
pub(crate) fn grow(tree: &Tree, range: Range<usize>) -> Option<Range<usize>> {
    let root = tree.root_node();
    let mut node = root.named_descendant_for_byte_range(range.start, range.end)?;
    while node.byte_range() == range
        || node.start_byte() > range.start
        || node.end_byte() < range.end
    {
        node = node.parent()?;
        while !node.is_named() {
            node = node.parent()?;
        }
    }
    Some(node.byte_range())
}
