//! The three-rs parity gallery: one scene per three.js page the fork's grader passes, keyed by the page's three.js
//! name, each the fork's own port of that page (its `init()`, `animate()` and `resize()`, through the fork's
//! `three-rs-pages`) drawn on the view's own device. A feature the fork matches three.js on that three.js has no page
//! for gets the fork's own scene instead, under the fork's own name and a grade that says so.
//!
//! The registry ([`ENTRIES`], [`find`]), the play clock ([`PlaySpan`], [`Restart`]) and the device features a host
//! adds to its wish ([`PARITY_FEATURES`]) are always built; the scene itself (`ParityScene`) is behind the `gallery`
//! feature. A page that reads three.js's textures or models ([`ParityPage::assets`]) needs a three.js checkout named
//! by the host: three's assets are never redistributed here.
//!
//! Rest: a scene plays for [`PLAY_S`] after it opens and after each [`PlaySpan::restart`], then holds its last frame
//! (`Wake::Idle`), so a gallery at rest draws 0 frames.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

use vulpine_gpui_surface::surface3d::wgpu;

/// The device features three-rs's renderer asks for where the adapter has them (`Renderer::new`): a host that opens its
/// device for the gallery adds these to its wish, so a page's float targets and clip planes validate. With them go
/// the three compressed-texture families three-rs's `COMPRESSION_FEATURES` names, so a KTX2 page's BCn, ETC2 and ASTC
/// textures upload as stored and its Basis textures transcode to one of them (all three on Apple silicon) rather than
/// to uncompressed RGBA. `SUBGROUP` is three-rs's `SUBGROUP_FEATURES`, WebGPU's `subgroups`: `webgpu_compute_reduce`'s
/// subgroup kernels run only on a device that has it.
pub const PARITY_FEATURES: wgpu::Features = wgpu::Features::FLOAT32_FILTERABLE
    .union(wgpu::Features::RG11B10UFLOAT_RENDERABLE)
    .union(wgpu::Features::CLIP_DISTANCES)
    .union(wgpu::Features::TEXTURE_COMPRESSION_BC)
    .union(wgpu::Features::TEXTURE_COMPRESSION_ETC2)
    .union(wgpu::Features::TEXTURE_COMPRESSION_ASTC)
    .union(wgpu::Features::SUBGROUP);

/// Asks an open scene to play again (any thread).
#[derive(Debug, Default)]
pub struct Restart(AtomicBool);

impl Restart {
    pub fn ask(&self) {
        self.0.store(true, Relaxed);
    }

    /// Whether a restart was asked since the last take.
    pub fn take(&self) -> bool {
        self.0.swap(false, Relaxed)
    }
}

/// One page of the gallery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParityPage {
    /// three.js's name for the page, the registry's key (`webgpu_water`, or a `webgl_*` page three draws only with
    /// WebGLRenderer, graded in the fork's WebGL column); the fork's own name for a scene three.js has no page for
    /// (`gltf_authored_shot`, `gltf_pointer_dusk`).
    pub page: &'static str,
    /// What the picker shows.
    pub title: &'static str,
    /// The three.js feature the page delivers, one line.
    pub feature: &'static str,
    /// The grader's verdict on the port: pixels over the limit of 100000, and where. For the fork's own scene,
    /// "no three.js page: " and what holds the feature to three.js instead.
    pub grade: &'static str,
    /// Whether the page reads three.js's examples (textures, models, environments).
    pub assets: bool,
    /// For a page three moves only under the user's controls: the camera path its film takes, said in the picker.
    /// It is the film's alone ([`three_rs_pages::Page::film`] between the film's frames); the graded frame, the still
    /// and the live tile never have it. `None` for a page that moves on its own.
    pub camera_path: Option<&'static str>,
}

#[path = "gallery_entries.rs"]
mod entries;
pub use entries::ENTRIES;

/// The entry for `page`, by its three.js name.
pub fn find(page: &str) -> Option<&'static ParityPage> {
    ENTRIES.iter().find(|e| e.page == page)
}

/// How long a scene plays after it opens or restarts, s.
pub const PLAY_S: f64 = 8.0;

/// A bounded run: the scene animates from `restart` for [`PLAY_S`], then rests on its last frame.
#[derive(Clone, Copy, Debug)]
pub struct PlaySpan {
    from: Instant,
}

impl PlaySpan {
    pub fn new(now: Instant) -> PlaySpan {
        PlaySpan { from: now }
    }

    /// Plays again from `now`.
    pub fn restart(&mut self, now: Instant) {
        self.from = now;
    }

    /// Whether the run is still on at `now`.
    pub fn playing(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.from).as_secs_f64() < PLAY_S
    }
}

#[cfg(feature = "gallery")]
pub use scene::{open, open_with, tile_page, ParityScene};
/// The fork's pages crate the gallery builds from, for a host that builds a page's variant ([`open_with`]).
#[cfg(feature = "gallery")]
pub use three_rs_pages as pages;

#[cfg(feature = "gallery")]
mod scene {
    use std::path::Path;
    use std::sync::atomic::Ordering::Relaxed;
    use std::sync::Arc;
    use std::time::Instant;

    use vulpine_gpui_surface::surface3d::{wgpu, Frame, Gpu, OwnFrame, OwnTarget, Scene3d, Wake};

    use super::{find, PlaySpan, Restart};
    use crate::Counters;

    /// One gallery page on a `surface3d` view: the fork's port of the page, built on the view's producer thread on the
    /// view's device.
    pub struct ParityScene {
        page: Box<dyn three_rs_pages::Page>,
        camera_path: bool,
        size: (u32, u32),
        play: PlaySpan,
        restart: Arc<Restart>,
        counters: Arc<Counters>,
    }

    /// Builds `page` on `gpu`'s device. `three_js` is the three.js checkout a page with assets reads them from (its
    /// root, holding `examples/`); a page with assets and no checkout is an error the host shows.
    pub fn open(
        gpu: &Gpu,
        page: &str,
        three_js: Option<&Path>,
        restart: Arc<Restart>,
        counters: Arc<Counters>,
    ) -> Result<ParityScene, String> {
        open_with(gpu, page, three_js, restart, counters, tile_page)
    }

    /// A gallery page as the tile opens it: the pages crate's [`three_rs_pages::build`], but `hud_chrome` on four
    /// samples with its fat strokes' alphaToCoverage on ([`three_rs_pages::hud_chrome_msaa`]), so the fat chrome's
    /// edges resolve smooth. Timed at 0.02 ms a frame median over the plain page (n 240, 800x500), under the
    /// 0.2 ms a smooth stroke was allowed.
    pub fn tile_page(page: &str) -> Option<Box<dyn three_rs_pages::Page>> {
        match page {
            "hud_chrome" => Some(three_rs_pages::hud_chrome_msaa(true)),
            _ => three_rs_pages::build(page),
        }
    }

    /// [`open`] with the page built by `build` (handed the page's name) instead of the pages crate's plain
    /// [`three_rs_pages::build`]: for a host that builds a variant of a gallery page the crate offers, such as a cost
    /// row's page with one feature off. The entry, its assets and the device adoption are `page`'s, as for [`open`].
    pub fn open_with(
        gpu: &Gpu,
        page: &str,
        three_js: Option<&Path>,
        restart: Arc<Restart>,
        counters: Arc<Counters>,
        build: impl FnOnce(&str) -> Option<Box<dyn three_rs_pages::Page>>,
    ) -> Result<ParityScene, String> {
        let entry = find(page).ok_or_else(|| format!("{page}: not in the parity gallery"))?;
        if entry.assets {
            let root = three_js.ok_or_else(|| {
                format!("{page} reads three.js's examples: name a three.js checkout (r187)")
            })?;
            if !root.join("examples").is_dir() {
                return Err(format!("{page}: no examples/ under {}", root.display()));
            }
            three_rs::testing::set_three_js_dir(Some(root.to_path_buf()));
        }
        let start = Instant::now();
        // the page's own `Renderer::new()` draws on the adopted device; the adoption is this thread's and ends here
        three_rs::renderer::adopt_device(
            gpu.adapter.clone(),
            gpu.device.clone(),
            gpu.queue.clone(),
        );
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let built = build(page);
        if let Some(e) = pollster::block_on(scope.pop()) {
            counters.errors.fetch_add(1, Relaxed);
            counters.note(format!("{page} build: {e}"));
        }
        three_rs::renderer::release_adopted_device();
        let page = built.ok_or_else(|| format!("{page}: the fork has no such page"))?;
        counters
            .build_ns
            .store(start.elapsed().as_nanos() as u64, Relaxed);
        counters.note(format!("{}: {}", entry.title, entry.grade));
        Ok(ParityScene {
            page,
            camera_path: entry.camera_path.is_some(),
            size: (0, 0),
            play: PlaySpan::new(Instant::now()),
            restart,
            counters,
        })
    }

    impl ParityScene {
        /// One frame of the page at `size`, into its canvas (the film's path: no drawable, the canvas read back).
        pub fn render(&mut self, size: (u32, u32)) {
            if self.size != size {
                self.size = size;
                self.page.resize(f64::from(size.0), f64::from(size.1));
            }
            self.page.animate();
        }

        /// The canvas as RGBA bytes (sRGB-encoded), after [`ParityScene::render`].
        pub fn pixels(&mut self) -> Option<(u32, u32, Vec<u8>)> {
            self.page.renderer().read_canvas_pixels().ok()
        }

        /// The canvas's half floats, four a texel (sRGB-encoded, values past 1 brighter than white), after
        /// [`ParityScene::render`], for a page that draws into a half-float canvas (three's `outputType:
        /// HalfFloatType`); `None` for the 8-bit canvas, whose bytes are [`ParityScene::pixels`]. [`ParityScene::pixels`]
        /// clips a half-float canvas as an 8-bit capture does.
        pub fn extended_pixels(&mut self) -> Option<(u32, u32, Vec<f32>)> {
            self.page.renderer().read_canvas_pixels_rgba16f().ok()
        }

        /// The page's renderer at a pixel ratio (a 2x still renders the same logical size at twice the pixels).
        pub fn set_pixel_ratio(&mut self, ratio: f64) {
            self.page.renderer().set_pixel_ratio(ratio);
            self.size = (0, 0);
        }

        /// The page's three.js name.
        pub fn name(&self) -> &'static str {
            self.page.name()
        }

        /// One step of `delta` seconds along the film's camera path, before the next [`ParityScene::render`]: only
        /// for an entry with a [`camera_path`](super::ParityPage::camera_path), whose page three moves only under the
        /// user's controls. A film calls it between frames; the still and the live tile never do. False when the
        /// entry has no path.
        pub fn film(&mut self, delta: f64) -> bool {
            self.camera_path && self.page.film(delta)
        }
    }

    impl ParityScene {
        /// One frame of the page at `size` inside the producer's error scope, timed, then `hand` on its renderer (the
        /// present into the drawable, or the canvas handed out); the wake is the play span's.
        fn frame<T>(
            &mut self,
            gpu: &Gpu,
            size: (u32, u32),
            hand: impl FnOnce(&mut three_rs::Renderer) -> Option<T>,
        ) -> (Option<T>, Wake) {
            let start = Instant::now();
            if self.restart.take() {
                self.play.restart(start);
            }
            let _quiet = gpu.submitting();
            let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
            self.render(size);
            let handed = hand(self.page.renderer());
            if let Some(e) = pollster::block_on(scope.pop())
                && self.counters.errors.fetch_add(1, Relaxed) < 3
            {
                self.counters.note(format!("validation: {e}"));
            }
            self.counters.drew(start.elapsed().as_nanos() as u64);
            let wake = if self.play.playing(Instant::now()) {
                Wake::Frame
            } else {
                Wake::Idle
            };
            (handed, wake)
        }
    }

    impl Scene3d for ParityScene {
        fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
            let (target, format) = (frame.target, frame.format);
            let (presented, wake) = self.frame(frame.gpu, frame.size, |renderer| {
                renderer.present(target, format).then_some(())
            });
            if presented.is_none() {
                self.counters.note("present: no canvas yet");
            }
            wake
        }

        /// The page's canvas itself, for a look to sample in place (three-rs's `Renderer::canvas_view`): no present
        /// blit into the look's texture.
        fn draw_own(&mut self, frame: &mut OwnFrame<'_>) -> Option<OwnTarget> {
            let (view, wake) = self.frame(frame.gpu, frame.size, |renderer| renderer.canvas_view());
            if view.is_none() {
                self.counters.note("canvas_view: no canvas yet");
            }
            view.map(|view| OwnTarget { view, wake })
        }
    }
}

#[cfg(test)]
#[path = "gallery_tests.rs"]
mod tests;
