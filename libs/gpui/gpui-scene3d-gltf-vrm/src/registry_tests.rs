//! A real redistributable GLB is selected through the shared format registry.

use vulpine_gpui_scene3d::registry::{FormatRegistry, RegistryError};

use crate::{
    fixture, glb,
    registry::{self, GlbReader},
};

#[test]
fn registry_selects_the_fox_glb_without_claiming_other_formats() {
    let mut registry = FormatRegistry::<GlbReader>::new();
    registry::register_glb(&mut registry).expect("register glb");
    let reader = registry
        .for_filename("Fox.GLB")
        .expect("case-insensitive extension");
    let fox = reader(fixture::FOX).expect("the redistributable fox loads");
    assert!(!fox.primitives.is_empty(), "the fox has drawable geometry");
    let direct = glb::read(fixture::FOX).expect("direct reader");
    let builtin = registry::read_glb(fixture::FOX).expect("built-in registry");
    assert_eq!(fox.primitives, direct.primitives);
    assert_eq!(builtin.primitives, direct.primitives);
    assert_eq!(builtin.materials, direct.materials);
    assert_eq!(builtin.images, direct.images);
    assert_eq!(builtin.findings, direct.findings);
    assert_eq!(
        builtin.rig.as_ref().map(|rig| rig.clips.len()),
        direct.rig.as_ref().map(|rig| rig.clips.len())
    );
    assert!(
        registry.for_filename("fox.fbx").is_none(),
        "FBX has not been registered"
    );
    assert!(
        registry.for_filename("fox.vrm").is_none(),
        "VRM needs its own loader"
    );
    assert!(matches!(
        registry::register_glb(&mut registry),
        Err(RegistryError::Duplicate(_))
    ));
}

#[test]
fn registered_reader_preserves_bad_input_refusals() {
    for bytes in [&b"not a glb"[..], &fixture::FOX[..16]] {
        assert_eq!(
            registry::read_glb(bytes).unwrap_err(),
            glb::read(bytes).unwrap_err()
        );
    }
}
