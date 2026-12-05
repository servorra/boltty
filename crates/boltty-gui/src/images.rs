//! A pane's inline images (Kitty graphics and iTerm2 inline images, placed by the session server): one GPU image per
//! server image and drawn size, made once from the pixels the server sent and kept while a placement shows it, then
//! freed from the window's sprite atlas. Each is scaled on the CPU to exactly the device pixels it covers, with
//! nearest sampling, so its edges stay sharp (the GPU's own sampling would blur a small image's edges into the cells
//! around it). Drawing them is the grid element's (`grid_element.rs`).

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use boltty_core::ImagePlacement;
use gpui::RenderImage;
use image::{Frame, RgbaImage};

/// The largest side an image gets on the GPU, in pixels: a drawn size larger than this is drawn from an image this big.
const GPU_AXIS: u32 = 4096;

/// What the grid element draws images with: the pane's cache and the planted faults that change the drawing.
#[derive(Clone)]
pub struct ImageLook {
    pub cache: std::rc::Rc<std::cell::RefCell<ImageCache>>,
    /// `kitty-image-hidden`: nothing is drawn.
    pub hidden: bool,
    /// `image-offset-by-one`: each image one column right of its place.
    pub offset: bool,
    /// `image-channels-swapped`: red and blue trade places.
    pub swapped: bool,
    /// `image-idle-redraw`: a frame is asked for after every frame that shows an image.
    pub idle_redraw: bool,
}

/// The pane's GPU images by the server's image key and drawn size in device pixels, and the ones no longer shown,
/// waiting to leave the atlas.
#[derive(Default)]
pub struct ImageCache {
    images: HashMap<(u64, u32, u32), Arc<RenderImage>>,
    dropped: Vec<Arc<RenderImage>>,
}

impl ImageCache {
    /// The GPU image for a placement's pixels drawn `size` device pixels big, made on first use. None when the pixels
    /// do not match the image's size or the drawn size is empty.
    pub fn image(
        &mut self,
        placement: &ImagePlacement,
        size: (u32, u32),
        swapped: bool,
    ) -> Option<Arc<RenderImage>> {
        let size = (size.0.clamp(1, GPU_AXIS), size.1.clamp(1, GPU_AXIS));
        let key = (placement.image_key, size.0, size.1);
        if let Some(image) = self.images.get(&key) {
            return Some(image.clone());
        }
        let image = render_image(placement, size, swapped)?;
        self.images.insert(key, image.clone());
        Some(image)
    }

    /// Keeps the images drawn this frame (`shown`: image key and drawn size) and sets the others aside for
    /// [`ImageCache::take_dropped`].
    pub fn keep(&mut self, shown: &HashSet<(u64, u32, u32)>) {
        let gone: Vec<(u64, u32, u32)> = self
            .images
            .keys()
            .filter(|key| !shown.contains(key))
            .copied()
            .collect();
        for key in gone {
            if let Some(image) = self.images.remove(&key) {
                self.dropped.push(image);
            }
        }
    }

    /// The images to free from the window's sprite atlas.
    pub fn take_dropped(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.dropped)
    }
}

/// The server's RGBA pixels as gpui's BGRA, `size` device pixels big, each taken from the nearest source pixel.
fn render_image(
    placement: &ImagePlacement,
    size: (u32, u32),
    swapped: bool,
) -> Option<Arc<RenderImage>> {
    let (width, height) = (placement.width, placement.height);
    let rgba = placement.rgba.as_slice();
    if rgba.len()
        != (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?
        || width == 0
        || height == 0
    {
        return None;
    }
    let (out_width, out_height) = size;
    let source = |out: u32, of: u32, from: u32| {
        ((u64::from(out) * u64::from(from) + u64::from(from) / 2) / u64::from(of))
            .min(u64::from(from) - 1) as usize
    };
    let mut bgra = Vec::with_capacity(out_width as usize * out_height as usize * 4);
    for y in 0..out_height {
        let row = source(y, out_height, height) * width as usize;
        for x in 0..out_width {
            let at = (row + source(x, out_width, width)) * 4;
            let [r, g, b, a] = [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]];
            // gpui's images are BGRA; left as RGBA (the fault) red and blue trade places.
            bgra.extend_from_slice(&if swapped { [r, g, b, a] } else { [b, g, r, a] });
        }
    }
    let buffer = RgbaImage::from_raw(out_width, out_height, bgra)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}
