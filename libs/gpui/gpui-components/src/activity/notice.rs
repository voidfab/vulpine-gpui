//! Opt-in envelope for an LED tour. One premultiplied distance field under
//! the existing native matrix and words. The six lamps show the actual stop.

use super::*;
use crate::gpu_view::{gpu_view, GpuView};
use crate::program_frame::{Program, ProgramContent, Programmed};
use gpui::AnyElement;
use std::sync::{Arc, OnceLock};
use vulpine_gpui_motion::morph::pill::{ExpansionFrame, PillExpansion, Rect, SWAP};

const SIZE: [f32; 2] = [344., 144.];

#[derive(Clone, Debug, PartialEq)]
pub struct NoticeFrame {
    pose: ExpansionFrame,
    tint: Rgba,
    stage: usize,
    count: usize,
    trace: f32,
}

impl NoticeFrame {
    fn inset(&self) -> f32 {
        // Follow the wider lobe, not a linear interpolation between the two
        // final insets: early in the spring the body is still narrower.
        let [head, body] = self.pose.lobes();
        (head[0] - head[2]).min(body[0] - body[2]) + 17.
    }
    /// `age` is measured from the change, not from the start of the tour.
    pub fn at(at: At, tour: &Tour, age: f64) -> Self {
        let dwell = tour.dwell.max(1) as f64 * clock::STEP_SECS;
        let morph = PillExpansion::new(
            Rect::new(70., 14., 204., 56.),
            Rect::new(18., 14., 308., 110.),
        );
        let pose = morph.at(age, dwell);
        let tint = tour.shown(at).map_or(INK, |s| {
            let end = s.to.0.tint;
            s.from.map_or(end, |(stop, _)| mix(stop.tint, end, s.mix))
        });
        Self {
            pose,
            tint,
            stage: at.to,
            count: tour.stops.len(),
            trace: ((age / dwell - 0.13) / 0.50).clamp(0., 1.) as f32,
        }
    }
}

impl Programmed for NoticeFrame {
    fn program(&self) -> &'static Program {
        static SOURCE: OnceLock<String> = OnceLock::new();
        static PROGRAM: OnceLock<Program> = OnceLock::new();
        PROGRAM.get_or_init(|| Program {
            label: "status-notice",
            vertex: "triangle",
            fragment: "plate",
            wgsl: SOURCE.get_or_init(|| {
                format!(
                    "{}\n{}",
                    vulpine_gpui_motion::wgsl::SMIN,
                    include_str!("notice.wgsl")
                )
            }),
        })
    }
    fn uniforms(&self, size: [u32; 2], _: f32) -> Vec<f32> {
        let [a, b] = self.pose.lobes();
        let mut v = vec![
            SIZE[0] / size[0] as f32,
            SIZE[1] / size[1] as f32,
            self.pose.neck(),
            self.pose.t,
        ];
        v.extend(a);
        v.extend(b);
        v.extend([
            self.tint.r,
            self.tint.g,
            self.tint.b,
            self.trace,
            self.stage as f32,
            self.count as f32,
            0.,
            0.,
        ]);
        v
    }
    fn data(&self) -> Vec<f32> {
        // 160 chords, indexed in x. Arc length, not x, sets the pen speed.
        static CURVE: OnceLock<Vec<f32>> = OnceLock::new();
        CURVE
            .get_or_init(|| {
                let mut curve = Vec::with_capacity(322);
                let (mut length, mut last) = (0., 0.);
                for i in 0..=160 {
                    let x = i as f32 / 160. - 0.5;
                    let y = (x * 52.).sin() * (-40. * x * x).exp() * 13.;
                    if i > 0 {
                        length += (y - last).hypot(254. / 160.);
                    }
                    curve.extend([y, length]);
                    last = y;
                }
                for pair in curve.as_chunks_mut::<2>().0 {
                    pair[1] /= length;
                }
                curve
            })
            .clone()
    }
    fn clear(&self) -> [f32; 4] {
        [0.; 4]
    }
}

#[derive(Default)]
pub(super) struct Card {
    view: Option<GpuView<NoticeFrame>>,
    last: Option<ExpansionFrame>,
    interrupted: Option<ExpansionFrame>,
    seconds: Option<f64>,
}

impl Card {
    pub(super) fn interrupt(&mut self) {
        self.interrupted = self.last;
    }
}

impl TourView {
    /// Reserve the full footprint, so opening the card cannot move a sibling.
    pub fn expanding(mut self) -> Self {
        self.notice = Some(Card::default());
        self
    }

    /// A capture owns the substep clock alongside the LED clock.
    pub fn hold_seconds(&mut self, seconds: f64) {
        self.fixed = Some((seconds / clock::STEP_SECS) as u64);
        if let Some(card) = &mut self.notice {
            card.seconds = Some(seconds);
        }
    }

    pub(super) fn draw_notice(&mut self, at: At, reduced: bool, window: &mut Window) -> AnyElement {
        let k = crate::activity::rows::row_scale(self.scale);
        let moving = self.moving(reduced);
        let finished = self.elapsed().is_none_or(|s| self.tour.finished(s));
        let card = self.notice.as_mut().expect("enabled");
        let now = clock::since_start(Instant::now()).as_secs_f64();
        let fraction = if let Some(time) = card.seconds {
            time - self.fixed.unwrap_or_default() as f64 * clock::STEP_SECS
        } else if self.fixed.is_none() && clock::held().is_none() {
            now.rem_euclid(clock::STEP_SECS)
        } else {
            0.
        };
        let age = at.to_step as f64 * clock::STEP_SECS + fraction;
        let mut picture =
            NoticeFrame::at(at, &self.tour, if reduced || finished { 0. } else { age });
        if let Some(pose) = card.interrupted {
            if !reduced && !finished && at.to == 0 && age < SWAP {
                picture.pose = pose.closing(age);
            } else {
                card.interrupted = None;
            }
        }
        card.last = Some(picture.pose);
        if card.view.is_none() {
            card.view = GpuView::register(window, ProgramContent::<NoticeFrame>::default()).ok();
        }
        let shown = self.tour.shown(at).expect("a nonempty tour");
        let Some(view) = &card.view else {
            return pill(self.id.clone(), self.name, shown, reduced, k).into_any_element();
        };
        if moving && clock::held().is_none() && picture.pose.t != 0. {
            window.request_animation_frame();
        }
        let (_, emblem, label) = face(shown, reduced, k, true);
        let x = picture.inset();
        let plate = gpu_view(view, Arc::new(picture)).absolute().inset_0();
        labeled(self.id.clone(), Role::Status, self.name)
            .value(shown.to.0.label.to_string())
            .relative()
            .flex_none()
            .w(px(SIZE[0] * k))
            .h(px(SIZE[1] * k))
            .child(plate)
            .child(
                div()
                    .absolute()
                    .left(px(x * k))
                    .top(px(14. * k))
                    .flex()
                    .items_center()
                    .h(px(PILL_HEIGHT * k))
                    .gap(px(14. * k))
                    .child(emblem)
                    .child(label),
            )
            .into_any_element()
    }
}

#[test]
fn the_emblem_stays_inside_the_edge_at_every_substep() {
    let tour = Tour::sample();
    for tick in 0..480 {
        let shot = NoticeFrame::at(tour.at(0), &tour, tick as f64 / 240.);
        for y in [22., 62.] {
            assert!(
                shot.pose.distance([shot.inset(), y]) < -1.,
                "tick {tick}, y={y}"
            );
        }
    }
}
