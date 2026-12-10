//! The kit's gate tests' app: libs/gpui/gpui-gate is the kit's dev-dependency without its `kit` feature (a unit test
//! would link a second copy of the kit), so `Headless::new` is not there; this sets the kit up the way it does.

use vulpine_gpui_gate::gate::Headless;

/// A headless app with the kit set up (`vulpine_gpui_components::init`, menus and cards landing whole).
pub fn headless() -> Headless {
    let gate = Headless::with_init(vulpine_gpui_components::init);
    vulpine_gpui_components::presence::land_at_once(true);
    gate
}
