//! The vector player's GPUI half: [`VectorView`], a view that draws its [`VectorPlayer`] and asks for the next frame
//! only while the player moves, and [`vector_still`], one time of a scene as an element that asks for nothing. Both
//! paint through GPUI's `PathBuilder` ([`paint_draws`]).
//!
//! - **The clock** is live (`Instant`, the time between draws) or manual ([`VectorView::advance`], a test's or a
//!   capture's). While the player moves, the live view schedules one timer to the asset's next frame (at the asset's
//!   own rate, not the display's), so a 30 fps mark asks for 30 draws a second. At rest it schedules nothing and
//!   forgets its last instant, so the next play starts from its own first frame.
//! - **One tessellation per asset frame.** The shown time is on the asset's frame grid and the built paths are kept
//!   by (time, bounds): a parent's re-render between two frames paints the kept paths.
//! - **Reduce Motion** (`App::reduce_motion`, or the player's own) shows the span's first frame and asks for nothing.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    canvas, point, px, App, Bounds, Context, FillOptions, FillRule, IntoElement, Path, PathBuilder,
    PathStyle, Pixels, Render, Rgba, StrokeOptions, Styled, Window,
};
use lyon_tessellation::{LineCap, LineJoin};

use super::{draws, Cap, Draw, DrawStyle, Join, LoopMode, Scene, Seg, VectorPlayer};

enum Clock {
    /// The instant of the last draw while moving (`None` at rest).
    Live(Option<Instant>),
    Manual,
}

/// The paths last built, and the (time, bounds) they were built for.
#[derive(Default)]
struct Built {
    key: Option<(u64, [u32; 4])>,
    paths: Vec<(Path<Pixels>, Rgba)>,
}

/// A view that draws a [`VectorPlayer`] filling its box, and asks for frames only while it plays.
pub struct VectorView {
    player: VectorPlayer,
    clock: Clock,
    frames_asked: usize,
    ticking: bool,
    built: Rc<RefCell<Built>>,
}

impl VectorView {
    /// A view of `player` on the live clock.
    pub fn new(player: VectorPlayer) -> Self {
        VectorView {
            player,
            clock: Clock::Live(None),
            frames_asked: 0,
            ticking: false,
            built: Rc::default(),
        }
    }

    /// The view on a manual clock: time moves only by [`Self::advance`].
    #[must_use]
    pub fn with_manual_clock(mut self) -> Self {
        self.clock = Clock::Manual;
        self
    }

    /// The player.
    pub fn player(&self) -> &VectorPlayer {
        &self.player
    }

    /// Draws another player from now on.
    pub fn set_player(&mut self, player: VectorPlayer, cx: &mut Context<Self>) {
        self.player = player;
        *self.built.borrow_mut() = Built::default();
        self.rest_clock();
        cx.notify();
    }

    /// Plays `marker` (`None`: the whole timeline) as `mode` says (`None`: still). True when that changed what plays;
    /// the same marker and mode again keep their place and draw nothing new.
    pub fn play(
        &mut self,
        marker: Option<&str>,
        mode: Option<LoopMode>,
        cx: &mut Context<Self>,
    ) -> bool {
        let changed = self.player.set_play(marker, mode);
        if changed {
            self.rest_clock();
            cx.notify();
        }
        changed
    }

    /// `dt` seconds on (a manual clock's only time).
    pub fn advance(&mut self, dt: f64, cx: &mut Context<Self>) {
        if self.player.needs_frame_reduced(cx.reduce_motion()) {
            self.player.advance(dt);
            cx.notify();
        }
    }

    /// Frames this view has asked for since it opened (a gate counts them across draws at rest).
    pub fn frames_asked(&self) -> usize {
        self.frames_asked
    }

    /// Whether the next frame draws anything new (the system's Reduce Motion included).
    pub fn needs_frame(&self, cx: &App) -> bool {
        self.player.needs_frame_reduced(cx.reduce_motion())
    }

    fn rest_clock(&mut self) {
        if let Clock::Live(last) = &mut self.clock {
            *last = None;
        }
    }
}

impl Render for VectorView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = cx.reduce_motion();
        let moving = self.player.needs_frame_reduced(reduced);
        if let Clock::Live(last) = &mut self.clock {
            if moving {
                let now = Instant::now();
                if let Some(then) = last.replace(now) {
                    self.player.advance(now.duration_since(then).as_secs_f64());
                }
            } else {
                *last = None;
            }
        }
        // Asked again after the advance: a once that reached its end this frame rests now.
        if self.player.needs_frame_reduced(reduced) {
            match self.clock {
                Clock::Manual => self.frames_asked += 1,
                Clock::Live(_) if !self.ticking => {
                    self.ticking = true;
                    self.frames_asked += 1;
                    let wait = Duration::from_secs_f64(self.player.until_next_frame());
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(wait).await;
                        let woke = this.update(cx, |view, cx| {
                            view.ticking = false;
                            cx.notify();
                        });
                        drop(woke);
                    })
                    .detach();
                }
                Clock::Live(_) => {}
            }
        }
        let scene = self.player.scene().clone();
        let time = self.player.frame_time(reduced);
        let built = self.built.clone();
        canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, (), window, _| {
                paint_kept(&scene, time, bounds, &built, window);
            },
        )
        .size_full()
    }
}

fn bounds_key(bounds: Bounds<Pixels>) -> [u32; 4] {
    [
        f32::from(bounds.origin.x).to_bits(),
        f32::from(bounds.origin.y).to_bits(),
        f32::from(bounds.size.width).to_bits(),
        f32::from(bounds.size.height).to_bits(),
    ]
}

/// Paints `scene` at `time` into `bounds` from the kept paths, building them again only for a new time or box.
fn paint_kept(
    scene: &Scene,
    time: f64,
    bounds: Bounds<Pixels>,
    built: &RefCell<Built>,
    window: &mut Window,
) {
    let key = (time.to_bits(), bounds_key(bounds));
    let mut built = built.borrow_mut();
    if built.key != Some(key) {
        let list = draws(
            scene,
            time,
            f32::from(bounds.size.width),
            f32::from(bounds.size.height),
        );
        built.paths = build_paths(&list, bounds.origin);
        built.key = Some(key);
    }
    for (path, color) in &built.paths {
        window.paint_path(path.clone(), *color);
    }
}

/// `scene` at `time`, filling its box (fitted, centred): an element that asks for no frame.
pub fn vector_still(scene: Arc<Scene>, time: f64) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window, _| {
            let list = draws(
                &scene,
                time,
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            );
            paint_draws(&list, bounds.origin, window);
        },
    )
    .size_full()
}

/// Paints `list` with its box's top-left corner at `origin`.
pub fn paint_draws(list: &[Draw], origin: gpui::Point<Pixels>, window: &mut Window) {
    for (path, color) in build_paths(list, origin) {
        window.paint_path(path, color);
    }
}

/// Tessellates `list` with its box's top-left corner at `origin`.
fn build_paths(list: &[Draw], origin: gpui::Point<Pixels>) -> Vec<(Path<Pixels>, Rgba)> {
    let at = |p: [f32; 2]| point(origin.x + px(p[0]), origin.y + px(p[1]));
    let mut out = Vec::with_capacity(list.len());
    for draw in list {
        let mut builder = match &draw.style {
            DrawStyle::Fill { even_odd } => PathBuilder::fill().with_style(PathStyle::Fill(
                FillOptions::default().with_fill_rule(if *even_odd {
                    FillRule::EvenOdd
                } else {
                    FillRule::NonZero
                }),
            )),
            DrawStyle::Stroke {
                width,
                cap,
                join,
                miter_limit,
                dash,
            } => {
                let cap = match cap {
                    Cap::Butt => LineCap::Butt,
                    Cap::Round => LineCap::Round,
                    Cap::Square => LineCap::Square,
                };
                let join = match join {
                    Join::Miter => LineJoin::Miter,
                    Join::Round => LineJoin::Round,
                    Join::Bevel => LineJoin::Bevel,
                };
                let options = StrokeOptions::default()
                    .with_line_width(*width)
                    .with_line_cap(cap)
                    .with_line_join(join)
                    .with_miter_limit(miter_limit.max(StrokeOptions::MINIMUM_MITER_LIMIT));
                let builder =
                    PathBuilder::stroke(px(*width)).with_style(PathStyle::Stroke(options));
                // draws() leaves a dash pattern only when it is coarse enough to tessellate.
                if dash.iter().any(|d| *d > 0.0) {
                    let dash: Vec<Pixels> = dash.iter().map(|d| px(d.max(0.0))).collect();
                    builder.dash_array(&dash)
                } else {
                    builder
                }
            }
        };
        let mut open = false;
        for seg in &draw.path {
            match *seg {
                Seg::Move(p) => {
                    if open {
                        builder.close();
                    }
                    builder.move_to(at(p));
                    open = true;
                }
                Seg::Line(p) => builder.line_to(at(p)),
                Seg::Quad(c, p) => builder.curve_to(at(p), at(c)),
                Seg::Cubic(a, b, p) => builder.cubic_bezier_to(at(p), at(a), at(b)),
                Seg::Close => {
                    builder.close();
                    open = false;
                }
            }
        }
        if let Ok(path) = builder.build() {
            let [r, g, b, a] = draw.rgba;
            out.push((path, Rgba { r, g, b, a }));
        }
    }
    out
}
