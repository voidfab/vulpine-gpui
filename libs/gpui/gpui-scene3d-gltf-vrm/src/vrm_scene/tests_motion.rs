//! Opt-in local CPU rig proof. Reads the caller's VRM in place, emits numbers only.
//! No GPU, screenshots, embedded model, download or redistribution.
use super::*;
use omuzaki_avatar_api::anchors::bind_matrices;
use omuzaki_core::glam::Quat;

#[test]
#[ignore = "set VULPINE_VRM_LOCAL_TEST to an explicitly authorized local VRM"]
fn local_vrm_wave_changes_real_normalized_bones_and_keeps_full_body_in_frame() {
    let path = std::env::var_os("VULPINE_VRM_LOCAL_TEST").expect("explicit local VRM");
    let model = VrmModel::load(Path::new(&path)).expect("local VRM import");
    let skeleton = &model.avatar.skeleton;
    let base = stage::at_ease(&model.avatar.bind);
    let mut player = motion::Player::default();
    player.start(Routine::Wave, 0.0, false);
    let (wave, active) = player.pose(&base, 1.0);
    assert!(active);
    let base_world = bind_matrices(skeleton, &base);
    let wave_world = bind_matrices(skeleton, &wave);
    for bone in [
        HumanoidBone::RightUpperArm,
        HumanoidBone::RightLowerArm,
        HumanoidBone::RightHand,
    ] {
        let id = skeleton
            .humanoid_bone(bone)
            .expect("wave needs shoulder/elbow/wrist map");
        let a = Quat::from_mat4(&base_world[id.index()]);
        let b = Quat::from_mat4(&wave_world[id.index()]);
        assert!(a.angle_between(b) > 0.05, "{bone:?} never moved");
    }
    let hand = skeleton
        .humanoid_bone(HumanoidBone::RightHand)
        .unwrap()
        .index();
    let travel = (wave_world[hand].w_axis - base_world[hand].w_axis).length();
    assert!(travel > 0.02, "wrist displacement {travel}");
    for aspect in [0.5, 1.0, 1.6, 2.0] {
        let (eye, center, _) = model.bounds.camera(aspect);
        // The same production skinning rule, now on each sampled gesture pose.
        // Checking the enclosing corners is stricter than checking only wrist/head.
        let mut sample = motion::Player::default();
        sample.start(Routine::Wave, 0.0, false);
        for time in [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0] {
            let (pose, _) = sample.pose(&base, time);
            let posed = pose_bounds(&model.avatar, &pose);
            for x in [posed.min.x, posed.max.x] {
                for y in [posed.min.y, posed.max.y] {
                    let vertical = (eye.z - posed.max.z) * 15.0_f32.to_radians().tan();
                    assert!((x - center.x).abs() < vertical * aspect,
                        "wave t={time}, aspect={aspect}: horizontal clip at x={x}, bounds={posed:?}");
                    assert!(
                        (y - center.y).abs() < vertical,
                        "wave t={time}, aspect={aspect}: vertical clip at y={y}, bounds={posed:?}"
                    );
                }
            }
        }
    }
    assert_eq!(player.pose(&base, 3.0), (base, false));
    println!("LOCAL_VRM_CPU meshes={} springs={} wrist_travel_m={travel:.4} bounds={:?}..{:?}; no pixels captured",
        model.info.meshes, model.info.spring_chains, model.bounds.min, model.bounds.max);
}
