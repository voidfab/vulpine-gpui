use crate::registry::{FormatRegistry, RegistryError};

#[test]
fn explicit_formats_are_case_insensitive_and_duplicates_never_replace_a_loader() {
    let mut registry = FormatRegistry::new();
    assert!(registry.is_empty());
    registry.register("ObJ", 1).unwrap();
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.for_filename("models/Fox.OBJ"), Some(&1));
    assert_eq!(registry.for_filename("no-extension"), None);
    assert_eq!(registry.for_filename("fox.glb"), None);
    assert!(matches!(
        registry.register("obj", 2),
        Err(RegistryError::Duplicate(_))
    ));
    assert_eq!(registry.for_filename("fox.obj"), Some(&1));
}

#[test]
fn invalid_keys_are_refused_without_adding_a_format() {
    let mut registry = FormatRegistry::new();
    for key in [
        "",
        ".glb",
        "gl/b",
        "gl b",
        "é",
        "thisextensionislongerthanthirtytwo",
    ] {
        assert!(
            matches!(
                registry.register(key, ()),
                Err(RegistryError::InvalidExtension(_))
            ),
            "{key:?}"
        );
    }
    assert!(registry.is_empty());
}
