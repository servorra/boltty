"""The small Rust project the editor gates open (`proj/`), as text, shared by make_corpora.py, which writes it, and
fake_lsp_server.py, which answers rename for a file the client has not opened without reading the disk.

Line and column numbers in the comments are 1-based, as the editor shows them; LSP positions are 0-based.

- `src/lib.rs`: three functions whose lines are 2-5 (`alpha_one`), 7-9 (`alpha_two`) and 11-14 (`Beta::new`), and the
  outline `alpha_one`, `alpha_two`, `Beta`, `Beta::new` in that order (struct `Beta` and its `impl` share line 10, so
  the outline lists `Beta` after `alpha_two` and `Beta::new` keeps lines 11-14).
- `src/main.rs`: `bta` at line 2, column 5, the unknown name the fake server's diagnostic marks; eight lines and more,
  so the git gutter's checks can change line 2, add line 5 and delete line 8 against HEAD.
- Two commits: the first with Cargo.toml, lib.rs, keep.txt and a one-line main; the second with main.rs as below.
"""

CARGO_TOML = """[package]
name = "proj"
version = "0.1.0"
edition = "2021"
"""

LIB_RS = """//! The library the editor gates open.
pub fn alpha_one() -> u8 {
    let one = 1;
    one
}

pub fn alpha_two() -> u8 {
    2
}
pub struct Beta; impl Beta {
    pub fn new() -> Self {
        let beta = Beta;
        beta
    }
}
"""

MAIN_RS_FIRST = """fn main() {
    println!("start");
}
"""

MAIN_RS = """fn main() {
    bta;
    let one = proj::alpha_one();
    let two = proj::alpha_two();
    let beta = proj::Beta::new();
    println!("{one} {two}");
    let _ = beta;
    println!("done");
}
"""

KEEP_TXT = "keep\n"
GITIGNORE = "target/\n"

# The two commits: (message, {path: text}), applied in order.
COMMITS = (
    (
        "Start the fixture project",
        {
            "Cargo.toml": CARGO_TOML,
            "src/lib.rs": LIB_RS,
            "src/main.rs": MAIN_RS_FIRST,
            "keep.txt": KEEP_TXT,
            ".gitignore": GITIGNORE,
        },
    ),
    ("Use the library", {"src/main.rs": MAIN_RS}),
)

# The project's files after the last commit.
FILES = {path: text for _, files in COMMITS for path, text in files.items()}
