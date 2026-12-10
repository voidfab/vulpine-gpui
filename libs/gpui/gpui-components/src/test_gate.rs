//! The kit's unit tests on the native gate. The gate is libs/gpui/gpui-gate's, a dev-dependency taken without its `kit`
//! feature: with it, a unit test would link a second copy of this crate whose actions GPUI registers twice, and the app
//! would refuse to start. [`headless`] sets up this copy instead, as `vulpine_gpui_gate::gate::Headless::new` does for
//! a window's tests.

/// A headless app with the kit set up (`crate::init`, menus and cards landing whole), as `Headless::new` under `kit`.
pub(crate) fn headless() -> vulpine_gpui_gate::gate::Headless {
    let gate = vulpine_gpui_gate::gate::Headless::with_init(crate::init);
    crate::presence::land_at_once(true);
    gate
}

/// The gate blesses a set with its own copy of the pins (it needs no kit to bless): it names the kit's.
#[test]
fn the_gates_pins_are_the_kits() {
    assert_eq!(vulpine_gpui_gate::gate::DRAWN_WITH, crate::PINS);
}
