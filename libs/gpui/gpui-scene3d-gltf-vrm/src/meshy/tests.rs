//! The intake, the budget and the lit path. The GLB files are authored in code ([`fixture`], CC0); the GPU tests draw
//! on a headless Metal device ([`Gpu::headless`]) and read pixel statistics back.

use std::sync::Arc;

use serde_json::{json, Value};

use super::residency::{self, Fate, Policy, TextureBudget};
use super::{prepare, Control, Materials, MeshyScene, Source, SPIN_S};
use crate::fixture::{self, SphereSpec};
use crate::glb::{self, GlbError};
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{wgpu, Gpu, Wake, FORMAT};

const SIZE: (u32, u32) = (160, 120);

fn read(spec: &SphereSpec) -> glb::Material {
    let bytes = fixture::sphere(spec);
    let model = glb::read(&bytes).expect("the fixture reads");
    assert!(model.findings.is_empty(), "{:?}", model.findings);
    model.materials[0].clone()
}

/// The fixture's JSON changed by `edit`, its BIN chunk kept.
fn edited(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut doc: Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    let bin_at = 20 + json_len + 8;
    let bin = bytes.get(bin_at..).unwrap_or_default();
    edit(&mut doc);
    fixture::glb(&doc, bin)
}

// ------------------------------------------------------------------------------------------------- the intake

#[test]
fn ior_and_specular_are_read_from_the_file() {
    let m = read(&SphereSpec {
        ior: Some(1.7),
        specular: Some((0.7, [0.4, 0.5, 0.6])),
        ..SphereSpec::default()
    });
    assert_eq!((m.ior, m.has_ior), (1.7, true));
    assert_eq!(
        (m.specular, m.specular_color, m.has_specular),
        (0.7, [0.4, 0.5, 0.6], true)
    );
    // a specular color above 1 is kept (the extension sets no upper bound)
    let m = read(&SphereSpec {
        specular: Some((1.0, [2.5, 1.0, 1.0])),
        ..SphereSpec::default()
    });
    assert_eq!(m.specular_color, [2.5, 1.0, 1.0]);
}

#[test]
fn a_file_without_the_extensions_falls_back_to_their_defaults() {
    let m = read(&SphereSpec::default());
    assert_eq!((m.ior, m.has_ior), (glb::IOR_DEFAULT, false));
    assert_eq!(
        (m.specular, m.specular_color, m.has_specular),
        (1.0, [1.0; 3], false)
    );
    // an extension present with no fields is the defaults too, and counts as carried
    let bytes = edited(&fixture::sphere(&SphereSpec::default()), |doc| {
        doc["materials"][0]["extensions"] =
            json!({"KHR_materials_ior": {}, "KHR_materials_specular": {}});
    });
    let m = glb::read(&bytes).unwrap().materials[0].clone();
    assert_eq!(
        (m.ior, m.has_ior, m.specular, m.has_specular),
        (1.5, true, 1.0, true)
    );
}

#[test]
fn out_of_range_factors_fall_back_with_a_finding() {
    for (ext, what) in [
        (json!({"KHR_materials_ior": {"ior": 0.5}}), "ior"),
        (json!({"KHR_materials_ior": {"ior": "glass"}}), "ior"),
        (
            json!({"KHR_materials_specular": {"specularFactor": 1.021}}),
            "specular",
        ),
        (
            json!({"KHR_materials_specular": {"specularColorFactor": [1, -0.1, 3]}}),
            "specular",
        ),
        (
            json!({"KHR_materials_specular": {"specularColorFactor": [1, 2]}}),
            "specular",
        ),
        (
            json!({"KHR_materials_specular": {"specularColorFactor": [0, 0, 1e100]}}),
            "specular",
        ),
    ] {
        let bytes = fixture::sphere(&SphereSpec {
            raw_extensions: Some(ext.clone()),
            ..SphereSpec::default()
        });
        let model = glb::read(&bytes).unwrap_or_else(|e| panic!("{ext}: {e}"));
        let m = &model.materials[0];
        assert_eq!(
            (m.ior, m.specular, m.specular_color),
            (1.5, 1.0, [1.0; 3]),
            "{ext}"
        );
        assert!(
            model
                .findings
                .iter()
                .any(|f| f.contains(&format!("KHR_materials_{what}"))),
            "{ext}: {:?}",
            model.findings
        );
    }
    // ior 0 is the schema's one value under 1
    assert_eq!(
        read(&SphereSpec {
            ior: Some(0.0),
            ..SphereSpec::default()
        })
        .ior,
        0.0
    );
}

#[test]
fn a_required_extension_it_cannot_draw_is_refused_with_the_recipe() {
    let bytes = edited(&fixture::sphere(&SphereSpec::default()), |doc| {
        doc["extensionsUsed"] = json!(["KHR_draco_mesh_compression"]);
        doc["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]);
    });
    match glb::read(&bytes) {
        Err(GlbError::Unsupported { what, hint }) => {
            assert!(what.contains("KHR_draco_mesh_compression"), "{what}");
            assert!(
                hint.contains("gltf-transform optimize --compress false"),
                "{hint}"
            );
        }
        other => panic!("{other:?}"),
    }
    // used but not required: drawn, and said
    let bytes = edited(&fixture::sphere(&SphereSpec::default()), |doc| {
        doc["extensionsUsed"] = json!(["KHR_materials_sheen"]);
    });
    let model = glb::read(&bytes).unwrap();
    assert!(
        model
            .findings
            .iter()
            .any(|f| f.contains("KHR_materials_sheen")),
        "{:?}",
        model.findings
    );
}

#[test]
fn broken_and_hostile_files_are_refused_never_panicked() {
    let good = fixture::sphere(&SphereSpec::default());
    // every truncation of the file
    for len in [0, 3, 12, 19, 20, 40, good.len() / 2, good.len() - 1] {
        assert!(glb::read(&good[..len]).is_err(), "{len} bytes");
    }
    assert!(matches!(
        glb::read(b"{\"asset\":{\"version\":\"2.0\"}}"),
        Err(GlbError::NotGlb(_))
    ));
    type Edit = (&'static str, fn(&mut Value));
    let hostile: [Edit; 6] = [
        ("count past the view", |d| {
            d["accessors"][0]["count"] = json!(1_000_000)
        }),
        ("count past the limit", |d| {
            d["accessors"][0]["count"] = json!(u64::MAX)
        }),
        ("view past the chunk", |d| {
            d["bufferViews"][0]["byteLength"] = json!(u32::MAX)
        }),
        ("indices naming a float accessor", |d| {
            d["meshes"][0]["primitives"][0]["indices"] = json!(0)
        }),
        ("a node cycle", |d| d["nodes"][0]["children"] = json!([0])),
        ("a missing material", |d| {
            d["meshes"][0]["primitives"][0]["material"] = json!(9)
        }),
    ];
    for (what, edit) in hostile {
        let bytes = edited(&good, edit);
        assert!(glb::read(&bytes).is_err(), "{what}");
    }
}

#[test]
fn nodes_are_flattened_into_world_space() {
    let bytes = fixture::showcase();
    let model = glb::read(&bytes).unwrap();
    assert_eq!(model.primitives.len(), 2);
    assert_eq!(model.materials.len(), 2);
    let (lo, hi) = model.bounds;
    // the sphere at x -0.75 scaled 0.8; the torus (radius 0.95) at x 1
    assert!((lo[0] + 1.55).abs() < 1e-3, "{lo:?}");
    assert!((hi[0] - 1.95).abs() < 1e-3, "{hi:?}");
    // the sphere's pole (scaled 0.8) is the top; the torus, tilted 45 degrees about x, reaches 0.7 sin 45 + 0.25
    assert!((hi[1] - 0.8).abs() < 1e-4, "{hi:?}");
    let torus_top = model.primitives[1]
        .positions
        .iter()
        .map(|p| p[1])
        .fold(f32::MIN, f32::max);
    let top = 0.7 * std::f32::consts::FRAC_1_SQRT_2 + 0.25;
    assert!((torus_top - top).abs() < 0.02, "{torus_top} vs {top}");
    // the normals stay unit length through the scale
    for n in &model.primitives[0].normals {
        assert!(((n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() - 1.0).abs() < 1e-4);
    }
}

// ------------------------------------------------------------------------------------------------- the budget

fn sizes(list: &[(u32, u32)]) -> Vec<residency::Asked> {
    list.iter()
        .enumerate()
        .map(|(i, s)| residency::Asked {
            image: i,
            name: format!("t{i}"),
            size: Ok(*s),
        })
        .collect()
}

#[test]
fn a_texture_bill_is_rgba8_with_its_mips() {
    assert_eq!(residency::bill((1, 1)), 4);
    assert_eq!(residency::bill((2, 2)), 16 + 4);
    assert_eq!(residency::bill((4, 2)), 32 + 8 + 4);
    // 4096 px: 64 MiB and its mips, about 85.3 MiB
    assert_eq!(residency::bill((4096, 4096)), 89_478_484);
}

#[test]
fn the_budget_downscales_the_costliest_first_or_refuses_by_policy() {
    let list = [(4096, 4096), (2048, 2048), (1024, 1024)];
    let fits = residency::plan(sizes(&list), TextureBudget::default());
    assert!(fits.textures.iter().all(|t| t.fate == Fate::Full) && fits.resident == fits.asked);
    let budget = TextureBudget {
        bytes: 32 << 20,
        ..TextureBudget::default()
    };
    let down = residency::plan(sizes(&list), budget);
    assert!(down.resident <= budget.bytes, "{:?}", down.lines());
    assert_eq!(
        down.textures[0].fate,
        Fate::Downscaled {
            from: (4096, 4096),
            to: (2048, 2048)
        },
        "{:?}",
        down.lines()
    );
    assert!(
        down.textures.iter().all(|t| t.size.is_some()),
        "nothing refused"
    );
    let refuse = residency::plan(
        sizes(&list),
        TextureBudget {
            policy: Policy::Refuse,
            ..budget
        },
    );
    assert_eq!(refuse.textures[0].fate, Fate::Refused);
    assert_eq!(refuse.textures[1].fate, Fate::Full);
    assert!(refuse.resident <= budget.bytes);
    // a budget under every floor refuses, costliest first, and says so
    let tiny = residency::plan(
        sizes(&list),
        TextureBudget {
            bytes: 30_000,
            ..TextureBudget::default()
        },
    );
    assert!(tiny.resident <= 30_000);
    assert!(tiny.textures.iter().any(|t| t.fate == Fate::Refused));
    assert!(
        tiny.lines()
            .iter()
            .any(|l| l.contains("refused by the budget")),
        "{:?}",
        tiny.lines()
    );
    // the device's largest side comes first
    let clamp = residency::plan(
        sizes(&[(16384, 8192)]),
        TextureBudget {
            max_side: 8192,
            ..TextureBudget::default()
        },
    );
    assert_eq!(
        clamp.textures[0].size,
        Some((8192, 4096)),
        "{:?}",
        clamp.lines()
    );
}

#[test]
fn prepare_decodes_resident_textures_at_their_planned_size() {
    let bytes: Arc<[u8]> = fixture::sphere(&SphereSpec {
        checker: Some(256),
        ..SphereSpec::default()
    })
    .into();
    let source = Source::Bytes(bytes);
    let whole = prepare(&source, TextureBudget::default()).unwrap();
    let levels = whole.textures[0].as_ref().expect("resident");
    assert_eq!((levels[0].width, levels.len()), (256, 9));
    let small = prepare(
        &source,
        TextureBudget {
            bytes: 64 << 10,
            ..TextureBudget::default()
        },
    )
    .unwrap();
    let levels = small.textures[0].as_ref().expect("resident, smaller");
    assert_eq!(
        (levels[0].width, levels[0].height, levels.len()),
        (64, 64, 7)
    );
    assert!(
        small
            .info
            .lines()
            .iter()
            .any(|l| l.contains("downscaled 256x256 to 64x64")),
        "{:?}",
        small.info.lines()
    );
    let refused = prepare(
        &source,
        TextureBudget {
            bytes: 1024,
            ..TextureBudget::default()
        },
    )
    .unwrap();
    assert!(refused.textures[0].is_none());
    // an image whose bytes are not a picture is drawn with its factor, and said
    let broken = edited(
        &fixture::sphere(&SphereSpec {
            checker: Some(64),
            ..SphereSpec::default()
        }),
        |doc| {
            doc["images"][0]["mimeType"] = json!("image/png");
            doc["bufferViews"][0]["byteLength"] = json!(16);
        },
    );
    let p = prepare(&Source::Bytes(broken.into()), TextureBudget::default()).unwrap();
    assert!(p.textures[0].is_none());
    assert!(
        matches!(p.info.residency.textures[0].fate, Fate::Unreadable(_)),
        "{:?}",
        p.info.lines()
    );
}

// ------------------------------------------------------------------------------------------------- the lit path

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// One frame of `bytes` at [`SIZE`], every wgpu validation error caught.
fn draw(gpu: &Gpu, bytes: Vec<u8>, control: &Arc<Control>) -> Picture {
    let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut scene = MeshyScene::new(
        gpu,
        FORMAT,
        Source::Bytes(bytes.into()),
        TextureBudget::default(),
        control.clone(),
    );
    let picture = render(gpu, &mut scene, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(pollster::block_on(scope.pop()).map(|e| e.to_string()), None);
    assert!(
        control.report().expect("loaded").is_ok(),
        "{:?}",
        control.report()
    );
    picture
}

fn luma(p: [u8; 4]) -> f32 {
    0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
}

/// The share of pixels that are not the ground, their mean luma, and the brightest one's.
fn stats(picture: &Picture) -> (f32, f32, f32) {
    let ground = super::gpu::GROUND.map(|c| c * 255.0);
    let (mut covered, mut sum, mut peak) = (0usize, 0.0f32, 0.0f32);
    for px in picture.rgba.as_chunks::<4>().0.iter() {
        let off = (0..3)
            .map(|k| (f32::from(px[k]) - ground[k]).abs())
            .fold(0.0, f32::max);
        if off > 6.0 {
            covered += 1;
            let l = luma([px[0], px[1], px[2], px[3]]);
            sum += l;
            peak = peak.max(l);
        }
    }
    let total = (picture.width * picture.height) as f32;
    (covered as f32 / total, sum / covered.max(1) as f32, peak)
}

#[test]
fn a_registered_source_refuses_unknown_formats_and_converter_errors() {
    use crate::registry::{GlbNormalizer, NormalizedGlb};
    use vulpine_gpui_scene3d::registry::FormatRegistry;

    fn refuse(_: &[u8]) -> Result<NormalizedGlb<'_>, String> {
        Err("unsupported content".into())
    }
    let mut loaders = FormatRegistry::<GlbNormalizer>::new();
    loaders
        .register("example", GlbNormalizer::new(refuse))
        .unwrap();
    let loaders = Arc::new(loaders);
    for (name, expected) in [
        ("asset.unknown", "no registered model loader"),
        ("asset.example", "unsupported content"),
    ] {
        let source = Source::Registered {
            name: name.into(),
            bytes: Arc::from(&b"input"[..]),
            loaders: loaders.clone(),
        };
        assert!(prepare(&source, TextureBudget::default())
            .err()
            .unwrap()
            .contains(expected));
    }
}

#[test]
fn a_consumer_registered_converter_reaches_the_renderer_and_reports_findings() {
    use crate::registry::{GlbNormalizer, NormalizedGlb};
    use std::borrow::Cow;
    use vulpine_gpui_scene3d::registry::FormatRegistry;

    fn convert(bytes: &[u8]) -> Result<NormalizedGlb<'_>, String> {
        if bytes != b"test format" {
            return Err("invalid test format".into());
        }
        Ok(NormalizedGlb {
            bytes: Cow::Borrowed(fixture::FOX),
            findings: vec!["test conversion finding".into()],
        })
    }
    let mut loaders = FormatRegistry::<GlbNormalizer>::new();
    loaders
        .register("example", GlbNormalizer::new(convert))
        .unwrap();
    let source = Source::Registered {
        name: "fox.EXAMPLE".into(),
        bytes: Arc::from(&b"test format"[..]),
        loaders: Arc::new(loaders),
    };
    let gpu = gpu();
    let control = Arc::new(Control::default());
    let mut scene = MeshyScene::new(
        &gpu,
        FORMAT,
        source,
        TextureBudget::default(),
        control.clone(),
    );
    let picture = render(&gpu, &mut scene, SIZE, 1.0, 0.0).expect("drawn");
    assert!(
        stats(&picture).0 > 0.01,
        "the converted fox must paint pixels"
    );
    let info = control.report().expect("loaded").expect("valid");
    assert!(info.findings.iter().any(|f| f == "test conversion finding"));
    assert_eq!(info.rig.unwrap().clips.len(), 3);
}

#[test]
fn the_registered_glb_loader_draws_the_rigged_khronos_fox() {
    let gpu = gpu();
    let control = Arc::new(Control::default());
    let picture = draw(&gpu, fixture::FOX.to_vec(), &control);
    let (coverage, _, _) = stats(&picture);
    assert!(
        coverage > 0.01,
        "the fox must paint visible pixels: {coverage}"
    );
    let info = control.report().unwrap().unwrap();
    assert!(info.vertices > 0 && info.triangles > 0 && info.draws > 0);
    let rig = info.rig.expect("the fox retains its rig");
    assert_eq!(
        rig.clips
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["Survey", "Walk", "Run"]
    );
}

#[test]
fn the_lit_sphere_fills_its_frame_and_rests() {
    let gpu = gpu();
    let control = Arc::new(Control::default());
    let picture = draw(&gpu, fixture::sphere(&SphereSpec::default()), &control);
    let (coverage, mean, peak) = stats(&picture);
    assert!((0.25..0.75).contains(&coverage), "coverage {coverage}");
    assert!(
        mean > 8.0 && peak > mean + 40.0,
        "mean {mean} peak {peak}: a lit sphere with a highlight"
    );
    // the corners are the ground, the center is the model
    assert_eq!(
        picture.pixel(0, 0)[..3],
        super::gpu::GROUND.map(|c| (c * 255.0).round() as u8)[..3]
    );
    assert_eq!(picture.wake, Wake::Idle);
    let info = control.report().unwrap().unwrap();
    assert_eq!((info.draws, info.triangles), (1, 32 * 48 * 2));
}

#[test]
fn ior_and_specular_change_the_highlight() {
    let gpu = gpu();
    let peak = |spec: SphereSpec| {
        stats(&draw(
            &gpu,
            fixture::sphere(&spec),
            &Arc::new(Control::default()),
        ))
        .2
    };
    let air = peak(SphereSpec {
        ior: Some(1.0),
        ..SphereSpec::default()
    });
    let glass = peak(SphereSpec {
        ior: Some(1.5),
        ..SphereSpec::default()
    });
    let dense = peak(SphereSpec {
        ior: Some(2.4),
        ..SphereSpec::default()
    });
    println!(
        "MESHY_PEAKS {}",
        json!({"ior_1.0": air, "ior_1.5": glass, "ior_2.4": dense})
    );
    // F0 0 at ior 1, 0.04 at 1.5, 0.17 at 2.4: the highlight grows with it
    assert!(
        air + 20.0 < glass && glass + 20.0 < dense,
        "air {air} glass {glass} dense {dense}"
    );
    let dull = peak(SphereSpec {
        specular: Some((0.0, [1.0; 3])),
        ..SphereSpec::default()
    });
    assert!(dull + 20.0 < glass, "specular 0: {dull} vs {glass}");
    let tinted = draw(
        &gpu,
        fixture::sphere(&SphereSpec {
            specular: Some((1.0, [0.2, 0.2, 1.0])),
            ior: Some(2.4),
            ..SphereSpec::default()
        }),
        &Arc::new(Control::default()),
    );
    let brightest = tinted
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .max_by(|a, b| luma([a[0], a[1], a[2], 0]).total_cmp(&luma([b[0], b[1], b[2], 0])))
        .unwrap();
    assert!(
        brightest[2] > brightest[0] + 20,
        "a blue specular color tints the highlight: {brightest:?}"
    );
}

#[test]
fn a_file_without_the_extensions_draws_as_their_defaults_and_the_core_look_ignores_them() {
    let gpu = gpu();
    let plain = draw(
        &gpu,
        fixture::sphere(&SphereSpec::default()),
        &Arc::new(Control::default()),
    );
    let explicit = draw(
        &gpu,
        fixture::sphere(&SphereSpec {
            ior: Some(1.5),
            specular: Some((1.0, [1.0; 3])),
            ..SphereSpec::default()
        }),
        &Arc::new(Control::default()),
    );
    assert!(
        plain.rgba == explicit.rgba,
        "the defaults are core glTF's look"
    );
    let core = Arc::new(Control::default());
    core.set_look(Materials::Core);
    let dense_core = draw(
        &gpu,
        fixture::sphere(&SphereSpec {
            ior: Some(2.4),
            ..SphereSpec::default()
        }),
        &core,
    );
    assert!(
        dense_core.rgba == plain.rgba,
        "core glTF draws ior 1.5 whatever the file says"
    );
}

#[test]
fn the_showcase_fixture_exercises_a_real_dielectric_difference() {
    let gpu = gpu();
    let file = Arc::new(Control::default());
    let core = Arc::new(Control::default());
    core.set_look(Materials::Core);
    let bytes = fixture::showcase();
    let file_picture = draw(&gpu, bytes.clone(), &file);
    let core_picture = draw(&gpu, bytes, &core);
    let changed = file_picture
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(core_picture.rgba.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a[..3] != b[..3])
        .count();
    assert!(
        changed > 0,
        "the default comparison must exercise non-default dielectric inputs"
    );
    let file_info = file.report().unwrap().unwrap();
    let core_info = core.report().unwrap().unwrap();
    assert_eq!(file_info.materials[0].ior, 2.4);
    assert_eq!(file_info.residency, core_info.residency);
    assert_eq!(file_picture.wake, Wake::Idle);
    assert_eq!(core_picture.wake, Wake::Idle);
    println!("MESHY_SHOWCASE_COMPARISON changed_pixels={changed}");
}

#[test]
fn a_textured_model_shows_its_texture_and_both_materials() {
    let gpu = gpu();
    let control = Arc::new(Control::default());
    let picture = draw(&gpu, fixture::showcase(), &control);
    let (coverage, _, _) = stats(&picture);
    assert!(coverage > 0.2, "coverage {coverage}");
    let (mut orange, mut cream, mut gold) = (0, 0, 0);
    for px in picture.rgba.as_chunks::<4>().0.iter() {
        let (r, g, b) = (i32::from(px[0]), i32::from(px[1]), i32::from(px[2]));
        if r > 120 && r - b > 90 && g < r - 40 {
            orange += 1;
        }
        if r > 150 && g > 130 && (r - b) < 60 {
            cream += 1;
        }
        if r > 90 && g > 60 && b < g - 25 && r - g < 60 && g > r / 2 {
            gold += 1;
        }
    }
    assert!(
        orange > 100 && cream > 100 && gold > 100,
        "orange {orange} cream {cream} gold {gold}"
    );
    let info = control.report().unwrap().unwrap();
    assert_eq!(info.draws, 2);
    assert!(
        info.materials.iter().all(|m| m.has_specular),
        "{:?}",
        info.materials
    );
}

#[test]
fn a_turn_plays_then_rests_and_a_broken_file_draws_the_ground() {
    let gpu = gpu();
    let control = Arc::new(Control::default());
    let mut scene = MeshyScene::new(
        &gpu,
        FORMAT,
        Source::Bytes(fixture::sphere(&SphereSpec::default()).into()),
        TextureBudget::default(),
        control.clone(),
    );
    assert_eq!(
        render(&gpu, &mut scene, SIZE, 1.0, 0.0).unwrap().wake,
        Wake::Idle
    );
    control.spin();
    assert_eq!(
        render(&gpu, &mut scene, SIZE, 1.0, 1.0).unwrap().wake,
        Wake::Frame
    );
    assert_eq!(
        render(&gpu, &mut scene, SIZE, 1.0, 1.0 + SPIN_S / 2.0)
            .unwrap()
            .wake,
        Wake::Frame
    );
    assert_eq!(
        render(&gpu, &mut scene, SIZE, 1.0, 1.0 + SPIN_S + 0.1)
            .unwrap()
            .wake,
        Wake::Idle
    );
    assert_eq!(control.rests.load(std::sync::atomic::Ordering::Relaxed), 2);
    // a file that is not a model: the report says why, the scene draws its ground and rests
    let bad = Arc::new(Control::default());
    let mut scene = MeshyScene::new(
        &gpu,
        FORMAT,
        Source::Bytes(Arc::from(&b"not a model"[..])),
        TextureBudget::default(),
        bad.clone(),
    );
    let picture = render(&gpu, &mut scene, SIZE, 1.0, 0.0).unwrap();
    assert_eq!(picture.wake, Wake::Idle);
    assert_eq!(stats(&picture).0, 0.0);
    assert!(bad.report().unwrap().unwrap_err().contains("not a GLB"));
}

/// The ASTC question (spark.js's next step): does the device grant TEXTURE_COMPRESSION_ASTC when asked, and
/// does an Astc 4x4 texture create and fill without an error. Not asked: the RGBA8 path above needs none of it.
#[test]
fn astc_is_granted_when_wished_and_a_block_texture_creates() {
    let gpu = Gpu::headless_with(&super::wish()).expect("a Metal device");
    let offered = gpu
        .adapter
        .features()
        .contains(wgpu::Features::TEXTURE_COMPRESSION_ASTC);
    assert_eq!(super::astc_granted(&gpu), offered);
    println!(
        "MESHY_ASTC {}",
        json!({"adapter": gpu.adapter.get_info().name, "offered": offered})
    );
    if !offered {
        return;
    }
    let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let format = wgpu::TextureFormat::Astc {
        block: wgpu::AstcBlock::B4x4,
        channel: wgpu::AstcChannel::UnormSrgb,
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("astc probe"),
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    // 16 x 16 blocks of 16 bytes: a quarter of RGBA8's 16 KiB
    gpu.queue.write_texture(
        texture.as_image_copy(),
        &[0u8; 16 * 16 * 16],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(16 * 16),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([]);
    assert_eq!(pollster::block_on(scope.pop()).map(|e| e.to_string()), None);
}

/// The variable the local measurement reads the user's model path from (never committed, never a fixture); the library's own
/// code names none (the app keeps the vulpine name, as the showcase's Meshy tile does).
const ENV_PATH: &str = "VULPINE_MESHY_GLB";

/// The operator's own model, read in place (never committed): `VULPINE_MESHY_GLB=<path> cargo test --features meshy --lib
/// meshy::tests::measure_local -- --ignored --nocapture`. One `MESHY_MEASURE` line of JSON: the report, the first
/// frame, the frame time over 60 turntable frames at 1600x1000 and the process footprint before and after.
#[test]
#[ignore = "a model of your own by path (VULPINE_MESHY_GLB), never a fixture; run by name"]
fn measure_local() {
    let Some(path) = std::env::var_os(ENV_PATH) else {
        panic!("set {ENV_PATH} to a .glb path");
    };
    let gpu = Gpu::headless_with(&super::wish()).expect("a Metal device");
    let base = footprint();
    let control = Arc::new(Control::default());
    let budget = super::budget_for(&gpu, residency::DEFAULT_BUDGET_BYTES, Policy::Downscale);
    let mut scene = MeshyScene::new(
        &gpu,
        FORMAT,
        Source::Path(path.into()),
        budget,
        control.clone(),
    );
    let off = vulpine_gpui_surface::offscreen::Offscreen::new(&gpu, (1600, 1000));
    let first = std::time::Instant::now();
    off.draw(&gpu, &mut scene, 0.0, 2.0);
    let _ = off.read_rgba(&gpu);
    let first_ms = first.elapsed().as_secs_f64() * 1e3;
    let loaded = footprint();
    control.spin();
    let start = std::time::Instant::now();
    for k in 0..60 {
        off.draw(&gpu, &mut scene, 1.0 + f64::from(k) / 60.0, 2.0);
    }
    let _ = off.read_rgba(&gpu);
    let frame_ms = start.elapsed().as_secs_f64() * 1e3 / 60.0;
    let mib = |b: u64| b as f64 / 1_048_576.0;
    let report = control.report();
    println!(
        "MESHY_MEASURE {}",
        json!({
            "report": report.as_ref().map(|r| r.as_ref().map(super::Info::lines)),
            "first_frame_ms_with_load": first_ms,
            "frame_ms_with_wait": frame_ms,
            "footprint_mib_before": mib(base),
            "footprint_mib_loaded": mib(loaded),
            "footprint_mib_after": mib(footprint()),
            "astc_granted": super::astc_granted(&gpu),
        })
    );
    assert!(matches!(report, Some(Ok(_))), "{report:?}");
}

/// The process's own `phys_footprint` (proc_pid_rusage, flavor 4), bytes (as the VRM receipt reads it).
fn footprint() -> u64 {
    #[repr(C)]
    struct RusageV4 {
        uuid: [u8; 16],
        fields: [u64; 40],
    }
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageV4) -> i32;
    }
    let mut info = RusageV4 {
        uuid: [0; 16],
        fields: [0; 40],
    };
    // SAFETY: a plain out-buffer the size of rusage_info_v4 or larger.
    let rc = unsafe { proc_pid_rusage(std::process::id() as i32, 4, &mut info) };
    if rc == 0 {
        info.fields[7]
    } else {
        0
    }
}

/// The frame's center moves toward a lopsided model's heavy side, and a centered frame stays put.
#[test]
fn the_frame_centres_a_lopsided_model_on_the_starting_view() {
    // a tall block at the origin and a small one far to its right: their sphere's center is not their drawn middle
    let points = [
        [-0.5, 0.0, -0.5],
        [-0.5, 2.0, 0.5],
        [0.5, 2.0, -0.5],
        [0.5, 0.0, 0.5],
        [2.5, 0.0, -0.2],
        [2.9, 0.4, 0.2],
    ];
    let sphere = ([1.2, 1.0, 0.0], 2.2);
    let once = super::gpu::centered(sphere, &points);
    assert_ne!(once.0, sphere.0, "a lopsided model moves the frame");
    assert_eq!(
        once.1, sphere.1,
        "the radius (the model's size on the view) is kept"
    );
    let twice = super::gpu::centered(once, &points);
    for d in 0..3 {
        assert!(
            (twice.0[d] - once.0[d]).abs() < 1e-3,
            "a centered frame stays put: {once:?} then {twice:?}"
        );
    }
}
