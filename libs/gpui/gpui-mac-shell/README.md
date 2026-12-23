# vulpine-gpui-mac-shell: the macOS shell a GPUI window runs in

The AppKit side of a GPUI window, out of the kit (libs/gpui/gpui-components) so the kit stays visual: the AppKit calls
GPUI does not make, the overlay panel policy and the unanimated order in and out, the menu-bar item and the app that
lives in it, the hold-to-talk key and the toggle chord, the WKWebView panel, the focus read, the wake after a close and
the save panel. It draws nothing of its own and links no vulpine crate. A member of the GPUI library workspace
(libs/gpui/gpui-library) in the components layer, beside the kit.

Where each module builds: `webpanel` (the geometry, the allowlist, the termination policy) builds on
every target and `save` everywhere but wasm; the rest, and every AppKit dependency, is macOS only, so an iOS and a
wasm build compile the pure half. The kit is a dependency only with the `webpanel` feature (the live panel's page joins
the tree under the kit's labeled node, `vulpine_gpui_components::a11y`). A window app calls
`vulpine_gpui_mac_shell::close::install(cx)` once, beside `vulpine_gpui_components::init(cx)`.

| module | what |
|---|---|
| `appkit` | the AppKit calls GPUI does not make: the no-focus Accessory float, `accessory_application()` (the Accessory policy set before GPUI's run loop), the window number for `screencapture -l`, `ns_window` (the NSWindow behind a GPUI window), and `Liveness` (weak references that say whether a closed window's NSWindow and content view are still alive) |
| `window_policy` | the Glyph's overlay panel policy for a GPUI window: non-activating, every Space, level 1000, hit-region click-through, `sharingType` none, reasserted on a display change. `WindowPolicy` names what differs: `WindowPolicy::OVERLAY` is that, `WindowPolicy::PANEL` a panel a user reads (the conversation window): level 101 under the overlay, capturable, every click its own; `OverlayWindow::attach_with(window, policy)`. `WindowPolicy::hiding_on_key_loss()`: a panel that was key hides when it stops being key (AppKit's resign-key notification), through the owner's own hide (`OverlayWindow::on_key_loss`, a slide out) or ordered out |
| `window_order` | A window ordered out and in with nothing of it left on the screen, made the kit's: `at_once` (AppKit's `animationBehavior` None: GPUI's `PopUp` is a panel AppKit fades as a utility window, a near-black slab the window's size at every order-out), `order_out` (cleared, alpha 0, then ordered out), `order_in` and `order_in_key` (whole, alpha 1, then ordered front), `clear` for a closing that has drawn its last visible frame, and `at_once_window` for a GPUI window the kit does not order (a pop-out that closes). `window_policy`'s `OverlayWindow` (attach, `show`, `hide`, the key-loss hide) and `tray_app` (`hide_on_close`, `hide`, `show`) order through it |
| `tray` | an NSStatusItem with a template glyph, labeled for AX, whose menu is a generation-stamped snapshot; `set_template_alpha` swaps the glyph for a drawn template image, such as a dot-matrix readout; `set_symbol` swaps the SF Symbol and the name; `TemplateGlyph::from_path` fills an SVG path of straight segments (M, L, H, V, Z; even-odd) into a template image at 4 x 4 samples a pixel, `set_glyph` shows it, `set_dimmed` draws the button dimmed (`appearsDisabled`), `TrayItem::separator()` is a line that is never a pick |
| `tray_app` | an app that keeps running in the menu bar when its main window closes: `hide_on_close` orders the window out instead of closing it (0 frames while hidden), `install` puts up a status item with a mark (an SF Symbol and its words), Show and Quit, `set_mark` swaps the mark and rebuilds the menu only when it changed; `TrayAppSpec::glyph` draws the app's own mark in place of the symbol (a `TrayMark` then says its state in its words and `dimmed`), with separators around Show; `libs/gpui/gpui-mac-shell/tests/tray_app.rs` drives it through AppKit's own close |
| `hotkey` | a hold-to-talk key (F18 or any key code, or the Globe key) through NSEvent monitors, never Carbon; `hotkey::chord` a toggle chord such as ⌘⌥Space (`Chord::parse("cmd+alt+space")`, `ChordHotkey`): one fire per press, exact modifiers, the chord's own keys swallowed by the local monitor. The chord is first REGISTERED with the window server (`ChordPath::Registered`, `hotkey::registered`, `RegisterEventHotKey`): no grant, the app in front never gets it, and nothing is tapped or monitored while it holds. When another process holds the chord it takes the best of three tiers the grants allow (`ChordPath`): a filter event tap that swallows it (Accessibility), a listen-only tap that hears it while the app in front gets it too (Input Monitoring alone), or the global monitor; `hotkey::tap` is the Quartz event tap underneath |
| `focus` | the focus check on the frontmost application's pid (`focus::is_frontmost`, `focus::read`), never `NSApp.isActive`, which a terminal's child reads from its terminal; `focus::application(no_focus)`, the gallery's app, Accessory from its first moment with `no_focus` |
| `close` | a deliberate wake after every window close (`close::install`, which a window app calls beside `vulpine_gpui_components::init`): one application-defined event once GPUI's close task has run, so AppKit drains the autorelease pool holding the closed NSWindow, its content view and its CAMetalLayer, then again every 50 ms while a closed window AppKit animates out is still alive (a titled normal window and the PopUp panel outlive the first wake; at most 2 s); `close::Released` counts what of a closed window is still alive, `close::stats` the closes, wakes and windows given up on |
| `webpanel` | web panels: a WKWebView child on a GPUI element, kept to local pages, its page joined under the panel's node in the window's tree. The geometry, the allowlist and the page source build always; `webpanel::live` (the WebKit half) needs this crate's `webpanel` feature (see below) |
| `save` | A file written only where the platform's save panel says, never without it |

## The overlay, the tray and the hold-to-talk key

The Glyph's window behavior for any GPUI window that floats over work (the conversation window's pop-outs, a native
overlay).

```rust
let handle = cx.open_window(window_policy::overlay_options(bounds), |_, cx| cx.new(|_| Orb))?;
cx.spawn(async move |cx| {
    // Read the pointer inside GPUI's update; make every AppKit call outside it.
    let ns = cx.update_window(handle.into(), |_, w, _| appkit::ns_window(w)).ok().flatten();
    let overlay = Overlay::attach(ns.unwrap())?;          // the whole policy, ordered front without activating
    overlay.set_hit_regions(vec![HitRect { x: 8.0, y: 8.0, width: 384.0, height: 80.0 }]);
    let tray = Tray::new("Vulpine", "waveform", tray::conversation_menu(), |id| { /* hand to a task */ })?;
    let key = HoldHotkey::install(HoldKey::Key(hotkey::F18), |edge| { /* Pressed / Released */ });
    // keep `overlay`, `tray` and `key` alive; dropping them removes the observer, the monitors and the status item
});
```

| the Glyph's rule | here |
|---|---|
| borderless, non-activating NSPanel; floating; `becomesKeyOnlyIfNeeded`; not hidden on deactivate; no shadow; not opaque | `OverlayWindow::attach` on GPUI's `PopUp` window (GPUI makes it as its `GPUIPanel`) |
| key only with Operations open, never main | `set_interactive(bool)`: hooks on the window's own class answer for overlay windows and call GPUI's originals for every other window. Not an isa change: GPUI's titled panel carries an NSTitlebarView that key-value observes the window, and an `object_setClass` under it threw `NSRangeException` when the style change removed the titlebar (measured) |
| `constrainFrameRect:toScreen:` returns the proposal, so the panel may sit flush with the top edge | the same answer, as a third hook on the window's own class: every `OverlayWindow`, and any window put under `window_policy::hold_frame` (the orb window), keeps the frame it is given; AppKit's constraint on order-in moved the orb window 156 pt off the face's stage with Stage Manager on. Other windows of the class keep AppKit's answer, and `release_frame` gives it back. The test proposes a frame 600 pt above the screen: another GPUI panel is constrained (the canary), the overlay and a held panel are not |
| level 1000, `CanJoinAllSpaces \| Stationary \| IgnoresCycle \| FullScreenAuxiliary`, `sharingType` none, reasserted on a display-layout change when a display is present | the same flags, reasserted on `NSApplicationDidChangeScreenParametersNotification` (the Glyph polls a display fingerprint every 750 ms) |
| click-through except over the hit rectangles (a 16 ms cursor poll) | a global and a local `mouseMoved` monitor judge the pointer only when it moves; mouse monitors need no grant |
| the Globe key through globectl's listen-only event tap, a chord through Carbon | `HoldKey::Globe` (flagsChanged 63 with and without the fn flag) or `HoldKey::Key(code)` through NSEvent monitors; the hold gate's rules (a repeat is no edge, a stray release is ignored, a lost key-up is released) |
| the tray (Tauri's plugin) | `Tray`: an SF Symbol as a template image, the button's AX label, a menu rebuilt from a `TrayMenu` snapshot whose tags carry the generation (a pick from a stale menu resolves to nothing) |

**TCC.** The local key monitor needs no grant; key events reach the GLOBAL monitor only for a process trusted for
Accessibility (Apple's NSEvent documentation). `hotkey::grants()` reads Input Monitoring without prompting (no
Accessibility read). The chord's tiers follow it: a listen-only tap with Input Monitoring; the kit still has an active
(filter) tier for a process trusted for Accessibility, which Vulpine never tries (the conversation window's
`granted_tiers` drops it). As the Glyph's sidecar the responsible process is the Glyph, so the Glyph's grants choose the
tier: with Input Monitoring alone (dictation's grant) the chord works and the app in front gets it too. `chord_tap`
posts the chord at the HID level, stamped, and a witness tap at the tail of the session drops every stamped key, so no
posted key reaches an application; it is BLOCKED while secure event input is on (a locked screen or a password field: no
tap sees a key then).

`overlay-demo` shows all three: a pill with an orb and a labeled **Hold to talk** status (only the pill takes clicks),
a tray (**Open conversation window**, **Hide overlay** / **Show overlay**, **Quit**) and F18 (or `--hold-key globe`)
turning the orb on. Flags: `--hold-key f18|globe`, `--listening`, `--capturable` (sharingType read-only, for a
screenshot only), `--no-tray`, `--exit-after S`, `--window-file PATH`. It is always an Accessory app
(`accessory_application`) and never takes the foreground, the tray's picks included (the conversation placeholder
opens with `focus: false`).

## Web panels

A GPUI window can show a web page, and a reader of the window's accessibility tree finds the page's tree
under the panel's node. The showdown (a side-by-side measurement of UI toolkits) put the orb page in a WKWebView child
of a GPUI window at 59.6 to 60 fps, but the page's `AXWebArea` was missing from the window's tree.

```rust
// in the window's build closure (it needs the &mut Window): wry builds the WKWebView as a child of the window
let web = WebPanel::open(PanelOptions::new("forecast", Source::html(page)), window)?;
// in render: the panel's node (a Group with a stable name and AXIdentifier webpanel.forecast) sized by its parent
div().w(px(480.)).h(px(300.)).child(webpanel::live::panel("forecast", "Forecast page", &web).size_full())
```

- **Where the page sits.** wry 0.55.1 (the WebKit host Tauri 2.11.5 links) builds the WKWebView. gpui-fast's
  window composition gives it a native surface between GPUI's base content and its overlay surface, so GPUI's
  deferred draws land above the page. The kit anchors that surface to the window's top (`NSViewMinYMargin |
  NSViewMaxXMargin`), because gpui-fast places it from the bottom of GPUI's unflipped view.
- **How it follows its element.** The panel's element hands its bounds, the visible region and the window's height to a
  tracker on each prepaint. The tracker places the page only when one of them changed. It never asks for a frame: a
  window at rest stays parked. A resize makes GPUI draw, and the top anchor holds the page in place until it does. A
  move needs nothing, because the child moves with its window. A layout change inside the window comes with the notify
  that caused it. GPUI's content mask cannot clip a native view, but the composition surface's layer masks to its
  bounds: a page whose element shows only in part takes a surface the size of the part that shows, the page at its full
  size inside it at its offset, so it is clipped where its element is (hiding it instead would leave a hole in a card
  half scrolled into a list). A page with no composition (a direct child) that does not wholly show is
  hidden, and so is one whose element shows nothing.
- **In a virtual list** (the conversation window's log). gpui-fast composites a scrolled list's layer without laying out
  the rows it holds, so a page in a row is not placed again by a scroll alone. The window that holds the list lays out
  the page's row again in each frame that moves the list (a notify of the row's view, sent outside the frame), and calls
  `WebPanel::hide` for a page whose row the list jumped away from: the page hides until its element is laid out again.
  `WebPanel::shown` says whether a page is placed. The list's holder clips its rows (`overflow_hidden`), so a row laid
  out past the list's view (the layer's overscan) shows nothing of its page.
- **What it may load.** A panel serves its pages from memory or from one folder under the `panel` scheme
  (`panel://localhost/…`). The allowlist (deck's rule) admits only the panel's own scheme on
  `localhost`, `about:blank` and `file:` URLs inside the panel's folder. Anything else is refused, or handed to the
  default browser when the panel asks for that (`External::HandToBrowser`, http and https only). A panel never
  opens a window. Every response carries a content security policy that keeps scripts, styles, images and fetches
  on the scheme, so a subresource cannot reach the network either.
- **How the page joins the tree.** gpui-fast's AccessKit adapter swaps the content view's class for one whose
  `accessibilityChildren` returns AccessKit's nodes only. AccessKit 0.24 cannot name a platform object as a node's
  child, and gpui-fast has no hook between its tree and the adapter, so the join is made where AccessKit's nodes
  answer AppKit. `AccessKitNode`'s `accessibilityChildren` (and the navigation-order variant) call AccessKit's own
  implementation first. They then append the WKWebView to the node whose `accessibilityIdentifier` belongs to a live
  panel (GPUI sets it from `.accessibility_id(...)`), and set the web view's `accessibilityParent` to that node. The
  content view's `accessibilityHitTest:` asks the web view when AccessKit's answer is a panel's node. The originals
  are kept and called first. Methods are replaced only on the exact class that defines them, and a node that is not
  a panel's is untouched (`src/webpanel/ax.rs`).
- **When the page's process stops**. A WKWebView draws its page in a WebContent process. When that process ends (out of
  memory, over its CPU limit, a crash), the page goes blank, and WKWebView says so only to a delegate. The panel
  hears it in two ways:
  - the public event, through wry's `with_on_web_content_process_terminate_handler`;
  - the reason, through WebKit's private `_webView:webContentProcessDidTerminateWithReason:`, which this crate adds to
    wry's navigation delegate class. That method forwards to the public one, so wry's handler still runs.

  The panel then loads its page again, at most three times a minute, and never after the app's own ending. It logs
  one line, `webpanel <key>: <reason>; <recovery>` (`src/webpanel/termination.rs` has the words).
  - `WebPanel::termination` gives the last event, and `PanelCounts` counts terminations, reloads and page loads.
  - Recovery ships on. `PanelOptions::recover = false` is the labeled switch that turns it off.
  - The live row is `libs/gpui/gpui-mac-shell/tests/webpanel_terminate.rs`. It ends the panel's own WebContent process
    with SIGKILL and must read reason 3 (a crash), a reload and a new process. `WEBPANEL_TERMINATE_RECOVER=0` is its
    canary.

`kit-gallery --web` (the kit's example, built with its `--features gallery-web`) adds a **Web panel** row under the
gallery: the kit's sample page (a five-day forecast drawn as SVG, its numbers in a table), a status reading `loaded ·
composed · in the window's tree · N outside links refused`, and **Try an outside link**, whose link the allowlist
refuses. The native gate is the live row (`libs/gpui/gpui-mac-shell/tests/webpanel_ax.rs`). It opens a window with a
panel on screen and reads it from outside with an accessibility-tree reader. The page's `AXWebArea` must be under the
panel's node, with its heading inside. The web view's frame must equal the panel's before and after the window is
narrowed and moved. At rest GPUI must lay the panel out in at most 2 frames over 10 s, and the process must wake at most
20 times a second (a display link left running wakes it 60 times). The page, started through the tree, must animate at
50 fps or more. The same window without the join is the canary, and it must fail. A locked screen or an asleep display
is BLOCKED. Nothing is audible, and VoiceOver is not used: the tree is read, not spoken.

## Build and test

```
cargo test --release --manifest-path libs/gpui/gpui-mac-shell/Cargo.toml --all-targets --no-run
```

The tests (each its own `main`, `harness = false`: AppKit wants the main thread): `window_policy` opens two GPUI panels
without focus, puts one under the policy and reads every flag back from its NSWindow; `tray_hotkey` reads the tray's
menu back from AppKit and drives the hold key with key events posted into its own queue; `tray_app` closes the main
window and checks the app stays in the menu bar; `panel_chord` puts a panel under `WindowPolicy::PANEL` and fires
⌘⌥Space through posted key events; `chord_tap` runs the chord's three tiers through the window server; `key_loss` posts
AppKit's resign-key notification to a panel under `WindowPolicy::PANEL.hiding_on_key_loss()`. `webpanel_ax` and
`webpanel_terminate` (feature `webpanel`) are the native gate's web row and the WebContent recovery row. The close row
(`close_release`), the gallery's focus test (`gallery_focus`) and `ax-cycle` stay the kit's (they draw kit windows
through its show HUD) and take this crate as a dev-dependency. All of them briefly show a window or a menu-bar item and
check the process never became the frontmost app.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).
