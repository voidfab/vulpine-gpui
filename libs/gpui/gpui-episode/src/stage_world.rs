//! The stage's worlds: a glTF file loaded into a scene with its light rig, and the named-node conventions read from
//! the file's own node names.

use super::*;

/// A glTF file's own JSON, out of its text or its binary form.
fn file_json(bytes: &[u8]) -> Result<serde_json::Value, String> {
    let json = if bytes.starts_with(b"glTF") {
        // A binary glTF: a 12-byte header, then the JSON chunk's length and type before its bytes.
        let length = bytes
            .get(12..16)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or("a binary glTF shorter than its header")?;
        length
            .checked_add(20)
            .and_then(|end| bytes.get(20..end))
            .ok_or("a JSON chunk longer than the file")?
    } else {
        bytes
    };
    serde_json::from_slice(json).map_err(|e| format!("its JSON: {e}"))
}

/// The entries of the glTF's top-level list `name`.
fn listed<'json>(json: &'json serde_json::Value, name: &str) -> &'json [serde_json::Value] {
    json.get(name)
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// Every node of a glTF file with its name as the file writes it, in the file's node order. three's loader (and so
/// three-rs's) sanitizes names for property bindings, dropping `.`, `:`, `/`, `[` and `]` (`shot.meadow` becomes
/// `shotmeadow`), so the conventions are read from the file's own JSON and paired with `Gltf::nodes` by index.
fn file_nodes(json: &serde_json::Value, nodes: &[ObjectRef]) -> Vec<(String, ObjectRef)> {
    listed(json, "nodes")
        .iter()
        .zip(nodes)
        .filter_map(|(def, node)| {
            let name = def.get("name")?.as_str()?;
            Some((name.to_string(), node.clone()))
        })
        .collect()
}

/// `uri` with its `%2e` escapes read; a `%` before anything but two hex digits stays as it is.
fn percent_decoded(uri: &str) -> String {
    let digit = |b: Option<&u8>| b.and_then(|b| char::from(*b).to_digit(16));
    let bytes = uri.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        match (b, digit(bytes.get(i + 1)), digit(bytes.get(i + 2))) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            _ => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Refuses a buffer or image the glTF names outside the package. The loader joins a name to the glTF's folder and reads
/// whatever that is, so `..`, an absolute path, an address or a link out of the package would be followed. A file that
/// is only missing is the loader's to report. A name is held to this as it is written and percent-decoded, as a loader
/// may read it either way.
fn check_uris(root: &Path, folder: &Path, json: &serde_json::Value) -> Result<(), String> {
    for part in ["buffers", "images"] {
        for entry in listed(json, part) {
            let Some(uri) = entry.get("uri").and_then(serde_json::Value::as_str) else {
                continue;
            };
            if uri.starts_with("data:") {
                continue;
            }
            let leaves = |uri: &str| {
                let path = folder.join(uri);
                uri.contains("://")
                    || !crate::manifest::inside(uri)
                    || (path.exists() && !crate::manifest::really_inside(root, &path))
            };
            if leaves(uri) || leaves(&percent_decoded(uri)) {
                return Err(format!("{part} {uri:?} must stay inside the package"));
            }
        }
    }
    Ok(())
}

/// A glTF file of the package (`what` it is, for the error) and its own JSON.
fn load_gltf(
    package: &EpisodePackage,
    what: &str,
    file: &str,
) -> Result<(Gltf, serde_json::Value), EpisodeError> {
    let path = package.file(what, file)?;
    let bad = |why: String| EpisodeError::Stage(format!("{}: {why}", path.display()));
    let bytes = std::fs::read(&path).map_err(|e| bad(e.to_string()))?;
    let json = file_json(&bytes).map_err(bad)?;
    let folder = path.parent().unwrap_or(&package.root);
    check_uris(&package.root, folder, &json).map_err(bad)?;
    let gltf =
        GltfLoader::parse(&bytes, folder.to_path_buf()).map_err(|e| bad(format!("{e:?}")))?;
    Ok((gltf, json))
}

/// The nodes whose file name starts with `prefix`, with the rest of the name.
fn named_children(nodes: &[(String, ObjectRef)], prefix: &str) -> Vec<(String, ObjectRef)> {
    nodes
        .iter()
        .filter_map(|(name, node)| Some((name.strip_prefix(prefix)?.to_string(), node.clone())))
        .collect()
}

pub(super) fn load_world(
    package: &EpisodePackage,
    file: &str,
    light: &EpisodeLight,
) -> Result<World, EpisodeError> {
    let (gltf, json) = load_gltf(package, "scene", file)?;
    let mut scene = Scene::new();
    let sky = rgb(light.sky_rgb(), 0x9f_b7_d9);
    scene.background = Some(Background::Color(sky));
    if let Some([near, far]) = light.fog {
        scene.fog = Some(SceneFog::Linear(Fog::new(sky, near, far)));
    }
    let camera = PerspectiveCamera::new(42.0, 16.0 / 9.0, 0.05, 200.0);
    camera.node.borrow_mut().position.set(0.0, 1.6, 6.0);
    scene.add(&camera.node);
    let hemisphere = HemisphereLight::new(
        sky,
        rgb(light.ground_rgb(), 0x2a_22_38),
        light.hemisphere_intensity,
    );
    scene.add(&hemisphere);
    let sun = DirectionalLight::new(rgb(light.sun_rgb(), 0xff_ff_ff), light.sun_intensity);
    let d = light.sun_direction;
    sun.borrow_mut()
        .position
        .set(-d[0] * 10.0, -d[1] * 10.0, -d[2] * 10.0);
    scene.add(&sun);
    scene.add(&gltf.scene);
    gltf.scene.update_matrix_world(true);
    let named = file_nodes(&json, &gltf.nodes);

    let shots = named_children(&named, "shot.")
        .into_iter()
        .map(|(name, node)| (name, Pose::of(&node)))
        .collect();
    let movers = |prefix: &str| -> Vec<Mover> {
        named_children(&named, prefix)
            .into_iter()
            .enumerate()
            .map(|(index, (_, node))| {
                let at = node.get_world_position();
                let (turn, local) = {
                    let object = node.borrow();
                    (object.quaternion, object.position)
                };
                Mover {
                    node,
                    rest_turn: turn,
                    rest_at: [local.x, local.y, local.z],
                    ground: [at.x, at.z],
                    phase: scatter(index) * std::f64::consts::TAU,
                }
            })
            .collect()
    };
    let sway = movers("sway.");
    let floats = movers("float.");
    let marks = named_children(&named, "mark.")
        .into_iter()
        .map(|(name, node)| (name, Pose::of(&node)))
        .collect();

    let mut lamps = Vec::new();
    for (name, node) in named_children(&named, "lamp.") {
        if name.contains('.') {
            continue;
        }
        let at = node.get_world_position();
        let warm = Color::from_hex(0xff_b8_60);
        let light = PointLight::new(warm, 0.0, 9.0);
        light.borrow_mut().position.set(at.x, at.y + 0.1, at.z);
        scene.add(&light);
        let flame: Vec<ObjectRef> = node.borrow().children.clone();
        for child in &flame {
            child.borrow_mut().visible = false;
        }
        lamps.push(Lamp {
            name,
            light,
            flame,
            level: Tween::still(0.0),
        });
    }

    let mut actors = Vec::new();
    for (id, node) in named_children(&named, "actor.") {
        let Some(entry) = package.manifest.actors.get(&id) else {
            continue;
        };
        let (actor, _) = load_gltf(package, "actor", &entry.file)?;
        actor
            .scene
            .borrow_mut()
            .scale
            .set(entry.scale, entry.scale, entry.scale);
        node.add(&actor.scene);
        let mut mixer = AnimationMixer::new(Box::new(actor.scene_resolver()));
        let clips = actor
            .animations
            .iter()
            .map(|clip| (clip.name.clone(), mixer.clip_action(clip, None, None)))
            .collect();
        actors.push(Placement {
            actor: id,
            root: node.clone(),
            glide: None,
            mixer,
            clips,
            playing: None,
        });
    }

    let weather: BTreeMap<String, ObjectRef> = named_children(&named, "weather.")
        .into_iter()
        .filter(|(name, _)| !name.contains('.'))
        .collect();
    for node in weather.values() {
        node.borrow_mut().visible = false;
    }
    let rain = weather
        .get("rain")
        .map(|node| {
            node.borrow()
                .children
                .iter()
                .map(|drop| {
                    let p = drop.borrow().position;
                    (drop.clone(), [p.x, p.y, p.z])
                })
                .collect()
        })
        .unwrap_or_default();

    let scene = Rc::new(RefCell::new(scene));
    Ok(World {
        file: file.to_string(),
        scene,
        camera: Rc::new(RefCell::new(camera)),
        hemisphere,
        sun,
        shots,
        sway,
        floats,
        lamps,
        actors,
        weather,
        rain,
        marks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// three's loader names `shot.wide` `shotwide`; the stage reads the file's own names, paired by node index.
    #[test]
    fn conventions_are_read_by_the_names_the_file_writes() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny/scenes/room.glb");
        let gltf = GltfLoader::load(&path).expect("the tiny room");
        let loaded: Vec<String> = gltf.nodes.iter().map(|n| n.borrow().name.clone()).collect();
        assert!(
            loaded.contains(&"shotwide".to_string()),
            "three-rs sanitizes: {loaded:?}"
        );
        let json = file_json(&std::fs::read(&path).expect("its bytes")).expect("its JSON");
        let named = file_nodes(&json, &gltf.nodes);
        let shots = named_children(&named, "shot.");
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].0, "wide");
        assert_eq!(shots[0].1.borrow().name, "shotwide");
        assert_eq!(named_children(&named, "actor.")[0].0, "fox");
        assert_eq!(named_children(&named, "lamp.")[0].0, "porch");
    }

    /// A package in a folder of its own whose one scene is the glTF text `gltf`, removed when dropped.
    struct Made(EpisodePackage);

    impl Made {
        fn new(name: &str, gltf: &str) -> Made {
            let root = std::env::temp_dir().join(format!("stage-{name}-{}", std::process::id()));
            std::fs::create_dir_all(root.join("scenes/deep")).expect("a folder");
            std::fs::write(root.join("scenes/a.gltf"), gltf).expect("the scene");
            std::fs::write(root.join("scenes/inner.bin"), [0u8; 4]).expect("its buffer");
            std::fs::write(root.join("story.ink"), "Hi.\n").expect("the story");
            std::fs::write(
                root.join("episode.toml"),
                "id = \"a\"\ntitle = \"A\"\nversion = \"0.1.0\"\nentry = \"a\"\nstory = \"story.ink\"\n\
                 [scenes.a]\nfile = \"scenes/a.gltf\"\n",
            )
            .expect("the manifest");
            Made(EpisodePackage::open(&root).expect("opens"))
        }

        fn load(&self) -> Result<World, String> {
            load_world(&self.0, "scenes/a.gltf", &EpisodeLight::default())
                .map_err(|e| e.to_string())
        }
    }

    impl Drop for Made {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0.root);
        }
    }

    /// The loader follows a glTF's own file names (buffers and images) from the glTF's folder, wherever they lead: the
    /// stage refuses one that leaves the package before the loader sees it.
    #[test]
    fn a_glb_or_gltf_that_names_a_file_outside_the_package_is_refused() {
        let scene = |part: &str, uri: &str| {
            format!(
                "{{\"asset\":{{\"version\":\"2.0\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[]}}],\
                 \"{part}\":[{{\"uri\":\"{uri}\",\"byteLength\":4}}]}}"
            )
        };
        let outside = std::env::temp_dir().join(format!("stage-outside-{}", std::process::id()));
        std::fs::write(&outside, [0u8; 4]).expect("a file outside");
        // it starts inside the package and climbs out
        let climb = format!(
            "deep/../../../{}",
            outside.file_name().expect("a name").to_string_lossy()
        );
        let absolute = outside.to_string_lossy().to_string();
        for part in ["buffers", "images"] {
            for (n, uri) in [
                climb.as_str(),
                &absolute,
                "http://example.com/a.bin",
                // a uri may be written percent-encoded
                "%2e%2e/%2E%2E/outside.bin",
                "deep%2f..%2f..%2foutside.bin",
                "http%3a//example.com/a.bin",
            ]
            .into_iter()
            .enumerate()
            {
                let e = Made::new(&format!("{part}{n}"), &scene(part, uri))
                    .load()
                    .err()
                    .unwrap_or_else(|| panic!("{part} {uri} was followed"));
                assert!(e.contains("inside the package"), "{part} {uri}: {e}");
            }
            // a link in the package that leads out of it
            let made = Made::new(&format!("{part}-link"), &scene(part, "linked.bin"));
            std::os::unix::fs::symlink(&outside, made.0.root.join("scenes/linked.bin"))
                .expect("a link");
            let e = made
                .load()
                .err()
                .unwrap_or_else(|| panic!("the {part} link was followed"));
            assert!(e.contains("inside the package"), "{part}: {e}");
            // a percent-encoded name that stays inside is the loader's to find or miss
            for uri in ["in%6eer.bin", "100%.bin", "a%zz.bin"] {
                if let Err(e) = Made::new(&format!("{part}-encoded"), &scene(part, uri)).load() {
                    assert!(!e.contains("inside the package"), "{part} {uri}: {e}");
                }
            }
            // what stays inside loads as before
            for uri in ["inner.bin", "data:application/octet-stream;base64,AAAAAA=="] {
                Made::new(&format!("{part}-ok"), &scene(part, uri))
                    .load()
                    .unwrap_or_else(|e| panic!("{part} {uri}: {e}"));
            }
        }
        let _ = std::fs::remove_file(&outside);
    }
}
