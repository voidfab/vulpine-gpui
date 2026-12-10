//! The subject over a sampled window of frames: it moves while it plays, never jumps between two frames, and stays
//! in view. After diorama's per-entity frame recorder (`templates/qa/frames.mjs`, MIT, Nehal Kanak): a 32 × 32 luma
//! signature per frame for motion energy, the subject's projected centre for its step, and the picture's ink for
//! empty frames. A still is blind to all three: a clip that never plays, a pose that skips, a walk that drifts out
//! of frame.

use super::framing::Silhouette;
use super::{Finding, Picture, PixelRect};

/// `movesWhenPlaying`: while the subject plays, consecutive frames differ by at least [`Limits::min_energy`].
pub const MOVES_WHEN_PLAYING: &str = "movesWhenPlaying";
/// `noTeleport`: the subject's centre never steps more than [`Limits::max_step`] (NDC) between two frames.
pub const NO_TELEPORT: &str = "noTeleport";
/// `staysInView`: the subject is drawn on every frame and never reaches the view's edge.
pub const STAYS_IN_VIEW: &str = "staysInView";

/// The three, in the order a receipt lists them.
pub const PROPERTIES: [&str; 3] = [MOVES_WHEN_PLAYING, NO_TELEPORT, STAYS_IN_VIEW];

/// The luma signature's side (diorama's 32: enough to feel motion, cheap to keep).
pub const GRID: usize = 32;

/// The thresholds (diorama's defaults, sampled at 12 frames a second).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Mean luma change (0..255) per signature cell under which the subject counts as frozen.
    pub min_energy: f32,
    /// The centre's largest step between two frames (NDC, the view spans 2) before it is a teleport.
    pub max_step: f32,
    /// A frame whose subject covers no more than this share of the view is empty.
    pub empty_ink: f32,
}

impl Limits {
    /// diorama's MIN_ENERGY 0.35, MAX_STEP 0.22 and its 0.002 ink floor.
    pub const DIORAMA: Limits = Limits {
        min_energy: 0.35,
        max_step: 0.22,
        empty_ink: 0.002,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Limits::DIORAMA
    }
}

/// One frame of the window, measured.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// The frame's time (seconds), for the receipt's words.
    pub t: f64,
    /// Mean luma per cell of a [`GRID`] × [`GRID`] signature, row-major.
    pub luma: Vec<f32>,
    pub silhouette: Silhouette,
}

impl Sample {
    /// Measures one frame at time `t`: the signature over the whole picture, the subject outside `masks`.
    #[must_use]
    pub fn measure(t: f64, pic: Picture<'_>, ground: [u8; 3], masks: &[PixelRect]) -> Sample {
        let mut sum = vec![0f32; GRID * GRID];
        let mut count = vec![0u32; GRID * GRID];
        let (w, h) = (pic.width.max(1), pic.height.max(1));
        for y in (0..pic.height).step_by(2) {
            for x in (0..pic.width).step_by(2) {
                let Some([r, g, b]) = pic.rgb(x, y) else {
                    continue;
                };
                let l = 0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b);
                let gx = ((x as usize * GRID) / w as usize).min(GRID - 1);
                let gy = ((y as usize * GRID) / h as usize).min(GRID - 1);
                sum[gy * GRID + gx] += l;
                count[gy * GRID + gx] += 1;
            }
        }
        let luma = sum
            .iter()
            .zip(&count)
            .map(|(s, n)| if *n == 0 { 0.0 } else { s / *n as f32 })
            .collect();
        Sample {
            t,
            luma,
            silhouette: Silhouette::measure_masked(pic, ground, masks),
        }
    }

    fn drawn(&self, limits: &Limits) -> bool {
        self.silhouette.ink_share() > limits.empty_ink
    }
}

/// What a window of frames did: the numbers diorama prints beside its verdict.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MotionReport {
    pub frames: usize,
    /// Frames with no subject.
    pub empty: usize,
    /// The largest mean signature change between two drawn frames.
    pub energy: f32,
    /// The largest centre step between two drawn frames (NDC), and the time of the frame it landed on.
    pub max_step: f32,
    pub step_at: Option<f64>,
    /// Drawn frames whose subject reaches the view's edge, and the first one's time.
    pub at_edge: usize,
    pub edge_at: Option<f64>,
}

impl MotionReport {
    /// Judges `samples` (in time order) against `limits`.
    #[must_use]
    pub fn judge(samples: &[Sample], limits: &Limits) -> MotionReport {
        let mut m = MotionReport {
            frames: samples.len(),
            ..MotionReport::default()
        };
        for s in samples {
            if !s.drawn(limits) {
                m.empty += 1;
            } else if s.silhouette.touches_edge() {
                m.at_edge += 1;
                if m.edge_at.is_none() {
                    m.edge_at = Some(s.t);
                }
            }
        }
        for pair in samples.windows(2) {
            let (prev, cur) = (&pair[0], &pair[1]);
            // only frames where the subject is drawn: a blank frame beside a full one is not motion
            if !(prev.drawn(limits) && cur.drawn(limits)) {
                continue;
            }
            let diff: f32 = prev
                .luma
                .iter()
                .zip(&cur.luma)
                .map(|(a, b)| (a - b).abs())
                .sum();
            m.energy = m.energy.max(diff / prev.luma.len().max(1) as f32);
            if let (Some(a), Some(b)) = (prev.silhouette.centre_ndc(), cur.silhouette.centre_ndc())
            {
                let step = (b[0] - a[0]).hypot(b[1] - a[1]);
                if step > m.max_step {
                    m.max_step = step;
                    m.step_at = Some(cur.t);
                }
            }
        }
        m
    }
}

/// `movesWhenPlaying` over a judged window.
pub fn moves_when_playing(m: &MotionReport, limits: &Limits) -> Finding {
    if m.frames < 2 {
        return Err(format!(
            "{} frame sampled: motion needs two or more",
            m.frames
        ));
    }
    if m.empty == m.frames {
        return Err("nothing drawn on any frame".into());
    }
    if m.energy < limits.min_energy {
        return Err(format!(
            "frozen: the largest change between frames is {:.2} luma (want {:.2} or more)",
            m.energy, limits.min_energy
        ));
    }
    Ok(())
}

/// `noTeleport` over a judged window.
pub fn no_teleport(m: &MotionReport, limits: &Limits) -> Finding {
    if m.max_step > limits.max_step {
        return Err(format!(
            "the centre jumps {:.2} of the view's half-width at {:.2} s (limit {:.2})",
            m.max_step,
            m.step_at.unwrap_or_default(),
            limits.max_step
        ));
    }
    Ok(())
}

/// `staysInView` over a judged window.
pub fn stays_in_view(m: &MotionReport) -> Finding {
    if m.empty > 0 {
        return Err(format!(
            "{} of {} frames draw no subject",
            m.empty, m.frames
        ));
    }
    if m.at_edge > 0 {
        return Err(format!(
            "{} of {} frames reach the view's edge, first at {:.2} s",
            m.at_edge,
            m.frames,
            m.edge_at.unwrap_or_default()
        ));
    }
    Ok(())
}

/// The three properties over one window: (name, finding) in [`PROPERTIES`]' order.
pub fn evaluate(samples: &[Sample], limits: &Limits) -> [(&'static str, Finding); 3] {
    let m = MotionReport::judge(samples, limits);
    [
        (MOVES_WHEN_PLAYING, moves_when_playing(&m, limits)),
        (NO_TELEPORT, no_teleport(&m, limits)),
        (STAYS_IN_VIEW, stays_in_view(&m)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: [u8; 3] = [16, 26, 48];
    const W: u32 = 160;
    const H: u32 = 120;

    /// A disk of radius `r` at (`cx`, `cy`) pixels.
    fn frame(t: f64, cx: f32, cy: f32, r: f32) -> Sample {
        let mut rgba = Vec::with_capacity((W * H * 4) as usize);
        for y in 0..H {
            for x in 0..W {
                let inside = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) <= r;
                let c = if inside { [240, 140, 40] } else { G };
                rgba.extend([c[0], c[1], c[2], 255]);
            }
        }
        Sample::measure(t, Picture::new(&rgba, W, H), G, &[])
    }

    /// A sway: the disk glides 3 px a frame left and right of the centre.
    fn sway(n: usize, at: impl Fn(usize, f32) -> f32) -> Vec<Sample> {
        (0..n)
            .map(|i| {
                let x = 80.0 + 12.0 * ((i as f32) * 0.5).sin();
                frame(i as f64 / 12.0, at(i, x), 60.0, 25.0)
            })
            .collect()
    }

    fn findings(samples: &[Sample]) -> Vec<(&'static str, bool)> {
        evaluate(samples, &Limits::DIORAMA)
            .into_iter()
            .map(|(name, f)| (name, f.is_ok()))
            .collect()
    }

    #[test]
    fn a_sway_passes_all_three() {
        let all = findings(&sway(24, |_, x| x));
        assert!(all.iter().all(|(_, ok)| *ok), "{all:?}");
    }

    #[test]
    fn a_frozen_clip_fails_moves_when_playing() {
        let frozen: Vec<Sample> = (0..12)
            .map(|i| frame(i as f64 / 12.0, 80.0, 60.0, 25.0))
            .collect();
        let m = MotionReport::judge(&frozen, &Limits::DIORAMA);
        assert!(moves_when_playing(&m, &Limits::DIORAMA).is_err(), "{m:?}");
        assert_eq!(no_teleport(&m, &Limits::DIORAMA), Ok(()));
    }

    #[test]
    fn a_skipped_pose_fails_no_teleport() {
        // frame 9 jumps 40 px (0.5 of the half-width) and comes back
        let skipped = sway(24, |i, x| if i == 9 { x + 40.0 } else { x });
        let m = MotionReport::judge(&skipped, &Limits::DIORAMA);
        let found = no_teleport(&m, &Limits::DIORAMA);
        assert!(found.is_err(), "{m:?}");
        // the jump lands on frame 9 (0.75 s) and back on frame 10: the larger of the two is named
        let at = m.step_at.expect("a step");
        assert!(
            (at - 0.75).abs() < 1e-9 || (at - 10.0 / 12.0).abs() < 1e-9,
            "{m:?}"
        );
    }

    #[test]
    fn a_drift_out_of_frame_fails_stays_in_view() {
        let drift = sway(24, |i, x| x + 4.0 * i as f32);
        let m = MotionReport::judge(&drift, &Limits::DIORAMA);
        assert!(stays_in_view(&m).is_err(), "{m:?}");
        assert_eq!(no_teleport(&m, &Limits::DIORAMA), Ok(()));
    }

    #[test]
    fn one_frame_is_not_motion() {
        let one = [frame(0.0, 80.0, 60.0, 25.0)];
        assert!(moves_when_playing(
            &MotionReport::judge(&one, &Limits::DIORAMA),
            &Limits::DIORAMA
        )
        .is_err());
    }
}
