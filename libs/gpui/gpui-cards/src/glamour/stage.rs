//! The stage a window's in-frame pictures play on: the conversation window's forecast and heatmap choreography lifted
//! out of the app, for any card and any picture.
//!
//! A [`Stage`] holds one in-frame GPU view per place a host names (its key: a card and a slot in it). Each time the
//! host builds a card it asks [`Stage::picture`] for the place's element, handing the body to show:
//!
//! - **It arrives once, when first seen.** The picture's arrival ([`Arrival`]) starts at its first paint inside its
//!   clip, not when its row was first built: a card that lands while the reader is scrolled up is measured off screen
//!   and arrives when it scrolls into view. While it runs the stage notifies the card's view at the next frame, once a
//!   frame; then it rests and asks for nothing (0 frames).
//! - **A new body moves once.** A body that replaces the one shown slides to it over the same time and rests on it
//!   whole; [`Placed::moved`] says how far, so a value word beside the picture counts with it ([`super::tween`]). A
//!   body of another shape arrives afresh.
//! - **Reduce Motion.** Whole in its first frame, once; a new body swaps at once ([`Unveil::Still`]).
//! - **The pointer lifts what it is on.** A lit picture ([`Body::Lit`]) at rest is drawn again when the pointer moves
//!   over it or leaves (its place in the picture is the program's to read): a frame per move, none while it is still.
//! - **A lit picture's light has room.** Its view is laid out past its box by [`Picture::bleed`] on every side (the box
//!   still sizes the row and reads the pointer); the texture is transparent there but for the light.
//!
//! Both programs draw through one view type ([`Shot`]): the kit's chart ([`Body::Chart`], a forecast, a heatmap) and
//! the lit pictures ([`Body::Lit`], [`super::shine`]).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use vulpine_gpui_components::gpu_view::{gpu_view, gpu_view_seen, Content, GpuView, MetalTarget};
use vulpine_gpui_components::gpui::{
    canvas, div, px, AnyElement, Bounds, EntityId, InteractiveElement, IntoElement, MouseMoveEvent,
    ParentElement, Pixels, StatefulInteractiveElement, Styled, Window,
};
use vulpine_gpui_components::view3d::arrival::{Arrival, Morph};
use vulpine_gpui_components::view3d::chart::{ChartBody, PlotColors, Tiling, Unveil};
use vulpine_gpui_components::view3d::chart_frame::ChartPicture;
use vulpine_gpui_components::view3d::chart_morph::PlotValues;
use vulpine_gpui_components::view3d::program_frame::{draw, Program, Programmed};
use vulpine_gpui_components::view3d::reflected::Reflection;
use vulpine_gpui_surface::Wake;

use super::picture::{Paint, Picture};
use super::shine::Shine;

/// What a place shows: a chart of the kit's or a lit picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Chart(ChartBody),
    Lit(Picture),
}

impl Body {
    /// The body's kind in a word.
    pub fn kind(&self) -> &'static str {
        match self {
            Body::Chart(chart) => chart.kind(),
            Body::Lit(picture) => picture.kind(),
        }
    }

    /// Why its program cannot draw it, if it cannot.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Body::Chart(chart) => chart.check(),
            Body::Lit(picture) => picture.check(),
        }
    }
}

impl Morph for Body {
    fn between(&self, to: &Body, t: f32) -> Option<Body> {
        match (self, to) {
            (Body::Chart(a), Body::Chart(b)) => a.between(b, t).map(Body::Chart),
            (Body::Lit(a), Body::Lit(b)) => a.between(b, t).map(Body::Lit),
            _ => None,
        }
    }
}

/// Keep data and geometry in the *same* arrival. A new range may have the very same
/// normalized heights, and a refresh between paints starts at the clock's current sample.
#[derive(Clone, Debug, PartialEq)]
struct Frame {
    body: Body,
    values: Option<Rc<PlotValues>>,
}

impl Morph for Frame {
    fn between(&self, to: &Self, t: f32) -> Option<Self> {
        match (&self.values, &to.values) {
            (Some(a), Some(b)) => {
                let (Body::Chart(ChartBody::Plot(from)), Body::Chart(ChartBody::Plot(target))) =
                    (&self.body, &to.body)
                else {
                    return None;
                };
                let (plot, values) = a.between(from, b, target, t)?;
                Some(Self {
                    body: Body::Chart(ChartBody::Plot(plot)),
                    values: Some(Rc::new(values)),
                })
            }
            (None, None) => Some(Self {
                body: self.body.between(&to.body, t)?,
                values: None,
            }),
            _ => None,
        }
    }
}

/// The colors and shapes a window's pictures wear: the chart's and the lit pictures', from the card's look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dress {
    pub palette: PlotColors,
    pub shape: Tiling,
    pub paint: Paint,
}

/// One frame of one view: what its program draws.
#[derive(Clone, Debug, PartialEq)]
pub enum Shot {
    /// Boxed: a chart's palette makes its picture several times a lit picture's size.
    Chart(Box<ChartPicture>),
    Reflected {
        picture: Box<ChartPicture>,
        motion: Option<f64>,
    },
    Lit(Shine),
}

/// Extra room on each side, in points. Does not affect layout or hit testing.
pub const REFLECTION_MARGIN: f32 = 12.;

/// The stage's in-frame renderer. A chart's reflection borrows its own
/// picture, keeping lettering and other blocks out of the light field.
#[derive(Default)]
pub struct PictureContent(Reflection);

impl Content for PictureContent {
    type Snapshot = Shot;

    fn render(
        &mut self,
        frame: &mut MetalTarget<'_>,
        shot: &Shot,
    ) -> vulpine_gpui_components::gpui::Result<()> {
        if let Shot::Reflected { picture, motion } = shot {
            self.0.draw(
                frame,
                picture.as_ref(),
                REFLECTION_MARGIN,
                picture.palette.ground,
                *motion,
            )
        } else {
            self.reset();
            draw(frame, shot)
        }
    }

    fn reset(&mut self) {
        self.0 = Reflection::default();
    }
}

impl Programmed for Shot {
    fn program(&self) -> &'static Program {
        match self {
            Shot::Chart(picture) | Shot::Reflected { picture, .. } => picture.program(),
            Shot::Lit(shine) => shine.program(),
        }
    }

    fn check(&self) -> Result<(), String> {
        match self {
            Shot::Chart(picture) | Shot::Reflected { picture, .. } => picture.check(),
            Shot::Lit(shine) => shine.check(),
        }
    }

    fn uniforms(&self, size: [u32; 2], scale: f32) -> Vec<f32> {
        match self {
            Shot::Chart(picture) | Shot::Reflected { picture, .. } => picture.uniforms(size, scale),
            Shot::Lit(shine) => shine.uniforms(size, scale),
        }
    }

    fn data(&self) -> Vec<f32> {
        match self {
            Shot::Chart(picture) | Shot::Reflected { picture, .. } => picture.data(),
            Shot::Lit(shine) => shine.data(),
        }
    }

    fn clear(&self) -> [f32; 4] {
        match self {
            Shot::Chart(picture) | Shot::Reflected { picture, .. } => picture.clear(),
            Shot::Lit(shine) => shine.clear(),
        }
    }
}

/// A move under way: the body it began from and how far it has run (0..=1, eased).
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub from: Body,
    pub t: f32,
}

/// A place's picture for this frame.
pub struct Placed {
    /// The picture, filling its parent: the host gives it its node, its name and its size.
    pub element: AnyElement,
    /// While the picture slides from a body it replaced: what a value word beside it counts from, and how far.
    pub moved: Option<Moved>,
    /// Unrounded data used by the current shader frame during a value-space move.
    pub values: Option<Rc<PlotValues>>,
    /// The column actually lit in this frame, including during a retarget.
    pub highlight: Option<usize>,
}

/// What a host hears from its stage (each a plain function; the defaults do nothing).
pub struct Hooks<K> {
    /// A frame was asked of the window (a host's frame counter).
    pub asked: fn(),
    /// A place's view was registered: its key, its first body, the view (a host's log, a gate's probe).
    pub opened: fn(&K, &Body, &GpuView<Shot>),
    /// The window cannot register a view (said once): the host draws its pictures another way.
    pub failed: fn(&str),
}

impl<K> Default for Hooks<K> {
    fn default() -> Self {
        Hooks {
            asked: || {},
            opened: |_, _, _| {},
            failed: |_| {},
        }
    }
}

impl<K> Clone for Hooks<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K> Copy for Hooks<K> {}

/// What a stage reads the time from.
#[derive(Clone, Default)]
pub enum Timekeeper {
    /// The process's monotonic clock (seconds from the first ask).
    #[default]
    Wall,
    /// A clock the host sets, seconds: a film or a test steps it frame by frame, so every frame is the same picture
    /// run to run.
    Hand(Rc<Cell<f64>>),
}

impl Timekeeper {
    fn now(&self) -> f64 {
        match self {
            Timekeeper::Wall => {
                static START: OnceLock<Instant> = OnceLock::new();
                START.get_or_init(Instant::now).elapsed().as_secs_f64()
            }
            Timekeeper::Hand(at) => at.get(),
        }
    }
}

/// One place's view: its motion, whether a frame is already asked for, when its picture was first seen since its
/// motion began (set from inside a paint, read at the next build), and where the pointer is over it.
struct Held<K> {
    key: K,
    view: GpuView<Shot>,
    arrival: Arrival<Frame>,
    asked: Rc<Cell<bool>>,
    sighted: Rc<Cell<Option<f64>>>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    pointer: Rc<Cell<Option<[f32; 2]>>>,
}

/// A window's in-frame pictures, one view per place (its texture is the place's size).
pub struct Stage<K> {
    held: Vec<Held<K>>,
    /// Why this window cannot register a view (said once; its pictures are drawn another way).
    failed: Option<String>,
    /// How a picture arrives: the arrival, or whole at once under Reduce Motion.
    motion: Unveil,
    hooks: Hooks<K>,
    clock: Timekeeper,
    reflect: bool,
}

impl<K> Default for Stage<K> {
    fn default() -> Self {
        Stage {
            held: Vec::new(),
            failed: None,
            motion: Unveil::default(),
            hooks: Hooks::default(),
            clock: Timekeeper::default(),
            reflect: false,
        }
    }
}

/// The pointer's place in a picture laid out at `bounds`, points from its top left, to the half point; `None`
/// outside it.
fn pointer_in(
    bounds: Option<Bounds<Pixels>>,
    at: vulpine_gpui_components::gpui::Point<Pixels>,
) -> Option<[f32; 2]> {
    let b = bounds?;
    if !b.contains(&at) {
        return None;
    }
    let half = |v: Pixels| (f32::from(v) * 2.0).round() / 2.0;
    Some([half(at.x - b.origin.x), half(at.y - b.origin.y)])
}

impl<K: Clone + PartialEq + 'static> Stage<K> {
    /// A stage whose pictures arrive as `motion` says.
    pub fn moving(motion: Unveil) -> Stage<K> {
        Stage {
            motion,
            ..Stage::default()
        }
    }

    /// The same stage, heard by `hooks`.
    pub fn heard(mut self, hooks: Hooks<K>) -> Stage<K> {
        self.hooks = hooks;
        self
    }

    /// The same stage on `clock` (a film's or a test's hand-set clock).
    pub fn timed_by(mut self, clock: Timekeeper) -> Stage<K> {
        self.clock = clock;
        self
    }

    /// Reflect a chart's own colours into its surrounding padding.
    pub fn reflected(mut self) -> Self {
        self.reflect = true;
        self
    }

    /// Whether the window refused a view (every picture is then the host's to draw another way).
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// How many places hold a view.
    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// The place `key`'s picture: `body` drawn in `dress` at its motion's step now (a new `body` for a known place
    /// moves the picture to it); `None` when the window cannot draw one. `card` is the view that builds the element:
    /// while the motion runs it is notified at the next frame, once a frame; while the motion waits to be seen, the
    /// picture's first paint inside the clip asks for that frame.
    pub fn picture(
        &mut self,
        key: &K,
        card: EntityId,
        body: Body,
        dress: &Dress,
        window: &mut Window,
    ) -> Option<Placed> {
        self.picture_with_values(key, card, body, dress, window, None)
    }

    /// Like [`Self::picture`], with a plot's original values and domain for a rescaling axis.
    /// The current sample is returned alongside the element, before display rounding.
    pub fn picture_with_values(
        &mut self,
        key: &K,
        card: EntityId,
        body: Body,
        dress: &Dress,
        window: &mut Window,
        values: Option<PlotValues>,
    ) -> Option<Placed> {
        if self.failed.is_some() {
            return None;
        }
        let frame = Frame {
            body,
            values: values.map(Rc::new),
        };
        let hooks = self.hooks;
        let known = self.held.iter().position(|h| h.key == *key);
        let at = match known {
            Some(at) => at,
            None => match GpuView::register(window, PictureContent::default()) {
                Ok(view) => {
                    (hooks.opened)(key, &frame.body, &view);
                    self.held.push(Held {
                        key: key.clone(),
                        view,
                        arrival: Arrival::new(self.motion, frame.clone()),
                        asked: Rc::default(),
                        sighted: Rc::default(),
                        bounds: Rc::default(),
                        pointer: Rc::default(),
                    });
                    self.held.len() - 1
                }
                Err(why) => {
                    let why = format!("{why:#}");
                    (hooks.failed)(&why);
                    self.failed = Some(why);
                    return None;
                }
            },
        };
        let timer = self.clock.clone();
        let held = &mut self.held[at];
        let clock = timer.now();
        held.arrival.refresh(frame, clock);
        if let Some(seen) = held.sighted.take() {
            held.arrival.seen(seen);
        }
        let from = held.arrival.from().map(|f| f.body.clone());
        let step = held.arrival.at(clock);
        if step.wake == Wake::Frame && !held.asked.replace(true) {
            // The motion runs: the card is drawn again in the next frame (a notify inside a render is not honored).
            let asked = held.asked.clone();
            window.on_next_frame(move |_, cx| {
                asked.set(false);
                cx.notify(card);
            });
            (hooks.asked)();
        }
        let resting = step.wake == Wake::Idle && step.intro >= 1.0 && step.moved.is_none();
        // A lit picture's view is drawn past its layout box by its bleed, so its light has room
        let bleed = match &step.body.body {
            Body::Lit(picture) => Some(px(picture.bleed())),
            Body::Chart(_) => None,
        };
        let reflected = self.reflect && bleed.is_none();
        let highlight = match &step.body.body {
            Body::Chart(ChartBody::Plot(plot)) => plot.highlight,
            _ => None,
        };
        let shot = Arc::new(match step.body.body {
            Body::Chart(chart) => {
                let picture = Box::new(ChartPicture {
                    chart,
                    palette: dress.palette,
                    shape: dress.shape,
                    intro: step.intro,
                });
                if reflected {
                    Shot::Reflected {
                        picture,
                        motion: (step.wake == Wake::Frame).then_some(clock),
                    }
                } else {
                    Shot::Chart(picture)
                }
            }
            Body::Lit(picture) => Shot::Lit(Shine {
                picture,
                paint: dress.paint,
                intro: step.intro,
                // the pointer lifts a picture at rest; one that moves is not pulled about
                pointer: held.pointer.get().filter(|_| resting),
            }),
        });
        let element = if held.arrival.waiting() {
            // The motion starts at the first paint the reader can see; that paint asks for the frame that steps it.
            let sighted = held.sighted.clone();
            gpu_view_seen(&held.view, shot, move |window, _| {
                sighted.set(Some(timer.now()));
                window.on_next_frame(move |_, cx| cx.notify(card));
                (hooks.asked)();
            })
        } else {
            gpu_view(&held.view, shot)
        };
        let element =
            if let Some(bleed) = bleed.or_else(|| reflected.then(|| px(REFLECTION_MARGIN))) {
                let layer = div().relative().size_full().child(
                    element
                        .absolute()
                        .top(-bleed)
                        .left(-bleed)
                        .right(-bleed)
                        .bottom(-bleed),
                );
                if reflected {
                    layer.into_any_element()
                } else {
                    let (keep, read) = (held.bounds.clone(), held.bounds.clone());
                    let (moving, leaving) = (held.pointer.clone(), held.pointer.clone());
                    layer
                        .id("glamour-pointer")
                        .child(
                            canvas(move |b, _, _| keep.set(Some(b)), |_, (), _, _| ())
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                        )
                        .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
                            let at = pointer_in(read.get(), e.position);
                            if moving.replace(at) != at {
                                cx.notify(card);
                            }
                        })
                        .on_hover(move |inside, _, cx| {
                            if !*inside && leaving.replace(None).is_some() {
                                cx.notify(card);
                            }
                        })
                        .into_any_element()
                }
            } else {
                element.size_full().into_any_element()
            };
        let moved = step.moved.zip(from).map(|(t, from)| Moved { from, t });
        Some(Placed {
            element,
            moved,
            values: step.moved.and(step.body.values),
            highlight,
        })
    }

    /// Where the place `key`'s picture was last laid out in its window (a gate's pointer, a probe); `None` before
    /// a lit picture's first frame, and for a chart (it reads no pointer).
    pub fn bounds(&self, key: &K) -> Option<Bounds<Pixels>> {
        self.held
            .iter()
            .find(|h| h.key == *key)
            .and_then(|h| h.bounds.get())
    }

    /// The places `gone` answers true for leave (their textures with them).
    pub fn forget(&mut self, gone: impl Fn(&K) -> bool) {
        self.held.retain(|h| !gone(&h.key));
    }

    /// Every view goes (a place drawn again registers a new one and arrives).
    pub fn clear(&mut self) {
        self.held.clear();
    }
}

#[cfg(test)]
mod tests {
    use vulpine_gpui_components::gpui::{point, px, size, Bounds};
    use vulpine_gpui_components::view3d::arrival::Morph;
    use vulpine_gpui_components::view3d::chart::{ChartBody, Day};

    use super::super::picture::Picture;
    use super::{pointer_in, Body};

    #[test]
    fn equal_unit_heights_but_new_values_still_start_a_move() {
        use super::{Arrival, Frame, PlotValues, Unveil};
        use vulpine_gpui_components::view3d::chart::{Mark, UnitPlot};
        let frame = |max: f64| Frame {
            body: Body::Chart(ChartBody::Plot(UnitPlot {
                mark: Mark::Bar,
                count: 1,
                tops: vec![0.5],
                floors: vec![0.],
                stacked: false,
                highlight: None,
                forecast: None,
                threshold: None,
                band: None,
                ticks: vec![0., 1.],
            })),
            values: Some(
                PlotValues {
                    domain: [0., max],
                    series: vec![vec![max / 2.]],
                    threshold: None,
                    band: None,
                }
                .into(),
            ),
        };
        let mut motion = Arrival::new(Unveil::Intro, frame(20.));
        motion.seen(0.);
        motion.refresh(frame(40.), 1.);
        motion.seen(1.);
        let mid = motion.at(1.45);
        assert!(mid.moved.is_some());
        assert_eq!(mid.body.values.unwrap().series[0], [15.]);
        motion.refresh(frame(80.), 1.45);
        assert_eq!(motion.at(1.45).body.values.unwrap().domain, [0., 30.]);
    }

    const TONE: [f32; 4] = [0.2, 0.8, 0.6, 1.0];

    #[test]
    fn a_body_slides_only_to_one_of_its_own_program_and_shape() {
        let gauge = |value| Body::Lit(Picture::Gauge { value, tone: TONE });
        let days = Body::Chart(ChartBody::Forecast(vec![Day {
            high: 20.0,
            low: 10.0,
            rain: 0.0,
        }]));
        assert_eq!(gauge(0.25).between(&gauge(0.75), 0.5), Some(gauge(0.5)));
        assert_eq!(
            gauge(0.2).between(&days, 0.5),
            None,
            "a chart is not a gauge"
        );
        assert_eq!(days.between(&days, 0.5), Some(days.clone()));
        assert_eq!((gauge(0.2).kind(), days.kind()), ("gauge", "forecast"));
        assert!(gauge(2.0).check().is_err());
    }

    #[test]
    fn the_pointer_is_read_in_the_pictures_own_points_to_the_half_point() {
        let bounds = Some(Bounds {
            origin: point(px(100.0), px(40.0)),
            size: size(px(300.0), px(30.0)),
        });
        assert_eq!(
            pointer_in(bounds, point(px(110.26), px(47.74))),
            Some([10.5, 7.5])
        );
        assert_eq!(pointer_in(bounds, point(px(99.0), px(47.0))), None);
        assert_eq!(pointer_in(None, point(px(110.0), px(47.0))), None);
    }
}
