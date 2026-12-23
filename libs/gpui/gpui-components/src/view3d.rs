//! A 3D view in one call: [`View3d`] opens the engine's surface (`vulpine_gpui_surface::Surface3d`: wgpu on GPUI's own
//! MTLDevice, presented into a CAMetalLayer on gpui-fast's composition surface, frames woken by the scene) and gives it
//! the kit's labeled element, so a window draws a scene with one `open` and one `element`. Core types keep their engine
//! identity. The parts a view's scene draws with sit beside it: the quality ladder and the low-power rule, FSR1, labels
//! and sharp labels, mesh paths, the vello layer, the in-frame programs and charts, gain maps, the cross-queue handoff
//! and a script visual's `prims`.
//!
//! The kit's `surface3d` until then. Only the engine owns that name (the library boundary's `[module-names]`); the
//! visual.v1 shader host (`shadertoy`) left for the app edge, beside its only compiler. The
//! scenes live in libs/gpui/gpui-scene3d-scenes, the avatar contract and the VRM and Meshy scenes to
//! libs/gpui/gpui-scene3d-gltf-vrm, Live2D and the 2D puppet to libs/gpui/gpui-scene3d-live2d and the webcam
//! (`face_in`) to the app edge.

// The engine's core types (the device, the frame, the scene trait, the waker) and the off-screen render
// (`vulpine_gpui_surface::offscreen`) are vulpine-gpui-surface's, and the post passes, their shader cache and their
// test cards the looks crate's (`vulpine_gpui_looks::passes`): callers name those crates (retired the old paths here).
use vulpine_gpui_surface::{
    input, profile, wgpu, Alignment, Fault, FrameWaker, Gpu, Options, OutputColor, Scene3d, Stats,
    Surface3dError,
};

pub mod arrival;
pub mod chart;
pub mod chart_frame;
pub mod chart_morph;
// The camera's framing is the renderers layer's core (`vulpine_gpui_scene3d::camera`).
pub mod gainmap;
#[cfg(target_os = "macos")]
pub mod gainmap_file;
pub mod handoff;
pub mod labels;
pub mod mesh_paths;
#[cfg(feature = "visual")]
pub mod prims;
pub use crate::program_frame;
pub mod quality;
pub mod reflected;
pub mod sharp_labels;
pub mod sharpness;
mod slug;
pub mod spectral_wake;
pub mod upscale;
#[doc(hidden)]
pub mod upscale_gate;
#[cfg(feature = "vello")]
pub mod vello_layer;

#[cfg(test)]
mod device_loss_tests;
#[cfg(test)]
mod handoff_tests;
#[cfg(test)]
mod quality_tests;
#[cfg(test)]
mod upscale_tests;
#[cfg(all(test, feature = "visual"))]
mod visual_tests;

// Preserve the identical opaque type in the existing ImageIO/CoreGraphics
// declaration without exposing the engine's host implementation.
mod host {
    pub(super) use vulpine_gpui_surface::CGColorSpace;
}

use std::sync::Arc;

use gpui::{ElementId, ParentElement, Role, Window};

use crate::a11y::{labeled, Name, Node};

/// The engine's surface with the kit's labeled element (a 3D view in one call).
/// The inner engine owns producer-before-host drop order and native resources.
pub struct View3d(vulpine_gpui_surface::Surface3d);

impl View3d {
    pub fn open<S: Scene3d + Send>(
        window: &mut Window,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S,
    ) -> Result<Self, Surface3dError> {
        vulpine_gpui_surface::Surface3d::open(window, build).map(Self)
    }

    pub fn open_with_options<S: Scene3d + Send>(
        window: &mut Window,
        options: Options,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S,
    ) -> Result<Self, Surface3dError> {
        vulpine_gpui_surface::Surface3d::open_with_options(window, options, build).map(Self)
    }

    pub fn open_with<S: Scene3d + Send>(
        window: &mut Window,
        gpu: Arc<Gpu>,
        options: Options,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S,
    ) -> Result<Self, Surface3dError> {
        vulpine_gpui_surface::Surface3d::open_with(window, gpu, options, build).map(Self)
    }

    pub fn open_on_producer<S: Scene3d>(
        window: &mut Window,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S + Send + 'static,
    ) -> Result<Self, Surface3dError> {
        vulpine_gpui_surface::Surface3d::open_on_producer(window, build).map(Self)
    }

    pub fn open_on_producer_with<S: Scene3d>(
        window: &mut Window,
        gpu: Arc<Gpu>,
        options: Options,
        build: impl FnOnce(&Gpu, wgpu::TextureFormat) -> S + Send + 'static,
    ) -> Result<Self, Surface3dError> {
        vulpine_gpui_surface::Surface3d::open_on_producer_with(window, gpu, options, build)
            .map(Self)
    }

    pub fn element(&self, id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
        labeled(id, Role::Image, name).child(self.0.layout_canvas(false))
    }

    pub fn clipped_element(&self, id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
        labeled(id, Role::Image, name).child(self.0.layout_canvas(true))
    }

    pub fn laid_out(&self) -> u64 {
        self.0.laid_out()
    }

    pub fn hide(&self) {
        self.0.hide();
    }

    pub fn shown(&self) -> bool {
        self.0.shown()
    }

    pub fn request_frame(&self) {
        self.0.request_frame();
    }

    pub fn waker(&self) -> FrameWaker {
        self.0.waker()
    }

    pub fn gpu(&self) -> &Arc<Gpu> {
        self.0.gpu()
    }

    pub fn current_gpu(&self) -> Arc<Gpu> {
        self.0.current_gpu()
    }

    pub fn stats(&self) -> Stats {
        self.0.stats()
    }

    pub fn pass_profile(&self) -> Option<profile::FrameProfile> {
        self.0.pass_profile()
    }

    pub fn inject(&self, fault: Fault) {
        self.0.inject(fault);
    }

    pub fn alignment(&self) -> Option<Alignment> {
        self.0.alignment()
    }

    pub fn output_color(&self) -> OutputColor {
        self.0.output_color()
    }

    pub fn route_input(
        &self,
        window: &mut Window,
        input: &input::Input,
    ) -> Result<(), Surface3dError> {
        self.0.route_input(window, input)
    }

    pub fn element_bounds(&self) -> Option<([f32; 4], f32)> {
        self.0.element_bounds()
    }

    pub fn remove(self, window: &mut Window) {
        self.0.remove(window);
    }
}
