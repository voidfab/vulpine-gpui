//! The kit's chart drawn inside GPUI's frame: [`super::chart`]'s program as a [`crate::gpu_view::Content`], for a chart
//! that sits in flow in a card (clipped by the card's rounded corners, scrolled with its list, under tooltips and
//! popovers) instead of on a surface3d layer of its own.
//!
//! - **One program.** The chart's WGSL ([`super::chart::SHADER`]) is translated to Metal by wgpu's own naga (its
//!   WGSL front end and MSL back end, already linked by `surface3d`), once per process, and compiled once per device
//!   and color format. Its uniform block ([`super::chart::uniform_floats`]) and data buffer ([`super::chart::pack`])
//!   are the surface3d view's, so the picture is the same picture.
//! - **Drawn when it changes.** The view draws its texture when the picture changes (a new body, a resize, the
//!   window's color format, the wipe's next step) and composites it on every other frame.
//! - **One wipe, the host's to step**. A picture carries how far its wipe has run ([`ChartPicture::intro`]; 1 is the
//!   whole picture). A [`Reveal`] is the surface3d chart's wipe for a host that draws in frame: asked where the wipe is
//!   each time the picture's element is built, it answers [`Wake::Frame`] while the wipe runs (the host asks its window
//!   for one more frame) and [`Wake::Idle`] for good after [`super::chart::INTRO_S`], so a window at rest draws
//!   nothing. Reduce Motion ([`Unveil::Still`]) is whole at once.
//! - **Started when seen**. The wipe's clock starts at the picture's first paint inside its clip ([`Reveal::seen`]; the
//!   host learns of it from [`crate::gpu_view::gpu_view_seen`]), not when its element is first built: a card built and
//!   measured off screen (the reader scrolled up) wipes in when it scrolls into view.
//! - **A new body moves once** (the showcase's 0.9 s morph). [`Reveal::refresh`] takes a body that replaces the one
//!   shown: the picture slides from what it shows to the new body over the chart's intro
//!   ([`super::chart_morph::between`]), started when next seen, then rests on the new body's whole picture. A body of
//!   another shape wipes in afresh; Reduce Motion swaps it at once.

use gpui::Result as GpuResult;

use super::arrival::{Arrival, Morph};
use super::chart::{pack, uniform_floats, ChartBody, PlotColors, Tiling, Unveil, SHADER};
use super::chart_morph::between;
use super::program_frame::{draw, Program, Programmed};
use crate::gpu_view::{Content, MetalTarget};
use vulpine_gpui_surface::Wake;

/// What a chart view draws: the chart in a window's look, its wipe at `intro`.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartPicture {
    pub chart: ChartBody,
    pub palette: PlotColors,
    pub shape: Tiling,
    /// How far the wipe has run, 0..=1 ([`Reveal::at`]); 1 is the whole picture.
    pub intro: f32,
}

/// One picture's motion: its wipe on arrival, or its move from a body it replaced to the new one; started when the
/// picture is first seen ([`Reveal::seen`]), run for the chart's intro, then at rest for good. An [`Arrival`] of a
/// chart (the choreography is every picture's now).
#[derive(Clone, Debug, PartialEq)]
pub struct Reveal(Arrival<ChartBody>);

impl Morph for ChartBody {
    fn between(&self, to: &ChartBody, t: f32) -> Option<ChartBody> {
        between(self, to, t)
    }
}

/// One frame of a [`Reveal`]: the body to draw, how far its wipe has run (1 the whole picture), and whether the host
/// asks its window for another frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub chart: ChartBody,
    pub intro: f32,
    pub wake: Wake,
}

impl Reveal {
    /// `chart`'s wipe on arrival, waiting to be seen; `motion` is the window's (Reduce Motion: [`Unveil::Still`]).
    pub fn new(motion: Unveil, chart: ChartBody) -> Reveal {
        Reveal(Arrival::new(motion, chart))
    }

    /// The picture was painted inside its clip at `now` (seconds on the host's monotonic clock): a motion waiting
    /// to be seen starts here; one already running is not moved.
    pub fn seen(&mut self, now: f64) {
        self.0.seen(now);
    }

    /// Whether the motion waits for the picture's first sight (the host watches its next paint).
    pub fn waiting(&self) -> bool {
        self.0.waiting()
    }

    /// `chart` replaces the body shown, at `now`. A picture at rest or mid-move slides from what it shows now to it
    /// (its clock starts when next seen); a picture still wiping in, or not seen yet, wipes the new body in; a body
    /// of another shape wipes in afresh. Reduce Motion: the new body at once. The same body changes nothing.
    pub fn refresh(&mut self, chart: ChartBody, now: f64) {
        self.0.refresh(chart, now);
    }

    /// The frame at `now`: what to draw and whether the host asks for another frame ([`Wake::Frame`] while the
    /// motion runs, [`Wake::Idle`] at rest and while it waits to be seen).
    pub fn at(&mut self, now: f64) -> Step {
        let step = self.0.at(now);
        Step {
            chart: step.body,
            intro: step.intro,
            wake: step.wake,
        }
    }
}

/// The chart's content for a [`crate::gpu_view::GpuView`]: the device's chart pipeline for the window's format.
#[derive(Default)]
pub struct ChartContent {
    /// Pictures drawn, for a test.
    pub drawn: u64,
}

/// The chart's program for the in-frame painter ([`super::program_frame`], the Metal half every in-frame program
/// shares).
pub static PROGRAM: Program = Program {
    label: "chart",
    wgsl: SHADER,
    vertex: "vs_full",
    fragment: "fs_chart",
};

impl Programmed for ChartPicture {
    fn program(&self) -> &'static Program {
        &PROGRAM
    }

    fn check(&self) -> Result<(), String> {
        self.chart.check()
    }

    fn uniforms(&self, size: [u32; 2], scale: f32) -> Vec<f32> {
        uniform_floats(
            &self.chart,
            &self.palette,
            self.shape,
            (size[0], size[1]),
            scale,
            self.intro.clamp(0.0, 1.0),
        )
        .to_vec()
    }

    fn data(&self) -> Vec<f32> {
        pack(&self.chart)
    }

    fn clear(&self) -> [f32; 4] {
        let [r, g, b, _] = self.palette.ground;
        [r, g, b, 1.0]
    }
}

impl Content for ChartContent {
    type Snapshot = ChartPicture;

    fn render(&mut self, frame: &mut MetalTarget<'_>, picture: &ChartPicture) -> GpuResult<()> {
        draw(frame, picture)?;
        self.drawn += 1;
        Ok(())
    }
}

/// The chart's WGSL as Metal source (the test reads its bindings).
#[cfg(test)]
fn translate(wgsl: &'static str) -> Result<super::program_frame::Translated, String> {
    super::program_frame::translate(&Program { wgsl, ..PROGRAM })
}

#[cfg(test)]
mod tests {
    use super::super::chart::{pack, ChartBody, Day, INTRO_S};
    use super::{translate, Reveal, Unveil, Wake, SHADER};

    fn days(shift: f32) -> ChartBody {
        ChartBody::Forecast(
            (0..5)
                .map(|i| Day {
                    high: 18.0 + i as f32 + shift,
                    low: 7.0 + shift,
                    rain: 0.1 * i as f32,
                })
                .collect(),
        )
    }

    #[test]
    fn a_reveal_waits_to_be_seen_then_runs_the_intro_once_and_rests() {
        let mut reveal = Reveal::new(Unveil::Intro, days(0.0));
        assert!(reveal.waiting());
        let unseen = reveal.at(3.0);
        assert_eq!(
            (unseen.intro, unseen.wake),
            (0.0, Wake::Idle),
            "built off screen: nothing drawn yet, no frame asked"
        );
        assert_eq!(
            reveal.at(39.0).wake,
            Wake::Idle,
            "still unseen, still at rest"
        );
        reveal.seen(40.0);
        assert!(!reveal.waiting());
        reveal.seen(40.5);
        assert_eq!(reveal.at(40.0).intro, 0.0, "the first sight starts it");
        let half = reveal.at(40.0 + INTRO_S / 2.0);
        assert!(
            (half.intro - 0.5).abs() < 1e-6,
            "eased: half way at half time ({})",
            half.intro
        );
        assert_eq!(half.wake, Wake::Frame);
        let late = reveal.at(40.0 + INTRO_S * 0.99);
        assert!(late.intro > 0.99 && late.intro < 1.0, "{}", late.intro);
        assert_eq!(
            late.wake,
            Wake::Frame,
            "the frame that draws it whole is still owed"
        );
        let rest = reveal.at(40.0 + INTRO_S);
        assert_eq!((rest.intro, rest.wake), (1.0, Wake::Idle));
        assert_eq!(reveal.at(4_000.0).wake, Wake::Idle, "never again");
    }

    #[test]
    fn a_refreshed_body_mixes_the_old_and_the_new_half_way_then_rests_on_the_new() {
        let (old, new) = (days(0.0), days(6.0));
        let mut reveal = Reveal::new(Unveil::Intro, old.clone());
        reveal.seen(0.0);
        assert_eq!(reveal.at(INTRO_S).wake, Wake::Idle);
        reveal.refresh(new.clone(), 10.0);
        let waiting = reveal.at(10.0);
        assert_eq!(
            (waiting.chart.clone(), waiting.intro, waiting.wake),
            (old.clone(), 1.0, Wake::Idle),
            "until seen it shows the old body whole"
        );
        reveal.seen(10.0);
        let mid = reveal.at(10.0 + 0.45);
        assert_eq!(mid.wake, Wake::Frame);
        assert_eq!(mid.intro, 1.0, "a move, not a wipe");
        let (o, n, m) = (pack(&old), pack(&new), pack(&mid.chart));
        assert_ne!(m, o, "at 0.45 s of 0.9 s it is not the old body");
        assert_ne!(m, n, "nor the new one");
        assert!(
            o.iter()
                .zip(&n)
                .zip(&m)
                .all(|((o, n), m)| *m >= o.min(*n) && *m <= o.max(*n)),
            "every value between: {o:?} {m:?} {n:?}"
        );
        let rest = reveal.at(10.0 + INTRO_S);
        assert_eq!((rest.chart, rest.wake), (new.clone(), Wake::Idle));
        assert_eq!(reveal.at(99.0).chart, new, "at rest on the new body");
        assert!(!reveal.waiting());
    }

    #[test]
    fn a_refresh_mid_move_starts_from_what_is_shown_and_another_shape_wipes_in() {
        let mut reveal = Reveal::new(Unveil::Intro, days(0.0));
        reveal.seen(0.0);
        reveal.at(INTRO_S);
        reveal.refresh(days(6.0), 1.0);
        reveal.seen(1.0);
        let shown = reveal.at(1.0 + INTRO_S / 2.0).chart;
        reveal.refresh(days(12.0), 1.0 + INTRO_S / 2.0);
        assert_eq!(reveal.at(1.0 + INTRO_S / 2.0).chart, shown, "no jump");
        reveal.seen(2.0);
        reveal.at(2.0 + INTRO_S);
        let ChartBody::Forecast(mut fewer) = days(1.0) else {
            unreachable!()
        };
        fewer.pop();
        reveal.refresh(ChartBody::Forecast(fewer.clone()), 5.0);
        assert!(reveal.waiting());
        reveal.seen(5.0);
        let wipe = reveal.at(5.0);
        assert_eq!(
            (wipe.chart, wipe.intro),
            (ChartBody::Forecast(fewer), 0.0),
            "wiped in afresh"
        );
    }

    #[test]
    fn reduce_motion_is_whole_at_once_a_refresh_swaps_and_the_canary_never_rests() {
        let mut still = Reveal::new(Unveil::Still, days(0.0));
        assert!(!still.waiting());
        let first = still.at(7.0);
        assert_eq!((first.intro, first.wake), (1.0, Wake::Idle));
        still.refresh(days(6.0), 8.0);
        let swapped = still.at(8.0);
        assert_eq!(
            (swapped.chart, swapped.intro, swapped.wake),
            (days(6.0), 1.0, Wake::Idle)
        );
        let mut canary = Reveal::new(Unveil::Canary, days(0.0));
        assert_eq!(canary.at(7.0).wake, Wake::Frame);
        assert_eq!(canary.at(700.0).wake, Wake::Frame);
    }

    #[test]
    fn the_chart_program_translates_to_metal_with_its_buffers_bound() {
        let program = translate(SHADER).expect("the chart's WGSL translates");
        assert!(
            program.source.contains("[[buffer(0)]]"),
            "the uniform block"
        );
        assert!(program.source.contains("[[buffer(1)]]"), "the data");
        assert!(!program.vertex.is_empty() && !program.fragment.is_empty());
        assert!(program.source.contains(&program.fragment));
    }
}
