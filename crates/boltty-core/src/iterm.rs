//! iTerm2 inline images: `OSC 1337 ; File = [args] : base64 BEL`, as imgcat and other programs send them. The image
//! (PNG, JPEG, or the first frame of a GIF) is decoded with the Kitty images' limits and placed through the same
//! store (`kitty.rs`), so it is drawn, scrolled, kept and dropped the same way.
//!
//! Arguments read: `inline` (only `inline=1` is drawn; anything else, a download in iTerm2, is ignored: Boltty never
//! writes a file), `width` and `height` (`N` cells, `Npx`, `N%` of the grid, or `auto`, the default) and
//! `preserveAspectRatio` (1, the default, fits the image inside the box at its top left; 0 stretches it). `name` and
//! `size` are not needed. The vte fork already discards an OSC over 1 MiB of decoded data, which caps the encoded
//! image; decoding checks the dimensions first (4096 px per axis, 64 MiB of RGBA) and runs under the image crate's
//! memory limit.

use std::io::Cursor;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{AnimationDecoder, ImageFormat, ImageReader, Limits};

use crate::faults::planted;

/// The largest width or height an image may have, in pixels (the Kitty images' limit).
pub(crate) const AXIS_LIMIT: u32 = 4096;
/// The most RGBA bytes one image may decode to (the Kitty images' limit).
pub(crate) const PIXEL_LIMIT: usize = 64 * 1024 * 1024;

/// One side of the requested size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Dim {
    Auto,
    Cells(f32),
    Px(f32),
    Percent(f32),
}

/// An inline image to draw: the decoded pixels and the size asked for.
pub(crate) struct Inline {
    pub width: Dim,
    pub height: Dim,
    pub preserve: bool,
    pub image_width: u32,
    pub image_height: u32,
    pub rgba: Vec<u8>,
}

/// The inline image an OSC carries, or None: another OSC, `inline` not 1, bad arguments, bad base64, or an image
/// that does not decode within the limits.
pub(crate) fn parse(params: &[&[u8]]) -> Option<Inline> {
    let (first, rest) = params.split_first()?;
    if *first != b"1337" {
        return None;
    }
    let payload = rest.join(&b';');
    let payload = payload.strip_prefix(b"File=")?;
    let colon = payload.iter().position(|byte| *byte == b':')?;
    let args = std::str::from_utf8(&payload[..colon]).ok()?;
    let mut width = Dim::Auto;
    let mut height = Dim::Auto;
    let mut preserve = true;
    let mut inline = false;
    for arg in args.split(';').filter(|arg| !arg.is_empty()) {
        let (key, value) = arg.split_once('=')?;
        match key {
            "width" => width = dim(value)?,
            "height" => height = dim(value)?,
            "preserveAspectRatio" => preserve = value != "0",
            "inline" => inline = value == "1",
            _ => {}
        }
    }
    // A download (inline=0) is neither drawn nor saved; the planted fault draws it.
    if !inline && !planted("iterm2-download-drawn") {
        return None;
    }
    if planted("iterm2-height-ignored") {
        height = Dim::Auto;
    }
    let encoded: Vec<u8> = payload[colon + 1..]
        .iter()
        .copied()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let bytes = STANDARD.decode(encoded).ok()?;
    let (image_width, image_height, rgba) = decode(&bytes)?;
    Some(Inline {
        width,
        height,
        preserve,
        image_width,
        image_height,
        rgba,
    })
}

/// One size argument: `auto`, `N` cells, `Npx` or `N%`; None for anything else (the image is then not drawn).
fn dim(value: &str) -> Option<Dim> {
    let number = |text: &str| {
        text.parse::<f32>()
            .ok()
            .filter(|n| n.is_finite() && *n > 0.0 && *n <= 100_000.0)
    };
    Some(if value == "auto" {
        Dim::Auto
    } else if let Some(px) = value.strip_suffix("px") {
        Dim::Px(number(px)?)
    } else if let Some(percent) = value.strip_suffix('%') {
        Dim::Percent(number(percent)?.min(100.0))
    } else {
        Dim::Cells(number(value)?)
    })
}

/// PNG, JPEG or GIF bytes as (width, height, RGBA), the dimensions read and checked before anything is decoded.
/// The planted fault `image-limits-off` skips the axis and size checks (the memory limit stays, so the gate's run
/// cannot exhaust the machine); `iterm2-bad-input-drawn` does the same for iTerm2 images only; `iterm2-gif-last-frame`
/// takes a GIF's last frame.
pub(crate) fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let checked = !planted("image-limits-off") && !planted("iterm2-bad-input-drawn");
    let mut limits = Limits::default();
    if checked {
        limits.max_image_width = Some(AXIS_LIMIT);
        limits.max_image_height = Some(AXIS_LIMIT);
    }
    limits.max_alloc = Some(2 * PIXEL_LIMIT as u64);
    let reader = || -> Option<ImageReader<Cursor<&[u8]>>> {
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        if !matches!(
            reader.format(),
            Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif)
        ) {
            return None;
        }
        reader.limits(limits.clone());
        Some(reader)
    };
    let (width, height) = reader()?.into_dimensions().ok()?;
    let size = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if width == 0
        || height == 0
        || (checked && (width > AXIS_LIMIT || height > AXIS_LIMIT || size > PIXEL_LIMIT))
    {
        return None;
    }
    let reader = reader()?;
    let rgba = if reader.format() == Some(ImageFormat::Gif) && planted("iterm2-gif-last-frame") {
        let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).ok()?;
        decoder.into_frames().last()?.ok()?.into_buffer().into_raw()
    } else {
        reader.decode().ok()?.to_rgba8().into_raw()
    };
    (rgba.len() == size).then_some((width, height, rgba))
}

/// The drawn size in logical pixels: each side from its argument (cells times the cell size, pixels, a percentage of
/// the grid, or the image's own size for `auto`). With the aspect ratio kept, a side left `auto` follows the other,
/// and with both given the image fits inside the box. `cell` is the window's cell size, `grid` the grid's rows and
/// columns.
pub(crate) fn layout(inline: &Inline, cell: (f32, f32), grid: (usize, usize)) -> (f32, f32) {
    let (cw, ch) = cell;
    let (iw, ih) = (inline.image_width as f32, inline.image_height as f32);
    let side = |dim: Dim, unit: f32, total: f32| match dim {
        Dim::Auto => None,
        Dim::Cells(n) => Some(n * unit),
        Dim::Px(n) => Some(n),
        Dim::Percent(p) => Some(total * p / 100.0),
    };
    let width = side(inline.width, cw, grid.1 as f32 * cw);
    let height = side(inline.height, ch, grid.0 as f32 * ch);
    match (width, height) {
        (Some(w), Some(h)) if inline.preserve => {
            let scale = (w / iw).min(h / ih);
            (iw * scale, ih * scale)
        }
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, if inline.preserve { w * ih / iw } else { ih }),
        (None, Some(h)) => (if inline.preserve { h * iw / ih } else { iw }, h),
        (None, None) => (iw, ih),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inline(width: Dim, height: Dim, preserve: bool) -> Inline {
        Inline {
            width,
            height,
            preserve,
            image_width: 40,
            image_height: 20,
            rgba: Vec::new(),
        }
    }

    /// The gate's six sizes for a 40 x 20 image with 9.6 x 19 px cells and an 80-column grid, worked out by hand.
    #[test]
    fn sizes_follow_the_arguments() {
        let cell = (9.6, 19.0);
        let grid = (24, 80);
        let close = |(w, h): (f32, f32), (ew, eh): (f32, f32)| {
            (w - ew).abs() < 0.01 && (h - eh).abs() < 0.01
        };
        assert!(close(
            layout(&inline(Dim::Cells(4.0), Dim::Cells(2.0), false), cell, grid),
            (38.4, 38.0)
        ));
        assert!(close(
            layout(&inline(Dim::Px(80.0), Dim::Px(30.0), false), cell, grid),
            (80.0, 30.0)
        ));
        assert!(close(
            layout(&inline(Dim::Auto, Dim::Auto, true), cell, grid),
            (40.0, 20.0)
        ));
        assert!(close(
            layout(&inline(Dim::Px(80.0), Dim::Px(80.0), true), cell, grid),
            (80.0, 40.0)
        ));
        assert!(close(
            layout(&inline(Dim::Cells(10.0), Dim::Auto, true), cell, grid),
            (96.0, 48.0)
        ));
        assert!(close(
            layout(
                &inline(Dim::Percent(50.0), Dim::Cells(2.0), false),
                cell,
                grid
            ),
            (384.0, 38.0)
        ));
    }

    #[test]
    fn arguments_parse_or_refuse() {
        assert_eq!(dim("auto"), Some(Dim::Auto));
        assert_eq!(dim("4"), Some(Dim::Cells(4.0)));
        assert_eq!(dim("80px"), Some(Dim::Px(80.0)));
        assert_eq!(dim("50%"), Some(Dim::Percent(50.0)));
        assert_eq!(dim("-3"), None);
        assert_eq!(dim("wide"), None);
        // A download is not drawn, and nothing that is not OSC 1337 File= is an image.
        assert!(parse(&[b"1337", b"File=inline=0:AAAA"]).is_none());
        assert!(parse(&[b"1337", b"SetMark"]).is_none());
        assert!(parse(&[b"1337", b"File=inline=1:@@@@"]).is_none());
    }
}
