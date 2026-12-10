//! A kit window's `NSWindow.occlusionState()` bits, state by state (`vulpine_gpui_gate::occlusion_probe`). An Accessory
//! app that never activates; one JSON line per state. Opens two windows of its own for about 10 s.
//! `cargo run --example occlusion_probe --features gate,kit` (needs a display).

fn main() {
    vulpine_gpui_mac_shell::appkit::accessory_application().run(|cx| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        vulpine_gpui_mac_shell::appkit::accessory();
        match vulpine_gpui_gate::occlusion_probe::open_kit_subject(cx) {
            Ok(subject) => vulpine_gpui_gate::occlusion_probe::run(cx, "kit-window", subject),
            Err(e) => {
                println!("occlusion_probe: BLOCKED, {e}");
                std::process::exit(3);
            }
        }
    });
}
