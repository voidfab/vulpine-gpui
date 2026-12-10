//! What the liquid strip's two headless gates share (`goo_gate`, `goo_drag_gate`): the strip in a window, a frame on
//! the held goo clock, the pointer, and the strip's colours.

use std::rc::Rc;
use std::sync::Mutex;

use vulpine_gpui_components::goo;
use vulpine_gpui_components::gpui::{
    div, point, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, Modifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PlatformInput,
    Render, Rgba, SharedString, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::segmented::{liquid_frames_asked, liquid_segments, segmented, OnPick};
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::gate::Headless;

/// The goo clock is process-wide: one test at a time.
pub static CLOCK: Mutex<()> = Mutex::new(());
pub const FRAME: f64 = 1.0 / 60.0;
pub const GROUND: u32 = 0x0012_141a;
pub const WINDOW: (f32, f32) = (360.0, 72.0);
/// The strip's top left in the window.
pub const AT: (f32, f32) = (24.0, 22.0);

pub fn items() -> Vec<(SharedString, SharedString)> {
    vec![
        ("system".into(), "Follow the system".into()),
        ("dark".into(), "Dark".into()),
        ("light".into(), "Light".into()),
    ]
}

pub struct Strip {
    pub id: &'static str,
    pub current: SharedString,
    pub picks: Vec<SharedString>,
}

impl Render for Strip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let on_pick: OnPick = Rc::new(move |key, _, cx| {
            let key = key.clone();
            let _ = weak.update(cx, |s, cx| {
                s.current = key.clone();
                s.picks.push(key);
                cx.notify();
            });
        });
        div().size_full().bg(rgb(GROUND)).child(
            div()
                .absolute()
                .left(px(AT.0))
                .top(px(AT.1))
                .child(segmented(
                    self.id,
                    "Appearance",
                    &items(),
                    &self.current,
                    on_pick,
                )),
        )
    }
}

/// One frame on: the clock a frame later, a draw; answers the frames the strip asked for and the goo it painted.
pub fn frame(gate: &mut Headless, window: AnyWindowHandle, t: &mut f64) -> (usize, u64) {
    *t += FRAME;
    goo::hold_clock(Some(*t));
    let (asked, painted) = (liquid_frames_asked(), goo::this_thread().paints);
    gate.draw(window).expect("draws");
    // the GPU's paints run when the frame is rendered
    gate.capture(window).expect("captures");
    // no platform frame loop here: deliver the frame the strip asked for, as the window's next vsync would
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window");
    (
        liquid_frames_asked() - asked,
        goo::this_thread().paints - painted,
    )
}

pub fn send(gate: &mut Headless, window: AnyWindowHandle, input: PlatformInput) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(input, cx);
        })
        .expect("the window");
}

/// Each segment's centre in the strip `id` (window points), where the strip last laid it out.
pub fn centres(id: &'static str) -> [f32; 3] {
    let bounds = liquid_segments(id, &items());
    std::array::from_fn(|i| {
        let b = bounds[i].expect("the segment was laid out");
        f32::from(b.center().x)
    })
}

/// A strip as the window's own root view (no gpui-component Root around it): the drag's preview draws in the strip's
/// view, which a cached parent would keep from drawing again (not done yet).
pub fn open_bare(
    gate: &mut Headless,
    id: &'static str,
    current: &str,
) -> (AnyWindowHandle, Entity<Strip>) {
    let handle: WindowHandle<Strip> = gate
        .open("vulpine · liquid strip", WINDOW.0, WINDOW.1, |_, cx| {
            cx.new(|_| Strip {
                id,
                current: current.to_string().into(),
                picks: Vec::new(),
            })
        })
        .expect("the strip opens headless");
    let strip = gate
        .app()
        .read_window(&handle, |root, _| root)
        .expect("the strip");
    (handle.into(), strip)
}

pub fn mouse(gate: &mut Headless, window: AnyWindowHandle, kind: &str, x: f32) {
    let position = point(px(x), px(AT.1 + 10.0));
    let modifiers = Modifiers::default();
    let input = match kind {
        "down" => PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }),
        "move" => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers,
        }),
        // a move with no button held: the release was lost (the window lost it, or the app switched)
        "hover" => PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        }),
        _ => PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count: 1,
        }),
    };
    send(gate, window, input);
}

pub fn quiet() -> [u8; 3] {
    let c: Rgba = theme::rgb(theme::role::QUIET);
    [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)
}

pub fn near(p: [u8; 3], q: [u8; 3]) -> u32 {
    (0..3).map(|i| u32::from(p[i].abs_diff(q[i]))).sum()
}
