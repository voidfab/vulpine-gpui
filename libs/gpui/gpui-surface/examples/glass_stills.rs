//! Frosted glass drawn headless through gpui-fast's Metal renderer at 2x, as PNGs: a conversation card over The Field
//! (the fox window's picture), with grain and without, beside the tint the card falls back to where nothing blurs; a
//! sheet over the Glyph's orb; and the frames each window asks for at rest (0 is the rule). Nothing on screen, nothing
//! audible.
//!
//! Builds only on the voidfab/gpui-fast `backdrop-blur` commit (the `backdrop-blur` feature):
//!
//! ```text
//! cargo run --release --manifest-path libs/gpui/gpui-surface/Cargo.toml --example glass_stills --features backdrop-blur \
//!     -- <out dir> <field.png> <orb.png>
//! ```
//!
//! `field.png` is a 2x frame of The Field, `orb.png` a 2x still of the orb (the orb window's blessed states).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    div, hsla, img, point, px, size, AnyWindowHandle, App, AppContext, Bounds, Context, FontWeight,
    HeadlessAppContext, IntoElement, ObjectFit, ParentElement, Render, RenderImage, Styled,
    StyledImage, TitlebarOptions, Window, WindowBounds, WindowOptions,
};
use vulpine_gpui_surface::glass::{backdrop_supported, frosted, Frost};

/// Where the glass sits and what it carries.
#[derive(Clone)]
struct Still {
    picture: Arc<RenderImage>,
    /// Window size, points.
    window: (f32, f32),
    frost: Frost,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Card,
    Sheet,
}

struct View(Still);

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let s = &self.0;
        let picture = img(s.picture.clone())
            .size_full()
            .object_fit(ObjectFit::Cover);
        let glass = match s.kind {
            Kind::Card => frosted(s.frost)
                .absolute()
                .left(px(24.))
                .top(px(40.))
                .w(px(250.))
                .rounded(px(12.))
                .border_1()
                .border_color(hsla(0., 0., 1., 0.35))
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(hsla(0., 0., 0.12, 0.75))
                        .child("VULPI · 07:42"),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(19.))
                        .text_color(hsla(0., 0., 0.08, 0.95))
                        .child("Light 1 is on and light 2 is dimmed to 30%."),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(hsla(0., 0., 0.12, 0.7))
                        .child("Say \"undo\" to put them back."),
                ),
            Kind::Sheet => frosted(s.frost)
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(s.window.1 * 0.42))
                .rounded_t(px(18.))
                .border_t_1()
                .border_color(hsla(0., 0., 1., 0.18))
                .p(px(14.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(hsla(0., 0., 1., 0.6))
                        .child("LISTENING"),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(17.))
                        .text_color(hsla(0., 0., 1., 0.95))
                        .child("Office lamp, warmer"),
                ),
        };
        // The orb's still is transparent around the orb: the overlay's dark ground under it.
        let ground = match s.kind {
            Kind::Card => hsla(0., 0., 0., 0.),
            Kind::Sheet => hsla(0.62, 0.3, 0.05, 1.),
        };
        div()
            .relative()
            .size_full()
            .bg(ground)
            .child(picture)
            .child(glass)
    }
}

/// A PNG as GPUI's image: BGRA, straight alpha.
fn picture(path: &Path) -> Arc<RenderImage> {
    let mut rgba = image::open(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .into_rgba8();
    for p in rgba.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
}

fn open(cx: &mut HeadlessAppContext, still: Still) -> AnyWindowHandle {
    let (w, h) = still.window;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(w), px(h)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some("glass".into()),
            ..Default::default()
        }),
        focus: false,
        show: false,
        ..Default::default()
    };
    let handle = cx
        .app
        .borrow_mut()
        .open_window(options, |_, cx: &mut App| cx.new(|_| View(still)))
        .expect("a headless window");
    handle.into()
}

fn draw(cx: &mut HeadlessAppContext, window: AnyWindowHandle) {
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.draw(cx).clear(cx))
        .expect("a draw");
    cx.run_until_parked();
}

/// Frames the window asks for after a draw: the next-frame callbacks GPUI holds (the Admin's rest gate).
fn frames_asked(cx: &mut HeadlessAppContext, window: AnyWindowHandle) -> usize {
    cx.update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().expect("an out dir"));
    let field = picture(Path::new(&args.next().expect("the field png")));
    let orb = picture(Path::new(&args.next().expect("the orb png")));
    std::fs::create_dir_all(&out).expect("the out dir");

    let text = Arc::new(gpui_apple::AppleTextSystem::new());
    let mut cx = HeadlessAppContext::with_platform(text, Arc::new(()), || {
        gpui_platform::current_headless_renderer()
    });

    // The fox window's picture under its header, points (field_stills' PICTURE); the orb still at one device pixel a
    // texel.
    let field_window = (418., 264.);
    // The orb's 2x still (148 points) shown at 200 points: the sheet has room for a line.
    let orb_window = (200., 200.);
    let tint_only = Frost {
        tint: Frost::PANEL.tint_for(false),
        radius: px(0.),
        ..Frost::PANEL
    };
    let stills = [
        (
            "field-card-grain",
            Still {
                picture: field.clone(),
                window: field_window,
                frost: Frost::PANEL,
                kind: Kind::Card,
            },
        ),
        (
            "field-card-no-grain",
            Still {
                picture: field.clone(),
                window: field_window,
                frost: Frost::PANEL.without_grain(),
                kind: Kind::Card,
            },
        ),
        (
            "field-card-tint-only",
            Still {
                picture: field.clone(),
                window: field_window,
                frost: tint_only,
                kind: Kind::Card,
            },
        ),
        (
            "orb-sheet",
            Still {
                picture: orb.clone(),
                window: orb_window,
                frost: Frost::SHEET,
                kind: Kind::Sheet,
            },
        ),
    ];
    for (name, still) in stills {
        let window = open(&mut cx, still);
        let supported = cx
            .update_window(window, |_, window, _| backdrop_supported(window))
            .expect("the window");
        // Settle (the first draws lay text out), then the rest count: three draws, each followed by the callbacks it
        // left for the next frame.
        for _ in 0..2 {
            draw(&mut cx, window);
            frames_asked(&mut cx, window);
        }
        let mut asked = 0;
        for _ in 0..3 {
            draw(&mut cx, window);
            asked += frames_asked(&mut cx, window);
        }
        let shot = cx.capture_screenshot(window).expect("a capture");
        let path = out.join(format!("{name}.png"));
        shot.save(&path).expect("a png");
        if name == "field-card-grain" {
            // The card's top-left corner (24, 40 points: 48, 80 device pixels) at 4x, nearest neighbour: the edge is
            // the composite's, one antialiased pixel, no halo.
            let corner = image::imageops::crop_imm(&shot, 40, 72, 40, 40).to_image();
            let corner =
                image::imageops::resize(&corner, 160, 160, image::imageops::FilterType::Nearest);
            corner
                .save(out.join("field-card-corner-x4.png"))
                .expect("a png");
        }
        println!(
            "STILL {} {}x{} backdrop_supported={supported} frames_asked_at_rest={asked}",
            path.display(),
            shot.width(),
            shot.height()
        );
    }
}
