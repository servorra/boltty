# The editor

Open a file beside the terminal, edit it, and step through an agent's changes or your own uncommitted diff. Nothing is written until you save.

## Opening a file

`Ctrl+Shift+O` opens a field at the top of the window. Type a path and press Enter.

`Ctrl+click` a `path:line` or `path:line:column` in terminal output (`src/main.rs:2:5`, `/tmp/notes.txt:12`, `~/x.py:3`). A plain click selects text. The word may be wrapped in brackets or quotes. The line and column are 1-based. With no column, the caret goes to column 1.

The path is resolved against that pane's folder, as the session server knows it, never against the window's own folder. A relative path in a pane whose folder is unknown is refused, and the status line says `unknown directory`. A path that is not a file is refused too. A file outside the pane's project opens read-only, and the bar says so.

## Keys

These keys work in the editor pane. A key the editor does not take goes on to the window.

| Key | Action |
| --- | --- |
| `Ctrl+S` | Save. With **Format on save**, the language server formats first, up to its timeout, then the file is saved as it is |
| `Ctrl+W` | Close the editor tab |
| `Ctrl+G` | Go to line: digits, typed or pasted, Enter goes, Escape closes |
| `Ctrl+F` | Find |
| `Ctrl+H` | Find and replace |
| `F3` / `Shift+F3` | Next or previous match, when the find field is not empty |
| `Ctrl+Z` | Undo |
| `Ctrl+Shift+Z` or `Ctrl+Y` | Redo |
| `Ctrl+C`, `Ctrl+X`, `Ctrl+V` | Copy, cut, paste. Copy and cut also go to the system clipboard |
| `Ctrl+/` | Toggle the line comment |
| `Ctrl+A` | Select all |
| `Ctrl+L` | Select the lines of the selection |
| Arrows, `Home`, `End`, `Page Up`, `Page Down` | Move. Shift extends the selection. Home goes to the first non-blank on the line |
| `Ctrl+Left` / `Ctrl+Right` | Previous or next word |
| `Ctrl+Home` / `Ctrl+End` | Start or end of the file |
| `Ctrl+]` / `Ctrl+[` | Indent or outdent the lines |
| `Ctrl+Shift+[` / `Ctrl+Shift+]` | Fold or unfold the block at the caret |
| `Ctrl+K Ctrl+0` / `Ctrl+K Ctrl+J` | Fold or unfold every block |
| `Ctrl+Shift+.` | Go to symbol: the outline menu |
| `Shift+Tab` | Outdent |
| `Alt+Up` / `Alt+Down` | Move the current line, or the selected lines |
| `Ctrl+Shift+Alt+Up` / `Ctrl+Shift+Alt+Down` | Copy the line up or down |
| `Ctrl+Enter` | Insert a line below |
| `Ctrl+Up` / `Ctrl+Down` | Scroll without moving the caret |
| Escape | One caret, and close a language-server popup first |

`Ctrl+Alt+Up` and `Ctrl+Alt+Down` are not the editor's. They move focus to the pane above or below.

Typing replaces the selection. Click places the caret. Shift+click extends. Drag selects. The wheel scrolls. With **Smooth scrolling** and **Animations** on, wheel notches and `Page Up` / `Page Down` glide.

## The right-click menu

A right-click in the text opens the editor's menu. Outside the selection the click moves the cursor there first;
inside it, the selection stays. Each item does what its key does:

| Item | Key |
| --- | --- |
| Go to definition | `F12` |
| Rename symbol | `F2` |
| Code actions… | `Ctrl+.` |
| Select all occurrences | `Ctrl+Shift+L` |
| Toggle line comment | `Ctrl+/` |
| Cut | `Ctrl+X` |
| Copy | `Ctrl+C` |
| Paste | `Ctrl+V` |
| Select all | `Ctrl+A` |

The first three come from the file's language server. When it has none, or its server does not offer one of them,
the item is greyed and the menu says why. Esc or a click outside closes the menu and leaves the keyboard in the
editor.

## Several cursors

| Key | Action |
| --- | --- |
| `Ctrl+D` | Add the next match of the selected word as another caret |
| `Ctrl+K` then `Ctrl+D` | Skip that match |
| `Ctrl+Shift+L` | A caret at every match |
| `Alt+Shift+Up` / `Alt+Shift+Down` | Add a caret on the line above or below |
| `Alt+click` | Add a caret where you click |
| `Ctrl+U` | Remove the last extra caret |
| Escape | Back to one caret |
| `Shift+Alt+Right` / `Shift+Alt+Left` | Grow or shrink the selection |

Typing, and one undo, applies at every caret.

## Folding and the outline

A block of code (a function, an `impl`, a class, a loop's body) shows a chevron in the gutter on its first line.
Clicking it, or `Ctrl+Shift+[` on the block, folds it: its first line stays, followed by `⋯` and its closing line,
and the lines in between are hidden. `Ctrl+Shift+]`, or the chevron again, unfolds it. `Ctrl+K Ctrl+0` folds every
block and `Ctrl+K Ctrl+J` unfolds them all. The caret steps over folded lines; going to a hidden line (Go to line, find,
Go to symbol, an edit) opens the folds around it. Copying across a fold copies the hidden lines too. An edit above a
fold moves it; an edit on its first line opens it. Folds last while the tab is open.

The breadcrumb under the tabs shows the file's path and then the symbols around the caret, such as `impl Beta › fn
new`. Clicking one, or `Ctrl+Shift+.`, opens the outline menu: every symbol in the file, nested ones indented, each with
its kind and line. Typing filters it (case ignored), Up and Down choose, Enter goes to the symbol and Escape closes it.

Folding and the outline come from the file's syntax tree: a language without a grammar, and a file over the colours
limit (8 MiB by default), have neither, and `Ctrl+Shift+.` says `No outline for this file`.

## Find

`Ctrl+F` opens find. `Ctrl+H` opens find and replace. Enter and `F3` go to the next match. `Shift+F3` goes to the previous one. Escape closes the find. Replace all is one undo step.

A search counts at most 10,000 matches. The count under the field says when it stopped there.

## Language colours

Tree-sitter colours 26 languages. A file it does not know, and a file over the colour limit, stays plain. Comments use the editor font's italic face.

| Language | Names and extensions |
| --- | --- |
| Rust | `.rs` |
| Python | `.py`, `.pyi` |
| JavaScript | `.js`, `.mjs`, `.cjs`, `.jsx` |
| TypeScript | `.ts`, `.mts`, `.cts` |
| TSX | `.tsx` |
| JSON | `.json` |
| TOML | `.toml`, `Cargo.lock` |
| YAML | `.yaml`, `.yml` |
| Markdown | `.md`, `.markdown` |
| Bash | `.sh`, `.bash`, `.bashrc`, `.bash_profile`, `.profile`, `.bash_aliases`, `.bash_logout` |
| C | `.c`, `.h` |
| C++ | `.cc`, `.cpp`, `.cxx`, `.hh`, `.hpp`, `.hxx` |
| Go | `.go` |
| Java | `.java` |
| Kotlin | `.kt`, `.kts` |
| C# | `.cs` |
| Ruby | `.rb` |
| PHP | `.php` |
| HTML | `.html`, `.htm` |
| CSS | `.css` |
| SQL | `.sql` |
| Lua | `.lua` |
| Swift | `.swift` |
| Zig | `.zig` |
| Dockerfile | `Dockerfile`, `Containerfile` |
| Makefile | `Makefile`, `makefile`, `GNUmakefile`, `.mk` |

Enter after a line that ends in `:` indents one more level in Python and YAML.

## Language servers

You install the language server. Boltty never installs one. A command that is not on `PATH` leaves that language without a server. Settings > Editor > **Language servers** shows one row per language: the command, whether `PATH` finds it, and **Edit** or **Set command**. The page only looks the program up. It never starts a server. **Edit** opens the settings file.

The command is a list of words, never a line a shell would split. An empty `command` turns that language's server off. Boltty refuses `editor_project_servers`: it never takes server commands from a project folder.

A server starts with the first file of its language. One client is shared by every editor pane of that language and project root. A crashed server starts again up to `lsp_restarts` times (default 5, from 0 to 20) within `lsp_restart_minutes` (default 3, from 1 to 30), then stays stopped. A server with no open file stops after `lsp_idle_stop_s` (default 60 seconds, from 5 to 3600).

| Key | What it does |
| --- | --- |
| `Ctrl+Space` | Completions, after `lsp_completion_delay_ms` of typing (default 50, from 0 to 1000) |
| `Ctrl+Shift+Space` | Signature help |
| `Ctrl+K` then `Ctrl+I` | Hover, after `lsp_hover_delay_ms` (default 500, from 100 to 3000) |
| `F12` | Go to definition |
| `Alt+Left` | Back from a definition jump |
| `F2` | Rename. Enter applies. Escape cancels |
| `F8` / `Shift+F8` | Next or previous problem |
| `Ctrl+Shift+M` | Show or hide Problems |
| `Ctrl+.` | Code actions |
| Escape | Close the popup |

A rename that touches other files opens those files as tabs and changes their buffers. Nothing is written until you save each one.

These are Boltty's default commands. A language with no row here has colours only.

| Language | Command | Root markers |
| --- | --- | --- |
| Bash | `bash-language-server start` | |
| C | `clangd` | `compile_commands.json`, `CMakeLists.txt` |
| C++ | `clangd` | `compile_commands.json`, `CMakeLists.txt` |
| C# | `csharp-ls` | `global.json` |
| CSS | `vscode-css-language-server --stdio` | `package.json` |
| Go | `gopls` | `go.mod` |
| HTML | `vscode-html-language-server --stdio` | `package.json` |
| Java | `jdtls` | `pom.xml`, `build.gradle`, `build.gradle.kts` |
| JavaScript | `typescript-language-server --stdio` | `package.json`, `jsconfig.json` |
| Kotlin | `kotlin-lsp --stdio` | `build.gradle.kts`, `settings.gradle.kts` |
| Lua | `lua-language-server` | `.luarc.json` |
| Markdown | `marksman server` | |
| PHP | `intelephense --stdio` | `composer.json` |
| Python | `pyright-langserver --stdio` | `pyproject.toml`, `setup.py`, `requirements.txt` |
| Ruby | `ruby-lsp` | `Gemfile` |
| Rust | `rust-analyzer` | `Cargo.toml` |
| Swift | `sourcekit-lsp` | `Package.swift` |
| TOML | `taplo lsp stdio` | |
| TypeScript | `typescript-language-server --stdio` | `tsconfig.json`, `package.json` |
| YAML | `yaml-language-server --stdio` | |
| Zig | `zls` | `build.zig` |

Each `language_servers` entry may also set `root_markers`, `initialization_options` and `settings`. `settings` is the answer to the server's `workspace/configuration`. Boltty does not read a server's settings from the project.

## Changes and an agent's edits

The tools panel's **Changes** tab lists the shown pane's work tree against the last commit. Each row's status letter and its `+N` and `−N` counts are drawn in the gutter's colours: added (A, U and `+N`) in the theme's green, removed (D and `−N`) in its red, changed (M) in its blue. A click opens the file as a review. `F7` steps to the next changed place. `Shift+F7` steps back. Each band offers **Revert**, which puts that place back in the buffer as one undo step. Enter and Escape on a band only let the band go: they do not revert. These lines are your own work.

When an agent proposes edits, the same walk is a review of those hunks. The first `F7` puts the keyboard on the band it stands at. Later presses step. Enter accepts the hunk. Escape rejects it. Accepting an edit that is not yet on disk puts the new lines in the buffer. Rejecting an edit already on disk puts the old lines back. A stale hunk, one your own edit has touched, can only be rejected, and the buffer stays. Once every hunk of an edit is decided, the window answers the agent.

The review bar over the editor says who proposed what ("Coding agent proposed 2 edits in 2 files"), where you are, and offers **Reject all** and **Accept all**. In a narrow editor the position words give way first: they shrink to their numbers ("1 stale · 1 waiting" becomes "1 · 1", "Edit 1 of 2" becomes "1/2"), with the full words in a tooltip when you rest the pointer on them. Then the sentence ends after the last whole word that fits, with "…". The buttons are never cut.

The editor's tabs share one shape. The active tab is marked by its plate.

Nothing in either review is written until you save.

If a file changes on disk under unsaved edits, the bar says `The file changed on disk.` **Reload** takes the disk copy. **Keep mine** keeps the buffer, and a save is then refused until you reload: `The file changed on disk: Reload to take it, or save again after Reload.` The open files are compared with the disk every 500 ms.

## Files that are not UTF-8

Settings > Editor > **Files that are not UTF-8** (`editor_non_utf8`) is **Open read-only** by default (`read-only`). **Don't open** (`refuse`) leaves the file closed. A read-only buffer cannot be saved.

## Size limits

**Colours up to** (`editor_syntax_limit_mib`) is 8 by default, from 1 to 64. A larger file opens without colours. The bar says `Colours are off for files over 8 MiB` at the default. **Colours on lines up to** (`editor_long_line_bytes`) is 20,000 by default, from 1,000 to 200,000. A longer line is drawn plain.

## Settings

Settings > Editor. A font or size left unset follows the terminal (**Same as terminal**). The editor does not draw programming ligatures.

| Row | Key | Default |
| --- | --- | --- |
| Font | `editor_font_family` | Same as terminal |
| Size | `editor_font_size` | Same as terminal (6 to 72 px if you set one) |
| Soft wrap | `editor_soft_wrap` | Off |
| Line numbers | `editor_line_numbers` | On (`on`, `relative` or `off`) |
| Tab size | `editor_tab_size` | 4 (1 to 16) |
| Indent with | `editor_insert_spaces` | Spaces |
| Detect from the file | `editor_detect_indentation` | On |
| Close brackets and quotes | `editor_auto_close` | On |
| Undo groups typing within | `editor_undo_group_ms` | 1000 (200 to 5000) |
| Format on save | `editor_format_on_save` | On |
| Formatting may take | `editor_format_timeout_ms` | 2000 (500 to 10,000) |
| Trim trailing spaces | `editor_trim_trailing_spaces` | On |
| End with a newline | `editor_final_newline` | On |
| Files that are not UTF-8 | `editor_non_utf8` | Open read-only |
| Colours up to | `editor_syntax_limit_mib` | 8 |
| Colours on lines up to | `editor_long_line_bytes` | 20,000 |
| Restart a crashed server | `lsp_restarts` | 5 |
| Restarts counted within | `lsp_restart_minutes` | 3 |
| Completions after typing | `lsp_completion_delay_ms` | 50 |
| Hover after | `lsp_hover_delay_ms` | 500 |
| Stop an idle server after | `lsp_idle_stop_s` | 60 |

Git marks in the editor are on by default (`editor_git_marks`).

## Getting the editor out of the way

`Ctrl+Shift+W` with an editor pane focused, the x at the right end of the editor's tab bar (tooltip "Hide editor") and
**Hide editor** in the command palette hide the editor pane at once and ask nothing, also with unsaved files. The terminal
beside it takes the room and the keyboard. Nothing is lost: the pane keeps its tabs, their order, the active tab, every
unsaved edit, the cursors and the scroll. It comes back as it was when any file opens beside that terminal (the Files tree,
Open file, a `path:line` in the terminal, a changed file in the Changes tool), from **Show editor** in the palette, and from
a **Show editor** button in the title bar that is drawn only while a hidden editor waits. `Ctrl+W` still closes one tab,
and closing the last tab closes the pane for good. Unsaved files of a hidden editor are asked about when the window or the
last terminal closes.

<!-- sources: crates/boltty-editor/src/language.rs, crates/boltty-editor/src/lib.rs (key, copy_lines, find, replace_all), crates/boltty-state/src/keys.rs (FocusUp, FocusDown), crates/boltty-syntax/src/lib.rs (Language::ALL, MAX_BYTES, LONG_LINE, PLAIN_REASON), crates/boltty-state/src/editor_config.rs, crates/boltty-state/src/path_link.rs, crates/boltty/src/main_window/path_open.rs, crates/boltty/src/main_window/open_file.rs, crates/boltty/src/main_window/editors.rs (Hide editor, Show editor), crates/boltty/src/pane.rs (Ctrl+click), crates/boltty/src/editor_pane.rs, crates/boltty/src/editor_pane/lsp.rs, crates/boltty/src/editor_review.rs, crates/boltty/src/settings/pages/editor.rs, crates/boltty/src/settings/pages/language_servers.rs -->
