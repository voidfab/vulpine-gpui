//! vulpine-gpui-components: what every GPUI window shares.
//!
//! - [`theme`]: the slate tokens, the same names and values as the web palette's (a test holds the two tables equal);
//! - [`a11y`]: the labeled-node rule as a type: an element with no id, role and name does not compile;
//! - [`elements`]: the kit's labeled elements (button, toolbar, list and rows, card and its rows, status);
//! - [`atlas`]: GPUI's image atlas trimmed when a window rests (the held picture re-keyed, its dirtied texture
//!   released);
//! - `view3d` (feature `view3d`; `surface3d`): a wgpu view in one call, presented into a CAMetalLayer on gpui-fast's
//!   composition surface (GPUI draws nothing per 3D frame), top-anchored, its frames woken by the scene (the engine is
//!   vulpine-gpui-surface's `surface3d`; the visual.v1 shader host is the app edge's);
//! - [`gallery`]: the kit gallery's view (`examples/kit-gallery.rs` is its window; the native gate draws it headless);
//!   its Gateway status reads a [`gallery::Link`] the app wires in (the kit links no gateway client; the app holds
//!   the gateway link and the decision client);
//! - [`confirm`]: a write's confirm step: the plan in words, Confirm / Keep, one write at a time, the receipt;
//! - [`led`]: a status LED, its mode after reduced motion;
//! - [`dashed`]: a dashed border that shows at card sizes, painted on a canvas (GPUI's `border_dashed` does not);
//! - the macOS app shell (the AppKit helpers, the overlay window policy and order, the tray and the tray app, the keys,
//!   the web panel, the focus read, the wake after a close and the save panel) is libs/gpui/gpui-mac-shell's
//!   (`vulpine_gpui_mac_shell::appkit`, `window_policy`, `tray`, `hotkey`, `webpanel`, `focus`, `close`, `save`, ...);
//! - the native gate and the showcase capture kit are libs/gpui/gpui-gate's (a dev-only crate beside the kit:
//!   `vulpine_gpui_gate::gate`, `vulpine_gpui_gate::capture`; `tests/native_gate.rs` still draws the gallery);
//! - `effect` (feature `effect`): a shader look over any subtree (ASCII, CRT), drawn by the renderer patch, a commit on
//!   the voidfab/gpui-fast fork (feature `effect-renderer`), its motion on vulpine-gpui-motion and at rest at 0 frames
//!   (`vulpine_gpui_looks::effect`, as are `color`, `dither`, the EDR math, `lut` and `palette`: callers name
//!   vulpine-gpui-looks);
//! - [`motion_trace`]: an animation clock with a time scale (`VULPINE_MOTION_TIME_SCALE`) and a per-frame trace of
//!   element boxes at 60 fps of animation time (`VULPINE_MOTION_TRACE`), judged by the visual gate's motion checks;
//! - [`vulpine_gpui_looks::color`] and [`wide_gamut`]: oklch and oklab colors that keep their chroma past sRGB (CSS
//!   Color 4's P3 gamut map, theme tokens in `oklch(...)`), and every window drawn in wide color on a P3 display (the
//!   renderer's wide-gamut switch, a commit on the voidfab/gpui-fast fork; `VULPINE_WIDE_GAMUT=0` keeps 8-bit sRGB);
//! - [`gpu_view`]: Metal content inside GPUI's frame (the in-frame painter every window links), drawn once per change
//!   into its own texture and composited where the element sits: clipped, scrolled and covered like any element.
//! - [`light`]: light on one element (a bloom, a phosphor trail, a raster through the glow) drawn by the GPU over just
//!   its bounds in GPUI's pass, the crisp marks painted over it (`vulpine_gpui_looks::light`'s painter);
//! - [`look`]: the looks as painter modes (flat, dither, dot matrix, CRT, pixel, ASCII) every chart paints through, and
//!   the Fox and Slate token files for [`theme::Theme`]; the charts themselves (spark, bars, heat, gauge, the line
//!   plot, the dashboard cards, the voice contour, the tiles, the look picker) are libs/gpui/gpui-charts';
//! - [`text_fx`]: words as they happen: a line that decodes in as its partials change, a reply typed on the audio
//!   clock, and light-on-dark contrast and gamma correction for glyph coverage.
//! - `goo` (feature `goo`): pieces that merge like liquid under crisp content (one SDF smooth-union pass: fill, rim and
//!   shadow from the merged field, a tint hook), and the segmented strip's liquid indicator, after liquid-gooey (MIT,
//!   `LICENSE-liquid-gooey`); at rest at 0 frames;
//! - `wave_edge` (feature `wave-edge`): a shape whose edge ripples like water with a voice (the orb Halo's rim, a chip)
//!   and a closing chip's CRT switch-off (a line, a dot, one ripple), at rest at 0 frames;
//! - [`theme`]: the light token files (`fox-light`, `slate-light`), the appearance (follow the system, dark, light),
//!   the active palette every constant draws through ([`theme::set_active`]) and the fox accent's P3 value;
//! - [`slot`]: a slot card: a replaceable part, what fills it, its state chip, a cost meter against its budget and the
//!   caller's candidate rows;
//! - [`nav`]: a grouped sidebar: eyebrows, badges (waiting or alert), the open entry's lit edge; `transition` (feature
//!   `transition`): the reduced-motion setting's read (the page fade and the `Compose` seam went; a page change is a
//!   `look_handover` cover now).
//! - [`control`] and [`receipts`]: a control row with its severity chip and button (grayed with the reason), and a
//!   receipt list marked done, refused or noted.
//! - [`entry`]: a text-entry control row: the typed value in the kit's one-line field, a message slot for what it will
//!   do or why not, Enter submits and Escape cancels.
//! - the test-only draw-while-occluded switch and the occlusion probe are `vulpine_gpui_gate::draw_occluded` and
//!   `vulpine_gpui_gate::occlusion_probe`.
//!
//! The pins are re-exported, so every window links the kit's GPUI: [`gpui`], [`gpui_platform`] and [`gpui_component`]
//! (gpui-kit's components).

// The kit's two halves by target. Every module draws with GPUI alone except the macOS half (AppKit through objc2, the
// Metal renderer's switches, the gate and the 3D views on Metal) and the gallery, which a wasm32 build leaves out;
// libs/gpui/gpui-cards builds for wasm32-unknown-unknown on the rest.
pub mod a11y;
pub mod atlas;
// The glow on something that just changed, and timed rows.
pub mod changed;
// The looks layer (colors, the dither rules, the EDR math, LUTs, palettes, the subtree effect) lives in
// libs/gpui/gpui-looks, and the native content views in vulpine-gpui-surface
// (`vulpine_gpui_surface::appkit::native_view`, the kit's feature `native-view`); callers name
// those crates. A WAV clip played from memory (AVAudioPlayer from bytes; no file on disk).
pub mod clip;
// A write's confirm step: the plan, Confirm / Keep, the receipt.
pub mod confirm;
pub mod dashed;
#[cfg(feature = "diagram")]
pub mod diagram;
#[cfg(all(test, feature = "diagram"))]
mod diagram_tests;
// A one-line text field for a write's form (a close reason, a new label).
pub mod field;
// Brighter than UI white: the EDR headroom and BT.2390's roll-off into it.
pub mod edr;
pub mod elements;
pub mod figure;
#[cfg(test)]
mod figure_tests;

/// The keyboard focus ring a control wears while the keyboard holds the focus.
pub mod focus_ring;
// A tapered blaze from the old focus ring to the new on a keyboard move, half a second, opted in per window; 0 frames
// at rest.
pub mod focus_trail;
// The four-phase gesture (one drag, one edit) and the arc knob built on it.
pub mod gesture;
pub mod knob;
// Three frames for a floating panel (the glass card, the open stage, the device), content-agnostic.
pub mod dither_backdrop;
pub mod frame;
#[cfg(all(feature = "frost-lens", target_os = "macos"))]
pub mod frost_lens;
#[cfg(not(target_family = "wasm"))]
pub mod gallery;
#[cfg(target_os = "macos")]
pub mod gpu_view;
#[cfg(all(
    any(feature = "view3d", feature = "program-frame"),
    target_os = "macos"
))]
#[path = "view3d/program_frame.rs"]
pub mod program_frame;
// A status LED (the shadow Admin's phase LED), its mode under reduced motion as `phaseLed`. Honeycomb cells painted
// flat, dithered or as LEDs, and the hex widgets' shared motion.
pub mod hex;
// The two-layer hex transition (a reversible per-cell mask, any dispersion order) and its looks (plain, and the
// military grit / nanosystems / industrial look with its palettes).
pub mod hex_grit;
pub mod hex_transition;
// The hex dissolve's cover (ground cells and grit marks over a drawn page), for the setup window and the look
// hand-over's hexagons.
pub mod hex_cover;
pub mod led;
// Pieces that merge like liquid under crisp content: one SDF smooth-union pass (fill, rim and shadow from the merged
// field) on the in-frame painter, after liquid-gooey (MIT). Behind `goo`.
#[cfg(feature = "goo")]
pub mod goo;
// A slab of clear glass (vulpine_gpui_looks::glass_quad's painter): one draw a slab.
#[cfg(target_os = "macos")]
pub mod glass;
// A picture tipped into perspective, sharp or soft (one quad, its soft levels made once on the GPU; strips where there is
// no painter). Behind `perspective-image`.
#[cfg(target_os = "macos")]
pub mod light;
#[cfg(feature = "perspective-image")]
pub mod perspective_image;
// The listening glow in GPUI's frame (vulpine_gpui_looks::aura's painter) and the view that drives it from a voice
// (vulpine_gpui_motion::voice_env), on every target: the soft glow's Metal pass is macOS's alone, the dots draw
// everywhere.
#[cfg(feature = "aura")]
pub mod aura;
// The thinking lattice as GPUI dots (vulpine_gpui_looks::lattice), for a host without the 3D view.
#[cfg(feature = "lattice-dots")]
mod lattice_dots;
#[cfg(feature = "lattice-dots")]
pub use lattice_dots::{paint_dots, LatticeDots};
// The wave transition: one screen carried into the next by a single front (vulpine_gpui_motion::wavefront) on the
// in-frame painter's own pass, after Libraries.dev distortion-waves (MIT). Behind `wave-stage`.
#[cfg(all(feature = "wave-stage", target_os = "macos"))]
pub mod wave_stage;
// A window opening as the wave's ring and closing back into it (the wave stage's painter with one page nothing: no copy
// to wait on). Behind `wave-stage`.
#[cfg(all(feature = "wave-stage", target_os = "macos"))]
pub mod wave_reveal;
// Liquid metal on one element (vulpine_gpui_looks::metal's painter) and the rim the status pills wear.
#[cfg(target_os = "macos")]
pub mod metal;
pub mod motion_trace;
// The grouped sidebar (eyebrows, badges, the lit edge); `transition` keeps only the reduced-motion read (the page fade
// went).
pub mod nav;
#[cfg(feature = "transition")]
pub mod transition;
// Hand-overs between looks as choices (a Feistel pixel dissolve, a stepped pixelize, TV static), a cover of cells on
// vulpine-gpui-motion's stepper: 0 frames at rest, and under Reduce Motion the new look at rest at once.
#[cfg(feature = "transition")]
pub mod look_handover;
// The show bar's checks over drawn pixels (framing, motion over time, a perceptual compare); pure.
pub mod show_bar;
// The kit's 3D view host (`surface3d` until then; only the engine, vulpine-gpui-surface, owns that name).
#[cfg(all(feature = "view3d", target_os = "macos"))]
pub mod view3d;
// A labeled row table (the shadow Admin's catalog tables).
pub mod table;
// The frames a part asks for on a driven clock, and a pure call's time (the bundle's shared probe).
pub mod frame_ask;
// How loading content appears without a flash, and the skeleton's width-invariant shimmer.
pub mod reveal;
// A skeleton breathing on one shared clock, its swap to the content, and the cut path row.
pub mod cut;
pub mod skeleton;
// A per-row cache for long lists (rows rebuilt only when their input changes) and a retained sub-tree.
#[cfg(not(target_family = "wasm"))]
pub mod cached_part;
pub mod row_cache;
// Words as they happen: decode, the audio-clock typewriter, light-on-dark contrast; pure.
pub mod text_fx;
// Looks as painter modes (flat, dither, dot matrix, CRT, pixel, ASCII); numbers and colors in, no vulpine type. The
// charts drawn in them are libs/gpui/gpui-charts'.
pub mod look;
// Eleven typed pixel activity glyphs and the 3 by 3 progress mark on one shared 80 ms stepped clock.
pub mod activity;
// end: continuous (superellipse) corners, `.rounded` where the pin lacks them; every target.
pub mod continuous;
// A shape whose edge ripples like water with a voice's level (the orb Halo's rim, a chip) and a closing chip's CRT
// switch-off, on vulpine-gpui-motion's `ripple`; 0 frames once settled. Behind `wave-edge`.
#[cfg(feature = "wave-edge")]
pub mod wave_edge;
// end: vulpine-gpui-motion's shape morphs, wavy bar and write-on painted with GPUI paths (the thinking mark, a mark
// written on); 0 frames at rest. Behind `path-motion`.
#[cfg(feature = "path-motion")]
pub mod path_motion;
/// Bounded, speech-timed vector illustrations over the path-motion primitives.
#[cfg(feature = "path-motion")]
pub mod pen;
#[cfg(all(test, feature = "path-motion"))]
mod pen_tests;
// end: a layered activity wave along a bar's foot, waving on a stepped 30 Hz tick, sliding on a spring, mixed in OkLab;
// 0 frames down. Behind `wave-band`.
#[cfg(feature = "wave-band")]
pub mod wave_band;
// A voice-level meter, bars with hanging caps over a ramp backdrop, on vulpine-gpui-motion's ballistics; 0 frames at
// rest. Behind `wave-band` (the same voice-status family, the same vulpine-gpui-motion edge).
#[cfg(feature = "wave-band")]
pub mod level_bars;
#[cfg(feature = "spectrum")]
pub mod spectrum;
// Enter and exit for a dropdown's menu, a confirm card and a toast, and a 150 ms hover fade for list rows, on
// vulpine-gpui-motion's `presence`; 0 frames at rest. Always built; animates behind `presence` (instant without).
pub mod presence;
// A list row that leaves as dust (vulpine-gpui-motion's `dust`): clipped behind a front, its grains drifting right and
// fading, its space closing; 0 frames at rest. Behind `dust`.
#[cfg(feature = "dust")]
pub mod dust;
// A card whose state changes is washed by a halftone bloom in the host's palette that withdraws to a rim in the new
// state's ink (vulpine-gpui-motion's `holo`); the first state is not a change; 0 frames at rest. Behind `holo`.
#[cfg(feature = "holo")]
pub mod holo;
// A live plan card: a run's steps ticking done, the one under way sweeping its wedge, its sub-steps unfolding and
// turning to their past tense, a step that asks first marked (vulpine-gpui-motion's `plan_run`); 0 frames at rest.
// Behind `plan-run`.
#[cfg(feature = "plan-run")]
pub mod plan_run;
// A switch whose knob wears its state as a glyph of square dots that scatters and gathers as the other state's glyph
// while the knob slides and a rim light runs round it (vulpine-gpui-motion's `dot_flip`); 0 frames at rest. Behind
// `dot-switch`.
#[cfg(feature = "dot-switch")]
pub mod dot_switch;
// A state tile: a raised key whose face of dots says the state of something that works on its own (an agent, a job) in
// that state's own ink, each state's move once on the way in (vulpine-gpui-motion's `state_face`); 0 frames at rest.
// Behind `state-tile`.
#[cfg(feature = "state-tile")]
pub mod state_tile;
// A line still on its way (a card's "Reading…"): text_fx's pending shimmer on the fades' clock, one timer a step while
// the wait is young, the dim line and 0 frames once it stalls or under Reduce Motion.
pub mod live_list;
pub mod pending_line;
// end (an admin-panel component): a control row (what a press does, a severity chip, its button or why it
// is grayed) and a receipt list (what was pressed and what came of it); no vulpine type.
pub mod control;
pub mod receipts;
// The plush fox badge, the Vulpi Mark's face as vulpine_gpui_looks::relief (after bot-avatars, MIT).
pub mod relief_badge;
// end (an admin-panel component): the slot card (a replaceable part, what fills it, its state chip, a cost
// meter against its budget and the caller's candidate rows); words and tones in, no vulpine type.
pub mod slot;
// end (an admin-panel component): a QR code from a string (an in-tree encoder, std only), crisp at any
// scale on a theme-aware plate; text and colors in, no vulpine type.
pub mod qr;
// end (an admin-panel component): a text-entry control row (a typed value, a message slot, Enter submits
// and Escape cancels) beside `control`; words and tones in, no vulpine type.
pub mod entry;
// end: polish kit: one chip and LED over the theme's tones, a segmented one-of-N choice, a disclosure closed by
// default, a key/value grid and the one card with its empty, loading and stale states; words, tones and elements in, no
// vulpine type.
pub mod card;
pub mod disclosure;
pub mod kv;
// A list of hairline rows, lighter than a card or a table, and toned sentence lines.
pub mod row_list;
pub mod signal;
// The host's Lottie mark beside a card's "Reading…", moving only while the wait is young, its colours bound to the
// active palette (vulpine-gpui-surface's vector player and palette remap).
#[cfg(feature = "vector-mark")]
pub mod reading_mark;
pub mod segmented;
pub mod status;
// end: a settings group, a settings page's rows in order, every row labelled (tiles with pictures, a Labs tag and a
// dashed worn edge, swatches, a stepped level, a switch); keys, words, colors and pictures in, no vulpine type.
pub mod settings_group;
mod settings_level;
// end: a searchable one-of-N choice for a list too long to tile (a field filters by name and key, the matches a radio
// group, an empty state); the settings group's choices in, no vulpine type.
pub mod search_choice;
// end: touch-sized controls for a phone window (a bottom tab bar, a switch row, press and hold), at least 44 pt each;
// words, keys and callbacks in, no vulpine type.
pub mod touch;
// end (the polish follow-ups): a one-of-N choice with counts folded into one button, its options in a menu over the
// page; keys, labels and counts in, no vulpine type.
pub mod dropdown;
// end (the app-first install's setup widgets): a checklist (a state chip, a name, plain words, one fix button, a closed
// detail; the "9 of 12 ready" summary) and a step rail with a progress bar (bytes in words, a resumed mark, eased only
// while its value changes); words, states and callbacks in, no vulpine type.
pub mod checklist;
pub mod steps;
// end: high contrast as a mode over any token file (words 7:1 over the grounds, 4.5:1 over a fill, edges and marks 3:1,
// lines 2:1); a token file in, a token file out.
pub mod contrast;
// A window's idle display-link drawables given back after a quiet stretch.
pub mod drawable_pool;
// The code viewers' syntax colors (a small tokenizer and the theme's inks), shared by a host's file panes on the Mac
// and the phone.
pub mod syntax;
// A 2D pan and zoom that keeps the point under the cursor, and cards in rings round a hub.
pub mod theme;
pub mod viewport;
// The unit tests' headless app on vulpine-gpui-gate's gate (a dev-dependency), this copy of the kit initialized.
#[cfg(all(test, target_os = "macos"))]
mod test_gate;
#[cfg(target_os = "macos")]
pub mod wide_gamut;

pub use gpui;
pub use gpui_component;
pub use gpui_platform;

/// What the kit is built on, for a window's footer and its receipts.
pub const PINS: &str = "gpui-fast 0.1.17 + gpui-kit 0.10.0 (gpui-component, feature gpui-fast)";

/// Sets up gpui-kit (its theme in dark mode, the slate the tokens describe), the text field's edit keys in its own key
/// context ([`field::bind_keys`]) and wide color on a P3 display ([`wide_gamut::install`]). Call once, first, in
/// `application().run(..)`, before the first window opens. A macOS window app also installs the wake after a window
/// closes beside it (vulpine-gpui-mac-shell's `close` module).
pub fn init(cx: &mut gpui::App) {
    #[cfg(target_os = "macos")]
    wide_gamut::install();
    gpui_component::init(cx);
    gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
    field::bind_keys(cx);
}
