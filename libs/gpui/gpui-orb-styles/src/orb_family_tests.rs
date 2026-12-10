//! The Glyph's faces reorganised. The orb's styles are offered under two faces: Orb, the thinking orbs (voice-ring's
//! Swell, Mosaic and Meridian, then thinking-orbs' Orbits, Ribbon, Web and Cube), and Shaders, every other style (the
//! face that was called Orb). Bricks, Voxel, the LED wall and Meadow are retired for good: a stored pick of one reads
//! as the default. Aura draws no fixed background.

use crate::{find, find_named, ids, OrbFamily, IRIS, STYLES};

/// The four retired shaders, by id and by the names a person said.
const RETIRED: [(&str, &str); 4] = [
    ("shdr-12", "Bricks"),
    ("shdr-24", "Voxel"),
    ("shdr-29", "LED wall"),
    ("shdr-30", "Meadow"),
];

#[test]
fn the_four_retired_shaders_are_gone_from_the_registry() {
    for (id, name) in RETIRED {
        assert!(find(id).is_none(), "{id} is still in the registry");
        assert!(find_named(name).is_none(), "{name} is still said");
        assert!(!ids().any(|i| i == id), "{id} is still listed");
        assert!(
            crate::registry::RETIRED.contains(&id),
            "{id} is not named retired"
        );
    }
    // Inkblot is its own style, not the LED wall it was drawn from: it stays.
    assert!(find("inkblot").is_some());
    assert_eq!(STYLES.len(), 30);
}

#[test]
fn a_stored_retired_or_unknown_style_reads_as_the_default() {
    for (id, _) in RETIRED {
        assert_eq!(crate::registry::current(id).id, IRIS.id, "{id}");
    }
    assert_eq!(crate::registry::current("no-such-style").id, IRIS.id);
    assert_eq!(
        crate::registry::current("swell").id,
        "swell",
        "a kept one is itself"
    );
    assert_eq!(crate::registry::current(" dither ").id, "dither", "trimmed");
}

#[test]
fn the_orb_face_holds_the_thinking_orbs_in_dks_order() {
    let orb: Vec<&str> = OrbFamily::Orb.styles().map(|s| s.id).collect();
    assert_eq!(
        orb,
        ["swell", "mosaic", "meridian", "orbits", "ribbon", "web", "cube"]
    );
    let shaders: Vec<&str> = OrbFamily::Shaders.styles().map(|s| s.id).collect();
    assert_eq!(
        shaders.len() + orb.len(),
        STYLES.len(),
        "every style is in one face"
    );
    for id in &orb {
        assert!(!shaders.contains(id), "{id} is in both faces");
        assert_eq!(OrbFamily::of_id(id), OrbFamily::Orb, "{id}");
    }
    // The face that was called Orb keeps its order (the registry's), the Iris and Signal among its first.
    assert_eq!(&shaders[..3], ["classic", "iris", "signal"]);
    for id in &shaders {
        assert_eq!(OrbFamily::of_id(id), OrbFamily::Shaders, "{id}");
    }
    // A retired or unknown id reads as the default's face.
    assert_eq!(OrbFamily::of_id("shdr-30"), OrbFamily::Shaders);
}

#[test]
fn the_two_faces_are_named_orb_and_shaders() {
    let named: Vec<(&str, &str)> = OrbFamily::ALL.iter().map(|f| (f.id(), f.name())).collect();
    assert_eq!(named, [("orb", "Orb"), ("shaders", "Shaders")]);
    assert_eq!(OrbFamily::by_id("shaders"), Some(OrbFamily::Shaders));
    assert_eq!(OrbFamily::by_id("orb"), Some(OrbFamily::Orb));
    assert_eq!(OrbFamily::by_id("cast"), None);
    // A press on a face puts on its first style when the worn one is the other face's: the Orb's Swell, the Iris.
    assert_eq!(OrbFamily::Orb.first().id, "swell");
    assert_eq!(OrbFamily::Shaders.first().id, IRIS.id);
}

#[test]
fn each_face_offers_its_own_styles_with_labs_as_the_registry_does() {
    // Every thinking orb is a Labs style today (the everyday eight are all shaders), so the Orb face is a Labs face:
    // with Labs off it offers nothing and is offered only while worn.
    assert_eq!(OrbFamily::Orb.offered(false).count(), 0);
    assert!(OrbFamily::Orb.labs());
    assert!(!OrbFamily::Shaders.labs());
    let everyday: Vec<&str> = OrbFamily::Shaders.offered(false).map(|s| s.name).collect();
    assert_eq!(
        everyday,
        ["Iris", "Signal", "Orbital", "Dither", "Storm", "Cloud", "Phosphor", "Inkblot"]
    );
    assert_eq!(OrbFamily::Orb.offered(true).count(), 7);
}

/// Aura draws no fixed background: the dark glass under its light is off as it ships, the bare light as upstream draws
/// it on its page.
#[test]
fn aura_ships_without_its_dark_glass() {
    let aura = find("aura").expect("aura");
    let ground = aura.param_index("ground").expect("Aura's glass knob");
    assert_eq!(
        aura.params[ground].default, 0.0,
        "Aura's glass is off as it ships"
    );
    for state in crate::OrbState::ALL {
        assert_eq!(aura.param_target(state, "ground"), Some(0.0), "{state:?}");
    }
}
