//! Compact instruments. Keep measurements in the host's ledger; this layer only
//! receives display colors, independent identities and geometry.
use super::*;
use gpui::{div, linear_color_stop, linear_gradient, Div, ParentElement};

#[path = "plot_map.rs"]
mod map;
#[path = "plot_strip.rs"]
mod strip;
pub use map::{CostMap, CostTile};

/// Render-time context, never retained by an element. IDs must identify the
/// reading, not its current value, sort position or poll time.
pub struct ReadingBoard<'a> {
    t: Tones,
    now: Option<f64>,
    w: &'a mut Window,
    app: &'a mut App,
    occurrences: std::collections::BTreeMap<String, usize>,
}

/// Placement of a reading board's indicator lights.
pub enum LampLayout {
    Timeline,
    Matrix(f32),
    Wrapped,
}

/// Give each bent link its own lower landing, before the next source.
pub fn ports(bends: impl IntoIterator<Item = bool>) -> Vec<(usize, usize)> {
    let mut next = 0;
    bends
        .into_iter()
        .map(|bent| {
            let source = next;
            let destination = source + usize::from(bent);
            next = destination + 1;
            (source, destination)
        })
        .collect()
}

fn unit(x: f32) -> f32 {
    if x.is_finite() {
        x.clamp(0., 1.)
    } else {
        0.
    }
}

fn glass(a: Rgba, b: Rgba) -> gpui::Background {
    linear_gradient(142., linear_color_stop(a, 0.), linear_color_stop(b, 1.))
}

fn rect(o: Point<Pixels>, x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(at(o, x, y), size(px(width), px(height)))
}

// A band of light sweeps through the marks, never changing their meaning.
fn sweep(phase: f32, position: f32) -> f32 {
    let d = (phase - 0.16 - 0.68 * position).abs();
    (1. - d / 0.16).clamp(0., 1.).powi(2)
}

fn shares(weights: &[usize]) -> Vec<f32> {
    let total = weights.iter().map(|&n| n as f64).sum::<f64>().max(1.);
    weights.iter().map(|&n| (n as f64 / total) as f32).collect()
}

impl<'a> ReadingBoard<'a> {
    pub fn new(t: Tones, now: Option<f64>, w: &'a mut Window, app: &'a mut App) -> Self {
        Self {
            t,
            now,
            w,
            app,
            occurrences: Default::default(),
        }
    }

    // A host may only have display names. Duplicate names must never make
    // two readings fight over one keyed state (or keep it ticking forever).
    fn instance(&mut self, id: &str) -> String {
        let n = self.occurrences.entry(id.to_owned()).or_default();
        *n += 1;
        format!("summary-{n}-{id}")
    }

    /// A status can change without changing its share of the total. Reflect
    /// that change in the chip itself; don't replay the surrounding meters.
    pub fn contact(&mut self, id: &str, active: bool, ink: Rgba) -> gpui::Background {
        let key = self.instance(id);
        let m = travel(
            &key,
            &[if active { 1. } else { 0. }],
            self.now,
            self.w,
            self.app,
        );
        let gain = (m.phase * std::f32::consts::PI).sin().max(0.);
        glass(
            alpha(mix(ink, self.t.strong, gain * 0.38), 0.2 + 0.35 * gain),
            alpha(ink, 0.09),
        )
    }

    /// Fixed category order, including zero-width categories. Adjacent bands
    /// share one moving boundary; no minimum widths or invented observations.
    pub fn ribbon(&mut self, id: &str, parts: &[(usize, Rgba)]) -> impl IntoElement + use<> {
        let values = shares(&parts.iter().map(|p| p.0).collect::<Vec<_>>());
        let inks = parts.iter().map(|p| p.1).collect();
        self.meter(id, values, inks, false).w_full().h(px(24.))
    }

    /// A single fraction, measured left to right. Zero leaves the well empty.
    pub fn bar(&mut self, id: &str, value: f32, ink: Rgba) -> impl IntoElement + Styled + use<> {
        self.meter(id, vec![unit(value)], vec![ink], false)
            .h(px(11.))
    }

    pub fn column(&mut self, id: &str, value: f32, ink: Rgba) -> impl IntoElement + Styled + use<> {
        self.meter(id, vec![unit(value)], vec![ink], true)
    }

    fn meter(
        &mut self,
        id: &str,
        values: Vec<f32>,
        inks: Vec<Rgba>,
        upright: bool,
    ) -> impl IntoElement + Styled + use<> {
        let key = self.instance(id);
        let motion = travel(&key, &values, self.now, self.w, self.app);
        let t = self.t;
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let width = f32::from(b.size.width);
                let height = f32::from(b.size.height);
                if width.min(height) < 2. {
                    return;
                }
                let o = b.origin;
                let span = if upright { height } else { width };
                let radius = px(5.0_f32.min(height / 2.));
                w.paint_quad(fill(b, glass(t.raised, t.line)).corner_radii(radius));
                let mut lo = 0.;
                for (&amount, &ink) in motion.levels.iter().zip(&inks) {
                    let hi = (lo + span * unit(amount)).min(span);
                    let length = hi - lo;
                    if length <= 0. {
                        continue;
                    }
                    let face = if upright {
                        rect(o, 0., span - hi, width, length)
                    } else {
                        rect(o, lo, 0., length, height)
                    };
                    let hot = (motion.phase * std::f32::consts::PI).sin().max(0.);
                    let c = mix(ink, t.strong, 0.22 * hot);
                    w.paint_quad(
                        fill(
                            face,
                            glass(c, mix(t.sunken, ink, if upright { 0.35 } else { 0.65 })),
                        )
                        .corner_radii(px(5_f32.min(length * 0.25).min(height * 0.5))),
                    );
                    if length >= 6. {
                        let (cap, p) = if upright {
                            (
                                rect(o, 2., span - hi + 1., width - 4., 3.),
                                at(o, width / 2., span - hi + 3.),
                            )
                        } else {
                            (
                                rect(o, hi - 4., 2., 3., height - 4.),
                                at(o, hi - 3., height / 2.),
                            )
                        };
                        if width >= 6. && height >= 6. {
                            w.paint_quad(fill(cap, mix(c, t.strong, 0.62)).corner_radii(px(1.5)));
                            spark(w, p, 3., ink, t.strong, hot);
                        }
                    }
                    lo = hi;
                }
                // Ruled glass: constant pitch across the whole scale, including
                // its unfilled end. The divisions are not extra data points.
                let divisions = if upright {
                    10
                } else {
                    (width / 12.).clamp(1., 60.) as usize
                };
                for i in 1..divisions {
                    let a = i as f32 * span / divisions as f32;
                    let notch = if upright {
                        rect(o, 0., a, width, 1.)
                    } else {
                        rect(o, a, 0., 1., height)
                    };
                    w.paint_quad(fill(notch, alpha(t.sunken, 0.48)));
                }
            },
        )
    }

    /// A channel of sockets. None is an empty socket; use a muted solid
    /// color instead for a reported item with an unknown state. A revision
    /// can distinguish arrivals with identical colors (e.g. at capacity).
    pub fn pips(
        &mut self,
        id: &str,
        bank: LampLayout,
        cells: Vec<Option<Rgba>>,
        revision: u64,
    ) -> impl IntoElement + use<> {
        let (pitch, cols, row) = match bank {
            LampLayout::Wrapped => (17., 9, 19.),
            LampLayout::Matrix(pitch) => (pitch.max(12.), cells.len().max(1), 32.),
            LampLayout::Timeline => (25., cells.len().max(1), 32.),
        };
        let n = cells.len();
        let rows = n.div_ceil(cols);
        let t = self.t;
        let key = self.instance(id);
        let held = self.w.use_keyed_state(
            ElementId::Name(format!("{key}-sockets").into()),
            self.app,
            |_, _| {
                std::cell::RefCell::new(Run {
                    sample: None,
                    start: None,
                })
            },
        );
        let phase = held
            .read(self.app)
            .borrow_mut()
            .tick((cells.clone(), revision), self.now);
        if phase < 1. && n > 0 {
            self.w.request_animation_frame();
        }
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                if n == 0 {
                    return;
                }
                let o = b.origin;
                w.paint_quad(fill(b, glass(t.raised, t.ground)).corner_radii(px(8.)));
                let r = (pitch.min(row) * 0.33).min(9.);
                for (i, cell) in cells.iter().enumerate() {
                    let x = (i % cols) as f32 * pitch + pitch / 2.;
                    let y = (i / cols) as f32 * row + row / 2.;
                    let p = at(o, x, y);
                    let hit = sweep(phase, (i as f32 + 0.5) / n as f32);
                    let ink = cell.unwrap_or(t.muted);
                    dot(w, p, r + 1.2, mix(t.edge, ink, 0.45 + 0.55 * hit));
                    dot(w, p, r, t.sunken);
                    if cell.is_some() {
                        // An enamel lens, with a moving specular reflection.
                        let a = r * (0.69 + 0.23 * hit);
                        dot(w, p, a, ink);
                        dot(
                            w,
                            at(p, -a * 0.24, -a * 0.36),
                            a * 0.32,
                            mix(ink, t.strong, 0.78),
                        );
                        spark(w, p, r * 0.41, ink, t.strong, hit);
                    } else {
                        dot(w, p, r * 0.19, mix(t.line, t.soft, hit));
                    }
                }
            },
        )
        .flex_none()
        .w(px(cols as f32 * pitch))
        .h(px(rows as f32 * row))
    }

    /// A tinted chassis with a slotted light pipe. Its contents and any
    /// textual diagnosis belong to the caller.
    pub fn tile(&self, ink: Rgba, emphatic: bool) -> Div {
        let t = self.t;
        div()
            .flex()
            .flex_col()
            .rounded(px(9.))
            .border_1()
            .border_color(if emphatic {
                ink
            } else {
                mix(t.edge, ink, 0.36)
            })
            .bg(glass(
                mix(t.raised, ink, if emphatic { 0.24 } else { 0.13 }),
                t.raised,
            ))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b, (), w, _| {
                        let width = f32::from(b.size.width);
                        if width < 24. {
                            return;
                        }
                        let o = b.origin;
                        w.paint_quad(
                            fill(
                                rect(o, 0., 2., width - 16., 4.),
                                glass(ink, mix(ink, t.raised, 0.81)),
                            )
                            .corner_radii(px(2.)),
                        );
                        spark(w, at(o, width - 5., 4.), 3., ink, t.strong, 1.);
                    },
                )
                .w_full()
                .h(px(8.))
                .flex_none(),
            )
    }

    /// Ports stay on the ledger's row centers. Bridge long links across
    /// short ones with an opaque underpass, never draw an unconnected link.
    pub fn cables(
        &mut self,
        id: &'static str,
        links: Vec<(usize, usize, Rgba)>,
        row_height: f32,
    ) -> impl IntoElement + use<> {
        let t = self.t;
        let now = if links.is_empty() { None } else { self.now };
        let phase = phase(id, links.clone(), now, self.w, self.app);
        canvas(
            |_, _, _| (),
            move |b, (), w, _| {
                let width = f32::from(b.size.width);
                if width < 36. {
                    return;
                }
                let o = b.origin;
                for &(a, z, c) in &links {
                    let y = |i: usize| (i as f32 + 0.5) * row_height;
                    let cable = network::Cable::new([10., y(a)], [width - 10., y(z)]);
                    let sample = |q| {
                        let [x, y] = cable.at(q);
                        at(o, x, y)
                    };
                    let points = (0..=48).map(|i| sample(i as f32 / 48.));
                    for (size, ink) in [
                        (17., t.sunken),
                        (13., alpha(c, 0.22)),
                        (7., c),
                        (2., alpha(t.sunken, 0.65)),
                    ] {
                        beam(w, points.clone(), size, ink);
                    }
                    for end in [0., 1.] {
                        let p = sample(end);
                        dot(w, p, 10., c);
                        dot(w, p, 8., t.ground);
                        spark(w, p, 4., c, t.strong, 1.);
                    }
                    let head = phase * 1.3;
                    for j in 0..20 {
                        let d = j as f32 / 20.;
                        let q = head - d * 40. / cable.length();
                        if (0.0..=1.).contains(&q) {
                            dot(w, sample(q), 3.5 - d * 2., alpha(t.strong, 1. - d));
                        }
                    }
                    if head <= 1. {
                        spark(w, sample(head), 4., c, t.strong, 1.);
                    } else {
                        spark(w, sample(1.), 6., c, t.strong, unit((1.3 - head) / 0.3));
                    }
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_keep_empty_seats_and_never_overflow() {
        assert_eq!(shares(&[0, 0]), [0., 0.]);
        assert_eq!(shares(&[usize::MAX, 0, usize::MAX]), [0.5, 0., 0.5]);
        assert_eq!(shares(&[1, 3, 0]), [0.25, 0.75, 0.]);
        assert_eq!(unit(f32::NAN), 0.);
        assert_eq!(unit(-1.), 0.);
        assert_eq!(unit(2.), 1.);
    }

    #[test]
    fn last_lamp_off_at_rest_even_for_a_dense_bank() {
        for i in 0..1024 {
            let p = (i as f32 + 0.5) / 1024.;
            assert_eq!(sweep(1., p), 0.);
            assert!(sweep(0.16 + 0.68 * p, p) > 0.999);
        }
    }
}
