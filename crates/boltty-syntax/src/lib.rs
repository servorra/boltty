//! Syntax colours and structure for editor panes, from tree-sitter grammars.
//!
//! A [`Syntax`] owns one parse tree for one document. Text changes are replayed as [`TextEdit`]s so the tree is
//! re-parsed incrementally, and [`Syntax::spans`] queries only the byte range on screen. Colouring is a pure function
//! of the text: an edited document colours exactly like a fresh parse of the same bytes. The tree also gives the
//! document's folds, its outline and the nodes structural selection grows through.
//!
//! [`ParseWorker`] does the same parsing on a thread of its own, from the buffer's rope, so typing never waits for
//! a parse: a newer change cancels a parse that is still running.
//!
//! Files over [`MAX_BYTES`] stay plain, and so does any line longer than [`LONG_LINE`] bytes, whose highlighting
//! would cost more than the view is worth (as VS Code's `editor.maxTokenizationLineLength`).

mod faults;
mod structure;
mod worker;

use boltty_edit::TextEdit;
use std::{ops::Range, path::Path, sync::OnceLock};
use tree_sitter::{
    InputEdit, Parser, Point, Query, QueryCursor, StreamingIterator, TextProvider, Tree,
};

pub use worker::ParseWorker;

/// Files larger than this stay plain text (editor-plan.md, Y73 A).
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Lines longer than this, in bytes, are drawn plain.
pub const LONG_LINE: usize = 20_000;
/// The editor bar's words for a file shown plain for its size.
pub const PLAIN_REASON: &str = "Colours are off for files over 8 MiB";

pub use structure::Symbol;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    Tsx,
    JavaScript,
    Go,
    C,
    Bash,
    Json,
    Toml,
    Yaml,
    Markdown,
    Java,
    Kotlin,
    Cpp,
    CSharp,
    Ruby,
    Php,
    Html,
    Css,
    Sql,
    Lua,
    Swift,
    Zig,
    Dockerfile,
    Makefile,
}

impl Language {
    pub const ALL: [Language; 26] = [
        Language::Rust,
        Language::Python,
        Language::TypeScript,
        Language::Tsx,
        Language::JavaScript,
        Language::Go,
        Language::C,
        Language::Bash,
        Language::Json,
        Language::Toml,
        Language::Yaml,
        Language::Markdown,
        Language::Java,
        Language::Kotlin,
        Language::Cpp,
        Language::CSharp,
        Language::Ruby,
        Language::Php,
        Language::Html,
        Language::Css,
        Language::Sql,
        Language::Lua,
        Language::Swift,
        Language::Zig,
        Language::Dockerfile,
        Language::Makefile,
    ];

    /// The language of a file from its name, else from a `#!` first line.
    pub fn detect(path: &Path, text: &str) -> Option<Self> {
        let found = Self::detect_any(path, text);
        if found == Some(Self::Kotlin) && faults::on("grammar-missing-kotlin") {
            // The planted fault: Kotlin falls back to plain text.
            return None;
        }
        found
    }

    fn detect_any(path: &Path, text: &str) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        if let Some(lang) = Self::from_name(name) {
            return Some(lang);
        }
        let first = text.lines().next()?.strip_prefix("#!")?;
        let mut words = first.split_whitespace();
        let program = words.next()?;
        let program = if program.ends_with("/env") {
            words.find(|w| !w.starts_with('-'))?
        } else {
            program
        };
        match program.rsplit('/').next()? {
            "bash" | "sh" | "zsh" | "dash" => Some(Self::Bash),
            p if p.starts_with("python") => Some(Self::Python),
            "node" | "deno" | "bun" => Some(Self::JavaScript),
            "ruby" => Some(Self::Ruby),
            "php" => Some(Self::Php),
            "lua" => Some(Self::Lua),
            _ => None,
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            ".bashrc" | ".bash_profile" | ".profile" | ".bash_aliases" | ".bash_logout" => {
                return Some(Self::Bash);
            }
            "Cargo.lock" => return Some(Self::Toml),
            "Dockerfile" | "Containerfile" => return Some(Self::Dockerfile),
            "Makefile" | "makefile" | "GNUmakefile" => return Some(Self::Makefile),
            _ => {}
        }
        let (_, ext) = name.rsplit_once('.')?;
        Some(match ext.to_ascii_lowercase().as_str() {
            "rs" => Self::Rust,
            "py" | "pyi" => Self::Python,
            "ts" | "mts" | "cts" => Self::TypeScript,
            "tsx" => Self::Tsx,
            "js" | "mjs" | "cjs" | "jsx" => Self::JavaScript,
            "go" => Self::Go,
            "c" | "h" => Self::C,
            "sh" | "bash" => Self::Bash,
            "json" => Self::Json,
            "toml" => Self::Toml,
            "yaml" | "yml" => Self::Yaml,
            "md" | "markdown" => Self::Markdown,
            "java" => Self::Java,
            "kt" | "kts" => Self::Kotlin,
            "cc" | "cpp" | "cxx" | "c++" | "hh" | "hpp" | "hxx" => Self::Cpp,
            "cs" => Self::CSharp,
            "rb" => Self::Ruby,
            "php" => Self::Php,
            "html" | "htm" => Self::Html,
            "css" => Self::Css,
            "sql" => Self::Sql,
            "lua" => Self::Lua,
            "swift" => Self::Swift,
            "zig" => Self::Zig,
            "dockerfile" | "containerfile" => Self::Dockerfile,
            "mk" => Self::Makefile,
            _ => return None,
        })
    }
}

/// A colour class. The window theme gives each one its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Keyword,
    Function,
    Type,
    String,
    Number,
    Constant,
    Comment,
    Plain,
}

/// What one capture name paints: `None` paints nothing (the capture is ignored).
fn token(name: &str) -> Option<Token> {
    let first = name.split('.').next().unwrap_or(name);
    Some(match name {
        "none" => return None,
        "text.title" => Token::Keyword,
        "text.uri" | "string.special.key" | "property.key" => Token::Function,
        "text.reference" => Token::Type,
        "text.literal" => Token::String,
        "function.macro" | "function.special" => Token::Constant,
        _ => match first {
            "comment" => Token::Comment,
            "keyword" | "conditional" | "repeat" | "include" | "exception" | "storageclass" => {
                Token::Keyword
            }
            "function" | "method" => Token::Function,
            "type" | "constructor" => Token::Type,
            "string" | "escape" => Token::String,
            "number" | "float" => Token::Number,
            "constant" | "boolean" | "attribute" | "embedded" => Token::Constant,
            _ => Token::Plain,
        },
    })
}

// Boltty's own patterns, appended after the upstream queries. Among colours on one
// node the later pattern wins, so these decide where the approved design differs.
const RUST_EXTRA: &str = r#"
((identifier) @constant (#match? @constant "^[A-Z][A-Z0-9_]+$"))
(self) @keyword
(boolean_literal) @keyword
(integer_literal) @number
(float_literal) @number
(attribute_item) @whole.constant
(inner_attribute_item) @whole.constant
(token_tree (identifier) @function . (token_tree))
"#;
const JSON_EXTRA: &str = "(pair key: (string) @property.key)";
const TOML_EXTRA: &str = r#"
(pair (bare_key) @property.key)
(pair (quoted_key) @property.key)
(pair (dotted_key (bare_key) @property.key))
"#;
const YAML_EXTRA: &str = r#"
(block_mapping_pair key: (flow_node (plain_scalar (string_scalar) @property.key)))
(block_mapping_pair key: (flow_node [(double_quote_scalar) (single_quote_scalar)] @property.key))
"#;

pub(crate) struct Grammar {
    pub(crate) language: tree_sitter::Language,
    query: Query,
    /// Per capture index: the token it paints and whether it covers everything inside it.
    paints: Vec<Option<(Token, bool)>>,
}

impl Grammar {
    fn new(language: tree_sitter::Language, sources: &[&str]) -> Self {
        let source = sources.join("\n");
        let query =
            Query::new(&language, &source).unwrap_or_else(|e| panic!("highlight query: {e}"));
        let paints = query
            .capture_names()
            .iter()
            .map(|name| match name.strip_prefix("whole.") {
                Some(rest) => token(rest).map(|t| (t, true)),
                None => token(name).map(|t| (t, false)),
            })
            .collect();
        Self {
            language,
            query,
            paints,
        }
    }
}

pub(crate) fn grammar(lang: Language) -> &'static Grammar {
    static CELLS: [OnceLock<Grammar>; 26] = [const { OnceLock::new() }; 26];
    let index = Language::ALL.iter().position(|&l| l == lang).unwrap_or(0);
    CELLS[index].get_or_init(|| {
        let js = tree_sitter_javascript::HIGHLIGHT_QUERY;
        let jsx = tree_sitter_javascript::JSX_HIGHLIGHT_QUERY;
        let ts = tree_sitter_typescript::HIGHLIGHTS_QUERY;
        match lang {
            Language::Rust => Grammar::new(
                tree_sitter_rust::LANGUAGE.into(),
                &[tree_sitter_rust::HIGHLIGHTS_QUERY, RUST_EXTRA],
            ),
            Language::Python => Grammar::new(
                tree_sitter_python::LANGUAGE.into(),
                &[tree_sitter_python::HIGHLIGHTS_QUERY],
            ),
            Language::TypeScript => Grammar::new(
                tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
                &[js, ts],
            ),
            Language::Tsx => {
                Grammar::new(tree_sitter_typescript::LANGUAGE_TSX.into(), &[js, jsx, ts])
            }
            Language::JavaScript => {
                Grammar::new(tree_sitter_javascript::LANGUAGE.into(), &[js, jsx])
            }
            Language::Go => Grammar::new(
                tree_sitter_go::LANGUAGE.into(),
                &[tree_sitter_go::HIGHLIGHTS_QUERY],
            ),
            Language::C => Grammar::new(
                tree_sitter_c::LANGUAGE.into(),
                &[tree_sitter_c::HIGHLIGHT_QUERY],
            ),
            Language::Bash => Grammar::new(
                tree_sitter_bash::LANGUAGE.into(),
                &[tree_sitter_bash::HIGHLIGHT_QUERY],
            ),
            Language::Json => Grammar::new(
                tree_sitter_json::LANGUAGE.into(),
                &[tree_sitter_json::HIGHLIGHTS_QUERY, JSON_EXTRA],
            ),
            Language::Toml => Grammar::new(
                tree_sitter_toml_ng::LANGUAGE.into(),
                &[tree_sitter_toml_ng::HIGHLIGHTS_QUERY, TOML_EXTRA],
            ),
            Language::Yaml => Grammar::new(
                tree_sitter_yaml::LANGUAGE.into(),
                &[tree_sitter_yaml::HIGHLIGHTS_QUERY, YAML_EXTRA],
            ),
            Language::Markdown => Grammar::new(
                tree_sitter_md::LANGUAGE.into(),
                &[tree_sitter_md::HIGHLIGHT_QUERY_BLOCK],
            ),
            Language::Java => Grammar::new(
                tree_sitter_java::LANGUAGE.into(),
                &[tree_sitter_java::HIGHLIGHTS_QUERY],
            ),
            Language::Kotlin => Grammar::new(
                tree_sitter_kotlin_sg::LANGUAGE.into(),
                &[tree_sitter_kotlin_sg::HIGHLIGHTS_QUERY],
            ),
            // C++'s query adds to C's, as its own README says to use it.
            Language::Cpp => Grammar::new(
                tree_sitter_cpp::LANGUAGE.into(),
                &[
                    tree_sitter_c::HIGHLIGHT_QUERY,
                    tree_sitter_cpp::HIGHLIGHT_QUERY,
                ],
            ),
            Language::CSharp => Grammar::new(
                tree_sitter_c_sharp::LANGUAGE.into(),
                &[tree_sitter_c_sharp::HIGHLIGHTS_QUERY],
            ),
            Language::Ruby => Grammar::new(
                tree_sitter_ruby::LANGUAGE.into(),
                &[tree_sitter_ruby::HIGHLIGHTS_QUERY],
            ),
            Language::Php => Grammar::new(
                tree_sitter_php::LANGUAGE_PHP.into(),
                &[tree_sitter_php::HIGHLIGHTS_QUERY],
            ),
            Language::Html => Grammar::new(
                tree_sitter_html::LANGUAGE.into(),
                &[tree_sitter_html::HIGHLIGHTS_QUERY],
            ),
            Language::Css => Grammar::new(
                tree_sitter_css::LANGUAGE.into(),
                &[tree_sitter_css::HIGHLIGHTS_QUERY],
            ),
            Language::Sql => Grammar::new(
                tree_sitter_sequel::LANGUAGE.into(),
                &[tree_sitter_sequel::HIGHLIGHTS_QUERY],
            ),
            Language::Lua => Grammar::new(
                tree_sitter_lua::LANGUAGE.into(),
                &[tree_sitter_lua::HIGHLIGHTS_QUERY],
            ),
            Language::Swift => Grammar::new(
                tree_sitter_swift::LANGUAGE.into(),
                &[tree_sitter_swift::HIGHLIGHTS_QUERY],
            ),
            Language::Zig => Grammar::new(
                tree_sitter_zig::LANGUAGE.into(),
                &[tree_sitter_zig::HIGHLIGHTS_QUERY],
            ),
            Language::Dockerfile => Grammar::new(
                tree_sitter_containerfile::LANGUAGE.into(),
                &[tree_sitter_containerfile::HIGHLIGHTS_QUERY],
            ),
            Language::Makefile => Grammar::new(
                tree_sitter_make::LANGUAGE.into(),
                &[tree_sitter_make::HIGHLIGHTS_QUERY],
            ),
        }
    })
}

/// Markdown's inline grammar, run over the visible `inline` nodes of the block tree.
fn markdown_inline() -> &'static (Grammar, Query) {
    static INLINE: OnceLock<(Grammar, Query)> = OnceLock::new();
    INLINE.get_or_init(|| {
        let grammar = Grammar::new(
            tree_sitter_md::INLINE_LANGUAGE.into(),
            &[tree_sitter_md::HIGHLIGHT_QUERY_INLINE],
        );
        let block: tree_sitter::Language = tree_sitter_md::LANGUAGE.into();
        let inlines =
            Query::new(&block, "(inline) @inline").unwrap_or_else(|e| panic!("inline query: {e}"));
        (grammar, inlines)
    })
}

pub(crate) fn point(p: (usize, usize)) -> Point {
    Point {
        row: p.0,
        column: p.1,
    }
}

/// The tree-sitter edit for one buffer change.
pub(crate) fn input_edit(e: &TextEdit) -> InputEdit {
    InputEdit {
        start_byte: e.start,
        old_end_byte: e.old_end,
        new_end_byte: e.new_end,
        start_position: point(e.start_point),
        old_end_position: point(e.old_end_point),
        new_end_position: point(e.new_end_point),
    }
}

fn parse(parser: &mut Parser, text: &str, old: Option<&Tree>) -> Option<Tree> {
    let bytes = text.as_bytes();
    let mut read = |offset: usize, _: Point| bytes.get(offset..).unwrap_or(&[]);
    parser.parse_with_options(&mut read, old, None)
}

/// Whether a file of `len` bytes is too big to colour.
pub(crate) fn too_big(len: usize) -> bool {
    len > MAX_BYTES && !faults::on("limit-off")
}

/// One painted byte range.
pub type Span = (Range<usize>, Token);

/// One document's parse tree.
pub struct Syntax {
    lang: Language,
    parser: Parser,
    tree: Option<Tree>,
    inline: Option<Parser>,
    revision: u64,
    too_big: bool,
}

impl Syntax {
    /// Parse the whole text. Files over [`MAX_BYTES`] stay plain.
    pub fn open(lang: Language, text: &str) -> Self {
        let mut parser = Parser::new();
        let ok = parser.set_language(&grammar(lang).language).is_ok();
        let too_big = too_big(text.len());
        let tree = if ok && !too_big {
            parse(&mut parser, text, None)
        } else {
            None
        };
        Self {
            lang,
            parser,
            tree,
            inline: None,
            revision: 0,
            too_big,
        }
    }

    pub fn language(&self) -> Language {
        self.lang
    }

    /// False when the file is too large to colour.
    pub fn coloured(&self) -> bool {
        self.tree.is_some()
    }

    /// The editor bar's words when the file is shown plain for its size.
    pub fn plain_reason(&self) -> Option<&'static str> {
        self.too_big.then_some(PLAIN_REASON)
    }

    /// Changes whenever the colours may change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Replay the document's edits, oldest first, then re-parse incrementally.
    pub fn edit(&mut self, edits: &[TextEdit], text: &str) {
        if edits.is_empty() {
            return;
        }
        self.revision += 1;
        self.too_big = too_big(text.len());
        if self.too_big {
            self.tree = None;
            return;
        }
        if let Some(tree) = &mut self.tree {
            for e in edits {
                tree.edit(&input_edit(e));
            }
        }
        let old = self.tree.take();
        self.tree = parse(&mut self.parser, text, old.as_ref());
    }

    /// The tree as an S-expression, for comparing an incremental parse with a fresh one.
    pub fn sexp(&self) -> Option<String> {
        self.tree.as_ref().map(|t| t.root_node().to_sexp())
    }

    /// The fold ranges, as (first, last) lines from 1, sorted by first line and then last.
    pub fn folds(&self, text: &str) -> Vec<(usize, usize)> {
        self.tree
            .as_ref()
            .map_or_else(Vec::new, |tree| structure::folds(self.lang, tree, text))
    }

    /// The outline: (name, line from 1) in document order.
    pub fn outline(&self, text: &str) -> Vec<(String, usize)> {
        self.tree
            .as_ref()
            .map_or_else(Vec::new, |tree| structure::outline(self.lang, tree, text))
    }

    /// The symbols for the breadcrumb and Go to symbol: every definition in file order, nested ones after their
    /// owner, with their kind, keyword, lines and the place of their name.
    pub fn symbols(&self, text: &str) -> Vec<Symbol> {
        self.tree
            .as_ref()
            .map_or_else(Vec::new, |tree| structure::symbols(self.lang, tree, text))
    }

    /// The smallest named node larger than `range` (bytes), for structural selection; None at the top.
    pub fn grow(&self, range: Range<usize>) -> Option<Range<usize>> {
        structure::grow(self.tree.as_ref()?, range)
    }

    /// Coloured runs inside `range`, sorted and not overlapping. Bytes not covered are plain, and so is every line
    /// longer than [`LONG_LINE`].
    pub fn spans(&mut self, text: &str, range: Range<usize>) -> Vec<Span> {
        let Some(tree) = &self.tree else {
            return Vec::new();
        };
        let range = range.start.min(text.len())..range.end.min(text.len());
        if range.is_empty() {
            return Vec::new();
        }
        let line_of = |at: usize| {
            let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
            let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
            start..end
        };
        let pieces = short_pieces(range.clone(), line_of);
        let mut layer = Vec::new();
        for piece in &pieces {
            layer.extend(collect(
                grammar(self.lang),
                tree,
                text.as_bytes(),
                piece.clone(),
            ));
        }
        if self.lang == Language::Markdown {
            let (inline_grammar, inlines) = markdown_inline();
            let mut cursor = QueryCursor::new();
            cursor.set_byte_range(range.clone());
            let mut ranges = Vec::new();
            let mut matches = cursor.matches(inlines, tree.root_node(), text.as_bytes());
            while let Some(m) = matches.next() {
                for c in m.captures() {
                    ranges.push(c.node.range());
                }
            }
            ranges.sort_by_key(|r| r.start_byte);
            ranges.dedup_by_key(|r| r.start_byte);
            if !ranges.is_empty() {
                let parser = self.inline.get_or_insert_with(|| {
                    let mut p = Parser::new();
                    let _ = p.set_language(&inline_grammar.language);
                    p
                });
                if parser.set_included_ranges(&ranges).is_ok()
                    && let Some(inline_tree) = parse(parser, text, None)
                {
                    // Inline captures sit inside block ones: they paint after all of them.
                    for piece in &pieces {
                        layer.extend(
                            collect(inline_grammar, &inline_tree, text.as_bytes(), piece.clone())
                                .into_iter()
                                .map(|mut p| {
                                    p.order.0 = 1;
                                    p
                                }),
                        );
                    }
                }
            }
        }
        paint(layer, &pieces, range)
    }
}

/// The parts of `range` that lie on lines no longer than [`LONG_LINE`]; `line_of` gives the line (without its line
/// break) that holds a byte.
pub(crate) fn short_pieces(
    range: Range<usize>,
    line_of: impl Fn(usize) -> Range<usize>,
) -> Vec<Range<usize>> {
    let mut pieces: Vec<Range<usize>> = Vec::new();
    let mut at = range.start;
    while at < range.end {
        let line = line_of(at);
        let next = line.end + 1;
        if line.len() <= LONG_LINE {
            let piece = at.max(line.start)..next.min(range.end);
            match pieces.last_mut() {
                Some(last) if last.end == piece.start => last.end = piece.end,
                _ => pieces.push(piece),
            }
        }
        at = next;
    }
    pieces
}

/// Lays the captures over `range`, later paints winning, and gives the coloured runs inside `pieces`.
pub(crate) fn paint(
    mut layer: Vec<Painted>,
    pieces: &[Range<usize>],
    range: Range<usize>,
) -> Vec<Span> {
    let mut paint: Vec<Option<Token>> = vec![None; range.len()];
    layer.sort_by_key(|p| p.order);
    for p in &layer {
        let a = p.bytes.start.max(range.start) - range.start;
        let b = p.bytes.end.min(range.end).saturating_sub(range.start);
        for slot in paint.get_mut(a..b.max(a)).into_iter().flatten() {
            *slot = Some(p.token);
        }
    }
    let mut out: Vec<Span> = Vec::new();
    for piece in pieces {
        for at in piece.clone() {
            let Some(token) = paint[at - range.start].filter(|t| *t != Token::Plain) else {
                continue;
            };
            match out.last_mut() {
                Some((r, t)) if r.end == at && *t == token => r.end = at + 1,
                _ => out.push((at..at + 1, token)),
            }
        }
    }
    out
}

pub(crate) struct Painted {
    bytes: Range<usize>,
    token: Token,
    /// Painted in ascending order, so the later paint wins: covering captures last,
    /// inner (shorter) nodes after outer ones, a colour after plain on the same node,
    /// and a later pattern after an earlier one.
    /// The first field is the layer: Markdown's inline grammar paints over its block grammar.
    order: (u8, usize, usize, bool, usize),
}

pub(crate) fn collect<I: AsRef<[u8]>>(
    grammar: &Grammar,
    tree: &Tree,
    text: impl TextProvider<I>,
    range: Range<usize>,
) -> Vec<Painted> {
    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(range);
    let mut out = Vec::new();
    let mut matches = cursor.matches(&grammar.query, tree.root_node(), text);
    while let Some(m) = matches.next() {
        for c in m.captures() {
            let Some((token, whole)) = grammar.paints[c.index as usize] else {
                continue;
            };
            let bytes = c.node.byte_range();
            if bytes.is_empty() {
                continue;
            }
            let inner = usize::MAX - bytes.len();
            out.push(Painted {
                order: (
                    0,
                    usize::from(whole),
                    inner,
                    token != Token::Plain,
                    m.pattern_index,
                ),
                bytes,
                token,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_grammar_and_query_loads() {
        for lang in Language::ALL {
            let mut s = Syntax::open(lang, "x");
            assert!(s.coloured(), "{lang:?}");
            let _ = s.spans("x", 0..1);
        }
    }
}
