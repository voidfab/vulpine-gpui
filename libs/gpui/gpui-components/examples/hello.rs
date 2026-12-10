//! The kit in one window: a status and a button, each with its name for assistive technology. The library README's
//! first example, kept here so it builds with the workspace:
//! `cargo run --manifest-path libs/gpui/gpui-components/Cargo.toml --example hello`.

use vulpine_gpui_components::elements;
use vulpine_gpui_components::gpui::{
    div, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render, Styled,
    Window, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::theme::Tone;

struct Hello;

impl Render for Hello {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(24.0))
            .child(elements::status("link", "Link", "online", Tone::Ok))
            .child(elements::button("hello", "Say hello", "Hello"))
    }
}

fn main() {
    vulpine_gpui_components::gpui_platform::application().run(|cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        let bounds = Bounds::centered(None, size(px(360.0), px(160.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            let hello = cx.new(|_| Hello);
            cx.new(|cx| Root::new(hello, window, cx))
        })
        .expect("a window opens");
        cx.activate(true);
    });
}
