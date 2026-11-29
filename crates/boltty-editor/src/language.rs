//! The language of a buffer as the editing core needs it: its comment tokens. Colours and structure come from
//! boltty-syntax.

use std::path::Path;

/// A file's language. `Plain` has no comments.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Plain,
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
    Json,
    Toml,
    Yaml,
    Markdown,
    Bash,
    C,
    Cpp,
    Go,
    Java,
    Kotlin,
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
    /// The language of a file from its name; `Plain` for a name it does not know.
    pub fn from_path(path: &Path) -> Self {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return Self::Plain;
        };
        match name {
            "Makefile" | "makefile" | "GNUmakefile" => return Self::Makefile,
            "Dockerfile" | "Containerfile" => return Self::Dockerfile,
            "Cargo.lock" => return Self::Toml,
            ".bashrc" | ".bash_profile" | ".profile" | ".bash_aliases" | ".bash_logout" => {
                return Self::Bash;
            }
            _ => {}
        }
        let Some((_, extension)) = name.rsplit_once('.') else {
            return Self::Plain;
        };
        match extension.to_ascii_lowercase().as_str() {
            "rs" => Self::Rust,
            "py" | "pyi" => Self::Python,
            "js" | "mjs" | "cjs" | "jsx" => Self::JavaScript,
            "ts" | "mts" | "cts" => Self::TypeScript,
            "tsx" => Self::Tsx,
            "json" => Self::Json,
            "toml" => Self::Toml,
            "yaml" | "yml" => Self::Yaml,
            "md" | "markdown" => Self::Markdown,
            "sh" | "bash" => Self::Bash,
            "c" | "h" => Self::C,
            "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" => Self::Cpp,
            "go" => Self::Go,
            "java" => Self::Java,
            "kt" | "kts" => Self::Kotlin,
            "cs" => Self::CSharp,
            "rb" => Self::Ruby,
            "php" => Self::Php,
            "html" | "htm" => Self::Html,
            "css" => Self::Css,
            "sql" => Self::Sql,
            "lua" => Self::Lua,
            "swift" => Self::Swift,
            "zig" => Self::Zig,
            "mk" => Self::Makefile,
            _ => Self::Plain,
        }
    }

    /// The token that starts a line comment, if the language has one.
    pub fn line_comment(self) -> Option<&'static str> {
        match self {
            Self::Rust
            | Self::JavaScript
            | Self::TypeScript
            | Self::Tsx
            | Self::C
            | Self::Cpp
            | Self::Go
            | Self::Java
            | Self::Kotlin
            | Self::CSharp
            | Self::Php
            | Self::Swift
            | Self::Zig => Some("//"),
            Self::Python
            | Self::Toml
            | Self::Yaml
            | Self::Bash
            | Self::Ruby
            | Self::Dockerfile
            | Self::Makefile => Some("#"),
            Self::Sql | Self::Lua => Some("--"),
            Self::Plain | Self::Json | Self::Markdown | Self::Html | Self::Css => None,
        }
    }

    /// The tokens that open and close a block comment, if the language has them.
    pub fn block_comment(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Rust
            | Self::JavaScript
            | Self::TypeScript
            | Self::Tsx
            | Self::C
            | Self::Cpp
            | Self::Go
            | Self::Java
            | Self::Kotlin
            | Self::CSharp
            | Self::Php
            | Self::Swift
            | Self::Css
            | Self::Sql => Some(("/*", "*/")),
            Self::Html | Self::Markdown => Some(("<!--", "-->")),
            Self::Lua => Some(("--[[", "]]")),
            _ => None,
        }
    }
}
