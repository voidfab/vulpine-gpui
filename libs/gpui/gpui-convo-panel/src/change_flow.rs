//! A bounded split-diff overview. Only the line lengths and the topology of
//! the edit reach the painter; it never retains a second copy of the file.

use gpui::{
    canvas, fill, linear_color_stop, linear_gradient, point, px, size, Bounds, IntoElement,
    PathBuilder, Pixels, Point, Rgba, Styled, Window,
};

use crate::changes::{split_rows_within, DiffKind, Hunk};
use crate::look::Tokens;

const LIMIT: usize = 18;
const STEPS: usize = 24;

/// A contiguous replacement is one junction. A context line is a separate
/// pass-through, even if it happens to be between two edits of equal size.
#[derive(Default)]
struct Run {
    context: bool,
    sides: [Vec<f32>; 2],
}

fn runs(hunk: &Hunk) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for row in split_rows_within(hunk, LIMIT).0 {
        let context = row
            .old
            .as_ref()
            .is_some_and(|l| l.kind == DiffKind::Context);
        if context || runs.last().is_none_or(|r| r.context) {
            runs.push(Run {
                context,
                ..Run::default()
            });
        }
        let run = runs.last_mut().expect("a run was opened");
        for (side, line) in [row.old, row.new].into_iter().enumerate() {
            if let Some(line) = line {
                run.sides[side].push(line.text.chars().take(52).count() as f32 / 52.);
            }
        }
    }
    runs
}

/// Both arms are sampled from the junction outwards. The moving tip uses
/// the very same polyline as the stroke, indexed by traveled distance.
struct Arm {
    points: [Point<Pixels>; STEPS + 1],
    distance: [f32; STEPS + 1],
    side: usize,
    bar: Option<f32>,
}

impl Arm {
    fn new(
        join: Point<Pixels>,
        end: Point<Pixels>,
        tangent: Pixels,
        side: usize,
        bar: Option<f32>,
    ) -> Self {
        let points: [_; STEPS + 1] = std::array::from_fn(|i| {
            let t = i as f32 / STEPS as f32;
            let y = (end.y - join.y) * (t * t * (3. - 2. * t)) + tangent * (t * (1. - t).powi(2));
            join + point((end.x - join.x) * t, y)
        });
        let mut distance = [0.; STEPS + 1];
        for i in 1..=STEPS {
            let d = points[i] - points[i - 1];
            distance[i] = distance[i - 1] + f32::from(d.x).hypot(f32::from(d.y));
        }
        Self {
            points,
            distance,
            side,
            bar,
        }
    }

    fn length(&self) -> f32 {
        self.distance[STEPS]
    }

    fn at(&self, d: f32) -> Point<Pixels> {
        let d = d.clamp(0., self.length());
        let j = self.distance.partition_point(|&x| x < d).clamp(1, STEPS);
        let t = (d - self.distance[j - 1]) / (self.distance[j] - self.distance[j - 1]).max(0.001);
        let a = self.points[j - 1];
        let delta = self.points[j] - a;
        a + point(delta.x * t, delta.y * t)
    }
}

struct Fork {
    arms: Vec<Arm>,
    reach: [f32; 2],
    join: Point<Pixels>,
    context: bool,
}

fn layout(runs: &[Run], b: Bounds<Pixels>) -> (Vec<Fork>, f32) {
    let w = f32::from(b.size.width);
    let h = f32::from(b.size.height);
    // Reserve a slot for a local + or − on a missing side. That keeps
    // insertions and deletions between the same two context lines.
    let totals: [usize; 2] =
        std::array::from_fn(|s| runs.iter().map(|r| r.sides[s].len().max(1)).sum());
    let pitch = (h / totals[0].max(totals[1]).max(1) as f32).min(28. * w / 270.);
    let mut cursor = totals.map(|n| (h - pitch * n as f32) * 0.5);
    let mut forks = Vec::with_capacity(runs.len());
    for run in runs {
        let counts = run.sides.each_ref().map(|side| side.len().max(1));
        let centers: [f32; 2] = std::array::from_fn(|s| cursor[s] + pitch * counts[s] as f32 * 0.5);
        let join = b.origin + point(px(w * 0.5), px((centers[0] + centers[1]) * 0.5));
        let mut fork = Fork {
            arms: Vec::new(),
            reach: [0.; 2],
            join,
            context: run.context,
        };
        for side in 0..2 {
            let sign = if side == 0 { -1. } else { 1. };
            let span = if run.sides[side].is_empty() && runs.len() == 1 {
                0.34
            } else {
                0.23
            };
            // The same tangent on both sides of the fork. Its control
            // points are convex combinations of the two group centers:
            // adjacent runs stay ordered throughout the entire bend.
            let tangent = px(sign * 0.75 * (centers[1] - centers[0]));
            for i in 0..counts[side] {
                let y = cursor[side] + pitch * (i as f32 + 0.5);
                let end = b.origin + point(px(w * (0.5 + sign * span)), px(y));
                let arm = Arm::new(join, end, tangent, side, run.sides[side].get(i).copied());
                fork.reach[side] = fork.reach[side].max(arm.length());
                fork.arms.push(arm);
            }
            cursor[side] += pitch * counts[side] as f32;
        }
        forks.push(fork);
    }
    (forks, pitch)
}

fn alpha(color: Rgba, a: f32) -> Rgba {
    Rgba { a, ..color }
}

fn dot(window: &mut Window, p: Point<Pixels>, radius: f32, color: Rgba) {
    let r = px(radius);
    window.paint_quad(
        fill(Bounds::new(p - point(r, r), size(r * 2., r * 2.)), color).corner_radii(r),
    );
}

impl Fork {
    // Negative on the old side; zero at the junction. Shorter inputs
    // launch later so all arrive together. Outputs cannot start early.
    fn travel(&self, phase: f32) -> f32 {
        let t = phase.clamp(0., 1.);
        (self.reach[0] + self.reach[1]) * (t * t * (3. - 2. * t)) - self.reach[0]
    }

    fn paint(&self, window: &mut Window, palette: [Rgba; 4], phase: f32, k: f32, pitch: f32) {
        let [old, new, context, white] = palette;
        let mut colors = if self.context {
            [context; 2]
        } else {
            [old, new]
        };
        if let Some(missing) = self.arms.iter().find(|a| a.bar.is_none()) {
            colors[missing.side] = colors[1 - missing.side];
        }
        let middle = Rgba {
            r: (colors[0].r + colors[1].r) * 0.5,
            g: (colors[0].g + colors[1].g) * 0.5,
            b: (colors[0].b + colors[1].b) * 0.5,
            a: 1.,
        };
        let travel = self.travel(phase);
        for arm in &self.arms {
            let left = arm.side == 0;
            let color = colors[arm.side];
            let end = arm.points[STEPS];
            let strength = if self.context { 0.34 } else { 1. };
            for (weight, opacity) in [(7., 0.08), (1.8, 0.84)] {
                let mut path = PathBuilder::stroke(px(weight * k));
                path.move_to(self.join);
                for &p in &arm.points[1..] {
                    path.line_to(p);
                }
                if let Ok(path) = path.build() {
                    let a = opacity * strength;
                    window.paint_path(
                        path,
                        linear_gradient(
                            if left { 270. } else { 90. },
                            linear_color_stop(alpha(middle, a), 0.),
                            linear_color_stop(alpha(color, a), 1.),
                        ),
                    );
                }
            }
            if let Some(len) = arm.bar {
                let width = px(k * (11. + len * 51.));
                let height = px((pitch * 0.55).min(11. * k));
                let x = if left { end.x - width } else { end.x };
                let rect = Bounds::new(point(x, end.y - height * 0.5), size(width, height));
                let a = if left || self.context {
                    strength
                } else {
                    0.32 + 0.68 * ((travel - arm.length()) / (15. * k) + 1.).clamp(0., 1.)
                };
                let ramp = linear_gradient(
                    if left { 270. } else { 90. },
                    linear_color_stop(alpha(color, a), 0.),
                    linear_color_stop(alpha(color, a * 0.52), 1.),
                );
                window.paint_quad(fill(rect, ramp).corner_radii(height * 0.25));
                if !self.context {
                    dot(window, end, 2.1 * k, color);
                }
            } else {
                let r = (pitch * 0.41).min(10. * k);
                dot(window, end, 1.5 * r, alpha(color, 0.17));
                dot(window, end, r, color);
                let dark = gpui::rgb(0x0a1424);
                for (x, y) in [(0.6, 0.11), (0.11, if left { 0.6 } else { 0. })] {
                    if y > 0. {
                        let (x, y) = (px(x * r), px(y * r));
                        window.paint_quad(fill(
                            Bounds::new(end - point(x, y), size(x * 2., y * 2.)),
                            dark,
                        ));
                    }
                }
            }
        }
        if self.context {
            return;
        }
        let meet = (1. - travel.abs() / (14. * k)).max(0.);
        if self.arms.len() > 2 {
            dot(window, self.join, 3. * k, middle);
        }
        if phase <= 0. || phase >= 1. {
            return;
        }
        // One pool of light at the fork, not a pile of coincident glows.
        dot(window, self.join, 10. * k, alpha(middle, 0.36 * meet));
        dot(window, self.join, 3. * k, alpha(white, meet));
        if meet >= 1. {
            return;
        }
        let side = usize::from(travel > 0.);
        let d = travel.abs();
        let active = self
            .arms
            .iter()
            .filter(|a| a.side == side && d < a.length());
        // Share the halo while tips are still close. Paint all the cores
        // last so a sibling's glow can't wash out the preceding tip.
        let overlap = (1. - d / (30. * k)).max(0.).powi(2);
        let halo = 1. / (1. + active.clone().count().saturating_sub(1) as f32 * overlap);
        for (r, opacity, ink) in [
            (9., 0.16 * halo, colors[side]),
            (4.5, 0.6 * halo, colors[side]),
            (2.2, 1., white),
        ] {
            for arm in active.clone() {
                let energy = (1. - meet) * ((arm.length() - d) / (9. * k)).min(1.);
                dot(window, arm.at(d), r * k, alpha(ink, opacity * energy));
            }
        }
    }
}

/// The latest hunk's edit runs; pass phase 1 for a still or reduced motion.
pub fn line_flow(hunk: &Hunk, phase: f32, look: &Tokens) -> impl IntoElement + use<> {
    let runs = runs(hunk);
    let c = &look.colors;
    let palette = [c.action_error, c.action_ok, c.user_echo, c.text];
    canvas(
        |_, _, _| (),
        move |b, (), window, _| {
            if b.size.width < px(60.) || b.size.height < px(24.) {
                return;
            }
            let (forks, pitch) = layout(&runs, b);
            for fork in forks {
                fork.paint(
                    window,
                    palette,
                    phase,
                    f32::from(b.size.width) / 270.,
                    pitch,
                );
            }
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::parse_unified;

    fn routes(patch: &str) -> Vec<Fork> {
        let (_, hunks) = parse_unified(patch).unwrap();
        let bounds = Bounds::new(point(px(17.), px(30.)), size(px(270.), px(195.)));
        layout(&runs(&hunks[0]), bounds).0
    }

    #[test]
    fn a_split_and_a_merge_keep_their_own_junctions_and_never_cross() {
        let forks = routes("--- a/f\n+++ b/f\n@@ -1,5 +1,8 @@\n-a\n+1\n+2\n+3\n+4\n+5\n+6\n unchanged\n-b\n-c\n-d\n+7\n");
        assert_eq!(forks.len(), 3);
        assert!(forks[1].context);
        assert_eq!((forks[0].arms.len(), forks[2].arms.len()), (7, 4));
        for fork in &forks {
            for arm in &fork.arms {
                assert_eq!(arm.at(0.), fork.join);
                assert_eq!(arm.at(arm.length()), arm.points[STEPS]);
                assert!(arm.distance.windows(2).all(|d| d[0] < d[1]));
            }
        }
        for side in 0..2 {
            for i in 1..=STEPS {
                let mut heights = forks
                    .iter()
                    .flat_map(|f| &f.arms)
                    .filter(|a| a.side == side)
                    .map(|a| a.points[i].y);
                let mut last = heights.next().unwrap();
                for y in heights {
                    assert!(last < y, "crossed at sample {i}");
                    last = y;
                }
            }
        }
    }

    #[test]
    fn missing_sides_stay_with_their_edit_and_light_crosses_each_join_once() {
        let forks =
            routes("--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n+one\n+two\n unchanged\n-one\n-two\n");
        assert_eq!(forks.len(), 3);
        for (side, fork) in [(0, &forks[0]), (1, &forks[2])] {
            let empty = fork.arms.iter().find(|a| a.bar.is_none()).unwrap();
            assert_eq!(empty.side, side);
            assert_eq!(empty.points[STEPS].y < forks[1].join.y, side == 0);
            let mut distance = fork.travel(0.);
            assert_eq!(distance, -fork.reach[0]);
            for tick in 1..=100 {
                let next = fork.travel(tick as f32 / 100.);
                assert!(next > distance);
                distance = next;
            }
            assert!((distance - fork.reach[1]).abs() < 0.001);
        }
    }
}
