# vulpine-gpui-surface: the surface engine

The engine under the GPUI library: the surface host, the device, the producer thread, input and the output-color
contract that vulpine-gpui-components and the scenes draw through. Version 0.x; its API may still change.

## Compatibility

- Rendering is macOS Metal only, on the GPUI fork revision the library's root pins (`libs/gpui/gpui-library/Cargo.toml`:
  voidfab/gpui-fast `vulpine-0.1.17-9`, 8411678), gpui-fast `0.1.17`, wgpu `30.0.1`, and the repository's GPUI Rust
  toolchain `1.98.1`.
- `metal` enables rendering. The default feature set exposes only the pure
  shared native-child placement rules and links no renderer.
- Consumer workspace roots must carry the same GPUI patches. A dependency's
  Cargo patches do not propagate to its consumer.
- Rendering enables objc2's documented `relax-void-encoding` interoperability
  feature. The pinned GPUI composition bridge sends CoreGraphics pointers as
  `c_void`; this accepts equivalent pointer encodings without changing their
  ABI or disabling other encoding checks. Cargo unifies that feature for
  objc2 `0.6.5` across a rendering consumer's dependency graph. Pure placement
  does not enable objc2.
- `Scene3d`, `Frame`, device types, input and output types are reexported by
  vulpine-gpui-components, not duplicated. Its owning `Surface3d` facade retains the old
  constructors, labeled elements and lifecycle methods.
- Scenes live in vulpine-gpui-scene3d-scenes and the looks in vulpine-gpui-looks, both on this engine.
  `vulpine-gpui-motion` is a separate crate. No model loaders, assets, product protocols or clients are
  dependencies of this engine.

## Caller contract

The builder receives the resolved attachment format, including sRGB fallback.
The compatibility default is byte sRGB, opaque and top anchored. Transparent
surfaces prefer post-multiplied, then pre-multiplied alpha, never opaque
fallback. The scene writes premultiplied RGB when transparency is enabled.

Scenes return `Wake::Idle` when settled. Changes call the surface waker explicitly. Reduced motion is caller policy, not
a global engine decision. A window nobody sees asks for nothing: the view follows GPUI's window visibility (AppKit's
occlusion notification: ordered out, minimized, off every screen), and while it reads hidden the producer draws no frame
and keeps no timer, whatever the scene last answered; the frame it owed is drawn as soon as the window is seen again. A
scene need not know whether it is seen. `Stats::parked` counts the frames it held back, `Stats::seen` reads the
visibility it last heard. Producer-local construction permits non-`Send` scenes without sending their resources across
threads. A lost device asks the scene to rebuild.

The engine joins the producer before releasing the host layer. Explicit
`remove` also removes the native composition surface while the window stays.
The layout canvas is GPUI-only; callers own accessible labels and roles.

## Output color

`Options::color` (`OutputColor`) names the drawable's format and the Core Animation tag together; the scene's builder
receives the resolved format. Pick by what the scene writes:

| Mode | Drawable | Layer | Values past 1.0 | Pick it for |
| --- | --- | --- | --- | --- |
| `Srgb` (default) | `Bgra8Unorm` | sRGB | clamped in the store | encoded sRGB in 0..1 |
| `ExtendedSrgb` | `Rgba16Float` | extended sRGB, EDR off | gamut only: white stays 1, brighter clips at white | SDR wide gamut (P3 and oklch colors as signed extended sRGB) |
| `EdrLinear` | `Rgba16Float` | extended linear sRGB, EDR on | brighter than UI white, up to the screen's headroom | a linear-light scene fitted to the headroom (the looks crate's `EdrPass`) |
| `EdrEncoded` | `Rgba16Float` | extended sRGB, EDR on | brighter than UI white, up to the screen's headroom | encoded extended sRGB: an HDR float canvas (three.js's `HalfFloatType` output, WebGPU's `"extended"` tone mapping) |

- `ExtendedSrgb` and `EdrEncoded` hold the same values; only the EDR request differs. An encoded value `v` past 1 is
  `((v + 0.055) / 1.055)^2.4` times SDR white in light (encoded 2.0 asks for about 5.3x), and the display clips what is
  past its live headroom.
- Falling back: on an SDR screen (headroom 1) an EDR mode clips at white, as `ExtendedSrgb` does. A layer that cannot
  take the requested half floats and color space resolves to `Srgb` before the scene is built, which clamps to 0..1.
- The tag is applied after every configure (wgpu turns EDR on for any extended space; the tag keeps it off for
  `ExtendedSrgb`). `color_present_tests.rs` configures a CAMetalLayer in no window per mode and reads back the
  drawable and the layer; `libs/gpui/gpui-components/examples/surface3d-edr-encoded.rs` shows a 0.5 to 4.0 pattern
  in `EdrEncoded`, `ExtendedSrgb` and a divided byte row of one window.

## Glass

`glass` (src/glass.rs) is frosted glass for any GPUI element: `Frost { radius, tint, grain }` (`Frost::PANEL`, a light
card; `Frost::SHEET`, a smoky sheet), `frosted(frost)`, a `div` wearing it, and `backdrop_supported(window)`. Looks pass
their `Hsla` in; no vulpine token lives here. The grain is a cached, deterministic noise tile painted as image sprites,
clipped to the element's corners.

- `glass` alone paints the tint and the grain: it builds on the published gpui-fast and on the library's pin.
- `backdrop-blur` adds the blur (`Styled::backdrop_blur`), which the library's pinned fork carries (the
  voidfab/gpui-fast `backdrop-blur` commit; the published gpui-fast has none). `frosted_for(window, frost)` picks a
  denser tint (`Frost::FALLBACK_ALPHA`) where nothing blurs.
- The blur reads only what GPUI drew beneath the element in the same frame. A native surface composed under GPUI's
  content (a `Surface3d` such as the fox window's field, a web view) is another layer. A card over it must be a deferred
  draw (the overlay surface). Its blur reads the overlay's transparent frame, so the layer shows through it sharp.
- It also gives three ways to frost a `Surface3d`. Each is off unless asked for: `Options::rest_snapshot`
  (`RestSnapshot`) reads back the frame a scene rests on, for an image under the card. `glass_native` (feature
  `glass-native`) puts an NSVisualEffectView on the window composition. `surface3d::inframe` (feature `inframe`) draws
  the scene inside GPUI's frame through IOSurface-backed BGRA buffers; the app also needs gpui-fast-apple's
  `upstream-surface-bgra`.
- Stills and the rest count: `examples/glass_stills.rs` (`--features backdrop-blur`), headless at 2x through the Metal
  renderer.

## Native views

`native-view` (src/appkit/native_view.rs) hosts a macOS content view on a GPUI element's bounds, interface
`native-view/0`: PDFKit's `PDFView` (`Kind::Pdf`), AVKit's `AVPlayerView` (`Kind::Media`) and Quick Look's
`QLPreviewView` (`Kind::QuickLook`: Office, iWork and RTF documents, every page).

- `Spec::new(kind, path)` names one absolute, existing regular file (symlinks and `..` resolved); a view reads only
  it. `NativeView::new(spec, window)` makes the view on a native surface of gpui-fast's window composition (a direct
  child of GPUI's view where there is none), hidden until `NativeView::element()` is laid out.
- `NativeView::call(action, args)` runs one action by its `native-view/0` name through the kind's allowlist
  (`Kind::actions`, `check`): no action runs a shell, evaluates script text or reads a file the spec did not name.
  `capabilities()` lists the kinds this Mac can make, for a host's feature detection.
- The frame is the element's bounds cut to the content mask, taken at prepaint and applied only when it changed (no
  frame at rest); GPUI's deferred draws (a menu) land above the view. `set_suppressed` steps it aside under an overlay
  that is not deferred; `hide` for an element GPUI stopped laying out. A mouse-down GPUI hears hands the keyboard back
  to GPUI's view. A clip never autoplays and pauses when hidden. The view goes with its last handle; `remove` also
  takes its surface out of the window.
- Nothing leaves the window: a PDF's links and remote go-tos are refused by the view's delegate (`guard.rs`'s
  `LinkGuard`; the document's own jumps still work), and a Quick Look document lies under a shield that takes its
  clicks and menu and passes the scroll wheel through. `Spec::within(&[roots])` refuses a file outside the host's
  folders. `State::refused` counts what was kept back.
- The classes are reached by name, their frameworks linked: no binding crate joins a lock. Ported from
  herdr-universal-preview's `herdr-native-view` (Apache-2.0, `LICENSE-herdr-native-view` beside this crate).
- The live probe: `libs/gpui/gpui-components/examples/native_view_probe.rs` (a 3-page PDF under a pane's chrome with a
  deferred menu over it).

## Touch input and the profile mode

- **Touch and drag** (`surface3d::input`; [gpui_interop](https://github.com/bite-gpui/gpui_interop)'s input route).
  After the view opens, `surface.route_input(window, &input)` registers it as a pointer consumer on gpui-fast's window
  composition (`WindowComposition::on_input`): a press over the picture, a drag (captured until its release, on the
  picture or off it), the release and the wheel go to the scene, not to the GPUI elements under it; a GPUI element drawn
  above the picture keeps its clicks. The handler turns each event into a `Pointer` in the view's own pixels, queues it
  on the `Input` and wakes the producer; it notifies no GPUI view, so GPUI draws nothing for a drag. Moves between two
  frames coalesce to the latest, presses and releases are never dropped, a queue that fills from empty asks one frame,
  and hover is opt-in (`Routing::hover`), so a pointer passing over a view at rest wakes nothing. The scene reads
  `input.take()` at its frame's start; `Drag::fold` turns a frame's events into one step (began, moved, ended, a tap).
  `surface.element_bounds()` is where the view was last placed, for a scripted drag.
- **The profile mode** (feature `profile`, `surface3d::profile`). Every pass a view draws, timed on the GPU and named: a
  scene opens its passes with `Profiled::profiled_render_pass` / `profiled_compute_pass` (the encoder's own calls in an
  unprofiled build, inlined; the pass's label is its name), `profile::group` nests a scene drawn under another's pass,
  and the producer nests each frame under the view's name. wgpu-profiler 0.28.0 (Wumpf, MIT OR Apache-2.0; ruffle's
  version on this wgpu) does the timing; a profiled build asks every device for `TIMESTAMP_QUERY`, resolves a frame's
  stamps in a submission of their own and reads them back a frame or two later: `View3d::pass_profile()` (`None` without
  the feature), `Offscreen::draw_profiled` off screen. Apple's GPUs stamp only a pass's start and end, so a pass is the
  finest unit and a group has no time of its own there. A pass's start stamp lands while the pass before it still
  shades, so each row carries its span (`ms`) and its own time (`own_ms`: past the previous pass's end), and the frame's
  total sums the own times. The stamps resolve only after the GPU has finished the frame (a resolve in the same submit
  read end stamps not yet written: negative times), so a profiled view draws no frame ahead. While a frame is profiled
  the kit's quality ladder's `GpuTimer` skips it (`profile::unless_profiled`) and the rung holds.
  `vulpine_gpui_gate::profile_bench` holds the kit's scenes as profile cases.

## Validation

It contains clear and triangle scenes and pure contract tests. Compiling it is not proof that a window rendered.

## Hairlines and the system's look

- `hairline`: `for_window(window)` (or `device_pixel(scale)`) is one device pixel in points at the window's own scale
  (no process-wide value); `with_edges` puts it on chosen sides, `top_light` lays a lit top edge inside a raised
  element, and `LIGHTING` holds the numbers of the raised look. The
  width is exact; GPUI does not snap origins, so at a fractional scale an edge can still straddle two device pixels.
  Static: no frame.
- `system-look`: `SystemLook` (family, mode, the accent when tinted, Reduce Transparency) from the nine
  `AppleIconAppearanceTheme` tokens; `current()` and `observe(cx, f) -> Subscription` on macOS (KVO on the global
  defaults, deferred out of the callback, plus NSWorkspace's accessibility notification; no timer).
  `NativeFrost::following` and `WindowFrost::place_following` take the appearance and the opaque fallback from it.

## Video feed

- `video_feed` (the core: every target, no feature): a `FrameSource` yields a clip's frames in order; a `Tape` plays
  one against the host's clock (play, pause, seek, loop, `sleep` while off screen) and says when a new picture is due
  (`needs_frame`, `wake_in`), so a 30 fps clip asks 30 draws a second, and a paused, sleeping or ended tape asks its
  source nothing. `Playhead` is the clock (never backwards while it plays), `Synthetic` makes frames from a function
  of time, and `Ahead` runs a decoder on its own thread behind a bounded channel (the channel is the pacing; dropping
  it stops the thread).
- `video-feed` (macOS): `video_feed::reader::open(path)` reads a clip file's video track through AVFoundation's
  `AVAssetReader` into NV12 `PixelBuffer`s GPUI's `surface()` draws with no copy (upright for a turned track;
  `to_rgba` gives a CPU copy). The sound is never read, and no capture API is named: files and generated frames only.
- [`loop.mp4`](tests/fixtures/video-feed/loop.mp4) is generated by `make-loop.sh` beside it from ffmpeg's synthetic sources.

## Feed looks

- `feed_looks` (the core: every target, no feature): a `FeedLook` turns one NV12 frame (`Yuv`, a borrowed view) into
  another of the same size (`YuvMut`), deterministic for the frame, its settings and a `Moment` (time, number, seed),
  never writing its source. `HeatLook` (false-color heat through a `HeatRamp`, given as plain data, monotone in luma,
  and the `HotSpot` at the frame's maximum), `NightLook` (green ramp, gain curve, seeded grain, soft vignette),
  `MonitorLook` (line darkening and a slow rolling bar, the CRT rule's numbers by default) and `EdgeLook` (a Sobel
  magnitude threshold). `LookSet::develop` draws a `LookPick`: one look, or two split side by side.
- `Looked` wraps a `Decoder` so each frame is drawn on the reader's own thread in the look a `LookSwitch` names (set
  from any thread), into a frame from its pool (`Planes::blank`; nobody else holds it until it is drawn); with plain
  picked a frame passes through unread. Each look stays under 4 ms a frame at 640 x 360 in an optimized build.
- `video-feed` (macOS): `feed_looks::pixel::open(path, looks, switch, seed)` is the file reader with the looks drawn
  into IOSurface-backed NV12 buffers from a CoreVideo pool, which `surface()` draws as it draws a decoded frame.
- [`heat.mp4`](tests/fixtures/video-feed/heat.mp4) is a synthetic temperature picture made by `make-heat.sh` beside it from numbers
  alone (warm blobs drifting on a cool ground), so the heat look has something that is meant to be read as heat.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), and Apache-2.0 for the native views ported from
herdr-native-view (`LICENSE-herdr-native-view`). The glass optics keep their MIT notice in `NOTICE`. Third-party dependencies keep their own licenses.
