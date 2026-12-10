# vulpine-gpui-components: what the GPUI windows share

The kit every GPUI window builds on: the slate tokens, the labeled-node rule as a type, gpui-kit's components and the 3D
views. It links no vulpine crate. The charts, plots, tiles, dashboard cards, voice contour, hex voice, look picker and
card grid are `libs/gpui/gpui-charts`, beside the kit on top of it; the shader chart (`view3d::chart`) stays here. The
macOS app shell (the AppKit helpers, the overlay window policy and order, the tray and the tray app, the hold-to-talk
key and the chord, web panels, the focus read, the wake after a close and the save panel) is `libs/gpui/gpui-mac-shell`,
beside the kit: a window app calls `vulpine_gpui_mac_shell::close::install(cx)` beside
`vulpine_gpui_components::init(cx)`.

GPUI is the native toolkit here for sidecars and high-rate views; web panels stay in WebKit. The conversation window,
card.v1 in GPUI, the overlay and tray and the Admin's pop-outs build on this crate.

| module | what |
|---|---|
| `theme` | the slate tokens carried from Vigil's palette: the constants (`SLATE_900`, `Tone`, `ink`, `chip_ground`), the token file's shape (`Theme`: `color`, `font`, `space`, `conversation`, `window`), the WCAG `contrast` the 4.5:1 tests use, and the built-in `fox.json` tokens (`libs/gpui/gpui-components/tests/theme_tokens.rs` holds them equal) |
| `a11y` | the labeled-node rule as a type: `node(id)` is no element until `.role(...)` and `.name(...)` (`Node<HasRole, HasName>` is the only `IntoElement`); `labeled(id, role, name)` does all three; a role a keyboard must reach also makes the node a tab stop; `read_back` reads a built element's AccessKit node with no window |
| `elements` | the kit's labeled elements: `button` (gpui-kit's Button, named), `toolbar`, `list`, `list_row`, `card` (a `Region` panel shell for the card.v1), `card_row` (styled, role and name still to give) and `status` (a stable name, the reading as its value) |
| `gallery` | the kit gallery's view; its Gateway status reads a `gallery::Link` the app wires in (`None` reads "offline"); `examples/kit-gallery.rs` puts it in a window and the native gate draws it headless |
| `checklist`, `steps` | the setup widgets: a checklist row (a state chip, a name, plain words, one fix button, a closed detail) and a grouped list under a "9 of 12 ready" summary (a note counts as ready); a step rail (done, current, waiting, blocked; only reached steps take a press or the keyboard) and a progress bar (bytes in words, a still pattern while the size is unknown, a resumed mark), eased only while its reading changes, snapped under reduced motion, 0 frames at rest. `checklist::gallery` is `kit-gallery --setup`; `libs/gpui/gpui-components/tests/setup_kit_gate.rs` holds it against `libs/gpui/gpui-components/tests/visual/kit-setup/metal-darwin` |
| `settings_group` | a settings page's rows: a `Group` of `Row`s in the caller's order, every row a `Role::Group` named by its label holding its control: tiles with pictures (a `Role::RadioGroup`, each choice a `Role::RadioButton`), color swatches, a strip (`segmented`), a stepped level of lit cells (`Role::Slider` with Less and More buttons), a switch, a reading (`Role::Label`) and a row of buttons (`Role::Toolbar`; one not offered says why); a Labs choice carries a tag and a worn one a dashed edge (`dashed`). `check` refuses an unlabelled row or a repeated key, `outline` is what the group publishes. Keys, words, colors and the caller's `RenderImage`s in, one `OnSet` callback out; 0 frames at rest.
| `hex_transition`, `hex_grit` | the two-layer hex transition: `Transition` (one clock run either way, so a reveal and a hide are one machine, reversible mid-flight; named `Ease`s; Reduce Motion as a 120 ms crossfade), `Plan` (any `vulpine_gpui_surface::hex_disperse` order over a pane's cells), `CellCover` (per-cell `Stage`s lattice, hatch, lock, in; the incoming content's row bricks) and `paint` (two `Layer`s, clipped to the pane); `hex_grit` the plain and grit looks, the ember and industrial palettes, the triangle batch and every boundary and bezel effect.
| `dashed` | a dashed border that shows at card sizes: `dashed::frame(radius, ink, Dash::CSS)`, a canvas over its `relative()` parent that strokes the rounded outline 3 px on, 3 px off, the gap evened so a whole number of dashes goes round. GPUI's own `border_dashed` is 2 px on, 1 px off for a 1 px border and reads as a solid line on a 32 px tile. `dashed::probe` is the gate's pixel check that a border is dashed |
| `view3d` (behind its own Cargo feature; `surface3d`, the engine's name now) | a 3D view in one call: wgpu on GPUI's own device, presented into a CAMetalLayer on gpui-fast's composition surface, top-anchored, frames woken by the scene; clipped to a scrolled region and `view3d::chart`, a forecast, heatmap or chart.v1 plot drawn by one fragment shader, one pipeline per device; `surface3d::glyphs`, the terminal look as a post-pass on any scene; `surface3d::lattice`, the model's work as a lattice at half resolution; `surface3d::input`, the pointer straight to a scene with no GPUI redraw, and `view3d::labels`, words drawn into a scene's own frame; `surface3d::dotmatrix`, dot-matrix and LED boards (LED cells with a halo, grids snapped to whole device pixels so they never twinkle, the boards' builders: sparkline, bars, heat, level history, a shuffled gauge, a 5 x 7 dot font, identity glyphs, and a one-bit menu-bar readout) and vulpine-gpui-charts' `chart::Dots`, a chart drawn as round LEDs (see below) |
| `gpu_view` | Metal content inside GPUI's frame: `GpuView::register(window, content)` once, then `gpu_view(&view, Arc::new(snapshot))` as an element. The content draws once per change into the view's own texture; every frame the window draws composites it where the element sits, clipped, scrolled and covered like any element. `view3d::chart_frame::ChartContent` is the chart's program as such a content (see below) |
| `effect` (behind its own Cargo feature) | a shader look over any subtree: `effect::over(uniforms, radius)` wraps the content, `Effect` keeps the look's motion on vulpine-gpui-motion, `Look::{Plain, Ascii, Crt}`. The renderer patch draws it (`effect-renderer`, see below) |

The pins are re-exported (`vulpine_gpui_components::gpui`, `gpui_platform`, `gpui_component`), so a window links the
kit's GPUI.

The looks live in the looks crate ([libs/gpui/gpui-looks](../gpui-looks/README.md)): `effect`, `color`, `dither`, `edr`,
`lut`, `palette` and surface3d's `bloom`, `dither_pass`, `dotmatrix`, `edr_orbs`, `edr_pass`, `foil`, `glyphs`,
`offscreen`, `palette_pass`, `pixel`, `shaders` and `test_card` (`vulpine_gpui_looks::passes::*`). Callers name
`vulpine_gpui_looks`; the kit re-exports none of them. Its `view3d`, `effect` and `profile` features
still turn on the crate's.

The renderers layer's first modules live in their own crates: surface3d's `framing` and Meshy's `anim` (the rig, skins,
morph targets and clips) in [libs/gpui/gpui-scene3d](../gpui-scene3d/README.md), Meshy's `glb` reader and `fixture`
models and the VRM import in [libs/gpui/gpui-scene3d-gltf-vrm](../gpui-scene3d-gltf-vrm/README.md). Callers name those
crates (`vulpine_gpui_scene3d::camera`, `vulpine_gpui_scene3d::anim`, `vulpine_gpui_scene3d_gltf_vrm::{glb, fixture}`):
the kit's old paths have ended. The kit links no renderer and no scene: the Meshy and VRM scenes and the avatar
contract are the loader's (`vulpine_gpui_scene3d_gltf_vrm::{meshy, vrm_scene, avatar}`, features `meshy` and
`vrm-scene`), the Live2D model and the 2D puppet [libs/gpui/gpui-scene3d-live2d](../gpui-scene3d-live2d/README.md)'s,
the ready scenes [libs/gpui/gpui-scene3d-scenes](../gpui-scene3d-scenes/README.md)'s, and the ASCII webcam (`face_in`)
an application's own. The sections below on those scenes keep their history; the code is in those crates.

## The labeled-node rule

GPUI publishes an accessibility node for an element with an `.id(...)` and a `.role(...)`; `.aria_label(...)` names it.
Plain GPUI lets either be forgotten; here a row without a role or a name does not compile:

```rust
let row = card_row("steps").name("Steps").child("4,300");
div().child(row); // error[E0277]: the trait bound `Node<NoRole, HasName>: IntoElement` is not satisfied
```

`libs/gpui/gpui-components/tests/labeled_rule.rs` holds that with trybuild (the cases in
`libs/gpui/gpui-components/tests/ui`). **Names are stable; live data goes in the description or the value**: AccessKit
posts an AXTitleChanged for every label change (we measured a counting label at 1,700 a second), none for a description
change and an AXValueChanged for a value. So the gallery's list is named "Recent turns" and its count is its
description; the Gateway status is named "Gateway" and "bound" is its value. The convention is
[gpuikit](https://github.com/iamnbutler/gpuikit)'s (`src/a11y.rs`): no id, no role is a type error; a name is required;
announcing a control also makes it reachable by keyboard.

## The pins

gpui-kit's component crate, `gpui-component` 0.10.0 (Longbridge; `libs/gpui/gpui-components/Cargo.toml`), on its
`gpui-fast` feature, with `gpui-fast` `0.1.17` (`vulpine-0.1.17-6`) as `gpui` and `gpui-fast-platform` `0.1.17` for the
window, both from vulpine's fork of gpui-fast (below). All Apache-2.0. A crate literally named `gpui-kit` also
exists: the facade that re-exports GPUI, gpui-base, gpui-component and the assets behind one dependency. The kit depends
on gpui-component directly, the configuration measured, because the facade also links gpui-pre-platform and turns on the
platform's `runtime_shaders`, neither measured. Both GPUI lines were measured before the pick:
gpui-pre 0.3.9 drops a reused cached view's accessibility nodes,
gpui-fast keeps them, and neither loses a frame under the four loads. A gpui-pre fix (a replay of those nodes, 253 lines)
was measured too and is not applied.

## The gallery

`kit-gallery` opens one window: the title and the pins, a labeled **Actions** toolbar (**Compact rows** toggles the row
height, **Add row** appends a turn, **Reset**), a **Gateway** status, a **Recent turns** list and a **Panel** card
placeholder with its rows. Flags: `--no-focus` (an Accessory app from its first moment, `appkit::accessory_application`,
whose window floats without taking focus, for unattended shots), `--size WxH` (1280x800), `--exit-after S`,
`--window-file PATH` (pid and window number; half a second after the window opens, `focused`, whether this pid is the
frontmost application's, with the reading beside it). The Gateway status reads "offline".

## The native gate

The native gate draws the kit gallery with no window on screen and checks three things.
It needs no Screen Recording grant and takes no focus.

1. **Pixels.** `gate::Headless` is gpui-fast's `HeadlessAppContext` with CoreText and the Metal headless
   renderer. Each state is compared with `tests/visual/baselines/metal-darwin/<state>@1280.png` and its
   `manifest.json`, which uses Vigil's set shape and budgets. The states are at rest, **Compact rows** and **Add a
   row**.
2. **The tree.** `gate::Tree` reads `Window::debug_a11y_tree_json`. Every control must have a name, and names must
   not change between frames. Tab must walk the controls in reading order and wrap. `Headless::activate(role, name)`
   presses a control by Tab and Space.
3. **The cached-view defect.** A view drawn from the cache must keep its nodes on the next frame.

`BaselinePolicy` is `Check` unless `VULPINE_NATIVE_GATE` names another: `update` blesses, `ignore` skips the comparison.
With `CI` set both are refused, and a missing baseline fails instead of being written.

**Which Mac drew a set**. The headless captures do not depend on the displays attached (no window is shown; glyphs and
frames are drawn offscreen), but they do depend on the Mac: an M2 Max and an M3 differ in text edges and in the
filaments' particle paths, and fonts installed into `/Library/Fonts` move text. So every `manifest.json` carries a
`renderer` stamp (`machine`, `os`, and a digest of `/Library/Fonts`). A failed check on another renderer says so; a
bless refuses to overwrite a set another machine drew unless `VULPINE_NATIVE_GATE_REHOST=1` moves it on purpose. The
committed sets were drawn on an Apple M2 Max. The `ax-cycle` example opens and closes a kit window ten times on AppKit,
with AccessKit switched on by an accessibility read. The run fails on an abort, on an earlier window or content view
still alive after a later close (windows that accumulate), on the app becoming active, and on a linger: with the kit's
wake after a close, the window just closed, its content view or its CAMetalLayer still alive half a second later.
`--canary-leak` must fail; `ax-cycle --no-wake` is the control, where AppKit keeps the last closed window until its next
event and the judge only counts it. A new kit window state gets its own capture in
`libs/gpui/gpui-components/tests/native_gate.rs` and a bless. The cards' gate also probes their dashed borders on the
capture. The kit's headless half also builds `surface3d` and runs `libs/gpui/gpui-scene3d-scenes/tests/lattice_gate.rs`,
which draws the thinking lattice's four states (at rest, waiting on the model, a tool call, the reply) off screen at
half resolution, on a wgpu device of its own, and holds them against
`libs/gpui/gpui-scene3d-scenes/tests/visual/lattice/metal-darwin` (suite `native-kit-lattice`); each working state must
also be brighter than the lattice at rest. A CAMetalLayer is not in GPUI's headless frame, so this is where the
lattice's pixels are read.

The gate also runs `libs/gpui/gpui-scene3d-scenes/tests/filaments_gate.rs` (the gate itself is
libs/gpui/gpui-gate, a dev-dependency): the signal filaments off screen on a scripted clock, every rung of the quality
ladder held under its GPU budget at the fox window's size and at the showcase's (the frame's own timestamps; a device
without them is BLOCKED), the rest rule, the low-power rule and Reduce Motion's still on the scene, and its captures
(`libs/gpui/gpui-scene3d-scenes/tests/visual/filaments/metal-darwin`, each rung 1.5 s into the voice and the still), the
visual states `native/native-kit-filaments/*`.

The headless half also runs `libs/gpui/gpui-scene3d-scenes/tests/labels_gate.rs`, labels drawn into a frame off screen,
over the thinking lattice at a tool call and on plates over a transparent frame, held against
`libs/gpui/gpui-scene3d-scenes/tests/visual/labels/metal-darwin` (the visual states `native/native-kit-labels/*`). Every
pixel outside the labels' boxes must be the scene's own, byte for byte (the pass loads the frame; a clear or a copy
fails it), a second frame of the same labels must rasterize and upload nothing and draw the same picture, and two label
passes on one device must compile the program once.

And `libs/gpui/gpui-components/tests/sharp_vectors_gate.rs` (with the kit's `vello` feature), a tilted, a near tilted
and a zoomed label by each route, lyon's paths flat and tilted and vello's flat, held against
`libs/gpui/gpui-components/tests/visual/sharp/metal-darwin` (the visual states `native/native-kit-sharp/*`). A placed
label's default route and every vector route must draw edges at most 1.3 px wide (10-90 % coverage), both label routes
must ink the same area, nothing outside the paths may move over a backdrop, and a second frame must tessellate, shape
and upload nothing.

The native gate adds the idle-wakeups row, `libs/gpui/gpui-components/tests/idle_wakeups.rs`. It opens seven windows on
screen, each in its own process and none focused: the kit gallery, a bare GPUI window, an animating canary, a window
notified every 2 s, a view fed every 4 ms between frames, and the two fault windows. After 15 s it counts each process's
wakeups over the next 15 s. A settled window may wake at most 5 times a second. The canary must wake and draw at 50 fps
or more. Every notify must be drawn within 100 ms. The fed view must hold 55 fps with no gap over 50 ms. The fault
windows run through the test's own injector, which sits under both of the platform's starts and forwards to the
system's: `CVDisplayLinkStart` (the test binary defines it in front of CoreVideo's) and, on macOS 14 and later, where
every window is paced by a `CAMetalDisplayLink` since the gpui-fast 0.1.17 rebase, the Metal start's `objc_getClass`
check and `-[CAMetalDisplayLink addToRunLoop:forMode:]`. A settled Metal link is paused and a notify only resumes it, so
each fault is put on the start that the platform's own restart makes (session activation posted to the window's own
workspace notification center). In `recover` the next two starts are refused, the link restarted, and the notify after
it must still be drawn within 500 ms. In `session` the next start reports success without starting the link, the link is
restarted, the notify is held, and after 400 ms the window posts session activation again; it must draw within 200 ms of
that. An injector that never fired, or a dud that did not stop the link, is BLOCKED. A blind count, or a display asleep,
is BLOCKED and fails the run. The headless half checks that every window crate on the kit links the patched platform
(below).

## The on-screen rows as a show

The rows that open windows on screen (`surface3d`, `surface3d_producer`, `draw_occluded`, `close_release`,
`gallery_focus`, `idle_wakeups`) share `libs/gpui/gpui-components/tests/show/`:

- **The scene is the feature.** surface3d's two views draw a low-poly fox (`libs/gpui/gpui-components/tests/show/fox.rs`, modeled in code, no
  model file), lighting off in the fixed view and on in the filling one, framed to its own silhouette at every size;
  the window glides between its seven sizes (an eased resize over 240 ms) and holds each while it is read back.
  surface3d_producer draws the fox from its `Rc` scene and its sent scene; draw_occluded draws a frame clock (60
  ticks, one lit per frame drawn); close_release's windows are cards naming their kind, cycle and wake.
- **The HUD.** A window of the row's own binary in a process of its own (`VULPINE_SHOW_HUD`), so no count a row takes
  ever includes it: the row's claim in plain words (`libs/gpui/gpui-components/tests/show/rows.rs`), the case and step with a countdown, each
  live number with what it means, and the stamp. A row whose windows fill the screen (idle_wakeups) gets it as a
  strip along the bottom; the others as a column at the right.
- **Invariants first.** Every assertion a row made before is still made at the same moment: the readback after a
  glide waits the hold it waited after the old jump, copywatch and the frame counts are unchanged, and the scenes
  copy no picture (the mesh goes up mapped at creation, the uniforms through `write_buffer`). The canaries still fail
  the same way.
- **Modes.** `--plain` or `VULPINE_SHOW=plain` draws the solid scenes and their pacing with no HUD and no show
  properties. `--reel` or `VULPINE_SHOW=reel` is the demo: the show without verdicts (exit 0).

The show's properties are [bombadil](https://github.com/antithesishq/bombadil)'s shape: each is named, evaluated on
every state of the run (every size, look and pose; every frame the HUD paints), and has a planted canary that must be
reported, or the run is INVALID (the row BLOCKED). A real state that breaks one FAILS the row. bombadil cannot drive a
GPUI window, so the native rows evaluate their own; the web specs can take the same names where the meaning is the same.

| property | holds when | native rows | Vigil (bombadil) |
| --- | --- | --- | --- |
| `modelCentred` | the drawn silhouette's box center is within 4 % of the view's | surface3d, surface3d_producer, the showcase's tiles | `heroCentred` (the portrait's art in its screen) |
| `modelFillsView` | the silhouette fills 40 to 92 % of the view and touches no edge | surface3d, surface3d_producer, the showcase's tiles | not yet |
| `shaderOnOffShown` | a look (lighting, a shader) is measured both off and on | surface3d, surface3d_producer, the showcase's look tiles (with the perceptual compare) | not yet |
| `movesWhenPlaying` | while the model plays, consecutive frames sampled at 12 fps differ (not a frozen clip) | surface3d, surface3d_producer, the showcase's fox | not yet |
| `noTeleport` | the model's center never steps more than 0.22 of the view's half-width between two frames | surface3d, surface3d_producer, the showcase's fox | not yet |
| `staysInView` | the model is drawn on every frame and never reaches the view's edge | surface3d, surface3d_producer, the showcase's fox | not yet |
| `textWithinComponent` | a text run sits inside its label's box, and the box inside its container | every row's HUD, close_release's cards; `textWithinFrame` for words drawn into a showcase tile's frame | `textNotClipped` (no run cut by its box, a clipping ancestor or the window) |
| `textCentred` | a centered run is within 0.75 px of its box's center | every row's HUD, close_release's cards | not yet |
| `noElementOverlap` | no two runs in one container intersect | every row's HUD, close_release's cards | `debugPanelUncovered` (one panel) |
| `numbersFormatted` | a number has a spaced unit at that unit's precision; a live number is tabular | every row's HUD | not yet |
| `textFormatted` | casing by role, no doubled or edge spaces, a size on the one type scale | every row's HUD | not yet |
| `noConsoleErrors` | no console error after any action | (no console) | Vigil |

The model properties are drawn off screen (the fox at each view's pixel size, both looks, three poses of its sway)
before the live cases; their canaries are a fox moved off center, one too far away and one too close. The text
properties are evaluated by the HUD on what each frame painted (`hud::label` shapes each run, paints it and records
where); their canary is a card the HUD paints in invisible ink on its first frame (a run too long for its box, two
runs on one spot, a run painted off center, `12.3456pt`, a lower-case stamp). `libs/gpui/gpui-components/tests/show_registry.rs` holds every
on-screen test to a row with a scene and a claim and to `show::begin`, and runs the checks' own canaries.

**The checks are a library**: `vulpine_gpui_components::show_bar` (`libs/gpui/gpui-components/src/show_bar/`) holds the
pixel checks with no GPUI, window or vulpine type in them, so they can be used without the kit: `framing` (the
silhouette on a known ground with masks, `modelCentred`, `modelFillsView`, `shaderOnOffShown`, `textWithinFrame`),
`motion` (`movesWhenPlaying`, `noTeleport`, `staysInView` over a window sampled at 12 fps, after
[diorama](https://github.com/sloemo01/diorama)'s FROZEN / TELEPORT / OFFSCREEN frame recorder, MIT) and `perceptual`
(CIEDE2000 over white and over black, the Vysniauskas anti-aliasing classifier, masks and a red/yellow/blue diff image,
ported from [legend-spark](https://github.com/LegendApp/legend-spark)'s golden diff, MIT, `LICENSE-legend-spark`). The
perceptual compare passes a half-pixel edge shift (counted as `antialiased`) that the gate's per-channel compare fails,
and fails a hue shift under 8 of 255 that the per-channel compare passes; `gate.rs` keeps its per-channel compare and
manifests, and a baseline caller reaches the perceptual one through `show_bar::Picture`. The motion properties are drawn
off screen over 3 s of the fox's sway (canaries: the window frozen on one pose, one pose skipped by a quarter of the
view, a drift out of view); `libs/gpui/gpui-components/tests/show_framing.rs` runs every model property and canary with
no window. A host's own showcase can hold its tiles to the same checks.

## At rest

**Image memory**. GPUI's Metal atlas packs pictures into 1024 x 1024 shared-storage textures and frees a texture only
when its last tile is dropped. A shared texture costs the process the pages ever written, so a window that played a clip
and holds one picture at rest keeps every page the clip wrote into that picture's texture.
`atlas::trim(window, &mut held)` (once, when the window rests) drops each held picture's tile and hands back the same
picture under a new id (`atlas::rekeyed`): the old texture is freed and the picture is uploaded once into a texture of
its own pages. The 2D fox calls it at each rest.

A GPUI window at rest wakes its process 0.3 to 1.4 times a second, not at the display's refresh rate. The kit takes its
ten gpui-fast crates from vulpine's fork of gpui-fast, voidfab/gpui-fast at the tag the workspace root pins, through
`[patch.crates-io]`: the published crates with the kit's patches as commits. Its idle display-link commit parks a
window's CVDisplayLink while GPUI wants no frame. GPUI's frame waker restarts it as soon as a view is notified, a window
is refreshed or `request_animation_frame` is called, so an animation still runs at the display's rate. A `[patch]`
applies only in the workspace that names it, so **a window crate on the kit names the same fork rev in its own
Cargo.toml**.

gpui-fast itself carries the two list patches as commits of the same fork. A list keeps the layout nodes of rows it no
longer shows for at most 2,048 nodes, not for 240 frames, so a log that churns and then rests no longer holds the
burst's nodes; and `remeasure_items` measures only the rows it names.

A parked link is restarted only by a start that runs it. A start can fail or be skipped (no screen during a display
change), and GPUI calls the waker only when a window becomes dirty, so a link marked running before such a start would
freeze the window until an occlusion or screen change. The platform keeps the link parked until
CoreVideo starts it, retries a failed start (50 ms, doubling to 1 s), and restarts every window's link after system
wake, screen wake and session activation, when CoreVideo can stop a link with no notification to the window. The idle
row's `recover` and `session` windows force both faults; before the fix 0 of 7 and 0 of 4 notifies were drawn.

## Paths that move and the focus trail

- `path_motion` (feature `path-motion`): vulpine-gpui-motion's morphs (`thinking_mark`, `wavy_bar`) and write-on (`written`)
  painted as GPUI paths. Each canvas asks for the next frame only while its host says it moves (thinking, a write under
  way, a busy bar) and never under Reduce Motion. `libs/gpui/gpui-components/tests/path_motion_gate.rs` counts the frames.
- `focus_trail` ships in every build of the kit, with no feature. The settings group's tiles, swatches, switches and
  buttons are always wrapped in `focus_trail::spot`. A spot does something only in a window that attached a
  `FocusTrail` (`FocusTrail::attach`, plus `focus_trail::layer` drawn last). Elsewhere it pushes no id and keeps the
  control's layout, focus handle and paint, so the control is as it was. The Gateway app attaches one; the Glyph's
  settings sheet does not.

## gpu_view: Metal content in GPUI's frame

Every kit window links the painter: its two halves are commits of the kit's gpui-fast fork, the Metal one under the
wide-gamut commit.

- **The element.** `GpuView::register(window, content)` registers a `gpu_view::Content` on the window's own device;
  `gpu_view(&view, Arc::new(snapshot))` is a canvas that queues the view's draw at its place in the frame
  (`Window::paint_gpu`). Size it as any element.
- **Once per change.** In the frame's prepare stage the content draws the snapshot into the view's texture only when
  the snapshot (`PartialEq`), the view's size in device pixels or the window's color format changed. Every frame the
  window draws composites the texture in GPUI's pass: one quad, the rounded clip stack's coverage and the opacity
  applied. At rest the window draws nothing, and neither does the view.
- **What it is for.** Small in-flow content that changes now and then: a chart in a card, a thumbnail. A moving
  painter view costs its whole window a GPUI frame each time, so big always-on scenes (the orb, the 3D fox, the
  lattice) stay on surface3d's own layer.
- **The chart in frame.** `view3d::chart_frame::ChartContent` (feature `view3d`) draws `view3d::chart`'s program: its
  WGSL is translated to Metal by wgpu's own naga once per process and compiled once per device and format, with the
  surface3d view's uniform block and data buffer, so the picture is the same picture. The conversation window's forecast
  and heatmap cards draw with it, wiping in once: a picture carries its wipe's step (`ChartPicture::intro`) and
  `chart_frame::Reveal` steps it for the host, which asks its window for a frame only while the wipe runs.
- **Any program in frame**. The chart's Metal half is `view3d::program_frame`: a `Program` (a WGSL source and its two
  entry points), a `Programmed` snapshot (its uniform floats for the view's size, its data floats, its clear color) and
  `ProgramContent`, the `Content` that draws one; `gpu_ms` times a draw on the GPU for a report. `ChartContent` draws
  through it, and so do vulpine-gpui-cards' lit pictures (`vulpine_gpui_cards::glamour::shine`). The wipe's choreography
  is `view3d::arrival::Arrival<T: Morph>` for any body: arrive once when first seen, move once to a body that replaces
  it, rest; `chart_frame::Reveal` is an `Arrival` of a chart.
- **Counted.** `gpu_view::snapshot()` (views, content draws, composites, errors) for a window's journal;
  `GpuView::report()` reads one view, its last place in device pixels included.

The test is `src/gpu_view_tests.rs` (`cargo test --release --features view3d --lib gpu_view`): a heatmap in a
rounded card of a scrolled list, under a badge painted after it and a deferred popover. It is surface3d's own picture of
the same chart pixel for pixel where nothing covers it, the header shows where the list cuts it, the list's ground at
the card's rounded corner, and it is drawn once over two frames and again once for a new snapshot.

## view3d: a 3D view in one call

Behind the Cargo feature `view3d` (`surface3d`; the kit's default build links no wgpu). A kit module:
wgpu presents into a CAMetalLayer on gpui-fast's window composition, a native surface under GPUI's overlay surface. Core
Animation composites the layer, GPUI draws nothing per 3D frame and copies no picture, and anything GPUI draws
`deferred` lands above the 3D picture.

```rust
// in the window's build closure (main thread): the scene is made with GPUI's own device
let orb = View3d::open(window, |gpu, format| OrbScene::new(gpu, format))?;
// in render: a labeled image node the surface follows, sized like any element
div().child(orb.element("orb", "The orb").size_full())
```

- **GPUI's device.** `Gpu::for_window` reads the device of every CAMetalLayer GPUI draws into and opens wgpu on
  the Metal adapter with the same `registryID`. It refuses rather than hand frames across two GPUs.
- **The top anchor**, in the kit and not as a crate patch. gpui-fast places a native surface from the bottom of its
  unflipped view, so a resize carries the picture down with the window's bottom edge (we measured 60 to 120 pt for a
  whole 250 ms step). The container keeps its distance from the window's top, and the surface is placed again whenever
  the content's height changes. `Anchor::Platform` keeps gpui-fast's own placement as the gate's mutant.
- **Frames woken by the scene.** A scene's `draw` answers vulpine-gpui-motion's `Wake`: `Frame` draws again at the
  display's rate, `At(t)` sleeps until then, and `Idle` draws nothing until `FrameWaker::wake` (any thread) or a resize
  asks. One producer thread per view presents straight to the layer and never waits on GPUI. GPUI's display link (parked
  at rest since the patch) gates no 3D frame, so a parked window still shows the scene at its own rate.
  `request_animation_frame` held an unfocused window at 22 to 23 fps and is not used.
- **The readback.** `View3d::alignment()` says where AppKit and Core Animation put the picture against its
  element (the host view's frame, the layer's frame, the drawable and the scale). `stats()` counts presents,
  configures, placements and drift.
- **The device's features**. `Gpu::for_window` still opens the device with no optional feature and WebGPU's limits.
  `Gpu::for_window_with(window, &wish)` and `View3d::open_with_options` (with `Options::device`) ask for a `DeviceWish`:
  optional features and the adapter's own limits. `DeviceWish::renderer()` is the shared list (f16 in shaders, subgroups,
  timestamps, depth32-stencil8, the adapter's limits); the cooperative matrix needs wgpu's experimental opt-in. The
  device gets what the adapter offers (`grant`), and `Gpu::caps` says which, so a feature the adapter lacks is a cap of
  false, not a refused device. Every view opened on one shared `Gpu` uses one wgpu device, so that `Gpu` is opened with
  the union of its views' wishes (`DeviceWish::union`). `open_with` prints a warning when a view asks a shared `Gpu` for
  more than it was opened with. A view opened by `open` or `open_with_options` has its own device and its own wish.
- **Faults** (after [quickgui](https://github.com/egoist/quickgui)'s `gpu.rs`). A `Lost` surface is created again from
  the layer and configured, since configuring a lost surface again never ends. An `Outdated` one is configured again. A
  `Suboptimal` drawable is dropped, not presented, and the surface is configured before the next frame. A lost or
  destroyed device is opened again on the same adapter, the surface is created again on it, and the scene is asked to
  rebuild (`Scene3d::rebuild`; the default answers no and the view stops). A scene that panics stops only its own view
  (`catch_unwind`, logged, `Stats::stopped`). wgpu's errors that no scope catches are counted and logged
  (`Gpu::errors`), not panicked on. `stats()` counts `recreated`, `dropped` and `device_lost`.
- **Every scene recovers**. The views that shared a lost `Gpu` all move to one replacement (`Gpu::replacement`: the
  first producer opens it, the others take it, and its pipeline cache is shared again), and `View3d::current_gpu()` is
  the device a view draws with now (`gpu()` stays the one it opened with). The kit's scenes (the chart, the lattice, the
  filaments, the glyph pass around any scene) and the windows' own (the orb window's disc, the 3D fox) rebuild: each is
  drawn headless, its device destroyed, rebuilt on the replacement and drawn again to the same picture
  (`src/view3d/device_loss_tests.rs`). A scene that does not implement `Scene3d::rebuild` stops on a loss.
  `inject(Fault::DeviceLost)` destroys a view's current device for a live test (the orb window's `--lose-device-after`,
  the 3D fox's live row).
- **Scenes built on the producer**. `View3d::open_on_producer(window, build)` (and `open_on_producer_with` on a shared
  `Gpu`) runs `build` on the view's producer thread, once, before the first frame. Only `build` must be `Send`; the
  scene it makes never crosses a thread, so a renderer whose scene graph is `Rc<RefCell<...>>` (three-rs) or a JS
  context can draw. `Scene3d` itself does not require `Send`; `open` and its siblings still do, since they build on
  the main thread and move the scene. A builder that panics stops the view like a panicking scene. A scene that submits
  to the queue itself (three-rs's `render` and `present`) holds `Gpu::submitting()` around those submits, as the
  producer does around its own. The live test is `libs/gpui/gpui-components/tests/surface3d_producer.rs`
  (`cargo test --release --features view3d --test surface3d_producer`): a scene holding an `Rc` draws 20 frames and
  rests beside a `Send` scene opened through `open_with`, its builder runs on the producer thread, a builder that panics
  stops only its own view, and one wake at rest draws exactly one frame.
- **In a scrolled region**. `View3d::clipped_element(id, name)` places the picture on its element clipped to the
  window's content mask there, with the web panel's geometry (vulpine-gpui-mac-shell's `webpanel::placement`): the
  container takes the part that shows and the picture keeps the element's size inside it, so a card half scrolled out of
  a list shows half its picture and one scrolled away hides. `laid_out()` counts the element's layouts and `hide()`
  hides the picture until its element places it again, so a window that moves a virtual list hides the pictures of rows
  it no longer lays out (as the conversation window does for its web pages).
- **A chart drawn by one fragment shader** (`view3d::chart`):
  `ChartView::open(window, gpu, chart, palette, shape, motion)` draws a forecast of 1 to 10 days (the band
  between the highs and the lows, colored cold to warm, a ring at each day's high and low, the hairlines and the frost
  line, the chance of rain as a streaked bar) or a heatmap of up to 24 x 48 cells (rounded tiles whose intensity runs
  continuously to the look's heat color, the peak in ink with a ring) from one storage buffer, on a shared `Gpu`. The
  shader draws no word: the window sets the days, the values and the axis as GPUI text beside the picture (day `i`'s
  center is at `(i + 0.5) / n` of its width). The colors are the window's (`PlotColors`), the tiles' shape too
  (`Tiling`). The first draw wipes in over 0.9 s and the scene then rests (0 frames; `Unveil::Still` draws once,
  `Unveil::Canary` never rests). `chart::snapshot()` counts the process's charts (opened, open, frames drawn, how many
  still move) from any thread. The conversation window draws card.v1's forecast and heatmap blocks with it.
  `ChartBody::Plot` draws a card.v1 `chart.v1` block the window laid out in a unit box (`UnitPlot`: each value's top and
  floor, the lit value, the forecast's first, the threshold, the band, the axis' ticks): bars side by side or stacked,
  lines, areas, steps and sparklines of up to 6 series of 120 values, every mark slotted (`slot_x`) and every `y` at
  `plot_y` points from the top, so the window's words line up. The program compiles once per wgpu device and format
  (`Gpu::pipeline`, counted by `Gpu::pipelines_compiled`); a chart's own are its two buffers and its bind group.
  `ChartScene` is the scene a gate draws with `offscreen::render`: `libs/gpui/gpui-components/tests/chart_gate.rs` holds
  nine kinds against `libs/gpui/gpui-components/tests/visual/chart/metal-darwin` (suite `native-kit-chart`), each at
  rest after its wipe, one pipeline for all; `libs/gpui/gpui-components/examples/chart_bench.rs` times a chart's open
  with and without the cache.
- **The model's work as a lattice** (`surface3d::lattice`): `LatticeView::open(window, gpu, setup)` draws nodes on a
  jittered grid tied to their neighbors; `observe(Reading)` hands it what the window observed (the work: at rest,
  waiting on the model, a tool call, the reply; the turn's tool calls and reply bytes so far). The `Timeline` turns
  readings into what to draw (an amber sweep while the model is waited on, rings per tool call, token pulses at the
  reply's rate, a 1.2 s fade to rest) and answers `Wake::Idle` once rested, or after 30 s with no new reading, so a lost
  frame never keeps the GPU busy; `set_paused` keeps a hidden window's lattice still. It is drawn at `RESOLUTION` (half)
  of the drawable's size into a texture and blitted up (`Renderer::encode`; 1.0 draws it whole). The hashes are integers
  (PCG), so its captures hold across Metal GPUs. `render_offscreen` draws a `Drive` with no window (the gate's states),
  and vulpine-gpui-scene3d-scenes' `examples/lattice_bench.rs` reads its GPU time a frame from the driver's account
  (IOAccelerator by pid), full against half resolution. `lattice::snapshot()` counts the process's lattices from any
  thread.
- **The terminal look** (`surface3d::glyphs`). A post-pass any scene can take:
  `GlyphPass::new(gpu, format, scene, control)` draws the scene into a texture on the view's own device (at a half or a
  quarter of the drawable's size when the cell is large enough to need no more, `source_divisor`), then one full-screen
  pass draws the drawable as a grid of cells, each one glyph of a ten-step ramp (5 x 6 dots built from ASCII art in
  code, no font) picked by the cell's light and coverage, in phosphor green, amber, the signal ramp or the scene's own
  color, with a scanline; `GlyphStyle::backdrop` fills the view with the ink's ground, off it draws only the cells
  (premultiplied, over a transparent view). The view's `GlyphControl` turns the look on or off per surface from the
  window (then `request_frame`); with it off the scene draws to the drawable as before and the texture is let go. The
  pass answers its scene's wake, so a scene at rest draws nothing look or no look, and a change of look draws one frame.
  `GlyphControl::counts()` reads the frames drawn through the pass and plain. `surface3d::offscreen::render` draws a
  scene once into a texture and reads it back (a gate's baseline, never a window's frame), on `Gpu::headless()` or a
  window's device. The fox window draws its 3D fox with it.
- **The terminal look's modes** (`surface3d::glyphs::{modes, table}`). `GlyphStyle::mode` picks how a cell chooses its
  glyph: `GlyphMethod::Ramp` (above, the cheap mode and the default), `GlyphMethod::Shape` (one compute pass, one
  64-lane workgroup per cell: the cell's 8 x 8 samples split into a light and a dark side, the eight glyphs whose 8 x 8
  masks differ least from it by popcount, then the one whose two fitted levels leave the least squared error; a flat
  cell takes the ramp's step; a cell whose 64 samples equal last frame's is skipped exactly, its kept result redrawn;
  [ascii-fx](https://github.com/Amir-Abushanab/ascii-fx)'s matcher, MIT, re-derived on our own glyphs),
  `GlyphMethod::Braille` (2 x 4 dots over an ordered-dither threshold, unlit dots of a covered cell drawn dim at the
  darker neighbors' level; [glyphcast](https://github.com/MrProLopstar/glyphcast)'s idea, MPL-2.0, re-derived) and
  `GlyphMethod::Edges` (the ramp, with `-`, `\`, `|`, `/` where a Sobel gradient over the neighboring cells is strong).
  The table is the ramp's ten glyphs and twenty-two with a direction or a side, all 5 x 6 dots drawn in code. The modes
  answer their scene's wake like the ramp. `GlyphPass::take_matched` reads how many cells the shape matcher worked out
  (for a test).
- **The dither look** (`dither` and `surface3d::dither_pass`). The rules live in `dither`, pure and library-shaped (no
  window, no device): `Pattern` (Bayer 2, 4 and 8 by the closed form, and a 64 x 64 blue-noise tile made in code by
  Ulichney's void-and-cluster, so no noise texture ships), `InkSet` (two colors, sixteen, or Vivid P3 accents past
  sRGB), and `pick`, which sends a color to OKLab, finds its two nearest palette entries and lets the cell's threshold
  choose between them by the color's place along that segment. `DitherPass::new(gpu, format, scene, control)` runs the
  same rules in WGSL over any scene, the way `GlyphPass` draws one as glyphs: the scene draws into a texture of the
  drawable's size, then one full-screen pass draws square cells. A scene names its text runs' rectangles
  (`DitherControl::set_text`; `LabelPass::boxes` gives a label's), and under `Text::Crisp` each pixel inside one takes
  its nearest palette color at full resolution, so letters keep their shapes (the text-aware mask of canvas-ui's
  RetroDither, re-derived: that source is Commons Clause). The pass answers its scene's wake. `effect::Look::Dither`
  carries the same look over GPUI panels; its Metal branch is a held commit for the gpui-fast fork, and
  until it lands the look draws plain there.
  The profile cases (`vulpine_gpui_gate::profile_bench::dither_cases`) time each variant.
- **Palettes, LUTs and colormaps** (`lut`, `palette`, `surface3d::palette_pass` and `surface3d::test_card`). `lut` is a
  3D lookup table (`Lut`): `side³` sRGB-encoded colors, red fastest, sampled `Nearest` (hard edges stay hard) or
  `Trilinear`, read from and written as a `.cube` file (`Lut::parse_cube` refuses a 1D table, another domain, a side
  outside 2..=65 and a short table). `palette` bakes looks into tables (`Grade::bake`). The looks are a snap to a period
  palette in OKLab (`PeriodPalette`: xterm's ANSI 16 and 256, CGA, the Game Boy's greens, Nord, the fox's four), a
  posterize in RGB or OkLCh, a colormap by OKLab lightness (`Colormap`: viridis, magma and inferno from viridisLite's
  ten stops of matplotlib's CC0 tables; turbo from Google's Apache-2.0 fit; Inigo Quilez's cosine formula; an amber
  LED), smooth or banded, and a duotone ink. `p3_edge` pushes an sRGB ink to Display P3's edge at its lightness and hue.
  Each palette and map names its source (`provenance`). `PalettePass::new(gpu, format, scene, control)` draws its scene
  once at one panel's size, then shows a `Sheet` of up to eight panels, each through its own table (one RGBA32F 3D
  texture), with an optional ordered pre-dither of one look step (Bayer or the blue-noise tile). `Sheet::shade` is its
  CPU twin. `TestCard` is every hue at every lightness over a gray ramp. The gate draws six sample sheets over
  the card (`libs/gpui/gpui-components/tests/palette_gate.rs`,
  `libs/gpui/gpui-components/tests/visual/palette/metal-darwin`).
- **Brighter than UI white** (`edr` and `surface3d::edr_pass`; the HDR / EDR family). The rules live in `edr`, pure and
  library-shaped: linear light in multiples of SDR white, `Headroom` (AppKit's current, potential and reference EDR
  values; `screen_headroom(window)` reads the window's screen on the main thread), BT.2390's EETF re-derived from the
  report (`Eetf`: the Hermite knee in the PQ domain, at 203 nits for SDR white) applied to a pixel's largest channel so
  the hue holds, and the per-channel clip it is judged against (`fit`). `OutputColor::EdrLinear` is the one surface mode
  that asks Core Animation for EDR: linear extended sRGB in half floats, `wantsExtendedDynamicRangeContent` on (the SDR
  modes keep it off). `EdrPass::new(gpu, output, scene, control)` draws any linear scene into a half-float source, then
  one full-screen pass fits it to the live headroom (or to SDR white on an SDR surface, so a screen with no EDR gets the
  same picture rolled into white) and writes the drawable's encoding; `Fit::Split` puts the clip over the roll-off in
  one frame. `edr_orbs::Orbs` is the scene it is judged on. `profile_bench::edr_cases` times each surface and fit.
- **The pixel look** (`surface3d::pixel`). `PixelPass::new(gpu, format, scene, control)` draws any scene into a
  TRUE low-resolution canvas (`Canvas::Rows(n)`: n texels tall, the width in whole eighths of the drawable's aspect; or
  `Canvas::Fixed`), snaps each texel to a `Ramp` in OKLab (up to sixteen colors; `Ramp::ember` is the 2D fox's own), and
  presents it `Scaling::Nearest` at a whole scale on a whole-pixel origin (`place`: every texel a k x k square, nothing
  crawls as the window resizes), `Sharp` (sharp bilinear at any scale: flat texels, a one-device-pixel blend at their
  edges, re-derived from the technique) or `Linear`. `Ground::Clear` keeps a transparent view's art on its card (under
  half coverage clear, the rest opaque). `PixelControl::pulse` plays a resolution pulse (the canvas coarsens by 2, 4, 8
  and back over 0.48 s: a state change seen as a transition). `None` draws the scene itself. `pixel::sprite` is the CPU
  half: sprites, the 9-slice (`nine_slice`, corners kept, edges tiled so a pattern keeps its pitch), a 24 x 24 frame and
  a 3 x 5 font made here, a `Board` and `SpriteScene`, which shows one texel for texel. The pass answers its scene's
  wake (`Frame` only while a pulse plays).
- **A quality ladder and the low-power rule** (`view3d::quality`). A scene names its rungs from the richest to the
  cheapest, each with a GPU budget in ms a frame (`Rung`). `Governor` holds the person's choice (`Choice::Auto` or a
  rung held) and, on auto, reads each frame's GPU time (`GpuTimer`: timestamp queries at spans of the frame's passes,
  resolved by the NEXT frame's command buffer (resolved in their own, a render pass's end stamp was missing in 230 of
  241 frames on an M3) and read back a frame or two later; the view's device asks for `TIMESTAMP_QUERY`, and without
  it auto holds its rung): six frames in a row over budget step down, two seconds under 35 % of it step up.
  `read_power()` reads on battery (IOKit's time-remaining estimate), Low Power Mode and the thermal state
  (NSProcessInfo); `rule()` drops a rung on battery or a fair thermal state, holds the cheapest in Low Power Mode or a
  serious one, and stops the scene when it is critical (or Low Power Mode and serious). A scene reads the power when it
  starts moving and once a second while it moves, never at rest; the rule only ever lowers the choice. `LadderState`
  carries the rung, the GPU ms and why it stopped to the window's thread.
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
  the ladder's `GpuTimer` skips it (`profile::unless_profiled`) and the rung holds. `vulpine_gpui_gate::profile_bench`
  holds the kit's scenes as profile cases.
- **Script visuals' pictures**: an application's shader host sits on the kit's `view3d` and its quality and upscale
  rungs (full, two-thirds and half brought up by FSR1 in `view3d::upscale`, quarter blitted up). `view3d::prims` draws
  boxes, spheres, cylinders (instanced) and lines, lit, with depth, framed on their bounds by an orbit camera the
  pointer drags. Both play for 8 s after they open and while the pointer is over them, then rest at 0 frames; under
  Reduce Motion they draw once. Headless tests: `libs/gpui/gpui-components/src/view3d/visual_tests.rs` (`cargo test
  --features view3d --lib view3d::visual_tests`).
- **Signal filaments** (`surface3d::filaments`), on the ladder: particles in curl noise
  held to a fox head's silhouette, drawn as lines into a fading trail and toned premultiplied over the view's ground.
  Three rungs (24,576 / 12,288 / 4,096 particles; the trail at full or half resolution; 2.0 / 1.0 / 0.5 ms).
  `FilamentsView::open(window, choice, look)` opens it transparent on its own device;
  `speak(Speech::Levels { ... } | Speech::Presence)` and `hush()` drive it from the window's thread; a
  `vulpine.level.v1` track (`Levels`) is numbers only. It grows 2.2 s when it opens, moves while the voice speaks and
  1.6 s after, then answers `Wake::Idle`; stopped by the low-power rule it steps nothing (a still at most) and looks
  again every 2 s only while the voice speaks; under Reduce Motion it draws one still. The fox window's **Signal** look
  draws it. `surface3d::offscreen` draws any scene into a texture
  (`Gpu::headless_with(wish)`, `Offscreen::draw`, `read_rgba`: one target over many frames) for the gate's captures and
  the per-rung GPU times.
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
- **Labels in the frame** (`view3d::labels`). A scene ends its draw with `LabelPass::draw(frame, &labels)`: one render
  pass that loads the drawable as the scene left it and draws each `Label` (its words, its point and `Align`, its size,
  ink and an optional rounded plate) as a quad whose coverage comes from an atlas on the view's device. CoreText shapes
  and rasterizes each string once at its size in device pixels (the system UI font, as GPUI's text; `core-text`,
  `core-graphics` and `core-foundation` at the versions font-kit already links), uploaded the first time it is drawn; a
  frame whose labels were drawn before uploads 0 bytes (`LabelPass::counts`). The labels move with the picture in the
  same frame and a frame at rest still draws nothing. The gate is `libs/gpui/gpui-scene3d-scenes/tests/labels_gate.rs`
  (below). The thinking lattice is its first user.
- **Labels on a plane, sharp at any tilt** (`view3d::sharp_labels`). A `PlacedLabel` is a `Label` in its own plane's
  points and a `Plane` that carries them to clip space (`Plane::flat`, `Plane::tilted`, or any camera's matrix by
  `Plane::from_matrix`); `SharpLabelPass::draw(frame, &labels)` draws them in one pass that loads the frame. Each label
  picks its route (`LabelMode`): `Sharp` is the Slug method (`view3d::slug`, after
  [cidre](https://github.com/yury/cidre)'s `mtl-slug`, MIT): CoreText's glyph outlines as quadratics in two storage
  buffers, built once per font and glyph, each glyph quad dilated by half a pixel in perspective and each pixel solving
  the curves in its band; `Coverage` is the CoreText mask sampled across the plane. A label on a tilted or scaled plane
  draws sharp by default, one on `Plane::flat` by its mask: at 3x the mask's 10-90 % edge is 4.93 px wide and Slug's
  0.96.
- **Vector paths** (`view3d::mesh_paths`). `VectorPass::draw(frame, &shapes)`: a `PlanePath` is a lyon path (lyon
  1.0.19, the version GPUI links), a fill, a stroke and a plane. Fills and unit-width stroke outlines are tessellated
  once and kept by the path's points; the vertex shader extrudes a stroke by its width, so a width, an ink or a plane
  that changes every frame rebuilds no mesh. 4x MSAA in a memoryless target, resolved into a layer composited over the
  scene with `LoadOp::Load`. `sample_shapes` is the scene the gate draws.
- **A vello layer** (feature `vello`, `view3d::vello_layer`). `vello_gpu` 0.3.0 (linebender's renamed `vello_hybrid`) is
  on the kit's wgpu 30.0.1, so `VelloLayer::draw(frame, |scene| ...)` renders a 2D scene (gradients, blends, clips,
  blurred rounded rects) in the frame's own encoder straight into its drawable: `TargetInit::SrcOver` loads the scene's
  picture, one wgpu, no copy. `draw_shapes` and `paint_shapes` take the vector pass's shapes (their points carried
  through their planes; vello's scenes are affine). One vello draw a frame. +0.48 MiB on a release binary.
- **A VRM character** (vulpine-gpui-scene3d-gltf-vrm's `vrm_scene`, feature `vrm-scene`). A humanoid VRM, 1.0 or 0.x,
  read and prepared by omuzaki (`VrmModel::load`). It is drawn by omuzaki's renderer on the view's own device, with
  MToon, GPU morph targets, the rig and the file's own spring bones. The scene is built on the producer thread, and the
  kit's own frame loop stands in for omuzaki's stage.
  - omuzaki's fifteen crates are vendored at `libs/gpui/vendor/omuzaki/` (MIT OR Apache-2.0, unpublished; the README there
    gives the trim and every upstream file's sha256).
  - Typed picks drive the face: blink, happy and aa, decision.v1 `noul`s through `picks_from_nouls`. Each eases in,
    is held, and eases out.
  - The scene rests at 0 frames once the picks settle, the stream stops and the springs have had 90 frames.
  - It also puts the decision model in front of the face:
    - every VRM preset an expression names (the five emotions, blink, the lip vowels aa, ih, ou, ee and oh) is bound
      to a custom channel of its own (`vrm/route.rs`), so it reaches the model whole; a model without the preset
      falls back to omuzaki's ARKit channels, and `ModelInfo::missing` names what reaches nothing;
    - the decision.v1 `choice` question `expression` (`vrm/mood.rs`): a guarded reply's probabilities become the emotion
      presets' weights (a floor of 0.15), held until the next reply. The driver is a trait, `ExpressionDriver`:
      `FakeStream` for the tests and a host's own client for a live model;
    - The mouth shapes play as a `LipTrack` on the lip presets (`vrm/lips.rs`; the cues come from
      a host's viseme track, timed by the segments when the host sends them);
  - The kit has no `decide` feature and no model client at all. The decision wire the avatar speaks is the avatar
    contract's (`vulpine_gpui_scene3d_gltf_vrm::avatar::wire`: the decision.v1 request, answer and reply guard).
- **A static glTF model, lit** (vulpine-gpui-scene3d-gltf-vrm's `meshy`, feature `meshy`). A user's Meshy exports (static
  GLB files) drawn on the view's own device. No new package: the reader is the kit's, and image's PNG, JPEG and WebP
  decoders were already in Cargo.lock.
  - `glb::read` is a bounded GLB reader: the default scene flattened into world-space triangles, metallic-roughness
    materials with KHR_materials_ior, KHR_materials_specular and KHR_materials_emissive_strength. An absent extension
    draws its defaults (core glTF's look); a value out of range draws the default and a finding names it; a file that
    requires Draco, meshopt or KTX2 is refused with the recipe.
  - `residency::plan` bills each texture from its header (RGBA8 with mips) against a `TextureBudget` (256 MiB by default):
    `Policy::Downscale` halves the costliest until the total fits, `Policy::Refuse` refuses it; the report says which.
  - `meshy/lit.wgsl` is GGX with the ior/specular F0/F90 mapping after
    [nanoraster](https://github.com/taucad/nanoraster)'s shader.wgsl (Apache-2.0; its three.js r184 routines MIT), a key
    light, a sky/ground ambient, PBR Neutral and 4x MSAA. `Materials::Core` draws the same model as core glTF, to
    compare.
  - `MeshyScene` reads and uploads on its first frame (the producer thread), draws once and rests; `Control::spin`
    plays one 4 s turn. `meshy::wish()` asks for TEXTURE_COMPRESSION_ASTC (granted on an M2 Max); the ASTC
    encode is not built yet.
  - The tests (`cargo test --manifest-path libs/gpui/gpui-scene3d-gltf-vrm/Cargo.toml --features meshy --lib meshy::`) draw models authored in code (`meshy::fixture`, CC0) on a
    headless Metal device and read pixel statistics back; `measure_local` reads `VULPINE_MESHY_GLB` (ignored; run
    by name).
  - The model's own clips. `glb::read` keeps a model's skins, morph targets and animation clips as an `anim::Rig`
    (`libs/gpui/gpui-scene3d-gltf-vrm/src/glb/rig.rs`, every count bounded; a clip it cannot keep is a finding and the
    others play, a rig it cannot keep draws the model flattened as before). `anim::Keys` samples STEP, LINEAR (rotations
    by the shortest slerp) and CUBICSPLINE (tangents scaled by the key interval), re-derived with
    [GitTurtle](https://github.com/FernandoX7/GitTurtle)'s evaluator (MIT) as the code reference and held by
    `libs/gpui/gpui-scene3d-gltf-vrm/src/anim_tests.rs` to
    [caixa-bevy-animation](https://github.com/pleme-io/caixa-bevy-animation)'s `gltf_curves.rs` formulas. The scene
    poses on its producer thread: morph deltas, then `world(joint) * inverseBind` skinning on the CPU, the posed
    vertices written into the vertex buffer only on a frame whose clip time moved. The first clip plays once on load and
    rests; `Control::play(Playback::Loop | Once)`, `pause` and `set_clip` drive it, and `Control::load` swaps the model.
    The rigged fixtures are `fixture::tail()` (code, CC0: every interpolation, a morph target) and `fixture::FOX`, the
    Khronos sample fox (`libs/gpui/gpui-scene3d-gltf-vrm/tests/fixtures/fox/Fox.glb`, CC0 model and CC-BY 4.0 rig, its
    LICENSE.md beside it). The compute skin pass replaces the CPU skin for large rigs.

The gate row is `libs/gpui/gpui-components/tests/surface3d.rs` (the native gate). Two views in one window take seven
window sizes, and every readback must be on its element. Their frames must make no picture copy, counted by the
copywatch (a dylib injected into the run and named in `VULPINE_SURFACE3D_COPYWATCH`; it is not shipped with this
library, and without it the row prints SKIPPED), and a readback canary must be counted. At rest a view presents one
frame per size and nothing else. gpui-fast's own placement must fail. In `survive` one view's scene panics on its 30th
frame and must stop only itself. The other view takes an injected lost surface, an injected suboptimal drawable and a
destroyed device (`Device::destroy`), and must present again after each. Its `Gpu` asks for `DeviceWish::renderer()`
plus a feature Metal never offers: f16 must be a cap, and the absent feature a cap of false.

`examples/orb3d` is the Glyph's orb (the classic disc, first drawn in a web page): its drive, its uniforms and its
fragment shader, ported to WGSL (`orb.wgsl`), and its noise
field byte for byte, drawn into its texture by a pass rather than uploaded. A GPUI card sits above the orb, and labeled
**Phase** buttons set its phase. Flags: `--phase`, `--picture WxH`, `--no-focus`, `--exit-after S`, `--frames-dir DIR`,
`--window-file PATH`. Measured beside a WebKit-child orb at the WebKit orb's size
(320x240 pt) both hold 60 fps and spend GPU time of the same order a frame (0.3 to 0.6 ms by the driver's account,
noisy). The native window uses 130 MiB animating and 38 MiB at rest. The WebKit one uses 230 MiB and 168 MiB. GPUI draws
0 frames a second for the native orb.

## Shader looks over a subtree

Behind the Cargo feature `effect`. The terminal look, natively and without WebKit: any subtree drawn as
ASCII glyph cells (Vigil's web pass, ported to Metal) or through a CRT (curved glass, split channels, an aperture
grille, scanlines, a band that rolls once).

```rust
// in the view: `effect: Effect` (Effect::new(Look::Plain, reduce_motion)), `clock: Instant`
let uniforms = self.effect.frame(self.clock.elapsed().as_secs_f64(), window);
effect::over(uniforms, px(12.0)).w(px(420.0)).bg(card_ground).child(card)
// a labeled control: self.effect.set_look(Look::Ascii(Ascii::VIGIL), now)
```

- **How it draws.** `effect::over` is a rounded `overflow_hidden` container, which gpui-fast already gathers into a
  scene of its own: a rounded clip group, drawn at its place in the window's draw order. Before the content, it paints
  four 1 px sentinel quads that carry the look's sixteen values. The renderer patch
  (gpui-fast-apple's `vulpine-effect`) finds them once
  the group's content is drawn. It copies the target under the group's visible bounds and draws the look over those
  bounds from the copy. Siblings and overlays painted later land on top, unshaded. GPUI's scene and element API do
  not change.
- **Which build draws it.** Without the patched renderer (a plain build), the sentinels round to
  nothing and the subtree draws plain. A window that wants looks:
  1. builds on a gpui-fast-apple that carries the held `vulpine-effect` commit;
  2. turns on gpui-fast-apple's `vulpine-effect`;
  3. turns on the kit's `effect-renderer`, so that `effect::renderer_applies()` reports it.

  Cargo refuses a dependency feature the registry crate lacks, even when it is off, so the kit cannot do this for a
  window.
- **Motion.** `Effect` keeps the mix, the CRT band and the played level (`set_level`) on vulpine-gpui-motion's `Stepper`.
  A look fades in over 0.32 s and out over 0.2 s, and hands over to another kind through plain. A CRT rolls its band
  once, over 0.9 s. Then it rests, and `Effect::frame` asks GPUI for no frame. Under Reduce Motion a look comes and
  goes at once, no band rolls and the level is not followed.
- **Limits.**
  - The look reads what the target holds under its bounds, so a translucent subtree's backdrop is shaded with it.
  - A group in a scroll layer is shaded per tile.
  - A native surface on the composition (surface3d, a web panel) is not in GPUI's frame, so no look reaches it.


## Wide color: oklch's vivid colors on a P3 display

Every window on the kit links the fork's renderer and its wide-gamut commit, and
`vulpine_gpui_components::init` calls `wide_gamut::install()`,
which turns wide color on when a screen can show Display P3. The window then draws into an `RGBA16Float` drawable tagged
extended sRGB, so a color past sRGB reaches the panel as it is. Every existing sRGB color stores the same value as
before.

- `VULPINE_WIDE_GAMUT=0` keeps every window in the published 8-bit drawable. On an sRGB-only setup the kit leaves the
  switch off, since the 8-bit drawable shows the same picture there at half the memory.
- `wide_gamut::set_enabled(on, cx)` flips the switch and redraws every window; a host can offer it as
  a toggle.
- `color::oklch(l, c, h, a)` and `color::oklab(l, a, b, alpha)` return extended-sRGB `Rgba`s that are not clipped.
  A color past P3 is mapped onto P3 by CSS Color 4's chroma reduction. `color::clipped_srgb` is the per-channel clip
  that gpui-component's `oklch()` and an 8-bit window give.
- `theme::hex` and `color::parse` read `oklch(L C H [/ A])` and `oklab(L a b [/ A])` tokens, with CSS percentages.
- A wide window's drawables take 8 bytes a pixel instead of 4. Headless renderers keep their own switch, off, so the
  native gate's baselines stay 8-bit.

## The two halves: wasm32

The kit's macOS half is gated by target, so a crate on the kit builds for `wasm32-unknown-unknown` (libs/gpui/gpui-cards
does):

- macOS only (`[target.'cfg(target_os = "macos")'.dependencies]`): objc2, objc2-app-kit, objc2-foundation, block2 and
  gpui-fast-apple, with the modules on them: `wide_gamut`, `light`, `gpu_view` and `view3d` behind its feature (the
  shell's modules on them are libs/gpui/gpui-mac-shell's);
- native only (`cfg(not(target_family = "wasm"))`): the kit's `gallery`;
- everywhere: the theme, `color`, `a11y`, `elements`, `dashed`, `atlas`, `motion_trace` and the re-exported GPUI. gpui-fast-platform is named with `default-features = false`: its default `multithreaded` only
  reaches gpui-fast-web, where it wants wasm atomics and a nightly build-std.

The macOS graph is unchanged: the same packages and features, and the library's `Cargo.lock` still checks `--locked`.

## Build and test

A member of the GPUI library workspace (`libs/gpui/gpui-library`: its one `Cargo.lock` and `[patch]`), edition 2024.
The GPUI fork the library pins (gpui-fast 0.1.17) needs Rust 1.98 or newer; the kit builds with the library's pinned
1.98.1 (`rust-toolchain.toml`).

```
cargo test --release --manifest-path libs/gpui/gpui-components/Cargo.toml --all-targets
cargo build --release --manifest-path libs/gpui/gpui-components/Cargo.toml --example kit-gallery
```

The tests: the theme (contrast, the token file, the two kits' tables), the rule (a node reads back its role, name,
description and value; every kit element publishes a named node; trybuild's three cases), the gallery's Gateway status
over a link, and the gallery's flags. The panel, tray, key and chord tests are libs/gpui/gpui-mac-shell's.
`gallery_focus` runs the gallery's app and window as `--no-focus` does and checks it is an Accessory app before its
first window and reads not focused by the frontmost pid; `close_release` opens and closes each kind of kit window four
times with the wake off (the control, which shows whether this run can see a linger) and four times with it on, where
every window, content view and layer must be gone before the next opens: the no-focus float, a titled normal-level
window that takes the mouse (the Admin pop-outs') and GPUI's PopUp panel under `WindowPolicy::PANEL` (the conversation
window). Both take vulpine-gpui-mac-shell as a dev-dependency (its `focus` and `close`). It is the native gate's close
row. All of them briefly show a window or a menu-bar item and remove it, and check that the process never became the
frontmost app (the frontmost app's pid, not `NSApp.isActive`, which a terminal's child reads from its terminal). Run the
gallery from a shell without `DYLD_*` variables.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), and Apache-2.0 alone for the knob (`src/knob.rs`;
`LICENSE-meliora`). Code ported from other projects keeps its notice beside the crate (`LICENSE-distortion-waves`,
`LICENSE-earwig`, `LICENSE-legend-spark`, `LICENSE-liquid-gooey`, `LICENSE-meliora`, `LICENSE-neko`,
`LICENSE-tessel-editor`, `LICENSE-elyterminal`).
