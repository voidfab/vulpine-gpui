//! The look hand-overs drawn headless on Metal, for a look at them and for their cost. The kit's chart gallery changes
//! from one look to another under each cover (`vulpine_gpui_components::look_handover`: the square cells and the
//! hexagons) in both of its cell sizes; seven frames of each change are written as PNGs under
//! `.t/native-gate/look-handover`, and each frame's build (the cover's rectangles) and draw (the whole window, cover
//! included) are timed against the same window with no cover. No baseline set: nothing here is a default until one is
//! picked. Checked: a frame at the middle shows none of the page, the frames either side show the look left and the
//! look shown, and the window after the change is the window that was always in the new look.
//!
//! `page_change_reel_pair` films a hexagon page change today (the two sweeps) and new (one calm sweep), the gallery as
//! the page, for a "today | new" film; run by name.
//!
//! The halftone joins the covers above, and `halftone_reel` films a look change under the hexagons (today) and under
//! the halftone (new), the gallery from Flat in fox to Dither in slate, for a "today | new" film; run by name.

mod common;

use std::path::Path;
use std::time::Instant;

use vulpine_gpui_charts::chart::gallery::ChartGallery;
use vulpine_gpui_components::gpui::{
    div, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::hex_transition::{Ease, Plan};
use vulpine_gpui_components::look_handover::{
    hexagons_pass, overlay, Cover, CoverColors, Crossing, Drawn, Kind, Pass, STATIC_HZ,
};
use vulpine_gpui_components::theme::{hex, Theme};
#[cfg(feature = "gate-capture")]
use vulpine_gpui_gate::capture::{Flow, Options, Reel, Scale, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_looks::paint::PaintMode;

const WIDTH: f32 = 1200.0;
const HEIGHT: f32 = 760.0;

/// Two galleries and the frame of a hand-over between them (none: the second at rest).
struct Stage {
    from: Entity<ChartGallery>,
    to: Entity<ChartGallery>,
    frame: Option<Crossing>,
    cell: f32,
    palette: CoverColors,
    cover: Cover,
    build_us: u128,
    /// The cover's draws (a quad per rectangle, a path per color of triangles) and its triangles.
    draws: usize,
    triangles: usize,
    /// Draw the hexagon page change on this plan instead of the cover's (the film's "today").
    today: Option<Plan>,
}

/// The hexagon page change at `frame`, as its cover drew it (two sweeps, the grit marks), swapping at the middle.
fn handover_frame(plan: &Plan, frame: &Crossing, palette: &CoverColors) -> Drawn {
    let (clock, direction, covered) = hexagons_pass(frame.progress, frame.pass);
    let at = vulpine_gpui_components::hex_cover::frame_at(plan, clock, direction, Ease::Linear);
    let style = vulpine_gpui_components::hex_cover::style();
    let cells =
        vulpine_gpui_components::hex_cover::cells_styled(plan, &at, palette.to, covered, &style);
    Drawn {
        rects: Vec::new(),
        tris: vec![cells.cover, cells.marks],
    }
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let outgoing = |frame: &Crossing| match self.today {
            Some(_) => frame.progress < 0.5,
            None => frame.outgoing(),
        };
        let page = match self.frame {
            Some(frame) if outgoing(&frame) => self.from.clone(),
            _ => self.to.clone(),
        };
        let size = window.viewport_size();
        let started = Instant::now();
        let drawn = self.frame.map(|frame| match &self.today {
            Some(plan) => handover_frame(plan, &frame, &self.palette),
            None => self.cover.drawn(
                &frame,
                (f32::from(size.width), f32::from(size.height)),
                self.cell,
                &self.palette,
            ),
        });
        self.build_us = started.elapsed().as_micros();
        self.draws = drawn.as_ref().map_or(0, |d| d.draws());
        self.triangles = drawn.as_ref().map_or(0, |d| d.triangles());
        div()
            .relative()
            .size_full()
            .child(page)
            .children(drawn.map(overlay))
    }
}

fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

#[test]
fn every_cover_hands_the_gallery_over_and_says_its_cost() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "look-handover");
    std::fs::create_dir_all(&dir).expect("the capture folder");
    let mut gate = common::kit_headless();
    let mut findings = Vec::new();
    let (fox, slate) = (
        Theme::named("fox").expect("fox"),
        Theme::named("slate").expect("slate"),
    );
    // Two changes: a look on one token file, and a look with the token file (another ground).
    let changes = [
        (
            "flat-to-pixel",
            PaintMode::Flat,
            "fox",
            PaintMode::Pixel,
            "fox",
        ),
        (
            "crt-to-ascii-slate",
            PaintMode::Crt,
            "fox",
            PaintMode::Ascii,
            "slate",
        ),
    ];
    for (tag, look_a, tokens_a, look_b, tokens_b) in changes {
        let ground = |t: &str| {
            let theme = if t == "slate" { &slate } else { &fox };
            hex(&theme.color.page)
        };
        let palette = CoverColors {
            from: ground(tokens_a),
            to: ground(tokens_b),
            ink: hex(&fox.color.text),
        };
        // And the halftone, a Labs kind (`Kind::LABS`).
        for kind in [
            Kind::Dissolve,
            Kind::Pixelize,
            Kind::Static,
            Kind::Hexagons,
            Kind::Halftone,
        ] {
            for cell in kind.cells() {
                let mut kept = None;
                let handle = gate
                    .open("vulpine · look hand-over", WIDTH, HEIGHT, |window, cx| {
                        let stage = cx.new(|cx| Stage {
                            from: cx.new(|_| ChartGallery::new(look_a, tokens_a)),
                            to: cx.new(|_| ChartGallery::new(look_b, tokens_b)),
                            frame: None,
                            cell,
                            palette,
                            cover: Cover::default(),
                            build_us: 0,
                            draws: 0,
                            triangles: 0,
                            today: None,
                        });
                        kept = Some(stage.clone());
                        cx.new(|cx| Root::new(stage, window, cx))
                    })
                    .expect("the stage opens headless");
                let stage = kept.expect("the stage");
                let window = handle.into();
                let set = |gate: &mut Headless, frame: Option<Crossing>| {
                    gate.app().update(|cx| {
                        stage.update(cx, |s, cx| {
                            s.frame = frame;
                            cx.notify();
                        })
                    });
                    let started = Instant::now();
                    gate.draw(window).expect("a draw");
                    started.elapsed().as_micros()
                };
                // The window at rest in the new look, and what a frame of it costs to draw with no cover.
                let bare: Vec<u128> = (0..9).map(|_| set(&mut gate, None)).collect();
                let rest = gate.capture(window).expect("capture");
                let name = format!("{tag}-{}-{cell}", kind.key());
                let (mut builds, mut draws, mut most, mut tris) =
                    (Vec::new(), Vec::new(), 0usize, 0usize);
                for (i, share) in [0.1f32, 0.25, 0.4, 0.5, 0.6, 0.75, 0.9]
                    .into_iter()
                    .enumerate()
                {
                    let frame = Crossing {
                        kind,
                        progress: share,
                        tick: (f64::from(share) * kind.duration() * STATIC_HZ) as u32,
                        pass: Default::default(),
                    };
                    for _ in 0..5 {
                        draws.push(set(&mut gate, Some(frame)));
                        let (b, r, t) = gate.app().update(|cx| {
                            let s = stage.read(cx);
                            (s.build_us, s.draws, s.triangles)
                        });
                        builds.push(b);
                        most = most.max(r);
                        tris = tris.max(t);
                    }
                    let shot = gate.capture(window).expect("capture");
                    if share == 0.5 && shot == rest {
                        findings.push(format!("{name}: the middle frame is the page uncovered"));
                    }
                    if share != 0.5 {
                        // either side of the middle some of the page shows through, and the cover is there
                        if shot == rest {
                            findings.push(format!("{name} at {share}: no cover is drawn"));
                        }
                        let same = shot
                            .pixels()
                            .zip(rest.pixels())
                            .filter(|(a, b)| a == b)
                            .count();
                        let all = (shot.width() * shot.height()) as usize;
                        // the dissolve's cells are whole or absent: past the middle, the cells it has cleared
                        // are the new look's pixels
                        let cleared = (1.0 - frame.cover()) * all as f32;
                        if kind == Kind::Dissolve && share > 0.5 && (same as f32) < 0.95 * cleared {
                            findings.push(format!(
                                "{name} at {share}: {same} of {all} pixels are the new look's, under {cleared}"
                            ));
                        }
                    }
                    shot.save(dir.join(format!("{name}-{i}.png")))
                        .expect("the capture writes");
                }
                set(&mut gate, None);
                if gate.capture(window).expect("capture") != rest {
                    findings.push(format!(
                        "{name}: the window after the change is not the window at rest"
                    ));
                }
                eprintln!(
                    "cost {name}: build {} us median ({} worst), draw {} us median ({} worst) against {} us with no cover; at most {most} draws, {tris} triangles",
                    median(builds.clone()),
                    builds.iter().max().unwrap_or(&0),
                    median(draws.clone()),
                    draws.iter().max().unwrap_or(&0),
                    median(bare),
                );
            }
        }
    }
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}

/// One reel of a hexagon page change forward, 60 fps, 1x: a quarter second at rest on the page left, the change (today:
/// the 800 ms, two sweeps; new: 1.2 s, a veil and one sweep), then rest on the new page, both 1.9 s long so the pair
/// lines up frame for frame (feature `capture`).
#[cfg(feature = "gate-capture")]
fn page_change_reel(name: &str, today: bool) {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
    let options = Options {
        scale: Scale::X1,
        canvas: None,
        labels: false,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = common::kit_headless();
    let fox = Theme::named("fox").expect("fox");
    let ground = hex(&fox.color.page);
    let palette = CoverColors {
        from: ground,
        to: ground,
        ink: hex(&fox.color.text),
    };
    let cell = Kind::Hexagons.cells()[0];
    let plan =
        today.then(|| vulpine_gpui_components::hex_cover::plan_from_left((WIDTH, HEIGHT), cell));
    let mut kept = None;
    let handle = gate
        .open("vulpine · page change", WIDTH, HEIGHT, |window, cx| {
            let stage = cx.new(|cx| Stage {
                from: cx.new(|_| ChartGallery::new(PaintMode::Flat, "fox")),
                to: cx.new(|_| ChartGallery::new(PaintMode::Pixel, "fox")),
                frame: None,
                cell,
                palette,
                cover: Cover::default(),
                build_us: 0,
                draws: 0,
                triangles: 0,
                today: plan,
            });
            kept = Some(stage.clone());
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the stage opens headless");
    let stage = kept.expect("the stage");
    let window = handle.into();
    let length = if today {
        Kind::Hexagons.duration()
    } else {
        Kind::Hexagons.duration_of(Pass::Forward)
    };
    let timeline = Timeline::new(60)
        .frames("rest", 15, Track::Rest)
        .frames("change", 99, Track::Rest)
        .frames("after", 1, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let frame = match step.segment {
            "rest" => Some(Crossing {
                kind: Kind::Hexagons,
                progress: 0.0,
                tick: 0,
                pass: Pass::Forward,
            }),
            "change" => {
                let progress = (f64::from(step.t) / length) as f32;
                (progress < 1.0).then_some(Crossing {
                    kind: Kind::Hexagons,
                    progress,
                    tick: 0,
                    pass: Pass::Forward,
                })
            }
            _ => None,
        };
        gate.app().update(|cx| {
            stage.update(cx, |s, cx| {
                s.frame = frame;
                cx.notify();
            })
        });
        Flow::Go
    })
    .expect("films");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("{name}: {frames} frames in {}", dir.display());
}

#[cfg(feature = "gate-capture")]
#[test]
#[ignore = "writes the two page-change reels' frames (60 fps, 1x) for a today | new film; run by name"]
fn page_change_reel_pair() {
    page_change_reel("page-change-today", true);
    page_change_reel("page-change-new", false);
}

/// One reel of a look change under `kind`, 60 fps, 1x: a quarter second at rest on the gallery in Flat (fox), the
/// change to Dither (slate), then a quarter second at rest; both reels 1.4 s, so the pair lines up frame for frame
/// (feature `gate-capture`).
#[cfg(feature = "gate-capture")]
fn look_change_reel(name: &str, kind: Kind) {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
    let options = Options {
        scale: Scale::X1,
        canvas: None,
        labels: false,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = common::kit_headless();
    let (fox, slate) = (
        Theme::named("fox").expect("fox"),
        Theme::named("slate").expect("slate"),
    );
    let palette = CoverColors {
        from: hex(&fox.color.page),
        to: hex(&slate.color.page),
        ink: hex(&fox.color.text),
    };
    let mut kept = None;
    let handle = gate
        .open("vulpine · look change", WIDTH, HEIGHT, |window, cx| {
            let stage = cx.new(|cx| Stage {
                from: cx.new(|_| ChartGallery::new(PaintMode::Flat, "fox")),
                to: cx.new(|_| ChartGallery::new(PaintMode::Dither, "slate")),
                frame: None,
                cell: kind.cells()[0],
                palette,
                cover: Cover::default(),
                build_us: 0,
                draws: 0,
                triangles: 0,
                today: None,
            });
            kept = Some(stage.clone());
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the stage opens headless");
    let stage = kept.expect("the stage");
    let window = handle.into();
    let length = kind.duration();
    let timeline = Timeline::new(60)
        .frames("rest", 15, Track::Rest)
        .frames("change", 54, Track::Rest)
        .frames("after", 15, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let frame = match step.segment {
            "rest" => Some(Crossing {
                kind,
                progress: 0.0,
                tick: 0,
                pass: Pass::Even,
            }),
            "change" => {
                let progress = (f64::from(step.t) / length) as f32;
                (progress < 1.0).then_some(Crossing {
                    kind,
                    progress,
                    tick: (f64::from(step.t) * STATIC_HZ) as u32,
                    pass: Pass::Even,
                })
            }
            _ => None,
        };
        gate.app().update(|cx| {
            stage.update(cx, |s, cx| {
                s.frame = frame;
                cx.notify();
            })
        });
        Flow::Go
    })
    .expect("films");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("{name}: {frames} frames in {}", dir.display());
}

#[cfg(feature = "gate-capture")]
#[test]
#[ignore = "writes the two reels' frames (60 fps, 1x) for a today | new film; run by name"]
fn halftone_reel() {
    look_change_reel("look-change-today", Kind::Hexagons);
    look_change_reel("look-change-new", Kind::Halftone);
}
