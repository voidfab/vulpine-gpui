//! vulpine-gpui-mac-shell: the macOS shell a GPUI window runs in, out of the kit (libs/gpui/gpui-components) so the kit
//! stays visual. It draws nothing of its own:
//!
//! - [`appkit`]: the AppKit calls GPUI does not make (the no-focus float, the window number, the live counts);
//! - [`window_policy`]: the Glyph's overlay panel policy for a GPUI window (non-activating, all Spaces, hit-region
//!   click-through, `sharingType` none, reasserted on a display change);
//! - [`window_order`]: a window ordered out and in with nothing of it left on the screen (no AppKit fade, clear before
//!   the order-out, whole on the order-in); window_policy's overlay and tray_app order through it;
//! - [`tray`]: an NSStatusItem with a template glyph and a menu built from a generation-stamped snapshot;
//! - [`tray_app`]: an app that keeps running in the menu bar when its main window closes;
//! - [`hotkey`]: a hold-to-talk key (an ordinary key or the Globe key) through NSEvent monitors, never Carbon, and the
//!   toggle chord's tiers;
//! - [`webpanel`]: a WKWebView child on a GPUI element, kept to local pages, its page joined under the panel's node in
//!   the window's tree; the geometry and the allowlist always, the WebKit half (`webpanel::live`) with the `webpanel`
//!   feature;
//! - [`focus`]: the focus check on the frontmost application's pid, and the Accessory app;
//! - [`close`]: a deliberate wake after a window closes, so its NSWindow and Metal layer are freed at once; a window
//!   app calls [`close::install`] once, beside `vulpine_gpui_components::init`;
//! - [`save`]: a file written only where the platform's save panel says.
//!
//! Each module keeps the gate it had in the kit: `webpanel` builds on every target, `save` off wasm, the rest on macOS
//! only, so the phone and a wasm build compile the pure half and no AppKit.

#[cfg(target_os = "macos")]
pub mod appkit;
#[cfg(target_os = "macos")]
pub mod close;
#[cfg(target_os = "macos")]
pub mod focus;
#[cfg(target_os = "macos")]
pub mod hotkey;
// A file saved through the platform's save panel, never without it.
#[cfg(not(target_family = "wasm"))]
pub mod save;
#[cfg(target_os = "macos")]
pub mod tray;
// An app that keeps running in the menu bar when its main window closes (the close hides the window; a status item with
// a mark, Show and Quit); symbols and words in, no vulpine type.
#[cfg(target_os = "macos")]
pub mod tray_app;
pub mod webpanel;
#[cfg(target_os = "macos")]
pub mod window_order;
#[cfg(target_os = "macos")]
pub mod window_policy;
