//! Surface fidelity, drawn headless on Metal at 2x. The stills and the reel are for the eye (no baseline, no verdict);
//! the one ungated check is that every capture draws.
//!
//! - **Hairlines** (`hairline_stills`): one control set (a lit button, a field, a card) as a display at 1x, 150 % and
//!   2x gives it device pixels (the 2x renderer drawing every length times `scale / 2`), with today's 1 px border beside
//!   vulpine-gpui-surface's `hairline`, and each control's corner magnified four times.
//! - **A theme from one colour** (`seed_stills`): the kit gallery (the Admin's buttons, rows, chips and card)
//!   in the roles `vulpine_gpui_looks::palette::seed` grows from a blue, an orange and a green seed, light and dark, at contrast 0
//!   and 1 (`Theme::seeded`), beside today's Slate.
//! - **The system's look** (`system_look_stills`): a frosted panel over a busy picture as `SystemLook` tints it
//!   under each icon style (Default, Clear, Tinted with a blue accent) and under Reduce Transparency, beside today's one
//!   fixed glass.
//! - **The blur law** (`frost_stills`, `frost_reel`): an Admin-style side panel and a conversation drawer
//!   frosted at radius 12, 24, 48 and 96, and a reel sweeping the radius from 0 to 96. The pinned renderer saturates at
//!   25 device px (12.5 here); a build on the blur-law fork patch grows all the way. The same test films either.
//!
//! Run by name, `--ignored`, with `VULPINE_NATIVE_GATE_OUT` naming the output folder (else `.t/native-gate`).

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use vulpine_gpui_components::gallery::Gallery;
use vulpine_gpui_components::gpui::{
    div, hsla, px, rgb, AnyView, AnyWindowHandle, AppContext, BoxShadow, Context, Entity,
    FontWeight, IntoElement, ParentElement, Pixels, Render, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::theme::{self, Theme};
use vulpine_gpui_gate::capture::{
    downscale, save_png, side_by_side, stack, Flow, LabelStyle, Options, Reel, Scale, Timeline,
    Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_looks::palette::seed::{scheme, Seed};
use vulpine_gpui_surface::glass::{frosted, Frost};
use vulpine_gpui_surface::hairline::{self, LIGHTING};
use vulpine_gpui_surface::system_look::{IconAppearanceToken, SystemLook};

const SHEET: [u8; 4] = [40, 44, 52, 255];

/// The kit's switches are process-wide: one test at a time.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn dir(name: &str) -> std::path::PathBuf {
    let dir = out_dir(Path::new(env!("CARGO_MANIFEST_DIR")), name);
    std::fs::create_dir_all(&dir).expect("the stills folder");
    eprintln!("surface {name}: {}", dir.display());
    dir
}

fn open<V: Render + 'static>(
    gate: &mut Headless,
    size: (f32, f32),
    make: impl FnOnce() -> V,
) -> (AnyWindowHandle, Entity<V>) {
    let mut out = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · surface", size.0, size.1, |window, cx| {
            let v = cx.new(|_| make());
            out = Some(v.clone());
            cx.new(|cx| Root::new(AnyView::from(v), window, cx))
        })
        .expect("the stage opens headless");
    (handle.into(), out.expect("the view"))
}

fn shot<V: Render + 'static>(size: (f32, f32), make: impl FnOnce() -> V) -> image::RgbaImage {
    let mut gate = support::headless();
    let (window, _) = open(&mut gate, size, make);
    gate.draw(window).expect("draws");
    gate.capture(window).expect("captures")
}

/// `image` four times larger, pixel for pixel (no smoothing), from the `w` x `h` crop at `(x, y)`.
fn magnify(image: &image::RgbaImage, x: u32, y: u32, w: u32, h: u32) -> image::RgbaImage {
    let mut out = image::RgbaImage::new(w * 4, h * 4);
    for (ox, oy, p) in out.enumerate_pixels_mut() {
        let (sx, sy) = (x + ox / 4, y + oy / 4);
        *p = if sx < image.width() && sy < image.height() {
            *image.get_pixel(sx, sy)
        } else {
            image::Rgba(SHEET)
        };
    }
    out
}

// ------------------------------------------------------------------------------------------------ hairlines

/// The control set, every length times `zoom` (a display at `2 * zoom` scale), its borders today's 1 px or a hairline.
struct Controls {
    zoom: f32,
    hair: bool,
}

impl Controls {
    fn edge(&self) -> Pixels {
        if self.hair {
            // One device pixel at the emulated scale, drawn on the 2x renderer.
            hairline::device_pixel(self.zoom * 2.) * self.zoom
        } else {
            px(self.zoom)
        }
    }
}

impl Render for Controls {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let z = self.zoom;
        let edge = self.edge();
        let white = |a: f32| hsla(0., 0., 1., a);
        let l = LIGHTING;
        let button = div()
            .relative()
            .px(px(14. * z))
            .py(px(6. * z))
            .rounded(px(8. * z))
            .border(edge)
            .border_color(white(l.edge_high))
            .bg(white(l.fill_rest))
            .shadow(vec![BoxShadow::new(
                px(0.),
                px(l.shadow_drop * z),
                hsla(0., 0., 0., l.shadow_alpha),
            )
            .blur_radius(px(l.shadow_blur * z))])
            .text_size(px(12. * z))
            .text_color(rgb(0x00e8_eaed))
            .child(hairline::top_light(
                px(8. * z),
                edge,
                white(l.light_on_clear_high),
            ))
            .child("Reconnect");
        let field = div()
            .w(px(150. * z))
            .px(px(10. * z))
            .py(px(6. * z))
            .rounded(px(6. * z))
            .border(edge)
            .border_color(white(0.16))
            .bg(hsla(0., 0., 0., 0.25))
            .text_size(px(12. * z))
            .text_color(rgb(0x009a_a0a6))
            .child("host-1:7444");
        let card = div()
            .w(px(170. * z))
            .p(px(10. * z))
            .rounded(px(12. * z))
            .border(edge)
            .border_color(white(l.edge_low))
            .bg(rgb(0x001e_2024))
            .flex()
            .flex_col()
            .gap(px(4. * z))
            .child(
                div()
                    .text_size(px(10. * z))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(0x009a_a0a6))
                    .child("GATEWAY"),
            )
            .child(
                div()
                    .pt(px(4. * z))
                    .border_t(edge)
                    .border_color(white(0.10))
                    .text_size(px(12. * z))
                    .text_color(rgb(0x00e8_eaed))
                    .child("3 turns · 1 tool"),
            );
        div()
            .size_full()
            .bg(rgb(0x0016_181c))
            .p(px(16. * z))
            .flex()
            .items_start()
            .gap(px(16. * z))
            .child(button)
            .child(field)
            .child(card)
    }
}

#[test]
#[ignore = "writes the stills; run by name"]
fn hairline_stills() {
    let _serial = serial();
    let dir = dir("surface-hairline");
    let mut rows = Vec::new();
    for (scale, label) in [(1.0f32, "1x"), (1.5, "150pc"), (2.0, "2x")] {
        let zoom = scale / 2.;
        let size = (560. * zoom, 110. * zoom);
        let today = shot(size, || Controls { zoom, hair: false });
        let new = shot(size, || Controls { zoom, hair: true });
        let pair = side_by_side(
            &[
                (&format!("{label} 1 px"), &today),
                (&format!("{label} hairline"), &new),
            ],
            12,
            SHEET,
            LabelStyle::default(),
        );
        save_png(&dir, &format!("hairline-{label}.png"), &pair).expect("writes");
        // The button's top-left corner, four times larger: 1 px smears over a row and a half at 150 %, the hairline
        // lands on one.
        let corner = (16. * zoom * 2.) as u32;
        let crop = |img: &image::RgbaImage| magnify(img, corner - 4, corner - 4, 48, 28);
        let zoomed = side_by_side(
            &[
                (&format!("{label} 1 px x4"), &crop(&today)),
                (&format!("{label} hairline x4"), &crop(&new)),
            ],
            12,
            SHEET,
            LabelStyle::default(),
        );
        save_png(&dir, &format!("hairline-{label}-corner-x4.png"), &zoomed).expect("writes");
        rows.push(pair);
        rows.push(zoomed);
    }
    save_png(&dir, "hairline-sheet.png", &stack(&rows, false, 16, SHEET)).expect("writes");
}

// ------------------------------------------------------------------------------------------------ a theme from one colour

#[test]
#[ignore = "writes the stills; run by name"]
fn seed_stills() {
    let _serial = serial();
    let dir = dir("surface-seed");
    let size = (640., 420.);
    let draw = |theme: Option<&Theme>| {
        theme::set_active(theme);
        let image = shot(size, || Gallery::new(None));
        theme::set_active(None);
        downscale(&image, 2)
    };
    let today = draw(None);
    save_png(&dir, "seed-today-slate.png", &today).expect("writes");
    let mut rows = Vec::new();
    for (name, rgb) in [
        ("blue", 0x2f6fde),
        ("orange", 0xe8742c),
        ("green", 0x2e9e5b),
    ] {
        let mut cells = Vec::new();
        for (dark, side) in [(false, "light"), (true, "dark")] {
            for contrast in [0.0f32, 1.0] {
                let palette = scheme(&Seed::new(rgb).dark(dark).contrast(contrast));
                let theme = Theme::slate().seeded(&palette);
                let image = draw(Some(&theme));
                let label = format!("{name} {side} c{contrast}");
                save_png(&dir, &format!("seed-{name}-{side}-c{contrast}.png"), &image)
                    .expect("writes");
                cells.push((label, image));
            }
        }
        let refs: Vec<(&str, &image::RgbaImage)> =
            cells.iter().map(|(l, i)| (l.as_str(), i)).collect();
        rows.push(side_by_side(&refs, 10, SHEET, LabelStyle::default()));
    }
    let sheet = stack(&rows, false, 14, SHEET);
    save_png(&dir, "seed-sheet.png", &sheet).expect("writes");
    let pair = side_by_side(
        &[("today", &today), ("blue dark c0", &rows_cell(&dir))],
        12,
        SHEET,
        LabelStyle::default(),
    );
    save_png(&dir, "seed-today-vs-blue-dark.png", &pair).expect("writes");
}

fn rows_cell(dir: &Path) -> image::RgbaImage {
    vulpine_gpui_gate::capture::decode_png(
        &std::fs::read(dir.join("seed-blue-dark-c0.png")).expect("reads"),
    )
    .expect("decodes")
}

// ------------------------------------------------------------------------------------------------ the glass stage

/// A busy picture (bands of colour and large words), with frosted panels over it.
struct Stage {
    panels: Vec<(String, Frost)>,
    /// Side panel and drawer (the blur law's stage) instead of a row of cards.
    layout_panels: bool,
}

fn backdrop(wide: bool) -> vulpine_gpui_components::gpui::Div {
    let colors = [
        0x00ff_7a3d,
        0x002f_6fde,
        0x00f4_d35e,
        0x002e_9e5b,
        0x00e2_3d6d,
        0x00ff_ffff,
        0x0014_1820,
    ];
    let mut stripes = div().absolute().top_0().left_0().size_full().flex();
    for (i, c) in colors
        .iter()
        .cycle()
        .take(if wide { 24 } else { 14 })
        .enumerate()
    {
        stripes = stripes.child(
            div()
                .h_full()
                .w(px(if i % 2 == 0 { 34. } else { 22. }))
                .bg(rgb(*c)),
        );
    }
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(rgb(0x0014_1820))
        .child(stripes)
        .child(
            div()
                .absolute()
                .top(px(40.))
                .left(px(20.))
                .text_size(px(64.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0x0000_0000))
                .child("VULPINE 07:42"),
        )
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let words = |text: String, light: bool| {
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if light {
                    hsla(0., 0., 0.08, 0.95)
                } else {
                    hsla(0., 0., 0.97, 0.95)
                })
                .child(text)
        };
        let mut root = div()
            .size_full()
            .relative()
            .child(backdrop(!self.layout_panels));
        if self.layout_panels {
            let (label, frost) = self.panels[0].clone();
            root = root
                .child(
                    frosted(frost)
                        .absolute()
                        .top(px(8.))
                        .left(px(8.))
                        .bottom(px(8.))
                        .w(px(180.))
                        .rounded(px(12.))
                        .p(px(12.))
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(words(label.clone(), false))
                        .child(words("Home".into(), false))
                        .child(words("Fleet".into(), false))
                        .child(words("Health".into(), false)),
                )
                .child(
                    frosted(frost)
                        .absolute()
                        .left(px(200.))
                        .right(px(8.))
                        .bottom(px(8.))
                        .h(px(110.))
                        .rounded(px(14.))
                        .p(px(12.))
                        .child(words(
                            "Light 1 is on and light 2 is dimmed to 30%.".into(),
                            false,
                        )),
                );
        } else {
            let mut row = div()
                .absolute()
                .top(px(130.))
                .left(px(12.))
                .flex()
                .gap(px(10.));
            for (label, frost) in &self.panels {
                row = row.child(
                    frosted(*frost)
                        .w(px(150.))
                        .h(px(120.))
                        .rounded(px(12.))
                        .p(px(10.))
                        .child(words(
                            label.clone(),
                            frost.tint.l > 0.5 && frost.tint.a > 0.5,
                        )),
                );
            }
            root = root.child(row);
        }
        root
    }
}

#[test]
#[ignore = "writes the stills; run by name"]
fn system_look_stills() {
    let _serial = serial();
    let dir = dir("surface-system-look");
    let size = (660., 300.);
    let base = Frost::SHEET;
    let accent = hsla(211. / 360., 1., 0.5, 1.);
    let looks = [
        ("Default", SystemLook::default()),
        (
            "Clear",
            SystemLook::from_token(Some(IconAppearanceToken::ClearDark), Some(accent), false),
        ),
        (
            "Tinted",
            SystemLook::from_token(Some(IconAppearanceToken::TintedDark), Some(accent), false),
        ),
        (
            "Reduce Transparency",
            SystemLook::from_token(None, None, true),
        ),
    ];
    let today: Vec<(String, Frost)> = looks.iter().map(|(n, _)| (n.to_string(), base)).collect();
    let new: Vec<(String, Frost)> = looks
        .iter()
        .map(|(n, look)| {
            (
                n.to_string(),
                Frost {
                    tint: look.panel_tint(base.tint),
                    ..base
                },
            )
        })
        .collect();
    let today = shot(size, || Stage {
        panels: today,
        layout_panels: false,
    });
    let new = shot(size, || Stage {
        panels: new,
        layout_panels: false,
    });
    save_png(&dir, "system-look-today.png", &today).expect("writes");
    save_png(&dir, "system-look-new.png", &new).expect("writes");
    let pair = side_by_side(
        &[("today: one glass", &today), ("new: SystemLook", &new)],
        12,
        SHEET,
        LabelStyle::default(),
    );
    save_png(&dir, "system-look-pair.png", &pair).expect("writes");
}

// ------------------------------------------------------------------------------------------------ the blur law

fn frost_at(radius: f32) -> Frost {
    Frost {
        radius: px(radius),
        ..Frost::SHEET
    }
}

#[test]
#[ignore = "writes the stills; run by name"]
fn frost_stills() {
    let _serial = serial();
    let dir = dir("surface-frost");
    let size = (640., 360.);
    let mut cells = Vec::new();
    for radius in [12.0f32, 24., 48., 96.] {
        let image = shot(size, || Stage {
            panels: vec![(format!("radius {radius}"), frost_at(radius))],
            layout_panels: true,
        });
        save_png(&dir, &format!("frost-r{radius}.png"), &image).expect("writes");
        cells.push((format!("radius {radius}"), downscale(&image, 2)));
    }
    let refs: Vec<(&str, &image::RgbaImage)> = cells.iter().map(|(l, i)| (l.as_str(), i)).collect();
    let top = side_by_side(&refs[..2], 10, SHEET, LabelStyle::default());
    let bottom = side_by_side(&refs[2..], 10, SHEET, LabelStyle::default());
    save_png(
        &dir,
        "frost-sheet.png",
        &stack(&[top, bottom], false, 10, SHEET),
    )
    .expect("writes");
}

#[test]
#[ignore = "films the reel; run by name"]
fn frost_reel() {
    let _serial = serial();
    let dir = dir("surface-frost-reel");
    let options = Options {
        scale: Scale::X1,
        canvas: None,
        labels: false,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = support::headless();
    let (window, view) = open(&mut gate, (640., 360.), || Stage {
        panels: vec![("radius 0".into(), frost_at(0.))],
        layout_panels: true,
    });
    let timeline = Timeline::new(30)
        .frames("sharp", 15, Track::Rest)
        .frames("sweep", 120, Track::Rest)
        .frames("held", 30, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let radius = match step.segment {
            "sharp" => 0.,
            "sweep" => 96. * (step.local as f32 / 119.).powf(1.5),
            _ => 96.,
        };
        gate.app().update(|cx| {
            view.update(cx, |stage, cx| {
                stage.panels = vec![(format!("radius {radius:.0}"), frost_at(radius))];
                cx.notify();
            })
        });
        Flow::Go
    })
    .expect("films");
    assert_eq!(reel.frames(), 165);
    reel.finish().expect("the reel's manifest");
}
