//! `point_sprites`: a dot is round and soft at any size, costs one instance, keeps its own size and color, draws the
//! same picture twice, and a moving cloud builds nothing after its first frame. Drawn off screen and read back.
#![cfg(all(target_os = "macos", feature = "three"))]

use three_rs::{Color, PerspectiveCamera, Renderer, RendererParameters, Scene};
use vulpine_gpui_scene3d_three::point_sprites::{RoundPoint, RoundPoints};

const WHITE: [f32; 4] = [1.0; 4];
/// The camera's distance and half its field's height there: a world unit at the origin is `SIDE / 2` px.
const EYE: f64 = 10.0;

struct Bench {
    renderer: Renderer,
    camera: PerspectiveCamera,
    scene: Scene,
    dots: RoundPoints,
    side: u32,
}

impl Bench {
    fn new(side: u32, capacity: usize) -> Bench {
        let mut renderer =
            Renderer::new(RendererParameters::default()).expect("a Metal device to draw with");
        renderer.set_pixel_ratio(1.0);
        renderer.set_size(f64::from(side), f64::from(side));
        renderer.set_clear_color(Color::from_hex(0x000000), 0.0);
        let fov = 2.0 * (1.0 / EYE).atan().to_degrees();
        let camera = PerspectiveCamera::new(fov, 1.0, 0.1, 100.0);
        camera.node.borrow_mut().position.set(0.0, 0.0, EYE);
        let mut scene = Scene::new();
        scene.background = None;
        let dots = RoundPoints::new(capacity);
        scene.add(dots.object());
        Bench {
            renderer,
            camera,
            scene,
            dots,
            side,
        }
    }

    /// The world place at `x`, `y` px from the picture's middle (y down).
    fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let px = 2.0 / self.side as f32;
        [x * px, -y * px, 0.0]
    }

    fn draw(&mut self, points: &[RoundPoint]) -> Vec<[u8; 4]> {
        self.dots.set(points);
        self.camera.update_matrix_world();
        self.renderer.render(&self.scene, &mut self.camera);
        let (w, h, rgba) = self.renderer.read_canvas_pixels().expect("a read-back");
        assert_eq!((w, h), (self.side, self.side));
        rgba.as_chunks::<4>().0.to_vec()
    }

    /// The draws and triangles `points` cost beyond an empty one's (the renderer's own output pass).
    fn drawn(&mut self, points: &[RoundPoint]) -> (u64, u64) {
        self.draw(&[]);
        let bare = self.renderer.info().render;
        self.draw(points);
        let full = self.renderer.info().render;
        (full.calls - bare.calls, full.triangles - bare.triangles)
    }

    /// One white dot of `size` px, `x`, `y` px off the middle: its alpha, 0..1, by pixel.
    fn dot(&mut self, size: f32, x: f32, y: f32) -> Vec<f32> {
        let at = self.at(x, y);
        let p = RoundPoint {
            at,
            size,
            rgba: WHITE,
        };
        self.draw(&[p])
            .iter()
            .map(|p| f32::from(p[3]) / 255.0)
            .collect()
    }

    /// The pixel `x`, `y` off the middle one.
    fn px<T: Copy>(&self, img: &[T], x: i32, y: i32) -> T {
        let mid = (self.side / 2) as i32;
        img[((mid + y) * self.side as i32 + mid + x) as usize]
    }
}

#[test]
fn a_three_px_point_is_round() {
    let mut b = Bench::new(33, 1);
    let a = b.dot(3.0, 0.0, 0.0);
    assert!(
        b.px(&a, 0, 0) > 0.95,
        "the middle is lit: {}",
        b.px(&a, 0, 0)
    );
    for (x, y) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
        let c = b.px(&a, x, y);
        assert!(c < 0.2, "corner {x},{y} holds {c}");
    }
    for (x, y) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let (e, c) = (b.px(&a, x, y), b.px(&a, 1, 1));
        assert!(
            e > 0.2 && e > 3.0 * c,
            "side {x},{y} holds {e}, a corner {c}"
        );
    }
    let lit = a.iter().filter(|a| **a > 0.0).count();
    assert!((5..=9).contains(&lit), "{lit} px lit");
}

#[test]
fn a_large_point_is_a_disc_with_a_soft_edge() {
    let mut b = Bench::new(65, 1);
    let a = b.dot(24.0, 0.0, 0.0);
    let mut soft = 0;
    for y in -20..=20 {
        for x in -20..=20 {
            let (r, a) = (((x * x + y * y) as f32).sqrt(), b.px(&a, x, y));
            if r < 10.4 {
                assert!(a > 0.98, "inside at {x},{y} ({r}): {a}");
            } else if r > 12.05 {
                assert!(a < 0.01, "outside at {x},{y} ({r}): {a}");
            } else if (0.05..0.95).contains(&a) {
                soft += 1;
            }
        }
    }
    assert!(soft > 40, "only {soft} px of soft edge");
}

/// A dot that slides between pixels keeps its light: no twinkle as a cloud turns.
#[test]
fn a_small_point_keeps_its_light_between_pixels() {
    let mut b = Bench::new(33, 1);
    for size in [1.5, 2.0, 2.75, 4.0] {
        let light: Vec<f32> = (0..=8)
            .flat_map(|i| (0..=8).map(move |j| (i as f32 / 8.0, j as f32 / 8.0)))
            .map(|(x, y)| b.dot(size, x, y).iter().sum())
            .collect();
        let (lo, hi) = light
            .iter()
            .fold((f32::MAX, 0.0f32), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!(lo > 0.0, "a {size} px dot was lost");
        assert!(hi / lo < 1.35, "a {size} px dot's light runs {lo}..{hi}");
    }
}

#[test]
fn one_instance_a_point_in_one_draw() {
    let mut b = Bench::new(64, 500);
    let points: Vec<RoundPoint> = (0..500)
        .map(|i| RoundPoint {
            at: b.at((i % 25) as f32 * 2.0 - 25.0, (i / 25) as f32 * 2.0 - 20.0),
            size: 3.0,
            rgba: WHITE,
        })
        .collect();
    assert_eq!(b.drawn(&points), (1, 1000), "one draw, one quad a point");
    assert_eq!(b.dots.len(), 500);
}

#[test]
fn each_point_keeps_its_size_and_colour() {
    // an odd side: each dot's middle is a pixel's middle
    let mut b = Bench::new(97, 3);
    let p = |x: f32, size: f32, rgba: [f32; 4]| RoundPoint {
        at: [x * 2.0 / 97.0, 0.0, 0.0],
        size,
        rgba,
    };
    let img = b.draw(&[
        p(-30.0, 4.0, [1.0, 0.0, 0.0, 1.0]),
        p(0.0, 10.0, [0.0, 1.0, 0.0, 1.0]),
        p(30.0, 20.0, [0.0, 0.0, 1.0, 0.5]),
    ]);
    // each dot's third of the picture: which channel lights, how far across, and its middle's alpha
    let mut widths = [0.0f32; 3];
    for (k, width) in widths.iter_mut().enumerate() {
        let third: Vec<[u8; 4]> = img
            .iter()
            .enumerate()
            .filter(|(i, _)| (i % 97) / 33 == k)
            .map(|(_, p)| *p)
            .collect();
        for p in third.iter().filter(|p| p[3] > 0) {
            for c in 0..3 {
                assert!((p[c] > 0) == (c == k), "dot {k} painted {p:?}");
            }
        }
        let area = third.iter().filter(|p| p[3] > 0).count() as f32;
        *width = 2.0 * (area / std::f32::consts::PI).sqrt();
        let top = third.iter().map(|p| p[3]).max().unwrap_or(0);
        let want = [255, 255, 128][k];
        assert!(top.abs_diff(want) <= 2, "dot {k} alpha {top}, not {want}");
    }
    for (got, want) in widths.iter().zip([4.0, 10.0, 20.0]) {
        assert!((got - want).abs() < 1.2, "widths {widths:?}");
    }
}

fn cloud(b: &Bench, n: usize, shift: f32) -> Vec<RoundPoint> {
    (0..n)
        .map(|i| {
            let a = i as f32 * 2.399_963 + shift;
            let r = (i as f32 / n as f32).sqrt() * 28.0;
            let [x, y, _] = b.at(r * a.cos(), r * a.sin());
            RoundPoint {
                at: [x, y, (i % 7) as f32 * 0.1],
                size: 1.5 + (i % 5) as f32,
                rgba: [0.2, (i % 3) as f32 * 0.5, 1.0, 0.3 + (i % 4) as f32 * 0.2],
            }
        })
        .collect()
}

#[test]
fn the_same_cloud_and_camera_draw_the_same_picture_twice() {
    let mut b = Bench::new(64, 400);
    let points = cloud(&b, 400, 0.0);
    let first = b.draw(&points);
    assert!(first.iter().any(|p| p[3] > 0), "nothing drawn");
    b.draw(&cloud(&b, 400, 0.5));
    assert!(b.draw(&points) == first, "the same renderer");
    assert!(Bench::new(64, 400).draw(&points) == first, "a fresh one");
}

#[test]
fn a_moving_cloud_builds_nothing_after_its_first_frame_and_grows() {
    let mut b = Bench::new(64, 100);
    b.draw(&cloud(&b, 100, 0.0));
    let object = b.dots.object().borrow().id;
    for (n, shift) in [(100, 0.1), (40, 0.2), (0, 0.3), (90, 0.4)] {
        let points = cloud(&b, n, shift);
        let (_, triangles) = b.drawn(&points);
        let build = &b.renderer.info().build;
        // the points' one upload, and nothing beside it; an empty cloud uploads nothing
        assert_eq!(build.textures_uploaded, u64::from(n > 0), "{n} points");
        assert_eq!(build.total(), build.textures_uploaded, "{n}: {build:?}");
        assert_eq!(triangles, 2 * n as u64);
    }
    let points = cloud(&b, 250, 0.0);
    assert_eq!(b.drawn(&points).1, 500);
    assert_eq!(b.dots.capacity(), 400, "100 doubled until 250 fit");
    assert_eq!(b.dots.object().borrow().id, object, "the same object");
}

/// The cloud is judged by its points, not by the one quad's place: with its origin off screen it still draws.
#[test]
fn a_cloud_whose_origin_is_off_screen_still_draws() {
    let mut b = Bench::new(33, 1);
    b.dots.object().borrow_mut().position.set(50.0, 0.0, 0.0);
    let img = b.draw(&[RoundPoint {
        at: [-50.0, 0.0, 0.0],
        size: 5.0,
        rgba: WHITE,
    }]);
    assert!(b.px(&img, 0, 0)[3] > 240);
}

/// Not a check: what a cloud of 20,000 costs, medians in ms, drawn back to back and at 30 pictures a second (where the
/// processor has slowed between them). Run by name with `--ignored --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn what_a_cloud_costs() {
    use std::time::{Duration, Instant};
    use three_rs::core::{ArrayKind, StorageBufferAttribute};
    const N: usize = 20_000;
    let mut b = Bench::new(700, N);
    let one = StorageBufferAttribute::new_instanced(N * 4, 4, ArrayKind::F32);
    let mut cloud = Vec::with_capacity(N);
    for rest in [0, 33] {
        let mut took: [Vec<f64>; 5] = Default::default();
        for frame in 0..60 {
            std::thread::sleep(Duration::from_millis(rest));
            let mut at = Instant::now();
            let mut lap = |i: usize| {
                took[i].push(at.elapsed().as_secs_f64() * 1e3);
                at = Instant::now();
            };
            cloud.clear();
            cloud.extend((0..N).map(|i| {
                let a = (i + frame) as f32 * 0.01;
                RoundPoint {
                    at: [a.sin() * 0.9, a.cos() * 0.9, 0.0],
                    size: 3.0,
                    rgba: WHITE,
                }
            }));
            lap(0);
            b.renderer.update_storage_attribute(&one);
            lap(1);
            b.dots.set(&cloud);
            lap(2);
            b.camera.update_matrix_world();
            b.renderer.render(&b.scene, &mut b.camera);
            lap(3);
            b.renderer.read_canvas_pixels().expect("a read-back");
            lap(4);
        }
        let mid = took.map(|mut t| {
            t.sort_by(f64::total_cmp);
            (t[t.len() / 2] * 1e3).round() / 1e3
        });
        println!("rest {rest} ms: points made, one vec4 buffer written, set, encoded, read back: {mid:?}");
    }
}
