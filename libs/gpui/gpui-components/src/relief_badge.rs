//! The plush fox badge: the Vulpi Mark's face as a relief ([`vulpine_gpui_looks::relief`], after
//! Libraries.dev bot-avatars, MIT): the head inflated into a pillow, the visor's muzzle raised on it and the ears'
//! inner triangles pressed in, each region in the mark's own fill, drawn through a 64 x 64 matcap in plastic or under
//! Opal's sheen, with the light turning round it when asked.
//!
//! The outlines are re-derived from the mark's proportions (its on-dark SVG's 256 box at
//! 100/256, its quadratic visor flattened at eight steps): numbers here, so the kit reads nothing outside its folder.
//!
//! - [`Badge`]: the form, built once per size (about 10 ms at 128 x 128); [`Badge::pixels`] a frame's picture
//!   (a matcap and a lookup a texel, well under a millisecond).
//! - [`ReliefBadge`]: a view that draws it, turns its light once round in [`ReliefBadge::TURN`] seconds when asked
//!   ([`ReliefBadge::turn`]) and asks for no frame at rest; Reduce Motion holds the light still.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::{
    canvas, div, px, Context, Corners, IntoElement, ParentElement, Render, RenderImage, Styled,
    Window,
};
use vulpine_gpui_looks::relief::{coverage, pillow, shade, HeightField, Matcap, SPAN};
use vulpine_gpui_looks::relief::{Light, Material};

/// The head's outline (the mark's outer path), design units.
pub const HEAD: [[f32; 2]; 30] = [
    [16.52, 5.63],
    [11.52, 21.68],
    [3.40, 49.84],
    [3.28, 52.07],
    [4.26, 55.86],
    [5.23, 57.89],
    [7.62, 61.41],
    [17.07, 72.15],
    [25.12, 80.20],
    [34.61, 88.63],
    [43.32, 95.27],
    [49.22, 98.44],
    [50.78, 98.44],
    [56.68, 95.27],
    [65.39, 88.63],
    [74.88, 80.20],
    [80.74, 74.45],
    [87.27, 67.42],
    [92.38, 61.41],
    [94.77, 57.89],
    [96.41, 53.83],
    [96.72, 52.07],
    [96.60, 49.84],
    [88.48, 21.68],
    [83.55, 5.74],
    [83.36, 5.47],
    [60.23, 34.65],
    [39.77, 34.65],
    [16.84, 5.70],
    [16.60, 5.47],
];
/// The ears' inner triangles (the mark's cyan path, its `translate(0 8)` applied).
pub const EAR_LEFT: [[f32; 2]; 6] = [
    [17.77, 16.48],
    [11.41, 43.75],
    [12.30, 43.71],
    [33.09, 37.73],
    [18.28, 16.56],
    [17.89, 16.13],
];
pub const EAR_RIGHT: [[f32; 2]; 7] = [
    [81.84, 16.41],
    [69.26, 34.10],
    [66.91, 37.73],
    [87.70, 43.71],
    [88.59, 43.75],
    [82.54, 17.42],
    [82.07, 16.13],
];
/// The ice visor (the mark's pale path), its quadratic edges flattened.
pub const VISOR: [[f32; 2]; 42] = [
    [13.67, 55.08],
    [15.64, 55.68],
    [17.63, 56.30],
    [19.66, 56.96],
    [21.71, 57.64],
    [23.79, 58.34],
    [25.90, 59.08],
    [28.03, 59.84],
    [30.20, 60.62],
    [39.88, 65.63],
    [50.00, 71.45],
    [60.12, 65.63],
    [69.80, 60.62],
    [71.97, 59.84],
    [74.10, 59.08],
    [76.21, 58.34],
    [78.29, 57.64],
    [80.34, 56.96],
    [82.37, 56.30],
    [84.36, 55.68],
    [86.33, 55.08],
    [84.89, 57.97],
    [83.31, 60.78],
    [81.59, 63.50],
    [79.73, 66.15],
    [77.72, 68.72],
    [75.58, 71.20],
    [73.29, 73.61],
    [70.86, 75.93],
    [61.66, 84.11],
    [53.46, 90.36],
    [50.00, 92.50],
    [46.54, 90.36],
    [38.34, 84.11],
    [29.14, 75.93],
    [26.71, 73.61],
    [24.42, 71.20],
    [22.28, 68.72],
    [20.27, 66.15],
    [18.41, 63.50],
    [16.69, 60.78],
    [15.11, 57.97],
];
/// The orange seam (a stroke, 5 of 256 wide).
pub const SEAM: [[f32; 2]; 4] = [
    [53.52, 34.77],
    [53.52, 41.02],
    [41.02, 53.52],
    [41.02, 67.58],
];
const SEAM_HALF_WIDTH: f32 = 2.5 * 100.0 / 256.0;

/// The mark's fills: the head, the ears, the visor and the seam.
pub const HEAD_FILL: u32 = 0x2a5fd0;
pub const EAR_FILL: u32 = 0x28cefc;
pub const VISOR_FILL: u32 = 0xd7f2fc;
pub const SEAM_FILL: u32 = 0xff7a3d;

/// The badge's finishes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Finish {
    /// A glossy toy plastic.
    #[default]
    Plastic,
    /// The plastic under Opal's angle-dependent sheen (the spectrum).
    Opal,
}

impl Finish {
    pub const ALL: [Finish; 2] = [Finish::Plastic, Finish::Opal];

    pub fn word(self) -> &'static str {
        match self {
            Finish::Plastic => "Plastic",
            Finish::Opal => "Opal",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Finish::Plastic => "plastic",
            Finish::Opal => "opal",
        }
    }

    pub fn from_key(key: &str) -> Option<Finish> {
        Finish::ALL.into_iter().find(|f| f.key() == key)
    }

    pub fn material(self) -> Material {
        match self {
            Finish::Plastic => Material::PLASTIC,
            Finish::Opal => Material::OPAL,
        }
    }
}

fn rgb(hex: u32) -> [f32; 3] {
    [(hex >> 16) & 0xff, (hex >> 8) & 0xff, hex & 0xff].map(|c| c as f32 / 255.0)
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

/// The distance from `p` to the seam's polyline, design units.
fn seam_distance(p: [f32; 2]) -> f32 {
    SEAM.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let (pa, ba) = ([p[0] - a[0], p[1] - a[1]], [b[0] - a[0], b[1] - a[1]]);
            let h = ((pa[0] * ba[0] + pa[1] * ba[1]) / (ba[0] * ba[0] + ba[1] * ba[1]).max(1e-9))
                .clamp(0.0, 1.0);
            (pa[0] - ba[0] * h).hypot(pa[1] - ba[1] * h)
        })
        .fold(f32::MAX, f32::min)
}

/// The fox's form at one size, and each texel's colour.
pub struct Badge {
    form: HeightField,
    tint: Vec<[f32; 3]>,
}

/// A badge this size or larger is a full one (its form costs tens of milliseconds); smaller is a still's.
pub const FULL: usize = 64;

thread_local! {
    /// Full badges built on this thread (review: a window's thread must never build one).
    static FULL_BUILDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Full badges built on the calling thread so far.
pub fn full_builds_here() -> u64 {
    FULL_BUILDS.with(std::cell::Cell::get)
}

impl Badge {
    /// The badge on an `n` x `n` grid (its picture's side in pixels).
    pub fn new(n: usize) -> Badge {
        if n >= FULL {
            FULL_BUILDS.with(|c| c.set(c.get() + 1));
        }
        let head = coverage(&[&HEAD], n);
        let ears = coverage(&[&EAR_LEFT, &EAR_RIGHT], n);
        let visor = coverage(&[&VISOR], n);
        let (sd, h_head) = pillow(&head, n, 7.0);
        let (_, h_visor) = pillow(&visor, n, 3.0);
        let (_, h_ears) = pillow(&ears, n, 2.0);
        let height: Vec<f32> = (0..n * n)
            .map(|i| (h_head[i] + 0.35 * h_visor[i] - 0.6 * h_ears[i]).max(0.0))
            .collect();
        let form = HeightField::from_height(&head, sd, height, n);
        let unit = SPAN / n as f32;
        let tint = (0..n * n)
            .map(|i| {
                let p = [
                    -vulpine_gpui_looks::relief::PAD + ((i % n) as f32 + 0.5) * unit,
                    -vulpine_gpui_looks::relief::PAD + ((i / n) as f32 + 0.5) * unit,
                ];
                let mut c = rgb(HEAD_FILL);
                c = mix(c, rgb(EAR_FILL), f32::from(ears[i]) / 255.0);
                c = mix(c, rgb(VISOR_FILL), f32::from(visor[i]) / 255.0);
                let seam = (SEAM_HALF_WIDTH + 0.5 * unit - seam_distance(p)) / unit;
                mix(c, rgb(SEAM_FILL), seam.clamp(0.0, 1.0))
            })
            .collect();
        Badge { form, tint }
    }

    pub fn side(&self) -> usize {
        self.form.n
    }

    pub fn form(&self) -> &HeightField {
        &self.form
    }

    /// One picture: BGRA, premultiplied, `side` x `side`.
    pub fn pixels(&self, finish: Finish, light: Light) -> Vec<u8> {
        let matcap = Matcap::new(&finish.material(), light);
        shade(&self.form, &matcap, |i| self.tint[i])
    }

    /// One picture as GPUI draws it.
    pub fn image(&self, finish: Finish, light: Light) -> Option<Arc<RenderImage>> {
        let n = self.side() as u32;
        let buffer = image::RgbaImage::from_raw(n, n, self.pixels(finish, light))?;
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
    }
}

/// A picture the view drew: its finish, its light's turn (thousandths of a radian), the side of the badge it was drawn
/// from (the still's or the full one's) and the picture.
type Drawn = Rc<RefCell<Option<(Finish, u32, usize, Arc<RenderImage>)>>>;

/// The still's side, pixels: built on the window's thread at once (about a millisecond) and drawn scaled up until the
/// full badge, built in the background, lands.
pub const STILL: usize = 32;

/// A full badge built on a thread of its own, never the window's (the executor's background pool runs inline in a test
/// context), as a future the window's task awaits.
struct Built(Slot);

/// The built badge, and the waker of the task that waits for it.
type Slot = Arc<Mutex<(Option<Badge>, Option<std::task::Waker>)>>;

impl std::future::Future for Built {
    type Output = Badge;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Badge> {
        let mut slot = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match slot.0.take() {
            Some(badge) => std::task::Poll::Ready(badge),
            None => {
                slot.1 = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
    }
}

/// Starts building the badge at `px` on a thread of its own (inline only when no thread can be started).
fn build_off_thread(px: usize) -> Built {
    let slot: Slot = Arc::new(Mutex::new((None, None)));
    let theirs = slot.clone();
    let work = move || {
        let badge = Badge::new(px);
        let mut s = theirs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.0 = Some(badge);
        if let Some(waker) = s.1.take() {
            waker.wake();
        }
    };
    if std::thread::Builder::new()
        .name("relief-badge".into())
        .spawn(work)
        .is_err()
    {
        // No thread to be had: the badge is built here, as it was before (the window's frame pays once).
        let mut s = slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.0 = Some(Badge::new(px));
    }
    Built(slot)
}

/// The view's clock: the wall clock, or one a host (a capture) moves by hand.
#[derive(Clone, Copy, Debug)]
enum Clock {
    Live(Instant),
    Manual(f64),
}

/// The badge in a box: drawn at its side in points, its light turning once round when asked.
pub struct ReliefBadge {
    /// The full badge and its side in pixels, once built (in the background); the still until then.
    badge: Option<(usize, Arc<Badge>)>,
    still: Option<Arc<Badge>>,
    /// The side being built in the background, if any.
    building: Option<usize>,
    side: f32,
    finish: Finish,
    light: Light,
    /// When the light's turn began (the view's clock); none at rest.
    turning: Option<f64>,
    reduced: bool,
    clock: Clock,
    /// The picture drawn last and what it was drawn at, dropped from the atlas when the next replaces it.
    drawn: Drawn,
    frames_asked: u64,
}

impl ReliefBadge {
    /// One turn of the light, seconds.
    pub const TURN: f64 = 4.0;

    /// A badge `side` points across. Nothing is built here: the first draw builds the still and asks the background
    /// for the full badge at the window's scale (`_scale`, the host's first guess, is no longer needed).
    pub fn new(side: f32, _scale: f32) -> ReliefBadge {
        ReliefBadge {
            badge: None,
            still: None,
            building: None,
            side,
            finish: Finish::default(),
            light: Light::default(),
            turning: None,
            reduced: false,
            clock: Clock::Live(Instant::now()),
            drawn: Rc::default(),
            frames_asked: 0,
        }
    }

    pub fn with_finish(mut self, finish: Finish) -> ReliefBadge {
        self.finish = finish;
        self
    }

    pub fn with_reduced_motion(mut self, reduced: bool) -> ReliefBadge {
        self.reduced = reduced;
        self
    }

    /// A clock a host moves by hand ([`ReliefBadge::advance`]), from 0.
    pub fn with_manual_clock(mut self) -> ReliefBadge {
        self.clock = Clock::Manual(0.0);
        self
    }

    pub fn advance(&mut self, dt: f64, cx: &mut Context<Self>) {
        if let Clock::Manual(t) = &mut self.clock {
            *t += dt;
            cx.notify();
        }
    }

    fn now(&self) -> f64 {
        match self.clock {
            Clock::Live(start) => start.elapsed().as_secs_f64(),
            Clock::Manual(t) => t,
        }
    }

    pub fn finish(&self) -> Finish {
        self.finish
    }

    pub fn set_finish(&mut self, finish: Finish, cx: &mut Context<Self>) {
        if finish != self.finish {
            self.finish = finish;
            cx.notify();
        }
    }

    /// The light goes once round (none under Reduce Motion).
    pub fn turn(&mut self, cx: &mut Context<Self>) {
        if !self.reduced {
            self.turning = Some(self.now());
            cx.notify();
        }
    }

    /// Whether the light is turning (a frame is wanted).
    pub fn turning(&self) -> bool {
        self.turning.is_some()
    }

    /// Whether the full badge is drawn (until then, its still).
    pub fn ready(&self) -> bool {
        self.badge.is_some()
    }

    /// The still at once, and the full badge at `px` pixels asked of the background (once per side: a window moved to
    /// a display of another scale builds again there, off its thread too).
    fn ensure(&mut self, px: usize, cx: &mut Context<Self>) {
        if self.still.is_none() {
            self.still = Some(Arc::new(Badge::new(STILL)));
        }
        let have = self.badge.as_ref().is_some_and(|(n, _)| *n == px);
        if have || self.building == Some(px) {
            return;
        }
        self.building = Some(px);
        let built = build_off_thread(px);
        cx.spawn(async move |this, cx| {
            let badge = built.await;
            let _ = this.update(cx, |v, cx| {
                if v.building == Some(px) {
                    v.building = None;
                    v.badge = Some((px, Arc::new(badge)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Frames this view asked for (a rest check).
    pub fn frames_asked(&self) -> u64 {
        self.frames_asked
    }

    /// The light at `now`, and whether it still turns.
    fn light_at(&mut self, now: f64) -> (Light, bool) {
        let Some(start) = self.turning else {
            return (self.light, false);
        };
        let t = ((now - start) / Self::TURN).clamp(0.0, 1.0);
        if t >= 1.0 {
            self.turning = None;
            return (self.light, false);
        }
        // Eased at both ends, so it starts and lands without a jolt.
        let eased = t * t * (3.0 - 2.0 * t);
        (
            self.light.turned((eased * std::f64::consts::TAU) as f32),
            true,
        )
    }
}

impl Render for ReliefBadge {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if cx.reduce_motion() {
            self.reduced = true;
            self.turning = None;
        }
        let now = self.now();
        let (light, moving) = self.light_at(now);
        if moving {
            self.frames_asked += 1;
            window.request_animation_frame();
        }
        let pixels = (self.side * window.scale_factor()).round().max(16.0) as usize;
        self.ensure(pixels, cx);
        let source = match (&self.badge, &self.still) {
            (Some((_, badge)), _) | (None, Some(badge)) => badge.clone(),
            (None, None) => return div().size(px(self.side)),
        };
        let key = (
            self.finish,
            (light.azimuth * 1000.0).round() as i64 as u32,
            source.side(),
        );
        let fresh = !matches!(&*self.drawn.borrow(), Some((f, a, n, _)) if (*f, *a, *n) == key);
        if fresh
            && let Some(picture) = source.image(self.finish, light)
            && let Some((_, _, _, old)) = self
                .drawn
                .borrow_mut()
                .replace((key.0, key.1, key.2, picture))
        {
            let _ = window.drop_image(old);
        }
        let drawn = self.drawn.clone();
        div().size(px(self.side)).child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window: &mut Window, _| {
                    if let Some((_, _, _, picture)) = &*drawn.borrow() {
                        let _ = window.paint_image(
                            bounds,
                            bounds,
                            Corners::default(),
                            picture.clone(),
                            0,
                            false,
                        );
                    }
                },
            )
            .size_full(),
        )
    }
}

#[cfg(test)]
#[path = "relief_badge_tests.rs"]
mod tests;
