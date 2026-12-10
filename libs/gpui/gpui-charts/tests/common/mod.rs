//! The set-up the gate tests and the stills examples share.

use vulpine_gpui_gate::gate::Headless;

/// A headless app with the kit set up and motion landing at once, as the gate's `Headless::new` does under its `kit`
/// feature. This crate takes the gate without `kit`: a test run over the whole library workspace unifies the members'
/// dev-dependency features, and the gate's `kit` would link a second copy of the kit into the kit's own unit tests,
/// where GPUI refuses an action registered twice.
pub fn kit_headless() -> Headless {
    let gate = Headless::with_init(vulpine_gpui_components::init);
    vulpine_gpui_components::presence::land_at_once(true);
    gate
}
