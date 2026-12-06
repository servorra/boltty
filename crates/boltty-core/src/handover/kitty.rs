//! Saving a terminal's images (Kitty graphics and iTerm2 inline images) for a server update; see `crate::handover`.

use super::{At, Image, Kitty, Move, NEXT_IMAGE_KEY, Placed, Transfer};
use crate::ImagePlacement;
use crate::handover::{Reader, Result, Writer, error};
use std::sync::{Arc, atomic::Ordering};

/// Pixels a saved terminal may carry: the store's own limit plus one transfer, so a damaged count cannot make the
/// reader allocate without bound.
const MAX_PIXELS: usize = super::PIXEL_LIMIT + super::TRANSFER_LIMIT;

pub(crate) fn save_at(w: &mut Writer, at: &At) {
    let At { line_base, alt, cell } = at;
    w.u64(*line_base);
    w.bool(*alt);
    w.u32(cell.0.to_bits());
    w.u32(cell.1.to_bits());
}

pub(crate) fn restore_at(r: &mut Reader<'_>) -> Result<At> {
    let line_base = r.u64()?;
    let alt = r.bool()?;
    let cell = (f32::from_bits(r.u32()?), f32::from_bits(r.u32()?));
    Ok(At { line_base, alt, cell })
}

fn save_placement(w: &mut Writer, placement: &ImagePlacement, shared: bool) {
    let ImagePlacement {
        image_id,
        placement_id,
        x,
        y,
        cols,
        rows,
        width,
        height,
        image_key,
        rgba,
        clip_x,
        clip_y,
        clip_cols,
        clip_rows,
        px_width,
        px_height,
    } = placement;
    w.u32(*image_id);
    w.u32(*placement_id);
    for value in [x, y, cols, rows] {
        w.usize(*value);
    }
    w.u32(*width);
    w.u32(*height);
    w.u64(*image_key);
    // The pixels usually belong to a stored image; only a placement whose image was deleted carries its own.
    w.bool(shared);
    if !shared {
        w.bytes(rgba);
    }
    for value in [clip_x, clip_y, clip_cols, clip_rows] {
        w.usize(*value);
    }
    w.u32(px_width.to_bits());
    w.u32(px_height.to_bits());
}

fn restore_placement(r: &mut Reader<'_>, images: &std::collections::BTreeMap<u32, Image>) -> Result<ImagePlacement> {
    let image_id = r.u32()?;
    let placement_id = r.u32()?;
    let (x, y, cols, rows) = (r.usize()?, r.usize()?, r.usize()?, r.usize()?);
    let width = r.u32()?;
    let height = r.u32()?;
    let image_key = r.u64()?;
    let rgba = if r.bool()? {
        images
            .get(&image_id)
            .map(|image| image.rgba.clone())
            .ok_or_else(|| error("a placement refers to an image that is not saved"))?
    } else {
        let bytes = r.bytes()?;
        if bytes.len() > MAX_PIXELS {
            return Err(error("a placement's pixels are over the limit"));
        }
        Arc::new(bytes.to_vec())
    };
    let (clip_x, clip_y, clip_cols, clip_rows) = (r.usize()?, r.usize()?, r.usize()?, r.usize()?);
    let px_width = f32::from_bits(r.u32()?);
    let px_height = f32::from_bits(r.u32()?);
    Ok(ImagePlacement {
        image_id,
        placement_id,
        x,
        y,
        cols,
        rows,
        width,
        height,
        image_key,
        rgba,
        clip_x,
        clip_y,
        clip_cols,
        clip_rows,
        px_width,
        px_height,
    })
}

impl Kitty {
    /// Writes the stored images, their placements, a transfer in progress and a cursor move not yet made.
    pub(crate) fn save(&self, w: &mut Writer) {
        let Kitty { images, placements, pending, next_id, moved } = self;
        w.seq(images.iter(), |w, (id, image)| {
            let Image { image_key, width, height, rgba, inline } = image;
            w.u32(*id);
            w.u64(*image_key);
            w.u32(*width);
            w.u32(*height);
            w.bytes(rgba);
            w.bool(*inline);
        });
        w.seq(placements.iter(), |w, placed| {
            let Placed { p, line, row, alt } = placed;
            let shared = images.get(&p.image_id).is_some_and(|image| Arc::ptr_eq(&image.rgba, &p.rgba));
            save_placement(w, p, shared);
            w.u64(*line);
            w.usize(*row);
            w.bool(*alt);
        });
        w.option(pending.as_ref(), |w, transfer| {
            let Transfer { controls, encoded, cursor, at } = transfer;
            w.seq(controls.iter(), |w, (key, value)| {
                w.u8(*key);
                w.str(value);
            });
            w.bytes(encoded);
            w.usize(cursor.0);
            w.usize(cursor.1);
            save_at(w, at);
        });
        w.u32(*next_id);
        w.option(*moved, |w, moved| match moved {
            Move::After { down, right } => {
                w.u8(0);
                w.usize(down);
                w.usize(right);
            },
            Move::Below { down } => {
                w.u8(1);
                w.usize(down);
            },
        });
    }

    /// Reads what [`Kitty::save`] wrote. Image keys name pixels the window caches, so the counter that hands out
    /// new keys is moved past every restored one.
    pub(crate) fn restore(r: &mut Reader<'_>) -> Result<Kitty> {
        let mut total = 0usize;
        let images = r.seq(8, |r| {
            let id = r.u32()?;
            let image_key = r.u64()?;
            let width = r.u32()?;
            let height = r.u32()?;
            let rgba = r.bytes()?;
            total = total.saturating_add(rgba.len());
            let inline = r.bool()?;
            Ok((id, Image { image_key, width, height, rgba: Arc::new(rgba.to_vec()), inline }))
        })?;
        if images.len() > super::OBJECT_LIMIT || total > MAX_PIXELS {
            return Err(error("too many images"));
        }
        let images: std::collections::BTreeMap<u32, Image> = images.into_iter().collect();
        let placements = r.seq(8, |r| {
            let p = restore_placement(r, &images)?;
            Ok(Placed { p, line: r.u64()?, row: r.usize()?, alt: r.bool()? })
        })?;
        if placements.len() > super::OBJECT_LIMIT {
            return Err(error("too many image placements"));
        }
        let pending = r.option(|r| {
            let controls = r.seq(2, |r| Ok((r.u8()?, r.string()?)))?.into_iter().collect();
            let encoded = r.bytes()?;
            if encoded.len() > super::TRANSFER_LIMIT {
                return Err(error("an image transfer is over its limit"));
            }
            let cursor = (r.usize()?, r.usize()?);
            Ok(Transfer { controls, encoded: encoded.to_vec(), cursor, at: restore_at(r)? })
        })?;
        let next_id = r.u32()?;
        let moved = r.option(|r| match r.u8()? {
            0 => Ok(Move::After { down: r.usize()?, right: r.usize()? }),
            1 => Ok(Move::Below { down: r.usize()? }),
            tag => Err(error(format!("{tag} is not a cursor move"))),
        })?;
        let highest = images
            .values()
            .map(|image| image.image_key)
            .chain(placements.iter().map(|placed| placed.p.image_key))
            .max()
            .unwrap_or(0);
        NEXT_IMAGE_KEY.fetch_max(highest.saturating_add(1), Ordering::AcqRel);
        Ok(Kitty { images, placements, pending, next_id, moved })
    }
}
