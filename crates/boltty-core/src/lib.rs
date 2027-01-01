//! Terminal state, command transcripts, and Linux platform lifecycle.
mod engine;
pub mod faults;
mod mask_count;
mod parse_count;
mod iterm;
pub mod handover;
pub mod history;
pub mod instance;
pub mod logs;
mod kitty;
pub mod layout;
pub mod platform;
pub mod program_resume;
pub mod project;
pub mod rows;
mod session;
pub mod shell;
pub mod shell_quote;
pub mod tab_name;
mod terminal;
pub(crate) use engine::{Command, Tab};
pub use engine::{CoreError, Engine, PANE_OPS, set_request_client, set_request_connection, set_request_owner, stored_secrets};
pub use engine::handover::Handover;
pub use engine::history_memory::HistoryMemory;
pub use engine::restore_support::{self, PaneFacts};
pub use engine::kept_output::{FINISHED_OUTPUT_MIB, SHELL_OUTPUT_MIB};
pub use engine::sessions::{
    MAX_TERMINALS_CAP, MAX_TERMINALS_FLOOR, PaneCommands, SCROLLBACK_CAP, SessionList, SessionNames, SessionSettings,
    SharedPaneSize,
    plain_name, value_key, value_text,
};
pub const POST_AI_REASON: &str = "agents are off (AI features are turned off)";
use serde::{Deserialize, Serialize};
pub use session::{OWN_GROUP, Workspace, WorkspaceGroup, valid_place};
pub use engine::parcels::{PARCEL_MOST, PARCEL_PIECE, parcel_piece};
pub use engine::window_groups::RestoredWindow;
/// Original SGR colour selection, before inverse-video swaps foreground/background.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorSource { Default, Indexed(u8), Truecolor }
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CellColorSource {
    pub fg: ColorSource,
    pub bg: ColorSource,
    #[serde(default)]
    pub inverse: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cell {
    pub ch: char,
    pub fg: [u8; 3],
    pub bg: [u8; 3],
    /// Optional presentation provenance; legacy readers continue using fg/bg.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_source: Option<CellColorSource>,
    /// Attributes the renderer draws: the STYLE_* bits below.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub style: u8,
}
/// SGR 1: drawn with the bold face (colour unchanged; bold is not bright).
pub const STYLE_BOLD: u8 = 1;
/// SGR 2: drawn with reduced contrast against the background.
pub const STYLE_FAINT: u8 = 2;
/// Drawn with the italic face (editor comments; the terminal does not set it).
pub const STYLE_ITALIC: u8 = 4;
/// SGR 4 (and 4:4, 4:5, the dotted and dashed underlines): one underline under the cell.
pub const STYLE_UNDERLINE: u8 = 8;
/// SGR 21 or 4:2: a double underline.
pub const STYLE_DOUBLE_UNDERLINE: u8 = 16;
/// SGR 4:3: a curly underline.
pub const STYLE_UNDERCURL: u8 = 32;
/// SGR 9: a line through the cell.
pub const STYLE_STRIKEOUT: u8 = 64;
/// SGR 3 from a program. Kept apart from STYLE_ITALIC, which the editor sets, so today's window keeps drawing
/// terminal text upright while a renderer that reads this bit can draw it italic.
pub const STYLE_TERMINAL_ITALIC: u8 = 128;
fn is_zero(value: &u8) -> bool { *value == 0 }
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TerminalSnapshot {
    pub rows: usize,
    pub cols: usize,
    pub cells: Vec<Cell>,
    pub cursor: Option<(usize, usize)>,
    pub images: Vec<ImagePlacement>,
    /// DECCKM (ESC[?1h): cursor keys send ESC O x instead of ESC [ x.
    #[serde(default)]
    pub app_cursor: bool,
    /// Mouse, focus and paste modes the program turned on (MODE_* bits).
    #[serde(default, skip_serializing_if = "is_zero32")]
    pub modes: u32,
    /// Scrollback lines above the screen, and how many of them the view is scrolled back.
    /// Row r of the view is line `history - display_offset + r` counted from the oldest line.
    #[serde(default)]
    pub history: usize,
    #[serde(default)]
    pub display_offset: usize,
    /// View rows whose line goes on in the next row (soft wrap).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrapped: Vec<usize>,
    /// The cursor shape the program asked for (DECSCUSR): CURSOR_BLOCK, CURSOR_UNDERLINE or CURSOR_BAR.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cursor_shape: u8,
    /// How the program asked for keys to be sent (extended keys); None while it asked for nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<Keyboard>,
}
/// The key encodings a program in a terminal asked for: Kitty's keyboard protocol flags that apply (1 disambiguate,
/// 8 all keys as escape codes) and xterm's modifyOtherKeys level (0, 1 or 2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keyboard {
    pub kitty: u8,
    pub modify_other_keys: u8,
}
/// DECSCUSR 0 to 2, and the default: a filled block.
pub const CURSOR_BLOCK: u8 = 0;
/// DECSCUSR 3 and 4: an underline.
pub const CURSOR_UNDERLINE: u8 = 1;
/// DECSCUSR 5 and 6: a vertical bar.
pub const CURSOR_BAR: u8 = 2;
fn is_zero32(value: &u32) -> bool { *value == 0 }
/// ESC[?1000h: report button presses and releases.
pub const MODE_MOUSE_CLICK: u32 = 1;
/// ESC[?1002h: also report motion while a button is held.
pub const MODE_MOUSE_DRAG: u32 = 1 << 1;
/// ESC[?1003h: report all motion.
pub const MODE_MOUSE_MOTION: u32 = 1 << 2;
/// ESC[?1006h: SGR report encoding.
pub const MODE_MOUSE_SGR: u32 = 1 << 3;
/// ESC[?1005h: UTF-8 report encoding.
pub const MODE_MOUSE_UTF8: u32 = 1 << 4;
/// ESC[?1007h (on by default): the wheel sends cursor keys on the alternate screen.
pub const MODE_ALTERNATE_SCROLL: u32 = 1 << 5;
/// ESC[?1004h: report window focus in and out.
pub const MODE_FOCUS: u32 = 1 << 6;
/// ESC[?1049h and friends: the alternate screen is shown.
pub const MODE_ALT_SCREEN: u32 = 1 << 7;
/// ESC[?2004h: bracketed paste.
pub const MODE_BRACKETED_PASTE: u32 = 1 << 8;
/// Any of the three mouse reporting modes.
pub const MODE_MOUSE_REPORT: u32 = MODE_MOUSE_CLICK | MODE_MOUSE_DRAG | MODE_MOUSE_MOTION;
/// Stable FNV-1a hash of one row of cells, shared by the session server and its
/// windows so a window can name the rows it already holds.
pub fn row_hash(cells: &[Cell]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |byte: u8| {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    };
    for cell in cells {
        for byte in (cell.ch as u32).to_le_bytes() { eat(byte); }
        for byte in cell.fg.iter().chain(&cell.bg) { eat(*byte); }
        match cell.color_source {
            None => eat(0),
            Some(source) => {
                eat(1);
                for side in [source.fg, source.bg] {
                    match side {
                        ColorSource::Default => eat(0),
                        ColorSource::Indexed(n) => { eat(1); eat(n); }
                        ColorSource::Truecolor => eat(2),
                    }
                }
                eat(u8::from(source.inverse));
            }
        }
        eat(cell.style);
    }
    hash
}
/// An immutable image and its terminal-local placement and viewport clip, in cells.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImagePlacement {
    pub image_id: u32,
    pub placement_id: u32,
    pub x: usize,
    pub y: usize,
    pub cols: usize,
    pub rows: usize,
    pub width: u32,
    pub height: u32,
    pub image_key: u64,
    #[serde(skip)]
    pub rgba: std::sync::Arc<Vec<u8>>,
    pub clip_x: usize,
    pub clip_y: usize,
    pub clip_cols: usize,
    pub clip_rows: usize,
    /// The drawn size in logical pixels, for an image sized in pixels (iTerm2); zero fills its cells.
    #[serde(default)]
    pub px_width: f32,
    #[serde(default)]
    pub px_height: f32,
}

/// Feed real terminal/parser state without a PTY, preserving chunk boundaries.
pub fn snapshot_from_chunks(
    rows: usize,
    cols: usize,
    chunks: &[&[u8]],
) -> Result<TerminalSnapshot, CoreError> {
    if rows == 0 || cols == 0 || rows > 1000 || cols > 1000 || rows * cols > 250000 {
        return Err(CoreError {
            code: "invalid_size".into(),
            message: "invalid terminal dimensions".into(),
        });
    }
    let mut terminal = terminal::Terminal::new(rows, cols);
    for chunk in chunks {
        terminal.feed("", chunk);
    }
    Ok(terminal.snapshot())
}
pub fn text_fixture() -> TerminalSnapshot {
    terminal::fixture()
}
