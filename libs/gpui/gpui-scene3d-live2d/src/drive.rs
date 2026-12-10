//! The shared puppeting contract on a Live2D face (the contract moved out of the VRM scene, so Live2D no longer links
//! omuzaki): the same decision.v1 picks (the `expression` choice through
//! [`vulpine_gpui_scene3d_gltf_vrm::avatar::picks_from_answer`], blink and the lip vowels as picks, the fake stream, a
//! [`LipTrack`](vulpine_gpui_scene3d_gltf_vrm::avatar::LipTrack), the director faces and gaze), eased by the same
//! [`Ease`](vulpine_gpui_scene3d_gltf_vrm::avatar::Ease) and composed under the override table ([`Ease::face`]),
//! written onto a Live2D model's parameters by a recipe per expression; the gaze lands on the body, head and eyeball
//! parameters.
//!
//! - A [`FaceControl`] is a face control a Live2D model usually has (an eye's openness, the mouth's openness and form, a
//!   brow, the head's angles), found by the names Live2D's standard parameters and common VTube Studio rigs use
//!   ([`FaceControl::candidates`]). The first candidate a model has, and that moves something (bound, or followed by a
//!   bound parameter), drives the channel; a parameter claimed by one channel is not claimed again (the fox's one
//!   `eye_open` serves the left eye only, so a blink does not close it twice as fast).
//! - A recipe ([`recipe`]) says where each channel goes at a full pick, as a share of the way from its default to
//!   its maximum (positive) or minimum (negative). A pick at weight `w` moves it `w` of that; picks add, clamped.

use vulpine_gpui_scene3d_gltf_vrm::avatar::gaze::GazePose;
use vulpine_gpui_scene3d_gltf_vrm::avatar::{Ease, Expression};

use super::extras::Exp3;
use super::model::{Follow, Param};

/// A face control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaceControl {
    EyeLOpen,
    EyeROpen,
    EyeLSmile,
    EyeRSmile,
    MouthOpen,
    MouthForm,
    BrowL,
    BrowR,
    AngleX,
    AngleY,
    AngleZ,
    /// The gaze's eyes and body.
    EyeBallX,
    EyeBallY,
    BodyAngleX,
}

impl FaceControl {
    pub const ALL: [FaceControl; 14] = [
        FaceControl::EyeLOpen,
        FaceControl::EyeROpen,
        FaceControl::EyeLSmile,
        FaceControl::EyeRSmile,
        FaceControl::MouthOpen,
        FaceControl::MouthForm,
        FaceControl::BrowL,
        FaceControl::BrowR,
        FaceControl::AngleX,
        FaceControl::AngleY,
        FaceControl::AngleZ,
        FaceControl::EyeBallX,
        FaceControl::EyeBallY,
        FaceControl::BodyAngleX,
    ];

    /// The channel's name in a note.
    pub fn word(self) -> &'static str {
        match self {
            FaceControl::EyeLOpen => "eye_l_open",
            FaceControl::EyeROpen => "eye_r_open",
            FaceControl::EyeLSmile => "eye_l_smile",
            FaceControl::EyeRSmile => "eye_r_smile",
            FaceControl::MouthOpen => "mouth_open",
            FaceControl::MouthForm => "mouth_form",
            FaceControl::BrowL => "brow_l",
            FaceControl::BrowR => "brow_r",
            FaceControl::AngleX => "angle_x",
            FaceControl::AngleY => "angle_y",
            FaceControl::AngleZ => "angle_z",
            FaceControl::EyeBallX => "eye_ball_x",
            FaceControl::EyeBallY => "eye_ball_y",
            FaceControl::BodyAngleX => "body_angle_x",
        }
    }

    /// The parameter names that drive it, most standard first (matched without case).
    pub fn candidates(self) -> &'static [&'static str] {
        match self {
            FaceControl::EyeLOpen => &["ParamEyeLOpen", "PARAM_EYE_L_OPEN", "eye_open"],
            FaceControl::EyeROpen => &["ParamEyeROpen", "PARAM_EYE_R_OPEN", "eye_open"],
            FaceControl::EyeLSmile => &["ParamEyeLSmile", "PARAM_EYE_L_SMILE"],
            FaceControl::EyeRSmile => &["ParamEyeRSmile", "PARAM_EYE_R_SMILE"],
            FaceControl::MouthOpen => &[
                "ParamMouthOpenY",
                "PARAM_MOUTH_OPEN_Y",
                "MouthOpen",
                "ParamMouthOpen",
                "mouth_open",
            ],
            FaceControl::MouthForm => &["ParamMouthForm", "PARAM_MOUTH_FORM"],
            FaceControl::BrowL => &["ParamBrowLY", "PARAM_BROW_L_Y", "ParamLbrowAngle"],
            FaceControl::BrowR => &["ParamBrowRY", "PARAM_BROW_R_Y", "ParamRbrowAngle"],
            FaceControl::AngleX => &["ParamAngleX", "PARAM_ANGLE_X", "angle_x"],
            FaceControl::AngleY => &["ParamAngleY", "PARAM_ANGLE_Y", "angle_y"],
            FaceControl::AngleZ => &["ParamAngleZ", "PARAM_ANGLE_Z", "angle_z"],
            FaceControl::EyeBallX => &["ParamEyeBallX", "PARAM_EYE_BALL_X"],
            FaceControl::EyeBallY => &["ParamEyeBallY", "PARAM_EYE_BALL_Y"],
            FaceControl::BodyAngleX => &["ParamBodyAngleX", "PARAM_BODY_ANGLE_X"],
        }
    }
}

/// Where each channel goes at a full pick of `expression` (a share of its range from the default, -1..=1).
pub fn recipe(expression: Expression) -> &'static [(FaceControl, f32)] {
    use FaceControl::*;
    match expression {
        Expression::Blink => &[(EyeLOpen, -1.0), (EyeROpen, -1.0)],
        Expression::Happy => &[(EyeLSmile, 1.0), (EyeRSmile, 1.0), (MouthForm, 1.0)],
        Expression::Angry => &[
            (BrowL, -1.0),
            (BrowR, -1.0),
            (MouthForm, -0.6),
            (EyeLOpen, -0.2),
            (EyeROpen, -0.2),
        ],
        Expression::Sad => &[
            (BrowL, 0.5),
            (BrowR, 0.5),
            (MouthForm, -1.0),
            (EyeLOpen, -0.3),
            (EyeROpen, -0.3),
        ],
        Expression::Relaxed => &[
            (EyeLSmile, 0.5),
            (EyeRSmile, 0.5),
            (MouthForm, 0.4),
            (EyeLOpen, -0.4),
            (EyeROpen, -0.4),
        ],
        Expression::Surprised => &[
            (EyeLOpen, 1.0),
            (EyeROpen, 1.0),
            (BrowL, 1.0),
            (BrowR, 1.0),
            (MouthOpen, 0.6),
        ],
        Expression::Aa => &[(MouthOpen, 1.0)],
        Expression::Ih => &[(MouthOpen, 0.35), (MouthForm, 0.6)],
        Expression::Ou => &[(MouthOpen, 0.45), (MouthForm, -0.8)],
        Expression::Ee => &[(MouthOpen, 0.45), (MouthForm, 0.9)],
        Expression::Oh => &[(MouthOpen, 0.8), (MouthForm, -0.5)],
    }
}

/// `share` of the way from `p`'s default toward its maximum (positive) or minimum (negative), as an offset.
pub fn offset(p: &Param, share: f32) -> f32 {
    if share >= 0.0 {
        share * (p.max - p.default)
    } else {
        share * (p.default - p.min)
    }
}

/// Which parameter drives each channel on one model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drives {
    routes: Vec<(FaceControl, usize)>,
    /// The model's own exp3 each emotion pick wears in place of its recipe ([`Drives::wear`]).
    worn: Vec<(Expression, usize)>,
}

/// The words an exp3's name holds (lower case, letters only) that make it an emotion pick's: `Emote-HAPPY`, `smile` and
/// `F_joy` are all Happy.
pub fn emotion_words(expression: Expression) -> &'static [&'static str] {
    match expression {
        Expression::Happy => &["happy", "smile", "joy", "glad"],
        Expression::Angry => &["angry", "angery", "anger", "mad"],
        Expression::Sad => &["sad", "sorrow", "cry", "tear"],
        Expression::Relaxed => &["relaxed", "relax", "calm", "content"],
        Expression::Surprised => &["surprised", "surprise", "shock"],
        _ => &[],
    }
}

impl Drives {
    /// The channels `params` can drive: the first candidate each has that moves something, unclaimed.
    pub fn resolve(params: &[Param], follows: &[Follow]) -> Drives {
        Drives::resolve_grouped(params, follows, &[], &[])
    }

    /// [`Drives::resolve`] with the model3's groups: the `LipSync` group's first parameter is the mouth's, and the
    /// `EyeBlink` group's are the eyes' when no standard eye name is found.
    pub fn resolve_grouped(
        params: &[Param],
        follows: &[Follow],
        eye_blink: &[usize],
        lip_sync: &[usize],
    ) -> Drives {
        let moves = |i: usize| params[i].bound || follows.iter().any(|f| f.from == i);
        let mut routes: Vec<(FaceControl, usize)> = Vec::new();
        let free = |i: usize, routes: &[(FaceControl, usize)]| {
            i < params.len() && moves(i) && !routes.iter().any(|(_, j)| *j == i)
        };
        for c in FaceControl::ALL {
            let grouped = match c {
                FaceControl::MouthOpen => lip_sync.first().copied(),
                _ => None,
            }
            .filter(|&i| free(i, &routes));
            let found = grouped.or_else(|| {
                c.candidates().iter().find_map(|name| {
                    params
                        .iter()
                        .position(|p| p.id.eq_ignore_ascii_case(name))
                        .filter(|&i| free(i, &routes))
                })
            });
            let found = found.or_else(|| match c {
                FaceControl::EyeLOpen | FaceControl::EyeROpen => {
                    eye_blink.iter().copied().find(|&i| free(i, &routes))
                }
                _ => None,
            });
            if let Some(i) = found {
                routes.push((c, i));
            }
        }
        Drives {
            routes,
            worn: Vec::new(),
        }
    }

    /// Each emotion pick wears the first of `expressions` whose name holds one of its words ([`emotion_words`]) instead
    /// of its recipe; the emotions so matched, by name.
    pub fn wear(&mut self, expressions: &[Exp3]) -> Vec<(&'static str, String)> {
        self.worn.clear();
        let mut out = Vec::new();
        for e in Expression::ALL {
            let words = emotion_words(e);
            let found = expressions.iter().position(|x| {
                let name: String = x
                    .name
                    .chars()
                    .filter(char::is_ascii_alphabetic)
                    .collect::<String>()
                    .to_ascii_lowercase();
                words.iter().any(|w| name.contains(w))
            });
            if let Some(i) = found {
                self.worn.push((e, i));
                out.push((e.question(), expressions[i].name.clone()));
            }
        }
        out
    }

    /// How many emotions wear one of the model's exp3.
    pub fn worn_count(&self) -> usize {
        self.worn.len()
    }

    /// The exp3 `expression` wears, when the model has one.
    pub fn worn(&self, expression: Expression) -> Option<usize> {
        self.worn
            .iter()
            .find(|(e, _)| *e == expression)
            .map(|(_, i)| *i)
    }

    /// The parameter driving `channel`.
    pub fn param(&self, channel: FaceControl) -> Option<usize> {
        self.routes
            .iter()
            .find(|(c, _)| *c == channel)
            .map(|(_, i)| *i)
    }

    /// The channels the model has, by name.
    pub fn reached(&self) -> Vec<&'static str> {
        self.routes.iter().map(|(c, _)| c.word()).collect()
    }

    /// The channels it lacks, by name.
    pub fn missing(&self) -> Vec<&'static str> {
        FaceControl::ALL
            .into_iter()
            .filter(|c| self.param(*c).is_none())
            .map(FaceControl::word)
            .collect()
    }

    /// Adds the eased picks' offsets (composed under the override table) and the gaze to `values` (one per
    /// parameter), clamped to each range.
    pub fn apply(&self, params: &[Param], ease: &Ease, values: &mut [f32]) {
        self.apply_with(params, ease, values, &[]);
    }

    /// [`Drives::apply`], an emotion the model has an exp3 for ([`Drives::wear`]) wearing that at the pick's eased
    /// weight instead of its recipe.
    pub fn apply_with(
        &self,
        params: &[Param],
        ease: &Ease,
        values: &mut [f32],
        expressions: &[Exp3],
    ) {
        let mut touched = vec![false; values.len()];
        let face = ease.face();
        for e in Expression::ALL {
            let w = face.get(e);
            if w <= 0.0 {
                continue;
            }
            if let Some(x) = self.worn(e).and_then(|i| expressions.get(i)) {
                x.apply(params, values, w);
                continue;
            }
            for &(channel, share) in recipe(e) {
                if let Some(i) = self.param(channel)
                    && let (Some(p), Some(v)) = (params.get(i), values.get_mut(i))
                {
                    *v += w * offset(p, share);
                    touched[i] = true;
                }
            }
        }
        for (channel, add) in gaze_offsets(&ease.gaze_pose(), ease.gaze.split.eyes_max) {
            if add != 0.0
                && let Some(i) = self.param(channel)
                && let Some(v) = values.get_mut(i)
            {
                *v += add;
                touched[i] = true;
            }
        }
        for (i, v) in values.iter_mut().enumerate() {
            if touched[i] {
                let p = &params[i];
                *v = v.clamp(p.min.min(p.max), p.max.max(p.min));
            }
        }
    }
}

/// The gaze on Live2D's standard parameters, in their own units: the body's turn (spine and chest) on `ParamBodyAngleX`
/// and the head's (neck and head) on `ParamAngleX` / `ParamAngleY`, degrees as Live2D's standard parameters are; the
/// eyes on `ParamEyeBallX` / `ParamEyeBallY`, `-1..=1` over the eyes' reach. Positive is the viewer's right and up.
pub fn gaze_offsets(pose: &GazePose, eyes_max: (f32, f32)) -> [(FaceControl, f32); 5] {
    let [spine, chest, neck, head] = pose.body;
    [
        (FaceControl::BodyAngleX, spine.0 + chest.0),
        (FaceControl::AngleX, neck.0 + head.0),
        (FaceControl::AngleY, neck.1 + head.1),
        (
            FaceControl::EyeBallX,
            (pose.eyes.0 / eyes_max.0.max(f32::EPSILON)).clamp(-1.0, 1.0),
        ),
        (
            FaceControl::EyeBallY,
            (pose.eyes.1 / eyes_max.1.max(f32::EPSILON)).clamp(-1.0, 1.0),
        ),
    ]
}
