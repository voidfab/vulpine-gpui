//! The stage: one three-rs renderer, a scene and a camera for each part, one scene pass that is pointed at the
//! cue's part, a bloom, and one composite as the pipeline's output. Everything it draws is a function of the cue.

use std::cell::RefCell;
use std::rc::Rc;

use three_rs::geometries::{icosahedron_geometry, octahedron_geometry};
use three_rs::materials::{Blending, Side};
use three_rs::math::ColorSpace;
use three_rs::nodes::display::{bloom, BloomNode};
use three_rs::nodes::node::{NodeRef, SettableValue, Type};
use three_rs::nodes::tsl::{
    call_wgsl, camera_position, float, position_geometry, position_world, screen_coordinate,
    screen_uv, texture, uniform_settable, vec3, vec4_join, wgsl_fn,
};
use three_rs::{
    pass, plane_geometry, Color, InstancedMesh, Matrix4, Mesh, MeshBasicNodeMaterial, MinFilter,
    ObjectRef, PassNode, PerspectiveCamera, RenderPipeline, Renderer, RendererParameters, Scene,
    SceneRef, Texture, TextureFilter, Vector3,
};
use vulpine_gpui_surface::surface3d::{wgpu, Gpu};

use super::font;
use super::fox::{self, Tone};
use super::timeline::{Cue, Part, SPANS};

const COMMON: &str = include_str!("shaders/common.wgsl");
const BOOT: &str = include_str!("shaders/boot.wgsl");
const TUNNEL: &str = include_str!("shaders/tunnel.wgsl");
const ROTOZOOM: &str = include_str!("shaders/rotozoom.wgsl");
const TWISTER: &str = include_str!("shaders/twister.wgsl");
const FOXFIRE: &str = include_str!("shaders/foxfire.wgsl");
const METABALLS: &str = include_str!("shaders/metaballs.wgsl");
const GREETS: &str = include_str!("shaders/greets.wgsl");
const END: &str = include_str!("shaders/end.wgsl");
const BACKDROP: &str = include_str!("shaders/backdrop.wgsl");
const GLENZ: &str = include_str!("shaders/glenz.wgsl");
const COMPOSITE: &str = include_str!("shaders/composite.wgsl");

const SIGNAL_COLUMNS: usize = 55;
const SIGNAL_ROWS: usize = 40;
const SIGNAL_DOTS: usize = SIGNAL_COLUMNS * SIGNAL_ROWS;
const FOX_DOTS: usize = 1800;
const SATELLITES: usize = 6;
const TAU: f64 = std::f64::consts::TAU;

const BLUE: [f64; 3] = [0.10, 0.42, 1.0];
const CYAN: [f64; 3] = [0.30, 0.85, 1.0];
const FOX: [f64; 3] = [1.0, 0.42, 0.08];
const CREAM: [f64; 3] = [1.0, 0.93, 0.82];

/// The uniforms every part reads.
struct Shared {
    /// t, the part's local time, its progress, the bar's phase.
    tm: NodeRef,
    /// kick, snare, the beat's phase, the aspect.
    bt: NodeRef,
    atlas: Texture,
    common: String,
}

impl Shared {
    fn source(&self, part: &str) -> String {
        format!("{part}{}", self.common)
    }

    /// A part drawn by one fragment function over the whole target.
    fn screen(&self, part: &str, text: bool, extra: Vec<(&str, NodeRef)>) -> ObjectRef {
        let def = wgsl_fn(&self.source(part), vec![]);
        let mut args = vec![
            ("uv", screen_uv()),
            ("tm", self.tm.clone()),
            ("bt", self.bt.clone()),
        ];
        if text {
            args.push(("tex", texture(&self.atlas)));
        }
        args.extend(extra);
        let mut material = MeshBasicNodeMaterial::new();
        material.fragment_node = Some(call_wgsl(&def, args));
        material.vertex_node = Some(vec4_join(vec![
            position_geometry().xy(),
            float(0.0),
            float(1.0),
        ]));
        material.depth_test = false;
        material.depth_write = false;
        let mesh = Mesh::new(Rc::new(plane_geometry(2.0, 2.0, 1, 1)), material);
        {
            let mut node = mesh.borrow_mut();
            node.frustum_culled = false;
            node.render_order = -10.0;
        }
        mesh
    }

    fn glenz(&self, geometry: three_rs::BufferGeometry, tint: [f64; 3]) -> ObjectRef {
        let def = wgsl_fn(&self.source(GLENZ), vec![]);
        let mut material = MeshBasicNodeMaterial::new();
        material.fragment_node = Some(call_wgsl(
            &def,
            vec![
                ("world", position_world()),
                ("eye", camera_position()),
                ("tint", vec3(tint[0], tint[1], tint[2])),
                ("bt", self.bt.clone()),
            ],
        ));
        material.transparent = true;
        material.blending = Blending::Additive;
        material.depth_write = false;
        material.depth_test = false;
        material.side = Side::Double;
        Mesh::new(Rc::new(geometry), material)
    }
}

fn dots(count: usize) -> ObjectRef {
    let mut material = MeshBasicNodeMaterial::new();
    material.color = Color::new(1.0, 1.0, 1.0);
    let mesh = InstancedMesh::new(Rc::new(icosahedron_geometry(1.0, 0)), material, count);
    mesh.borrow_mut().frustum_culled = false;
    mesh
}

struct Set {
    scene: SceneRef,
    camera: Rc<RefCell<PerspectiveCamera>>,
}

fn set(objects: &[&ObjectRef], eye: [f64; 3]) -> Set {
    let scene = Scene::new();
    for object in objects {
        scene.add(object);
    }
    let mut camera = PerspectiveCamera::new(50.0, 16.0 / 9.0, 0.1, 100.0);
    camera
        .node
        .borrow_mut()
        .position
        .set(eye[0], eye[1], eye[2]);
    camera.look_at(&Vector3::new(0.0, 0.0, 0.0));
    scene.add(&camera.node);
    Set {
        scene: Rc::new(RefCell::new(scene)),
        camera: Rc::new(RefCell::new(camera)),
    }
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn place(mesh: &ObjectRef, index: usize, at: [f64; 3], size: f64) {
    let mut matrix = Matrix4::identity();
    matrix.elements[0] = size;
    matrix.elements[5] = size;
    matrix.elements[10] = size;
    matrix.elements[12] = at[0];
    matrix.elements[13] = at[1];
    matrix.elements[14] = at[2];
    mesh.borrow_mut().set_matrix_at(index, &matrix);
}

/// A 0..1 number for a dot, the same every run.
fn scatter(index: usize, salt: u32) -> f64 {
    let mut n = (index as u32).wrapping_mul(374_761_393) ^ salt.wrapping_mul(668_265_263);
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    n ^= n >> 16;
    f64::from(n & 0x00ff_ffff) / 16_777_216.0
}

pub struct Stage {
    renderer: Renderer,
    pipeline: RenderPipeline,
    pass: PassNode,
    _bloom: BloomNode,
    sets: Vec<Set>,
    tm: SettableValue,
    bt: SettableValue,
    fx: SettableValue,
    shift: SettableValue,
    shown: Option<usize>,
    size: (u32, u32),
    signal: ObjectRef,
    glenz: [ObjectRef; 2],
    satellites: Vec<ObjectRef>,
    fox_dots: ObjectRef,
    fox_points: Vec<([f32; 2], Tone)>,
}

impl Stage {
    pub fn new(gpu: &Gpu) -> Stage {
        let mut parameters = RendererParameters::default();
        parameters.antialias = false;
        let mut renderer = Renderer::with_device(
            parameters,
            gpu.adapter.clone(),
            gpu.device.clone(),
            gpu.queue.clone(),
        );
        renderer.set_pixel_ratio(1.0);
        // The parts write display values; no second encode.
        renderer.set_output_color_space(ColorSpace::LinearSrgb);
        renderer.set_clear_color(Color::new(0.0, 0.0, 0.0), 1.0);

        let baked = font::atlas(&font::LINES);
        let atlas = Texture::data_r8(baked.width, baked.height, &baked.pixels);
        atlas.set_mag_filter(TextureFilter::Nearest);
        atlas.set_min_filter(MinFilter::Nearest);
        atlas.set_generate_mipmaps(false);
        let (tm_node, tm) = uniform_settable(Type::Vec4, vec![0.0; 4]);
        let (bt_node, bt) = uniform_settable(Type::Vec4, vec![0.0, 0.0, 0.0, 16.0 / 9.0]);
        let shared = Shared {
            tm: tm_node,
            bt: bt_node,
            atlas,
            common: COMMON.replace(
                "__GREET_CHARS__",
                &format!("{}.0", font::LINES[font::GREETS_LINE].chars().count()),
            ),
        };

        let signal = dots(SIGNAL_DOTS);
        for index in 0..SIGNAL_DOTS {
            let row = index / SIGNAL_COLUMNS;
            let tint = if index % 9 == 0 {
                FOX
            } else if index % 31 == 0 {
                CREAM
            } else {
                mix3(BLUE, CYAN, row as f64 / SIGNAL_ROWS as f64)
            };
            signal
                .borrow_mut()
                .set_color_at(index, &Color::new(tint[0], tint[1], tint[2]));
            place(&signal, index, [0.0; 3], 0.0);
        }
        let glenz = [
            shared.glenz(icosahedron_geometry(1.2, 0), BLUE),
            shared.glenz(octahedron_geometry(0.72, 0), FOX),
        ];
        let satellites: Vec<ObjectRef> = (0..SATELLITES)
            .map(|i| {
                shared.glenz(
                    octahedron_geometry(0.24, 0),
                    if i % 2 == 0 { CYAN } else { CREAM },
                )
            })
            .collect();
        let fox_dots = dots(FOX_DOTS);
        for index in 0..FOX_DOTS {
            fox_dots
                .borrow_mut()
                .set_color_at(index, &Color::new(BLUE[0], BLUE[1], BLUE[2]));
            place(&fox_dots, index, [0.0; 3], 0.0);
        }

        let sets: Vec<Set> = SPANS
            .iter()
            .map(|span| match span.part {
                Part::Boot => set(&[&shared.screen(BOOT, true, vec![])], [0.0, 0.0, 5.0]),
                Part::Signal => set(
                    &[
                        &shared.screen(BACKDROP, false, vec![("kind", float(0.0))]),
                        &signal,
                    ],
                    [0.0, 0.9, 5.4],
                ),
                Part::Tunnel => set(&[&shared.screen(TUNNEL, false, vec![])], [0.0, 0.0, 5.0]),
                Part::Glenz => {
                    let mut objects =
                        vec![shared.screen(BACKDROP, false, vec![("kind", float(1.0))])];
                    objects.extend(glenz.iter().cloned());
                    objects.extend(satellites.iter().cloned());
                    set(&objects.iter().collect::<Vec<_>>(), [0.0, 0.25, 5.0])
                }
                Part::Rotozoom => set(&[&shared.screen(ROTOZOOM, false, vec![])], [0.0, 0.0, 5.0]),
                Part::Twister => set(&[&shared.screen(TWISTER, false, vec![])], [0.0, 0.0, 5.0]),
                Part::Foxfire => set(&[&shared.screen(FOXFIRE, false, vec![])], [0.0, 0.0, 5.0]),
                Part::Metaballs => {
                    set(&[&shared.screen(METABALLS, false, vec![])], [0.0, 0.0, 5.0])
                }
                Part::Constellation => set(
                    &[
                        &shared.screen(BACKDROP, false, vec![("kind", float(2.0))]),
                        &fox_dots,
                    ],
                    [0.0, 0.0, 5.0],
                ),
                Part::Greets => set(&[&shared.screen(GREETS, true, vec![])], [0.0, 0.0, 5.0]),
                Part::End => set(&[&shared.screen(END, true, vec![])], [0.0, 0.0, 5.0]),
            })
            .collect();

        let scene_pass = pass(sets[0].scene.clone(), sets[0].camera.clone());
        let glow = bloom(scene_pass.texture_node("output"));
        glow.strength.set(vec![0.85]);
        glow.radius.set(vec![0.6]);
        glow.threshold.set(vec![0.5]);
        let (shift_node, shift) = uniform_settable(Type::Vec2, vec![0.0, 0.0]);
        let (fx_node, fx) = uniform_settable(Type::Vec4, vec![0.0, 1.0, 1.0, 1.0]);
        let composite = wgsl_fn(COMPOSITE, vec![]);
        let mut pipeline = RenderPipeline::new();
        pipeline.output_color_transform = false;
        pipeline.output_node = Some(call_wgsl(
            &composite,
            vec![
                ("uv", screen_uv()),
                ("px", screen_coordinate()),
                (
                    "red",
                    scene_pass.sample(screen_uv().add(shift_node.clone())),
                ),
                ("green", scene_pass.sample(screen_uv())),
                ("blue", scene_pass.sample(screen_uv().sub(shift_node))),
                ("glow", glow.node()),
                ("fx", fx_node),
            ],
        ));

        Stage {
            renderer,
            pipeline,
            pass: scene_pass,
            _bloom: glow,
            sets,
            tm,
            bt,
            fx,
            shift,
            shown: None,
            size: (0, 0),
            signal,
            glenz,
            satellites,
            fox_dots,
            fox_points: fox::points(FOX_DOTS),
        }
    }

    /// Draws the cue's frame into three-rs's canvas at `size`.
    pub fn render(&mut self, cue: &Cue, size: (u32, u32)) {
        let size = (size.0.max(1), size.1.max(1));
        let aspect = f64::from(size.0) / f64::from(size.1);
        if self.size != size {
            self.size = size;
            self.renderer.set_size(f64::from(size.0), f64::from(size.1));
            for set in &self.sets {
                let mut camera = set.camera.borrow_mut();
                camera.aspect = aspect;
                camera.update_projection_matrix();
            }
        }
        self.tm
            .set(vec![cue.t, cue.local, cue.progress, cue.beat.bar_phase]);
        self.bt
            .set(vec![cue.kick, cue.snare, cue.beat.phase, aspect]);
        self.fx.set(vec![cue.flash, cue.fade, 1.0, 1.0]);
        self.shift
            .set(vec![0.0012 + 0.005 * cue.snare + 0.012 * cue.flash, 0.0]);
        match cue.part {
            Part::Signal => self.signal(cue),
            Part::Glenz => self.glenz(cue),
            Part::Constellation => self.constellation(cue),
            _ => {}
        }
        if self.shown != Some(cue.index) {
            self.shown = Some(cue.index);
            let set = &self.sets[cue.index];
            self.pass.set_scene(set.scene.clone(), set.camera.clone());
        }
        self.pipeline.render(&mut self.renderer);
    }

    /// Copies the canvas into the host's target; false when three-rs has none.
    pub fn present(&mut self, target: &wgpu::TextureView, format: wgpu::TextureFormat) -> bool {
        self.renderer.present(target, format)
    }

    /// The canvas read back as RGBA8, for a test.
    pub fn pixels(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        self.renderer.read_canvas_pixels().ok()
    }

    /// The dots: a sphere that ripples, then a torus, then a waving plane.
    fn signal(&mut self, cue: &Cue) {
        let (t, kick) = (cue.local, cue.kick);
        let to_torus = smooth(0.30, 0.42, cue.progress);
        let to_plane = smooth(0.66, 0.78, cue.progress);
        let arrive = smooth(0.0, 1.9, cue.local);
        let leave = 1.0 - smooth(0.965, 1.0, cue.progress);
        let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
        let size = (0.021 + 0.012 * kick) * leave;
        for index in 0..SIGNAL_DOTS {
            let (column, row) = (index % SIGNAL_COLUMNS, index / SIGNAL_COLUMNS);
            let y = 1.0 - 2.0 * (index as f64 + 0.5) / SIGNAL_DOTS as f64;
            let ring = (1.0 - y * y).sqrt();
            let theta = golden * index as f64;
            let radius = 1.55 + 0.16 * (7.0 * y - t * 4.0).sin() + 0.22 * kick;
            let sphere = [
                ring * theta.cos() * radius,
                y * radius,
                ring * theta.sin() * radius,
            ];
            let a = TAU * column as f64 / SIGNAL_COLUMNS as f64 + t * 0.6;
            let b = TAU * row as f64 / SIGNAL_ROWS as f64 + t * 0.3;
            let minor = 0.55 + 0.13 * (3.0 * b + t * 3.0).sin() + 0.12 * kick;
            let major = 1.5 + minor * a.cos();
            let torus = [major * b.cos(), minor * a.sin(), major * b.sin()];
            let gx = column as f64 / (SIGNAL_COLUMNS - 1) as f64 * 2.0 - 1.0;
            let gz = row as f64 / (SIGNAL_ROWS - 1) as f64 * 2.0 - 1.0;
            let bump = 0.5 * kick * (-(gx * gx + gz * gz) * 3.0).exp();
            let plane = [
                gx * 2.7,
                0.4 * (gx * 5.0 + t * 3.0).sin() * (gz * 4.0 + t * 2.2).cos() + bump - 0.2,
                gz * 2.1,
            ];
            let mut at = mix3(mix3(sphere, torus, to_torus), plane, to_plane);
            let far = 1.0 + (1.0 - arrive) * 5.0 * scatter(index, 1);
            for axis in &mut at {
                *axis *= far * leave;
            }
            place(&self.signal, index, at, size * arrive);
        }
        let mut node = self.signal.borrow_mut();
        node.set_rotation(0.35 * (t * 0.3).sin() + 0.25, t * 0.5, 0.0);
    }

    /// The glenz pair bounces on the beat, squashed where it lands; six small ones orbit it.
    fn glenz(&mut self, cue: &Cue) {
        let t = cue.local;
        let phase = cue.beat.phase;
        let height = 4.0 * phase * (1.0 - phase);
        let landed = (-phase * 8.0).exp();
        let y = -0.75 + 1.0 * height;
        let arrive = smooth(0.0, 1.2, cue.local);
        let (wide, tall) = (
            (1.0 + 0.16 * landed) * arrive,
            (1.0 - 0.26 * landed) * arrive,
        );
        {
            let mut outer = self.glenz[0].borrow_mut();
            outer.position.set(0.0, y, 0.0);
            outer.scale.set(wide, tall, wide);
            outer.set_rotation(t * 0.7, t * 0.9, t * 0.4);
        }
        {
            let mut inner = self.glenz[1].borrow_mut();
            inner.position.set(0.0, y, 0.0);
            inner.scale.set(wide, tall, wide);
            inner.set_rotation(-t * 1.1, t * 0.6, 0.3);
        }
        let out = smooth(0.2, 0.45, cue.progress);
        for (index, satellite) in self.satellites.iter().enumerate() {
            let angle = TAU * index as f64 / SATELLITES as f64 + t * 0.8;
            let mut node = satellite.borrow_mut();
            node.position.set(
                angle.cos() * 2.5,
                0.5 * (t * 1.7 + index as f64).sin(),
                angle.sin() * 2.5,
            );
            let size = out * (1.0 + 0.5 * cue.kick);
            node.scale.set(size, size, size);
            node.set_rotation(t * 1.3 + index as f64, t * 1.9, 0.0);
        }
    }

    /// A storm of dots that settles into the fox.
    fn constellation(&mut self, cue: &Cue) {
        let t = cue.local;
        let formed = smooth(0.35, 0.72, cue.progress);
        for (index, (q, tone)) in self.fox_points.iter().enumerate() {
            let (h1, h2, h3) = (scatter(index, 3), scatter(index, 5), scatter(index, 7));
            let reach = 0.6 + 2.6 * h1;
            let angle = TAU * h2 + t * (0.9 / reach + 0.2);
            let storm = [
                reach * angle.cos(),
                (h3 * 2.0 - 1.0) * 1.6 + 0.3 * (t * 1.3 + h1 * 20.0).sin(),
                reach * angle.sin(),
            ];
            let home = [
                f64::from(q[0]) * 2.0,
                f64::from(q[1]) * 2.0 - 0.15,
                (h3 - 0.5) * 0.14,
            ];
            let settle = smooth(0.28 + 0.22 * h1, 0.50 + 0.22 * h1, cue.progress);
            let at = mix3(storm, home, settle);
            let size = 0.017 + 0.008 * h2 + 0.012 * cue.kick * settle;
            place(&self.fox_dots, index, at, size);
            let lit = match tone {
                Tone::Fur => FOX,
                Tone::InnerEar => [0.45, 0.16, 0.04],
                Tone::Muzzle => CREAM,
            };
            let tint = mix3(mix3(BLUE, CYAN, h2), lit, settle);
            self.fox_dots
                .borrow_mut()
                .set_color_at(index, &Color::new(tint[0], tint[1], tint[2]));
        }
        let mut node = self.fox_dots.borrow_mut();
        node.set_rotation(
            0.0,
            0.45 * (t * 0.8).sin() * formed + t * 0.25 * (1.0 - formed),
            0.0,
        );
    }
}
