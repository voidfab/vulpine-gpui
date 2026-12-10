//! The built-in fox face exposes Live2D's standard face channels and the fox's own, each emotion pick moves them, the
//! head turns with parallax, the eyes blink and smile, the mouth opens on a dropping jaw, the ears spring and settle,
//! and on a headless device it draws and comes to rest.

use super::*;
use crate::drive::{Drives, FaceControl};
use crate::life::OwnMotions;
use crate::{Framing, Live2d, Staging};
use vulpine_gpui_scene3d_gltf_vrm::avatar::{Command, Expression, Pick};
use vulpine_gpui_surface::offscreen::render;
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

/// A palette no character wears (a green fox), so a tone that is not the palette's shows.
const TEST: FaceColors = FaceColors {
    coat: [0x30, 0x90, 0x40],
    coat_shade: [0x10, 0x40, 0x18],
    accent: [0xf0, 0xd0, 0x20],
    accent_shade: [0xa0, 0x70, 0x10],
    pale: [0xf8, 0xf0, 0xe8],
    pale_shade: [0xb8, 0xa8, 0x98],
    dark: [0x30, 0x20, 0x40],
    dark_shade: [0x10, 0x08, 0x18],
    mouth: [0x90, 0x20, 0x30],
    outline: [0x20, 0x18, 0x10],
};

fn test_face() -> VulpiFace {
    VulpiFace::new(TEST)
}

fn index(id: &str) -> usize {
    PARAMS.iter().position(|p| p.0 == id).expect(id)
}

fn values(sets: &[(&str, f32)]) -> Vec<f32> {
    let mut v: Vec<f32> = PARAMS.iter().map(|p| p.3).collect();
    for (id, x) in sets {
        v[index(id)] = *x;
    }
    v
}

fn pose(face: &mut VulpiFace, sets: &[(&str, f32)]) -> Pose {
    face.pose(&values(sets)).expect("a pose")
}

fn mesh_of(part: Part) -> usize {
    PARTS.iter().position(|p| *p == part).expect("a part")
}

fn points(pose: &Pose, part: Part) -> Vec<[f32; 2]> {
    pose.meshes[mesh_of(part)]
        .as_ref()
        .expect("drawn")
        .points
        .clone()
}

/// The area a mesh covers (its grid's triangles), model units squared.
fn area(face: &VulpiFace, pose: &Pose, part: Part) -> f32 {
    let k = mesh_of(part);
    let p = points(pose, part);
    face.meshes[k]
        .triangles
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| p[usize::from(i)]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
        })
        .sum()
}

fn centre(p: &[[f32; 2]]) -> [f32; 2] {
    let n = p.len() as f32;
    let s = p.iter().fold([0.0, 0.0], |a, q| [a[0] + q[0], a[1] + q[1]]);
    [s[0] / n, s[1] / n]
}

fn width(p: &[[f32; 2]]) -> f32 {
    let (lo, hi) = p.iter().fold((f32::MAX, f32::MIN), |(lo, hi), q| {
        (lo.min(q[0]), hi.max(q[0]))
    });
    hi - lo
}

#[test]
fn the_face_reaches_every_live2d_face_channel_and_the_fox_cues() {
    let face = test_face();
    let drives = Drives::resolve(face.params(), &[]);
    assert!(
        drives.missing().is_empty(),
        "missing {:?}",
        drives.missing()
    );
    for c in FaceControl::ALL {
        let i = drives.param(c).expect("a channel");
        assert!(face.params()[i].id.starts_with("Param"), "{:?}", c);
    }
    for id in [
        "ParamBreath",
        "ParamEarL",
        "ParamEarR",
        "ParamEarLSway",
        "ParamCheek",
        LISTEN,
        THINK,
    ] {
        assert!(face.param(id).is_some(), "{id}");
    }
    // every parameter moves the picture
    let mut face = test_face();
    let rest = pose(&mut face, &[]);
    for &(id, min, max, default) in &PARAMS {
        let far = if (max - default).abs() > (default - min).abs() {
            max
        } else {
            min
        };
        let moved = pose(&mut face, &[(id, far)]);
        assert_ne!(moved, rest, "{id} moves nothing");
    }
}

#[test]
fn each_emotion_wears_its_own_exp3_and_moves_the_face_its_way() {
    let mut face = test_face();
    let extras = face.extras();
    assert!(extras.notes.is_empty(), "{:?}", extras.notes);
    assert!(extras.physics.is_some() && extras.idle.is_some());
    let mut drives = Drives::resolve(face.params(), &[]);
    let worn = drives.wear(&extras.expressions);
    assert_eq!(drives.worn_count(), 5, "{worn:?}");
    let rest = values(&[]);
    let params = face.params().to_vec();
    let after = |e: Expression| {
        let x = &extras.expressions[drives.worn(e).expect("worn")];
        let mut v = rest.clone();
        x.apply(&params, &mut v, 1.0);
        v
    };
    let d = |v: &[f32], id: &str| v[index(id)] - rest[index(id)];
    let happy = after(Expression::Happy);
    assert!(d(&happy, "ParamEyeLSmile") > 0.9 && d(&happy, "ParamMouthForm") > 0.9);
    assert!(d(&happy, "ParamCheek") > 0.5 && d(&happy, "ParamEarL") > 0.0);
    let sad = after(Expression::Sad);
    assert!(d(&sad, "ParamBrowLAngle") > 0.9 && d(&sad, "ParamEarL") < -0.5);
    assert!(d(&sad, "ParamMouthForm") < -0.5);
    let angry = after(Expression::Angry);
    assert!(d(&angry, "ParamBrowLAngle") < -0.9 && d(&angry, "ParamBrowLY") < 0.0);
    let relaxed = after(Expression::Relaxed);
    assert!(d(&relaxed, "ParamEyeLOpen") < -0.5 && d(&relaxed, "ParamEarL") < 0.0);
    let surprised = after(Expression::Surprised);
    assert!(d(&surprised, "ParamEyeLOpen") > 0.2 && d(&surprised, "ParamEyeBallForm") < -0.5);
    assert!(d(&surprised, "ParamEarL") > 0.9 && d(&surprised, "ParamMouthOpenY") > 0.3);
    // and each moves the picture
    let still = face.pose(&rest).expect("rest");
    for e in [
        Expression::Happy,
        Expression::Sad,
        Expression::Angry,
        Expression::Relaxed,
        Expression::Surprised,
    ] {
        assert_ne!(face.pose(&after(e)).expect("a pose"), still, "{e:?}");
    }
}

#[test]
fn the_eyes_shut_to_a_line_widen_and_smile_to_a_crescent() {
    let mut face = test_face();
    let open = pose(&mut face, &[]);
    let shut = pose(&mut face, &[("ParamEyeLOpen", 0.0), ("ParamEyeROpen", 0.0)]);
    let wide = pose(&mut face, &[("ParamEyeLOpen", 1.3), ("ParamEyeROpen", 1.3)]);
    let smile = pose(
        &mut face,
        &[("ParamEyeLSmile", 1.0), ("ParamEyeRSmile", 1.0)],
    );
    for side in [-1, 1] {
        let a = area(&face, &open, Part::White(side));
        assert!(
            area(&face, &shut, Part::White(side)) < a * 0.01,
            "shut {side}"
        );
        assert!(
            area(&face, &wide, Part::White(side)) > a * 1.2,
            "wide {side}"
        );
        let s = area(&face, &smile, Part::White(side));
        assert!(s < a * 0.6 && s > a * 0.1, "a crescent {side}: {s} of {a}");
    }
    // Live2D's L is the character's own left: the viewer's right eye
    let one = pose(&mut face, &[("ParamEyeLOpen", 0.0)]);
    assert!(area(&face, &one, Part::White(1)) < 1e-4);
    assert!(area(&face, &one, Part::White(-1)) > 0.01);
}

#[test]
fn a_head_turn_moves_the_front_more_than_the_face_and_the_ears_least() {
    let mut face = test_face();
    let rest = pose(&mut face, &[]);
    let turned = pose(&mut face, &[("ParamAngleX", 30.0)]);
    let shift = |part: Part| centre(&points(&turned, part))[0] - centre(&points(&rest, part))[0];
    let (nose, head, ear) = (shift(Part::Nose), shift(Part::Head), shift(Part::Ear(1)));
    assert!(
        nose > head + 0.05 && head > ear - 0.01 && nose > 0.2,
        "{nose} {head} {ear}"
    );
    // turned to the viewer's right, the eye on that side goes round the head: foreshortened against the near one
    let far = width(&points(&turned, Part::White(1)));
    let near = width(&points(&turned, Part::White(-1)));
    assert!(far < near * 0.9, "{far} {near}");
    // a nod lifts the nose, a tilt turns the face about the neck
    let up = pose(&mut face, &[("ParamAngleY", 30.0)]);
    assert!(centre(&points(&up, Part::Nose))[1] > centre(&points(&rest, Part::Nose))[1] + 0.1);
    let tilt = pose(&mut face, &[("ParamAngleZ", 30.0)]);
    assert!(centre(&points(&tilt, Part::Ear(1)))[0] < centre(&points(&rest, Part::Ear(1)))[0]);
}

#[test]
fn the_mouth_opens_on_a_dropping_jaw_and_rounds_for_oh() {
    let mut face = test_face();
    let shut = pose(&mut face, &[]);
    let open = pose(&mut face, &[("ParamMouthOpenY", 1.0)]);
    let oh = pose(
        &mut face,
        &[("ParamMouthOpenY", 1.0), ("ParamMouthForm", -1.0)],
    );
    let ee = pose(
        &mut face,
        &[("ParamMouthOpenY", 0.5), ("ParamMouthForm", 1.0)],
    );
    assert!(area(&face, &shut, Part::Mouth) < 1e-5);
    let a = area(&face, &open, Part::Mouth);
    assert!(a > 0.03, "{a}");
    let low = |p: &Pose| {
        points(p, Part::Muzzle)
            .iter()
            .map(|q| q[1])
            .fold(f32::MAX, f32::min)
    };
    assert!(low(&open) < low(&shut) - 0.05, "the chin drops");
    assert!(width(&points(&oh, Part::Mouth)) < width(&points(&open, Part::Mouth)) * 0.8);
    assert!(width(&points(&ee, Part::Mouth)) > width(&points(&open, Part::Mouth)));
    // the corners lift in a smile and fall in a frown
    let corner = |p: &Pose| points(p, Part::Line)[0][1];
    let smile = pose(&mut face, &[("ParamMouthForm", 1.0)]);
    let frown = pose(&mut face, &[("ParamMouthForm", -1.0)]);
    assert!(corner(&smile) > corner(&shut) + 0.02 && corner(&frown) < corner(&shut) - 0.02);
}

#[test]
fn the_ears_perk_droop_and_listen_and_the_brows_worry_and_scowl() {
    let mut face = test_face();
    let rest = pose(&mut face, &[]);
    let tip = |p: &Pose, side: i8| {
        points(p, Part::Ear(side))
            .iter()
            .map(|q| q[1])
            .fold(f32::MIN, f32::max)
    };
    // how far an ear leans out from upright, degrees (its grid's top row against its bottom row)
    let lean = |p: &Pose, side: i8| {
        let q = points(p, Part::Ear(side));
        let row = q.len() / 9;
        let (base, top) = (centre(&q[..row]), centre(&q[q.len() - row..]));
        f32::from(side) * (top[0] - base[0]).atan2(top[1] - base[1]).to_degrees()
    };
    let droop = pose(&mut face, &[("ParamEarL", -1.0), ("ParamEarR", -1.0)]);
    let listen = pose(&mut face, &[(LISTEN, 1.0)]);
    for side in [-1, 1] {
        assert!(tip(&droop, side) < tip(&rest, side) - 0.15, "droop {side}");
        assert!(
            lean(&droop, side) > lean(&rest, side) + 25.0,
            "droop {side}"
        );
        // listening perks both ears upright (the head cocks too, so the tips' heights alone do not tell)
        assert!(
            lean(&listen, side) < lean(&rest, side) - 3.0,
            "listen {side}"
        );
    }
    let think = pose(&mut face, &[(THINK, 1.0)]);
    let brow_y = |p: &Pose, side: i8| centre(&points(p, Part::Brow(side)))[1];
    assert!(brow_y(&think, -1) > brow_y(&rest, -1) + 0.04, "one brow up");
    // worry lifts each brow's inner end (its grid's first column, towards the middle) above its outer end, anger
    // drops it below
    let inner = |p: &Pose, side: i8| {
        let q = points(p, Part::Brow(side));
        let column = |i: usize| q.iter().skip(i).step_by(5).map(|r| r[1]).sum::<f32>() / 3.0;
        column(0) - column(4)
    };
    let sad = pose(
        &mut face,
        &[("ParamBrowLAngle", 1.0), ("ParamBrowRAngle", 1.0)],
    );
    let mad = pose(
        &mut face,
        &[("ParamBrowLAngle", -1.0), ("ParamBrowRAngle", -1.0)],
    );
    for side in [-1, 1] {
        assert!(
            inner(&sad, side) > inner(&rest, side) + 0.02,
            "worry {side}"
        );
        assert!(
            inner(&mad, side) < inner(&rest, side) - 0.02,
            "anger {side}"
        );
    }
}

#[test]
fn the_page_paints_every_part_and_the_rest_pose_stays_inside_its_box() {
    let face = test_face();
    let page = &face.pages()[0];
    for art in Art::ALL {
        let cell = atlas(&TEST, Shading::Painted).cell(art);
        let [x, y, w, h] = cell.px;
        assert!(x + w <= page.width && y + h <= page.height, "{art:?} fits");
        let shown = (y..y + h)
            .flat_map(|j| (x..x + w).map(move |i| (i, j)))
            .filter(|&(i, j)| page.rgba[((j * page.width + i) * 4 + 3) as usize] > 40)
            .count();
        assert!(
            shown > (w * h / 20) as usize,
            "{art:?}: {shown} painted texels"
        );
    }
    // no two cells overlap
    for (a, ca) in atlas(&TEST, Shading::Painted).cells.iter().enumerate() {
        for cb in &atlas(&TEST, Shading::Painted).cells[a + 1..] {
            let apart = ca.px[0] + ca.px[2] <= cb.px[0]
                || cb.px[0] + cb.px[2] <= ca.px[0]
                || ca.px[1] + ca.px[3] <= cb.px[1]
                || cb.px[1] + cb.px[3] <= ca.px[1];
            assert!(apart, "{ca:?} {cb:?}");
        }
    }
}

// --- on a headless device ---

fn scene(gpu: &Gpu, life: OwnMotions) -> Live2d {
    let look = Staging {
        ground: [0.0; 4],
        framing: Framing::Whole,
        life,
    };
    Live2d::new(gpu, FORMAT, Box::new(test_face()), look).expect("the face")
}

#[test]
fn the_face_draws_framed_whole_on_a_clear_ground_and_rests_at_once() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut s = scene(&gpu, OwnMotions::STILL);
    let size = (240, 300);
    let p = render(&gpu, &mut s, size, 2.0, 0.0).expect("a picture");
    assert_eq!(p.wake, Wake::Idle);
    assert_eq!(p.pixel(1, 1)[3], 0, "a clear ground");
    let shown = p
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 200)
        .count();
    assert!(shown > (size.0 * size.1 / 4) as usize, "{shown}");
    // the palette's coat, pale fur and outline all show
    let px = p.rgba.as_chunks::<4>().0;
    let near = |want: [u8; 3], tol: i32| {
        px.iter()
            .filter(|c| {
                c[3] > 200 && (0..3).all(|i| (i32::from(c[i]) - i32::from(want[i])).abs() <= tol)
            })
            .count()
    };
    let (coat, pale, ink) = (
        near(TEST.coat, 24),
        near(TEST.pale, 16),
        near(TEST.outline, 24),
    );
    assert!(
        coat > 3000 && pale > 1500 && ink > 300,
        "{coat} {pale} {ink}"
    );
    // A screenshot showed it: the old built-in face (the test fixture) wore a blue bar behind its jaw; this face has no blue
    // anywhere
    let blue = px
        .iter()
        .filter(|c| c[3] > 100 && c[2] > 120 && i32::from(c[2]) > i32::from(c[0]) + 40)
        .count();
    assert_eq!(blue, 0, "no blue in the face");
}

#[test]
fn a_head_turn_swings_the_ears_which_settle_and_the_face_rests() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut s = scene(&gpu, OwnMotions::REACTIVE);
    let link = s.link();
    let size = (120, 150);
    let mut now = 0.0;
    let mut frames = 0;
    let _ = render(&gpu, &mut s, size, 1.0, now);
    link.set("ParamAngleX", 30.0);
    let sway = index("ParamEarLSway");
    let mut swung = 0.0f32;
    loop {
        now += 1.0 / 60.0;
        let p = render(&gpu, &mut s, size, 1.0, now).expect("a frame");
        frames += 1;
        if let Some(v) = s.posed_values() {
            swung = swung.max(v[sway].abs());
        }
        if p.wake == Wake::Idle || frames > 900 {
            break;
        }
    }
    assert!(swung > 0.5, "the ears swung: {swung}");
    assert!(frames < 900, "the face came to rest ({frames} frames)");
    // a pick after a frame gap (the window slept 0.1 s) moves it again, and it rests again
    link.command(Command::Pick(Pick {
        expression: Expression::Happy,
        weight: 1.0,
        hold: None,
    }));
    now += 0.1;
    let p = render(&gpu, &mut s, size, 1.0, now).expect("a frame");
    assert_ne!(p.wake, Wake::Idle, "the pick wakes the face");
    let mut after = 0;
    loop {
        now += 1.0 / 60.0;
        let p = render(&gpu, &mut s, size, 1.0, now).expect("a frame");
        after += 1;
        if p.wake == Wake::Idle || after > 900 {
            break;
        }
    }
    assert!(
        after < 900,
        "the face rests again after the pick ({after} frames)"
    );
}

/// The painted page is held once per process and every face shares it, never a copy per face.
#[test]
fn every_face_shares_the_one_painted_page() {
    let (a, b) = (test_face(), test_face());
    assert_eq!(a.pages().len(), 1);
    assert!(
        std::ptr::eq(&a.pages()[0], &atlas(&TEST, Shading::Painted).page),
        "a copy of the page"
    );
    assert!(std::ptr::eq(a.pages().as_ptr(), b.pages().as_ptr()));
}

// ---: the palette ---

/// The palette with every colour's channels turned (r, g, b) to (g, b, r).
fn turned(p: &FaceColors) -> FaceColors {
    let t = |c: [u8; 3]| [c[1], c[2], c[0]];
    FaceColors {
        coat: t(p.coat),
        coat_shade: t(p.coat_shade),
        accent: t(p.accent),
        accent_shade: t(p.accent_shade),
        pale: t(p.pale),
        pale_shade: t(p.pale_shade),
        dark: t(p.dark),
        dark_shade: t(p.dark_shade),
        mouth: t(p.mouth),
        outline: t(p.outline),
    }
}

/// Every tone on the page is the palette's, one of its colours or a mix of them. Painted in a palette and in the same
/// palette with its channels turned, the second page is the first turned, texel for texel: a colour of the painter's
/// own (the orange coat, amber eyes, pink ears, rust brows) would not turn with it.
#[test]
fn every_tone_on_the_page_comes_from_the_palette() {
    for finish in [Shading::Painted, Shading::Faceted] {
        let a = &atlas(&TEST, finish).page;
        let b = &atlas(&turned(&TEST), finish).page;
        assert_eq!(a.rgba.len(), b.rgba.len());
        let own = a
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.rgba.as_chunks::<4>().0)
            .filter(|(p, q)| [p[1], p[2], p[0], p[3]] != **q)
            .count();
        let painted = a
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[3] > 0)
            .count();
        assert!(painted > 100_000, "{finish:?}: {painted} painted texels");
        assert_eq!(
            own, 0,
            "{finish:?}: {own} of {painted} texels keep a colour of the painter's own"
        );
    }
}

/// The texel under a point of a part (straight colour; the points read are opaque).
fn texel(atlas: &Atlas, art: Art, p: [f32; 2]) -> [u8; 4] {
    let [u, v] = atlas.cell(art).uv(p, PAGE_EDGE);
    let (i, j) = ((u * PAGE_EDGE as f32) as u32, (v * PAGE_EDGE as f32) as u32);
    let at = ((j * atlas.page.width + i) * 4) as usize;
    let px = &atlas.page.rgba[at..at + 4];
    [px[0], px[1], px[2], px[3]]
}

/// How far `got` is from the nearest colour on the line from `a` to `b` (the largest channel's distance).
fn off_line(got: [u8; 4], a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..=40)
        .map(|n| {
            let t = n as f32 / 40.0;
            (0..3)
                .map(|i| {
                    let want = f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t;
                    (i32::from(got[i]) - want.round() as i32).abs()
                })
                .max()
                .unwrap_or(0)
        })
        .min()
        .unwrap_or(i32::MAX)
}

/// A point read off the page: what it is, the part, the point, and the colours it lies between.
type Read = (&'static str, Art, [f32; 2], [u8; 3], [u8; 3]);

/// Each colour paints its own part: the coat the forehead, the coat toward its shade the ear's tip, the accent the
/// ear's inside, the pale the bib and the eye whites, the dark the nose, its shade the pupils, the outline the lids,
/// the mouth inside it.
#[test]
fn each_colour_paints_its_part() {
    let a = atlas(&TEST, Shading::Painted);
    let p = TEST;
    let reads: [Read; 8] = [
        ("forehead", Art::Head, [0.55, 0.45], p.coat, p.coat),
        ("ear tip", Art::Ear, [0.0, 0.75], p.coat, p.coat_shade),
        (
            "ear inside",
            Art::Ear,
            [-0.03, 0.40],
            p.accent,
            p.accent_shade,
        ),
        ("bib", Art::Body, [0.0, -1.0], p.pale, p.pale),
        ("eye white", Art::White, [0.2, 0.05], p.pale, p.pale),
        ("pupil", Art::Pupil, [0.0, 0.0], p.dark_shade, p.dark_shade),
        ("lid", Art::Lid, [0.25, 0.048], p.outline, p.outline),
        ("nose", Art::Nose, [0.0, -0.02], p.dark, p.pale_shade),
    ];
    for (name, art, at, from, to) in reads {
        let got = texel(a, art, at);
        assert_eq!(got[3], 255, "{name} is opaque");
        // the forehead takes a little of the lit coat (toward the accent); the nose is the dark lifted toward the pale
        let tol = if name == "forehead" { 14 } else { 4 };
        assert!(
            off_line(got, from, to) <= tol,
            "{name}: {got:?} is not between {from:?} and {to:?}"
        );
    }
}

/// The share of a part's opaque texels whose right-hand neighbour is the same colour (a flat plane's texels are).
fn flat_share(atlas: &Atlas, art: Art) -> f32 {
    let [x, y, w, h] = atlas.cell(art).px;
    let page = &atlas.page;
    let px = |i: u32, j: u32| {
        let at = ((j * page.width + i) * 4) as usize;
        [
            page.rgba[at],
            page.rgba[at + 1],
            page.rgba[at + 2],
            page.rgba[at + 3],
        ]
    };
    let (mut same, mut all) = (0u32, 0u32);
    for j in y..y + h {
        for i in x..x + w - 1 {
            let (a, b) = (px(i, j), px(i + 1, j));
            if a[3] == 255 && b[3] == 255 {
                all += 1;
                same += u32::from(a == b);
            }
        }
    }
    same as f32 / all.max(1) as f32
}

/// The faceted finish paints the same parts in flat planes. The head's soft gradients become lit triangles, flat inside
/// (a texel differs from the one beside it well under two thirds as often as on the painted head), the page is its own,
/// and the face built with it has the painted face's parameters and meshes, so it drops in.
#[test]
fn the_faceted_finish_paints_the_same_face_in_flat_planes() {
    let (painted, faceted) = (
        atlas(&TEST, Shading::Painted),
        atlas(&TEST, Shading::Faceted),
    );
    assert_eq!(
        painted.cells, faceted.cells,
        "the same parts in the same cells"
    );
    let (smooth, flat) = (
        flat_share(painted, Art::Head),
        flat_share(faceted, Art::Head),
    );
    // Painted 0.828, faceted 0.928 (a texel differs from its neighbour 17 % of the time painted, 7 % faceted, mostly
    // where two planes meet)
    assert!(
        flat > 0.9 && (1.0 - flat) < 0.6 * (1.0 - smooth),
        "the faceted head is flat over {flat:.3} of its texels, the painted over {smooth:.3}"
    );
    let mut a = VulpiFace::with_finish(TEST, Shading::Faceted);
    let mut b = test_face();
    assert!(
        !std::ptr::eq(&a.pages()[0], &b.pages()[0]),
        "a page of its own"
    );
    assert_eq!(a.params(), b.params());
    let rest = values(&[]);
    let turn = values(&[("ParamAngleX", 20.0), ("ParamMouthOpenY", 1.0)]);
    for v in [rest, turn] {
        assert_eq!(a.pose(&v).expect("faceted"), b.pose(&v).expect("painted"));
    }
}

// --- the merge review ---

/// One colour in every role: whatever the painter mixes, it can only paint this.
const ONE: FaceColors = FaceColors {
    coat: [0x40, 0x80, 0xc0],
    coat_shade: [0x40, 0x80, 0xc0],
    accent: [0x40, 0x80, 0xc0],
    accent_shade: [0x40, 0x80, 0xc0],
    pale: [0x40, 0x80, 0xc0],
    pale_shade: [0x40, 0x80, 0xc0],
    dark: [0x40, 0x80, 0xc0],
    dark_shade: [0x40, 0x80, 0xc0],
    mouth: [0x40, 0x80, 0xc0],
    outline: [0x40, 0x80, 0xc0],
};

/// A palette of one colour paints only that colour, so no white, black or grey of the painter's own is
/// left (the turned-palette test cannot see those). Painted, every texel is the colour (unpremultiplied, to the
/// rounding of its alpha); faceted, each plane only darkens it (0.88 to 1), never brighter than the palette.
#[test]
fn a_palette_of_one_colour_paints_only_that_colour() {
    let x = ONE.coat.map(i32::from);
    for finish in [Shading::Painted, Shading::Faceted] {
        let page = &atlas(&ONE, finish).page;
        let lo = match finish {
            Shading::Painted => 1.0,
            Shading::Faceted => 0.88,
        };
        let mut off = Vec::new();
        for p in page.rgba.as_chunks::<4>().0 {
            let a = i32::from(p[3]);
            if a < 32 {
                continue;
            }
            // the straight colour and how far rounding the premultiplied bytes can move it
            let slack = 255 / a + 1;
            for c in 0..3 {
                let v = i32::from(p[c]) * 255 / a;
                let low = (x[c] as f32 * lo).floor() as i32 - slack;
                if v < low || v > x[c] + slack {
                    off.push((finish, *p));
                    break;
                }
            }
        }
        assert!(
            off.is_empty(),
            "{} texels off the one colour, e.g. {:?}",
            off.len(),
            &off[..off.len().min(4)]
        );
    }
}

/// The faceted finish facets the colour, not the coverage: the shoulders fade out evenly across a row (a fade
/// read at each triangle's centre made a sawtooth hem).
#[test]
fn the_faceted_shoulders_fade_evenly() {
    let a = atlas(&ONE, Shading::Faceted);
    let cell = a.cell(Art::Body);
    // three rows across the hem under the bib's lowest tip; the old lattice-row fade alternated 7 and 50 at -1.56
    for y in [-1.56f32, -1.53, -1.50] {
        let row: Vec<u8> = (0..=40)
            .map(|n| {
                let [u, v] = cell.uv([-0.5 + n as f32 / 40.0, y], PAGE_EDGE);
                let (i, j) = ((u * PAGE_EDGE as f32) as u32, (v * PAGE_EDGE as f32) as u32);
                a.page.rgba[((j * a.page.width + i) * 4 + 3) as usize]
            })
            .collect();
        let (lo, hi) = (
            row.iter().min().copied().unwrap_or(0),
            row.iter().max().copied().unwrap_or(0),
        );
        assert!(
            lo > 0 && hi - lo <= 2,
            "the hem at y {y}: alpha {lo} to {hi}: {row:?}"
        );
    }
}

/// The distinct colours of a part's opaque texels.
fn planes_in(atlas: &Atlas, art: Art) -> usize {
    let [x, y, w, h] = atlas.cell(art).px;
    let page = &atlas.page;
    let mut seen = std::collections::HashSet::new();
    for j in y..y + h {
        for i in x..x + w {
            let at = ((j * page.width + i) * 4) as usize;
            if page.rgba[at + 3] == 255 {
                seen.insert([page.rgba[at], page.rgba[at + 1], page.rgba[at + 2]]);
            }
        }
    }
    seen.len()
}

/// The planes are one size in model units on every part, so a small part (a pupil, a lid line) holds a few
/// planes instead of speckling, and the head and the shoulders, drawn in one frame, share their lattice.
#[test]
fn the_planes_are_one_size_on_every_part() {
    let a = atlas(&ONE, Shading::Faceted);
    let (pupil, lid) = (planes_in(a, Art::Pupil), planes_in(a, Art::Lid));
    assert!(
        pupil <= 6 && lid <= 10,
        "the pupil shows {pupil} planes, the lid {lid}"
    );
    // a point in both the head's and the shoulders' boxes lies on the same plane in each (one colour: the light)
    let read = |art: Art, p: [f32; 2]| {
        let [u, v] = a.cell(art).uv(p, PAGE_EDGE);
        let (i, j) = ((u * PAGE_EDGE as f32) as u32, (v * PAGE_EDGE as f32) as u32);
        let at = ((j * a.page.width + i) * 4) as usize;
        [
            a.page.rgba[at],
            a.page.rgba[at + 1],
            a.page.rgba[at + 2],
            a.page.rgba[at + 3],
        ]
    };
    let same = (0..20)
        .map(|n| [-0.38 + n as f32 * 0.04, -0.62])
        .filter(|&p| read(Art::Head, p) == read(Art::Body, p))
        .count();
    assert!(
        same >= 15,
        "only {same} of 20 points share a plane across the neck"
    );
}

/// The finish's words.
#[test]
fn a_finish_is_named_painted_or_faceted() {
    assert_eq!(Shading::parse("painted"), Some(Shading::Painted));
    assert_eq!(Shading::parse("faceted"), Some(Shading::Faceted));
    assert_eq!(Shading::parse("geometric"), None);
    assert_eq!(Shading::default(), Shading::Painted);
    for f in [Shading::Painted, Shading::Faceted] {
        assert_eq!(Shading::parse(f.word()), Some(f));
    }
}
