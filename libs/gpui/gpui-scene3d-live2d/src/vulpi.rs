//! The built-in fox face: the Avatar look's portrait when no Live2D model is named, a fox people want to look at, made
//! here in code (no Cubism model, no copied art; CC0 like [`super::fixture`]) and drawn on the same [`Model`] seam, so
//! a user's own model still replaces it.
//!
//! - **Art** ([`super::vulpi_art`]): one painted page, 27 meshes in layers: ears with shaded tips, a bib, the head with
//!   its pale mask and cheek ruff, a blush, brows, eye whites with the irises, pupils and highlights clipped to them,
//!   inked lids, the muzzle, the mouth (inside, tongue, fangs, lines) and the nose. Painted in the host's
//!   [`FaceColors`] (the fox app hands the 3D fox's, vulpi's blue), so the face is the host's character, and with a
//!   [`Shading`]: painted (smooth, the default) or faceted (flat-lit triangle planes, straight edges).
//! - **Posed on Live2D's standard parameters** ([`PARAMS`]), so the shared puppeting contract
//!   ([`super::drive`]) finds every face channel by name: the head's turn and nod as a rotation of each layer at its own
//!   depth (the muzzle and nose sit in front of the face, the ears behind it: real parallax, the far eye
//!   foreshortened), the tilt about the neck, the body's turn and breath under the head, each eye's openness and smile
//!   (a crescent), the eyeballs, the pupils' size, the brows' height and angle, the mouth's opening and form (the jaw
//!   drops), the blush, the ears' pose, and two fox cues a host may set: listening (the ears perk, the head cocks) and
//!   thinking (one ear cocked, one brow up).
//! - **Its own life** ([`Model::extras`]): a physics3 spring on each ear driven by the head's turn and tilt and the
//!   body's turn (it settles, so a still fox draws nothing), an idle motion3 (an ear flick, a blink, a slow sway) for
//!   hosts that run the model's idle, and an exp3 for each emotion pick (happy, sad, angry, relaxed, surprised) that
//!   moves the ears and pupils too, worn in place of the generic recipes.
//!
//! Posing is direct, not keyform tables: each mesh's points are a function of the values, so a pose is exact at every
//! value and costs a few microseconds.

use super::extras::{Exp3, Extras};
use super::model::{BlendMode, Drawable, MeshPose, Model, Page, Param, Pose};
use super::vulpi_art::{atlas, Art, Atlas, PAGE_EDGE};
use super::vulpi_paint::Cell;
pub use super::vulpi_paint::{FaceColors, Shading};
use vulpine_gpui_motion::easing::smoothstep;

/// The parameters: id, min, max, default (every one moves something).
pub const PARAMS: [(&str, f32, f32, f32); 26] = [
    ("ParamAngleX", -30.0, 30.0, 0.0),
    ("ParamAngleY", -30.0, 30.0, 0.0),
    ("ParamAngleZ", -30.0, 30.0, 0.0),
    ("ParamBodyAngleX", -10.0, 10.0, 0.0),
    ("ParamBreath", 0.0, 1.0, 0.0),
    ("ParamEyeLOpen", 0.0, 1.3, 1.0),
    ("ParamEyeROpen", 0.0, 1.3, 1.0),
    ("ParamEyeLSmile", 0.0, 1.0, 0.0),
    ("ParamEyeRSmile", 0.0, 1.0, 0.0),
    ("ParamEyeBallX", -1.0, 1.0, 0.0),
    ("ParamEyeBallY", -1.0, 1.0, 0.0),
    ("ParamEyeBallForm", -1.0, 1.0, 0.0),
    ("ParamBrowLY", -1.0, 1.0, 0.0),
    ("ParamBrowRY", -1.0, 1.0, 0.0),
    ("ParamBrowLAngle", -1.0, 1.0, 0.0),
    ("ParamBrowRAngle", -1.0, 1.0, 0.0),
    ("ParamMouthOpenY", 0.0, 1.0, 0.0),
    ("ParamMouthForm", -1.0, 1.0, 0.0),
    ("ParamCheek", 0.0, 1.0, 0.0),
    ("ParamEarL", -1.0, 1.0, 0.0),
    ("ParamEarR", -1.0, 1.0, 0.0),
    ("ParamEarLSway", -10.0, 10.0, 0.0),
    ("ParamEarRSway", -10.0, 10.0, 0.0),
    ("ParamEarTwitch", 0.0, 1.0, 0.0),
    (LISTEN, 0.0, 1.0, 0.0),
    (THINK, 0.0, 1.0, 0.0),
];

/// The listening cue: the ears perk forward and the head cocks.
pub const LISTEN: &str = "ParamFoxListen";
/// The thinking cue: one ear cocked back, one brow up, the mouth to one side.
pub const THINK: &str = "ParamFoxThink";

const ANGLE_X: usize = 0;
const ANGLE_Y: usize = 1;
const ANGLE_Z: usize = 2;
const BODY_X: usize = 3;
const BREATH: usize = 4;
const EYE_OPEN: [usize; 2] = [5, 6];
const EYE_SMILE: [usize; 2] = [7, 8];
const BALL_X: usize = 9;
const BALL_Y: usize = 10;
const BALL_FORM: usize = 11;
const BROW_Y: [usize; 2] = [12, 13];
const BROW_ANGLE: [usize; 2] = [14, 15];
const MOUTH_OPEN: usize = 16;
const MOUTH_FORM: usize = 17;
const CHEEK: usize = 18;
const EAR: [usize; 2] = [19, 20];
const EAR_SWAY: [usize; 2] = [21, 22];
const TWITCH: usize = 23;
const LISTEN_I: usize = 24;
const THINK_I: usize = 25;

/// Where the features sit (the right one; the left mirrors it), head units, y up.
const EYE: [f32; 2] = [0.41, 0.15];
const EYE_W: f32 = 0.235;
const EYE_TOP: f32 = 0.205;
const EYE_BOTTOM: f32 = 0.14;
const EYE_TILT: f32 = 0.035;
const BROW: [f32; 2] = [0.41, 0.47];
const BLUSH: [f32; 2] = [0.62, -0.08];
const EAR_BASE: [f32; 2] = [0.56, 0.66];
const EAR_OUT_DEG: f32 = 24.0;
const NOSE: [f32; 2] = [0.0, -0.27];
const MOUTH_Y: f32 = -0.50;
const MOUTH_W: f32 = 0.165;
/// The neck, the tilt's pivot.
const NECK: [f32; 2] = [0.0, -0.85];

/// A mesh: its art, its grid, and which side it is (-1 the viewer's left, 1 the right, 0 the middle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Ear(i8),
    Body,
    Head,
    Blush(i8),
    Brow(i8),
    White(i8),
    Iris(i8),
    Pupil(i8),
    Shine(i8),
    Lower(i8),
    Lid(i8),
    Muzzle,
    Mouth,
    Tongue,
    Teeth,
    Lip,
    Line,
    Nose,
}

/// The meshes, in draw order (back to front).
pub const PARTS: [Part; 27] = [
    Part::Ear(-1),
    Part::Ear(1),
    Part::Body,
    Part::Head,
    Part::Blush(-1),
    Part::Blush(1),
    Part::Brow(-1),
    Part::Brow(1),
    Part::White(-1),
    Part::White(1),
    Part::Iris(-1),
    Part::Iris(1),
    Part::Pupil(-1),
    Part::Pupil(1),
    Part::Shine(-1),
    Part::Shine(1),
    Part::Lower(-1),
    Part::Lower(1),
    Part::Lid(-1),
    Part::Lid(1),
    Part::Muzzle,
    Part::Mouth,
    Part::Tongue,
    Part::Teeth,
    Part::Lip,
    Part::Line,
    Part::Nose,
];

impl Part {
    pub fn art(self) -> Art {
        match self {
            Part::Ear(_) => Art::Ear,
            Part::Body => Art::Body,
            Part::Head => Art::Head,
            Part::Blush(_) => Art::Blush,
            Part::Brow(_) => Art::Brow,
            Part::White(_) => Art::White,
            Part::Iris(_) => Art::Iris,
            Part::Pupil(_) => Art::Pupil,
            Part::Shine(_) => Art::Shine,
            Part::Lower(_) => Art::Lower,
            Part::Lid(_) => Art::Lid,
            Part::Muzzle => Art::Muzzle,
            Part::Mouth => Art::Mouth,
            Part::Tongue => Art::Tongue,
            Part::Teeth => Art::Teeth,
            Part::Lip | Part::Line => Art::Line,
            Part::Nose => Art::Nose,
        }
    }

    /// The grid's cells across and up.
    fn grid(self) -> (u16, u16) {
        match self {
            Part::Head => (14, 14),
            Part::Body | Part::Muzzle => (8, 8),
            Part::Ear(_) => (4, 8),
            Part::White(_) => (12, 4),
            Part::Lid(_) | Part::Line => (16, 2),
            Part::Lower(_) | Part::Lip => (12, 1),
            Part::Mouth => (14, 4),
            Part::Iris(_) | Part::Tongue | Part::Nose => (4, 4),
            Part::Brow(_) | Part::Teeth => (4, 2),
            Part::Pupil(_) | Part::Shine(_) | Part::Blush(_) => (2, 2),
        }
    }

    /// The meshes whose shape clips this one (indices into [`PARTS`]).
    fn masks(self) -> Vec<u32> {
        let at = |p: Part| PARTS.iter().position(|q| *q == p).unwrap_or(0) as u32;
        match self {
            Part::Iris(s) | Part::Pupil(s) | Part::Shine(s) => vec![at(Part::White(s))],
            Part::Tongue | Part::Teeth => vec![at(Part::Mouth)],
            _ => Vec::new(),
        }
    }
}

/// The values a pose reads, named.
struct At<'a>(&'a [f32]);

impl At<'_> {
    fn get(&self, i: usize) -> f32 {
        self.0.get(i).copied().unwrap_or(PARAMS[i].3)
    }

    /// A side's value (-1 the viewer's left: the fox's right, whose Live2D name is R).
    fn side(&self, pair: [usize; 2], side: i8) -> f32 {
        // Live2D's L and R are the character's own: its left eye is on the viewer's right
        self.get(if side < 0 { pair[1] } else { pair[0] })
    }
}

/// The head's turn, tilt and place for one pose.
struct View {
    yaw: (f32, f32),
    pitch: (f32, f32),
    roll: (f32, f32),
    offset: [f32; 2],
}

/// How far in front of the head's plane a point of the face is (a flattened ellipsoid).
fn surface(p: [f32; 2]) -> f32 {
    let (x, y) = (p[0] / 1.2, (p[1] - 0.05) / 1.25);
    0.85 * (1.0 - x * x - y * y).max(0.0).sqrt()
}

/// The muzzle's bump in front of the face.
fn snout(p: [f32; 2]) -> f32 {
    let (x, y) = (p[0] / 0.42, (p[1] + 0.42) / 0.42);
    0.3 * (1.0 - x * x - y * y).max(0.0)
}

impl View {
    fn new(v: &At) -> View {
        let think = v.get(THINK_I);
        let listen = v.get(LISTEN_I);
        let yaw = (v.get(ANGLE_X) / 30.0 * 24.0).to_radians();
        let pitch = (v.get(ANGLE_Y) / 30.0 * 16.0).to_radians();
        let roll = (v.get(ANGLE_Z) * 0.5 + 6.0 * listen - 4.0 * think).to_radians();
        let body = v.get(BODY_X) / 10.0;
        View {
            yaw: yaw.sin_cos(),
            pitch: pitch.sin_cos(),
            roll: roll.sin_cos(),
            offset: [body * 0.05, 0.036 * v.get(BREATH)],
        }
    }

    /// A point of the head at depth `z` (in front of its plane), turned, tilted and placed.
    fn place(&self, p: [f32; 2], z: f32) -> [f32; 2] {
        let (sy, cy) = self.yaw;
        let (sp, cp) = self.pitch;
        let x = p[0] * cy + z * sy;
        let z1 = -p[0] * sy + z * cy;
        let y = (p[1] - 0.05) * cp + z1 * sp + 0.05;
        let (sr, cr) = self.roll;
        let (dx, dy) = (x - NECK[0], y - NECK[1]);
        [
            NECK[0] + dx * cr - dy * sr + self.offset[0],
            NECK[1] + dx * sr + dy * cr + self.offset[1],
        ]
    }

    /// A point on the face's surface (`lift` in front of it).
    fn face(&self, p: [f32; 2], lift: f32) -> [f32; 2] {
        self.place(p, surface(p) + lift)
    }
}

fn rotate(p: [f32; 2], deg: f32) -> [f32; 2] {
    let (s, c) = deg.to_radians().sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

/// An eye's lids at one pose: the top and bottom curves over `q` (-1 the inner corner, 1 the outer).
struct Eye {
    centre: [f32; 2],
    side: f32,
    width: f32,
    open: f32,
    smile: f32,
}

impl Eye {
    fn new(v: &At, side: i8) -> Eye {
        let s = f32::from(side);
        Eye {
            centre: [EYE[0] * s, EYE[1]],
            side: s,
            width: EYE_W * (1.0 + 0.08 * (v.side(EYE_OPEN, side) - 1.0).max(0.0)),
            open: v.side(EYE_OPEN, side).max(0.0),
            smile: v.side(EYE_SMILE, side).clamp(0.0, 1.0),
        }
    }

    fn x(&self, q: f32) -> f32 {
        self.centre[0] + self.side * q * self.width
    }

    /// The line the lids meet on when shut: a drooped curve, an arch when smiling.
    fn shut(&self, q: f32) -> f32 {
        let round = 1.0 - q * q;
        let droop = self.centre[1] - 0.02 - 0.04 * round + EYE_TILT * q * 0.8;
        let arch = self.centre[1] + 0.03 + 0.07 * round + EYE_TILT * q;
        droop + (arch - droop) * self.smile
    }

    fn top(&self, q: f32) -> f32 {
        let open = self.centre[1] + EYE_TOP * (1.0 - q * q).max(0.0).powf(0.55) + EYE_TILT * q;
        let l = self.shut(q);
        l + self.open * (open - l)
    }

    fn bottom(&self, q: f32) -> f32 {
        let round = (1.0 - q * q).max(0.0);
        let open = self.centre[1] - EYE_BOTTOM * round.powf(0.8) + EYE_TILT * q * 0.6;
        let crescent = self.centre[1] + EYE_TOP * 0.45 * round.powf(0.7) + EYE_TILT * q;
        let lower = open + (crescent - open) * self.smile;
        let l = self.shut(q);
        l + self.open * (lower - l)
    }

    /// Where the iris sits: the eyeballs' aim within the eye.
    fn iris(&self, v: &At) -> [f32; 2] {
        [
            self.centre[0] + v.get(BALL_X) * 0.075,
            self.centre[1] + 0.022 + v.get(BALL_Y) * 0.05,
        ]
    }
}

/// The mouth's curves at one pose: the line (a fox's "w") and the opening's lower edge, over `q` (-1..1 across).
struct Mouth {
    open: f32,
    form: f32,
    width: f32,
    shift: f32,
}

impl Mouth {
    fn new(v: &At) -> Mouth {
        let open = v.get(MOUTH_OPEN).clamp(0.0, 1.0);
        let form = v.get(MOUTH_FORM).clamp(-1.0, 1.0);
        Mouth {
            open,
            form,
            width: MOUTH_W
                * (1.0 + 0.12 * form.max(0.0))
                * (1.0 - 0.3 * (-form).max(0.0) * (open * 2.0).min(1.0)),
            shift: 0.05 * v.get(THINK_I),
        }
    }

    fn x(&self, q: f32) -> f32 {
        q * self.width + self.shift
    }

    fn line(&self, q: f32) -> f32 {
        MOUTH_Y - 0.035 * (std::f32::consts::PI * q.abs()).sin() + 0.045 * self.form * q * q
    }

    fn lower(&self, q: f32) -> f32 {
        let depth = 0.3 * (1.0 + 0.3 * (-self.form).max(0.0)) * self.open;
        self.line(q) - depth * (1.0 - q * q).max(0.0).powf(0.6)
    }
}

/// How far the chin drops at `y` for this opening.
fn jaw(y: f32, open: f32) -> f32 {
    -0.07 * open * smoothstep(MOUTH_Y, MOUTH_Y - 0.25, y)
}

/// The built-in fox face.
#[derive(Debug)]
pub struct VulpiFace {
    /// The page in the face's palette, shared by every face in it.
    atlas: &'static Atlas,
    params: Vec<Param>,
    meshes: Vec<Drawable>,
    /// Each mesh's cell and grid, for posing.
    cells: Vec<(Cell, (u16, u16))>,
    extras: Option<Extras>,
}

impl VulpiFace {
    /// The face in `palette`'s colours, painted (its page is painted once per palette and shared).
    pub fn new(palette: FaceColors) -> VulpiFace {
        VulpiFace::with_finish(palette, Shading::Painted)
    }

    /// The face in `palette`'s colours with `finish` (painted, or faceted planes); the parts, parameters and motion are
    /// the same either way.
    pub fn with_finish(palette: FaceColors, finish: Shading) -> VulpiFace {
        let atlas = atlas(&palette, finish);
        let params: Vec<Param> = PARAMS
            .iter()
            .map(|&(id, min, max, default)| Param {
                id: id.into(),
                min,
                max,
                default,
                bound: true,
            })
            .collect();
        let mut cells = Vec::new();
        let meshes = PARTS
            .iter()
            .map(|&part| {
                let cell = *atlas.cell(part.art());
                let (nu, nv) = part.grid();
                cells.push((cell, (nu, nv)));
                let [x0, y0, x1, y1] = cell.rect;
                let mut uvs = Vec::new();
                for j in 0..=nv {
                    for i in 0..=nu {
                        let (u, v) = (f32::from(i) / f32::from(nu), f32::from(j) / f32::from(nv));
                        uvs.push(cell.uv([x0 + u * (x1 - x0), y0 + v * (y1 - y0)], PAGE_EDGE));
                    }
                }
                let mut triangles = Vec::new();
                let at = |i: u16, j: u16| j * (nu + 1) + i;
                for j in 0..nv {
                    for i in 0..nu {
                        triangles.extend([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
                        triangles.extend([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
                    }
                }
                Drawable {
                    page: 0,
                    uvs,
                    triangles,
                    blend: BlendMode::Normal,
                    masks: part.masks(),
                    inverted: false,
                    double_sided: true,
                }
            })
            .collect();
        let extras = Some(extras(&params));
        VulpiFace {
            atlas,
            params,
            meshes,
            cells,
            extras,
        }
    }

    /// One mesh's points and opacity at a pose.
    fn place(&self, k: usize, v: &At, view: &View) -> (Vec<[f32; 2]>, f32) {
        let part = PARTS[k];
        let (cell, (nu, nv)) = self.cells[k];
        let [x0, y0, x1, y1] = cell.rect;
        let mut points = Vec::with_capacity(usize::from((nu + 1) * (nv + 1)));
        let mut opacity = 1.0;
        let mouth = Mouth::new(v);
        for j in 0..=nv {
            for i in 0..=nu {
                let (u, w) = (f32::from(i) / f32::from(nu), f32::from(j) / f32::from(nv));
                let local = [x0 + u * (x1 - x0), y0 + w * (y1 - y0)];
                let p = match part {
                    Part::Ear(side) => ear(v, view, side, local, w),
                    Part::Body => body(v, local),
                    Part::Head => view.face(local, 0.0),
                    Part::Blush(side) => {
                        opacity = (v.get(CHEEK) * 0.85).clamp(0.0, 1.0);
                        let s = f32::from(side);
                        let p = [BLUSH[0] * s + local[0], BLUSH[1] + local[1]];
                        view.face(p, 0.03)
                    }
                    Part::Brow(side) => view.face(brow(v, side, local), 0.035),
                    Part::White(side) => {
                        let e = Eye::new(v, side);
                        let q = 2.0 * u - 1.0;
                        let (b, t) = (e.bottom(q), e.top(q));
                        view.face([e.x(q), b + w * (t - b)], 0.02)
                    }
                    Part::Iris(side) => {
                        let c = Eye::new(v, side).iris(v);
                        view.face([c[0] + local[0], c[1] + local[1]], 0.025)
                    }
                    Part::Pupil(side) => {
                        let c = Eye::new(v, side).iris(v);
                        let k = 1.0 + 0.32 * v.get(BALL_FORM);
                        view.face([c[0] + local[0] * k, c[1] + local[1] * k], 0.026)
                    }
                    Part::Shine(side) => {
                        let e = Eye::new(v, side);
                        let c = [
                            e.centre[0] + v.get(BALL_X) * 0.06,
                            e.centre[1] + 0.022 + v.get(BALL_Y) * 0.04,
                        ];
                        view.face([c[0] + local[0], c[1] + local[1]], 0.027)
                    }
                    Part::Lower(side) => {
                        let e = Eye::new(v, side);
                        opacity = e.open.min(1.0) * (1.0 - 0.7 * e.smile);
                        let q = -1.0 + 2.15 * u;
                        view.face([e.x(q), e.bottom(q) + local[1] - 0.042], 0.03)
                    }
                    Part::Lid(side) => {
                        let e = Eye::new(v, side);
                        let q = -1.06 + 2.25 * u;
                        view.face([e.x(q), e.top(q) + local[1] - 0.045], 0.03)
                    }
                    Part::Muzzle => {
                        let p = [local[0], local[1] + jaw(local[1], mouth.open)];
                        view.place(p, surface(local) + snout(local))
                    }
                    Part::Mouth => {
                        let q = 2.0 * u - 1.0;
                        let (b, t) = (mouth.lower(q), mouth.line(q));
                        let p = [mouth.x(q), b + w * (t - b)];
                        view.place(p, surface(p) + snout(p) + 0.01)
                    }
                    Part::Tongue => {
                        let p = [
                            mouth.shift + local[0] * (0.8 + 0.4 * mouth.open),
                            mouth.lower(0.0) + 0.045 + local[1],
                        ];
                        view.place(p, surface(p) + snout(p) + 0.012)
                    }
                    Part::Teeth => {
                        let p = [
                            mouth.shift + local[0] * mouth.width / MOUTH_W,
                            mouth.line(0.4) + 0.006 + local[1],
                        ];
                        view.place(p, surface(p) + snout(p) + 0.013)
                    }
                    Part::Lip => {
                        opacity = smoothstep(0.02, 0.15, mouth.open) * 0.8;
                        let q = -0.92 + 1.84 * u;
                        let p = [mouth.x(q), mouth.lower(q) + local[1] - 0.025];
                        view.place(p, surface(p) + snout(p) + 0.014)
                    }
                    Part::Line => {
                        let q = -1.12 + 2.24 * u;
                        let p = [mouth.x(q), mouth.line(q) + local[1] - 0.025];
                        view.place(p, surface(p) + snout(p) + 0.015)
                    }
                    Part::Nose => {
                        let p = [NOSE[0] + local[0], NOSE[1] + local[1]];
                        view.place(p, surface(p) + snout(p) + 0.05)
                    }
                };
                points.push(p);
            }
        }
        (points, opacity)
    }
}

/// An ear's point: its pose (perked, drooped, cocked, flicked, swung) about its base, behind the face.
fn ear(v: &At, view: &View, side: i8, local: [f32; 2], up: f32) -> [f32; 2] {
    let s = f32::from(side);
    let listen = v.get(LISTEN_I);
    let think = v.get(THINK_I);
    let mut e = v.side(EAR, side) + 0.8 * listen;
    let mut out = EAR_OUT_DEG;
    let mut tall = 1.0;
    if side < 0 {
        // the viewer's left ear flicks, and cocks back while thinking
        let twitch = v.get(TWITCH);
        out += 14.0 * twitch + 18.0 * think;
        tall -= 0.1 * twitch;
    } else {
        e += 0.4 * think;
    }
    let e = e.clamp(-1.0, 1.0);
    out += -12.0 * e.max(0.0) + 40.0 * (-e).max(0.0);
    tall *= 1.0 + 0.05 * e.max(0.0) - 0.12 * (-e).max(0.0);
    let wide = 1.0 - 0.12 * listen;
    let sway = v.side(EAR_SWAY, side) * 1.6 * (0.35 + 0.65 * up);
    let p = [local[0] * s * wide, local[1] * tall];
    let p = rotate(p, -s * out + sway);
    view.place([EAR_BASE[0] * s + p[0], EAR_BASE[1] + p[1]], 0.1)
}

/// A point of the bib and shoulders: the body's turn leans it, a breath lifts it.
fn body(v: &At, p: [f32; 2]) -> [f32; 2] {
    let breath = v.get(BREATH);
    let lean = v.get(BODY_X) / 10.0;
    let up = (p[1] + 1.6) / 1.2;
    [
        p[0] * (1.0 + 0.012 * breath) + lean * 0.05 * up,
        -1.6 + (p[1] + 1.6) * (1.0 + 0.03 * breath),
    ]
}

/// A brow's point: raised, angled (its inner end up for worry, down for anger), one lifted while thinking.
fn brow(v: &At, side: i8, local: [f32; 2]) -> [f32; 2] {
    let s = f32::from(side);
    let think = v.get(THINK_I);
    let mut lift = v.side(BROW_Y, side) * 0.075;
    let mut angle = v.side(BROW_ANGLE, side);
    if side < 0 {
        lift += 0.07 * think;
    } else {
        angle -= 0.4 * think;
    }
    // the art's inner end is at x < 0, so the left brow is the art mirrored
    let p = rotate([local[0] * s, local[1]], -s * angle * 18.0);
    [BROW[0] * s + p[0], BROW[1] + lift + p[1]]
}

impl Model for VulpiFace {
    fn params(&self) -> &[Param] {
        &self.params
    }

    fn meshes(&self) -> &[Drawable] {
        &self.meshes
    }

    /// The one page painted per process for the face's palette ([`atlas`]): every face in it shares the page, none
    /// holds a copy. Kept for the process rather than painted per face so a reopened portrait shows at once instead of
    /// repainting (150 to 380 ms); the cost is 4 MiB held after the last face closes.
    fn pages(&self) -> &[Page] {
        std::slice::from_ref(&self.atlas.page)
    }

    fn extras(&mut self) -> Extras {
        self.extras.take().unwrap_or_default()
    }

    fn pose(&mut self, values: &[f32]) -> Result<Pose, String> {
        let v = At(values);
        let view = View::new(&v);
        let meshes = (0..PARTS.len())
            .map(|k| {
                let (points, opacity) = self.place(k, &v, &view);
                Some(MeshPose {
                    points,
                    opacity,
                    multiply: [1.0; 3],
                    screen: [0.0; 3],
                })
            })
            .collect();
        Ok(Pose {
            meshes,
            ranks: (0..PARTS.len() as i32).collect(),
        })
    }
}

// --- the model's own files (CC0, written here) ---

/// The ears' springs: the head's turn and tilt and the body's turn swing each ear, which settles.
pub const PHYSICS3: &str = r#"{"Version":3,"Meta":{"PhysicsSettingCount":1,"TotalInputCount":3,
"TotalOutputCount":2,"VertexCount":2,"Fps":60,"EffectiveForces":{"Gravity":{"X":0,"Y":-1},"Wind":{"X":0,"Y":0}},
"PhysicsDictionary":[]},"PhysicsSettings":[{"Id":"Ears","Input":[
{"Source":{"Target":"Parameter","Id":"ParamAngleX"},"Weight":60,"Type":"X","Reflect":false},
{"Source":{"Target":"Parameter","Id":"ParamBodyAngleX"},"Weight":40,"Type":"X","Reflect":false},
{"Source":{"Target":"Parameter","Id":"ParamAngleZ"},"Weight":50,"Type":"Angle","Reflect":false}],
"Output":[{"Destination":{"Target":"Parameter","Id":"ParamEarLSway"},"VertexIndex":1,"Scale":25,"Weight":100,
"Type":"Angle","Reflect":false},{"Destination":{"Target":"Parameter","Id":"ParamEarRSway"},"VertexIndex":1,
"Scale":25,"Weight":100,"Type":"Angle","Reflect":false}],
"Vertices":[{"Position":{"X":0,"Y":0},"Mobility":1,"Delay":1,"Acceleration":1,"Radius":0},
{"Position":{"X":0,"Y":8},"Mobility":0.92,"Delay":0.85,"Acceleration":1.4,"Radius":8}],
"Normalization":{"Position":{"Minimum":-10,"Default":0,"Maximum":10},"Angle":{"Minimum":-10,"Default":0,
"Maximum":10}}}]}"#;

/// The idle loop, 6 s: an ear flick at 2 s and a smaller one at 4.4 s, a blink at 3.2 s, a slow sway.
pub const IDLE3: &str = r#"{"Version":3,"Meta":{"Duration":6,"Fps":30,"Loop":true,"AreBeziersRestricted":true,
"CurveCount":4,"TotalSegmentCount":21,"TotalPointCount":25,"UserDataCount":0,"TotalUserDataSize":0},"Curves":[
{"Target":"Parameter","Id":"ParamEarTwitch","FadeInTime":0,"FadeOutTime":0,
"Segments":[0,0, 0,2.0,0, 0,2.08,1, 0,2.25,0, 0,4.4,0, 0,4.48,0.6, 0,4.62,0, 0,6,0]},
{"Target":"Parameter","Id":"ParamEyeLOpen","FadeInTime":0,"FadeOutTime":0,
"Segments":[0,1, 0,3.2,1, 0,3.28,0, 0,3.32,0, 0,3.44,1, 0,6,1]},
{"Target":"Parameter","Id":"ParamEyeROpen","FadeInTime":0,"FadeOutTime":0,
"Segments":[0,1, 0,3.2,1, 0,3.28,0, 0,3.32,0, 0,3.44,1, 0,6,1]},
{"Target":"Parameter","Id":"ParamAngleZ","FadeInTime":0,"FadeOutTime":0,
"Segments":[0,0, 0,1.5,2, 0,3,0, 0,4.5,-2, 0,6,0]}]}"#;

/// The emotion picks' exp3s: each names its emotion, so [`super::drive::Drives::wear`] wears it.
pub const EXPRESSIONS: [(&str, &str); 5] = [
    (
        "Fox_Happy",
        r#"[["ParamEyeLSmile",1,"Add"],["ParamEyeRSmile",1,"Add"],["ParamMouthForm",1,"Add"],
["ParamMouthOpenY",0.15,"Add"],["ParamCheek",0.8,"Add"],["ParamEarL",0.4,"Add"],["ParamEarR",0.4,"Add"],
["ParamBrowLY",0.3,"Add"],["ParamBrowRY",0.3,"Add"],["ParamEyeBallForm",0.3,"Add"]]"#,
    ),
    (
        "Fox_Sad",
        r#"[["ParamBrowLAngle",1,"Add"],["ParamBrowRAngle",1,"Add"],["ParamBrowLY",-0.2,"Add"],
["ParamBrowRY",-0.2,"Add"],["ParamMouthForm",-0.9,"Add"],["ParamEyeLOpen",0.8,"Multiply"],
["ParamEyeROpen",0.8,"Multiply"],["ParamEarL",-0.9,"Add"],["ParamEarR",-0.9,"Add"],["ParamEyeBallForm",0.4,"Add"]]"#,
    ),
    (
        "Fox_Angry",
        r#"[["ParamBrowLAngle",-1,"Add"],["ParamBrowRAngle",-1,"Add"],["ParamBrowLY",-0.5,"Add"],
["ParamBrowRY",-0.5,"Add"],["ParamMouthForm",-0.5,"Add"],["ParamEyeLOpen",0.85,"Multiply"],
["ParamEyeROpen",0.85,"Multiply"],["ParamEarL",-0.7,"Add"],["ParamEarR",-0.7,"Add"],["ParamEyeBallForm",-0.4,"Add"]]"#,
    ),
    (
        "Fox_Relaxed",
        r#"[["ParamEyeLOpen",0.32,"Multiply"],["ParamEyeROpen",0.32,"Multiply"],["ParamEyeLSmile",0.1,"Add"],
["ParamEyeRSmile",0.1,"Add"],["ParamMouthForm",0.35,"Add"],["ParamEarL",-0.35,"Add"],["ParamEarR",-0.35,"Add"],
["ParamBrowLY",-0.25,"Add"],["ParamBrowRY",-0.25,"Add"],["ParamBrowLAngle",0.2,"Add"],["ParamBrowRAngle",0.2,"Add"]]"#,
    ),
    (
        "Fox_Surprised",
        r#"[["ParamEyeLOpen",0.3,"Add"],["ParamEyeROpen",0.3,"Add"],["ParamEyeBallForm",-0.8,"Add"],
["ParamBrowLY",1,"Add"],["ParamBrowRY",1,"Add"],["ParamMouthOpenY",0.45,"Add"],["ParamMouthForm",-0.8,"Add"],
["ParamEarL",1,"Add"],["ParamEarR",1,"Add"]]"#,
    ),
];

/// An exp3 file from one of [`EXPRESSIONS`]' rows (id, value, blend).
pub fn exp3_json(rows: &str) -> serde_json::Value {
    let rows: Vec<(String, f32, String)> = serde_json::from_str(rows).unwrap_or_default();
    serde_json::json!({
        "Type": "Live2D Expression",
        "FadeInTime": 0.3,
        "FadeOutTime": 0.3,
        "Parameters": rows
            .iter()
            .map(|(id, value, blend)| serde_json::json!({"Id": id, "Value": value, "Blend": blend}))
            .collect::<Vec<_>>(),
    })
}

fn extras(params: &[Param]) -> Extras {
    let mut extras = Extras::default();
    extras.load_physics(PHYSICS3.as_bytes(), params);
    extras.load_idle(IDLE3.as_bytes());
    for (name, rows) in EXPRESSIONS {
        match Exp3::parse(name, &exp3_json(rows), params) {
            Ok(e) => extras.expressions.push(e),
            Err(e) => extras.notes.push(e),
        }
    }
    let index = |id: &str| params.iter().position(|p| p.id == id);
    extras.eye_blink = ["ParamEyeLOpen", "ParamEyeROpen"]
        .iter()
        .filter_map(|id| index(id))
        .collect();
    extras.lip_sync = index("ParamMouthOpenY").into_iter().collect();
    extras.hit_areas = index("ParamAngleX")
        .map(|_| ("Head".to_string(), 3))
        .into_iter()
        .collect();
    extras
}

#[cfg(test)]
#[path = "vulpi_tests.rs"]
mod tests;
