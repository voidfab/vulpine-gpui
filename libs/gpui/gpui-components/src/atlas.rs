//! GPUI's image atlas, trimmed when a window rests.
//!
//! GPUI (gpui-fast-apple 0.1.9's `MetalAtlas`) packs pictures into 1024 x 1024 shared-storage textures and frees a
//! texture only once every tile in it is gone (`Window::drop_image`). A shared texture costs the process the pages that
//! were ever written, not its size: a window that played a clip (the 2D fox's 48 pictures of 320 x 320) and keeps one
//! picture at rest holds that picture's whole texture, dirtied by the eight that shared it, 3.7 MB of IOAccelerator
//! memory for a 400 KiB picture.
//!
//! [`trim`] drops the held picture's tile and hands back the same picture under a new id ([`rekeyed`]): its old
//! texture empties and is released, and the next paint uploads the picture once into a texture where only its own
//! pages are written (0.55 MB). One copy of the picture's bytes and one upload, once per rest; nothing on the published
//! GPUI changes (no patch: the atlas keeps the tile coordinates a relocation would need in gpui's own
//! `AtlasState`, which the platform crate cannot reach, and needs no new call for this).

use std::sync::Arc;

use gpui::{RenderImage, Window};

/// `image` again under a new id: the same frames (bytes copied, delays kept). `None` for an image with no frames.
/// The copy draws at scale 1, as a picture made with `RenderImage::new` does.
pub fn rekeyed(image: &RenderImage) -> Option<Arc<RenderImage>> {
    let count = image.frame_count();
    if count == 0 {
        return None;
    }
    let mut frames = Vec::with_capacity(count);
    for index in 0..count {
        let size = image.size(index);
        let bytes = image.as_bytes(index)?.to_vec();
        let buffer = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes)?;
        frames.push(image::Frame::from_parts(buffer, 0, 0, image.delay(index)));
    }
    Some(Arc::new(RenderImage::new(frames)))
}

/// Trims the atlas under a window at rest: each picture in `held` (the pictures the window still draws) leaves the
/// atlas and is replaced by its [`rekeyed`] copy, which the next paint uploads into a texture of its own pages. Call it
/// once when the window comes to rest, after every other picture was dropped (`Window::drop_image`), and draw the
/// pictures `held` now holds. Returns how many it trimmed.
pub fn trim(window: &mut Window, held: &mut [Arc<RenderImage>]) -> usize {
    let mut trimmed = 0;
    for picture in held.iter_mut() {
        let Some(copy) = rekeyed(picture) else {
            continue;
        };
        let old = std::mem::replace(picture, copy);
        let _ = window.drop_image(old);
        trimmed += 1;
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, frames: usize) -> RenderImage {
        let frames: Vec<image::Frame> = (0..frames)
            .map(|i| {
                let mut buffer = image::RgbaImage::new(w, h);
                buffer.put_pixel(0, 0, image::Rgba([i as u8, 2, 3, 255]));
                image::Frame::from_parts(
                    buffer,
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(40 + i as u32, 1),
                )
            })
            .collect();
        RenderImage::new(frames)
    }

    #[test]
    fn a_rekeyed_picture_is_the_same_frames_under_a_new_id() {
        let old = picture(3, 2, 2);
        let copy = rekeyed(&old).expect("a copy");
        assert_ne!(copy.id, old.id, "a new atlas key");
        assert_eq!(copy.frame_count(), 2);
        for i in 0..2 {
            assert_eq!(copy.size(i), old.size(i));
            assert_eq!(copy.as_bytes(i), old.as_bytes(i));
            assert_eq!(copy.delay(i), old.delay(i));
        }
        assert!(rekeyed(&RenderImage::new(Vec::new())).is_none());
    }
}
