//! The generating card in GPUI: [`generating`] paints a [`Card`]'s frame into the box its parent gives it, as quads
//! (each cell's gap and square over the card's ground) and, where the picture shows through, the picture itself clipped
//! to the cell; the chunky block of a cell not yet dropped is one more quad over it. At the end the element paints the
//! picture alone, the same call an image element makes, so a host may as well swap in its own.
//!
//! **Frames.** After a paint the card says when it wants the next ([`Card::wake`]); the element asks the window for
//! one redraw at that time (one pending redraw per window, whatever the number of cards; [`ticks`] counts them) and
//! nothing once the card rests. Reduce Motion (the host's, or GPUI's `App::reduce_motion`) holds the mosaic still.
//! [`clock::hold`] puts the cards on a capture's clock: frames are drawn when the capture asks and no redraw is
//! scheduled.

use std::cell::{Cell as StdCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    canvas, fill, point, px, App, Bounds, Corners, IntoElement, Pixels, RenderImage, Rgba, Styled,
    Window,
};

use super::compose::cell_rects;
use super::frame::Card;
use super::palette::ChannelOrder;
use super::Rgb;

/// The cards' clock: seconds since the first read, or a capture's held time.
pub mod clock {
    use std::cell::Cell;
    use std::sync::OnceLock;
    use std::time::Instant;

    static EPOCH: OnceLock<Instant> = OnceLock::new();

    thread_local! {
        static HELD: Cell<Option<f64>> = const { Cell::new(None) };
    }

    /// Now, in seconds: the held time when a capture holds the clock.
    pub fn now() -> f64 {
        HELD.with(Cell::get)
            .unwrap_or_else(|| EPOCH.get_or_init(Instant::now).elapsed().as_secs_f64())
    }

    /// Holds the clock at `at` seconds (a capture steps it), or lets it run again with None.
    pub fn hold(at: Option<f64>) {
        HELD.with(|h| h.set(at));
    }

    /// Whether a capture holds the clock.
    pub fn held() -> bool {
        HELD.with(Cell::get).is_some()
    }
}

thread_local! {
    /// The painter's edge buffers, grown once and reused by every card's frame.
    static EDGES: RefCell<(Vec<f32>, Vec<f32>)> = const { RefCell::new((Vec::new(), Vec::new())) };
    /// Each window's pending redraw, by window id.
    static PENDING: RefCell<HashMap<u64, Instant>> = RefCell::new(HashMap::new());
    static TICKS: StdCell<usize> = const { StdCell::new(0) };
}

/// How many redraws the cards on this thread have scheduled (a test's rest check).
pub fn ticks() -> usize {
    TICKS.with(StdCell::get)
}

/// A card's frames in the box its parent gives it: the mosaic while `picture` is None, then (once it is Some) the
/// reveal, then the picture.
pub fn generating(card: Rc<RefCell<Card>>, picture: Option<Arc<RenderImage>>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| paint(&card, picture.as_ref(), bounds, window, cx),
    )
    .size_full()
}

fn color(c: Rgb, a: f32) -> Rgba {
    Rgba {
        r: c.r.clamp(0.0, 1.0),
        g: c.g.clamp(0.0, 1.0),
        b: c.b.clamp(0.0, 1.0),
        a: a.clamp(0.0, 1.0),
    }
}

fn paint(
    card: &Rc<RefCell<Card>>,
    picture: Option<&Arc<RenderImage>>,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let now = clock::now();
    let mut card = card.borrow_mut();
    if cx.reduce_motion() {
        card.set_reduced(true);
    }
    if let Some(picture) = picture
        && !card.has_arrived()
    {
        let size = picture.size(0);
        if let Some(bytes) = picture.as_bytes(0) {
            let (w, h) = (size.width.0.max(0) as usize, size.height.0.max(0) as usize);
            card.arrive(now, bytes, w, h, ChannelOrder::BgraPremultiplied);
        }
    }
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let frame = card.frame(now, w, h);
    let scale = window.scale_factor();
    if frame.whole {
        match picture {
            Some(picture) => {
                let _ = window.paint_image(
                    bounds,
                    bounds,
                    Corners::default(),
                    picture.clone(),
                    0,
                    false,
                );
            }
            None => window.paint_quad(fill(bounds, color(frame.ground, 1.0))),
        }
    } else {
        window.paint_quad(fill(bounds, color(frame.ground, 1.0)));
        let origin = bounds.origin;
        let at = |r: [i64; 4]| {
            Bounds::from_corners(
                point(
                    origin.x + px(r[0] as f32 / scale),
                    origin.y + px(r[1] as f32 / scale),
                ),
                point(
                    origin.x + px(r[2] as f32 / scale),
                    origin.y + px(r[3] as f32 / scale),
                ),
            )
        };
        EDGES.with(|edges| {
            let mut edges = edges.borrow_mut();
            let (xe, ye) = &mut *edges;
            frame.edges_into(scale, xe, ye);
            for row in 0..frame.rows {
                for col in 0..frame.cols {
                    let Some(cell) = frame.cell(col, row) else {
                        continue;
                    };
                    let (whole, inner) =
                        cell_rects(cell, (xe[col], xe[col + 1]), (ye[row], ye[row + 1]), scale);
                    if whole[2] <= whole[0] || whole[3] <= whole[1] {
                        continue;
                    }
                    if cell.shown > 0.0 {
                        match picture {
                            Some(picture) if cell.block < 1.0 => {
                                let _ = window.paint_image(
                                    at(whole),
                                    bounds,
                                    Corners::default(),
                                    picture.clone(),
                                    0,
                                    false,
                                );
                                if cell.block > 0.0 {
                                    window.paint_quad(fill(
                                        at(whole),
                                        color(cell.block_color, cell.block),
                                    ));
                                }
                            }
                            _ => window.paint_quad(fill(at(whole), color(cell.block_color, 1.0))),
                        }
                    }
                    let a = 1.0 - cell.shown;
                    if a <= 0.0 {
                        continue;
                    }
                    let has_square = inner[2] > inner[0] && inner[3] > inner[1] && inner != whole;
                    if cell.shown <= 0.0 {
                        window.paint_quad(fill(at(whole), color(cell.gap, 1.0)));
                        if has_square {
                            window.paint_quad(fill(at(inner), color(cell.inner, 1.0)));
                        }
                        continue;
                    }
                    // over the picture's layer: the ring as four strips, so nothing is laid twice
                    if has_square {
                        window.paint_quad(fill(at(inner), color(cell.inner, a)));
                        let strips = [
                            [whole[0], whole[1], whole[2], inner[1]],
                            [whole[0], inner[3], whole[2], whole[3]],
                            [whole[0], inner[1], inner[0], inner[3]],
                            [inner[2], inner[1], whole[2], inner[3]],
                        ];
                        for s in strips {
                            if s[2] > s[0] && s[3] > s[1] {
                                window.paint_quad(fill(at(s), color(cell.gap, a)));
                            }
                        }
                    } else {
                        window.paint_quad(fill(at(whole), color(cell.inner, a)));
                    }
                }
            }
        });
    }
    if !clock::held()
        && let Some(delay) = card.wake(now)
    {
        schedule(window, cx, delay);
    }
}

/// One redraw of `window` in `delay` seconds, unless one is already due by then.
fn schedule(window: &mut Window, cx: &mut App, delay: f64) {
    let handle = window.window_handle();
    let key = handle.window_id().as_u64();
    let wait = Duration::from_secs_f64(delay.clamp(0.001, 1.0));
    let due = Instant::now() + wait;
    let pending = PENDING.with(|p| p.borrow().get(&key).copied());
    if pending.is_some_and(|at| at <= due + Duration::from_millis(2)) {
        return;
    }
    PENDING.with(|p| p.borrow_mut().insert(key, due));
    TICKS.with(|t| t.set(t.get() + 1));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        PENDING.with(|p| {
            let mut p = p.borrow_mut();
            if p.get(&key) == Some(&due) {
                p.remove(&key);
            }
        });
        let _ = handle.update(cx, |_, window, _| window.refresh());
    })
    .detach();
}
