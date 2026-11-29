//! The terminal grid as a gpui-ce element, drawn Zed's way: everything is rebuilt in each prepaint from the
//! latest snapshot (merged background rectangles, one shaped line per run, box and block characters as
//! rectangles, then selection and cursor), and every cell edge sits on a whole device pixel.

use std::{cell::Cell as Shared, rc::Rc, sync::Arc};

use boltty_core::{
    CURSOR_BAR, CURSOR_UNDERLINE, Cell, STYLE_BOLD, STYLE_DOUBLE_UNDERLINE, STYLE_FAINT,
    STYLE_STRIKEOUT, STYLE_TERMINAL_ITALIC, STYLE_UNDERCURL, STYLE_UNDERLINE, TerminalSnapshot,
};
use gpui::{
    App, Bounds, ContentMask, Context, Element, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Font, FontFallbacks, FontStyle, FontWeight, GlobalElementId,
    Hsla, InspectorElementId, IntoElement, LayoutId, PaintQuad, Pixels, SharedString,
    StrikethroughStyle, Style, TextAlign, TextRun, Window, point, px, relative, rgb_to_hsla, rgba,
    size,
};

use crate::{
    cells::{self, LayoutCell, Underline},
    glyphs::{self, CellBox},
    palette::Palette,
    pane::TerminalPane,
};

/// Space between the window edge and the grid on every side, in logical pixels.
pub const PANE_PADDING: f32 = 12.0;

/// Where the grid sits, in device pixels; kept by the pane for turning pointer positions into cells.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub scale: f32,
    pub origin_x: f32,
    pub origin_y: f32,
    pub cell_width: f32,
    pub line_height: f32,
    /// The regular font's ascent: every row's baseline lies this far below the row's top, to the nearest
    /// device pixel, where gpui-ce's own line layout puts it.
    pub ascent: f32,
    pub rows: usize,
    pub cols: usize,
    /// The pane's whole width and height, padding included.
    pub pane_width: f32,
    pub pane_height: f32,
}

impl Metrics {
    /// The cell under a point in logical pixels, and whether it is over the cell's right half.
    pub fn cell_at(&self, x: Pixels, y: Pixels) -> (usize, usize, bool) {
        let dx = (f32::from(x) * self.scale - self.origin_x).max(0.0);
        let dy = (f32::from(y) * self.scale - self.origin_y).max(0.0);
        let col = (dx / self.cell_width) as usize;
        let row = (dy / self.line_height) as usize;
        let right = dx - col as f32 * self.cell_width > self.cell_width / 2.0;
        (
            row.min(self.rows.saturating_sub(1)),
            col.min(self.cols.saturating_sub(1)),
            right,
        )
    }

    /// The first device pixel of a column: the first pixel whose centre lies inside the cell, so neighbouring
    /// cells share their edge and a cell covers exactly the pixels it would cover on paper.
    fn x(&self, col: usize) -> f32 {
        (self.origin_x + col as f32 * self.cell_width - 0.5).ceil()
    }

    fn logical(&self, device: f32) -> Pixels {
        px(device / self.scale)
    }
}

/// The font the pane draws with, read from the config.
#[derive(Clone, PartialEq)]
pub struct TextSettings {
    pub family: SharedString,
    /// Logical pixels.
    pub size: f32,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
    /// The cell's width as a multiple of the font's advance (the config's `cell_width_scale`): wider cells space
    /// the letters out, as in Ptyxis.
    pub width_scale: f32,
    /// Faces tried, in order, for a character the family lacks (the system monospace, symbol fonts).
    pub fallbacks: Arc<Vec<String>>,
    /// Whether a character no face of the list has is looked up in fontconfig (`font_fallback::family_for`).
    pub glyph_fallback: bool,
    /// Programming ligatures (`font_ligatures`): the font's own `liga` and `calt`. A ligature's glyphs keep one cell
    /// each, as a monospace font draws them, so the grid and the cursor never move.
    pub ligatures: bool,
}

/// The planted faults, read once: the grid asks for them for every run of every frame.
fn faults() -> crate::control_record::Faults {
    static FAULTS: std::sync::OnceLock<crate::control_record::Faults> = std::sync::OnceLock::new();
    *FAULTS.get_or_init(crate::control_record::Faults::from_environment)
}

/// Character pairs the coding fonts join into one ligature: the planted cursor and selection faults widen to the
/// whole pair, as a renderer that treats a ligature as one cluster would.
const LIGATURE_PAIRS: &[[char; 2]] = &[
    ['-', '>'],
    ['!', '='],
    ['=', '>'],
    ['=', '='],
    ['<', '='],
    ['>', '='],
    ['<', '-'],
];

/// What owns a grid: it takes the keyboard's text through the input handler, and hears the grid's size in cells
/// each time the grid is laid out.
pub trait GridOwner: EntityInputHandler {
    fn fit(&mut self, rows: usize, cols: usize, cx: &mut Context<Self>);
}

pub struct GridElement<V: GridOwner = TerminalPane> {
    pub pane: Entity<V>,
    pub snapshot: Option<Arc<TerminalSnapshot>>,
    pub palette: Palette,
    pub text: TextSettings,
    pub selection: Vec<(usize, usize, usize)>,
    /// The find bar's matches: row, first and end column, and fill.
    pub found: Vec<(usize, usize, usize, [u8; 3])>,
    pub focus: FocusHandle,
    pub metrics: Rc<Shared<Metrics>>,
    /// False while another place (the command input) has the caret.
    pub show_cursor: bool,
    /// Each row's top in device pixels below the grid's origin, when rows have space between command blocks;
    /// None for the plain grid.
    pub tops: Option<Rc<[f32]>>,
    /// The pane's inline images and how to draw them; None where a grid has none (the editor).
    pub images: Option<crate::images::ImageLook>,
}

struct SnapshotCell<'a> {
    cell: &'a Cell,
    palette: &'a Palette,
}

impl LayoutCell for SnapshotCell<'_> {
    fn character(&self) -> char {
        self.cell.ch
    }
    fn foreground(&self) -> [u8; 3] {
        let (fg, bg, _) = self.palette.resolve(self.cell);
        // Faint text (SGR 2) is drawn halfway between its colour and the background.
        if self.cell.style & STYLE_FAINT != 0 {
            std::array::from_fn(|i| fg[i] / 2 + bg[i] / 2)
        } else {
            fg
        }
    }
    fn background(&self) -> [u8; 3] {
        self.palette.resolve(self.cell).1
    }
    fn default_background(&self) -> bool {
        self.palette.resolve(self.cell).2
    }
    fn style(&self) -> cells::Style {
        let style = self.cell.style;
        let underline = if style & STYLE_UNDERCURL != 0 {
            Underline::Curly
        } else if style & STYLE_DOUBLE_UNDERLINE != 0 {
            Underline::Double
        } else if style & STYLE_UNDERLINE != 0 {
            Underline::Single
        } else {
            Underline::None
        };
        cells::Style {
            bold: style & STYLE_BOLD != 0,
            faint: style & STYLE_FAINT != 0,
            italic: style & STYLE_TERMINAL_ITALIC != 0,
            underline,
            strikeout: style & STYLE_STRIKEOUT != 0,
        }
    }
}

pub fn colour(value: [u8; 3]) -> Hsla {
    rgb_to_hsla(rgba(
        u32::from(value[0]) << 24 | u32::from(value[1]) << 16 | u32::from(value[2]) << 8 | 0xff,
    ))
}

fn filled(bounds: Bounds<Pixels>, colour: Hsla) -> PaintQuad {
    PaintQuad::new(bounds).background(colour)
}

pub fn colour_alpha(value: [u8; 3], alpha: f32) -> Hsla {
    let mut c = colour(value);
    c.alpha = alpha;
    c
}

impl<V: GridOwner> IntoElement for GridElement<V> {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl<V: GridOwner> Element for GridElement<V> {
    type RequestLayoutState = ();
    type PrepaintState = Option<cells::GridLayout>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let metrics = self.measure(bounds, window);
        self.metrics.set(metrics);
        let (rows, cols) = (metrics.rows, metrics.cols);
        self.pane.update(cx, |pane, cx| pane.fit(rows, cols, cx));
        let snapshot = self.snapshot.as_ref()?;
        let shown: Vec<SnapshotCell> = snapshot
            .cells
            .iter()
            .map(|cell| SnapshotCell {
                cell,
                palette: &self.palette,
            })
            .collect();
        Some(cells::layout_grid(&shown, snapshot.rows, snapshot.cols))
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        layout: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let m = self.metrics.get();
        // The pane around the grid paints the terminal background, with its rounded corners.
        window.handle_input(
            &self.focus,
            ElementInputHandler::new(bounds, self.pane.clone()),
            cx,
        );
        let Some(layout) = layout.as_ref() else {
            return;
        };
        // Rows lifted above the first row (to keep the newest one in view) stay under the pane's top padding.
        let clip = Bounds::new(
            point(bounds.origin.x, m.logical(m.origin_y)),
            size(
                bounds.size.width,
                m.logical(
                    (m.pane_height - m.origin_y + (f32::from(bounds.origin.y) * m.scale).floor())
                        .max(0.0),
                ),
            ),
        );
        window.with_content_mask(
            Some(ContentMask {
                bounds: clip,
                fade_out: gpui::Edges::default(),
            }),
            |window| {
                self.paint_grid(layout, m, window, cx);
                self.paint_images(m, window);
            },
        );
    }
}

impl<V: GridOwner> GridElement<V> {
    /// The snapshot's images over the grid, each at its cells (or its own size in pixels, for an iTerm2 image sized
    /// so), an image whose top rows are above the view cut at the grid's top. Images no placement shows any more
    /// leave the window's sprite atlas.
    fn paint_images(&self, m: Metrics, window: &mut Window) {
        let Some(look) = &self.images else {
            return;
        };
        let placements = if look.hidden {
            &[][..]
        } else {
            self.snapshot
                .as_ref()
                .map_or(&[][..], |snapshot| snapshot.images.as_slice())
        };
        let mut cache = look.cache.borrow_mut();
        let mut shown = std::collections::HashSet::new();
        let grid = Bounds::new(
            point(m.logical(m.origin_x), m.logical(m.origin_y)),
            size(
                m.logical(m.x(m.cols) - m.origin_x),
                m.logical(self.row_top(m, m.rows.saturating_sub(1)) + m.line_height - m.origin_y),
            ),
        );
        for placement in placements {
            let col = placement.x + usize::from(look.offset);
            let left = m.x(col);
            let top = self.row_top(m, placement.y) - placement.clip_y as f32 * m.line_height;
            let width = if placement.px_width > 0.0 {
                placement.px_width * m.scale
            } else {
                m.x(col + placement.cols) - left
            };
            let height = if placement.px_height > 0.0 {
                placement.px_height * m.scale
            } else {
                placement.rows as f32 * m.line_height
            };
            // Whole device pixels, so the image made for this size covers exactly what is drawn.
            let (left, top) = (left.round(), top.round());
            let (width, height) = (width.round().max(1.0), height.round().max(1.0));
            let image = Bounds::new(
                point(m.logical(left), m.logical(top)),
                size(m.logical(width), m.logical(height)),
            );
            let drawn = (width as u32, height as u32);
            let Some(data) = cache.image(placement, drawn, look.swapped) else {
                continue;
            };
            shown.insert((placement.image_key, drawn.0.min(4096), drawn.1.min(4096)));
            let _ = window.paint_image(grid, image, gpui::Corners::default(), 0.0, data, 0, false);
        }
        cache.keep(&shown);
        for image in cache.take_dropped() {
            let _ = window.drop_image(image);
        }
        if look.idle_redraw && !placements.is_empty() {
            window.request_animation_frame();
        }
    }

    /// A row's top in device pixels.
    fn row_top(&self, m: Metrics, row: usize) -> f32 {
        m.origin_y
            + self
                .tops
                .as_ref()
                .and_then(|tops| tops.get(row).copied())
                .unwrap_or(row as f32 * m.line_height)
    }

    fn cell_box(&self, m: Metrics, row: usize, col: usize, width: usize) -> CellBox {
        let top = self.row_top(m, row);
        CellBox {
            left: m.x(col),
            top,
            right: m.x(col + width),
            bottom: top + m.line_height,
        }
    }

    fn paint_grid(
        &self,
        layout: &cells::GridLayout,
        m: Metrics,
        window: &mut Window,
        cx: &mut App,
    ) {
        let device = |b: CellBox| {
            Bounds::new(
                point(m.logical(b.left), m.logical(b.top)),
                size(m.logical(b.right - b.left), m.logical(b.bottom - b.top)),
            )
        };
        for bg in &layout.backgrounds {
            window.paint_quad(filled(
                device(self.cell_box(m, bg.row, bg.column, bg.width)),
                colour(bg.colour),
            ));
        }
        for &(row, start, end, fill) in &self.found {
            window.paint_quad(filled(
                device(self.cell_box(m, row, start, end - start)),
                colour(fill),
            ));
        }
        let widen = faults().ligature_selection_cluster();
        for &(row, start, end) in &self.selection {
            let (mut start, mut end) = (start, end);
            if widen && end > start {
                // The planted fault takes a ligature's whole pair into a selection that holds part of it.
                start = self.ligature_cluster(row, start).0;
                let last = self.ligature_cluster(row, end - 1);
                end = last.0 + last.1;
            }
            window.paint_quad(filled(
                device(self.cell_box(m, row, start, end - start)),
                colour(self.palette.selection),
            ));
        }
        let light = (m.scale).round().max(1.0);
        for shape in &layout.shapes {
            for piece in glyphs::pieces(
                shape.character,
                self.cell_box(m, shape.row, shape.column, 1),
                light,
            ) {
                let b = CellBox {
                    left: piece.left,
                    top: piece.top,
                    right: piece.right,
                    bottom: piece.bottom,
                };
                window.paint_quad(filled(device(b), colour_alpha(shape.colour, piece.alpha)));
            }
        }
        for run in &layout.runs {
            self.paint_run(run, m, window, cx);
        }
        if self.show_cursor {
            self.paint_cursor(m, window, cx);
        }
    }

    fn measure(&self, bounds: Bounds<Pixels>, window: &Window) -> Metrics {
        let scale = window.scale_factor();
        let font = self.font(false, false);
        let font_id = window.text_system().resolve_font(&font);
        // Cell width: the advance of 'm', not rounded, as Zed and the gate both define it, times the cell width scale.
        let advance = window
            .text_system()
            .advance(font_id, px(self.text.size), 'm')
            .map_or(self.text.size * 0.6, |a| f32::from(a.width));
        let cell_width = advance * self.text.width_scale * scale;
        let line_height = (self.text.size * self.text.line_height * scale)
            .round()
            .max(1.0);
        let ascent = f32::from(window.text_system().ascent(font_id, px(self.text.size))) * scale;
        let pad = (PANE_PADDING * scale).floor();
        let origin_x = (f32::from(bounds.origin.x) * scale).floor() + pad;
        let origin_y = (f32::from(bounds.origin.y) * scale).floor() + pad;
        let width = f32::from(bounds.size.width) * scale - 2.0 * pad;
        let height = f32::from(bounds.size.height) * scale - 2.0 * pad;
        let cols = ((width / cell_width).floor() as usize).max(2);
        let rows = ((height / line_height).floor() as usize).max(1);
        Metrics {
            scale,
            origin_x,
            origin_y,
            cell_width,
            line_height,
            ascent,
            rows,
            cols,
            pane_width: f32::from(bounds.size.width) * scale,
            pane_height: f32::from(bounds.size.height) * scale,
        }
    }

    fn font(&self, bold: bool, italic: bool) -> Font {
        self.font_of(self.text.family.clone(), bold, italic)
    }

    /// A face of the terminal's style: bold and italic as the cell asks, with the fallback list, and ligatures only
    /// when the setting asks for them.
    fn font_of(&self, family: SharedString, bold: bool, italic: bool) -> Font {
        let mut font = gpui::font(family);
        if !self.text.fallbacks.is_empty() {
            // The list is shared, not copied: a font is made for every run of every frame.
            font.fallbacks = Some(FontFallbacks(Arc::clone(&self.text.fallbacks)));
        }
        font.weight = if bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        };
        font.style = if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        };
        font.features = if self.ligatures_on() {
            gpui::FontFeatures::default()
        } else {
            gpui::FontFeatures::disable_ligatures()
        };
        font
    }

    /// Whether ligatures are drawn: the setting, unless a planted fault says otherwise.
    fn ligatures_on(&self) -> bool {
        let faults = faults();
        (self.text.ligatures && !faults.ligatures_never()) || faults.ligatures_always()
    }

    /// The cells `col` widens to under the planted cluster faults: the whole two-cell ligature it is part of.
    fn ligature_cluster(&self, row: usize, col: usize) -> (usize, usize) {
        let Some(snapshot) = &self.snapshot else {
            return (col, 1);
        };
        let at = |c: usize| {
            snapshot
                .cells
                .get(row * snapshot.cols + c)
                .map(|cell| cell.ch)
        };
        let pair = |a: usize| {
            a + 1 < snapshot.cols
                && matches!((at(a), at(a + 1)), (Some(x), Some(y)) if LIGATURE_PAIRS.contains(&[x, y]))
        };
        if !self.ligatures_on() {
            (col, 1)
        } else if pair(col) {
            (col, 2)
        } else if col > 0 && pair(col - 1) {
            (col - 1, 2)
        } else {
            (col, 1)
        }
    }

    fn paint_run(&self, run: &cells::TextRun, m: Metrics, window: &mut Window, cx: &mut App) {
        let style = run.style;
        let thickness = m.scale.round().max(1.0);
        let text_run = TextRun {
            len: run.text.len(),
            font: self.font(style.bold, style.italic),
            color: colour(run.colour),
            background_color: None,
            underline: None,
            strikethrough: style.strikeout.then_some(StrikethroughStyle {
                thickness: m.logical(thickness),
                color: None,
            }),
            letter_spacing: None,
        };
        let line = window.text_system().shape_line(
            run.text.clone().into(),
            px(self.text.size),
            std::slice::from_ref(&text_run),
        );
        // Text starts at the cell's exact edge (not snapped): glyphs are drawn at sub-pixel positions, and the
        // gate places each glyph at column x cell width.
        let row_top = self.row_top(m, run.row);
        // A run whose glyphs all come from the terminal font paints as one line; one that needs another face for
        // some character paints each character in its own cells, so a face of other widths moves nothing.
        let primary = self.primary_id(style.bold, style.italic, &text_run.font, window);
        // A Nerd Font icon in the terminal font itself (a private use area) can be wider than its cell: such a run is
        // painted cell by cell too, so the icon is fitted and the text after it keeps its cells.
        let all_primary = !run.text.chars().any(is_private_use)
            && line.paint_fragments.iter().all(|fragment| {
                fragment.font_id == primary && fragment.glyphs.iter().all(|glyph| glyph.id.0 != 0)
            });
        if !all_primary {
            self.paint_cells(run, &text_run, m, row_top, window, cx);
        } else {
            let origin = point(
                m.logical(m.origin_x + run.column as f32 * m.cell_width),
                m.logical(row_top),
            );
            // A paint error (a glyph the rasteriser refused) leaves that run blank; the next frame tries again.
            let _ = line.paint(
                origin,
                m.logical(m.line_height),
                TextAlign::Start,
                None,
                window,
                cx,
            );
        }
        let kind = match style.underline {
            Underline::None => return,
            Underline::Single => glyphs::UnderlineKind::Single,
            Underline::Double => glyphs::UnderlineKind::Double,
            Underline::Curly => glyphs::UnderlineKind::Curly,
        };
        let space = glyphs::UnderlineSpace {
            left: m.x(run.column),
            right: m.x(run.column
                + run
                    .text
                    .chars()
                    .map(|c| if cells::is_wide(c) { 2 } else { 1 })
                    .sum::<usize>()),
            baseline: row_top + m.ascent,
            bottom: row_top + m.line_height,
            thickness,
            wave_origin: m.origin_x,
            wave_period: m.cell_width,
        };
        for piece in glyphs::underline(kind, space) {
            window.paint_quad(filled(
                Bounds::new(
                    point(m.logical(piece.left), m.logical(piece.top)),
                    size(
                        m.logical(piece.right - piece.left),
                        m.logical(piece.bottom - piece.top),
                    ),
                ),
                colour(run.colour),
            ));
        }
    }

    /// The terminal font's id for a style, resolved once per family, fallback list and style rather than for every
    /// run of every frame.
    fn primary_id(&self, bold: bool, italic: bool, font: &Font, window: &Window) -> gpui::FontId {
        type Key = (SharedString, usize, bool, bool);
        thread_local! {
            static RESOLVED: std::cell::RefCell<Vec<(Key, gpui::FontId)>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let key: Key = (
            self.text.family.clone(),
            Arc::as_ptr(&self.text.fallbacks) as usize,
            bold,
            italic,
        );
        RESOLVED.with(|resolved| {
            if let Some((_, id)) = resolved.borrow().iter().find(|(known, _)| *known == key) {
                return *id;
            }
            let id = window.text_system().resolve_font(font);
            let mut resolved = resolved.borrow_mut();
            // A handful of styles per family; an old family's entries go when the list grows past that.
            if resolved.len() >= 16 {
                resolved.clear();
            }
            resolved.push((key, id));
            id
        })
    }

    /// A run with a character the terminal font lacks, one character (with its combining marks) at a time: each
    /// from the terminal font when it has it, else from the face fontconfig names for it, shaped to fit its cells
    /// (two for a wide character) and centred in them. A character no installed face has keeps the terminal font's
    /// box.
    fn paint_cells(
        &self,
        run: &cells::TextRun,
        text_run: &TextRun,
        m: Metrics,
        row_top: f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        let faults = crate::control_record::Faults::from_environment();
        let unscaled = faults.fallback_unscaled();
        let mut column = run.column;
        let mut chars = run.text.chars().peekable();
        while let Some(ch) = chars.next() {
            let mut cluster = ch.to_string();
            while let Some(&next) = chars.peek() {
                if unicode_width::UnicodeWidthChar::width(next) == Some(0) {
                    cluster.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
            let cells = if cells::is_wide(ch) { 2 } else { 1 };
            let room = cells as f32 * m.cell_width;
            let shape = |font: Font, size: f32, window: &mut Window| {
                window.text_system().shape_line(
                    cluster.clone().into(),
                    px(size),
                    &[TextRun {
                        len: cluster.len(),
                        font,
                        ..text_run.clone()
                    }],
                )
            };
            let style = run.style;
            let size = px(self.text.size);
            // Whether the terminal font has the glyph, asked of its own face (no fallback list): shaping one character
            // alone can come back from a fallback face (a digit's script is Common), and then it would be drawn as
            // one. A glyph the terminal font has is painted exactly as the all-primary path paints it: its face, its
            // size, its baseline, at the cell's x.
            let own = self.font_of(self.text.family.clone(), style.bold, style.italic);
            let own_id = window.text_system().resolve_font(&own);
            let own_bounds = window
                .text_system()
                .typographic_bounds(own_id, size, ch)
                .ok();
            // The planted `fit-primary-glyphs` brings back the old test: the character shaped alone, and the face the
            // shaper gave it compared with the terminal font's; a digit (script Common) can come back from a fallback
            // face that way and then be fitted as one.
            let has = if faults.fit_primary_glyphs() {
                let primary = window.text_system().resolve_font(&text_run.font);
                shape(text_run.font.clone(), self.text.size, window)
                    .paint_fragments
                    .iter()
                    .all(|fragment| {
                        fragment.font_id == primary && fragment.glyphs.iter().all(|g| g.id.0 != 0)
                    })
            } else {
                own_bounds.is_some()
            };
            // An icon the terminal font carries itself (a Nerd Font build: private use areas) whose ink, drawn at the
            // cell's x, would reach outside its cells is fitted as a Symbols Nerd Font icon is; it would spill into the
            // next cell otherwise.
            let wide_icon = is_private_use(ch)
                && own_bounds.is_some_and(|bounds| {
                    let left = f32::from(bounds.origin.x) * m.scale;
                    let right = left + f32::from(bounds.size.width) * m.scale;
                    left < 0.0 || right > room
                });
            if has && !wide_icon {
                let line = shape(own, self.text.size, window);
                let origin = point(
                    m.logical(m.origin_x + column as f32 * m.cell_width),
                    m.logical(row_top),
                );
                let _ = line.paint(
                    origin,
                    m.logical(m.line_height),
                    TextAlign::Start,
                    None,
                    window,
                    cx,
                );
                column += cells;
                continue;
            }
            // The face to draw it with: the first fallback face that has it (the bundled symbols among them), else the
            // one fontconfig names for it; none keeps the terminal font's box.
            let found = self
                .text
                .fallbacks
                .iter()
                .map(|family| self.font_of(family.clone().into(), style.bold, style.italic))
                .find(|font| {
                    let id = window.text_system().resolve_font(font);
                    window
                        .text_system()
                        .typographic_bounds(id, size, ch)
                        .is_ok()
                })
                .or_else(|| {
                    self.text
                        .glyph_fallback
                        .then(|| crate::font_fallback::family_for(ch))
                        .flatten()
                        .map(|family| self.font_of(family.into(), style.bold, style.italic))
                });
            let primary_line = shape(text_run.font.clone(), self.text.size, window);
            let found = if wide_icon {
                Some(own.clone())
            } else {
                found.filter(|_| !has)
            };
            let Some(font) = found else {
                // The terminal font's box for a glyph no face has.
                let origin = point(
                    m.logical(m.origin_x + column as f32 * m.cell_width),
                    m.logical(row_top),
                );
                let _ = primary_line.paint(
                    origin,
                    m.logical(m.line_height),
                    TextAlign::Start,
                    None,
                    window,
                    cx,
                );
                column += cells;
                continue;
            };
            let id = window.text_system().resolve_font(&font);
            let icon = wide_icon
                || font.family.as_ref() == crate::font_fallback::BUNDLED_SYMBOLS
                || font.family.as_ref() == "Symbols Nerd Font";
            // The glyph's ink, from its left (device px from the pen) and how wide it is. Icons of a Nerd Font reach
            // past their advance, so for them the ink is what has to fit.
            let mut ink = match window.text_system().typographic_bounds(id, size, ch) {
                Ok(bounds) if icon => (
                    f32::from(bounds.origin.x) * m.scale,
                    f32::from(bounds.size.width) * m.scale,
                ),
                _ => (
                    0.0,
                    f32::from(shape(font.clone(), self.text.size, window).width) * m.scale,
                ),
            };
            // Only a glyph wider than its cells is made smaller; none is made larger.
            let mut glyph_size = self.text.size;
            let scaled = ink.1 > room && !unscaled;
            if scaled {
                let fit = room / ink.1;
                glyph_size *= fit;
                ink = (ink.0 * fit, ink.1 * fit);
            }
            let line = shape(font, glyph_size, window);
            // On the terminal font's baseline: gpui centres a line's ascent and descent in the row, so a face of other
            // metrics moves by half the difference of (ascent - descent). Icons sit centred in their cells instead.
            let rise = if icon {
                0.0
            } else {
                let own_line = f32::from(primary_line.ascent) - f32::from(primary_line.descent);
                let theirs = f32::from(line.ascent) - f32::from(line.descent);
                (own_line - theirs) / 2.0 * m.scale
            };
            // Across its cells: centred when it was made smaller or is an icon, else from the cell's left.
            let inset = if unscaled {
                0.0
            } else if scaled || icon {
                (room - ink.1).max(0.0) / 2.0 - ink.0
            } else {
                0.0
            };
            let origin = point(
                m.logical(m.origin_x + column as f32 * m.cell_width + inset),
                m.logical(row_top + rise),
            );
            let _ = line.paint(
                origin,
                m.logical(m.line_height),
                TextAlign::Start,
                None,
                window,
                cx,
            );
            column += cells;
        }
    }

    fn paint_cursor(&self, m: Metrics, window: &mut Window, cx: &mut App) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let Some((row, col)) = snapshot.cursor else {
            return;
        };
        // The planted `ligature-cursor-cluster` draws the cursor over the whole ligature it is in.
        let cell = if faults().ligature_cursor_cluster() {
            let (start, cells) = self.ligature_cluster(row, col);
            self.cell_box(m, row, start, cells)
        } else {
            self.cell_box(m, row, col, 1)
        };
        let focused = self.focus.is_focused(window);
        let colour_cursor = colour(self.palette.cursor);
        let stroke = m.scale.round().max(1.0);
        // Bar and underline cursors: 1.5 logical pixels, at least one device pixel (2 px at scales 1 and 1.5).
        let strip = (1.5 * m.scale).round().max(1.0);
        let rect = |l: f32, t: f32, r: f32, b: f32| {
            Bounds::new(
                point(m.logical(l), m.logical(t)),
                size(m.logical(r - l), m.logical(b - t)),
            )
        };
        match snapshot.cursor_shape {
            CURSOR_BAR => window.paint_quad(filled(
                rect(cell.left, cell.top, cell.left + strip, cell.bottom),
                colour_cursor,
            )),
            CURSOR_UNDERLINE => window.paint_quad(filled(
                rect(cell.left, cell.bottom - strip, cell.right, cell.bottom),
                colour_cursor,
            )),
            _ if !focused => {
                // An unfocused window shows a hollow block, as VTE does.
                for (l, t, r, b) in [
                    (cell.left, cell.top, cell.right, cell.top + stroke),
                    (cell.left, cell.bottom - stroke, cell.right, cell.bottom),
                    (cell.left, cell.top, cell.left + stroke, cell.bottom),
                    (cell.right - stroke, cell.top, cell.right, cell.bottom),
                ] {
                    window.paint_quad(filled(rect(l, t, r, b), colour_cursor));
                }
            }
            _ => {
                window.paint_quad(filled(
                    rect(cell.left, cell.top, cell.right, cell.bottom),
                    colour_cursor,
                ));
                // The character under a block cursor is drawn again in the background colour.
                let under = &snapshot.cells[row * snapshot.cols + col];
                if under.ch != ' ' && !glyphs::is_shape(under.ch) {
                    let run = cells::TextRun {
                        row,
                        column: col,
                        text: under.ch.to_string(),
                        colour: self.palette.background,
                        style: cells::Style::default(),
                    };
                    self.paint_run(&run, m, window, cx);
                }
            }
        }
    }
}

/// Whether `ch` is in a private use area, where Nerd Fonts put their icons.
fn is_private_use(ch: char) -> bool {
    matches!(u32::from(ch), 0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD)
}
