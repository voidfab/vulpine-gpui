//! An in-frame chart view in a headless window (the native gate's Metal renderer, scale 2), in the place the fork's
//! own test proves the painter: a rounded card in row 0 of a `list` scrolled 40 px under a
//! header, a badge painted after the view and a deferred popover over both.
//!
//! - The picture is the surface3d chart's picture: the same chart drawn by `surface3d::offscreen` on a wgpu device
//!   of its own matches it pixel for pixel where nothing covers or clips it.
//! - It is clipped by the list (the header shows where row 0 is scrolled under it) and by the card's rounded corner
//!   (the list's ground shows there), and covered by the badge and the popover.
//! - It is drawn once per change: a second frame composites it again without drawing it; a new snapshot draws it.

use std::sync::Arc;

use gpui::{
    anchored, deferred, div, list, point, px, rgb, AnyElement, AppContext, Context, IntoElement,
    ListAlignment, ListOffset, ListState, ParentElement, Render, Styled, Window,
};
use image::RgbaImage;

use crate::gpu_view::{gpu_view, GpuView};
use crate::view3d::chart::{ChartBody, ChartScene, PlotColors, Tiling, Unveil};
use crate::view3d::chart_frame::{ChartContent, ChartPicture};
use vulpine_gpui_surface::offscreen;
use vulpine_gpui_surface::{Gpu, FORMAT};

const WINDOW: (f32, f32) = (480.0, 420.0);
const HEADER_H: f32 = 60.0;
const LIST_X: f32 = 20.0;
const ROW_H: f32 = 140.0;
const ROW_PAD: f32 = 10.0;
const SCROLLED: f32 = 40.0;
const RADIUS: f32 = 18.0;
/// The card in window px (x, y, w, h): row 0 starts SCROLLED above the list's top.
const CARD: (f32, f32, f32, f32) = (
    LIST_X + ROW_PAD,
    HEADER_H - SCROLLED + ROW_PAD,
    WINDOW.0 - 2.0 * (LIST_X + ROW_PAD),
    ROW_H - 2.0 * ROW_PAD,
);
const BADGE: (f32, f32, f32, f32) = (370.0, 80.0, 60.0, 30.0);
const POPOVER: (f32, f32, f32, f32) = (80.0, 95.0, 160.0, 70.0);
const GROUND: u32 = 0x10141c;
const HEADER: u32 = 0x2a3550;
const BADGE_BG: u32 = 0xf2c230;
const POPOVER_BG: u32 = 0x3fd28a;
const SCALE: f32 = 2.0;

fn picture(shift: f32) -> ChartPicture {
    let (rows, cols) = (4, 12);
    let values = (0..rows * cols)
        .map(|i| ((i as f32 * 0.37 + shift).sin() * 0.5 + 0.5).clamp(0.0, 1.0))
        .collect();
    ChartPicture {
        chart: ChartBody::Heatmap {
            rows,
            cols,
            values,
            peak: Some(17),
        },
        palette: PlotColors {
            ground: PlotColors::rgb(0x131416),
            grid: PlotColors::rgb(0x25272b),
            ink: PlotColors::rgb(0xeceef1),
            quiet: PlotColors::rgb(0x9b9fa8),
            cool: PlotColors::rgb(0x6aa8ff),
            mild: PlotColors::rgb(0x5ee0ac),
            warm: PlotColors::rgb(0xff7468),
            empty: PlotColors::rgb(0x2d3035),
            heat: PlotColors::rgb(0x5ee0ac),
            mark: PlotColors::rgb(0x3a3d43),
            series: [PlotColors::rgb(0x5ee0ac); 6],
        },
        shape: Tiling::default(),
        intro: 1.0,
    }
}

struct Scene {
    list: ListState,
    view: GpuView<ChartPicture>,
    picture: ChartPicture,
}

fn row(ix: usize, scene: &Scene) -> AnyElement {
    let card = div()
        .relative()
        .size_full()
        .rounded(px(RADIUS))
        .overflow_hidden()
        .bg(rgb(0x1d2433));
    let card = if ix == 0 {
        card.child(gpu_view(&scene.view, Arc::new(scene.picture.clone())).size_full())
            .child(
                div()
                    .absolute()
                    .left(px(BADGE.0 - CARD.0))
                    .top(px(BADGE.1 - CARD.1))
                    .w(px(BADGE.2))
                    .h(px(BADGE.3))
                    .bg(rgb(BADGE_BG)),
            )
    } else {
        card
    };
    div()
        .h(px(ROW_H))
        .w_full()
        .p(px(ROW_PAD))
        .child(card)
        .into_any_element()
}

impl Render for Scene {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        div()
            .size_full()
            .bg(rgb(GROUND))
            .child(div().h(px(HEADER_H)).w_full().bg(rgb(HEADER)))
            .child(
                div().px(px(LIST_X)).h(px(WINDOW.1 - HEADER_H)).child(
                    list(self.list.clone(), move |ix, _, cx| {
                        this.upgrade()
                            .map(|scene| row(ix, scene.read(cx)))
                            .unwrap_or_else(|| div().into_any_element())
                    })
                    .size_full(),
                ),
            )
            .child(deferred(
                anchored()
                    .position(point(px(POPOVER.0), px(POPOVER.1)))
                    .child(
                        div()
                            .w(px(POPOVER.2))
                            .h(px(POPOVER.3))
                            .rounded(px(8.0))
                            .bg(rgb(POPOVER_BG)),
                    ),
            ))
    }
}

fn at(image: &RgbaImage, x: f32, y: f32) -> [u8; 3] {
    let p = image.get_pixel((x * SCALE) as u32, (y * SCALE) as u32).0;
    [p[0], p[1], p[2]]
}

fn near(p: [u8; 3], hex: u32) -> bool {
    let want = [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8];
    (0..3).all(|i| p[i].abs_diff(want[i]) <= 6)
}

#[test]
fn an_in_frame_chart_is_the_charts_picture_clipped_covered_and_drawn_once() {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open("gpu view", WINDOW.0, WINDOW.1, |window, cx| {
            let view = GpuView::register(window, ChartContent::default()).expect("registers");
            let list = ListState::new(4, ListAlignment::Top, px(200.0));
            list.scroll_to(ListOffset {
                item_ix: 0,
                offset_in_item: px(SCROLLED),
            });
            cx.new(|_| Scene {
                list,
                view,
                picture: picture(0.0),
            })
        })
        .expect("opens headless");
    let window = handle.into();
    // The headless renderer draws a frame for each capture: two frames of the same snapshot.
    let shot = gate.capture(window).expect("capture");
    gate.capture(window).expect("a second frame");
    let view = gate
        .app()
        .update(|cx| handle.read_with(cx, |scene, _| scene.view.clone()))
        .expect("the scene");
    let report = view.report();
    assert_eq!(view.take_error(), None);
    assert_eq!(report.renders, 1, "drawn once for two frames: {report:?}");
    assert_eq!(report.composites, 2, "composited each frame: {report:?}");
    assert!(
        report.rounded >= 1,
        "inside the card's rounded clip: {report:?}"
    );

    // The surface3d chart's own picture of the same chart, at the card's size in device pixels.
    let size = ((CARD.2 * SCALE) as u32, (CARD.3 * SCALE) as u32);
    let gpu = Gpu::headless().expect("a Metal device");
    let p = picture(0.0);
    let mut scene = ChartScene::new(&gpu, FORMAT, p.chart, p.palette, p.shape, Unveil::Still);
    let expected = offscreen::render(&gpu, &mut scene, size, SCALE, 0.0).expect("offscreen");
    // Where nothing covers or clips the card: right of the popover, left of the badge, under the header's edge.
    let (mut compared, mut worst) = (0u32, 0u8);
    for y in ((HEADER_H + 4.0) as u32 * 2)..((CARD.1 + CARD.3 - 6.0) as u32 * 2) {
        for x in ((POPOVER.0 + POPOVER.2 + 6.0) as u32 * 2)..((BADGE.0 - 6.0) as u32 * 2) {
            let got = shot.get_pixel(x, y).0;
            let want = expected.pixel(x - (CARD.0 * SCALE) as u32, y - (CARD.1 * SCALE) as u32);
            worst = worst.max((0..3).map(|i| got[i].abs_diff(want[i])).max().unwrap_or(0));
            compared += 1;
        }
    }
    eprintln!(
        "gpu_view: {compared} px against surface3d's picture, worst channel {worst}; {report:?}"
    );
    assert!(compared > 20_000, "{compared}");
    assert!(
        worst <= 2,
        "the in-frame picture is the chart's picture (worst channel {worst})"
    );

    let header = at(&shot, 250.0, HEADER_H - 8.0);
    assert!(
        near(header, HEADER),
        "row 0 under the header shows the header: {header:?}"
    );
    let corner = at(&shot, CARD.0 + 2.0, CARD.1 + CARD.3 - 2.0);
    assert!(
        near(corner, GROUND),
        "the card's rounded corner shows the list's ground: {corner:?}"
    );
    let badge = at(&shot, BADGE.0 + 30.0, BADGE.1 + 15.0);
    assert!(
        near(badge, BADGE_BG),
        "the badge covers the view: {badge:?}"
    );
    let popover = at(&shot, POPOVER.0 + 80.0, POPOVER.1 + 30.0);
    assert!(
        near(popover, POPOVER_BG),
        "the popover covers the view: {popover:?}"
    );

    // A new snapshot draws the picture again; the same one never does.
    gate.app()
        .update(|cx| {
            handle.update(cx, |scene, _, cx| {
                scene.picture = picture(1.0);
                cx.notify();
            })
        })
        .expect("updates");
    gate.draw(window).expect("draws");
    gate.capture(window).expect("a third frame");
    gate.capture(window).expect("a fourth frame");
    let after = view.report();
    assert_eq!(after.renders, 2, "a new snapshot is drawn once: {after:?}");
    assert_eq!(after.composites, report.composites + 2, "{after:?}");
}

/// What one in-frame chart costs the GPU when its picture changes (the content draw; every other frame is one
/// textured quad in GPUI's pass): the median of 20 draws at the card's size, each on a command buffer of its own.
#[test]
fn an_in_frame_charts_draw_costs_well_under_a_millisecond_of_gpu() {
    use crate::gpu_view::{Content, MetalTarget};
    use gpui_apple::metal;
    use metal::foreign_types::ForeignTypeRef;

    let Some(device) = metal::Device::system_default() else {
        eprintln!("no Metal device: skipped");
        return;
    };
    let queue = device.new_command_queue();
    let size = [(CARD.2 * SCALE) as u32, (CARD.3 * SCALE) as u32];
    let descriptor = metal::TextureDescriptor::new();
    descriptor.set_pixel_format(metal::MTLPixelFormat::BGRA8Unorm);
    descriptor.set_width(u64::from(size[0]));
    descriptor.set_height(u64::from(size[1]));
    descriptor.set_storage_mode(metal::MTLStorageMode::Private);
    descriptor.set_usage(metal::MTLTextureUsage::RenderTarget | metal::MTLTextureUsage::ShaderRead);
    let texture = device.new_texture(&descriptor);
    let mut content = ChartContent::default();
    let mut ms = Vec::new();
    for n in 0..21 {
        let commands = queue.new_command_buffer();
        let mut frame = MetalTarget {
            device: &device,
            command_buffer: commands,
            texture: &texture,
            format: metal::MTLPixelFormat::BGRA8Unorm,
            size,
            scale: SCALE,
        };
        content
            .render(&mut frame, &picture(n as f32))
            .expect("draws");
        commands.commit();
        commands.wait_until_completed();
        // SAFETY: GPUStartTime and GPUEndTime are CFTimeInterval properties of a completed MTLCommandBuffer.
        let (start, end): (f64, f64) = unsafe {
            let buffer = &*commands.as_ptr().cast::<objc2::runtime::AnyObject>();
            (
                objc2::msg_send![buffer, GPUStartTime],
                objc2::msg_send![buffer, GPUEndTime],
            )
        };
        // the first draw compiles the pipeline
        if n > 0 {
            ms.push((end - start) * 1000.0);
        }
    }
    ms.sort_by(f64::total_cmp);
    let median = ms[ms.len() / 2];
    eprintln!(
        "gpu_view chart {}x{} px: content draw GPU median {median:.3} ms, max {:.3} ms over {} draws",
        size[0],
        size[1],
        ms[ms.len() - 1],
        ms.len()
    );
    assert_eq!(content.drawn, 21);
    assert!(median < 1.0, "{median} ms");
}
