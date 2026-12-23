//! What changed between two of a panel's frames: a few rectangles that cover every pixel that differs, so the scene
//! writes only those into the panel's texture ([`super::PanelTexture::update`]). A dragged dial changes its meter and
//! the number beside it, a few hundred thousand texels of a 1920x1200 page; the rest of the page need not move.
//!
//! The rows are compared whole first (a run of identical rows costs one memory compare each), then each changed row
//! is narrowed to its first and last changed pixel. Changed rows close together make one band; bands further apart
//! than [`BAND_GAP`] rows stay apart (a readout at the top of the page and a dial in its middle are two small
//! rectangles, not one large one). At most [`DAMAGE_MAX`] rectangles come back: past that the nearest bands merge.

use super::PanelFrame;

/// A rectangle of a panel's frame, device pixels, from the frame's top left (rows top first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl PanelRect {
    /// The whole of a `width` x `height` frame.
    pub const fn whole(width: u32, height: u32) -> PanelRect {
        PanelRect {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    /// How many pixels it covers.
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }

    /// Whether the pixel at `x`, `y` is inside.
    pub fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.x && y >= self.y && x - self.x < self.width && y - self.y < self.height
    }
}

/// The most rectangles [`damage`] returns.
pub const DAMAGE_MAX: usize = 8;

/// Unchanged rows that keep two bands of change apart; nearer bands are one rectangle.
pub const BAND_GAP: u32 = 24;

/// Pixels compared at a time while a changed row is narrowed.
const RUN: usize = 16;

/// One band of changed rows: rows `top..bottom`, pixels `left..right`.
#[derive(Clone, Copy, Debug)]
struct Band {
    top: u32,
    bottom: u32,
    left: u32,
    right: u32,
}

impl Band {
    fn merge(self, other: Band) -> Band {
        Band {
            top: self.top.min(other.top),
            bottom: self.bottom.max(other.bottom),
            left: self.left.min(other.left),
            right: self.right.max(other.right),
        }
    }
}

/// The first and one past the last pixel at which two rows of RGBA differ (the rows differ somewhere).
fn narrow(a: &[u8], b: &[u8]) -> (u32, u32) {
    let pixels = a.len() / 4;
    let differs = |i: usize| a[i * 4..i * 4 + 4] != b[i * 4..i * 4 + 4];
    let mut first = 0;
    while first + RUN <= pixels
        && a[first * 4..(first + RUN) * 4] == b[first * 4..(first + RUN) * 4]
    {
        first += RUN;
    }
    while first < pixels && !differs(first) {
        first += 1;
    }
    let mut end = pixels;
    while end >= first + RUN && a[(end - RUN) * 4..end * 4] == b[(end - RUN) * 4..end * 4] {
        end -= RUN;
    }
    while end > first && !differs(end - 1) {
        end -= 1;
    }
    (first as u32, end as u32)
}

/// The rectangles of `after` that differ from `before`: empty when the frames are the same, the whole frame when they
/// are not the same size (or a frame's bytes do not match its size).
pub fn damage(before: &PanelFrame, after: &PanelFrame) -> Vec<PanelRect> {
    let (w, h) = (after.width, after.height);
    let row = w as usize * 4;
    let whole = row * h as usize;
    if (before.width, before.height) != (w, h)
        || before.rgba.len() != whole
        || after.rgba.len() != whole
    {
        return vec![PanelRect::whole(w, h)];
    }
    let mut bands: Vec<Band> = Vec::new();
    for (y, (a, b)) in before
        .rgba
        .chunks_exact(row.max(1))
        .zip(after.rgba.chunks_exact(row.max(1)))
        .enumerate()
    {
        if a == b {
            continue;
        }
        let y = y as u32;
        let (left, right) = narrow(a, b);
        match bands.last_mut() {
            Some(band) if y - band.bottom < BAND_GAP => {
                band.bottom = y + 1;
                band.left = band.left.min(left);
                band.right = band.right.max(right);
            }
            _ => bands.push(Band {
                top: y,
                bottom: y + 1,
                left,
                right,
            }),
        }
    }
    while bands.len() > DAMAGE_MAX {
        // the two neighbors with the fewest rows between them become one
        let i = (0..bands.len() - 1)
            .min_by_key(|&i| bands[i + 1].top - bands[i].bottom)
            .unwrap_or(0);
        let merged = bands[i].merge(bands[i + 1]);
        bands[i] = merged;
        bands.remove(i + 1);
    }
    bands
        .into_iter()
        .map(|b| PanelRect {
            x: b.left,
            y: b.top,
            width: b.right - b.left,
            height: b.bottom - b.top,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32) -> PanelFrame {
        PanelFrame {
            width: w,
            height: h,
            rgba: (0..w * h * 4).map(|i| (i % 251) as u8).collect(),
        }
    }

    fn paint(f: &mut PanelFrame, x: u32, y: u32) {
        let i = ((y * f.width + x) * 4) as usize;
        f.rgba[i] ^= 0x5a;
    }

    #[test]
    fn the_same_frame_has_no_damage() {
        let a = frame(64, 40);
        assert!(damage(&a, &a.clone()).is_empty());
    }

    #[test]
    fn one_pixel_is_one_pixel() {
        let a = frame(64, 40);
        let mut b = a.clone();
        paint(&mut b, 37, 21);
        assert_eq!(
            damage(&a, &b),
            vec![PanelRect {
                x: 37,
                y: 21,
                width: 1,
                height: 1
            }]
        );
    }

    #[test]
    fn a_frame_of_another_size_is_damaged_whole() {
        let a = frame(64, 40);
        let b = frame(32, 40);
        assert_eq!(damage(&a, &b), vec![PanelRect::whole(32, 40)]);
    }

    #[test]
    fn near_changes_are_one_band_and_far_ones_two() {
        let a = frame(200, 300);
        let mut b = a.clone();
        // a readout near the top right, a dial in the middle: two rectangles
        paint(&mut b, 150, 10);
        paint(&mut b, 190, 14);
        paint(&mut b, 20, 200);
        paint(&mut b, 120, 215);
        let rects = damage(&a, &b);
        assert_eq!(
            rects,
            vec![
                PanelRect {
                    x: 150,
                    y: 10,
                    width: 41,
                    height: 5
                },
                PanelRect {
                    x: 20,
                    y: 200,
                    width: 101,
                    height: 16
                },
            ]
        );
        // every changed pixel is covered
        for (x, y) in [(150, 10), (190, 14), (20, 200), (120, 215)] {
            assert!(rects.iter().any(|r| r.contains(x, y)), "({x}, {y})");
        }
    }

    #[test]
    fn many_bands_merge_down_to_the_most() {
        let a = frame(40, 1000);
        let mut b = a.clone();
        for k in 0..20 {
            paint(&mut b, k, k * 50);
        }
        let rects = damage(&a, &b);
        assert!(rects.len() <= DAMAGE_MAX, "{rects:?}");
        for k in 0..20 {
            assert!(rects.iter().any(|r| r.contains(k, k * 50)), "{k}");
        }
    }

    #[test]
    fn a_change_at_the_last_pixel_of_a_row_is_found() {
        let a = frame(33, 3);
        let mut b = a.clone();
        paint(&mut b, 32, 2);
        paint(&mut b, 0, 2);
        assert_eq!(
            damage(&a, &b),
            vec![PanelRect {
                x: 0,
                y: 2,
                width: 33,
                height: 1
            }]
        );
    }
}
