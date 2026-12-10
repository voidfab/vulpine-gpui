//! The CC0 test model: the fox head ([`crate::puppet2d::fox`]) as a textured Live2D-shaped model, so the live2d
//! pipeline is tested on a model invented here (no Live2D sample, no artist's model, no moc3). Each mesh samples its
//! own solid cell of a generated page. Three meshes are added to exercise what the fox lacks: a white `blaze` across
//! the forehead clipped to the head (a mask), a blue `shade` band drawn only outside the head (an inverted mask), and a
//! faint blue `glint` on the muzzle (additive). One parameter, `look_x`, keys nothing and carries `angle_x` with it (a
//! [`Follow`], as a real model's head turn does).
//!
//! [`FoxModel::alive`] adds what a model's own files give, each written here (CC0, no Live2D sample): a physics3 chain
//! ([`PHYSICS3`]: the head's turn swings its tilt, which settles), an idle motion3 ([`IDLE3`]: the ear twitches through
//! a Bezier, a stepped, an inverse-stepped and a linear segment, looped), an exp3 ([`HAPPY3`]: multiply, add and
//! overwrite), a pose3 ([`POSE3`]: a star or a moon badge on the cheek, one at a time, switched by the parameter named
//! as its part), the blink and lip-sync groups and a `Head` hit area.

use crate::puppet2d::fox;
use crate::puppet2d::rig::{ArtMesh, Keyed, Rig};

use super::extras::{Exp3, Extras, Pose3};
use super::model::{BlendMode, Drawable, Follow, MeshPose, Model, Page, Param, Pose};

/// The page's edge, texels.
pub const PAGE: u32 = 64;
/// A mesh's cell's edge, texels.
const CELL: u32 = 16;

/// The added meshes' colours (straight RGBA).
pub const BLAZE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
pub const SHADE: [f32; 4] = [0.2, 0.3, 0.9, 1.0];
pub const GLINT: [f32; 4] = [0.0, 0.0, 0.15, 1.0];
/// The unbound parameter that carries `angle_x`.
pub const LOOK_X: &str = "look_x";
/// The badges' colours and their parts (each switched by the parameter of the same name).
pub const STAR: [f32; 4] = [1.0, 0.85, 0.1, 1.0];
pub const MOON: [f32; 4] = [0.6, 0.7, 1.0, 1.0];
pub const PART_STAR: &str = "PartStar";
pub const PART_MOON: &str = "PartMoon";

/// The fox's physics3 (CC0): `angle_x` drives a two-particle chain whose swing writes `angle_z`; a held turn tilts the
/// head and the tilt settles back as the particle hangs again.
pub const PHYSICS3: &str = r#"{"Version":3,"Meta":{"PhysicsSettingCount":1,"TotalInputCount":1,"TotalOutputCount":1,
"VertexCount":2,"Fps":60,"EffectiveForces":{"Gravity":{"X":0,"Y":-1},"Wind":{"X":0,"Y":0}},"PhysicsDictionary":[]},
"PhysicsSettings":[{"Id":"Sway","Input":[{"Source":{"Target":"Parameter","Id":"angle_x"},"Weight":100,"Type":"X",
"Reflect":false}],"Output":[{"Destination":{"Target":"Parameter","Id":"angle_z"},"VertexIndex":1,"Scale":30,
"Weight":100,"Type":"Angle","Reflect":false}],"Vertices":[{"Position":{"X":0,"Y":0},"Mobility":1,"Delay":1,
"Acceleration":1,"Radius":0},{"Position":{"X":0,"Y":10},"Mobility":0.9,"Delay":0.9,"Acceleration":1.5,"Radius":10}],
"Normalization":{"Position":{"Minimum":-10,"Default":0,"Maximum":10},"Angle":{"Minimum":-10,"Default":0,
"Maximum":10}}}]}"#;

/// The fox's idle motion3 (CC0), 3 s looped, on `ear`: a Bezier from 1 down to 0.4 by 0.75 s, a stepped segment holding
/// 0.4 until 1.5 s, an inverse-stepped one showing 0.6 until 2 s, a linear one back to 1 by 3 s.
pub const IDLE3: &str = r#"{"Version":3,"Meta":{"Duration":3,"Fps":30,"Loop":true,"AreBeziersRestricted":true,
"CurveCount":1,"TotalSegmentCount":4,"TotalPointCount":7,"UserDataCount":0,"TotalUserDataSize":0},
"Curves":[{"Target":"Parameter","Id":"ear","FadeInTime":0,"FadeOutTime":0,
"Segments":[0,1, 1,0.25,1,0.5,0.4,0.75,0.4, 2,1.5,1, 3,2,0.6, 0,3,1]}]}"#;

/// The fox's happy exp3 (CC0): the eye half shut (multiply), the mouth a little open (add), the ear down (overwrite).
pub const HAPPY3: &str = r#"{"Type":"Live2D Expression","FadeInTime":0.3,"FadeOutTime":0.3,"Parameters":[
{"Id":"eye_open","Value":0.5,"Blend":"Multiply"},{"Id":"mouth_open","Value":0.4,"Blend":"Add"},
{"Id":"ear","Value":0.3,"Blend":"Overwrite"}]}"#;

/// The fox's pose3 (CC0): the star badge or the moon badge, never both.
pub const POSE3: &str = r#"{"Type":"Live2D Pose","FadeInTime":0.5,"Groups":[[{"Id":"PartStar","Link":[]},
{"Id":"PartMoon","Link":[]}]]}"#;

/// A rectangle over `x` x `y` in the face warp's unit square, as two triangles.
fn band(name: &'static str, x: [f32; 2], y: [f32; 2], color: [f32; 4], order: i32) -> ArtMesh {
    ArtMesh {
        name,
        parent: Some(1),
        points: Keyed::fixed(vec![[x[0], y[0]], [x[1], y[0]], [x[1], y[1]], [x[0], y[1]]]),
        triangles: vec![[0, 1, 2], [0, 2, 3]],
        color,
        opacity: Keyed::fixed(1.0),
        order,
    }
}

/// The fox as a textured model.
#[derive(Debug)]
pub struct FoxModel {
    rig: Rig,
    params: Vec<Param>,
    meshes: Vec<Drawable>,
    pages: Vec<Page>,
    follows: Vec<Follow>,
    /// The parts, the part each mesh belongs to, and the extras until the scene takes them.
    parts: Vec<String>,
    mesh_part: Vec<Option<usize>>,
    extras: Option<Extras>,
}

/// The face warp's unit square from the head's units (fox.rs's FACE_X and FACE_Y).
fn face(x: f32, y: f32) -> [f32; 2] {
    [(x + 0.9) / 1.8, (y + 0.15) / 1.9]
}

impl FoxModel {
    pub fn new() -> FoxModel {
        FoxModel::build(false)
    }

    /// The fox with its own physics, idle motion, expression, pose, groups and hit area (the module's notes).
    pub fn alive() -> FoxModel {
        FoxModel::build(true)
    }

    fn build(alive: bool) -> FoxModel {
        let mut rig = fox::fox();
        let head = rig
            .meshes
            .iter()
            .position(|m| m.name == "head")
            .unwrap_or(0) as u32;
        let muzzle = rig
            .meshes
            .iter()
            .position(|m| m.name == "muzzle")
            .unwrap_or(0) as u32;
        let [x0, y0] = face(-0.9, 0.85);
        let [x1, y1] = face(0.9, 0.95);
        rig.meshes.push(band("blaze", [x0, x1], [y0, y1], BLAZE, 4));
        let [_, s0] = face(0.0, 0.3);
        let [_, s1] = face(0.0, 0.4);
        rig.meshes.push(band("shade", [x0, x1], [s0, s1], SHADE, 6));
        let [g0, t0] = face(-0.1, 0.3);
        let [g1, t1] = face(0.1, 0.4);
        rig.meshes.push(band("glint", [g0, g1], [t0, t1], GLINT, 6));
        let blaze = rig.meshes.len() - 3;
        if alive {
            let [b0, c0] = face(-0.65, 0.55);
            let [b1, c1] = face(-0.35, 0.75);
            rig.meshes.push(band("star", [b0, b1], [c0, c1], STAR, 7));
            rig.meshes.push(band("moon", [b0, b1], [c0, c1], MOON, 7));
        }
        let per_row = PAGE / CELL;
        let mut rgba = vec![0u8; (PAGE * PAGE * 4) as usize];
        let meshes: Vec<Drawable> = rig
            .meshes
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let (cx, cy) = (i as u32 % per_row, i as u32 / per_row);
                let straight = m.color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                for y in cy * CELL..(cy + 1) * CELL {
                    for x in cx * CELL..(cx + 1) * CELL {
                        let at = ((y * PAGE + x) * 4) as usize;
                        rgba[at..at + 4].copy_from_slice(&straight);
                    }
                }
                let uv = [
                    (cx * CELL + CELL / 2) as f32 / PAGE as f32,
                    (cy * CELL + CELL / 2) as f32 / PAGE as f32,
                ];
                let (blend, masks, inverted) = if i < blaze || i > blaze + 2 {
                    (BlendMode::Normal, Vec::new(), false)
                } else if i == blaze {
                    (BlendMode::Normal, vec![head], false)
                } else if i == blaze + 1 {
                    (BlendMode::Normal, vec![head], true)
                } else {
                    (BlendMode::Additive, vec![muzzle], false)
                };
                Drawable {
                    page: 0,
                    uvs: vec![uv; m.points.forms[0].len()],
                    triangles: m.triangles.iter().flatten().copied().collect(),
                    blend,
                    masks,
                    inverted,
                    double_sided: true,
                }
            })
            .collect();
        let mut params: Vec<Param> = rig
            .params
            .iter()
            .map(|p| Param {
                id: p.id.to_string(),
                min: p.min,
                max: p.max,
                default: p.default,
                bound: true,
            })
            .collect();
        params.push(Param {
            id: LOOK_X.into(),
            min: -1.0,
            max: 1.0,
            default: 0.0,
            bound: false,
        });
        let follows = vec![Follow {
            from: params.len() - 1,
            to: fox::ANGLE_X,
        }];
        let (parts, mesh_part) = if alive {
            for (id, default) in [(PART_STAR, 1.0), (PART_MOON, 0.0)] {
                params.push(Param {
                    id: id.into(),
                    min: 0.0,
                    max: 1.0,
                    default,
                    bound: false,
                });
            }
            let mut mesh_part = vec![None; meshes.len()];
            mesh_part[blaze + 3] = Some(0);
            mesh_part[blaze + 4] = Some(1);
            (vec![PART_STAR.into(), PART_MOON.into()], mesh_part)
        } else {
            (Vec::new(), vec![None; meshes.len()])
        };
        let extras = alive.then(|| alive_extras(&params, &parts, head as usize));
        FoxModel {
            rig,
            params,
            meshes,
            pages: vec![Page::from_straight(PAGE, PAGE, rgba)],
            follows,
            parts,
            mesh_part,
            extras,
        }
    }
}

/// The alive fox's extras, read from the CC0 files above.
fn alive_extras(params: &[Param], parts: &[String], head: usize) -> Extras {
    let mut extras = Extras::default();
    extras.load_physics(PHYSICS3.as_bytes(), params);
    extras.load_idle(IDLE3.as_bytes());
    let json = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap_or_default();
    match Exp3::parse("Fox_Happy", &json(HAPPY3), params) {
        Ok(e) => extras.expressions.push(e),
        Err(e) => extras.notes.push(e),
    }
    match Pose3::parse(&json(POSE3), parts, params) {
        Ok(p) => extras.pose = Some(p),
        Err(e) => extras.notes.push(e),
    }
    let index = |id: &str| params.iter().position(|p| p.id == id);
    extras.eye_blink = index("eye_open").into_iter().collect();
    extras.lip_sync = index("mouth_open").into_iter().collect();
    extras.hit_areas = vec![("Head".into(), head)];
    extras
}

impl Default for FoxModel {
    fn default() -> Self {
        FoxModel::new()
    }
}

impl Model for FoxModel {
    fn params(&self) -> &[Param] {
        &self.params
    }

    fn meshes(&self) -> &[Drawable] {
        &self.meshes
    }

    fn pages(&self) -> &[Page] {
        &self.pages
    }

    fn follows(&self) -> &[Follow] {
        &self.follows
    }

    fn parts(&self) -> &[String] {
        &self.parts
    }

    fn part_defaults(&self) -> Vec<f32> {
        // the star shows at rest, the moon not
        (0..self.parts.len())
            .map(|i| if i == 0 { 1.0 } else { 0.0 })
            .collect()
    }

    fn extras(&mut self) -> Extras {
        self.extras.take().unwrap_or_default()
    }

    fn pose(&mut self, values: &[f32]) -> Result<Pose, String> {
        let rest = self.part_defaults();
        self.pose_with_parts(values, &rest)
    }

    fn pose_with_parts(&mut self, values: &[f32], parts: &[f32]) -> Result<Pose, String> {
        let posed = self.rig.pose(values);
        let mut order: Vec<usize> = (0..posed.len()).collect();
        order.sort_by_key(|&i| (self.rig.meshes[i].order, i));
        let mut ranks = vec![0i32; posed.len()];
        for (rank, &i) in order.iter().enumerate() {
            ranks[i] = rank as i32;
        }
        let meshes = posed
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                let part = self.mesh_part.get(i).copied().flatten();
                let share = part.map_or(1.0, |p| parts.get(p).copied().unwrap_or(1.0));
                Some(MeshPose {
                    points: m.points,
                    opacity: m.opacity * share,
                    multiply: [1.0; 3],
                    screen: [0.0; 3],
                })
            })
            .collect();
        Ok(Pose { meshes, ranks })
    }
}
