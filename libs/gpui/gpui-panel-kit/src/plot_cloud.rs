use super::*;
use std::collections::HashMap;

/// A raw identity (not its position in the feed) and a normalized coordinate.
pub struct ReadingSample {
    pub key: String,
    pub x: f32,
    pub ink: Rgba,
    pub focus: bool,
}

pub enum CloudGuide {
    Cut(Option<f32>),
    Decades { median: f32 },
}

pub struct Cloud {
    pub samples: Vec<ReadingSample>,
    pub guide: CloudGuide,
}

#[derive(Default)]
struct Arrivals {
    clocks: HashMap<String, Vec<Run<Rgba>>>,
}

impl Arrivals {
    // Multiset matching: equal timestamps are not a license to merge samples.
    fn tick(&mut self, samples: &[ReadingSample], now: Option<f64>) -> Vec<f32> {
        let mut seen = HashMap::with_capacity(samples.len());
        let phases = samples
            .iter()
            .map(|s| {
                let n = seen.entry(s.key.as_str()).or_insert(0);
                let matches = match self.clocks.get_mut(&s.key) {
                    Some(list) => list,
                    None => self.clocks.entry(s.key.clone()).or_default(),
                };
                if matches.len() == *n {
                    matches.push(Run {
                        sample: None,
                        start: None,
                    });
                }
                let phase = matches[*n].tick(s.ink, now);
                *n += 1;
                phase
            })
            .collect();
        self.clocks.retain(|key, list| {
            list.truncate(seen.get(key.as_str()).copied().unwrap_or(0));
            !list.is_empty()
        });
        phases
    }
}

struct RailMark {
    index: usize,
    row: i32,
    radius: f32,
    x: f32,
    ink: Rgba,
    ring: bool,
}

const PAD: f32 = 10.;

// All marks, ticks and rings share this transform, including at either end.
fn at_x(width: f32, v: f32) -> f32 {
    PAD + (width - 2. * PAD).max(0.) * v.clamp(0., 1.)
}

fn height(n: usize) -> f32 {
    48. + (n.saturating_sub(3).min(24) as f32 * 3.)
}

impl Cloud {
    /// Try the largest bead first. Runs of close neighbors get smaller beads,
    /// never a sideways nudge across a cut. Reserve space above the stack for
    /// the selected sample when even two-pixel dots would overfill it.
    fn marks(&self, width: f32, t: Tones) -> Vec<RailMark> {
        let mut order: Vec<_> = (0..self.samples.len()).collect();
        order.sort_by(|&i, &j| {
            let (a, b) = (&self.samples[i], &self.samples[j]);
            a.x.total_cmp(&b.x).then_with(|| a.key.cmp(&b.key))
        });
        let mid = height(order.len()) * 0.5;
        let mut marks = Vec::with_capacity(order.len() + 1);
        'pack: for pitch in [11_f32, 8., 6., 4., 3., 2.] {
            let radius = (pitch - 1.).max(1.6_f32) * 0.5;
            let half = ((mid - 9.) / pitch).floor() as usize;
            let mut ends = vec![f32::NEG_INFINITY; 2 * half + 1];
            marks.clear();
            for (index, s) in self.samples.iter().enumerate() {
                marks.push(RailMark {
                    index,
                    row: 0,
                    radius,
                    x: at_x(width, s.x),
                    ink: s.ink,
                    ring: false,
                });
            }
            for &i in &order {
                let mark = &mut marks[i];
                if let Some(k) = ends.iter().position(|end| *end + pitch <= mark.x) {
                    ends[k] = mark.x;
                    mark.row = if k % 2 == 0 {
                        (k / 2) as i32
                    } else {
                        -(k.div_ceil(2) as i32)
                    };
                } else if pitch > 2. {
                    continue 'pack;
                } else {
                    // Beyond optical resolution, a saturation fringe by ink:
                    // still show a lone failure among hundreds of successes.
                    mark.row = half as i32
                        + 1
                        + if mark.ink == t.bad {
                            0
                        } else if mark.ink == t.muted {
                            1
                        } else {
                            2
                        };
                }
            }
            if let Some(index) = self.samples.iter().position(|s| s.focus) {
                let m = &mut marks[index];
                if pitch == 2. {
                    m.row = -(half as i32) - 3;
                }
                let ring = RailMark {
                    index,
                    row: m.row,
                    x: m.x,
                    radius: radius + 2.5,
                    ink: t.warn,
                    ring: true,
                };
                marks.insert(0, ring);
            }
            break;
        }
        marks
    }

    pub fn draw(
        mut self,
        id: &str,
        t: Tones,
        now: Option<f64>,
        window: &mut Window,
        app: &mut App,
    ) -> impl IntoElement + Styled + use<> {
        self.samples.retain(|s| s.x.is_finite());
        let held = window.use_keyed_state(
            ElementId::Name(format!("{id}-cloud").into()),
            app,
            |_, _| std::cell::RefCell::new(Arrivals::default()),
        );
        let phases = held.read(app).borrow_mut().tick(&self.samples, now);
        if phases.iter().any(|p| *p < 1.) {
            window.request_animation_frame();
        }
        let h = height(self.samples.len());
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let mut f = Face::new(b, w, t);
                let width = f.width;
                if width <= 2. * PAD {
                    return;
                }
                let x = |v| at_x(width, v);
                let y = f.mid;
                match self.guide {
                    CloudGuide::Cut(cut) => {
                        f.rail(PAD, 20);
                        if let Some(at) = cut {
                            f.rect(x(at) - 4., 1., 8., h - 2., 4., alpha(t.warn, 0.11));
                            for i in (1..h as usize - 3).step_by(7) {
                                f.rect(x(at) - 0.85, i as f32, 1.7, 4., 0.85, t.warn);
                            }
                        }
                    }
                    CloudGuide::Decades { median } => {
                        f.rect(PAD, y - 1., width - 2. * PAD, 2., 1., t.line);
                        for k in 0..=3 {
                            let a = k as f32 / 3.;
                            f.rect(x(a) - 0.5, 5., 1., h - 10., 0., t.edge);
                            if k < 3 {
                                for n in 2..=9 {
                                    f.rect(
                                        x(a + (n as f32).log10() / 3.) - 0.5,
                                        y - 3.,
                                        1.,
                                        6.,
                                        0.,
                                        t.edge,
                                    );
                                }
                            }
                        }
                        f.rect(x(median) - 1., 3., 2., h - 6., 1., t.soft);
                        for top in [2., h - 4.] {
                            f.rect(x(median) - 4., top, 8., 2., 1., t.soft);
                        }
                    }
                }
                let marks = self.marks(width, t);
                let Some(last) = marks.last() else { return };
                let pitch = if last.radius < 1. {
                    2.
                } else {
                    2. * last.radius + 1.
                };
                // Dense columns become a tiny ribbon loom. Keep each
                // thread at the exact measured x and trim its wings at the
                // next sample, even if that neighbor is in another row.
                let mut columns = Vec::new();
                if pitch <= 4. {
                    columns.extend(marks.iter().map(|m| m.x));
                    columns.sort_by(f32::total_cmp);
                    columns.dedup();
                }
                for m in &marks {
                    let cy = y + pitch * m.row as f32;
                    let gain = pulse(
                        phases[m.index],
                        0.32 * self.samples[m.index].x.clamp(0., 1.)
                            + 0.12 * (m.row.abs() as f32 / 28.).min(1.),
                    );
                    if m.ring || m.radius >= 2. {
                        f.halo(m.x, cy, m.radius + gain * 2., m.ink, 0.58 + gain);
                        if m.radius >= 4. {
                            f.glint(m.x, cy, m.ink, gain);
                        }
                    } else if gain > 0. {
                        f.orb(m.x, cy, m.radius + gain * 1.5, alpha(m.ink, gain * 0.42));
                    }
                    if m.ring {
                        f.orb(m.x, cy, m.radius, m.ink);
                        f.orb(m.x, cy, m.radius - 1.5, t.sunken);
                    }
                }
                for m in marks.iter().filter(|m| !m.ring) {
                    let cy = y + pitch * m.row as f32;
                    if !columns.is_empty() {
                        let i = columns.partition_point(|x| *x < m.x);
                        let left = if i > 0 { m.x - columns[i - 1] } else { 20. };
                        let right = columns.get(i + 1).map_or(20., |x| x - m.x);
                        let r = (left.min(right) * 0.44).min(5.);
                        if r > m.radius {
                            let delay = 0.46 * (m.row.unsigned_abs() as f32 / 28.).min(1.);
                            let gain = pulse(phases[m.index], delay);
                            let width = r * (0.66 + 0.34 * gain);
                            f.rect(
                                m.x - width,
                                cy - m.radius,
                                width * 2.,
                                m.radius * 2.,
                                m.radius,
                                alpha(m.ink, 0.64 + 0.36 * gain),
                            );
                            f.halo(m.x, cy, 3., m.ink, gain * 0.58);
                        }
                    }
                    f.jewel(m.x, cy, m.radius, m.ink);
                }
            },
        )
        .h(px(h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(key: &str, x: f32, ink: Rgba) -> ReadingSample {
        ReadingSample {
            key: key.into(),
            x,
            ink,
            focus: false,
        }
    }
    #[test]
    fn near_dots_stack_rather_than_hide() {
        let t = Tones::slate();
        let lane = Cloud {
            samples: vec![
                sample("a", 0.5, t.good),
                sample("b", 0.5, t.bad),
                sample("c", 0.5, t.muted),
                sample("d", 0.9, t.good),
            ],
            guide: CloudGuide::Cut(None),
        };
        assert_eq!(
            lane.marks(200., t)
                .iter()
                .map(|m| m.row)
                .collect::<Vec<_>>(),
            [0, -1, 1, 0]
        );
    }
    #[test]
    fn ring_sits_on_its_dot_even_at_the_stop() {
        let t = Tones::slate();
        let mut lane = Cloud {
            samples: vec![sample("a", 1. / 3., t.accent), sample("b", 2. / 3., t.bad)],
            guide: CloudGuide::Decades { median: 0.5 },
        };
        assert_eq!(lane.marks(200., t).len(), 2);
        lane.samples[1].focus = true;
        for value in [2. / 3., 1.] {
            lane.samples[1].x = value;
            let m = lane.marks(200., t);
            assert_eq!(m.len(), 3);
            assert!(m[0].ring && m[0].radius > m[2].radius);
            assert_eq!(m[0].x, at_x(200., value));
            assert_eq!((m[0].x, m[0].row), (m[2].x, m[2].row));
            assert_eq!(m[1].ink, t.accent);
            assert_eq!(m[2].ink, t.bad);
        }
    }
    #[test]
    fn dense_collision_at_every_phase() {
        let t = Tones::slate();
        let mut lane = Cloud {
            samples: (0..48).map(|_| sample("same", 1., t.good)).collect(),
            guide: CloudGuide::Cut(Some(1.)),
        };
        lane.samples[47].focus = true;
        let mut clocks = Arrivals::default();
        for frame in 0..=40 {
            let phases = clocks.tick(&lane.samples, Some(frame as f64 / 30.));
            let marks = lane.marks(180., t);
            let rows: std::collections::HashSet<_> = marks.iter().map(|m| m.row).collect();
            assert_eq!(rows.len(), 48);
            assert!(marks.iter().all(|m| m.x == 170.));
            if frame == 40 {
                assert!(phases.iter().all(|p| *p == 1.));
            }
        }
    }
    #[test]
    fn reordering_is_not_an_arrival_and_parking_cancels() {
        let t = Tones::slate();
        let mut c = Arrivals::default();
        let mut s = vec![sample("old", 0.3, t.good)];
        c.tick(&s, None);
        s.insert(0, sample("new", 0.3, t.good));
        assert_eq!(c.tick(&s, Some(1.)), [0., 1.]);
        s.reverse();
        assert_eq!(c.tick(&s, Some(1.)), [1., 0.]);
        c.tick(&s, None);
        assert_eq!(c.tick(&s, Some(1.1)), [1., 1.]);
    }
}
