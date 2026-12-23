//! A QR code element (an admin-panel component): a string in, a scannable code out, drawn crisp at any
//! scale. Library-shaped: text and two colors in, nothing about what the text means, no vulpine type. The caller names
//! the element (`Role::Image`) and draws the text beside it when a person may need to type it.
//!
//! - [`encode`]: the encoder (byte mode, versions 1 to 40, four levels, the eight masks), std only;
//! - [`layout`]: the geometry, pure: modules snapped to whole device pixels and centred, the quiet zone a plate of
//!   [`QUIET`] modules on every side, each row's dark modules merged into runs (one quad a run);
//! - [`QrInk::of`]: dark modules on a light plate in every theme (a scanner wants dark on light): a light theme's text
//!   on its page, a dark theme's page on its text, so the plate reads as part of the page in light and as a lit card
//!   in dark;
//! - [`qr`]: the element. A canvas that paints only when its window draws: no frame is asked for, 0 frames at rest.

use gpui::{canvas, fill, point, px, size, Bounds, ElementId, ParentElement, Rgba, Role, Styled};

use crate::a11y::{labeled, Name, Node};
use crate::theme::{contrast, hex, Theme};

pub mod encode;
#[path = "qr_optics.rs"]
mod optics;
pub use optics::Registration;

pub use encode::{Ecc, Grid, TooLong};

/// The quiet zone the standard asks for, in modules, on every side.
pub const QUIET: usize = 4;

/// `text`'s bytes as a code at `ecc`, the smallest version that holds them and the mask with the lowest penalty.
pub fn encode_text(text: &str, ecc: Ecc) -> Result<Grid, TooLong> {
    encode::encode(text.as_bytes(), ecc, None)
}

/// The code's two colors: its dark modules and its plate (the quiet zone and the light modules).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QrInk {
    pub dark: Rgba,
    pub light: Rgba,
}

impl QrInk {
    pub fn new(dark: Rgba, light: Rgba) -> QrInk {
        QrInk { dark, light }
    }

    /// Dark on light from a token file: a light file's text on its page, a dark file's page on its text.
    pub fn of(theme: &Theme) -> QrInk {
        let (page, text) = (hex(&theme.color.page), hex(&theme.color.text));
        if theme.is_light() {
            QrInk::new(text, page)
        } else {
            QrInk::new(page, text)
        }
    }

    /// The contrast between the two (WCAG ratio); a scanner reads well past 4.5.
    pub fn contrast(&self) -> f64 {
        contrast(self.dark, self.light)
    }
}

/// Where the code paints, in window px.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The plate's top-left corner and its side (the code and its quiet zone).
    pub plate: (f32, f32, f32),
    /// One module's side.
    pub module: f32,
    /// Each run of dark modules in a row: its left, its top and its width (its height is `module`).
    pub runs: Vec<(f32, f32, f32)>,
}

/// The side, in points, of a code drawn at `module` points a module (its quiet zone included).
pub fn side_for(grid: &Grid, module: f32) -> f32 {
    (grid.size + 2 * QUIET) as f32 * module
}

/// `grid` laid out in the box at (`x`, `y`), `w` x `h` (window px), on a screen of `scale` device pixels a px: the
/// largest whole number of device pixels a module that fits, centred on a device pixel. A box too small for one device
/// pixel a module lays the code out at its fractional size (still drawn; a scanner may not read it). `None`: no room.
pub fn layout(grid: &Grid, x: f32, y: f32, w: f32, h: f32, scale: f32) -> Option<Layout> {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let fit = w.min(h);
    if !(fit.is_finite() && fit > 0.0) || grid.size == 0 {
        return None;
    }
    let cells = (grid.size + 2 * QUIET) as f32;
    let whole = (fit * scale / cells).floor();
    let module = if whole >= 1.0 {
        whole / scale
    } else {
        fit / cells
    };
    let side = module * cells;
    let snap = |v: f32| (v * scale).round() / scale;
    let (px0, py0) = (snap(x + (w - side) / 2.0), snap(y + (h - side) / 2.0));
    let q = QUIET as f32 * module;
    let mut runs = Vec::new();
    for row in 0..grid.size {
        let mut col = 0;
        while col < grid.size {
            if !grid.dark(col, row) {
                col += 1;
                continue;
            }
            let start = col;
            while col < grid.size && grid.dark(col, row) {
                col += 1;
            }
            runs.push((
                px0 + q + start as f32 * module,
                py0 + q + row as f32 * module,
                (col - start) as f32 * module,
            ));
        }
    }
    Some(Layout {
        plate: (px0, py0, side),
        module,
        runs,
    })
}

/// The element's value: what the code is, in words (never its text: the caller says that where it should).
pub fn says(grid: &Grid) -> String {
    format!(
        "QR code, version {}, {} by {} modules",
        grid.version, grid.size, grid.size
    )
}

/// The cellfx placed: how long a fresh code takes to draw in from its middle, in seconds.
pub const ARRIVE_SECS: f64 = 0.33;

/// The modules' alphas `since` seconds after a fresh code arrived (row after row, `grid.size` a row): one radial
/// reveal over [`ARRIVE_SECS`], the middle first. `None` once it has settled, or when `since` is not a number: the
/// code is then drawn whole, exactly as without an arrival. Without the `presence` feature it is always `None`.
pub fn arrival(grid: &Grid, since: f64) -> Option<Vec<f32>> {
    #[cfg(feature = "presence")]
    {
        use vulpine_gpui_motion::cellfx::{Fx, Grid as Cells, Spread};
        let fx = Fx::reveal(ARRIVE_SECS, Spread::radial());
        let side = u16::try_from(grid.size).ok()?;
        if !since.is_finite() || since >= fx.settles_at() || side == 0 {
            return None;
        }
        let mut levels = vec![1.0; grid.size * grid.size];
        fx.apply(since.max(0.0), &mut levels, Cells::square(side, side));
        Some(levels)
    }
    #[cfg(not(feature = "presence"))]
    {
        let _ = (grid, since);
        None
    }
}

/// The code as an element: `Role::Image` named `name`, its value [`says`], painted in `ink` on a canvas filling it.
/// Size it square, at least [`side_for`] the grid at 2 points a module for a phone camera across a desk.
pub fn qr(id: impl Into<ElementId>, name: impl Into<Name>, grid: Grid, ink: QrInk) -> Node {
    qr_arriving(id, name, grid, ink, None)
}

/// [`qr`] for a code that arrived at `arrived` (seconds on the kit's motion clock, [`crate::presence::clock_secs`],
/// stamped by the caller when the code is new, never on a redraw of the same code): its plate is there at once and its
/// modules draw in from the middle over [`ARRIVE_SECS`], a frame asked each step; then it is drawn as [`qr`] draws
/// it, pixel for pixel, and asks nothing. `None`, Reduce Motion, a host's [`crate::presence::hold_still`] or a gate:
/// whole at once.
pub fn qr_arriving(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    grid: Grid,
    ink: QrInk,
    arrived: Option<f64>,
) -> Node {
    labeled(id, Role::Image, name).value(says(&grid)).child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let Some(l) = layout(&grid, x, y, w, h, window.scale_factor()) else {
                    return;
                };
                let (px0, py0, side) = l.plate;
                window.paint_quad(
                    fill(
                        Bounds {
                            origin: point(px(px0), px(py0)),
                            size: size(px(side), px(side)),
                        },
                        ink.light,
                    )
                    .corner_radii(px(l.module)),
                );
                let alphas = arrived
                    .filter(|_| !crate::presence::lands_at_once(cx))
                    .and_then(|at| arrival(&grid, crate::presence::clock_secs() - at));
                if let Some(alphas) = alphas {
                    let q = QUIET as f32 * l.module;
                    for (i, a) in alphas.iter().enumerate() {
                        let (col, row) = (i % grid.size, i / grid.size);
                        if *a <= 0.0 || !grid.dark(col, row) {
                            continue;
                        }
                        window.paint_quad(fill(
                            Bounds {
                                origin: point(
                                    px(px0 + q + col as f32 * l.module),
                                    px(py0 + q + row as f32 * l.module),
                                ),
                                size: size(px(l.module), px(l.module)),
                            },
                            Rgba {
                                a: ink.dark.a * a,
                                ..ink.dark
                            },
                        ));
                    }
                    crate::presence::ask_frame(window);
                    return;
                }
                for (rx, ry, rw) in l.runs {
                    window.paint_quad(fill(
                        Bounds {
                            origin: point(px(rx), px(ry)),
                            size: size(px(rw), px(l.module)),
                        },
                        ink.dark,
                    ));
                }
            },
        )
        .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    /// Apple's CIQRCodeGenerator's grid for "vulpine" at level M (version 1, mask 4), its quiet zone trimmed: an
    /// encoder that is not this one. The 152-byte fixture is the same generator's version 8 (two blocks a group, the
    /// version bits).
    #[rustfmt::skip]
    const VULPINE_M: [&str; 21] = [
        "#######.#..#..#######",
        "#.....#...#...#.....#",
        "#.###.#.....#.#.###.#",
        "#.###.#.##..#.#.###.#",
        "#.###.#.##..#.#.###.#",
        "#.....#.#..#..#.....#",
        "#######.#.#.#.#######",
        "........#.###........",
        "#...#.###..#.#####..#",
        "#....#..#####....##..",
        ".####.##...#..###..#.",
        "#..###.###...##.#...#",
        "##.#.####.#.####....#",
        "........#.#.###.##...",
        "#######.###.##..##.#.",
        "#.....#..####..#...##",
        "#.###.#.##.#..####..#",
        "#.###.#..####...#.###",
        "#.###.#..#.#..#.##...",
        "#.....#..#...##.#....",
        "#######.#.#.###.#...#",
    ];
    const FOX_152: &str =
        "The quick brown fox jumps over the lazy dog, then pairs a phone with the gateway. \
                           The quick brown fox jumps over the lazy dog, then pairs a phone with t";

    #[test]
    fn a_known_string_encodes_to_its_module_grid() {
        let grid = encode_text("vulpine", Ecc::Medium).expect("fits");
        assert_eq!((grid.version, grid.size, grid.mask), (1, 21, 4));
        assert_eq!(grid.rows(), VULPINE_M);
        assert_eq!(FOX_152.len(), 152);
        let grid = encode_text(FOX_152, Ecc::Medium).expect("fits");
        assert_eq!((grid.version, grid.size), (8, 49));
        let expected: Vec<&str> = include_str!("qr/fixtures/fox-152-m.txt").lines().collect();
        assert_eq!(grid.rows(), expected);
    }

    #[test]
    fn modules_snap_to_whole_device_pixels_and_centre_in_the_box() {
        let grid = encode_text("vulpine", Ecc::Medium).unwrap();
        // 29 modules across (21 + 2 x 4); 160 px at 2x is 320 device px: 11 device px a module, 5.5 px.
        let l = layout(&grid, 10.25, 20.0, 160.0, 200.0, 2.0).unwrap();
        assert_eq!(l.module, 5.5);
        let (x, y, side) = l.plate;
        assert_eq!(side, 5.5 * 29.0);
        for v in [x, y] {
            assert_eq!((v * 2.0).fract(), 0.0, "{v} on a device pixel");
        }
        assert!((x - (10.25 + (160.0 - side) / 2.0)).abs() <= 0.25);
        assert!((y - (20.0 + (200.0 - side) / 2.0)).abs() <= 0.25);
        // Every run sits inside the quiet zone's frame and on the module grid.
        let q = QUIET as f32 * l.module;
        for &(rx, ry, rw) in &l.runs {
            assert!(rx >= x + q && rx + rw <= x + side - q + 1e-3, "{rx} {rw}");
            assert!(ry >= y + q && ry + l.module <= y + side - q + 1e-3);
            assert_eq!((((rx - x) / l.module).fract()), 0.0);
        }
        // The runs paint exactly the dark modules.
        let dark: usize = grid.modules.iter().filter(|&&d| d).count();
        let painted: f32 = l.runs.iter().map(|r| r.2 / l.module).sum();
        assert_eq!(painted as usize, dark);
        assert!(l.runs.len() < dark, "a row's neighbors merge into one run");
        // No room, no layout; a tiny box still lays out (fractional modules).
        assert!(layout(&grid, 0.0, 0.0, 0.0, 50.0, 2.0).is_none());
        let tiny = layout(&grid, 0.0, 0.0, 10.0, 10.0, 1.0).unwrap();
        assert!((tiny.plate.2 - 10.0).abs() < 1e-4);
    }

    #[test]
    fn the_ink_is_dark_on_light_in_both_token_files() {
        for name in ["fox", "slate", "fox-light", "slate-light"] {
            let theme = Theme::named(name).unwrap_or_else(|| panic!("{name} ships"));
            let ink = QrInk::of(&theme);
            let luma = |c: Rgba| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
            assert!(luma(ink.dark) < luma(ink.light), "{name}: dark on light");
            assert!(ink.contrast() >= 7.0, "{name}: {:.1}", ink.contrast());
        }
    }

    #[test]
    fn the_code_is_a_named_image_that_says_what_it_is() {
        let grid = encode_text("vulpine", Ecc::Medium).unwrap();
        assert_eq!(side_for(&grid, 2.0), 58.0);
        let ink = QrInk::of(&Theme::fox());
        let node = read_back(qr("pair-qr", "Invitation for phone", grid, ink)).expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (
                Role::Image,
                Some("Invitation for phone"),
                Some("QR code, version 1, 21 by 21 modules")
            )
        );
    }

    /// A fresh code draws in from its middle and then rests whole; a code with no arrival is whole at once.
    #[test]
    fn a_fresh_code_draws_in_from_its_middle_then_rests_whole() {
        let grid = encode_text("vulpine", Ecc::Medium).unwrap();
        let n = grid.size;
        assert_eq!(arrival(&grid, ARRIVE_SECS), None, "settled: whole");
        assert_eq!(arrival(&grid, 10.0), None);
        assert_eq!(arrival(&grid, f64::NAN), None, "not a number: whole");
        if cfg!(feature = "presence") {
            let start = arrival(&grid, 0.0).expect("arriving");
            assert_eq!(start.len(), n * n);
            assert!(start.iter().all(|a| *a == 0.0), "nothing lit at its start");
            let mid = arrival(&grid, ARRIVE_SECS / 2.0).expect("arriving");
            let (centre, corner) = (mid[(n / 2) * n + n / 2], mid[0]);
            assert!(centre > corner, "the middle first: {centre} over {corner}");
            assert!(mid.iter().all(|a| (0.0..=1.0).contains(a)));
        } else {
            assert_eq!(arrival(&grid, 0.0), None, "without presence: whole at once");
        }
    }
}
