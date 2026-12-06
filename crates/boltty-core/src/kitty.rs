//! Bounded Kitty graphics subset: direct RGB/RGBA/PNG, chunks, stored placements
//! and deletion. File/shared-memory transport and all unlisted controls fail.
//!
//! Accepted controls: a, t, f, i, p, s, v, c, r, m, q, d. Formats are
//! 24-bit RGB, 32-bit RGBA and 100 (PNG). Only direct transport is accepted;
//! cropping, compression, z-order, animation and virtual placements are rejected.
//! One transfer can be assembled at a time, with at most 16 MiB of base64.
//! Images are limited to 4096 per axis and 64 MiB of retained RGBA; image and
//! placement counts are each capped at 4096. q=1 suppresses success and q=2
//! suppresses all replies. Intermediate chunks never receive success replies.
//! Deletion supports all (a/A) or image ID (i/I), optionally a placement ID;
//! selected images without remaining placements release their decoded storage.
//! Without c/r, natural size uses the window's cell size when it sent one (10x20 before).
//! After a placement the cursor moves to the cell after the image's last row, unless C=1.
//!
//! Each placement is anchored to its absolute line (lines scrolled off or evicted
//! counted), on the screen it was made on, so it moves with the text, shows in the
//! scrollback while its lines are retained, and goes when they are gone. The same
//! store holds iTerm2 inline images (`iterm.rs`).
#[path = "handover/kitty.rs"]
pub(crate) mod handover;
use crate::{ImagePlacement, faults::planted, iterm};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    collections::BTreeMap,
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

static NEXT_IMAGE_KEY: AtomicU64 = AtomicU64::new(1);

const TRANSFER_LIMIT: usize = 16 * 1024 * 1024;
const PIXEL_LIMIT: usize = 64 * 1024 * 1024;
const OBJECT_LIMIT: usize = 4096;
type Controls = BTreeMap<u8, String>;
#[derive(Clone)]
struct Image {
    image_key: u64,
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
    /// An iTerm2 inline image: kept only while a placement shows it.
    inline: bool,
}
struct Transfer {
    controls: Controls,
    encoded: Vec<u8>,
    cursor: (usize, usize),
    at: At,
}
/// A placement and where it is anchored: its absolute line, the screen row it was made on, and which screen.
#[derive(Clone)]
struct Placed {
    p: ImagePlacement,
    line: u64,
    row: usize,
    alt: bool,
}
/// Where the terminal stood when an image command arrived: the absolute line of the screen's top row, whether the
/// alternate screen is on, and the window's cell size in logical pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct At {
    pub line_base: u64,
    pub alt: bool,
    pub cell: (f32, f32),
}
impl Default for At {
    fn default() -> Self {
        // Kitty's own default cell size until the window sends its own.
        Self { line_base: 0, alt: false, cell: (10.0, 20.0) }
    }
}
/// How the cursor moves after a placement: Kitty's to the cell after the image's last row, iTerm2's to the start of
/// the line below the image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Move {
    After { down: usize, right: usize },
    Below { down: usize },
}
#[derive(Default)]
pub(crate) struct Kitty {
    images: BTreeMap<u32, Image>,
    placements: Vec<Placed>,
    pending: Option<Transfer>,
    next_id: u32,
    moved: Option<Move>,
}
fn number(c: &Controls, key: u8, default: u32) -> Result<u32, &'static str> {
    c.get(&key).map_or(Ok(default), |v| {
        v.parse().map_err(|_| "EINVAL:invalid number")
    })
}
fn byte(c: &Controls, key: u8, default: u8) -> Result<u8, &'static str> {
    match c.get(&key) {
        None => Ok(default),
        Some(v) if v.len() == 1 => Ok(v.as_bytes()[0]),
        _ => Err("EINVAL:invalid control"),
    }
}
fn controls(header: &[u8]) -> Result<Controls, &'static str> {
    let mut c = Controls::new();
    if header.is_empty() {
        return Ok(c);
    }
    for field in header.split(|b| *b == b',') {
        if field.len() < 3 || field[1] != b'=' || c.contains_key(&field[0]) {
            return Err("EINVAL:invalid header");
        }
        let value = std::str::from_utf8(&field[2..]).map_err(|_| "EINVAL:invalid header")?;
        c.insert(field[0], value.into());
    }
    Ok(c)
}
impl Kitty {
    /// The cursor move the last placement asks for, once.
    pub fn take_move(&mut self) -> Option<Move> {
        self.moved.take()
    }
    pub fn dispatch(
        &mut self,
        payload: &[u8],
        cursor: (usize, usize),
        viewport: (usize, usize),
        at: At,
    ) -> Option<Vec<u8>> {
        let payload = payload.strip_prefix(b"G")?;
        let (header, data) = match payload.iter().position(|b| *b == b';') {
            Some(i) => (&payload[..i], &payload[i + 1..]),
            None => (payload, &[][..]),
        };
        // A small header also bounds allocations for malformed control lists.
        let parsed = if header.len() > 4096 {
            Err("E2BIG:header too large")
        } else {
            controls(header)
        };
        let mut c = match parsed {
            Ok(c) => c,
            Err(e) => {
                self.pending = None;
                return Some(format!("\x1b_G;{e}\x1b\\").into_bytes());
            }
        };
        let mut reply_c = c.clone();
        if let Some(p) = &self.pending {
            reply_c = p.controls.clone();
            for (k, v) in &c {
                reply_c.insert(*k, v.clone());
            }
        }
        let result = self.process(&mut c, data, cursor, viewport, at);
        if result.is_err() {
            self.pending = None;
        }
        let q = number(&reply_c, b'q', 0).unwrap_or(0);
        match result {
            Ok(None) => None, // Intermediate chunks never receive a reply.
            Ok(Some(id)) if q == 0 => Some(reply(&reply_c, id, "OK")),
            Err(e) if q < 2 => Some(reply(&reply_c, number(&reply_c, b'i', 0).unwrap_or(0), e)),
            _ => None,
        }
    }
    fn process(
        &mut self,
        c: &mut Controls,
        data: &[u8],
        cursor: (usize, usize),
        viewport: (usize, usize),
        at: At,
    ) -> Result<Option<u32>, &'static str> {
        for key in c.keys() {
            if !b"aftipsvcrmqdC".contains(key) {
                return Err("ENOTSUP:unsupported control");
            }
        }
        let q = number(c, b'q', 0)?;
        if q > 2 {
            return Err("EINVAL:invalid quiet mode");
        }
        let more = number(c, b'm', 0)?;
        if more > 1 {
            return Err("EINVAL:invalid chunk flag");
        }
        let mut origin = cursor;
        let mut origin_at = at;
        let encoded;
        if let Some(mut pending) = self.pending.take() {
            for (key, value) in c.iter() {
                if !matches!(*key, b'm' | b'q')
                    && pending.controls.get(key).is_none_or(|old| old != value)
                {
                    return Err("EINVAL:chunk controls changed");
                }
            }
            if pending.encoded.len().saturating_add(data.len()) > TRANSFER_LIMIT {
                return Err("E2BIG:transfer too large");
            }
            pending.encoded.extend_from_slice(data);
            if more == 1 {
                self.pending = Some(pending);
                return Ok(None);
            }
            origin = pending.cursor;
            origin_at = pending.at;
            let quiet = c.get(&b'q').cloned();
            *c = pending.controls;
            if let Some(quiet) = quiet {
                c.insert(b'q', quiet);
            }
            encoded = pending.encoded;
        } else {
            if data.len() > TRANSFER_LIMIT {
                return Err("E2BIG:transfer too large");
            }
            if more == 1 {
                if !matches!(byte(c, b'a', b't')?, b't' | b'T') {
                    return Err("EINVAL:only transmissions may be chunked");
                }
                self.validate_transfer(c)?;
                self.pending = Some(Transfer {
                    controls: c.clone(),
                    encoded: data.to_vec(),
                    cursor,
                    at,
                });
                return Ok(None);
            }
            encoded = data.to_vec();
        }
        let action = byte(c, b'a', b't')?;
        let mut id = number(c, b'i', 0)?;
        let pid = number(c, b'p', 0)?;
        match action {
            b't' | b'T' => {
                self.validate_transfer(c)?;
                if c.contains_key(&b'd') {
                    return Err("EINVAL:deletion control on transfer");
                }
                let bytes = STANDARD
                    .decode(&encoded)
                    .map_err(|_| "EINVAL:invalid base64")?;
                let image = decode(c, &bytes)?;
                let old = self.images.get(&id).map_or(0, |v| v.rgba.len());
                let retained: usize = self.images.values().map(|v| v.rgba.len()).sum();
                if retained - old + image.rgba.len() > PIXEL_LIMIT {
                    return Err("ENOSPC:pixel budget exceeded");
                }
                if id == 0 {
                    // Generated IDs are never zero and never overwrite a live image.
                    loop {
                        self.next_id = self.next_id.wrapping_add(1).max(1);
                        if !self.images.contains_key(&self.next_id) {
                            break;
                        }
                    }
                    id = self.next_id;
                }
                if !self.images.contains_key(&id) && self.images.len() >= OBJECT_LIMIT {
                    return Err("ENOSPC:too many images");
                }
                if action == b'T' {
                    self.place(id, pid, &image, c, origin, viewport, origin_at)?;
                }
                // Retransmission refreshes existing placements without retaining old buffers.
                for Placed { p, .. } in &mut self.placements {
                    if p.image_id == id {
                        p.image_key = image.image_key;
                        p.rgba = image.rgba.clone();
                        p.width = image.width;
                        p.height = image.height;
                    }
                }
                self.images.insert(id, image);
            }
            b'p' => {
                if !encoded.is_empty() || more != 0 || c.keys().any(|k| !b"aipcrqC".contains(k)) {
                    return Err("ENOTSUP:unsupported placement control");
                }
                let image = self
                    .images
                    .get(&id)
                    .ok_or("ENOENT:image not found")?
                    .clone();
                self.place(id, pid, &image, c, origin, viewport, origin_at)?;
            }
            // The planted fault leaves every image where it is.
            b'd' if planted("image-delete-ignored") => {}
            b'd' => {
                if !encoded.is_empty() || more != 0 || c.keys().any(|k| !b"adipq".contains(k)) {
                    return Err("ENOTSUP:unsupported deletion control");
                }
                let mode = byte(c, b'd', b'a')?;
                match mode {
                    b'a' | b'A' => {
                        self.placements.clear();
                        self.images.clear();
                    }
                    b'i' | b'I' => {
                        self.placements
                            .retain(|Placed { p, .. }| p.image_id != id || (pid != 0 && p.placement_id != pid));
                        if !self.placements.iter().any(|placed| placed.p.image_id == id) {
                            self.images.remove(&id);
                        }
                    }
                    _ => return Err("ENOTSUP:unsupported deletion mode"),
                }
            }
            _ => return Err("ENOTSUP:unsupported action"),
        }
        Ok(Some(id))
    }
    fn validate_transfer(&self, c: &Controls) -> Result<(), &'static str> {
        if byte(c, b't', b'd')? != b'd' {
            return Err("ENOTSUP:only direct transport supported");
        }
        if !matches!(number(c, b'f', 32)?, 24 | 32 | 100) {
            return Err("ENOTSUP:unsupported pixel format");
        }
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        id: u32,
        pid: u32,
        image: &Image,
        c: &Controls,
        cursor: (usize, usize),
        viewport: (usize, usize),
        at: At,
    ) -> Result<(), &'static str> {
        let (cw, ch) = at.cell;
        let cols = number(c, b'c', (image.width as f32 / cw).ceil() as u32)? as usize;
        let rows = number(c, b'r', (image.height as f32 / ch).ceil() as u32)? as usize;
        if cols == 0 || rows == 0 || cols > 65535 || rows > 65535 {
            return Err("EINVAL:invalid placement dimensions");
        }
        let stays = number(c, b'C', 0)?;
        if stays > 1 {
            return Err("EINVAL:invalid cursor movement");
        }
        self.add(id, pid, image, cursor, (cols, rows), (0.0, 0.0), viewport, at)?;
        if stays == 0 {
            self.moved = Some(Move::After { down: rows - 1, right: cols });
        }
        Ok(())
    }
    /// Stores a placement of `image` at `cursor`, `cells` (columns, rows) big, drawn `px` (logical pixels; zero fills
    /// the cells), replacing the one with the same image and placement ID.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        id: u32,
        pid: u32,
        image: &Image,
        cursor: (usize, usize),
        cells: (usize, usize),
        px: (f32, f32),
        viewport: (usize, usize),
        at: At,
    ) -> Result<(), &'static str> {
        let existing = if pid != 0 {
            self.placements
                .iter()
                .position(|placed| placed.p.image_id == id && placed.p.placement_id == pid)
        } else {
            None
        };
        if existing.is_none() && self.placements.len() >= OBJECT_LIMIT {
            return Err("ENOSPC:too many placements");
        }
        let p = ImagePlacement {
            image_key: image.image_key,
            image_id: id,
            placement_id: pid,
            x: cursor.1,
            y: cursor.0,
            cols: cells.0,
            rows: cells.1,
            width: image.width,
            height: image.height,
            rgba: image.rgba.clone(),
            clip_x: 0,
            clip_y: 0,
            clip_cols: viewport.1,
            clip_rows: viewport.0,
            px_width: px.0,
            px_height: px.1,
        };
        let placed = Placed { p, line: at.line_base + cursor.0 as u64, row: cursor.0, alt: at.alt };
        if let Some(i) = existing {
            self.placements[i] = placed;
        } else {
            self.placements.push(placed);
        }
        Ok(())
    }
    /// Places an iTerm2 inline image at the cursor, its size laid out with the window's cells, and moves the cursor
    /// to the line below it (the planted fault `iterm2-cursor-stays` leaves the cursor where it was).
    pub fn place_inline(
        &mut self,
        inline: iterm::Inline,
        cursor: (usize, usize),
        viewport: (usize, usize),
        at: At,
    ) -> Result<(), &'static str> {
        let (width, height) = iterm::layout(&inline, at.cell, viewport);
        let (cw, ch) = at.cell;
        // A box a hair over whole cells (a rounding of 38.4 px into 4 cells of 9.6) keeps the whole cells.
        let cells = |px: f32, cell: f32| ((px / cell - 0.01).ceil().max(1.0) as usize).min(65535);
        let (cols, rows) = (cells(width, cw), cells(height, ch));
        let retained: usize = self.images.values().map(|image| image.rgba.len()).sum();
        if retained + inline.rgba.len() > PIXEL_LIMIT {
            return Err("ENOSPC:pixel budget exceeded");
        }
        if self.images.len() >= OBJECT_LIMIT {
            return Err("ENOSPC:too many images");
        }
        let image_key = NEXT_IMAGE_KEY
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |key| key.checked_add(1))
            .map_err(|_| "ENOSPC:image keys exhausted")?;
        let image = Image {
            image_key,
            width: inline.image_width,
            height: inline.image_height,
            rgba: Arc::new(inline.rgba),
            inline: true,
        };
        loop {
            self.next_id = self.next_id.wrapping_add(1).max(1);
            if !self.images.contains_key(&self.next_id) {
                break;
            }
        }
        let id = self.next_id;
        self.add(id, 0, &image, cursor, (cols, rows), (width, height), viewport, at)?;
        self.images.insert(id, image);
        if !planted("iterm2-cursor-stays") {
            self.moved = Some(Move::Below { down: rows });
        }
        Ok(())
    }
    /// The placements on `alt`'s screen that show in a view of `rows` rows whose top row is absolute line `top`, each
    /// with its view row (`y`) and the image rows cut above the view (`clip_y`). The planted fault
    /// `image-stays-on-scroll` keeps each image on the screen row it was placed on.
    pub fn snapshot(&self, rows: usize, cols: usize, top: u64, alt: bool) -> Vec<ImagePlacement> {
        self.placements
            .iter()
            .filter(|placed| placed.alt == alt)
            .filter_map(|placed| {
                let at = if planted("image-stays-on-scroll") {
                    placed.row as i64
                } else {
                    placed.line as i64 - top as i64
                };
                let height = placed.p.rows as i64;
                if at + height <= 0 || at >= rows as i64 {
                    return None;
                }
                let mut p = placed.p.clone();
                p.y = at.max(0) as usize;
                p.clip_y = (-at).max(0) as usize;
                p.clip_rows = rows;
                p.clip_cols = cols;
                Some(p)
            })
            .collect()
    }
    /// Drops the placements whose lines are gone (above `oldest`, the first retained line of the normal screen) and
    /// every inline image no placement shows any more.
    pub fn prune(&mut self, oldest: u64) {
        self.placements.retain(|placed| placed.alt || placed.line + placed.p.rows as u64 > oldest);
        self.drop_unshown_inline();
    }
    /// The alternate screen was left: its placements go with it.
    pub fn leave_alternate(&mut self) {
        self.placements.retain(|placed| !placed.alt);
        self.drop_unshown_inline();
    }
    fn drop_unshown_inline(&mut self) {
        let shown: std::collections::BTreeSet<u32> = self.placements.iter().map(|placed| placed.p.image_id).collect();
        self.images.retain(|id, image| !image.inline || shown.contains(id));
    }
    /// The normal screen's placements' anchors (absolute line, column), for carrying them across a reflow.
    pub fn anchors_mut(&mut self) -> impl Iterator<Item = (&mut u64, usize)> {
        self.placements
            .iter_mut()
            .filter(|placed| !placed.alt)
            .map(|placed| (&mut placed.line, placed.p.x))
    }
}
fn reply(c: &Controls, id: u32, status: &str) -> Vec<u8> {
    let pid = number(c, b'p', 0).unwrap_or(0);
    let placement = if pid != 0 {
        format!(",p={pid}")
    } else {
        String::new()
    };
    format!("\x1b_Gi={id}{placement};{status}\x1b\\").into_bytes()
}
fn dimensions(width: u32, height: u32) -> Result<usize, &'static str> {
    // The planted fault `image-limits-off` lets an image past the 4096 px axis limit (up to the pixel budget).
    let axis = if planted("image-limits-off") { 1 << 16 } else { iterm::AXIS_LIMIT };
    if width == 0 || height == 0 || width > axis || height > axis {
        return Err("E2BIG:invalid image dimensions");
    }
    Ok(width as usize * height as usize * 4)
}
fn decode(c: &Controls, bytes: &[u8]) -> Result<Image, &'static str> {
    let format = number(c, b'f', 32)?;
    let (width, height, rgba) = if format == 100 {
        let mut decoder =
            png::Decoder::new_with_limits(Cursor::new(bytes), png::Limits { bytes: PIXEL_LIMIT });
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().map_err(|_| "EINVAL:invalid PNG")?;
        let width = reader.info().width;
        let height = reader.info().height;
        let size = dimensions(width, height)?;
        let output = reader.output_buffer_size().ok_or("E2BIG:PNG too large")?;
        if output > size {
            return Err("E2BIG:PNG too large");
        }
        let mut pixels = vec![0; output];
        let info = reader
            .next_frame(&mut pixels)
            .map_err(|_| "EINVAL:invalid PNG frame")?;
        let mut rgba = Vec::with_capacity(size);
        let samples = &pixels[..info.buffer_size()];
        match info.color_type {
            png::ColorType::Rgba => rgba.extend_from_slice(samples),
            png::ColorType::Rgb => {
                for p in samples.as_chunks::<3>().0 {
                    rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
                }
            }
            png::ColorType::Grayscale => {
                for p in samples {
                    rgba.extend_from_slice(&[*p, *p, *p, 255]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for p in samples.as_chunks::<2>().0 {
                    rgba.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
                }
            }
            _ => return Err("ENOTSUP:unsupported PNG colour type"),
        }
        if rgba.len() != size {
            return Err("EINVAL:invalid PNG dimensions");
        }
        (width, height, rgba)
    } else {
        let width = number(c, b's', 0)?;
        let height = number(c, b'v', 0)?;
        let size = dimensions(width, height)?;
        let channels = if format == 24 { 3 } else { 4 };
        if bytes.len() != size / 4 * channels {
            return Err("EINVAL:pixel length mismatch");
        }
        let rgba = if channels == 4 {
            bytes.to_vec()
        } else {
            let mut rgba = Vec::with_capacity(size);
            for p in bytes.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
            rgba
        };
        (width, height, rgba)
    };
    let image_key = NEXT_IMAGE_KEY
        .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |key| {
            key.checked_add(1)
        })
        .map_err(|_| "ENOSPC:image keys exhausted")?;
    Ok(Image {
        image_key,
        width,
        height,
        rgba: Arc::new(rgba),
        inline: false,
    })
}
