//! The last frame a scene drew before it rested, read back for a picture drawn inside GPUI's frame.
//!
//! A surface3d picture is a native layer GPUI's backdrop blur cannot read (it reads only what GPUI drew in its own
//! frame). A window that wants frosted glass over a scene that is mostly at rest can ask its producer for the frame
//! the scene rests on ([`super::Options::rest_snapshot`]): when the scene answers [`super::Wake::Idle`], the producer
//! copies that frame into a buffer, maps it and hands the bytes here as BGRA8 (straight alpha, encoded sRGB), and the
//! window lays them under its glass as an image. While the scene moves the snapshot is withdrawn
//! ([`RestSnapshot::current`] is `None`), so a stale picture is never shown under the glass.
//!
//! The producer calls the listener ([`RestSnapshot::on_change`]) from its own thread: once when a frame rested and
//! once when the scene starts moving again, never per frame. Nothing here runs at rest.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use super::OutputColor;

/// A frame the scene rested on: its size in pixels, BGRA8 (straight alpha, encoded sRGB) rows without padding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestFrame {
    /// Rests read back so far, this one included: a new number is a new picture.
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub bgra: Arc<Vec<u8>>,
}

type Listener = Arc<dyn Fn() + Send + Sync>;

/// What a producer and its window share for the rested frame. Make one with [`RestSnapshot::new`] and hand it to
/// the surface's [`super::Options::rest_snapshot`].
#[derive(Default)]
pub struct RestSnapshot {
    frame: Mutex<Option<RestFrame>>,
    moving: AtomicBool,
    generation: AtomicU64,
    /// Frames copied while moving or refused (none expected): the readback's own counter.
    refused: AtomicU64,
    listener: Mutex<Option<Listener>>,
}

impl std::fmt::Debug for RestSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RestSnapshot")
            .field("generation", &self.generation.load(Relaxed))
            .field("moving", &self.moving.load(Relaxed))
            .finish()
    }
}

impl RestSnapshot {
    pub fn new() -> Arc<RestSnapshot> {
        Arc::new(RestSnapshot::default())
    }

    /// Called from the producer's thread when a frame rested or the scene starts moving (the window asks GPUI for one
    /// frame there). Replaces any earlier listener.
    pub fn on_change(&self, listener: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut l) = self.listener.lock() {
            *l = Some(Arc::new(listener));
        }
    }

    /// The frame the scene rests on; `None` while it moves or before its first rest.
    pub fn current(&self) -> Option<RestFrame> {
        if self.moving.load(Relaxed) {
            return None;
        }
        self.frame.lock().ok().and_then(|f| f.clone())
    }

    /// Rests read back so far.
    pub fn generation(&self) -> u64 {
        self.generation.load(Relaxed)
    }

    /// Readbacks that could not be made (a surface without copy support, a map that failed).
    pub fn refused(&self) -> u64 {
        self.refused.load(Relaxed)
    }

    fn tell(&self) {
        let listener = self.listener.lock().ok().and_then(|l| l.clone());
        if let Some(listener) = listener {
            listener();
        }
    }

    /// The scene drew a frame that is not a rest: withdraw the snapshot (and say so once).
    pub(crate) fn moved(&self) {
        if !self.moving.swap(true, Relaxed) {
            self.tell();
        }
    }

    /// The scene rested on this frame.
    pub(crate) fn rested(&self, width: u32, height: u32, bgra: Vec<u8>) {
        let generation = self.generation.fetch_add(1, Relaxed) + 1;
        if let Ok(mut f) = self.frame.lock() {
            *f = Some(RestFrame {
                generation,
                width,
                height,
                bgra: Arc::new(bgra),
            });
        }
        self.moving.store(false, Relaxed);
        self.tell();
    }

    pub(crate) fn refuse(&self) {
        self.refused.fetch_add(1, Relaxed);
    }
}

/// An IEEE 754 half's bits as an f32.
pub(crate) fn half_to_f32(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((bits >> 10) & 0x1f);
    let frac = f32::from(bits & 0x3ff);
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 if frac == 0.0 => sign * f32::INFINITY,
        31 => f32::NAN,
        _ => sign * (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
    }
}

/// Linear light to the sRGB curve (for the EDR mode's linear values).
fn encode_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn byte(v: f32) -> u8 {
    if v.is_nan() {
        return 0;
    }
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Bytes per texel of the formats a surface3d output draws in.
pub(crate) fn texel_bytes(color: OutputColor) -> u32 {
    match color.format() {
        wgpu::TextureFormat::Rgba16Float => 8,
        _ => 4,
    }
}

/// One padded row of the readback (`row_bytes` of texels, then padding) to BGRA8 (straight alpha, encoded sRGB, the
/// SDR range: an extended value past 1 is clamped, the glow under the glass is blurred anyway).
pub(crate) fn row_to_bgra(color: OutputColor, row: &[u8], width: usize, out: &mut Vec<u8>) {
    match color.format() {
        wgpu::TextureFormat::Rgba16Float => {
            let linear = color == OutputColor::EdrLinear;
            for texel in row.as_chunks::<8>().0.iter().take(width) {
                let c = |i: usize| {
                    let v = half_to_f32(u16::from_le_bytes([texel[2 * i], texel[2 * i + 1]]));
                    if linear && i < 3 {
                        encode_srgb(v.max(0.0))
                    } else {
                        v
                    }
                };
                out.extend_from_slice(&[byte(c(2)), byte(c(1)), byte(c(0)), byte(c(3))]);
            }
        }
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => {
            for texel in row.as_chunks::<4>().0.iter().take(width) {
                out.extend_from_slice(&[texel[2], texel[1], texel[0], texel[3]]);
            }
        }
        // Bgra8Unorm (the byte surface) and its sRGB view: already the order GPUI's images take.
        _ => out.extend_from_slice(&row[..width * 4]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_decode_to_their_values() {
        assert_eq!(half_to_f32(0x3c00), 1.0);
        assert_eq!(half_to_f32(0x3800), 0.5);
        assert_eq!(half_to_f32(0x0000), 0.0);
        assert_eq!(half_to_f32(0xc000), -2.0);
        assert_eq!(half_to_f32(0x4000), 2.0);
        assert!(half_to_f32(0x7c00).is_infinite());
        assert!(half_to_f32(0x7e00).is_nan());
        // the smallest subnormal
        assert_eq!(half_to_f32(0x0001), 2f32.powi(-24));
    }

    #[test]
    fn a_half_float_row_becomes_bgra_bytes_clamped_to_the_sdr_range() {
        // two texels: (1, 0.5, 0, 1) and an extended (2, -0.25, NaN, 1), then 8 bytes of padding
        let mut row = Vec::new();
        for h in [
            0x3c00u16, 0x3800, 0x0000, 0x3c00, 0x4000, 0xb400, 0x7e00, 0x3c00,
        ] {
            row.extend_from_slice(&h.to_le_bytes());
        }
        row.extend_from_slice(&[9; 8]);
        let mut out = Vec::new();
        row_to_bgra(OutputColor::ExtendedSrgb, &row, 2, &mut out);
        assert_eq!(out, vec![0, 128, 255, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn byte_rows_are_swizzled_or_kept_and_padding_is_dropped() {
        let row = [10u8, 20, 30, 40, 50, 60, 70, 80, 0, 0, 0, 0];
        let mut out = Vec::new();
        row_to_bgra(OutputColor::Srgb, &row, 2, &mut out);
        assert_eq!(out, row[..8].to_vec(), "the byte surface is BGRA already");
    }

    #[test]
    fn the_snapshot_is_withdrawn_while_the_scene_moves_and_each_change_is_said_once() {
        let snapshot = RestSnapshot::new();
        let told = Arc::new(AtomicU64::new(0));
        let t = told.clone();
        snapshot.on_change(move || {
            t.fetch_add(1, Relaxed);
        });
        assert_eq!(snapshot.current(), None, "nothing before the first rest");
        snapshot.rested(2, 1, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let first = snapshot.current().expect("the rested frame");
        assert_eq!((first.generation, first.width, first.height), (1, 2, 1));
        assert_eq!(told.load(Relaxed), 1);
        snapshot.moved();
        snapshot.moved();
        snapshot.moved();
        assert_eq!(
            snapshot.current(),
            None,
            "a moving scene shows no stale frame"
        );
        assert_eq!(
            told.load(Relaxed),
            2,
            "one word when it starts moving, not one per frame"
        );
        snapshot.rested(2, 1, vec![0; 8]);
        assert_eq!(snapshot.current().map(|f| f.generation), Some(2));
        assert_eq!(told.load(Relaxed), 3);
    }
}
