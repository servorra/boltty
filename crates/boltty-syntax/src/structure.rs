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

/// One symbol of a file: a definition the breadcrumb and Go to symbol show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    /// Its name (an `impl`'s is its type, or `Trait for Type`).
    pub name: String,
    /// The badge: `m` function or method, `s` type, `f` field, `i` a block holding others (impl, trait, module),
    /// `k` constant or static.
    pub kind: char,
    /// The language's word for it, as the breadcrumb shows it before the name (`fn`, `impl`, `def`, ...); may be empty.
    pub keyword: String,
    /// Its first and last line, from 1.
    pub first: usize,
    pub last: usize,
    /// Its bytes in the text.
    pub bytes: Range<usize>,
    /// Where its name is: line from 1, column in characters from 1.
    pub name_line: usize,
    pub name_col: usize,
    /// How many symbols hold it.
    pub depth: usize,
}

impl Symbol {
    /// How the outline menu names it: an impl with its keyword, the others by name.
    pub fn menu_name(&self) -> String {
        if self.keyword == "impl" { format!("impl {}", self.name) } else { self.name.clone() }
    }

    /// How the breadcrumb shows it: the keyword and the name.
    pub fn crumb(&self) -> String {
        if self.keyword.is_empty() { self.name.clone() } else { format!("{} {}", self.keyword, self.name) }
    }
}

/// Whether `node` is a symbol in `lang`: its badge, keyword and the node holding its name.
fn classify<'t>(lang: Language, node: Node<'t>, text: &str) -> Option<(char, &'static str, String, Node<'t>)> {
    let named = |node: Node<'t>| node.child_by_field_name("name").map(|name| (text_of(name, text), name));
    let (kind, keyword, (name, at)) = match (lang, node.kind()) {
        (Language::Rust, "function_item" | "function_signature_item") => ('m', "fn", named(node)?),
        (Language::Rust, "struct_item") => ('s', "struct", named(node)?),
        (Language::Rust, "enum_item") => ('s', "enum", named(node)?),
        (Language::Rust, "union_item") => ('s', "union", named(node)?),
        (Language::Rust, "type_item") => ('s', "type", named(node)?),
        (Language::Rust, "trait_item") => ('i', "trait", named(node)?),
        (Language::Rust, "mod_item") => ('i', "mod", named(node)?),
        (Language::Rust, "const_item") => ('k', "const", named(node)?),
        (Language::Rust, "static_item") => ('k', "static", named(node)?),
        (Language::Rust, "field_declaration") => ('f', "", named(node)?),
        (Language::Rust, "impl_item") => {
            let ty = node.child_by_field_name("type")?;
            let name = match node.child_by_field_name("trait") {
                Some(tr) => format!("{} for {}", text_of(tr, text), text_of(ty, text)),
                None => text_of(ty, text),
            };
            ('i', "impl", (name, ty))
        }
        (Language::Python, "function_definition") => ('m', "def", named(node)?),
        (Language::Python, "class_definition") => ('s', "class", named(node)?),
        (Language::JavaScript | Language::TypeScript | Language::Tsx, "function_declaration") => {
            ('m', "function", named(node)?)
        }
        (Language::JavaScript | Language::TypeScript | Language::Tsx, "method_definition") => ('m', "", named(node)?),
        (Language::JavaScript | Language::TypeScript | Language::Tsx, "class_declaration") => {
            ('s', "class", named(node)?)
        }
        (Language::TypeScript | Language::Tsx, "interface_declaration") => ('s', "interface", named(node)?),
        (Language::Go, "function_declaration" | "method_declaration") => ('m', "func", named(node)?),
        (Language::Go, "type_spec") => ('s', "type", named(node)?),
        (Language::Java, "class_declaration") => ('s', "class", named(node)?),
        (Language::Java, "interface_declaration") => ('s', "interface", named(node)?),
        (Language::Java, "method_declaration") => ('m', "", named(node)?),
        (Language::C | Language::Cpp, "function_definition") => {
            let mut declarator = node.child_by_field_name("declarator")?;
            while let Some(inner) = declarator.child_by_field_name("declarator") {
                declarator = inner;
            }
            ('m', "fn", (text_of(declarator, text), declarator))
        }
        (_, kind) if !matches!(lang, Language::Rust | Language::Python | Language::Go | Language::Java)
            && node.is_named() =>
        {
            if kind.contains("function") || kind == "method" {
                ('m', "fn", named(node)?)
            } else if kind.contains("class") {
                ('s', "class", named(node)?)
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some((kind, keyword, name, at))
}

fn text_of(node: Node, text: &str) -> String {
    text.get(node.byte_range()).unwrap_or_default().to_owned()
}

/// The symbols of a file, in file order (owners before what they hold).
pub(crate) fn symbols(lang: Language, tree: &Tree, text: &str) -> Vec<Symbol> {
    fn visit(lang: Language, node: Node, text: &str, depth: usize, out: &mut Vec<Symbol>) {
        let found = classify(lang, node, text);
        if let Some((kind, keyword, name, at)) = &found {
            let line_start = text[..at.start_byte()].rfind('\n').map_or(0, |i| i + 1);
            out.push(Symbol {
                name: name.clone(),
                kind: *kind,
                keyword: (*keyword).to_owned(),
                first: node.start_position().row + 1,
                last: node.end_position().row + 1,
                bytes: node.byte_range(),
                name_line: at.start_position().row + 1,
                name_col: text[line_start..at.start_byte()].chars().count() + 1,
                depth,
            });
        }
        let inner = depth + usize::from(found.is_some());
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            visit(lang, child, text, inner, out);
        }
    }
    let mut out = Vec::new();
    visit(lang, tree.root_node(), text, 0, &mut out);
    out
}

#[cfg(test)]
mod symbol_tests {
    use crate::{Language, Syntax};

    /// The editor gates' proj/src/lib.rs (scripts/editor/editor_fixture.py).
    const LIB_RS: &str = "//! The library the editor gates open.\npub fn alpha_one() -> u8 {\n    let one = 1;\n    one\n}\n\npub fn alpha_two() -> u8 {\n    2\n}\npub struct Beta; impl Beta {\n    pub fn new() -> Self {\n        let beta = Beta;\n        beta\n    }\n}\n";

    #[test]
    fn the_libraries_symbols() {
        let syntax = Syntax::open(Language::Rust, LIB_RS);
        let rows: Vec<(char, String, usize, usize)> = syntax
            .symbols(LIB_RS)
            .iter()
            .map(|s| (s.kind, s.menu_name(), s.first, s.depth))
            .collect();
        assert_eq!(rows, vec![
            ('m', "alpha_one".to_owned(), 2, 0),
            ('m', "alpha_two".to_owned(), 7, 0),
            ('s', "Beta".to_owned(), 10, 0),
            ('i', "impl Beta".to_owned(), 10, 0),
            ('m', "new".to_owned(), 11, 1),
        ]);
        let new = &syntax.symbols(LIB_RS)[4];
        assert_eq!((new.crumb(), new.name_line, new.name_col), ("fn new".to_owned(), 11, 12));
    }
}
