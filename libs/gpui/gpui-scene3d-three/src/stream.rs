//! The expression-stream scenes, each built on the view's producer thread (`Surface3d::open_on_producer`): three-rs's
//! scene graph is `Rc<RefCell<Object3D>>`, so it is made and drawn there and never crosses a thread.
//!
//! * `Morph`: three.js's `webgpu_morphtargets` (three-rs's own port, rebuilt on the host's device through
//!   `Renderer::with_device`): a box with two morph targets (a sphere and a twist) whose influences the expression
//!   stream writes.
//! * `Robot`: three.js's RobotExpressive.glb (CC0, read by path, never in git) through three-rs's glTF loader:
//!   skins, its three face morphs (Angry, Surprised, Sad) written by the stream, its Idle clip on the animation mixer
//!   while the stream runs, every material turned into a toon material with a three-step ramp and drawn through the
//!   toon outline pass.
//! * `Plain` (and the whole build without the `three` feature): a clear in the stream's colour, the control.
//!
//! The rule for rest: a scene answers `Wake::Frame` while the stream runs or its eased values have not reached their
//! targets, and `Wake::Idle` once they have and the stream has stopped, so the view presents 0 frames at rest.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use vulpine_gpui_surface::surface3d::{wgpu, Frame, Scene3d, Wake};

/// One pick of the expression stream: up to three weights in 0..1 (morph: sphere, twist, -; robot: angry, surprised,
/// sad), and whether the stream is still running.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pick {
    pub weights: [f64; 3],
    pub running: bool,
}

/// The counters the control line reads (any thread).
#[derive(Debug, Default)]
pub struct Counters {
    /// Frames the scene drew.
    pub draws: AtomicU64,
    /// CPU time inside the scene's draw (three-rs's render, the outline pass and the present blit encoded and
    /// submitted), ns, summed.
    pub draw_ns: AtomicU64,
    /// The longest draw, ns (the first one compiles every pipeline).
    pub max_draw_ns: AtomicU64,
    /// The first draw, ns.
    pub first_draw_ns: AtomicU64,
    /// The scene's build on the producer thread, ns.
    pub build_ns: AtomicU64,
    /// Stream picks the scene took.
    pub picks: AtomicU64,
    /// Validation errors the scene's draws raised (an error scope around each).
    pub errors: AtomicU64,
    /// The first error's text and the build's notes (what loaded, what broke).
    pub notes: Mutex<Vec<String>>,
    /// Robot-only opt-in clip exercise; other scenes ignore it.
    pub animation: crate::animation::Control,
    pub clips: Mutex<Vec<(String, f64)>>,
    pub current_clip: Mutex<String>,
    pub cycling: std::sync::atomic::AtomicBool,
    pub clip_switches: AtomicU64,
}

impl Counters {
    pub fn note(&self, text: impl Into<String>) {
        if let Ok(mut n) = self.notes.lock()
            && n.len() < 32
        {
            n.push(text.into());
        }
    }

    pub(crate) fn drew(&self, ns: u64) {
        if self.draws.fetch_add(1, Relaxed) == 0 {
            self.first_draw_ns.store(ns, Relaxed);
        }
        self.draw_ns.fetch_add(ns, Relaxed);
        self.max_draw_ns.fetch_max(ns, Relaxed);
    }
}

/// Which scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Morph,
    Robot,
    Plain,
}

impl Kind {
    pub fn parse(word: &str) -> Option<Kind> {
        match word {
            "morph" => Some(Kind::Morph),
            "robot" => Some(Kind::Robot),
            "plain" => Some(Kind::Plain),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Kind::Morph => "morph",
            Kind::Robot => "robot",
            Kind::Plain => "plain",
        }
    }
}

/// Eased weights toward the stream's latest pick (a time constant of 80 ms, framerate-independent).
#[derive(Debug, Default)]
pub struct Ease {
    pub now: [f64; 3],
    pub target: [f64; 3],
    pub running: bool,
    last: Option<Instant>,
}

/// Within this of its target a weight is at rest (and snapped to it).
const REST: f64 = 1e-3;
const TAU_S: f64 = 0.08;

impl Ease {
    /// Takes every pick waiting on the stream; true when one came.
    pub fn take(&mut self, rx: &Receiver<Pick>, counters: &Counters) -> bool {
        let mut any = false;
        while let Ok(pick) = rx.try_recv() {
            self.target = pick.weights;
            self.running = pick.running;
            counters.picks.fetch_add(1, Relaxed);
            any = true;
        }
        any
    }

    /// Steps toward the target; true while anything still moves.
    pub fn step(&mut self, at: Instant) -> bool {
        let dt = self
            .last
            .map(|l| at.duration_since(l).as_secs_f64().min(0.1))
            .unwrap_or(0.0);
        self.last = Some(at);
        let k = 1.0 - (-dt / TAU_S).exp();
        let mut moving = false;
        for (now, target) in self.now.iter_mut().zip(self.target) {
            if (target - *now).abs() <= REST {
                *now = target;
            } else {
                *now += (target - *now) * k;
                moving = true;
            }
        }
        moving
    }

    /// Rest: the stream stopped and every weight reached its target. The clock restarts on the next pick.
    pub fn wake(&mut self, moving: bool) -> Wake {
        if moving || self.running {
            Wake::Frame
        } else {
            self.last = None;
            Wake::Idle
        }
    }
}

/// A clear in the stream's colour: the control scene (and the build without three-rs).
pub struct Plain {
    rx: Receiver<Pick>,
    ease: Ease,
    counters: Arc<Counters>,
}

impl Plain {
    pub fn new(rx: Receiver<Pick>, counters: Arc<Counters>) -> Plain {
        counters.note("plain: a clear in the stream's colour, no three-rs");
        Plain {
            rx,
            ease: Ease::default(),
            counters,
        }
    }
}

impl Scene3d for Plain {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        let start = Instant::now();
        self.ease.take(&self.rx, &self.counters);
        let moving = self.ease.step(start);
        let w = self.ease.now;
        let _ = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("plain"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.1 + 0.4 * w[0],
                            g: 0.1 + 0.4 * w[1],
                            b: 0.3 + 0.4 * w[2],
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        self.counters.drew(start.elapsed().as_nanos() as u64);
        self.ease.wake(moving)
    }
}

#[cfg(feature = "three")]
pub use three::{Morph, Robot};

#[cfg(feature = "three")]
mod three {
    use std::path::Path;
    use std::rc::Rc;
    use std::sync::atomic::Ordering::Relaxed;
    use std::sync::mpsc::Receiver;
    use std::sync::Arc;
    use std::time::Instant;

    use three_rs::animation::{ActionHandle, AnimationMixer};
    use three_rs::core::BufferAttribute;
    use three_rs::loaders::GltfLoader;
    use three_rs::nodes::display::{toon_outline_pass, ToonOutlinePassNode};
    use three_rs::textures::Texture;
    use three_rs::{
        box_geometry, AmbientLight, Color, DirectionalLight, HemisphereLight, MaterialKind, Mesh,
        MeshPhongNodeMaterial, ObjectRef, PerspectiveCamera, PointLight, RenderPipeline, Renderer,
        RendererParameters, Scene, Vector3,
    };
    use vulpine_gpui_surface::surface3d::{wgpu, Frame, Gpu, Scene3d, Wake};

    use super::{Counters, Ease, Pick};
    use crate::animation;

    /// three-rs's renderer on the view's device: the host adopts it (`Renderer::with_device`), so every pipeline,
    /// buffer and texture it makes lives on GPUI's MTLDevice.
    fn renderer(gpu: &Gpu) -> Renderer {
        // non-exhaustive: set on the default
        let mut parameters = RendererParameters::default();
        parameters.antialias = true;
        let mut r = Renderer::with_device(
            parameters,
            gpu.adapter.clone(),
            gpu.device.clone(),
            gpu.queue.clone(),
        );
        r.set_pixel_ratio(1.0);
        r
    }

    /// The drawn size: the renderer and the camera follow the drawable.
    struct Sized {
        size: (u32, u32),
    }

    impl Sized {
        fn follow(
            &mut self,
            frame: &Frame<'_>,
            renderer: &mut Renderer,
            camera: &mut PerspectiveCamera,
        ) {
            if self.size != frame.size {
                self.size = frame.size;
                let (w, h) = (f64::from(frame.size.0), f64::from(frame.size.1));
                camera.aspect = w / h.max(1.0);
                camera.update_projection_matrix();
                renderer.set_size(w, h);
            }
        }
    }

    /// One draw under the device's submit lock (three-rs submits its own encoders) and a validation error scope,
    /// then the present blit into the drawable: three-rs's canvas holds sRGB bytes in Rgba8Unorm, and surface3d's
    /// Bgra8Unorm stores bytes as written, so no second encode.
    fn submit(
        frame: &Frame<'_>,
        renderer: &mut Renderer,
        counters: &Counters,
        draw: impl FnOnce(&mut Renderer),
    ) {
        let _quiet = frame.gpu.submitting();
        let scope = frame
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        draw(renderer);
        if !renderer.present(frame.target, frame.format) {
            counters.note("present: no canvas yet");
        }
        if let Some(e) = pollster::block_on(scope.pop())
            && counters.errors.fetch_add(1, Relaxed) < 3
        {
            counters.note(format!("validation: {e}"));
        }
    }

    /// The page's box (red flat-shaded Phong over the two morph targets), turned by `rotation.set( 0.5, 0.6, 0 )` so
    /// its faces catch the light. A direct write to `rotation`: three-rs runs three's `Euler.onChange` at the next
    /// `updateMatrix()`.
    fn morph_mesh() -> ObjectRef {
        let mut material = MeshPhongNodeMaterial::phong(Color::from_hex(0xff0000));
        material.flat_shading = true;
        let mesh = Mesh::new(Rc::new(morph_geometry()), material);
        mesh.borrow_mut().rotation.set(0.5, 0.6, 0.0);
        mesh
    }

    /// three.js's `webgpu_morphtargets`: `createGeometry()` as three-rs's port writes it.
    fn morph_geometry() -> three_rs::BufferGeometry {
        let mut geometry = box_geometry(2.0, 2.0, 2.0, 32, 32, 32);
        let position = geometry
            .get_attribute("position")
            .expect("a box has positions")
            .clone();
        let mut sphere = Vec::new();
        let mut twist = Vec::new();
        let direction = Vector3::new(1.0, 0.0, 0.0);
        let mut vertex = Vector3::ZERO;
        for i in 0..position.count() {
            let (x, y, z) = (position.get_x(i), position.get_y(i), position.get_z(i));
            sphere.push(
                (x * (1.0 - (y * y / 2.0) - (z * z / 2.0) + (y * y * z * z / 3.0)).sqrt()) as f32,
            );
            sphere.push(
                (y * (1.0 - (z * z / 2.0) - (x * x / 2.0) + (z * z * x * x / 3.0)).sqrt()) as f32,
            );
            sphere.push(
                (z * (1.0 - (x * x / 2.0) - (y * y / 2.0) + (x * x * y * y / 3.0)).sqrt()) as f32,
            );
            vertex.set(x * 2.0, y, z);
            vertex.apply_axis_angle(&direction, std::f64::consts::PI * x / 2.0);
            twist.extend([vertex.x as f32, vertex.y as f32, vertex.z as f32]);
        }
        geometry.set_morph_attribute(
            "position",
            vec![
                BufferAttribute::new(sphere, 3),
                BufferAttribute::new(twist, 3),
            ],
        );
        geometry
    }

    pub struct Morph {
        renderer: Renderer,
        scene: Scene,
        camera: PerspectiveCamera,
        mesh: ObjectRef,
        sized: Sized,
        rx: Receiver<Pick>,
        ease: Ease,
        counters: Arc<Counters>,
    }

    impl Morph {
        /// `init()` of the page, on the view's device (producer thread).
        pub fn new(gpu: &Gpu, rx: Receiver<Pick>, counters: Arc<Counters>) -> Morph {
            let start = Instant::now();
            let mut scene = Scene::new();
            scene.set_background(Color::from_hex(0x8FBCD4));
            let camera = PerspectiveCamera::new(45.0, 800.0 / 500.0, 1.0, 20.0);
            camera.node.borrow_mut().position.z = 10.0;
            scene.add(&camera.node);
            scene.add(&AmbientLight::new(Color::from_hex(0x8FBCD4), 1.5));
            camera
                .node
                .add(&PointLight::new(Color::from_hex(0xffffff), 200.0, 0.0));
            let mesh = morph_mesh();
            scene.add(&mesh);
            let renderer = renderer(gpu);
            counters.note(format!("adapter: {:?}", renderer.adapter_info().backend));
            counters
                .build_ns
                .store(start.elapsed().as_nanos() as u64, Relaxed);
            Morph {
                renderer,
                scene,
                camera,
                mesh,
                sized: Sized { size: (0, 0) },
                rx,
                ease: Ease::default(),
                counters,
            }
        }
    }

    impl Scene3d for Morph {
        fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
            let start = Instant::now();
            self.ease.take(&self.rx, &self.counters);
            let moving = self.ease.step(start);
            if let Some(mesh) = self.mesh.borrow_mut().mesh_mut() {
                for (slot, w) in self.ease.now.iter().take(2).enumerate() {
                    if let Some(influence) = mesh.morph_target_influences.get_mut(slot) {
                        *influence = *w;
                    }
                }
            }
            self.sized
                .follow(frame, &mut self.renderer, &mut self.camera);
            let (scene, camera) = (&self.scene, &mut self.camera);
            submit(frame, &mut self.renderer, &self.counters, |r| {
                r.render(scene, camera)
            });
            self.counters.drew(start.elapsed().as_nanos() as u64);
            self.ease.wake(moving)
        }
    }

    /// A three-step ramp (RedFormat, nearest), the toon example's shape.
    fn ramp(steps: usize) -> Texture {
        let colors: Vec<u8> = (0..steps)
            .map(|c| ((c as f64 / steps as f64) * 256.0) as u8)
            .collect();
        let map = Texture::data_r8(steps as u32, 1, &colors);
        map.set_needs_update();
        map
    }

    /// Where a face mesh's morph influences live.
    enum Face {
        /// A skinned mesh's, shared with the mixer.
        Shared(Rc<std::cell::RefCell<Vec<f64>>>),
        /// A plain mesh's, on its node.
        Node(ObjectRef),
    }

    pub struct Robot {
        renderer: Renderer,
        scene: Scene,
        camera: PerspectiveCamera,
        outline: ToonOutlinePassNode,
        pipeline: RenderPipeline,
        mixer: AnimationMixer,
        clips: Vec<ActionHandle>,
        idle: Option<ActionHandle>,
        cycle: Option<(Instant, u32, bool)>,
        clip_slot: Option<usize>,
        retiring: Option<(ActionHandle, Instant)>,
        /// The face's meshes and the slots of Angry, Surprised and Sad in each.
        face: Vec<(Face, [Option<usize>; 3])>,
        sized: Sized,
        rx: Receiver<Pick>,
        ease: Ease,
        mixer_at: Option<Instant>,
        counters: Arc<Counters>,
    }

    impl Robot {
        fn hold_idle(&mut self) {
            self.cycle = None;
            self.clip_slot = None;
            self.retiring = None;
            self.mixer.stop_all_action();
            let name = if let Some(idle) = self.idle {
                self.mixer.reset(idle);
                self.mixer.play(idle);
                format!("{} (held)", self.mixer.get_clip(idle).name)
            } else {
                "Stopped (no Idle clip)".into()
            };
            *self.counters.current_clip.lock().unwrap() = name;
        }

        pub fn new(
            gpu: &Gpu,
            glb: &Path,
            rx: Receiver<Pick>,
            counters: Arc<Counters>,
        ) -> Result<Robot, String> {
            let start = Instant::now();
            let gltf = GltfLoader::load(glb).map_err(|e| format!("{}: {e:?}", glb.display()))?;
            let mut scene = Scene::new();
            scene.set_background(Color::from_hex(0x1b2433));
            let mut camera = PerspectiveCamera::new(45.0, 16.0 / 9.0, 0.25, 100.0);
            camera.node.borrow_mut().position.set(-5.0, 3.0, 10.0);
            camera.look_at(&Vector3::new(0.0, 2.0, 0.0));
            scene.add(&camera.node);
            let hemi =
                HemisphereLight::new(Color::from_hex(0xffffff), Color::from_hex(0x8d8d8d), 3.0);
            hemi.borrow_mut().position.set(0.0, 20.0, 0.0);
            scene.add(&hemi);
            let sun = DirectionalLight::new(Color::from_hex(0xffffff), 3.0);
            sun.borrow_mut().position.set(0.0, 20.0, 10.0);
            scene.add(&sun);
            // every material a toon one on a three-step ramp; the face's morphs found by name
            let gradient = ramp(3);
            let (mut meshes, mut skinned) = (0, 0);
            gltf.scene.traverse(&mut |node: &ObjectRef| {
                let mut object = node.borrow_mut();
                if object.skinned_mesh_mut().is_some() {
                    skinned += 1;
                }
                if let Some(mesh) = object.mesh_mut() {
                    meshes += 1;
                    for material in mesh.material.iter_mut().chain(mesh.materials.iter_mut()) {
                        material.kind = MaterialKind::Toon;
                        material.gradient_map = Some(gradient.clone());
                    }
                }
            });
            // The morph names: a skinned mesh keeps its dictionary and shares its influences with the mixer; a plain
            // mesh (RobotExpressive's Head_4) gets a copy of its influences and no dictionary on its node, so the
            // names come from the loader's primitive table (a three-rs gap: `morphTargetDictionary` is not on a
            // plain `Mesh`).
            let mut face = Vec::new();
            for primitive in &gltf.primitives {
                let slots = ["Angry", "Surprised", "Sad"].map(|name| {
                    primitive
                        .morph_target_dictionary
                        .iter()
                        .find(|(n, _)| n == name)
                        .map(|(_, i)| *i)
                });
                if slots.iter().all(Option::is_none) {
                    continue;
                }
                let shared = primitive
                    .node
                    .borrow()
                    .skinned_mesh()
                    .map(|s| s.morph_target_influences.clone());
                match shared {
                    Some(influences) => face.push((Face::Shared(influences), slots)),
                    None => face.push((Face::Node(primitive.node.clone()), slots)),
                }
            }
            counters.note(format!(
                "glTF: {meshes} meshes ({skinned} skinned), {} clips, {} face meshes with morphs",
                gltf.animations.len(),
                face.len()
            ));
            let mut mixer = AnimationMixer::new(Box::new(gltf.scene_resolver()));
            let clips: Vec<_> = gltf
                .animations
                .iter()
                .map(|clip| mixer.clip_action(clip, None, None))
                .collect();
            *counters.clips.lock().unwrap() = gltf
                .animations
                .iter()
                .map(|clip| (clip.name.clone(), clip.duration))
                .collect();
            let mut idle_action = None;
            if let Some(idle) = gltf.animations.iter().find(|c| c.name == "Idle") {
                let action = mixer.clip_action(idle, None, None);
                mixer.play(action);
                idle_action = Some(action);
                *counters.current_clip.lock().unwrap() = idle.name.clone();
            } else {
                counters.note("no Idle clip");
            }
            scene.add(&gltf.scene);
            let mut renderer = renderer(gpu);
            renderer.set_size(1280.0, 720.0);
            let outline = toon_outline_pass();
            let mut pipeline = RenderPipeline::new();
            pipeline.output_node = Some(outline.node());
            counters.note(format!("adapter: {:?}", renderer.adapter_info().backend));
            counters
                .build_ns
                .store(start.elapsed().as_nanos() as u64, Relaxed);
            Ok(Robot {
                renderer,
                scene,
                camera,
                outline,
                pipeline,
                mixer,
                clips,
                idle: idle_action,
                cycle: None,
                clip_slot: None,
                retiring: None,
                face,
                sized: Sized { size: (0, 0) },
                rx,
                ease: Ease::default(),
                mixer_at: None,
                counters,
            })
        }
    }

    impl Scene3d for Robot {
        fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
            let start = Instant::now();
            if let Some(command) = self.counters.animation.take() {
                self.mixer.stop_all_action();
                self.clip_slot = None;
                self.retiring = None;
                self.cycle = match command {
                    animation::StressRequest::Cycle {
                        seconds,
                        blend,
                        requested_at,
                    } if !self.clips.is_empty() => Some((requested_at, seconds, blend)),
                    _ => None,
                };
                if self.cycle.is_none() {
                    self.hold_idle();
                }
                self.mixer_at = None;
            }
            if let Some((began, seconds, blend)) = self.cycle {
                let next = animation::slot(
                    start.duration_since(began).as_secs_f64(),
                    seconds,
                    self.clips.len(),
                );
                if next.is_none() {
                    // Expiry also applies before the first frame (a hidden window must not start a stale run).
                    self.hold_idle();
                } else if next != self.clip_slot {
                    if let Some((old, _)) = self.retiring.take() {
                        self.mixer.stop(old);
                    }
                    if let Some(slot) = next {
                        let action = self.clips[slot];
                        self.mixer.reset(action);
                        self.mixer.play(action);
                        if let Some(old) = self.clip_slot.map(|i| self.clips[i]) {
                            if blend && old != action {
                                self.mixer.cross_fade_from(action, old, 0.3, false);
                                self.retiring = Some((old, start));
                            } else if old != action {
                                self.mixer.stop(old);
                            }
                        }
                        self.counters.clip_switches.fetch_add(1, Relaxed);
                        *self.counters.current_clip.lock().unwrap() =
                            self.mixer.get_clip(action).name.clone();
                    }
                    self.clip_slot = next;
                }
            }
            if self
                .retiring
                .is_some_and(|(_, at)| start.duration_since(at).as_secs_f64() >= 0.3)
            {
                let (old, _) = self.retiring.take().unwrap();
                self.mixer.stop(old);
            }
            let cycling = self.cycle.is_some();
            self.counters.cycling.store(cycling, Relaxed);
            self.ease.take(&self.rx, &self.counters);
            let moving = self.ease.step(start);
            let weights = self.ease.now;
            for (face, slots) in &self.face {
                let write = |influences: &mut [f64]| {
                    for (slot, w) in slots.iter().zip(weights) {
                        if let Some(v) = slot.and_then(|i| influences.get_mut(i)) {
                            *v = w;
                        }
                    }
                };
                match face {
                    Face::Shared(influences) => write(&mut influences.borrow_mut()),
                    Face::Node(node) => {
                        if let Some(mesh) = node.borrow_mut().mesh_mut() {
                            write(&mut mesh.morph_target_influences);
                        }
                    }
                }
            }
            // the mixer runs while the stream does; at rest the pose holds
            let running = self.ease.running || cycling;
            let delta = match (running, self.mixer_at) {
                (true, Some(at)) => start.duration_since(at).as_secs_f64().min(0.1),
                _ => 0.0,
            };
            self.mixer_at = running.then_some(start);
            self.mixer.update(delta);
            self.sized
                .follow(frame, &mut self.renderer, &mut self.camera);
            let (scene, camera, outline, pipeline) = (
                &mut self.scene,
                &mut self.camera,
                &mut self.outline,
                &mut self.pipeline,
            );
            submit(frame, &mut self.renderer, &self.counters, |r| {
                outline.render(r, scene, camera);
                pipeline.render(r);
            });
            self.counters.drew(start.elapsed().as_nanos() as u64);
            if cycling {
                Wake::Frame
            } else {
                self.ease.wake(moving)
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use three_rs::{Euler, Matrix4};

        /// `mesh.rotation.set( 0.5, 0.6, 0 )` turns the box: its world matrix is the rotation three composes from that
        /// Euler.
        #[test]
        fn the_morph_box_is_turned_by_its_rotation_write() {
            let mesh = super::morph_mesh();
            mesh.update_matrix_world(false);
            let mut expected = Matrix4::identity();
            expected.make_rotation_from_euler(&Euler::new(0.5, 0.6, 0.0));
            let got = mesh.borrow().matrix_world.elements;
            let worst = got
                .iter()
                .zip(expected.elements)
                .map(|(g, w)| (g - w).abs())
                .fold(0.0_f64, f64::max);
            assert!(
                worst < 1e-12,
                "the box's world matrix is off by {worst:e}\n  got      {got:?}\n  expected {:?}",
                expected.elements
            );
        }
    }
}
