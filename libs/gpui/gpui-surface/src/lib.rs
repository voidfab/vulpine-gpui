//! The GPUI library's surface engine, version 0.x, on the workspace's pinned GPUI fork.
//! Rendering support is macOS Metal only. There is no cross-platform promise.
//! No scenes, effects, assets or product policy live in this crate.

// Hexagon grid math, pure on every target, under the hex components.
pub mod hex;
// Non-uniform dispersion orders for hex transitions (wavefront, flow, infection, shards, ...).
pub mod desktop;
#[cfg(test)]
mod desktop_tests;
pub mod hex_disperse;
pub mod placement;
// A video feed: a source of frames played against the host's clock, a frame asked only when one is due (pure on every
// target); the AVFoundation file reader behind `video-feed` on macOS.
pub mod video_feed;
// The feed looks (heat, night, monitor, edges) drawn on a feed's reader thread; the core needs no feature.
pub mod feed_looks;

// A Lottie's colours bound to a look's tones at load.
#[cfg(feature = "lottie")]
pub mod lottie;
// The Limits-bounded Lottie / animated-SVG player, frames only while it plays.
#[cfg(feature = "vector")]
pub mod vector;

// Frosted glass, a panel or sheet that blurs what GPUI painted behind it.
#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "glass"))]
pub mod glass;
// One-physical-pixel borders at any display scale, and the depth recipe's numbers.
#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "hairline"))]
pub mod hairline;
// Icon & widget style, the accent and Reduce Transparency as one look for the glass panels.
#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "system-look"))]
pub mod system_look;
// Compositor glass, an NSVisualEffectView that blurs the native surfaces under a card.
#[cfg(all(target_os = "macos", feature = "glass-native"))]
pub mod glass_native;

#[cfg(all(
    target_os = "macos",
    any(feature = "metal", feature = "window-frost", feature = "appkit")
))]
pub mod appkit;
#[cfg(all(target_os = "macos", feature = "metal"))]
pub mod surface3d;
// The compositor's frost under a transparent window's panel (what lies behind the window).
#[cfg(all(target_os = "macos", feature = "window-frost"))]
pub mod window_frost;
// A window's picture of itself by its number, no Screen Recording grant (the orb's `--capture-at`, moved here
// unchanged).
#[cfg(all(target_os = "macos", feature = "window-picture"))]
pub mod window_picture;
#[cfg(all(target_os = "macos", feature = "metal"))]
pub use surface3d::*;

// The iOS host, a child UIView's CAMetalLayer over gpui-fast-ios's view.
#[cfg(all(target_os = "ios", feature = "metal"))]
pub mod uikit;
