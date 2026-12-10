//! Where the drawn subject sits in its view, whether a look was shown off and on, and whether labels stay inside
//! their frame. The subject is every pixel that differs from the view's known ground, outside the masks (a label
//! card, a corner badge); its box must be centred and must fill the view without touching an edge.

use super::{pct, Finding, Picture, PixelRect};

/// `modelCentred`: the subject's box centre sits on the view's centre, within [`Framing::centre_tol`].
pub const MODEL_CENTRED: &str = "modelCentred";
/// `modelFillsView`: the subject fills the view between [`Framing::fill_min`] and [`Framing::fill_max`], uncropped.
pub const MODEL_FILLS_VIEW: &str = "modelFillsView";
/// `shaderOnOffShown`: a look the view shows was drawn and measured both off and on.
pub const SHADER_ON_OFF_SHOWN: &str = "shaderOnOffShown";
/// `textWithinFrame`: every label's box lies inside the frame, and no two labels overlap.
pub const TEXT_WITHIN_FRAME: &str = "textWithinFrame";

/// A channel differing from the ground by more than this is the subject.
pub const GROUND_TOL: u8 = 12;

/// How a subject must sit in its view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    /// The box centre may sit this share of the view's width (height) off the view's centre.
    pub centre_tol: f32,
    /// The box's larger side covers at least this share of the view's matching side (not tiny)...
    pub fill_min: f32,
    /// ...and at most this share (room around it).
    pub fill_max: f32,
}

impl Framing {
    /// The native gate rows' bar: 4 % off centre, 40 % to 92 % filled.
    pub const SHOW: Framing = Framing {
        centre_tol: 0.04,
        fill_min: 0.40,
        fill_max: 0.92,
    };
}

impl Default for Framing {
    fn default() -> Self {
        Framing::SHOW
    }
}

/// The drawn subject in a picture: the box around every pixel that differs from the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Silhouette {
    pub w: u32,
    pub h: u32,
    /// x0, y0, x1, y1: the box's first and one-past-last columns and rows.
    pub bbox: Option<(u32, u32, u32, u32)>,
    /// Subject pixels counted.
    pub ink: u64,
}

impl Silhouette {
    /// The subject of an RGBA picture `w` × `h` on `ground`.
    #[must_use]
    pub fn measure(rgba: &[u8], w: u32, h: u32, ground: [u8; 3]) -> Silhouette {
        Self::measure_masked(Picture::new(rgba, w, h), ground, &[])
    }

    /// The subject outside `masks` (pixels there are never the subject).
    #[must_use]
    pub fn measure_masked(pic: Picture<'_>, ground: [u8; 3], masks: &[PixelRect]) -> Silhouette {
        let (w, h) = (pic.width, pic.height);
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        let mut ink = 0u64;
        for y in 0..h {
            for x in 0..w {
                let Some(px) = pic.rgb(x, y) else {
                    continue;
                };
                if masks.iter().any(|m| m.contains_pixel(x, y)) {
                    continue;
                }
                if px
                    .iter()
                    .zip(ground)
                    .any(|(a, b)| a.abs_diff(b) > GROUND_TOL)
                {
                    ink += 1;
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        let bbox = (x0 != u32::MAX).then_some((x0, y0, x1, y1));
        Silhouette { w, h, bbox, ink }
    }

    /// The box centre's distance from the view's centre, as shares of the view's width and height.
    #[must_use]
    pub fn centre_off(&self) -> Option<(f32, f32)> {
        let (x0, y0, x1, y1) = self.bbox?;
        let cx = (x0 + x1) as f32 / 2.0;
        let cy = (y0 + y1) as f32 / 2.0;
        Some((
            (cx - self.w as f32 / 2.0) / self.w as f32,
            (cy - self.h as f32 / 2.0) / self.h as f32,
        ))
    }

    /// The box centre in normalized device coordinates (x right, y up, the view spans -1..1), as diorama projects
    /// an entity's centre.
    #[must_use]
    pub fn centre_ndc(&self) -> Option<[f32; 2]> {
        self.centre_off().map(|(dx, dy)| [dx * 2.0, -dy * 2.0])
    }

    /// The larger of the box's width and height shares of the view.
    #[must_use]
    pub fn fill(&self) -> f32 {
        self.bbox.map_or(0.0, |(x0, y0, x1, y1)| {
            ((x1 - x0) as f32 / self.w as f32).max((y1 - y0) as f32 / self.h as f32)
        })
    }

    /// The subject's pixels over every pixel of the view.
    #[must_use]
    pub fn ink_share(&self) -> f32 {
        let all = u64::from(self.w) * u64::from(self.h);
        if all == 0 {
            0.0
        } else {
            self.ink as f32 / all as f32
        }
    }

    /// The box reaches the view's edge (the subject is cropped, or leaving).
    #[must_use]
    pub fn touches_edge(&self) -> bool {
        self.bbox
            .is_some_and(|(x0, y0, x1, y1)| x0 == 0 || y0 == 0 || x1 >= self.w || y1 >= self.h)
    }
}

/// `modelCentred` on one state.
pub fn model_centred(s: &Silhouette, framing: &Framing) -> Finding {
    let Some((dx, dy)) = s.centre_off() else {
        return Err("nothing drawn".into());
    };
    if dx.abs() > framing.centre_tol || dy.abs() > framing.centre_tol {
        return Err(format!(
            "centre {} × {} of the view off (limit {})",
            pct(dx),
            pct(dy),
            pct(framing.centre_tol)
        ));
    }
    Ok(())
}

/// `modelFillsView` on one state.
pub fn model_fills_view(s: &Silhouette, framing: &Framing) -> Finding {
    if s.bbox.is_none() {
        return Err("nothing drawn".into());
    }
    if s.touches_edge() {
        return Err("the model touches the view's edge (cropped)".into());
    }
    let fill = s.fill();
    if fill < framing.fill_min {
        return Err(format!(
            "fills {} (want {} or more: tiny)",
            pct(fill),
            pct(framing.fill_min)
        ));
    }
    if fill > framing.fill_max {
        return Err(format!(
            "fills {} (want {} or less)",
            pct(fill),
            pct(framing.fill_max)
        ));
    }
    Ok(())
}

/// `shaderOnOffShown`: `measured` holds every (look, on) pair a view drew and measured; each look in `looks` must
/// appear both off and on.
pub fn shader_on_off_shown(looks: &[&str], measured: &[(String, bool)]) -> Finding {
    let mut missing = Vec::new();
    for look in looks {
        for on in [false, true] {
            if !measured.iter().any(|(l, o)| l == look && *o == on) {
                missing.push(format!("{look} {}", if on { "on" } else { "off" }));
            }
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("not measured: {}", missing.join(", ")))
    }
}

/// `textWithinFrame`: each named label box lies inside `frame` (a box may pass the frame by `slack` pixels of
/// layout rounding), and no two boxes overlap by more than one pixel.
pub fn text_within_frame(labels: &[(String, PixelRect)], frame: PixelRect, slack: u32) -> Finding {
    for (name, r) in labels {
        let inside = r.x.saturating_add(slack) >= frame.x
            && r.y.saturating_add(slack) >= frame.y
            && r.right() <= frame.right().saturating_add(slack)
            && r.bottom() <= frame.bottom().saturating_add(slack);
        if !inside {
            return Err(format!(
                "'{name}' ({} × {} px at {}, {}) leaves its {} × {} px frame",
                r.w, r.h, r.x, r.y, frame.w, frame.h
            ));
        }
    }
    for (i, (a, ra)) in labels.iter().enumerate() {
        for (b, rb) in &labels[i + 1..] {
            let w = ra.right().min(rb.right()).saturating_sub(ra.x.max(rb.x));
            let h = ra.bottom().min(rb.bottom()).saturating_sub(ra.y.max(rb.y));
            if u64::from(w) * u64::from(h) > 1 {
                return Err(format!("'{a}' and '{b}' overlap"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: [u8; 3] = [16, 26, 48];

    /// A disk of `r` px at (`cx`, `cy`) on the ground, `w` × `h` RGBA.
    pub(crate) fn disk(w: u32, h: u32, cx: f32, cy: f32, r: f32) -> Vec<u8> {
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let inside = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy) <= r;
                let c = if inside { [240, 140, 40] } else { G };
                out.extend([c[0], c[1], c[2], 255]);
            }
        }
        out
    }

    fn s(cx: f32, cy: f32, r: f32) -> Silhouette {
        Silhouette::measure(&disk(200, 100, cx, cy, r), 200, 100, G)
    }

    #[test]
    fn a_centred_model_passes_and_each_plant_is_reported() {
        let f = Framing::SHOW;
        let centred = s(100.0, 50.0, 30.0);
        assert_eq!(model_centred(&centred, &f), Ok(()), "{centred:?}");
        assert_eq!(model_fills_view(&centred, &f), Ok(()), "{centred:?}");
        assert!(
            model_centred(&s(130.0, 50.0, 30.0), &f).is_err(),
            "off centre passed"
        );
        assert!(
            model_fills_view(&s(100.0, 50.0, 8.0), &f).is_err(),
            "tiny passed"
        );
        assert!(
            model_fills_view(&s(100.0, 50.0, 70.0), &f).is_err(),
            "cropped passed"
        );
        let blank = Silhouette::measure(&disk(10, 10, 0.0, 0.0, 0.0), 10, 10, G);
        assert!(model_centred(&blank, &f).is_err() && blank.ink == 0);
    }

    #[test]
    fn a_mask_hides_a_label_card_from_the_subject() {
        // a centred disk plus a card in the top-left corner: off centre until the card is masked
        let mut rgba = disk(200, 100, 100.0, 50.0, 30.0);
        for y in 2..20u32 {
            for x in 2..60u32 {
                let i = ((y * 200 + x) * 4) as usize;
                rgba[i..i + 3].copy_from_slice(&[230, 230, 230]);
            }
        }
        let pic = Picture::new(&rgba, 200, 100);
        let card = PixelRect {
            x: 0,
            y: 0,
            w: 64,
            h: 24,
        };
        assert!(model_centred(&Silhouette::measure_masked(pic, G, &[]), &Framing::SHOW).is_err());
        let masked = Silhouette::measure_masked(pic, G, &[card]);
        assert_eq!(model_centred(&masked, &Framing::SHOW), Ok(()), "{masked:?}");
    }

    #[test]
    fn centre_ndc_points_up_and_right() {
        let right_low = s(150.0, 75.0, 10.0).centre_ndc().expect("drawn");
        assert!(right_low[0] > 0.4 && right_low[1] < -0.4, "{right_low:?}");
    }

    #[test]
    fn a_look_shown_only_on_is_reported() {
        let both = [("dither".to_string(), false), ("dither".to_string(), true)];
        assert_eq!(shader_on_off_shown(&["dither"], &both), Ok(()));
        assert!(shader_on_off_shown(&["dither"], &both[1..]).is_err());
    }

    #[test]
    fn a_label_leaving_its_frame_or_overlapping_is_reported() {
        let frame = PixelRect {
            x: 0,
            y: 0,
            w: 300,
            h: 200,
        };
        let a = PixelRect {
            x: 10,
            y: 10,
            w: 100,
            h: 20,
        };
        let below = PixelRect {
            x: 10,
            y: 34,
            w: 100,
            h: 20,
        };
        let ok = [("a".to_string(), a), ("below".to_string(), below)];
        assert_eq!(text_within_frame(&ok, frame, 1), Ok(()));
        let wide = [("wide".to_string(), PixelRect { x: 250, w: 80, ..a })];
        assert!(text_within_frame(&wide, frame, 1).is_err());
        let over = [
            ("a".to_string(), a),
            ("over".to_string(), PixelRect { y: 20, ..a }),
        ];
        assert!(text_within_frame(&over, frame, 1).is_err());
    }
}
