use super::*;

/// A frame the size of a wide page part, the object in its middle third.
const FRAME: TagBox = TagBox::new(656.0, 92.0, 752.0, 284.0);
const TAG: (f32, f32) = (168.0, 46.0);

/// Four points on a small turning solid (a mast, a keel and two pods), each with its outward normal, turned by `yaw`
/// about y after a fixed tilt, put in perspective in a view 300 x 268 in the frame's middle: where each lands and how
/// much it faces the eye.
fn turning(yaw: f32) -> Vec<TaggedPoint> {
    let pts: [([f32; 3], [f32; 3]); 4] = [
        ([0.0, 1.25, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, -1.05, 0.25], [0.0, -1.0, 0.0]),
        ([-1.2, 0.1, 0.3], [-1.0, 0.0, 0.0]),
        ([1.1, -0.15, -0.35], [1.0, 0.0, 0.0]),
    ];
    let (pitch, cam) = (0.32f32, 6.0f32);
    let rot = |v: [f32; 3]| {
        let (s, c) = yaw.sin_cos();
        let (x, y, z) = (c * v[0] + s * v[2], v[1], -s * v[0] + c * v[2]);
        let (s, c) = pitch.sin_cos();
        [x, c * y - s * z, s * y + c * z]
    };
    let f = 1.0 / (15.0f32.to_radians()).tan();
    let (vw, vh) = (300.0, 268.0);
    let (ox, oy) = (
        FRAME.x + (FRAME.w - vw) * 0.5,
        FRAME.y + (FRAME.h - vh) * 0.5,
    );
    pts.iter()
        .map(|(p, n)| {
            let p = rot(*p);
            let n = rot(*n);
            let d = cam - p[2];
            let (nx, ny) = (f * (vh / vw) * p[0] / d, f * p[1] / d);
            let eye = [-p[0], -p[1], cam - p[2]];
            let len = (eye[0] * eye[0] + eye[1] * eye[1] + eye[2] * eye[2]).sqrt();
            TaggedPoint {
                at: (ox + (nx + 1.0) * 0.5 * vw, oy + (1.0 - ny) * 0.5 * vh),
                facing: (n[0] * eye[0] + n[1] * eye[1] + n[2] * eye[2]) / len,
                size: TAG,
            }
        })
        .collect()
}

fn check(spec: &CalloutSpec, anchors: &[TaggedPoint], out: &[PlacedTag], what: &str) {
    assert_eq!(out.len(), anchors.len(), "{what}: one tag a point");
    for (i, c) in out.iter().enumerate() {
        assert!(
            spec.frame.holds(&c.tag, spec.margin),
            "{what}: tag {i} {:?} reaches the frame's edge",
            c.tag
        );
        let (ax, ay) = anchors[i].at;
        let (lx, ly) = c.leader[0];
        assert!(
            (lx - ax).hypot(ly - ay) <= 1.0,
            "{what}: leader {i} starts {:?} away from its point {:?}",
            c.leader[0],
            anchors[i].at
        );
        let (ex, ey) = c.leader[2];
        let edge = match c.side {
            Side::Left => c.tag.right(),
            Side::Right => c.tag.x,
        };
        assert!((ex - edge).abs() < 1e-3 && (ey - (c.tag.y + c.tag.h * 0.5)).abs() < 1e-3);
        assert!(
            (c.leader[1].1 - ey).abs() < 1e-3,
            "{what}: the last leg is level"
        );
        for (j, d) in out.iter().enumerate().skip(i + 1) {
            assert!(
                !c.tag.overlaps(&d.tag),
                "{what}: tags {i} {:?} and {j} {:?} overlap",
                c.tag,
                d.tag
            );
        }
    }
}

#[test]
fn tags_never_overlap_each_other_or_the_frame_edge_over_a_full_turn_at_5_degree_steps() {
    let spec = CalloutSpec::new(FRAME);
    let mut prev: Vec<Side> = Vec::new();
    for step in 0..72 {
        let yaw = (step as f32 * 5.0).to_radians();
        let anchors = turning(yaw);
        let out = layout(&spec, &anchors, &prev);
        check(&spec, &anchors, &out, &format!("{} degrees", step * 5));
        prev = out.iter().map(|c| c.side).collect();
    }
}

#[test]
fn every_leader_starts_on_its_point_and_never_doubles_back() {
    let spec = CalloutSpec::new(FRAME);
    for step in 0..72 {
        let anchors = turning((step as f32 * 5.0).to_radians());
        for (a, c) in anchors.iter().zip(layout(&spec, &anchors, &[])) {
            assert_eq!(c.leader[0], a.at);
            let dir = if c.side == Side::Left { 1.0 } else { -1.0 };
            let (x0, x1, x2) = (c.leader[0].0, c.leader[1].0, c.leader[2].0);
            // the elbow lies between the tag's edge and the point (or on the edge when the point is behind it)
            assert!((x1 - x2) * dir >= -1e-3 && (x1 - x2) * dir <= spec.run + 1e-3);
            if (x0 - x2) * dir >= 0.0 {
                assert!((x0 - x1) * dir >= -1e-3, "the leader runs past its point");
            }
        }
    }
}

#[test]
fn a_tag_keeps_its_side_while_its_point_wobbles_across_the_middle() {
    let spec = CalloutSpec::new(FRAME);
    let mid = FRAME.x + FRAME.w * 0.5;
    let at = |x: f32| TaggedPoint {
        at: (x, 200.0),
        facing: 1.0,
        size: TAG,
    };
    let mut side = layout(&spec, &[at(mid - 30.0)], &[])[0].side;
    assert_eq!(side, Side::Left);
    for k in 0..40 {
        let wobble = if k % 2 == 0 { 0.6 } else { -0.6 } * spec.hysteresis;
        side = layout(&spec, &[at(mid + wobble)], &[side])[0].side;
        assert_eq!(side, Side::Left, "flipped at wobble {wobble}");
    }
    side = layout(&spec, &[at(mid + spec.hysteresis * 1.5)], &[side])[0].side;
    assert_eq!(
        side,
        Side::Right,
        "a point well past the middle takes its tag over"
    );
}

#[test]
fn a_side_that_cannot_hold_its_tags_hands_the_ones_nearest_the_middle_over() {
    let spec = CalloutSpec::new(FRAME);
    // all four points left of the middle: a column holds only four tags of 46 in 260 of room if the gaps allow it
    let anchors: Vec<TaggedPoint> = (0..4)
        .map(|i| TaggedPoint {
            at: (900.0 + i as f32 * 30.0, 220.0),
            facing: 1.0,
            size: (TAG.0, 64.0),
        })
        .collect();
    let out = layout(&spec, &anchors, &[]);
    check(&spec, &anchors, &out, "crowded");
    let right: Vec<usize> = (0..4).filter(|&i| out[i].side == Side::Right).collect();
    assert!(!right.is_empty(), "nothing moved over");
    // the ones moved are those nearest the middle
    let far_left = (0..4).filter(|&i| out[i].side == Side::Left).max().unwrap();
    assert!(right.iter().all(|&i| i > far_left));
}

#[test]
fn a_point_facing_away_dims_its_tag() {
    let dim = 0.35;
    assert!((facing_alpha(1.0, dim) - 1.0).abs() < 1e-6);
    assert!((facing_alpha(-1.0, dim) - dim).abs() < 1e-6);
    let mut last = 0.0;
    for i in 0..=40 {
        let a = facing_alpha(-1.0 + i as f32 * 0.05, dim);
        assert!(a + 1e-6 >= last, "not monotone at {i}");
        last = a;
    }
    let spec = CalloutSpec::new(FRAME);
    let mut anchors = turning(0.3);
    anchors[0].facing = -0.9;
    anchors[1].facing = 0.9;
    let out = layout(&spec, &anchors, &[]);
    assert!(out[0].alpha < 0.4 && out[1].alpha > 0.99);
}

#[test]
fn a_leader_grows_out_of_its_point() {
    let l = [(0.0, 0.0), (30.0, 40.0), (80.0, 40.0)];
    assert_eq!(leader_upto(&l, 0.0), vec![(0.0, 0.0)]);
    assert_eq!(leader_upto(&l, 1.0), l.to_vec());
    let half = leader_upto(&l, 0.5);
    assert!((length(&half) - 50.0).abs() < 1e-3);
    let mut last = 0.0;
    for i in 0..=20 {
        let len = length(&leader_upto(&l, i as f32 / 20.0));
        assert!(len + 1e-4 >= last);
        last = len;
    }
}

#[test]
fn the_layout_is_a_pure_function_of_its_inputs() {
    let spec = CalloutSpec::new(FRAME);
    let anchors = turning(1.1);
    assert_eq!(layout(&spec, &anchors, &[]), layout(&spec, &anchors, &[]));
}
