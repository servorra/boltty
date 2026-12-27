//! An editor pane: files open beside a terminal pane, edited with `boltty_editor::Editor` and drawn here line by
//! line. From the top down, as in the mockup:
//!
//! - the tab strip, 40 high, one tab per open file, with its close button or its unsaved dot;
//! - a notice line when there is one;
//! - the breadcrumb, 24 high;
//! - the code: the 60 px gutter (git bar, line numbers, fold marker), the text, and the 12 px marks column at its
//!   right edge;
//! - the editor bar, 28 high: line and column, indentation, encoding, line endings and the language.
//!
//! Only the lines on screen are laid out. Control characters in a file are drawn as visible symbols, never
//! interpreted. Ctrl+Shift+W, the tab bar's × and the palette hide the pane and keep every tab and unsaved edit;
//! nothing is lost.

use std::{
    cell::Cell as Shared,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use boltty_editor::{Editor, FindQuery, Language};
use boltty_state::field_paste::{LINE, paste};
use boltty_state::themes::{Appearance, Color, Colors, Theme};
use boltty_syntax::{Syntax, Token};
use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    EventEmitter, FocusHandle, FontFeatures, FontStyle, HighlightStyle, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels,
    Point, Render, ScrollDelta, ScrollWheelEvent, Styled, StyledText, UTF16Selection, Window,
    canvas, div, point, px, size,
};
use serde_json::{Value, json};
use unicode_width::UnicodeWidthChar;

use crate::{
    clipboard_text::pasted_by,
    control_look::paint,
    control_record::{ControlRecord, Faults},
    controls::{Control, Kind, Kit},
    grid_element::{TextSettings, colour},
    icons::Icon,
    palette::Palette,
    pane::SharedTrace,
    tokens as t,
};

/// The screen the pane's controls are recorded under: they are the main window's, like a terminal pane's chips.
const SCREEN: &str = "main-window";
/// Control ids: each editor pane takes two from here by its slot (its first tab's close button is the second).
const CONTROL_IDS: u32 = 8000;
const CONTROLS_EACH: u32 = 2;
/// Close buttons of a pane's later tabs: 100 per pane from here.
const MORE_TAB_IDS: u32 = 20_000;
/// The tabs themselves, per slot: 100 ids each.
const TAB_IDS: u32 = 24_000;
const TAB_GROUP: crate::controls::Group = crate::controls::Group::horizontal("editor-tabs");
/// The editor bar's items: 10 per pane from here.
const BAR_ITEM_IDS: u32 = 21_000;
/// The find widget's controls: 20 per pane from here.
const FIND_IDS: u32 = 22_000;
/// The arrow-key group of the find widget's two fields.
const GOTO_IDS: u32 = 23_000;
/// The close question's three buttons, per slot: 10 ids each.
const ASK_IDS: u32 = 25_000;
/// The x that hides the pane, per slot: 10 ids each, past the close question's buttons (which use 3 of theirs).
const HIDE_ID: u32 = ASK_IDS + 5;
const GOTO_GROUP: crate::controls::Group = crate::controls::Group::vertical("editor-goto");
const FIND_GROUP: crate::controls::Group = crate::controls::Group::vertical("editor-find");
/// Matches shaded on screen and marked in the marks column are looked for only in files up to this size.
const FIND_MARKS_LIMIT: usize = 8 * 1024 * 1024;
/// Lines kept between the cursor and the view's top or bottom edge when the view follows it.
const SCROLL_MARGIN: usize = 3;
/// What a folded line shows where its hidden lines are (the mockup's pill).
const FOLD_PILL: &str = "\u{22ef}";
/// Above this size a file's fold ranges and symbols are worked out again at most every [`STRUCTURE_THROTTLE`].
const STRUCTURE_THROTTLE_BYTES: usize = 2 * 1024 * 1024;
const STRUCTURE_THROTTLE: std::time::Duration = std::time::Duration::from_millis(500);
/// Lines the view scrolls per wheel notch, as the terminal's history does.
const WHEEL_LINES: f32 = 3.0;
/// gpui-ce reports one wheel notch on X11 and Wayland as this many lines.
const GPUI_LINES_PER_NOTCH: f32 = 3.0;
/// Columns a tab advances to.
const TAB_SIZE: usize = 4;

/// What an editor pane tells the window.
pub enum EditorEvent {
    /// The pane's last tab closed, so the pane goes.
    Closed,
    /// The x at the right end of the tab strip: the pane hides, keeping every tab and unsaved edit.
    Hide,
    /// Every hunk of an agent's edit under review is decided; `accepted` when all were accepted.
    ReviewDecided { edit: String, accepted: bool },
    /// Settings should open (a language server's "Settings > Editor").
    OpenSettings,
    /// The close question (Save, Don't save, Cancel) was answered, so the window can go on with a close it holds.
    CloseAnswered(CloseAnswer),
    /// A right-click in the text, at this point in the window: the window opens the editor's menu there.
    Menu(Point<Pixels>),
}

/// One item of the editor's right-click menu: its words, the key it stands for (the chord it runs, as the editor's
/// keys write it, and as the menu shows it), whether it can run now and why not, and its section (the separators
/// fall between sections).
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: &'static str,
    pub chord: &'static str,
    pub keys: &'static str,
    pub reason: Option<String>,
    pub section: u8,
}

impl MenuItem {
    pub fn enabled(&self) -> bool {
        self.reason.is_none()
    }
}

/// How the close question for an unsaved file was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseAnswer {
    /// Saved, and the tab closed.
    Saved,
    /// Not saved, and the tab closed.
    Dropped,
    /// Cancel: the file stays open and unsaved.
    Cancelled,
    /// Save failed: the file stays open, and the pane's notice says why.
    Failed,
}

#[path = "editor_git.rs"]
mod git;
mod lsp;
mod outline;
#[path = "editor_review.rs"]
mod review;
pub use lsp::{LspHub, SharedLsp};
pub use review::ReviewHunk;

/// Editor token colours from the window theme (the design's map): keyword ansi 5,
/// function ansi 4, type ansi 3, string ansi 2, number 40% ansi 1 + 60% ansi 3,
/// constant/macro ansi 6, comment 51% of the way from the background to the muted
/// foreground, in italic. Plain text keeps the ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyntaxColors {
    pub keyword: [u8; 3],
    pub function: [u8; 3],
    pub type_: [u8; 3],
    pub string: [u8; 3],
    pub number: [u8; 3],
    pub constant: [u8; 3],
    pub comment: [u8; 3],
    /// Line numbers in the gutter: dim, well behind the code.
    pub gutter: [u8; 3],
    /// Background of the caret's line, across the whole pane: a faint band just off the background.
    pub current_line: [u8; 3],
}
/// The editor's token colours from the window theme (never the terminal's colours): keyword ANSI 5, function 4,
/// type 3, string 2, number 40 % ANSI 1 with 60 % ANSI 3, constant and macro 6. Comments sit 51 % of the way from
/// the background to `muted_foreground`, line numbers 39 % and the caret's line 3.5 % of that way; in a dark theme
/// comments 66.4 % and line numbers 43.4 % (Y70 B).
pub fn syntax_colors(theme: &Theme) -> SyntaxColors {
    let rgb = |color: Color| [color[0], color[1], color[2]];
    let background = rgb(theme.colors.background);
    let muted = rgb(theme.colors.muted_foreground);
    let dark = theme.appearance == Appearance::Dark;
    SyntaxColors {
        keyword: rgb(theme.ansi[5]),
        function: rgb(theme.ansi[4]),
        type_: rgb(theme.ansi[3]),
        string: rgb(theme.ansi[2]),
        number: mix(rgb(theme.ansi[1]), rgb(theme.ansi[3]), t::EDITOR_NUMBER_MIX),
        constant: rgb(theme.ansi[6]),
        comment: mix(
            background,
            muted,
            // The planted fault `comments-old-grey`: dark comments keep the grey of before Y70 B.
            if dark && !crate::control_record::Faults::from_environment().comments_old_grey() {
                t::EDITOR_DARK_COMMENT_MIX
            } else {
                t::EDITOR_COMMENT_MIX
            },
        ),
        gutter: mix_rounded(
            background,
            muted,
            if dark {
                t::EDITOR_DARK_GUTTER_MIX
            } else {
                t::EDITOR_GUTTER_MIX
            },
        ),
        current_line: mix(background, muted, t::EDITOR_CARET_LINE_MIX),
    }
}

/// `from` moved `share` of the way to `to`, each channel rounded half up (today's `mix`).
fn mix(from: [u8; 3], to: [u8; 3], share: f32) -> [u8; 3] {
    std::array::from_fn(|i| {
        let value = f32::from(from[i]) + share * (f32::from(to[i]) - f32::from(from[i]));
        // The value lies between two channel values, so it fits a channel.
        (value + 0.5).floor().clamp(0.0, 255.0) as u8
    })
}

/// The same with Rust's rounding (half away from zero), which today's gutter colour uses.
fn mix_rounded(from: [u8; 3], to: [u8; 3], share: f32) -> [u8; 3] {
    std::array::from_fn(|i| {
        let value = f32::from(from[i]) + share * (f32::from(to[i]) - f32::from(from[i]));
        value.round().clamp(0.0, 255.0) as u8
    })
}

/// A file's path as the pane shows it: under the home folder as `~/…`.
fn shown_path(path: &Path) -> String {
    let home = boltty_core::platform::home_dir();
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// A language as the editor bar names it.
fn language_name(language: Language) -> &'static str {
    match language {
        Language::Plain => "Plain text",
        Language::Rust => "Rust",
        Language::Python => "Python",
        Language::JavaScript => "JavaScript",
        Language::TypeScript => "TypeScript",
        Language::Tsx => "TSX",
        Language::Json => "JSON",
        Language::Toml => "TOML",
        Language::Yaml => "YAML",
        Language::Markdown => "Markdown",
        Language::Bash => "Bash",
        Language::C => "C",
        Language::Cpp => "C++",
        Language::Go => "Go",
        Language::Java => "Java",
        Language::Kotlin => "Kotlin",
        Language::CSharp => "C#",
        Language::Ruby => "Ruby",
        Language::Php => "PHP",
        Language::Html => "HTML",
        Language::Css => "CSS",
        Language::Sql => "SQL",
        Language::Lua => "Lua",
        Language::Swift => "Swift",
        Language::Zig => "Zig",
        Language::Dockerfile => "Dockerfile",
        Language::Makefile => "Makefile",
    }
}

/// A token's name as the record writes it.
fn token_name(token: Token) -> &'static str {
    match token {
        Token::Keyword => "keyword",
        Token::Function => "function",
        Token::Type => "type",
        Token::String => "string",
        Token::Number => "number",
        Token::Constant => "constant",
        Token::Comment => "comment",
        Token::Plain => "plain",
    }
}

/// How one character of a file is drawn: control characters as visible symbols, bidirectional controls by their
/// code point, a tab as spaces to the next stop.
fn shown(c: char, column: usize) -> String {
    match c {
        '\t' => " ".repeat(TAB_SIZE - column % TAB_SIZE),
        '\u{0}'..='\u{1f}' => char::from_u32(0x2400 + c as u32).unwrap_or('?').to_string(),
        '\u{7f}' => "\u{2421}".to_owned(),
        '\u{80}'..='\u{9f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2066}'..='\u{2069}'
        | '\u{200e}'
        | '\u{200f}' => format!("<U+{:04X}>", c as u32),
        c => c.to_string(),
    }
}

/// Text from a file or a program, drawn: control characters as visible symbols.
fn escaped(text: &str) -> String {
    DrawnLine::new(text).text
}

/// `text` with every bidirectional embedding, override and isolate replaced by U+FFFD: a file name must not reorder
/// what is drawn around it.
fn bidi_replaced(text: &str) -> String {
    text.chars()
        .map(|c| {
            if matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}

/// The display columns a drawn string takes.
fn columns_of(text: &str) -> usize {
    text.chars().map(|c| c.width().unwrap_or(0).max(1)).sum()
}

/// A hairline drawn over one edge of its parent (which must be `relative`), so the parent keeps its whole size:
/// a border would shrink the box a landmark measures.
fn edge(side: Edge, width: f32, colour: gpui::Hsla) -> gpui::Div {
    let line = div().absolute().bg(colour);
    match side {
        Edge::Top => line.top_0().left_0().right_0().h(px(width)),
        Edge::Bottom => line.bottom_0().left_0().right_0().h(px(width)),
        Edge::Left => line.top_0().bottom_0().left_0().w(px(width)),
    }
}

#[derive(Clone, Copy)]
enum Edge {
    Top,
    Bottom,
    Left,
}

/// One line as drawn: its text and, for each of its characters (and one past the end), the display column and the
/// byte offset in the drawn text where it starts.
struct DrawnLine {
    text: String,
    columns: Vec<usize>,
    bytes: Vec<usize>,
}

impl DrawnLine {
    fn new(content: &str) -> Self {
        let mut text = String::new();
        let mut columns = Vec::with_capacity(content.len() + 1);
        let mut bytes = Vec::with_capacity(content.len() + 1);
        let mut column = 0;
        for c in content.chars() {
            columns.push(column);
            bytes.push(text.len());
            let piece = shown(c, column);
            column += columns_of(&piece);
            text.push_str(&piece);
        }
        columns.push(column);
        bytes.push(text.len());
        Self {
            text,
            columns,
            bytes,
        }
    }

    /// The line as it is, control characters and all: the planted fault `escapes-raw`.
    fn raw(content: &str) -> Self {
        let count = content.chars().count();
        Self {
            text: content.to_owned(),
            columns: (0..=count).collect(),
            bytes: content
                .char_indices()
                .map(|(at, _)| at)
                .chain(std::iter::once(content.len()))
                .collect(),
        }
    }

    /// The display column of character `index` of the line (its end past the last).
    fn column(&self, index: usize) -> usize {
        self.columns[index.min(self.columns.len() - 1)]
    }

    /// The character index nearest display column `column`.
    fn index_at(&self, column: f32) -> usize {
        let mut best = 0;
        for (index, &start) in self.columns.iter().enumerate() {
            if start as f32 <= column + 0.5 {
                best = index;
            }
        }
        best
    }
}

/// One open file.
struct Tab {
    path: PathBuf,
    editor: Editor,
    /// The tab's language server, or why it has none.
    lsp: lsp::TabLsp,
    syntax: Option<Syntax>,
    /// The first line on screen.
    top: usize,
    /// The input method's text being composed at the cursor, drawn underlined and not yet in the buffer.
    marked: Option<String>,
    /// A preview tab (a Files single click): the next preview replaces it, and a change makes it lasting.
    preview: bool,
    /// Opened from a `path:line` outside the terminal's project: read-only, and the bar says so.
    outside: bool,
    /// Whether the file changed on disk under unsaved changes, and what the person chose.
    disk: review::DiskState,
    /// HEAD's version of the file and the gutter's git marks against it; None outside a work tree.
    git: Option<git::Head>,
    /// The fold ranges and which are folded (kept while the tab is open).
    folding: boltty_editor::folds::Folding,
    /// The file's symbols for the breadcrumb and Go to symbol.
    symbols: Vec<boltty_syntax::Symbol>,
    /// When the ranges and symbols were last worked out, for a large file's throttle.
    structured: Option<std::time::Instant>,
}

impl Tab {
    fn new(path: PathBuf, editor: Editor) -> Self {
        let syntax = (editor.document().len_bytes() <= boltty_syntax::MAX_BYTES)
            .then(|| boltty_syntax::Language::detect(&path, editor.text()))
            .flatten()
            .map(|language| Syntax::open(language, editor.text()));
        let git = git::Head::load(&path, editor.text());
        Self {
            path,
            editor,
            syntax,
            top: 0,
            marked: None,
            preview: false,
            outside: false,
            disk: review::DiskState::default(),
            lsp: lsp::TabLsp::default(),
            git,
            folding: Default::default(),
            symbols: Vec::new(),
            structured: None,
        }
        .structured(true)
    }

    /// The tab with its fold ranges and symbols worked out from its tree (`now` even for a large file).
    fn structured(mut self, now: bool) -> Self {
        self.restructure(now);
        self
    }

    /// Works out the fold ranges and symbols again. Above 2 MiB at most every 500 ms, so typing in a large file
    /// stays quick; `now` does it anyway (a fold key, the outline menu).
    fn restructure(&mut self, now: bool) {
        let large = self.editor.document().len_bytes() > STRUCTURE_THROTTLE_BYTES;
        if !now
            && large
            && self
                .structured
                .is_some_and(|at| at.elapsed() < STRUCTURE_THROTTLE)
        {
            return;
        }
        self.structured = Some(std::time::Instant::now());
        match &self.syntax {
            Some(syntax) => {
                let text = self.editor.text();
                let ranges = syntax
                    .folds(text)
                    .into_iter()
                    .map(|(first, last)| (first - 1, last - 1))
                    .collect();
                self.folding.set_ranges(ranges);
                self.symbols = syntax.symbols(text);
            }
            None => {
                self.folding = Default::default();
                self.symbols.clear();
            }
        }
    }

    /// Replays the buffer's changes into the syntax tree, and moves the folds with their lines.
    fn reparse(&mut self, faults: Faults) {
        let edits = self.editor.take_edits();
        if edits.is_empty() {
            return;
        }
        // The planted `fold-not-moved` leaves folds on their old lines.
        let moved = !faults.is("fold-not-moved");
        for edit in &edits {
            self.folding.edited(
                edit.start_point.0,
                edit.old_end_point.0,
                edit.new_end_point.0,
                moved,
            );
        }
        if let Some(syntax) = &mut self.syntax {
            syntax.edit(&edits, self.editor.text());
        }
        self.restructure(false);
    }
}

pub struct EditorSetup {
    pub path: PathBuf,
    /// The file, opened.
    pub editor: Editor,
    pub palette: Palette,
    pub text: TextSettings,
    pub syntax: SyntaxColors,
    pub colors: Colors,
    pub kit: Kit,
    pub trace: SharedTrace,
    /// The pane's place among the window's editor panes: its landmarks' index and its controls' ids.
    pub slot: u32,
    /// The first tab is a preview tab.
    pub preview: bool,
    /// The window's language servers.
    pub lsp: SharedLsp,
}

/// The find widget's state: open or not, its two fields and its three toggles.
#[derive(Default)]
struct FindBar {
    open: bool,
    replace: bool,
    query: String,
    replacement: String,
    match_case: bool,
    whole_word: bool,
    regex: bool,
}

impl FindBar {
    fn query(&self) -> FindQuery {
        FindQuery {
            pattern: self.query.clone(),
            regex: self.regex,
            match_case: self.match_case,
            whole_word: self.whole_word,
            in_selection: false,
        }
    }
}

/// Where the text was drawn in the last frame, for the mouse and the input method.
#[derive(Clone, Copy, Default)]
struct Layout {
    /// The text area (after the gutter, before the marks column), window coordinates.
    bounds: Option<Bounds<Pixels>>,
    line: f32,
    advance: f32,
}

pub struct EditorView {
    tabs: Vec<Tab>,
    active: usize,
    palette: Palette,
    text: TextSettings,
    syntax: SyntaxColors,
    colors: Colors,
    kit: Kit,
    trace: SharedTrace,
    faults: Faults,
    slot: u32,
    focus: FocusHandle,
    layout: Rc<Shared<Layout>>,
    /// The last failure (a save that could not write), shown in the notice line until the next key.
    notice: Option<String>,
    /// Whether the marker has shown since the pane opened; only the `marker-stays` fault reads it.
    marker_shown: bool,
    /// Where a drag with the left button started, as a character index.
    drag_anchor: Option<usize>,
    /// How many times the pane has drawn; the record carries it so a gate can tell when a frame came.
    frames: u64,
    /// How many keys and committed texts the pane has taken; the record carries it so a gate can find the first
    /// frame drawn after a key reached the pane.
    keys: u64,
    /// The code's scroll as drawn, in device px down from the first line: it glides to the top line after a wheel
    /// notch or a Page key.
    glide: crate::smooth_scroll::Glide,
    /// A wheel notch or a Page key moved the top line since the last frame: the next frame glides there.
    glide_next: bool,
    find: FindBar,
    /// The find widget's two fields' keyboard handles.
    find_focus: FocusHandle,
    replace_focus: FocusHandle,
    /// Go to line (Ctrl+G): the number typed so far, while the box is open.
    goto: Option<String>,
    goto_focus: FocusHandle,
    /// The outline menu (Go to symbol), while it is open.
    outline: Option<outline::OutlineMenu>,
    /// The editor bar's note after Go to symbol found no outline, until the next key.
    outline_note: Option<String>,
    /// The next change leaves folds shut (the planted `menu-enter-no-unfold`).
    no_reveal: bool,
    /// Ctrl+W on an unsaved tab: the tab whose close question shows (Save, Don't save, Cancel).
    asking_close: Option<usize>,
    /// How many tabs the strip drew last, so the record can mark a closed tab's landmark absent.
    tabs_drawn: Shared<u32>,
    /// The window's language servers, and what this pane shows of them.
    lsp_hub: SharedLsp,
    lsp: lsp::LspView,
    /// An agent's change under review in this pane's files.
    review: Option<review::Review>,
    /// The review bar's room for its text and position words as last drawn: the position words shrink to their
    /// numbers form when the whole words and the text do not both fit in it.
    review_room: Rc<Shared<f32>>,
    /// Compares the open files with the disk.
    _disk_poll: gpui::Task<()>,
}

impl EventEmitter<EditorEvent> for EditorView {}

impl EditorView {
    pub fn new(setup: EditorSetup, cx: &mut Context<Self>) -> Self {
        let faults = setup.kit.record().faults();
        let mut syntax = setup.syntax;
        if faults.syntax_off_by_one() {
            syntax.keyword = syntax.constant;
        }
        Self {
            tabs: vec![Tab {
                preview: setup.preview,
                ..Tab::new(setup.path, setup.editor)
            }],
            active: 0,
            palette: setup.palette,
            text: setup.text,
            syntax,
            colors: setup.colors,
            kit: setup.kit,
            trace: setup.trace,
            faults,
            slot: setup.slot,
            focus: cx.focus_handle(),
            layout: Rc::default(),
            notice: None,
            marker_shown: false,
            drag_anchor: None,
            frames: 0,
            keys: 0,
            glide: crate::smooth_scroll::Glide::default(),
            glide_next: false,
            find: FindBar::default(),
            find_focus: cx.focus_handle(),
            replace_focus: cx.focus_handle(),
            goto: None,
            goto_focus: cx.focus_handle(),
            outline: None,
            outline_note: None,
            no_reveal: false,
            asking_close: None,
            tabs_drawn: Shared::new(1),
            review: None,
            review_room: Rc::default(),
            lsp_hub: setup.lsp,
            lsp: lsp::LspView::default(),
            _disk_poll: Self::disk_poll(cx),
        }
    }

    /// Opens `editor` in a tab of this pane, or shows the tab that has `path` open already. A preview tab replaces
    /// the pane's preview tab, if it has one; a lasting one makes an open preview of the same file lasting.
    pub fn add_tab(
        &mut self,
        path: PathBuf,
        editor: Editor,
        preview: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.tabs.iter().position(|tab| tab.path == path) {
            self.tabs[index].preview &= preview;
            self.active = index;
        } else {
            let tab = Tab {
                preview,
                ..Tab::new(path, editor)
            };
            match self
                .tabs
                .iter()
                .position(|tab| tab.preview)
                .filter(|_| preview)
            {
                Some(index) => {
                    self.tabs[index] = tab;
                    self.active = index;
                }
                None => {
                    self.tabs.push(tab);
                    self.active = self.tabs.len() - 1;
                }
            }
        }
        self.asking_close = None;
        cx.notify();
    }

    /// The active tab's cursor at `line` and `column`, from 1, and the view brought to it.
    pub fn go_to(&mut self, line: usize, column: usize, cx: &mut Context<Self>) {
        self.tab_mut().editor.go_to(line, column);
        self.changed(cx);
    }

    /// The active tab holds a file outside the terminal's project: read-only, and the bar says so.
    pub fn mark_outside(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        tab.outside = true;
        tab.editor.set_read_only();
        cx.notify();
    }

    /// Ctrl+W or a tab's Close: a saved tab closes, an unsaved one asks first. The pane closes with its last tab.
    fn close_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        if self.tabs[index].editor.dirty() && !self.faults.close_drops_pending() {
            self.active = index;
            self.asking_close = Some(index);
            cx.notify();
            return;
        }
        self.drop_tab(index, cx);
    }

    fn drop_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        self.asking_close = None;
        if self.tabs.len() == 1 {
            // The planted fault `last-tab-hides` hides the pane instead of closing it.
            cx.emit(if self.faults.last_tab_hides() {
                EditorEvent::Hide
            } else {
                EditorEvent::Closed
            });
            return;
        }
        self.tabs.remove(index);
        if self.active >= index && self.active > 0 {
            self.active -= 1;
        }
        cx.notify();
    }

    /// The close question's answer: 0 Save, 1 Don't save, 2 Cancel.
    fn answer_close(&mut self, answer: u8, cx: &mut Context<Self>) {
        let Some(index) = self.asking_close.take() else {
            return;
        };
        let result = match answer {
            0 => {
                let tab = &mut self.tabs[index];
                let path = tab.path.display().to_string();
                match tab.editor.save() {
                    Ok(()) => {
                        self.drop_tab(index, cx);
                        CloseAnswer::Saved
                    }
                    Err(error) => {
                        self.notice = Some(format!("saving {path}: {error}"));
                        CloseAnswer::Failed
                    }
                }
            }
            1 => {
                self.drop_tab(index, cx);
                CloseAnswer::Dropped
            }
            _ => CloseAnswer::Cancelled,
        };
        cx.emit(EditorEvent::CloseAnswered(result));
        cx.notify();
    }

    /// The window is about to hide the pane. False when it must not: the planted fault `hide-asks` asks the old close
    /// question for the first unsaved file instead, and `hide-drops-dirty` reads every unsaved file from the disk
    /// again.
    pub fn hiding(&mut self, cx: &mut Context<Self>) -> bool {
        if self.faults.hide_asks()
            && let Some((index, _)) = self.unsaved(false).into_iter().next()
        {
            self.ask_close_of(index, cx);
            return false;
        }
        if self.faults.hide_drops_dirty() {
            let options = boltty_edit::Open {
                non_utf8: self.lsp_hub.borrow().non_utf8(),
            };
            for tab in &mut self.tabs {
                if tab.editor.dirty() {
                    let _ = tab.editor.reload(&tab.path, options);
                }
            }
        }
        true
    }

    /// The pane was shown again after a hide. Nothing changes: the tabs, their order, the active one, the unsaved
    /// edits, the cursors and the scroll are as they were (the planted faults `show-loses-active` and
    /// `show-loses-place` reset the active tab, or every cursor and scroll).
    pub fn shown_again(&mut self, cx: &mut Context<Self>) {
        if self.faults.show_loses_active() {
            self.active = 0;
        }
        if self.faults.show_loses_place() {
            for tab in &mut self.tabs {
                tab.top = 0;
                tab.editor.go_to(1, 1);
            }
        }
        cx.notify();
    }

    /// How many tabs the pane has and how many of them hold unsaved changes, for the title bar's Show editor button.
    pub fn counts(&self) -> (usize, usize) {
        (self.tabs.len(), self.unsaved(false).len())
    }

    /// The tabs the window must not lose, as (tab index, file name) in tab order: the ones with unsaved changes, or
    /// with `all` every tab.
    pub fn unsaved(&self, all: bool) -> Vec<(usize, String)> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| all || tab.editor.dirty())
            .map(|(index, tab)| {
                let name = tab.path.file_name().map_or_else(
                    || tab.path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                (index, name)
            })
            .collect()
    }

    /// Shows the close question for tab `index`, as Ctrl+W on that tab does, and makes it the active one.
    pub fn ask_close_of(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.tabs.len() {
            self.active = index;
            self.asking_close = Some(index);
            cx.notify();
        }
    }

    /// Answers the question for tab `index` as if its button were pressed: 0 Save, 1 Don't save, 2 Cancel.
    pub fn answer_for(&mut self, index: usize, answer: u8, cx: &mut Context<Self>) {
        if index < self.tabs.len() {
            self.asking_close = Some(index);
            self.answer_close(answer, cx);
        }
    }

    /// The files of the pane's tabs, in tab order.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.tabs.iter().map(|tab| tab.path.clone()).collect()
    }

    /// The pane's slot and how many tabs it has, for marking its landmarks absent once it has closed.
    pub fn slot_and_tabs(&self) -> (u32, u32) {
        (
            self.slot,
            (self.tabs.len() as u32).max(self.tabs_drawn.get()),
        )
    }
}

/// Marks every landmark of a closed pane absent in the record. It must run while the window draws: the record keeps
/// what the frame being drawn writes.
pub fn forget_landmarks(record: &ControlRecord, slot: u32, tabs: u32) {
    {
        for name in [
            "editor-pane",
            "editor-tabs",
            "editor-unsaved",
            "editor-breadcrumb",
            "editor-gutter",
            "editor-text",
            "editor-marks",
            "editor-bar",
            "editor-notice",
            "editor-find",
            "editor-goto",
            "editor-folds",
            "outline-menu",
        ] {
            record.landmark_absent(name, slot);
        }
        for index in 0..tabs {
            record.landmark_absent("editor-tab", slot * 100 + index);
        }
    }
}

impl EditorView {
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    /// Whether one of the find widget's fields has the keyboard.
    pub fn find_focused(&self, window: &Window) -> bool {
        (self.find.open
            && (self.find_focus.is_focused(window) || self.replace_focus.is_focused(window)))
            || (self.goto.is_some() && self.goto_focus.is_focused(window))
    }

    fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    /// New colours from the window's theme: the pane's palette, its token colours and the interface colours.
    pub fn set_colors(
        &mut self,
        palette: Palette,
        syntax: SyntaxColors,
        colors: Colors,
        cx: &mut Context<Self>,
    ) {
        self.palette = palette;
        self.syntax = if self.faults.syntax_off_by_one() {
            SyntaxColors {
                keyword: syntax.constant,
                ..syntax
            }
        } else {
            syntax
        };
        self.colors = colors;
        cx.notify();
    }

    /// The config's new terminal text, which editor panes draw with too.
    pub fn set_text(&mut self, text: &TextSettings, cx: &mut Context<Self>) {
        if self.text != *text {
            self.text = text.clone();
            cx.notify();
        }
    }

    /// Makes tab `index` the one shown.
    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.tabs.len() && index != self.active {
            self.active = index;
            cx.notify();
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.prepare_save();
        if !self.faults.save_not_written() {
            let tab = self.tab_mut();
            let path = tab.path.display().to_string();
            self.notice = match tab.editor.save() {
                Ok(()) => None,
                Err(boltty_edit::Error::Conflict) if self.refuse_save_over_conflict() => {
                    Some(review::SAVE_REFUSED.to_owned())
                }
                Err(boltty_edit::Error::Conflict) => None,
                Err(error) => Some(format!("saving {path}: {error}")),
            };
        }
        cx.notify();
    }

    /// After a key or an edit: the syntax tree catches up and the view keeps the cursor in sight.
    fn changed(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows();
        let faults = self.faults;
        let no_reveal = std::mem::take(&mut self.no_reveal);
        let tab = self.tab_mut();
        tab.reparse(faults);
        tab.refresh_git();
        // A cursor that ended on a hidden line (Go to line, find, Go to symbol, an edit there) opens the folds
        // holding it; the planted `fold-reveal-missing` leaves them shut.
        if !faults.is("fold-reveal-missing") && !no_reveal {
            let rope = tab.editor.document().rope();
            let heads: Vec<usize> = tab
                .editor
                .selections()
                .iter()
                .map(|&(_, head)| rope.char_to_line(head.min(rope.len_chars())))
                .collect();
            for line in heads {
                tab.folding.reveal(line);
            }
        }
        let rope = tab.editor.document().rope();
        let count = rope.len_lines();
        let line = rope.char_to_line(tab.editor.primary().min(rope.len_chars()));
        let margin = if rows > 2 * SCROLL_MARGIN + 1 {
            SCROLL_MARGIN
        } else {
            0
        };
        // Counted in drawn lines, so folded ones take no room.
        let folding = &tab.folding;
        let (line_v, top_v) = (folding.visible_index(line), folding.visible_index(tab.top));
        if line_v < top_v + margin {
            tab.top = folding.line_at(line_v.saturating_sub(margin), count);
        } else if rows > 0 && line_v + margin >= top_v + rows {
            tab.top = folding.line_at((line_v + margin + 1).saturating_sub(rows), count);
        }
        self.marker_shown |= self.tabs[self.active].editor.dirty();
        // A change makes a preview tab lasting.
        if self.tabs[self.active].editor.dirty() {
            self.tabs[self.active].preview = false;
        }
        self.lsp_changed();
        cx.notify();
    }

    /// Whole lines that fit in the text area, from the last frame.
    fn rows(&self) -> usize {
        let layout = self.layout.get();
        match layout.bounds {
            Some(bounds) if layout.line > 0.0 => {
                ((f32::from(bounds.size.height) - t::EDITOR_CODE_TOP) / layout.line)
                    .floor()
                    .max(1.0) as usize
            }
            _ => 0,
        }
    }

    fn scroll_by(&mut self, lines: i64, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        let count = tab.editor.document().line_count();
        let last = tab.folding.visible_index(count.saturating_sub(1));
        let top_v =
            (tab.folding.visible_index(tab.top) as i64 + lines).clamp(0, last as i64) as usize;
        let top = tab.folding.line_at(top_v, count);
        if top != tab.top {
            tab.top = top;
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.review_key(event, window, cx) {
            return;
        }
        if self.find.open
            && (self.find_focus.is_focused(window) || self.replace_focus.is_focused(window))
        {
            self.find_key(event, window, cx);
            return;
        }
        if self.goto.is_some() && self.goto_focus.is_focused(window) {
            self.goto_key(event, window, cx);
            return;
        }
        // The outline menu takes its own keys; nothing it leaves reaches the code.
        if self
            .outline
            .as_ref()
            .is_some_and(|menu| menu.focus.is_focused(window))
        {
            return;
        }
        let keystroke = &event.keystroke;
        let m = &keystroke.modifiers;
        let named = matches!(
            keystroke.key.as_str(),
            "enter"
                | "backspace"
                | "tab"
                | "escape"
                | "up"
                | "down"
                | "left"
                | "right"
                | "home"
                | "end"
                | "pageup"
                | "pagedown"
                | "delete"
                | "f3"
                | "f2"
                | "f8"
                | "f12"
        );
        // Plain text comes through the input method (`replace_text_in_range`), composed characters included.
        if !named && !m.control && !m.alt {
            // The second key of a language server chord (Ctrl+K S) is taken here, its text with it.
            if self.lsp_plain_key(&keystroke.key, cx) {
                cx.stop_propagation();
            }
            return;
        }
        let mut chord = String::new();
        if m.control {
            chord.push_str("ctrl+");
        }
        if m.shift {
            chord.push_str("shift+");
        }
        if m.alt {
            chord.push_str("alt+");
        }
        chord.push_str(&keystroke.key);
        if self.run_chord(&chord, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Runs the key `chord` ("ctrl+shift+l", "f12") as the editor's keys do: the language server's keys first, then
    /// the fold keys, then the pane's own and the editor's. True when it was one of them. The right-click menu's items
    /// run through here too, so each does exactly what its key does.
    fn run_chord(&mut self, chord: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.trace.borrow_mut().key_event();
        self.keys += 1;
        self.notice = None;
        self.outline_note = None;
        // The question before an unsaved tab closes: Escape is its Cancel.
        if chord == "escape" && self.asking_close.is_some() && !self.faults.is("escape-leaves-popup") {
            self.answer_close(2, cx);
            return true;
        }
        // The language server's keys and its popups' keys come first.
        if self.lsp_key(chord, cx) {
            return true;
        }
        if self.fold_key(chord, window, cx) {
            return true;
        }
        let taken = match chord {
            "ctrl+s" => {
                self.save_formatted(cx);
                true
            }
            "ctrl+w" => {
                self.close_tab(self.active, cx);
                return true;
            }
            "ctrl+g" => {
                self.goto = Some(String::new());
                window.focus(&self.goto_focus, cx);
                cx.notify();
                return true;
            }
            "ctrl+c" | "ctrl+x" => {
                // The editor works out what is copied (the selection, or the whole line without one); the system
                // clipboard gets it, so other panes and programs can paste it.
                let taken = self.tab_mut().editor.key(chord);
                let copied = self.tab().editor.clipboard().to_owned();
                if !copied.is_empty() {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copied));
                }
                taken
            }
            "ctrl+v" => {
                // Text the editor copied itself keeps its whole-line and per-cursor pieces.
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
                    && text != self.tab().editor.clipboard()
                {
                    self.tab_mut().editor.set_clipboard(&text);
                }
                self.tab_mut().editor.key(chord)
            }
            "ctrl+f" | "ctrl+h" => {
                self.open_find(chord == "ctrl+h", window, cx);
                return true;
            }
            "f3" | "shift+f3" if !self.find.query.is_empty() => {
                let query = self.find.query();
                self.notice = self.tab_mut().editor.find_next(&query, chord == "f3").err();
                true
            }
            "ctrl+up" => {
                self.scroll_by(-1, cx);
                true
            }
            "ctrl+down" => {
                self.scroll_by(1, cx);
                true
            }
            _ => {
                let rows = self.rows();
                let tab = self.tab_mut();
                tab.editor.set_view_lines(rows);
                let taken = tab.editor.key(chord);
                // Up and Down step over folded lines (the planted `fold-cursor-enters` lands on them).
                let key = chord.trim_start_matches("shift+");
                if taken
                    && matches!(key, "up" | "down" | "pageup" | "pagedown")
                    && !self.faults.is("fold-cursor-enters")
                {
                    self.skip_folded(matches!(key, "down" | "pagedown"));
                }
                // Page Up and Page Down glide to the page they bring (the planted `page-key-jumps` jumps).
                if taken
                    && matches!(key, "pageup" | "pagedown")
                    && !self.faults.is("page-key-jumps")
                {
                    self.glide_next = true;
                }
                taken
            }
        };
        if taken {
            self.changed(cx);
        }
        taken
    }

    /// Moves every cursor that stands on a hidden line to the nearest drawn one, going `down` or up.
    fn skip_folded(&mut self, down: bool) {
        let tab = self.tab_mut();
        let rope = tab.editor.document().rope().clone();
        let count = rope.len_lines();
        let moved: Vec<(usize, usize)> = tab
            .editor
            .selections()
            .into_iter()
            .map(|(anchor, head)| {
                let line = rope.char_to_line(head.min(rope.len_chars()));
                if !tab.folding.hidden(line) {
                    return (anchor, head);
                }
                let target = tab.folding.drawn_from(line, down, count);
                let column = head - rope.line_to_char(line);
                let length = rope
                    .line(target)
                    .len_chars()
                    .saturating_sub(usize::from(target + 1 < count));
                let head = rope.line_to_char(target) + column.min(length);
                (if anchor == head { head } else { anchor }, head)
            })
            .collect();
        tab.editor.set_selections(&moved);
    }

    /// The fold keys, Ctrl+K Ctrl+0 / Ctrl+K Ctrl+J, and Go to symbol. True when the key was one of them.
    fn fold_key(&mut self, chord: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let line = {
            let tab = self.tab();
            let rope = tab.editor.document().rope();
            rope.char_to_line(tab.editor.primary().min(rope.len_chars()))
        };
        match chord {
            "ctrl+0" | "ctrl+j" if self.tab_mut().editor.take_chord() => {
                let tab = self.tab_mut();
                tab.restructure(true);
                if chord == "ctrl+0" {
                    tab.folding.fold_all();
                    self.cursor_to_drawn();
                } else {
                    tab.folding.unfold_all();
                }
            }
            // A keyboard may report the shifted character without Shift (`{` with Control), or the key with it.
            "ctrl+shift+[" | "ctrl+shift+{" | "ctrl+{" => {
                // The planted `fold-key-clash`: the key outdents the line as well.
                if self.faults.is("fold-key-clash") {
                    self.tab_mut().editor.key("ctrl+[");
                    let faults = self.faults;
                    self.tab_mut().reparse(faults);
                }
                let tab = self.tab_mut();
                tab.restructure(true);
                if tab.folding.fold(line).is_some() {
                    self.cursor_to_drawn();
                }
            }
            "ctrl+shift+]" | "ctrl+shift+}" | "ctrl+}" => {
                let tab = self.tab_mut();
                tab.restructure(true);
                tab.folding.unfold(line);
            }
            "ctrl+shift+." | "ctrl+shift+>" | "ctrl+>" => self.open_outline(None, window, cx),
            _ => return false,
        }
        cx.notify();
        true
    }

    /// After folding: a cursor on a hidden line goes up to the folded line that hides it.
    fn cursor_to_drawn(&mut self) {
        let tab = self.tab_mut();
        let rope = tab.editor.document().rope().clone();
        let count = rope.len_lines();
        let moved: Vec<(usize, usize)> = tab
            .editor
            .selections()
            .into_iter()
            .map(|(anchor, head)| {
                let line = rope.char_to_line(head.min(rope.len_chars()));
                if !tab.folding.hidden(line) {
                    return (anchor, head);
                }
                let head = rope.line_to_char(tab.folding.drawn_from(line, false, count));
                (head, head)
            })
            .collect();
        tab.editor.set_selections(&moved);
    }

    /// The character index under a point in the window, clamped to the text.
    fn index_at(&self, position: Point<Pixels>) -> Option<usize> {
        let layout = self.layout.get();
        let bounds = layout.bounds?;
        let tab = self.tab();
        let doc = tab.editor.document();
        let y = f32::from(position.y - bounds.origin.y) - t::EDITOR_CODE_TOP;
        let row = (y / layout.line.max(1.0)).floor().max(0.0) as usize;
        let line = tab
            .folding
            .line_at(tab.folding.visible_index(tab.top) + row, doc.line_count());
        let content = line_content(&tab.editor, line);
        let drawn = DrawnLine::new(&content);
        let x = f32::from(position.x - bounds.origin.x) - t::EDITOR_TEXT_INSET;
        let index = drawn.index_at(x / layout.advance.max(1.0));
        Some(doc.rope().line_to_char(line) + index)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        let Some(at) = self.index_at(event.position) else {
            return;
        };
        let tab = self.tab_mut();
        tab.marked = None;
        let mut sels = tab.editor.selections();
        if event.modifiers.alt {
            // Alt+click adds a cursor, as in VS Code.
            sels.push((at, at));
            tab.editor.set_selections(&sels);
            self.drag_anchor = None;
        } else if event.modifiers.shift {
            let anchor = sels.last().map_or(at, |s| s.0);
            tab.editor.set_selections(&[(anchor, at)]);
            self.drag_anchor = Some(anchor);
        } else {
            tab.editor.set_selections(&[(at, at)]);
            self.drag_anchor = Some(at);
        }
        cx.notify();
    }

    /// A right-click in the text: outside every selection it moves the cursor there first, as VS Code does (the
    /// planted `editor-menu-keeps-cursor` leaves it); inside one it keeps them. Then the window opens the menu.
    fn on_right_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if let Some(at) = self.index_at(event.position)
            && !self.faults.is("editor-menu-keeps-cursor")
        {
            let tab = self.tab_mut();
            let inside = tab
                .editor
                .selections()
                .iter()
                .any(|&(anchor, head)| anchor != head && (anchor.min(head)..=anchor.max(head)).contains(&at));
            if !inside {
                tab.marked = None;
                tab.editor.set_selections(&[(at, at)]);
                self.drag_anchor = None;
            }
        }
        cx.notify();
        cx.emit(EditorEvent::Menu(event.position));
        cx.stop_propagation();
    }

    /// The right-click menu's items for the active tab, VS Code's as the model, only what the editor does: the
    /// language server's three (greyed with the reason when the file's server does not offer them; the planted
    /// `editor-menu-lsp-enabled` never greys them), then text, the clipboard and Select all.
    pub fn menu_items(&self) -> Vec<MenuItem> {
        let lsp_enabled = self.faults.is("editor-menu-lsp-enabled");
        let offer = |provider: &str| if lsp_enabled { None } else { self.lsp_offers(provider).err() };
        let item = |label, chord, keys, reason, section| MenuItem { label, chord, keys, reason, section };
        vec![
            item("Go to definition", "f12", "F12", offer("definitionProvider"), 0),
            item("Rename symbol", "f2", "F2", offer("renameProvider"), 0),
            item("Code actions\u{2026}", "ctrl+.", "Ctrl+.", offer("codeActionProvider"), 0),
            item("Select all occurrences", "ctrl+shift+l", "Ctrl+Shift+L", None, 1),
            item("Toggle line comment", "ctrl+/", "Ctrl+/", None, 1),
            item("Cut", "ctrl+x", "Ctrl+X", None, 2),
            item("Copy", "ctrl+c", "Ctrl+C", None, 2),
            item("Paste", "ctrl+v", "Ctrl+V", None, 2),
            item("Select all", "ctrl+a", "Ctrl+A", None, 3),
        ]
    }

    /// Runs a right-click menu item: what its key does (the planted `editor-menu-item-misfires` makes Toggle line
    /// comment select every occurrence instead). The editor has the keyboard again by then.
    pub fn run_menu_item(&mut self, item: &MenuItem, window: &mut Window, cx: &mut Context<Self>) {
        if !item.enabled() {
            return;
        }
        let chord = if item.chord == "ctrl+/" && self.faults.is("editor-menu-item-misfires") {
            "ctrl+shift+l"
        } else {
            item.chord
        };
        self.run_chord(chord, window, cx);
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let (Some(anchor), Some(at)) = (self.drag_anchor, self.index_at(event.position)) else {
            return;
        };
        let tab = self.tab_mut();
        if tab.editor.selections() != [(anchor, at)] {
            tab.editor.set_selections(&[(anchor, at)]);
            cx.notify();
        }
    }

    fn on_scroll(
        &mut self,
        event: &ScrollWheelEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let layout = self.layout.get();
        let delta = crate::smooth_scroll::delta(event);
        let notch = matches!(delta, ScrollDelta::Lines(_));
        let notches = match delta {
            ScrollDelta::Lines(delta) => delta.y / GPUI_LINES_PER_NOTCH,
            ScrollDelta::Pixels(delta) => f32::from(delta.y) / layout.line.max(1.0) / WHEEL_LINES,
        };
        // The wheel scrolls whole lines; a touchpad's fraction of a line waits for the rest.
        let mut lines = (-notches * WHEEL_LINES).round() as i64;
        // The planted `list-step-differs` makes a notch go twice as far.
        if notch && self.faults.is("list-step-differs") {
            lines *= 2;
        }
        if lines != 0 {
            // A wheel notch glides to the new top line; a touchpad's lines are drawn at once.
            self.glide_next = notch;
            self.scroll_by(lines, cx);
        }
    }

    /// Ctrl+F (or Ctrl+H with replace): opens the find widget with the selection's text (one line only) and gives
    /// its find field the keyboard.
    fn open_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let editor = &self.tab().editor;
        if let Some(&(anchor, head)) = editor.selections().last() {
            let rope = editor.document().rope();
            let (start, end) = (anchor.min(head), anchor.max(head));
            let text = rope.slice(start..end).to_string();
            if start != end && !text.contains('\n') {
                self.find.query = text;
            }
        }
        self.find.open = true;
        self.find.replace |= replace;
        window.focus(&self.find_focus, cx);
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.open = false;
        self.find.replace = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// A key while the Go to line box has the keyboard: digits, Backspace, Enter to go, Escape to close.
    fn goto_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let m = &keystroke.modifiers;
        let Some(typed) = self.goto.as_mut() else {
            return;
        };
        if let Some(text) = pasted_by(keystroke, cx) {
            let mut wanted = typed.clone();
            self.notice = match paste(&mut wanted, &mut false, text.trim(), &LINE) {
                Ok(_) if wanted.chars().all(|c| c.is_ascii_digit()) => {
                    *typed = wanted;
                    None
                }
                Ok(_) => Some("Not pasted: Go to line takes a line number.".to_owned()),
                Err(why) => Some(why),
            };
            cx.stop_propagation();
            cx.notify();
            return;
        }
        match (m.control || m.alt, keystroke.key.as_str()) {
            (false, "escape") => self.close_goto(window, cx),
            (false, "enter") => {
                let wanted = typed.parse::<usize>().ok();
                self.close_goto(window, cx);
                if let Some(line) = wanted {
                    let rope = self.tab().editor.document().rope();
                    let line = line.clamp(1, rope.len_lines()) - 1;
                    let at = rope.line_to_char(line);
                    self.tab_mut().editor.set_selections(&[(at, at)]);
                    self.changed(cx);
                }
            }
            (false, "backspace") => {
                typed.pop();
            }
            (false, _) => match keystroke.key_char.as_deref() {
                Some(digits) if digits.chars().all(|c| c.is_ascii_digit()) => {
                    typed.push_str(digits)
                }
                _ => {}
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn close_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.goto = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Escape: closes what is open over the code and gives the code the keyboard. False when nothing is open.
    pub fn close_popup(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.outline.is_some() {
            self.close_outline(window, cx);
        } else if self.goto.is_some() {
            self.close_goto(window, cx);
        } else if self.asking_close.is_some() {
            // Its Cancel, which a window that waits to close hears of too.
            self.answer_close(2, cx);
            window.focus(&self.focus, cx);
        } else if self.lsp_escape() {
            window.focus(&self.focus, cx);
            cx.notify();
        } else if self.find.open {
            self.close_find(window, cx);
        } else {
            return false;
        }
        true
    }

    /// The Go to line box, over the code's top edge where the find widget sits.
    fn goto_widget(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(typed) = &self.goto else {
            record.landmark_absent("editor-goto", self.slot);
            return None;
        };
        let lines = self.tab().editor.document().line_count();
        let caret = paint(self.colors.foreground, 1.0);
        let label = format!("Go to line (1 to {lines})");
        let mut field = Control::new(Kind::Field, GOTO_IDS + self.slot, label)
            .height(t::EDITOR_FIND_FIELD_HEIGHT)
            .group(GOTO_GROUP)
            .field_text(typed.clone())
            .focus(self.goto_focus.clone());
        if !typed.is_empty() || self.goto_focus.is_focused(window) {
            field = field.content(
                div()
                    .flex()
                    .items_center()
                    .text_color(caret)
                    .child(typed.clone())
                    .child(
                        div()
                            .flex_none()
                            .w(px(t::CARET_WIDTH))
                            .h(px(t::CARET_HEIGHT))
                            .bg(caret),
                    ),
            );
        }
        Some(
            crate::popover::keeps_mouse(div())
                .absolute()
                .top_0()
                .right(px(t::EDITOR_FIND_RIGHT + t::EDITOR_MARKS_WIDTH))
                .w(px(t::EDITOR_FIND_WIDTH))
                .p(px(t::SPACE_6))
                .bg(paint(self.colors.background, 1.0))
                .rounded_b(px(t::painted_now(t::RADIUS_MEDIUM)))
                .child(
                    self.kit
                        .record()
                        .surface("editor-goto", t::radius_now(t::RADIUS_MEDIUM)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_b(px(t::painted_now(t::RADIUS_MEDIUM)))
                        .border_1()
                        .border_t_0()
                        .border_color(paint(self.colors.input, 1.0)),
                )
                .font_family(crate::controls::interface_font())
                .text_size(px(t::TEXT_UI))
                .child(self.kit.build(SCREEN, field, window, cx))
                .child(record.landmark("editor-goto", self.slot))
                .into_any_element(),
        )
    }

    /// A key while one of the find widget's fields has the keyboard.
    fn find_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let m = &keystroke.modifiers;
        let in_replace = self.replace_focus.is_focused(window);
        if let Some(text) = pasted_by(keystroke, cx) {
            let field = if in_replace {
                &mut self.find.replacement
            } else {
                &mut self.find.query
            };
            self.notice = paste(field, &mut false, &text, &LINE).err();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let query = self.find.query();
        let mut handled = true;
        match (m.control, m.shift, m.alt, keystroke.key.as_str()) {
            (false, false, false, "escape") => {
                self.close_find(window, cx);
                cx.stop_propagation();
                return;
            }
            (true, false, true, "enter") => {
                let replacement = self.find.replacement.clone();
                self.notice = self
                    .tab_mut()
                    .editor
                    .replace_all(&query, &replacement)
                    .err();
                self.changed(cx);
            }
            (true, true, false, "1") => {
                let replacement = self.find.replacement.clone();
                self.notice = self
                    .tab_mut()
                    .editor
                    .replace_next(&query, &replacement)
                    .err();
                self.changed(cx);
            }
            (false, shift, false, "enter") | (false, shift, false, "f3") => {
                if in_replace && !shift {
                    let replacement = self.find.replacement.clone();
                    self.notice = self
                        .tab_mut()
                        .editor
                        .replace_next(&query, &replacement)
                        .err();
                } else if !self.find.query.is_empty() {
                    self.notice = self.tab_mut().editor.find_next(&query, !shift).err();
                }
                self.changed(cx);
            }
            (false, false, true, "c") => self.find.match_case = !self.find.match_case,
            (false, false, true, "w") => self.find.whole_word = !self.find.whole_word,
            (false, false, true, "r") => self.find.regex = !self.find.regex,
            (true, false, false, "f") => window.focus(&self.find_focus, cx),
            (true, false, false, "h") => {
                self.find.replace = true;
                window.focus(&self.replace_focus, cx);
            }
            (false, false, false, "backspace") => {
                let field = if in_replace {
                    &mut self.find.replacement
                } else {
                    &mut self.find.query
                };
                field.pop();
            }
            (false, _, false, _) => match keystroke.key_char.as_deref() {
                Some(typed) if !typed.chars().any(char::is_control) => {
                    let field = if in_replace {
                        &mut self.find.replacement
                    } else {
                        &mut self.find.query
                    };
                    field.push_str(typed);
                }
                _ => handled = false,
            },
            _ => handled = false,
        }
        if handled {
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// The find widget, over the code's top right edge.
    fn find_widget(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record();
        if !self.find.open {
            record.landmark_absent("editor-find", self.slot);
            return None;
        }
        let editor = &self.tab().editor;
        let query = self.find.query();
        let ids = FIND_IDS + 20 * self.slot;
        let (count, error) = if self.find.query.is_empty() {
            ("No results".to_owned(), None)
        } else {
            match editor.find(&query) {
                Err(error) => ("No results".to_owned(), Some(error)),
                Ok(found) if found.count == 0 => ("No results".to_owned(), None),
                Ok(found) => {
                    let total = if found.capped {
                        format!("{}+", found.count)
                    } else {
                        found.count.to_string()
                    };
                    // Which match the selection is, when it is one.
                    let place = editor.selections().last().and_then(|&(a, h)| {
                        let (start, end) = (a.min(h), a.max(h));
                        let before = editor.find_matches(&query, 0..end).ok()?;
                        before
                            .last()
                            .filter(|m| **m == (start, end))
                            .map(|_| before.len())
                    });
                    match place {
                        Some(place) => (format!("{place} of {total}"), None),
                        None => (format!("{total} found"), None),
                    }
                }
            }
        };
        let caret_colour = paint(self.colors.foreground, 1.0);
        let field = |id: u32, label: &str, text: &str, focus: &FocusHandle, window: &Window| {
            let control = Control::new(Kind::Field, id, label.to_owned())
                .height(t::EDITOR_FIND_FIELD_HEIGHT)
                .group(FIND_GROUP)
                .field_text(text.to_owned())
                .focus(focus.clone());
            let focused = focus.is_focused(window);
            if text.is_empty() && !focused {
                // Empty: the kit shows the field's name as its placeholder.
                return control;
            }
            control.content(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(caret_colour)
                    .child(escaped(text))
                    .children(focused.then(|| {
                        div()
                            .flex_none()
                            .w(px(t::CARET_WIDTH))
                            .h(px(t::CARET_HEIGHT))
                            .bg(caret_colour)
                    })),
            )
        };
        let entity = cx.entity();
        let toggle = |id: u32, label: &'static str, on: bool, which: u8| {
            let entity = entity.clone();
            Control::new(Kind::ButtonSmall, id, label)
                .checked(on)
                .on_click(move |_, cx| {
                    entity.update(cx, |view, cx| {
                        match which {
                            0 => view.find.match_case = !view.find.match_case,
                            1 => view.find.whole_word = !view.find.whole_word,
                            _ => view.find.regex = !view.find.regex,
                        }
                        cx.notify();
                    });
                })
        };
        let step = |id: u32, label: &'static str, icon: Icon, forward: bool| {
            let entity = entity.clone();
            Control::new(Kind::IconButtonInline, id, label)
                .icon(icon)
                .on_click(move |_, cx| {
                    entity.update(cx, |view, cx| {
                        let query = view.find.query();
                        if !view.find.query.is_empty() {
                            view.notice = view.tab_mut().editor.find_next(&query, forward).err();
                            view.changed(cx);
                        }
                    });
                })
        };
        let closer = entity.clone();
        let close = Control::new(Kind::IconButtonInline, ids + 7, "Close find")
            .icon(Icon::Close)
            .on_click(move |window, cx| {
                closer.update(cx, |view, cx| view.close_find(window, cx));
            });
        let find_field = field(ids, "Find", &self.find.query, &self.find_focus, window);
        let mut find_row = div()
            .flex()
            .items_center()
            .gap(px(t::SPACE_4))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.kit.build(SCREEN, find_field, window, cx)),
            )
            .child(self.kit.build(
                SCREEN,
                toggle(ids + 2, "Aa", self.find.match_case, 0),
                window,
                cx,
            ))
            .child(self.kit.build(
                SCREEN,
                toggle(ids + 3, "ab", self.find.whole_word, 1),
                window,
                cx,
            ))
            .child(self.kit.build(
                SCREEN,
                toggle(ids + 4, ".*", self.find.regex, 2),
                window,
                cx,
            ))
            .child(
                div()
                    .flex_none()
                    .min_w(px(t::EDITOR_FIND_COUNT_WIDTH))
                    .text_size(px(t::TEXT_STATUS))
                    .text_color(paint(self.colors.muted_foreground, 1.0))
                    .child(count),
            )
            .child(self.kit.build(
                SCREEN,
                step(ids + 5, "Previous match", Icon::ChevronUp, false),
                window,
                cx,
            ))
            .child(self.kit.build(
                SCREEN,
                step(ids + 6, "Next match", Icon::ChevronDown, true),
                window,
                cx,
            ));
        find_row = find_row.child(self.kit.build(SCREEN, close, window, cx));
        let mut widget = crate::popover::keeps_mouse(div())
            .absolute()
            .top_0()
            .right(px(t::EDITOR_FIND_RIGHT + t::EDITOR_MARKS_WIDTH))
            .w(px(t::EDITOR_FIND_WIDTH))
            .flex()
            .flex_col()
            .gap(px(t::SPACE_4))
            .pt(px(t::SPACE_6))
            .pb(px(t::SPACE_6))
            .pl(px(t::SPACE_4))
            .pr(px(t::SPACE_6))
            .bg(paint(self.colors.background, 1.0))
            .rounded_b(px(t::painted_now(t::RADIUS_MEDIUM)))
            .child(
                self.kit
                    .record()
                    .surface("editor-find", t::radius_now(t::RADIUS_MEDIUM)),
            )
            // The border is drawn over the widget's edges, so it keeps its 430 px.
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_b(px(t::painted_now(t::RADIUS_MEDIUM)))
                    .border_1()
                    .border_t_0()
                    .border_color(paint(self.colors.input, 1.0)),
            )
            .font_family(crate::controls::interface_font())
            .text_size(px(t::TEXT_UI))
            .child(find_row);
        if let Some(error) = error {
            widget = widget.child(
                div()
                    .text_size(px(t::TEXT_STATUS))
                    .text_color(paint(self.colors.err, 1.0))
                    .child(escaped(&error)),
            );
        }
        if self.find.replace {
            let replace_field = field(
                ids + 1,
                "Replace",
                &self.find.replacement,
                &self.replace_focus,
                window,
            );
            let one = entity.clone();
            let all = entity.clone();
            let replace_one =
                Control::new(Kind::ButtonSmall, ids + 8, "Replace").on_click(move |_, cx| {
                    one.update(cx, |view, cx| {
                        let (query, with) = (view.find.query(), view.find.replacement.clone());
                        view.notice = view.tab_mut().editor.replace_next(&query, &with).err();
                        view.changed(cx);
                    });
                });
            let replace_all =
                Control::new(Kind::ButtonSmall, ids + 9, "Replace all").on_click(move |_, cx| {
                    all.update(cx, |view, cx| {
                        let (query, with) = (view.find.query(), view.find.replacement.clone());
                        view.notice = view.tab_mut().editor.replace_all(&query, &with).err();
                        view.changed(cx);
                    });
                });
            widget = widget.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(t::SPACE_4))
                    .child(div().flex_1().min_w_0().child(self.kit.build(
                        SCREEN,
                        replace_field,
                        window,
                        cx,
                    )))
                    .child(self.kit.build(SCREEN, replace_one, window, cx))
                    .child(self.kit.build(SCREEN, replace_all, window, cx)),
            );
        }
        Some(
            widget
                .child(record.landmark("editor-find", self.slot))
                .into_any_element(),
        )
    }

    /// The tab strip: one tab per open file, then the x that hides the pane at the right end.
    fn tab_strip(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let record = self.kit.record();
        let mut strip = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(t::SPACE_2))
            .h(px(t::EDITOR_TAB_STRIP_HEIGHT))
            .pl(px(t::SPACE_8))
            .pr(px(t::SPACE_6))
            .font_family(crate::controls::interface_font())
            .text_size(px(t::TEXT_UI));
        for (index, tab) in self.tabs.iter().enumerate() {
            let active = index == self.active;
            let name = tab
                .path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| shown_path(&tab.path));
            let name = escaped(&bidi_replaced(&name));
            let unsaved =
                tab.editor.dirty() || (active && self.faults.marker_stays() && self.marker_shown);
            let id = if index == 0 {
                CONTROL_IDS + CONTROLS_EACH * self.slot + 1
            } else {
                MORE_TAB_IDS + 100 * self.slot + index as u32
            };
            let end: AnyElement = if unsaved {
                div()
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(t::EDITOR_TAB_END))
                    .child(
                        div()
                            .relative()
                            .size(px(t::TAB_DOT_SIZE))
                            .rounded_full()
                            .bg(paint(self.colors.foreground, 1.0))
                            .children(active.then(|| record.landmark("editor-unsaved", self.slot))),
                    )
                    .into_any_element()
            } else {
                let closer = cx.entity();
                let close = Control::new(
                    Kind::IconButton,
                    id,
                    format!("Close {}", shown_path(&tab.path)),
                )
                .icon(Icon::Close)
                // Inside the tab: the rulebook's icon button in a row, 24 high.
                .height(t::ICON_BUTTON_INLINE_SIZE)
                .on_click(move |_, cx| closer.update(cx, |this, cx| this.close_tab(index, cx)));
                div()
                    .relative()
                    .flex_none()
                    .child(self.kit.build(SCREEN, close, window, cx))
                    .children(active.then(|| {
                        // Saved: the marker has no width.
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .w(px(0.0))
                            .h(px(0.0))
                            .child(record.landmark("editor-unsaved", self.slot))
                    }))
                    .into_any_element()
            };
            let mut fields = serde_json::Map::new();
            fields.insert("path".into(), json!(shown_path(&tab.path)));
            fields.insert("unsaved".into(), json!(unsaved));
            fields.insert("preview".into(), json!(tab.preview));
            fields.insert("active".into(), json!(active));
            let index_id = self.slot * 100 + index as u32;
            record.set_landmark_fields("editor-tab", index_id, fields);
            // The tab is the kit's own tab control (its fill, ring and label weight), its close button or dot at
            // the end; the landmark around it measures the tab.
            let selecter = cx.entity();
            let mut tab = Control::new(
                Kind::Tab,
                TAB_IDS + 100 * self.slot + index as u32,
                name.clone(),
            );
            // One tab shape: the active tab is marked by its plate alone. The planted `editor-tab-pill-border`
            // keeps the ring round it.
            if !self.faults.is("editor-tab-pill-border") {
                tab = tab.plate_only();
            }
            let tab = tab
                .group(TAB_GROUP)
            .checked(active)
            .trailing(end)
            .on_click(move |_, cx| selecter.update(cx, |this, cx| this.select(index, cx)));
            strip = strip.child(
                div()
                    .relative()
                    .flex_none()
                    .max_w(px(t::EDITOR_TAB_MAX_WIDTH))
                    .child(self.kit.build(SCREEN, tab, window, cx))
                    .child(record.landmark_with_text("editor-tab", index_id, name)),
            );
        }
        let mut fields = serde_json::Map::new();
        fields.insert("active".into(), json!(self.active));
        fields.insert("count".into(), json!(self.tabs.len()));
        // A tab closed since the last frame: its landmark is written absent.
        let count = self.tabs.len() as u32;
        for index in count..self.tabs_drawn.get() {
            record.landmark_absent("editor-tab", self.slot * 100 + index);
        }
        self.tabs_drawn.set(count);
        let hider = cx.entity();
        let hide = Control::new(Kind::IconButton, HIDE_ID + self.slot * 10, "Hide editor")
            .icon(Icon::Close)
            .tooltip("Hide editor")
            .on_click(move |_, cx| {
                hider.update(cx, |this, cx| {
                    // The planted fault `hide-x-closes` closes the pane and its tabs instead.
                    cx.emit(if this.faults.hide_x_closes() {
                        EditorEvent::Closed
                    } else {
                        EditorEvent::Hide
                    });
                });
            });
        strip
            .child(div().flex_1())
            .child(self.kit.build(SCREEN, hide, window, cx))
            .child(edge(
                Edge::Bottom,
                t::hairline(window.scale_factor()),
                paint(self.colors.border, 1.0),
            ))
            .child(record.landmark_with_fields("editor-tabs", self.slot, fields))
            .into_any_element()
    }

    /// The one-line notice under the tabs: a failed save, or the file's state.
    fn notice_line(&self, window: &Window) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(text) = self.notice.clone() else {
            record.set_landmark_text("editor-notice", self.slot, String::new());
            record.landmark_absent("editor-notice", self.slot);
            return None;
        };
        Some(
            div()
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .min_h(px(t::EDITOR_NOTICE_HEIGHT))
                .px(px(t::SPACE_12))
                .py(px(t::SPACE_4))
                .bg(paint(self.colors.card, 1.0))
                .font_family(crate::controls::interface_font())
                .text_size(px(t::EDITOR_BREADCRUMB_TEXT))
                .text_color(paint(self.colors.err, 1.0))
                .child(escaped(&text))
                .child(edge(
                    Edge::Bottom,
                    t::hairline(window.scale_factor()),
                    paint(self.colors.border, 1.0),
                ))
                .child(record.landmark_with_text("editor-notice", self.slot, text))
                .into_any_element(),
        )
    }

    /// The close question under the tabs, while Ctrl+W on an unsaved tab waits for an answer.
    fn close_question(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let index = self.asking_close?;
        let name = self
            .tabs
            .get(index)?
            .path
            .file_name()?
            .to_string_lossy()
            .into_owned();
        let ids = ASK_IDS + 10 * self.slot;
        let mut row = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .min_h(px(t::EDITOR_NOTICE_HEIGHT))
            .px(px(t::SPACE_12))
            .py(px(t::SPACE_4))
            .bg(paint(self.colors.card, 1.0))
            .font_family(crate::controls::interface_font())
            .text_size(px(t::EDITOR_BREADCRUMB_TEXT))
            .text_color(paint(self.colors.foreground, 1.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(escaped(&format!("Save the changes to {name}?"))),
            );
        for (at, label) in ["Save", "Don't save", "Cancel"].into_iter().enumerate() {
            let entity = cx.entity();
            let mut button =
                Control::new(Kind::Button, ids + at as u32, label).on_click(move |_, cx| {
                    entity.update(cx, |this, cx| this.answer_close(at as u8, cx))
                });
            if at == 0 {
                button = button.primary();
            }
            row = row.child(self.kit.build(SCREEN, button, window, cx));
        }
        Some(
            row.child(edge(
                Edge::Bottom,
                t::hairline(window.scale_factor()),
                paint(self.colors.border, 1.0),
            ))
            .into_any_element(),
        )
    }

    /// The editor bar: line and column, indentation, encoding, line endings and the language; a note at its left.
    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.tab();
        let editor = &tab.editor;
        let doc = editor.document();
        let rope = doc.rope();
        let at = editor.primary().min(rope.len_chars());
        let line = rope.char_to_line(at);
        let column = at - rope.line_to_char(line);
        let position = format!("Ln {}, Col {}", line + 1, column + 1);
        let indent = "Spaces: 4".to_owned();
        let eol = if editor.text_newline() == "\r\n" {
            "CRLF"
        } else {
            "LF"
        };
        let language = language_name(editor.language());
        let note = if self.tab().outside {
            "Outside the project: read-only".to_owned()
        } else if doc.read_only() {
            "Not valid UTF-8: read-only".to_owned()
        } else if doc.len_bytes() > self.lsp_hub.borrow().colour_limit() {
            format!(
                "Colours are off for files over {} MiB",
                self.lsp_hub.borrow().settings.syntax_limit_mib
            )
        } else {
            String::new()
        };
        // The language server's newest notice ("Formatting timed out") wins over the file's.
        let note = self
            .outline_note
            .clone()
            .or_else(|| self.lsp.bar_note.clone())
            .unwrap_or(note);
        let items = [
            position.clone(),
            indent.clone(),
            "UTF-8".to_owned(),
            eol.to_owned(),
            language.to_owned(),
        ];
        let mut fields = serde_json::Map::new();
        fields.insert("position".into(), json!(position));
        fields.insert("indent".into(), json!(indent));
        fields.insert("encoding".into(), json!("UTF-8"));
        fields.insert("eol".into(), json!(eol));
        fields.insert("language".into(), json!(language));
        fields.insert("notice".into(), json!(note));
        let record = self.kit.record();
        let mut words: Vec<String> = Vec::new();
        if !note.is_empty() {
            words.push(note.clone());
        }
        words.extend(items.iter().cloned());
        let lsp_items = self.lsp_bar(&mut fields, &mut words, window, cx);
        record.set_landmark_fields("editor-bar", self.slot, fields);
        let mut bar = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(t::SPACE_2))
            .h(px(t::EDITOR_BAR_HEIGHT))
            .px(px(t::SPACE_6))
            .overflow_hidden()
            .whitespace_nowrap()
            .font_family(crate::controls::interface_font())
            .text_size(px(t::TEXT_STATUS))
            .text_color(paint(self.colors.muted_foreground, 1.0));
        if !note.is_empty() {
            bar = bar.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .h(px(t::EDITOR_BAR_ITEM_HEIGHT))
                    .px(px(t::SPACE_6))
                    .child(escaped(&note)),
            );
        }
        bar = bar.child(div().flex_1()).children(lsp_items);
        for (place, text) in items.into_iter().enumerate() {
            let id = BAR_ITEM_IDS + 10 * self.slot + place as u32;
            let control = Control::new(Kind::EditorBarItem, id, text);
            bar = bar.child(self.kit.build(SCREEN, control, window, cx));
        }
        bar.child(edge(
            Edge::Top,
            t::hairline(window.scale_factor()),
            paint(self.colors.border, 1.0),
        ))
        // The bar's text: its message when it has one, else its items.
        .child(record.landmark_with_text(
            "editor-bar",
            self.slot,
            if note.is_empty() {
                words.join(" \u{b7} ")
            } else {
                note.clone()
            },
        ))
        .into_any_element()
    }

    /// The code: the gutter, the lines on screen and the marks column, with the cursors and selections.
    fn code(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let find_widget = self.find_widget(window, cx);
        let goto_widget = self.goto_widget(window, cx);
        let outline_menu = self.outline_menu(window, cx);
        let scale = window.scale_factor();
        let font_size = self.text.size;
        let line = (font_size * self.text.line_height * scale).round().max(1.0) / scale;
        let mut font = gpui::font(self.text.family.clone());
        font.features = FontFeatures::disable_ligatures();
        let font_id = window.text_system().resolve_font(&font);
        let advance = window
            .text_system()
            .advance(font_id, px(font_size), 'm')
            .map_or(font_size * 0.6, |advance| f32::from(advance.width));
        let rows = self.rows();
        let focused = self.focus.is_focused(window);
        let colours = self.syntax;
        let self_colors = self.colors.clone();
        let squiggles = self.squiggles();
        let peek = self.peek_view();
        let error_ink = paint(self.colors.err, 1.0);
        let palette = self.palette.clone();
        // Plain code text: the mockup's --term, a step in from the window's foreground (tokens::CODE_TEXT_MIX).
        let plain = {
            let rgb = |c: Color| [c[0], c[1], c[2]];
            mix(
                rgb(self.colors.background),
                rgb(self.colors.foreground),
                t::CODE_TEXT_MIX,
            )
        };
        let record = self.kit.record();
        let slot = self.slot;
        let layout = self.layout.clone();
        let faults = self.faults;
        let gutter_width = if faults.gutter_short() {
            t::EDITOR_GUTTER_WIDTH - 4.0
        } else {
            t::EDITOR_GUTTER_WIDTH
        };
        let previous = layout.get();
        if previous.line != line || previous.advance != advance {
            layout.set(Layout {
                line,
                advance,
                ..previous
            });
        }
        // The scroll as drawn: a wheel notch or a Page key glides to the new top line, any other move (the cursor
        // kept in view, another tab) is drawn at once. Counted in drawn lines, so folded ones take no room.
        let line_device = (line * scale).round().max(1.0);
        let target = {
            let tab = &self.tabs[self.active];
            tab.folding.visible_index(tab.top) as f32 * line_device
        };
        let glides = std::mem::take(&mut self.glide_next)
            && crate::smooth_scroll::list_glides(faults, window);
        self.glide.to(target, glides);
        let scrolled = self.glide.frame(
            record,
            &format!("editor:{slot}"),
            faults,
            window,
            serde_json::Map::new(),
        );
        let drawn_index = (scrolled / line_device).floor().max(0.0);
        // What is left over of a part-line: the rows are drawn that much higher, on whole device px.
        let part = if self.glide.moving() {
            ((scrolled - drawn_index * line_device).round() / scale).max(0.0)
        } else {
            0.0
        };
        let tab = &mut self.tabs[self.active];
        let doc = tab.editor.document();
        let rope = doc.rope();
        let count = doc.line_count();
        let drawn_top = if self.glide.moving() {
            tab.folding.line_at(drawn_index as usize, count)
        } else {
            tab.top
        };
        let top = tab
            .folding
            .drawn_from(drawn_top.min(count.saturating_sub(1)), false, count);
        // Draw a line more than fits, so a part-line at the bottom is not blank. Before the first layout, as many as
        // the whole window could hold, so the first frame needs no second one.
        let shown_rows = if rows == 0 {
            (f32::from(window.viewport_size().height) / line).ceil() as usize + 1
        } else {
            rows + 1
        };
        // The lines drawn, hidden ones skipped.
        let drawn_numbers: Vec<usize> = {
            let mut numbers = Vec::with_capacity(shown_rows);
            let mut number = top;
            while number < count && numbers.len() < shown_rows {
                numbers.push(number);
                number = match tab.folding.folded_at(number) {
                    Some((_, last)) => last + 1,
                    None => number + 1,
                };
            }
            numbers
        };
        let last = drawn_numbers.last().map_or(top, |&n| n + 1).min(count);
        let primary = tab.editor.primary().min(rope.len_chars());
        let primary_line = rope.char_to_line(primary);
        let selections = tab.editor.selections();
        // Token spans for the lines on screen, as character ranges of each line.
        let start_byte = rope.line_to_byte(top);
        let end_byte = if last < count {
            rope.line_to_byte(last)
        } else {
            rope.len_bytes()
        };
        // The find widget's matches: shaded on screen and marked in the marks column.
        let find_query = (self.find.open && !self.find.query.is_empty()).then(|| self.find.query());
        let (on_screen, all_matches) = match &find_query {
            Some(query) if tab.editor.document().len_bytes() <= FIND_MARKS_LIMIT => {
                let shown = rope.line_to_char(top)..rope.line_to_char(last.min(count - 1));
                let shown_end = if last < count {
                    shown.end
                } else {
                    rope.len_chars()
                };
                (
                    tab.editor
                        .find_matches(query, shown.start..shown_end)
                        .unwrap_or_default(),
                    tab.editor
                        .find_matches(query, 0..rope.len_chars())
                        .unwrap_or_default(),
                )
            }
            _ => (Vec::new(), Vec::new()),
        };
        if faults.editor_full_relayout() {
            // The planted fault: every frame lays out the whole file, not only the lines on screen.
            for number in 0..count {
                std::hint::black_box(DrawnLine::new(&line_content(&tab.editor, number)));
            }
        }
        // No colours for a file over the settings' limit (`editor_syntax_limit_mib`), applied live.
        let coloured = tab.editor.document().len_bytes() <= self.lsp_hub.borrow().colour_limit();
        let spans = match &mut tab.syntax {
            Some(syntax) if coloured => syntax.spans(tab.editor.text(), start_byte..end_byte),
            _ => Vec::new(),
        };
        let mut drawn_lines = Vec::new();
        let mut row_tops = Vec::new();
        let mut cursors = Vec::new();
        let mut selection_record = Vec::new();
        let mut span_record = Vec::new();
        let mut rows_el = Vec::new();
        let mut primary_place: Option<(usize, usize)> = None;
        let tab = &self.tabs[self.active];
        let doc = tab.editor.document();
        let rope = doc.rope();
        for (row, &number) in drawn_numbers.iter().enumerate() {
            // A folded line: its text, the pill, and its range's last line without its leading blanks.
            let folded_to = tab.folding.folded_at(number);
            let own = line_content(&tab.editor, number);
            let content = match folded_to {
                Some((_, end)) => format!(
                    "{own}{FOLD_PILL}{}",
                    line_content(&tab.editor, end).trim_start()
                ),
                None => own.clone(),
            };
            let drawn = if faults.escapes_raw() {
                DrawnLine::raw(&content)
            } else {
                DrawnLine::new(&content)
            };
            let line_start = rope.line_to_char(number);
            // The line's own text: colours and selections stop there, before a folded line's pill.
            let line_len = own.chars().count();
            let line_byte = rope.line_to_byte(number);
            // Token colours as highlights over the drawn text.
            let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
            // The columns no token colours, recorded as plain runs after the coloured ones.
            let mut coloured_columns: Vec<(usize, usize)> = Vec::new();
            for (range, token) in &spans {
                let from = range.start.max(line_byte);
                let to = range.end.min(line_byte + own.len());
                if from >= to {
                    continue;
                }
                let a = rope.byte_to_char(from) - line_start;
                let b = rope.byte_to_char(to) - line_start;
                let colour_of = match token {
                    Token::Keyword => Some(colours.keyword),
                    Token::Function => Some(colours.function),
                    Token::Type => Some(colours.type_),
                    Token::String => Some(colours.string),
                    Token::Number => Some(colours.number),
                    Token::Constant => Some(colours.constant),
                    Token::Comment => Some(colours.comment),
                    Token::Plain => None,
                };
                // Comments use the editor font's italic face (the 2026-11-13 syntax design). Every bundled font but
                // Fira Code ships one; without one the font system picks the nearest face, the upright one.
                let font_style = matches!(token, Token::Comment).then_some(FontStyle::Italic);
                if let Some(rgb) = colour_of {
                    highlights.push((
                        drawn.bytes[a]..drawn.bytes[b],
                        HighlightStyle {
                            color: Some(colour(rgb)),
                            font_style,
                            ..HighlightStyle::default()
                        },
                    ));
                }
                span_record.push(json!([
                    number,
                    drawn.column(a),
                    drawn.column(b),
                    token_name(*token)
                ]));
                coloured_columns.push((drawn.column(a), drawn.column(b)));
            }
            coloured_columns.sort_unstable();
            let mut at = 0;
            let line_end = drawn.column(line_len);
            for (from, to) in coloured_columns.into_iter().chain([(line_end, line_end)]) {
                if from > at {
                    span_record.push(json!([number, at, from, token_name(Token::Plain)]));
                }
                at = at.max(to);
            }
            if folded_to.is_some() {
                highlights.push((
                    drawn.bytes[line_len]..drawn.bytes[line_len + 1],
                    HighlightStyle {
                        color: Some(paint(self_colors.muted_foreground, 1.0)),
                        background_color: Some(paint(self_colors.muted, 1.0)),
                        ..HighlightStyle::default()
                    },
                ));
            }
            highlights.sort_by_key(|(range, _)| range.start);
            let mut text_el = div()
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(line))
                .pl(px(t::EDITOR_TEXT_INSET))
                .overflow_hidden();
            // Selections on this line, the line break counted as one more column when selected.
            for &(anchor, head) in &selections {
                let (start, end) = (anchor.min(head), anchor.max(head));
                if start == end {
                    continue;
                }
                let line_end = line_start + line_len;
                if end <= line_start && !(end == line_start && start < line_start) {
                    continue;
                }
                if start > line_end {
                    continue;
                }
                let a = start.max(line_start) - line_start;
                let b = end.min(line_end) - line_start;
                let mut to = drawn.column(b);
                if end > line_end {
                    to += 1;
                }
                let from = drawn.column(a);
                if to > from {
                    text_el = text_el.child(
                        div()
                            .absolute()
                            .top_0()
                            .h(px(line))
                            .left(px(t::EDITOR_TEXT_INSET + from as f32 * advance))
                            .w(px((to - from) as f32 * advance))
                            .bg(colour(palette.selection)),
                    );
                }
            }
            text_el =
                text_el.child(StyledText::new(drawn.text.clone()).with_highlights(highlights));
            // The input method's composition, underlined at the cursor.
            if let Some(marked) = tab.marked.as_ref().filter(|_| number == primary_line) {
                let column = drawn.column(primary - line_start);
                text_el = text_el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(px(t::EDITOR_TEXT_INSET + column as f32 * advance))
                        .h(px(line))
                        .bg(colour(palette.background))
                        .underline()
                        .child(escaped(marked)),
                );
            }
            // Find matches on this line; the selected one stronger.
            for &(start, end) in &on_screen {
                let line_end = line_start + line_len;
                if end <= line_start || start > line_end {
                    continue;
                }
                let from = drawn.column(start.max(line_start) - line_start);
                let to = drawn.column(end.min(line_end) - line_start);
                let current = selections
                    .iter()
                    .any(|&(a, h)| (a.min(h), a.max(h)) == (start, end));
                if to > from {
                    text_el = text_el.child(
                        div()
                            .absolute()
                            .top_0()
                            .h(px(line))
                            .left(px(t::EDITOR_TEXT_INSET + from as f32 * advance))
                            .w(px((to - from) as f32 * advance))
                            .bg(crate::grid_element::colour_alpha(
                                palette.ansi[3],
                                if current { 0.55 } else { 0.25 },
                            )),
                    );
                }
            }
            // Cursors on this line.
            for &(_, head) in &selections {
                let head_line = rope.char_to_line(head.min(rope.len_chars()));
                if head_line != number {
                    continue;
                }
                let column = drawn.column(head - line_start);
                cursors.push(json!([number, column]));
                if focused && head.min(rope.len_chars()) == primary && primary_place.is_none() {
                    // The primary cursor is drawn over the rows, where it can glide to a new place (below).
                    primary_place = Some((row, column));
                } else if focused {
                    text_el = text_el.child(
                        div()
                            .absolute()
                            .top_0()
                            .h(px(line))
                            .left(px(t::EDITOR_TEXT_INSET + column as f32 * advance))
                            .w(px(t::EDITOR_CURSOR_WIDTH))
                            .bg(colour(palette.cursor)),
                    );
                }
            }
            for &(anchor, head) in selections.iter().filter(|(a, h)| a != h) {
                let (start, end) = (anchor.min(head), anchor.max(head));
                if rope.char_to_line(start) == number || (start < line_start && end > line_start) {
                    let end_line = rope.char_to_line(end.min(rope.len_chars()));
                    let end_drawn = if end_line == number {
                        drawn.column(end - line_start)
                    } else {
                        let end_content = line_content(&tab.editor, end_line);
                        DrawnLine::new(&end_content).column(end - rope.line_to_char(end_line))
                    };
                    if rope.char_to_line(start) == number {
                        selection_record.push(json!([
                            number,
                            drawn.column(start - line_start),
                            end_line,
                            end_drawn
                        ]));
                    }
                }
            }
            let current = number == primary_line;
            let gutter = div()
                .relative()
                .flex_none()
                .flex()
                .items_center()
                .w(px(gutter_width))
                .h(px(line))
                .font_family(crate::controls::interface_font())
                .text_size(px(t::TEXT_UI))
                .text_color(colour(if current { plain } else { colours.gutter }))
                .child(
                    div()
                        .flex_none()
                        .w(px(t::EDITOR_NUMBERS_WIDTH))
                        .flex()
                        .justify_end()
                        .child((number + 1).to_string()),
                )
                .child({
                    // The fold marker: down while open, right while folded; a click folds or unfolds.
                    let mut slot = div()
                        .flex_none()
                        .w(px(t::EDITOR_FOLD_WIDTH))
                        .h(px(line))
                        .flex()
                        .items_center()
                        .justify_center();
                    if let Some(folded) = tab.folding.marker(number) {
                        let icon = if folded {
                            Icon::ChevronRight
                        } else {
                            Icon::ChevronDown
                        };
                        slot = slot
                            .cursor(CursorStyle::PointingHand)
                            .child(
                                gpui::svg()
                                    .data(icon.svg())
                                    .size(px(t::EDITOR_FOLD_ICON))
                                    .text_color(paint(self_colors.muted_foreground, 1.0)),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                    this.tab_mut().folding.toggle(number);
                                    this.cursor_to_drawn();
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            );
                    }
                    slot
                });
            // A problem's squiggle under its columns: errors in the error colour, the rest in ANSI yellow.
            for &(_, start, end, severity) in squiggles.iter().filter(|s| s.0 == number) {
                let (from, to) = (
                    drawn.column(start),
                    drawn.column(end).max(drawn.column(start) + 1),
                );
                let ink = if severity == "error" {
                    error_ink
                } else {
                    colour(palette.ansi[3])
                };
                text_el = text_el.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left(px(t::EDITOR_TEXT_INSET + from as f32 * advance))
                        .w(px((to - from) as f32 * advance))
                        .h(px(t::EDITOR_SQUIGGLE_HEIGHT))
                        .bg(ink),
                );
            }
            let mut row_el = div()
                .relative()
                .flex_none()
                .flex()
                .h(px(line))
                .whitespace_nowrap()
                .child(gutter)
                .child(text_el);
            if current {
                row_el = row_el.bg(colour(colours.current_line));
            }
            rows_el.push(row_el);
            drawn_lines.push(drawn.text);
            row_tops.push(row);
        }
        let text_bounds = layout.get().bounds;
        let tops: Vec<i64> = row_tops
            .iter()
            .map(|&row| {
                // Device px below the text area's top, which is the editor-text landmark's box: each row's top
                // in the window less the box's, both rounded as drawn.
                text_bounds.map_or(0, |bounds| {
                    let top = f32::from(bounds.origin.y);
                    ((top + t::EDITOR_CODE_TOP + row as f32 * line - part) * scale).round() as i64
                        - (top * scale).round() as i64
                })
            })
            .collect();
        let left = text_bounds.map_or(0, |bounds| {
            ((f32::from(bounds.origin.x) + t::EDITOR_TEXT_INSET) * scale).round() as i64
        });
        let marked = tab.marked.clone().unwrap_or_default();
        self.frames += 1;
        let mut fields = serde_json::Map::new();
        fields.insert("first".into(), json!(top));
        fields.insert("line_height".into(), json!(line * scale));
        fields.insert("lines".into(), Value::from(drawn_lines.clone()));
        fields.insert("row_tops".into(), json!(tops));
        fields.insert("left".into(), json!(left));
        fields.insert("advance".into(), json!(advance * scale));
        fields.insert("cursors".into(), Value::from(cursors));
        fields.insert("selections".into(), Value::from(selection_record));
        fields.insert("marked".into(), json!(marked));
        let coloured_spans = span_record
            .iter()
            .filter(|span| span.get(3).and_then(Value::as_str) != Some(token_name(Token::Plain)))
            .count();
        fields.insert("spans".into(), Value::from(span_record));
        let squiggle_record: Vec<Value> = squiggles
            .iter()
            .map(|&(line, start, end, severity)| json!([line, start, end, severity]))
            .collect();
        fields.insert("squiggles".into(), Value::from(squiggle_record));
        fields.insert("frame".into(), json!(self.frames));
        fields.insert("keys".into(), json!(self.keys));
        record.set_landmark_fields("editor-text", slot, fields);
        let mut gutter_fields = serde_json::Map::new();
        gutter_fields.insert("git".into(), self.git_record());
        let git_bars = self.git_bars(&drawn_numbers, line, t::EDITOR_CODE_TOP - part);
        let bars_record: Vec<Value> = git_bars.iter().map(|bar| bar.record(scale)).collect();
        gutter_fields.insert("git_bars".into(), Value::from(bars_record));
        // Widths in device px, as the record writes every box.
        gutter_fields.insert("git_bar".into(), json!(t::EDITOR_GIT_BAR_WIDTH * scale));
        gutter_fields.insert("numbers".into(), json!(t::EDITOR_NUMBERS_WIDTH * scale));
        gutter_fields.insert("fold".into(), json!(t::EDITOR_FOLD_WIDTH * scale));
        record.set_landmark_fields("editor-gutter", slot, gutter_fields);
        // The folds: every range, the folded ones and the lines drawn, all from 1.
        let folding = &self.tabs[self.active].folding;
        let one = |list: Vec<(usize, usize)>| -> Value {
            list.into_iter()
                .map(|(first, last)| json!([first + 1, last + 1]))
                .collect::<Vec<_>>()
                .into()
        };
        let mut fold_fields = serde_json::Map::new();
        fold_fields.insert("ranges".into(), one(folding.ranges().to_vec()));
        fold_fields.insert("folded".into(), one(folding.folded()));
        fold_fields.insert(
            "visible".into(),
            json!(drawn_numbers.iter().map(|n| n + 1).collect::<Vec<_>>()),
        );
        record.set_landmark_fields("editor-folds", slot, fold_fields);
        // Marks: one per line holding a find match, at its place in the column.
        let marks_height = text_bounds.map_or(0.0, |b| f32::from(b.size.height));
        let marks_top = text_bounds.map_or(0.0, |b| f32::from(b.origin.y));
        let mut mark_lines: Vec<usize> = all_matches
            .iter()
            .map(|&(start, _)| rope.char_to_line(start))
            .collect();
        mark_lines.dedup();
        let mut mark_record: Vec<Value> = mark_lines
            .iter()
            .map(|&l| {
                let y = marks_top + marks_height * l as f32 / count.max(1) as f32;
                json!({"kind": "find", "line": l + 1, "top": (y * scale).round() as i64})
            })
            .collect();
        mark_record.extend(self.git_mark_records(marks_top, marks_height, count, scale));
        mark_record.extend(self.problem_marks(marks_top, marks_height, count, scale));
        let mut marks_fields = serde_json::Map::new();
        marks_fields.insert("marks".into(), Value::from(mark_record));
        record.set_landmark_fields("editor-marks", slot, marks_fields);
        // The view's band in the marks column: where the screen sits in the file.
        let band_top = top as f32 / count.max(1) as f32;
        let band_height = (rows.max(1) as f32 / count.max(1) as f32).min(1.0);
        let marks = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(t::EDITOR_MARKS_WIDTH))
            .child(edge(
                Edge::Left,
                t::hairline(scale),
                paint(self.colors.border, 1.0),
            ))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(gpui::relative(band_top))
                    .h(gpui::relative(band_height))
                    .bg(paint(self.colors.accent, 1.0)),
            )
            .children(mark_lines.iter().map(|&l| {
                div()
                    .absolute()
                    .left(px(t::EDITOR_MARK_LEFT))
                    .right(px(t::EDITOR_MARK_RIGHT))
                    .top(gpui::relative(l as f32 / count.max(1) as f32))
                    .h(px(t::EDITOR_MARK_HEIGHT))
                    .rounded(px(t::EDITOR_MARK_RADIUS))
                    .bg(colour(palette.ansi[3]))
            }))
            .children(self.git_ticks(count))
            .children(self.problem_ticks(count))
            .child(record.landmark("editor-marks", slot));
        // The primary cursor glides to a new place after a click or a jump.
        let caret = primary_place.map(|(row, column)| {
            let x = gutter_width + t::EDITOR_TEXT_INSET + column as f32 * advance;
            // The caret is placed in the rows' own box, which starts below the code's top padding and moves with
            // the rows while they glide, so its top is the row's alone. The planted `editor-caret-off-row` adds the
            // padding again, drawing the caret that much below its row.
            let y = if self.faults.is("editor-caret-off-row") {
                t::EDITOR_CODE_TOP + row as f32 * line
            } else {
                row as f32 * line
            };
            let key = format!("editor:{slot}");
            let ((x, y), _) = self.kit.caret(&key, ((x, y), advance), None, window);
            let whole = |value: f32| (value * scale).round() / scale;
            div()
                .absolute()
                .left(px(whole(x)))
                .top(px(whole(y)))
                .h(px(line))
                .w(px(t::EDITOR_CURSOR_WIDTH))
                .bg(colour(palette.cursor))
                .child(record.motion_place("caret", key))
        });
        let entity = cx.entity();
        let focus = self.focus.clone();
        let keep = layout.clone();
        let view = entity.clone();
        let text_area = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(gutter_width))
            .right(px(t::EDITOR_MARKS_WIDTH))
            .children(peek)
            .child(record.landmark_with_fields("editor-spans", slot, {
                let mut fields = serde_json::Map::new();
                fields.insert("count".into(), json!(coloured_spans));
                fields
            }))
            .child(
                canvas(
                    move |bounds, window, _| {
                        let now = keep.get();
                        if now.bounds != Some(bounds) {
                            // This frame's lines were counted for the size before (a notice above the code came or
                            // went, the window was resized): draw once more with this one.
                            if !faults.is("editor-size-waits") {
                                let view = view.clone();
                                window.on_next_frame(move |_, cx| view.update(cx, |_, cx| cx.notify()));
                            }
                            keep.set(Layout {
                                bounds: Some(bounds),
                                ..now
                            });
                        }
                    },
                    move |bounds, (), window, cx| {
                        window.handle_input(
                            &focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                    },
                )
                .size_full(),
            )
            .child(record.landmark("editor-text", slot));
        let gutter_mark = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(px(gutter_width))
            .children(self.git_bar(&git_bars))
            .child(record.landmark("editor-gutter", slot))
            .child(record.landmark("editor-folds", slot));
        // A view laid out for the first time draws once more when it knows its size, so the record's positions (and
        // the scrolling, which needs the rows) come from a laid-out frame.
        // The planted fault `blink-redraws-all`: every frame asks for the next, as a blink drawn by redrawing would.
        if rows == 0 || text_bounds.is_none() || faults.blink_redraws_all() {
            window.request_animation_frame();
        }
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .pt(px(t::EDITOR_CODE_TOP))
            .pr(px(t::EDITOR_MARKS_WIDTH))
            .font(font)
            .text_size(px(font_size))
            .line_height(px(line))
            .text_color(colour(plain))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .child(
                div()
                    .relative()
                    .top(px(-part))
                    .children(rows_el)
                    .children(caret),
            )
            .child(gutter_mark)
            .child(text_area)
            .child(marks)
            .children(find_widget)
            .children(goto_widget)
            .children(outline_menu)
            .into_any_element()
    }
}

/// A line's content as the editor holds it: no line break, and no CR before it.
fn line_content(editor: &Editor, line: usize) -> String {
    let Some(slice) = editor.document().line(line) else {
        return String::new();
    };
    let mut text = slice.to_string();
    if text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') {
            text.pop();
        }
    }
    text
}

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.lsp_attach(cx);
        let strip = self.tab_strip(window, cx);
        let notice = self
            .close_question(window, cx)
            .or_else(|| self.disk_bar(window, cx))
            .or_else(|| self.notice_line(window));
        let review = self.review_rows(window, cx);
        let lsp_notice = self.lsp_notice(window, cx);
        let crumbs = self.breadcrumb(window, cx);
        let code = self.code(window, cx);
        let problems = self.problems_drawer(window, cx);
        let bar = self.bar(window, cx);
        let popups = match self.caret_point() {
            Some((caret, line)) => self.lsp_popups(caret, line, window, cx),
            None => Vec::new(),
        };
        let mut fields = serde_json::Map::new();
        fields.insert("path".into(), json!(shown_path(&self.tab().path)));
        fields.insert(
            "language".into(),
            json!(language_name(self.tab().editor.language())),
        );
        fields.insert(
            "read_only".into(),
            json!(self.tab().editor.document().read_only()),
        );
        self.kit
            .record()
            .set_landmark_fields("editor-pane", self.slot, fields);
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .key_context("Editor")
            .on_key_down(cx.listener(Self::on_key_down))
            .child(strip)
            .children(notice)
            .children(review)
            .children(lsp_notice)
            .child(crumbs)
            .child(code)
            .children(problems)
            .child(bar)
            .children(popups)
    }
}

impl EntityInputHandler for EditorView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let rope = self.tab().editor.document().rope();
        let total = rope.len_utf16_cu();
        let range = range.start.min(total)..range.end.min(total);
        *adjusted = Some(range.clone());
        let start = rope.utf16_cu_to_char(range.start);
        let end = rope.utf16_cu_to_char(range.end);
        Some(rope.slice(start..end).to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let editor = &self.tab().editor;
        let rope = editor.document().rope();
        let (anchor, head) = *editor.selections().last()?;
        let (start, end) = (anchor.min(head), anchor.max(head));
        Some(UTF16Selection {
            range: rope.char_to_utf16_cu(start)..rope.char_to_utf16_cu(end),
            reversed: head < anchor,
        })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let tab = self.tab();
        let marked = tab.marked.as_ref()?;
        let rope = tab.editor.document().rope();
        let at = rope.char_to_utf16_cu(tab.editor.primary().min(rope.len_chars()));
        Some(at..at + marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.tab_mut().marked.take().is_some() {
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Committed text from a key or the input method; the rename field takes it while it is open.
        if self.lsp_takes_text(text, cx) {
            return;
        }
        self.trace.borrow_mut().key_event();
        self.keys += 1;
        self.notice = None;
        let tab = self.tab_mut();
        let composing = tab.marked.take().is_some();
        if let Some(range) = range.filter(|_| !composing) {
            let rope = tab.editor.document().rope();
            let total = rope.len_utf16_cu();
            let start = rope.utf16_cu_to_char(range.start.min(total));
            let end = rope.utf16_cu_to_char(range.end.min(total));
            if tab.editor.selections() != [(start, end)] && start != end {
                tab.editor.set_selections(&[(start, end)]);
            }
        }
        tab.editor.insert_text(text);
        self.changed(cx);
        self.lsp_typed(text);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range: Option<Range<usize>>,
        new_text: &str,
        _new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stub = self.faults.ime_stub();
        let tab = self.tab_mut();
        // The planted fault `ime-stub`: composing text is never shown.
        tab.marked = (!new_text.is_empty() && !stub).then(|| new_text.to_owned());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.get();
        let tab = self.tab();
        let rope = tab.editor.document().rope();
        let at = rope.utf16_cu_to_char(range_utf16.start.min(rope.len_utf16_cu()));
        let line = rope.char_to_line(at);
        if tab.folding.hidden(line) {
            return None;
        }
        let row = tab
            .folding
            .visible_index(line)
            .checked_sub(tab.folding.visible_index(tab.top))?;
        let content = line_content(&tab.editor, line);
        let column = DrawnLine::new(&content).column(at - rope.line_to_char(line));
        let origin = element_bounds.origin
            + point(
                px(t::EDITOR_TEXT_INSET + column as f32 * layout.advance),
                px(t::EDITOR_CODE_TOP + row as f32 * layout.line),
            );
        Some(Bounds::new(
            origin,
            size(px(layout.advance), px(layout.line)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let at = self.index_at(point)?;
        let rope = self.tab().editor.document().rope();
        Some(rope.char_to_utf16_cu(at))
    }
}

impl gpui::Focusable for EditorView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphite_dark_gives_the_editor_colours() {
        // Worked out from assets/themes/graphite-dark.json (background #141414, muted #a3a3a3, ANSI 1 #f0716a,
        // ANSI 3 #e2b64f), in Python: comment (115, 115, 115) = #737373 and line numbers (82, 82, 82) = #525252
        // (Y70 B), number (232, 154, 90).
        let theme = boltty_state::themes::builtin("graphite-dark").expect("a bundled theme");
        let colors = syntax_colors(&theme);
        assert_eq!(colors.comment, [115, 115, 115]);
        assert_eq!(colors.gutter, [82, 82, 82]);
        assert_eq!(colors.number, [232, 154, 90]);
    }

    #[test]
    fn home_paths_are_shortened() {
        let home = boltty_core::platform::home_dir().expect("the test runs with a home folder");
        assert_eq!(shown_path(&home.join("x/y.rs")), "~/x/y.rs");
        assert_eq!(shown_path(Path::new("/etc/hosts")), "/etc/hosts");
    }

    #[test]
    fn control_characters_are_drawn_as_symbols() {
        // The escapes corpus line, as W4 expects it drawn.
        let line = DrawnLine::new("a\u{1b}[2Jb\u{7}c\u{1b}]52;c;cGF3bmVk\u{7}d\u{202e}e");
        assert_eq!(
            line.text,
            "a\u{241b}[2Jb\u{2407}c\u{241b}]52;c;cGF3bmVk\u{2407}d<U+202E>e"
        );
        let tabbed = DrawnLine::new("\tx");
        assert_eq!(tabbed.text, "    x");
        assert_eq!(tabbed.column(1), 4);
    }
}
