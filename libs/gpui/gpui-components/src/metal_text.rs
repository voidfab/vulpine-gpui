//! MetalText, the badge and the reflection, after metal-fx v2 (MIT, Copyright (c) 2026 Jakub Antalik; the material's
//! notices are `libs/gpui/gpui-looks/LICENSE-metal-fx`):
//!
//! - [`text`]: liquid metal inside a text's glyphs, their top edge in the inner shadow and their bottom edge lit, the
//!   cursor light on the glyphs under the pointer (metal-fx's `MetalText`);
//! - [`badge`]: metal-fx's "New" badge, a white pill under the material with a clean core under its label;
//! - [`reflection`]: a label beside a metal element ([`super::source_rim`]) catches that element's metal on its
//!   letterforms, as strongly as the element is near, and not behind an [`occluder`] (metal-fx's text reflection).
//!
//! The glyphs are CoreText's, rasterized once per text, size, weight and scale into an 8-bit coverage mask the painter
//! keeps as a texture. The motion is the rim's (0 frames at rest; the flow only while the pointer moves near, a hold
//! after it stops, a settle after a change; Reduce Motion a still metal). macOS, feature `metal-text`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use core_foundation::attributed_string::CFMutableAttributedString;
use core_foundation::base::{CFRange, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::string::CFString;
use core_graphics::base::kCGImageAlphaNone;
use core_graphics::color_space::CGColorSpace;
use core_graphics::context::CGContext;
use core_graphics::geometry::{CGPoint, CGRect, CGSize};
use core_text::font::{kCTFontEmphasizedSystemFontType, kCTFontSystemFontType};
use core_text::line::CTLine;
use core_text::string_attributes::{
    kCTFontAttributeName, kCTForegroundColorFromContextAttributeName,
};
use gpui::{canvas, div, px, Div, ParentElement, SharedString, Styled, Window};

use super::{paint_masked, step, Mask};
use vulpine_gpui_looks::metal::{Coverage, Light, MetalLook, Reflect, Ring, Sheet};

/// Device pixels per px the masks are drawn at.
pub const SCALE: u32 = 2;
/// The mask's gutter, device pixels (the inner shadow reads a pixel past the glyphs).
const MARGIN: u32 = 4;

thread_local! {
    static MASKS: RefCell<HashMap<u64, Arc<Mask>>> = RefCell::new(HashMap::new());
}

fn key_of(text: &str, size_px: f32, strong: bool) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    size_px.to_bits().hash(&mut h);
    strong.hash(&mut h);
    SCALE.hash(&mut h);
    h.finish()
}

/// `text` at `size_px` (semibold when `strong`) as an 8-bit coverage mask at [`SCALE`], kept per thread; none for
/// an empty string. The element's box is the mask less its gutter.
pub fn mask(text: &str, size_px: f32, strong: bool) -> Option<Arc<Mask>> {
    if text.trim().is_empty() || !size_px.is_finite() || size_px <= 0.0 {
        return None;
    }
    let key = key_of(text, size_px, strong);
    if let Some(m) = MASKS.with(|m| m.borrow().get(&key).cloned()) {
        return Some(m);
    }
    let kind = if strong {
        kCTFontEmphasizedSystemFontType
    } else {
        kCTFontSystemFontType
    };
    let font =
        core_text::font::new_ui_font_for_language(kind, f64::from(size_px * SCALE as f32), None);
    let string = CFString::new(text);
    let range = CFRange::init(0, string.char_len());
    let mut attributed = CFMutableAttributedString::new();
    attributed.replace_str(&string, CFRange::init(0, 0));
    // SAFETY: CoreText's attribute keys are immutable CFStrings that live for the process.
    unsafe {
        attributed.set_attribute(range, kCTFontAttributeName, &font);
        attributed.set_attribute(
            range,
            kCTForegroundColorFromContextAttributeName,
            &CFBoolean::true_value(),
        );
    }
    let line = CTLine::new_with_attributed_string(attributed.as_concrete_TypeRef());
    let b = line.get_typographic_bounds();
    let width = b.width.ceil() as u32 + 2 * MARGIN;
    let height = (b.ascent + b.descent).ceil() as u32 + 2 * MARGIN;
    let mut coverage = vec![0u8; (width * height) as usize];
    {
        let context = CGContext::create_bitmap_context(
            Some(coverage.as_mut_ptr().cast()),
            width as usize,
            height as usize,
            8,
            width as usize,
            &CGColorSpace::create_device_gray(),
            kCGImageAlphaNone,
        );
        context.set_gray_fill_color(0.0, 1.0);
        context.fill_rect(CGRect::new(
            &CGPoint::new(0.0, 0.0),
            &CGSize::new(f64::from(width), f64::from(height)),
        ));
        context.set_allows_font_smoothing(false);
        context.set_should_smooth_fonts(false);
        context.set_allows_antialiasing(true);
        context.set_should_antialias(true);
        context.set_gray_fill_color(1.0, 1.0);
        context.set_text_position(f64::from(MARGIN), f64::from(MARGIN) + b.descent);
        line.draw(&context);
    }
    let m = Arc::new(Mask {
        key,
        width,
        height,
        coverage,
        scale: SCALE,
        offset: [MARGIN, MARGIN],
    });
    MASKS.with(|masks| masks.borrow_mut().insert(key, m.clone()));
    Some(m)
}

/// The box a mask's text takes, px.
pub fn size_of(m: &Mask) -> [f32; 2] {
    let k = m.scale.max(1) as f32;
    [
        (m.width - 2 * m.offset[0]) as f32 / k,
        (m.height - 2 * m.offset[1]) as f32 / k,
    ]
}

fn pointer(window: &Window) -> Option<[f32; 2]> {
    let m = window.mouse_position();
    Some([f32::from(m.x), f32::from(m.y)])
}

/// `text` in liquid metal (`look`), `size_px` tall, semibold when `strong`; `inner` is the inner shadow (0..1).
/// The caller names it for the accessibility tree (a heading, a label).
pub fn text(
    text: impl Into<SharedString>,
    size_px: f32,
    strong: bool,
    look: MetalLook,
    inner: f32,
) -> Div {
    let text: SharedString = text.into();
    let Some(m) = mask(&text, size_px, strong) else {
        return div();
    };
    let [w, h] = size_of(&m);
    let content = m.key;
    div().w(px(w)).h(px(h)).relative().child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let id = window.window_handle().window_id();
                let reduced = super::reduced() || cx.reduce_motion();
                let s = step(
                    id,
                    bounds,
                    0.0,
                    0.0,
                    look,
                    content,
                    pointer(window),
                    reduced,
                );
                let size = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
                let mut ring = s
                    .ring
                    .mode(Coverage::Text)
                    .inner(inner)
                    .dented(None)
                    .glowing(None);
                ring.sheet = Sheet::new(size, 1.0);
                let light = s.pointer.filter(|_| !reduced).map(|at| Light {
                    at,
                    sigma: size[1] * 0.7,
                    amount: 0.9,
                });
                paint_masked(window, bounds, ring.lit(light), Some(m.clone()));
                if s.animating {
                    super::ask(window);
                }
                super::wake(window, bounds, size[1], s.animating, reduced);
            },
        )
        .absolute()
        .inset_0(),
    )
}

/// metal-fx's "New" badge: `words` (12 px semibold, ink #323232) on a white pill under `look`'s material, the
/// material dented toward the pointer and lit under it.
pub fn badge(words: impl Into<SharedString>, look: MetalLook) -> Div {
    let words: SharedString = words.into();
    let content = key_of(&words, 12.0, true);
    div()
        .relative()
        .flex_none()
        .px(px(11.0))
        .py(px(4.0))
        .rounded(px(999.0))
        .text_size(px(12.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(gpui::rgb(0x323232))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let id = window.window_handle().window_id();
                    let reduced = super::reduced() || cx.reduce_motion();
                    let h = f32::from(bounds.size.height);
                    let s = step(
                        id,
                        bounds,
                        h / 2.0,
                        0.0,
                        look,
                        content,
                        pointer(window),
                        reduced,
                    );
                    let light = s.pointer.filter(|_| !reduced).map(|at| Light {
                        at,
                        sigma: h * 0.8,
                        amount: 0.5,
                    });
                    let ring = s.ring.mode(Coverage::Badge).lit(light);
                    paint_masked(window, bounds, ring, None);
                    if s.animating {
                        super::ask(window);
                    }
                    super::wake(window, bounds, h, s.animating, reduced);
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(words)
}

/// A box that blocks reflections (metal-fx's occluder), recorded as `key` each frame it is drawn. Draw sources and
/// occluders before the labels that reflect them: a label reads what was recorded before it.
pub fn occluder(key: &'static str) -> impl gpui::IntoElement + Styled {
    canvas(
        |_, _, _| (),
        move |bounds, (), _, _| super::record(key, bounds, 0.0, MetalLook::default()),
    )
}

/// `text` (`size_px`, semibold when `strong`, in `ink`, straight RGBA) that catches the metal of the source rim
/// recorded as `source` on its letterforms, as strongly as that rim is near (`reach` px), and not where the box
/// recorded as `occluder` stands between them. Dark grounds (metal-fx shows it in dark only).
pub fn reflection(
    text: impl Into<SharedString>,
    size_px: f32,
    strong: bool,
    ink: [f32; 4],
    source: &'static str,
    occluder: Option<&'static str>,
    reach: f32,
) -> Div {
    let text: SharedString = text.into();
    let Some(m) = mask(&text, size_px, strong) else {
        return div();
    };
    let [w, h] = size_of(&m);
    div().w(px(w)).h(px(h)).relative().child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let size = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
                let origin = [f32::from(bounds.origin.x), f32::from(bounds.origin.y)];
                let local = |r: [f32; 4]| {
                    [
                        r[0] - origin[0],
                        r[1] - origin[1],
                        r[2] - origin[0],
                        r[3] - origin[1],
                    ]
                };
                let (src, time, look) = match super::recorded(source) {
                    Some(s) => s,
                    None => ([-1e6, -1e6, -1e6, -1e6], 0.0, MetalLook::default()),
                };
                let occ = occluder.and_then(super::recorded).map(|(r, _, _)| local(r));
                // the source's material time, its speed already applied
                let mut ring = Ring::new(size, 0.0, 0.0, look)
                    .mode(Coverage::Text)
                    .inked(Some(ink));
                ring.time = time as f32;
                ring.sheet = Sheet::new(size, 1.0);
                let ring = ring.reflecting(Some(Reflect {
                    source: local(src),
                    occluder: occ,
                    sigma: reach,
                    strength: 0.9,
                }));
                paint_masked(window, bounds, ring, Some(m.clone()));
            },
        )
        .absolute()
        .inset_0(),
    )
}

#[cfg(all(test, target_os = "macos"))]
#[path = "metal_text_tests.rs"]
mod tests;
