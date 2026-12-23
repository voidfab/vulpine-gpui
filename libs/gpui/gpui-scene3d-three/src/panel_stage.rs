//! A three-rs scene that shows one GPUI panel on a mesh: a turned quad or the outside of a
//! cylinder's arc (a curved screen), the panel's texture on it, a small marker where the pointer meets it, a floor
//! grid, and a camera the host places. Built on the host's device (`Renderer::with_device`), so a film reads its
//! canvas back and a `surface3d` view presents it ([`Scene3d`]).
//!
//! The stage routes the scene's pointer ([`PanelStage::route`]): it raycasts with its own camera at the canvas's
//! size, moves the marker to the hit and hands back the events for the panel's window, which the host dispatches
//! on GPUI's side ([`crate::panel::dispatch`], directly or through a [`PanelLink`]). In a window, a view's routed
//! pointer ([`PanelStage::with_input`], the engine's `surface3d::input`) reaches it at each frame on the producer.

use std::f64::consts::PI;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;

use three_rs::geometries::{cylinder_geometry_full, plane_geometry, sphere_geometry};
use three_rs::objects::Background;
use three_rs::{
    Color, GridHelper, Mesh, MeshBasicNodeMaterial, ObjectRef, PerspectiveCamera, Renderer,
    RendererParameters, Scene, Vector3,
};
use vulpine_gpui_surface::surface3d::input::{Button, Input, Pointer};
use vulpine_gpui_surface::surface3d::{wgpu, Frame, Gpu, Scene3d, Wake};

use crate::panel::{
    pick, PanelButton, PanelHit, PanelLink, PanelRoute, PanelSize, PanelTexture, Routed,
    ScenePointer,
};
use crate::Counters;

/// The mesh a panel is drawn on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelShape {
    /// A flat quad `width` x `height` world units, turned by `turn` (Euler XYZ, radians) about its center.
    Quad {
        width: f64,
        height: f64,
        turn: [f64; 3],
    },
    /// The outside of a cylinder's arc facing +z, `arc` radians round an axis `radius` behind its middle, `height`
    /// tall: a curved screen whose middle is at the origin.
    Arc { radius: f64, arc: f64, height: f64 },
}

impl PanelShape {
    /// The world point at the panel's texture point `uv` (0, 0 its top left, 1, 1 its bottom right; the panel's
    /// window point divided by its size) and the surface's outward normal there, as the stage places the mesh.
    pub fn surface(&self, uv: [f64; 2]) -> ([f64; 3], [f64; 3]) {
        match *self {
            PanelShape::Quad {
                width,
                height,
                turn,
            } => {
                let local = [(uv[0] - 0.5) * width, (0.5 - uv[1]) * height, 0.0];
                (euler_xyz(turn, local), euler_xyz(turn, [0.0, 0.0, 1.0]))
            }
            PanelShape::Arc {
                radius,
                arc,
                height,
            } => {
                let theta = -arc / 2.0 + uv[0] * arc;
                let (s, c) = theta.sin_cos();
                (
                    [radius * s, (0.5 - uv[1]) * height, radius * c - radius],
                    [s, 0.0, c],
                )
            }
        }
    }

    /// A curved screen as wide along its arc as `size`'s aspect asks for at `height`: none for a window
    /// with no size yet, and three quarters round at most.
    pub fn arc_for(size: PanelSize, radius: f64, height: f64) -> PanelShape {
        let width = if size.width > 0.0 && size.height > 0.0 {
            height * f64::from(size.width / size.height)
        } else {
            0.0
        };
        PanelShape::Arc {
            radius,
            // `min` first: no width over no height is no number, and `clamp` would keep it
            arc: (width / radius).min(PI * 1.5).clamp(0.0, PI * 1.5),
            height,
        }
    }
}

/// The focus ring: a frame round the panel while it holds the keyboard, a flat-colored copy of the panel's shape a
/// little larger on every side and a little behind it, so its edge shows round the panel and the panel hides the rest.
fn focus_ring(shape: PanelShape, colour: u32) -> ObjectRef {
    let mut material = MeshBasicNodeMaterial::new();
    material.color = Color::from_hex(colour);
    let ring = match shape {
        PanelShape::Quad {
            width,
            height,
            turn,
        } => {
            let margin = 0.025 * height;
            let quad = Mesh::new(
                Rc::new(plane_geometry(
                    width + 2.0 * margin,
                    height + 2.0 * margin,
                    1,
                    1,
                )),
                material,
            );
            let back = euler_xyz(turn, [0.0, 0.0, -0.004]);
            let mut node = quad.borrow_mut();
            node.set_rotation(turn[0], turn[1], turn[2]);
            node.position.set(back[0], back[1], back[2]);
            drop(node);
            quad
        }
        PanelShape::Arc {
            radius,
            arc,
            height,
        } => {
            let margin = 0.025 * height;
            let inner = radius - 0.004;
            let wide = arc + 2.0 * margin / inner;
            let geometry = cylinder_geometry_full(
                inner,
                inner,
                height + 2.0 * margin,
                64,
                1,
                true,
                -wide / 2.0,
                wide,
            );
            let screen = Mesh::new(Rc::new(geometry), material);
            screen.borrow_mut().position.set(0.0, 0.0, -radius);
            screen
        }
    };
    ring.borrow_mut().visible = false;
    ring
}

/// `v` turned by Euler angles in XYZ order (three.js's default: `R = Rx * Ry * Rz`).
fn euler_xyz(turn: [f64; 3], v: [f64; 3]) -> [f64; 3] {
    let (sx, cx) = turn[0].sin_cos();
    let (sy, cy) = turn[1].sin_cos();
    let (sz, cz) = turn[2].sin_cos();
    // Rz, then Ry, then Rx.
    let a = [v[0] * cz - v[1] * sz, v[0] * sz + v[1] * cz, v[2]];
    let b = [a[0] * cy + a[2] * sy, a[1], -a[0] * sy + a[2] * cy];
    [b[0], b[1] * cx - b[2] * sx, b[1] * sx + b[2] * cx]
}

/// A view's routed pointer as the scene's: a hover or a drag is a move, the wheel's device pixels (right and down
/// positive) turn back into GPUI's points, a pinch is not the panel's (`None`). `scale` is the view's.
pub fn scene_pointer(pointer: Pointer, scale: f32) -> Option<ScenePointer> {
    let at = |a: [f32; 2]| [f64::from(a[0]), f64::from(a[1])];
    let button = |b: Button| match b {
        Button::Primary | Button::Other => PanelButton::Primary,
        Button::Secondary => PanelButton::Secondary,
        Button::Middle => PanelButton::Middle,
    };
    let scale = if scale > 0.0 { scale } else { 1.0 };
    Some(match pointer {
        Pointer::Down {
            at: a,
            button: b,
            clicks,
        } => ScenePointer::Down {
            at: at(a),
            button: button(b),
            clicks,
        },
        Pointer::Up { at: a, button: b } => ScenePointer::Up {
            at: at(a),
            button: button(b),
        },
        Pointer::Drag { at: a } | Pointer::Hover { at: a } => ScenePointer::Move { at: at(a) },
        Pointer::Leave => ScenePointer::Leave,
        Pointer::Scroll { at: a, delta } => ScenePointer::Wheel {
            at: at(a),
            delta: [-delta[0] / scale, -delta[1] / scale],
        },
        Pointer::Pinch { .. } => return None,
    })
}

/// The stage's look: its clear color, the grid's two colors, the marker's and the focus ring's (the frame round the
/// panel while it holds the keyboard).
#[derive(Clone, Copy, Debug)]
pub struct StageLook {
    pub background: u32,
    pub grid: (u32, u32),
    pub marker: u32,
    pub ring: u32,
}

impl Default for StageLook {
    fn default() -> StageLook {
        StageLook {
            background: 0x070b14,
            grid: (0x2a3550, 0x141b2b),
            marker: 0xffd9a0,
            ring: 0xff8a3d,
        }
    }
}

/// The panel's scene. Not `Send`: built and drawn on one thread (a view's producer, a film's).
pub struct PanelStage {
    renderer: Renderer,
    scene: Scene,
    camera: PerspectiveCamera,
    panel: ObjectRef,
    marker: ObjectRef,
    ring: ObjectRef,
    texture: PanelTexture,
    route: PanelRoute,
    size: (u32, u32),
    link: Option<Arc<PanelLink>>,
    input: Option<Input>,
    upload_ns: Arc<AtomicU64>,
    counters: Arc<Counters>,
}

impl PanelStage {
    /// The stage on `gpu`'s device, its panel `texels` (the window's device pixels) for a window of `size` points,
    /// drawn on `shape`. The camera looks at the panel's middle from 2.6 units in front.
    pub fn open(
        gpu: &Gpu,
        shape: PanelShape,
        texels: (u32, u32),
        size: PanelSize,
        look: StageLook,
        counters: Arc<Counters>,
    ) -> Result<PanelStage, String> {
        let start = Instant::now();
        let texture = PanelTexture::new(texels, size);
        let mut scene = Scene::new();
        scene.background = Some(Background::Color(Color::from_hex(look.background)));

        let mut material = MeshBasicNodeMaterial::new();
        material.map = Some(texture.texture());
        let (panel, floor_y) = match shape {
            PanelShape::Quad {
                width,
                height,
                turn,
            } => {
                let quad = Mesh::new(Rc::new(plane_geometry(width, height, 1, 1)), material);
                quad.borrow_mut().set_rotation(turn[0], turn[1], turn[2]);
                (quad, -height / 2.0 - 0.35)
            }
            PanelShape::Arc {
                radius,
                arc,
                height,
            } => {
                let geometry =
                    cylinder_geometry_full(radius, radius, height, 64, 1, true, -arc / 2.0, arc);
                let screen = Mesh::new(Rc::new(geometry), material);
                screen.borrow_mut().position.set(0.0, 0.0, -radius);
                (screen, -height / 2.0 - 0.35)
            }
        };
        scene.add(&panel);
        let ring = focus_ring(shape, look.ring);
        scene.add(&ring);

        let grid = GridHelper::new(
            12.0,
            24,
            Color::from_hex(look.grid.0),
            Color::from_hex(look.grid.1),
        );
        grid.borrow_mut().position.set(0.0, floor_y, 0.0);
        scene.add(&grid);

        let mut dot = MeshBasicNodeMaterial::new();
        dot.color = Color::from_hex(look.marker);
        let marker = Mesh::new(Rc::new(sphere_geometry(0.018, 16, 8)), dot);
        marker.borrow_mut().visible = false;
        scene.add(&marker);

        let mut camera = PerspectiveCamera::new(45.0, 16.0 / 10.0, 0.05, 100.0);
        camera.node.borrow_mut().position.set(0.0, 0.0, 2.6);
        camera.look_at(&Vector3::new(0.0, 0.0, 0.0));

        let mut parameters = RendererParameters::default();
        parameters.antialias = true;
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let renderer = Renderer::with_device(
            parameters,
            gpu.adapter.clone(),
            gpu.device.clone(),
            gpu.queue.clone(),
        );
        if let Some(e) = pollster::block_on(scope.pop()) {
            counters.errors.fetch_add(1, Relaxed);
            counters.note(format!("panel stage build: {e}"));
        }
        counters
            .build_ns
            .store(start.elapsed().as_nanos() as u64, Relaxed);
        Ok(PanelStage {
            renderer,
            scene,
            camera,
            panel,
            marker,
            ring,
            texture,
            route: PanelRoute::new(),
            size: (0, 0),
            link: None,
            input: None,
            upload_ns: Arc::default(),
            counters,
        })
    }

    /// Takes the panel's frames from `link` at each draw ([`Scene3d`]), and sends routed events into it.
    pub fn with_link(mut self, link: Arc<PanelLink>) -> PanelStage {
        self.link = Some(link);
        self
    }

    /// Routes a view's pointer queue ([`Input`], filled by the view's `route_input`) at each draw, before the
    /// render: the panel's events go into the link and the marker follows the pointer.
    pub fn with_input(mut self, input: Input) -> PanelStage {
        self.input = Some(input);
        self
    }

    /// Stores each panel frame's upload into the texture, ns, in `ns` (the scene's share of a changed frame, read from
    /// any thread).
    pub fn with_upload_clock(mut self, ns: Arc<AtomicU64>) -> PanelStage {
        self.upload_ns = ns;
        self
    }

    /// The panel's texture (upload the window's frames here).
    pub fn texture(&self) -> &PanelTexture {
        &self.texture
    }

    /// The panel's mesh.
    pub fn panel(&self) -> &ObjectRef {
        &self.panel
    }

    /// The scene, for a host's own additions.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The camera, at `eye` looking at `target`.
    pub fn place_camera(&mut self, eye: [f64; 3], target: [f64; 3]) {
        self.camera
            .node
            .borrow_mut()
            .position
            .set(eye[0], eye[1], eye[2]);
        self.camera
            .look_at(&Vector3::new(target[0], target[1], target[2]));
    }

    /// The canvas size the last render drew at, pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    fn resize(&mut self, size: (u32, u32)) {
        if self.size != size && size.0 > 0 && size.1 > 0 {
            self.size = size;
            self.camera.aspect = f64::from(size.0) / f64::from(size.1);
            self.camera.update_projection_matrix();
            self.renderer.set_size(f64::from(size.0), f64::from(size.1));
        }
    }

    /// One frame at `size` pixels into the canvas.
    pub fn render(&mut self, size: (u32, u32)) {
        let keys = self.focused();
        self.ring.borrow_mut().visible = keys;
        self.resize(size);
        self.renderer.render(&self.scene, &mut self.camera);
    }

    /// The canvas as RGBA bytes (sRGB-encoded), after [`PanelStage::render`].
    pub fn pixels(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        self.renderer.read_canvas_pixels().ok()
    }

    /// The renderer at a pixel ratio (a 2x still renders the same canvas size at twice the pixels).
    pub fn set_pixel_ratio(&mut self, ratio: f64) {
        self.renderer.set_pixel_ratio(ratio);
        self.size = (0, 0);
    }

    /// Where the canvas point `at` (pixels at the last render's size) meets the panel.
    pub fn pick(&mut self, at: [f64; 2]) -> Option<PanelHit> {
        let viewport = [f64::from(self.size.0), f64::from(self.size.1)];
        pick(
            &mut self.camera,
            viewport,
            at,
            &self.panel,
            self.texture.size(),
        )
    }

    /// Routes one scene pointer event ([`PanelRoute`]): the marker moves to the hit (and hides off the panel), and
    /// the events for the panel's window come back (and go into the link, when there is one).
    pub fn route(&mut self, event: ScenePointer) -> Routed {
        if let Some(link) = &self.link {
            // Esc in the panel gave the keyboard back from GPUI's side
            self.route.set_keys(link.keys());
        }
        let mut last_hit = None;
        let viewport = [f64::from(self.size.0), f64::from(self.size.1)];
        let (camera, panel, size) = (&mut self.camera, &self.panel, self.texture.size());
        let routed = self.route.route(event, |at| {
            let hit = pick(camera, viewport, at, panel, size);
            last_hit = hit;
            hit
        });
        self.show_marker(last_hit.map(|h| h.world));
        if let Some(link) = &self.link {
            link.send_pointers(routed.events.iter().copied());
            if let Some(keys) = routed.keys {
                link.set_keys(keys);
            }
        }
        routed
    }

    /// Whether the panel holds the keyboard (the link's word when linked, else the route's): its focus ring shows.
    pub fn focused(&self) -> bool {
        match &self.link {
            Some(link) => link.keys(),
            None => self.route.keys(),
        }
    }

    /// Whether the focus ring was drawn in the last frame.
    pub fn ring_shown(&self) -> bool {
        self.ring.borrow().visible
    }

    /// Shows the marker at a world point, or hides it.
    pub fn show_marker(&mut self, at: Option<[f64; 3]>) {
        let mut node = self.marker.borrow_mut();
        match at {
            Some(p) => {
                node.position.set(p[0], p[1], p[2]);
                node.visible = true;
            }
            None => node.visible = false,
        }
    }

    /// Searches the canvas for where the window point `target` is drawn (the pick's inverse, by sampling: a coarse
    /// grid, then two finer ones round the best), within `tolerance` points. A film aims its pointer this way.
    pub fn locate(&mut self, target: [f32; 2], tolerance: f32) -> Option<[f64; 2]> {
        let (w, h) = (f64::from(self.size.0), f64::from(self.size.1));
        let mut best: Option<([f64; 2], f32)> = None;
        let mut centre = [w / 2.0, h / 2.0];
        let mut span = [w, h];
        for _ in 0..4 {
            let steps = 24;
            for i in 0..=steps {
                for j in 0..=steps {
                    let at = [
                        (centre[0] - span[0] / 2.0 + span[0] * f64::from(i) / f64::from(steps))
                            .clamp(0.0, w),
                        (centre[1] - span[1] / 2.0 + span[1] * f64::from(j) / f64::from(steps))
                            .clamp(0.0, h),
                    ];
                    if let Some(hit) = self.pick(at) {
                        let d = ((hit.at[0] - target[0]).powi(2) + (hit.at[1] - target[1]).powi(2))
                            .sqrt();
                        if best.is_none_or(|(_, b)| d < b) {
                            best = Some((at, d));
                        }
                    }
                }
            }
            let (at, _) = best?;
            centre = at;
            span = [span[0] / 8.0, span[1] / 8.0];
        }
        best.filter(|(_, d)| *d <= tolerance).map(|(at, _)| at)
    }
}

impl Scene3d for PanelStage {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        let start = Instant::now();
        self.resize(frame.size);
        if let Some(input) = self.input.clone() {
            let scale = frame.scale;
            for pointer in input.take() {
                if let Some(event) = scene_pointer(pointer, scale) {
                    self.route(event);
                }
            }
        }
        if let Some(link) = &self.link
            && let Some(panel) = link.take_frame()
        {
            let upload = Instant::now();
            if let Err(e) = self.texture.upload(&panel) {
                self.counters.note(format!("panel frame: {e}"));
            }
            self.upload_ns
                .store(upload.elapsed().as_nanos() as u64, Relaxed);
        }
        let _quiet = frame.gpu.submitting();
        let scope = frame
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        self.render(frame.size);
        if !self.renderer.present(frame.target, frame.format) {
            self.counters.note("present: no canvas yet");
        }
        if let Some(e) = pollster::block_on(scope.pop())
            && self.counters.errors.fetch_add(1, Relaxed) < 3
        {
            self.counters.note(format!("validation: {e}"));
        }
        self.counters.drew(start.elapsed().as_nanos() as u64);
        Wake::Idle
    }
}
