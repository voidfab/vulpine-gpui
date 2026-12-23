# vulpine-gpui-orb-styles: voice orbs as data

A registry of shader styles for a voice orb, library-shaped for the GPUI library (no vulpine types, path
dependencies only). It ports
orbkit's runtime model and ten of its fourteen MIT orbs, plus the Glyph's classic disc and the Iris.

## What a style is

An `OrbStyle` is a WGSL fragment, a param schema (`ParamDef`: key, label, range, default, and whether it is a rate)
and per-state presets (`StatePreset`), after orbkit's `OrbVariant`. Every style reads the same uniform block,
`OrbUniforms` in [`src/prelude.wgsl`](src/prelude.wgsl):

- the two signals: `input_level` (the user's speech energy) and `output_level` (the agent's);
- `time` (an ambient clock) and `anim` (a flow clock whose speed follows the output signal);
- the style's params and colors by their place in its schema, read through generated accessors (`P_speed()`,
  `C_ink()`), as orbkit generated `uniform float uP_speed;`.

A fragment defines `fn orb(fc: vec2f) -> vec4f` (`fc` is GLSL's `gl_FragCoord.xy`) and returns the premultiplied pixel.
The prelude carries orbkit's helpers (`noise`, `fbm`, `orb_uv`, `tanh3`) and two that the port needs: `gmod` (GLSL's
flooring `mod`) and `field_at` (a 128-texel noise field that any style may sample). `hash` and `sstep` (smoothstep
written as its formula, because Metal leaves reversed edges undefined) are vulpine-gpui-motion's,
`vulpine_gpui_motion::wgsl::NOISE` and `EASE`, which `OrbStyle::wgsl` puts after the prelude: the same text the kit's
life3d and lattice shaders read.

The noise hash is an integer one. orbkit's was `fract(sin(x) * 43758.5453)`, and the GPU's `sin` is not the same
function on every Mac: an M2 Max and an M4 drew different noise at every argument, so a fix measured on one
Mac did not hold on the other. NOISE's `hash`, `hash1`, `hash3` and `hash22` are PCG's permutation on u32 ops over each
coordinate snapped to 1/4096, the same bits on every GPU, the CPU and the browser. [`src/hash.rs`](src/hash.rs) is the
CPU twin; `hash_tests` pins its values, holds NOISE's text to its constants and reads the GPU's hash back against it bit
for bit. A style hashes through NOISE, never with a float hash of its own (`no_shader_carries_a_float_hash`).

## The driver

`OrbDriver` turns a state (`Idle`, `Listening`, `Thinking`, `Speaking`) and the two signals into one frame's
`Uniforms`, and says when the orb is at rest:

- **Two signals.** A live level (`Signals { input: Some(...) }`) is used as given. A missing one is the state's own
  synthesized level (orbkit's `targetVolumes`).
- **Springs.** Params, colors, the flow speed and the signals glide on vulpine-gpui-motion's analytic spring. orbkit's
  `PARAM_EASE` is a critically damped spring at ω 4.
- **Integrated rates.** A rate param is uploaded as a clock, `clock += dt × speed × motion × value`. A new rate changes
  the speed, never the phase. `a_state_change_mid_speech_has_no_phase_jump` holds this.
- **Key-by-key presets.** Resolution order: a pin (uploaded as is, for a host that drives the style itself), an
  explicit value, the caller's per-state override, the style's preset, then the schema default. `Listening` falls
  back to `Idle`'s presets, key by key.
- **At rest.** `motion` is 1 while the state moves and 0 at `Idle`, on the same spring. At 0 the clocks stop. Once the
  springs settle, `FrameOut::settled` is true and a host stops asking for frames. orbkit's idle orbs drift forever. A
  native window draws 0 frames at rest. Reduce Motion draws one still frame (orbkit's).

`render::StyleRenderer` (feature `wgpu`, at the kit's wgpu 30.0.1) draws a style into any target: one triangle, the
uniform buffer and the field. `render::picture` draws one frame offscreen and reads it back (the stills, the face
sheet and the hosts' parity tests read every picture through it).

## The face: one way to draw an orb

Every orb renders the same way, whatever its type: [`face::OrbFace`](src/face.rs) is the one entry every host steps:

- **In:** `FaceInputs`: the phase (`idle`, `listening`, `armed`, `thinking`, `speaking`), the mic switch, Reduce
  Motion, the two levels, the `[tint, deep]` pair, the look's pose scales, drawn small, and the style.
- **Out:** one frame's `Uniforms` and whether the face is at rest (`FrameOut`). `StyleRenderer` draws them.
- **The drive is the library's choice.** The classic disc runs a port of the drive of Vulpine's web orb (`Orb.tsx`)
  ([`src/face/classic.rs`](src/face/classic.rs)), every param pinned. The Iris runs a port of its web Iris's drive
  (`OrbIris.tsx`) with the native face's micro-animations ([`src/face/iris.rs`](src/face/iris.rs)), every param pinned.
  Every other style runs on the driver: armed reads as listening, the mic level feeds the input signal while the user
  speaks, the voice level the output signal while the agent speaks.
- **What a face means is shared.** Idle rests (0 frames). The mic off reads as idle, and every style fades its own
  palette toward the classic disc's warm gray by the same mix (0.88, in linear light). The look's level gain scales the
  signals a style reads as it scales the disc's level gains.
- **Pure under Reduce Motion.** Under Reduce Motion a face is a function of its inputs alone, so a window's own capture
  can be compared pixel for pixel with a headless render. The face sheet (`examples/face_sheet.rs`) draws every style in
  six faces that way, and a host's own pictures can be diffed against it.

## The Iris

The Iris is the default orb, with GPUI-level polish and glimmer. `iris` ([`src/styles/iris.wgsl`](src/styles/iris.wgsl))
is Vulpine's web Iris rebuilt as distance fields in one fragment: nine pinwheel blades over a glowing core with sixty
fibres, the aperture's lit rim, a machined bezel, the glass. Its polish is selective, one effect on one element each: a
specular sweep on the bezel ring, a fresnel rim on the limbus, a chromatic fringe at the outer rim, an inner shadow in
the pupil, fibres that catch the key light (and carry the thinking shimmer), a catchlight that drifts with the glance.
Its micro-animations (`face::iris::MOVES`) are bound to the voice state, 120 to 400 ms a segment on named easings;
nothing loops without a signal, idle rests at 0 frames, and Reduce Motion lands each at once. The face's tests hold the
timings.

**The ember.** Each look gets its own character. Unlit, the Iris would be the stillest look in a quiet room (0.19 levels
a second at blob scale), so it is lit from within: while a session is live (any phase but idle, the mic on) its core is
a banked fire ([`src/face/iris_ember.rs`](src/face/iris_ember.rs); the params `fire` and `fire_t`). The glow drifts
outward through the core in slow patches, light runs out along single fibres, and each of the nine blades catches the
patch of fire that faces it, so light walks round the aperture while the gaze, the blades and the opening hold still (an
off-center eye reads as a mistake). A voice draws the fire: the clock runs quicker and nothing brightens. The clock
wraps every 1280 units, where the fragment's looping noise has gone a whole number of loops, so the fire never coarsens
in a long session. It is the one thing on the Iris that moves without a signal, so a listening face in a quiet room is
not at rest. With nothing else moving the face asks for the ember's own step (`OrbFace::slow_step`, a twelfth of a
second), and a host draws it on a timer at that rate, not every display frame. Idle, the mic off and Reduce Motion bank
the fire, and the Iris then draws the bytes of the unlit Iris (`src/fixtures/iris_before_motion/iris.wgsl` is that
shader, and `iris_motion_tests.rs` holds the identity). The fire keeps its scale when the aperture opens (an opening
shows more of it, it never zooms), which is what keeps a change of state from popping.

**Quiet steps.** The ember's slow step is any look's: a look listed in [`src/quiet.rs`](src/quiet.rs) declares its
quiet step, and while all that moved in the face's last step is that look's quiet drift, `OrbFace::slow_step` asks the
host for one frame a step in place of every display frame. The classic disc declares one
(`face::classic::QUIET_STEP_S`): listening with nobody talking, its flow and its turn run at their pose's rates and
nothing else moves, so the window draws it on that step; its clocks keep real time across a step. A voice, a change of
state, a beckon, a delight beat, a burst or thinking's breath go back to every frame. `quiet_step_tests.rs` admits a
step only when the look on it is held no further from its every-frame picture than the Iris on its twelfth of a second
(the bar, accepted by eye) and the kit reads the motion the same; its ignored `survey_quiet_steps` prints
the ladder behind a choice. `examples/look_film.rs --paced` films a look on every frame beside its quiet step.

## The hex iris shutter

[`src/shutter.rs`](src/shutter.rs) is a wake and sleep transition any host composes over any style: `HexShutter` is the
pure timeline (wake: the blades open ring by ring from the center with a twist, the bezel lights and fades; sleep: they
close from the outside in and a dim bezel stays), `shutter.wgsl` its fragment and `render::ShutterPass` draws it over
the style's target (`render::picture_with` does both offscreen). A host draws the style, then the shutter while
`ShutterFrame::draw` says so (never wide open at rest), and calls `OrbFace::wake` when a wake starts, so the Iris's
pupil holds wide and settles after the last ring. It sits in the renderer layer beside the styles; no style knows about
it.

The layer order is ring on top, the shutter under it, the eye under that. The Iris's layout ends the shutter at the
ring's inner opening, so it never prints over the ring, and the ring casts a soft shadow onto the blades from the key
light's side. Asleep means the mic is off: a style that sleeps behind the shutter (`sleeps_behind_shutter`) shuts it
while the mic is off and wakes through it when the mic comes on. That is every style, not only the Iris: the shutter is
the host's transition, not the style's. A host's overlay orb and the face sheet ask that one rule; a host may also open
and shut it by hand. The shut blades are plain lit metal, as in the demos.

The Iris's fibres carry a reticle instead of a whole-surface pulse, a target being acquired: while the assistant
thinks three lit arcs search round them (surging and easing with a trailing smear, never holding still, like the
second hand on a watch), while you speak a ring tightens on the center at each onset of your level, and while it speaks
a ring and four ticks lock on with a snap. The thinking search has a second variant, the Reticulating splines,
redone as a target lock ([`src/face/iris_reticle.rs`](src/face/iris_reticle.rs)): a head glides round the
sixty fibres on a continuous clock, never a step, with a white-hot beam, a red bloom and a faint chromatic edge; the
fibres flare in the target-lock red (`lock`) as it passes and cool behind it, a comet tail that lengthens as the laps
tighten from 1.8 s to 1.05 s; twelve radar ticks catch it; each fibre it crosses fires a spark that runs out along it,
and four brackets slide in from behind the blades and turn into line onto the lock's ticks; and going to speak it hands
off to the lock with one flash. The Iris lab picks it (`iris_lab::Reticle`), and the three arcs stay the default.

Every state change also glides (`face/iris_flow_tests.rs` steps every transition and four kinds of interruption
at 480 Hz): a glint, a perk or a reflex in flight is never restarted from zero, a shutter turned back part way continues
from where its blades are, and no light flashes more than three times a second (WCAG 2.3.1). The Iris can follow a
host's mood tint pair (`OrbFace::tint_follows`). `examples/iris_alive.rs` draws the numbers and
clips.

## The Iris lab

[`src/iris_lab.rs`](src/iris_lab.rs) is an exploration a host opts into; it changes
nothing elsewhere, and a lab at its defaults draws the Iris as before. The fragment stacks the eye in layers at depths,
so the lab's yaw and pitch give real parallax and its dolly leans the eye in: it turns toward the speaker while
listening, nods once when a request is acknowledged, looks up while thinking, leans in on a wake. Surfaces (machined,
ceramic, carbon weave, bioluminescent, holographic film), moods (steady, calm, alert, curious, sleepy, playful, wary:
palette, pupil, speed, glimmer) and three effects (a lens flare on the glass, caustics in the core, a ring of
scan-light across the blades) are choices. `examples/iris_lab.rs` draws them all, with GPU ms per case.

## The styles

The registry has 33 styles, eight everyday and 25 in Labs.
`STYLES`, in order: `classic` (the Fold, this repository's), `iris` (the lens aperture, this repository's), `signal`, then ten of
orbkit's fourteen MIT originals: `orbital`, `plasma`, `dither`, `water`, `storm`, `cloud`, `phosphor`, `radar`,
`galaxy`, `thermal`, each by its plain name (orbkit's ids, `shdr-11` to `shdr-33`, stay aliases: `ALIASES`). The other
four, Bricks (`shdr-12`), Voxel (`shdr-24`), the LED wall (`shdr-29`) and Meadow (`shdr-30`), are retired for good:
`RETIRED` names them, and `current` reads a stored one as the Iris. Each is ported from GLSL ES 1.0 to WGSL with the
same maths. The changes are mechanical:

- file-scope globals become `var<private>`;
- `out` parameters become returned structs;
- swizzle writes are rebuilt;
- `#define`s become consts.

A test runs every whole shader through naga's WGSL front end, its validator (all flags) and its Metal writer.

**Variants** (this repository's). `inkblot` (its id was `shdr-29-ink`) is SHDR-29's LED wall with the blob field read
through a mirrored dome, so the whole wall is a symmetric inkblot, and a fox head drawn as a signed distance in the same
mirrored space, its edge ragged by noise. It has a red fox's proportions face-on, not a coyote's:
- big broad triangle ears, set wide and high;
- a compact head, narrow at the brow;
- cheek ruffs flared out sideways below the eyes;
- a short pointed snout over a jaw lobe;
- almond eyes angled up toward the ears.

The face changes only which tiles light and how bright they are:
- The head is ink: the tiles the blobs light inside it go nearly dark.
- The paper is lit: a ragged ring outside the edge, the eyes and the mouth, and, dimmer, the fox's pale fur (the
  inner ears, the white cheeks below the eyes, the chin tip).
- The blobs still flow over the ring and through the head, and below its presence tiles drop out one by one on a
  per-tile hash.

The presence is a per-state param: faint at idle, up while listening, 0 while thinking, up while speaking. The input
level sharpens it and the output level opens the jaw. The head's `still` flag, which `OrbFace` sets under Reduce Motion
for every style, draws it faint and shut. Only the lit tiles at its edge (the eyes, the mouth, the ring's inner band)
bloom, each into its own tile's frame. `examples/style_clip.rs` films it and reads its cost.

**Plain names**. Every style has a `name` a person picks it by and says, unique in any case: Classic, Iris, Signal,
Orbital (orbkit's SHDR-11), Plasma (13), Dither (14), Water (16), Storm (17), Cloud (21), Phosphor (23), Radar (27),
Inkblot (29-ink), Galaxy (32), Thermal (33) and Scope (a phosphor oscilloscope, the voice as a glowing trace on round
glass, a playhead sweeping while it speaks and an X-Y figure while it thinks; this repository's, Labs), Sand (below),
Ripple and Spectrogram (below), and the dotted looks Orbits, Ribbon, Web and Cube (below), Glass (below), Aura and Aura
mono (below) and Mercury (below). `find_named` takes a name, an id or an old orbkit id in any case. Every style but the
Glyph's everyday eight is `labs: true`: offered only with the host's Labs switch on.

**Two faces**. A picker offers the styles under two faces, `OrbFamily`: Orb, the thinking orbs (`ORB_FACE`: Swell,
Mosaic, Meridian, then Orbits, Ribbon, Web and Cube), and Shaders, every other style in the registry's order. A host
draws both as the one orb; `OrbFamily::of` says which face a style is offered under and `OrbFamily::first` the style a
press on a face puts on when the worn one is the other face's (Swell, the Iris).

**Sand** (Labs). The scenes' Chladni look (a 100k-grain compute look in `libs/gpui/gpui-scene3d-scenes`) as one
fragment: grains on a round free plate gather on the nodal lines of its standing modes (`w = sum A cos(m pi x) cos(n pi
y)`; the idea and the physics are cymatrox's, MIT, notice in [`LICENSE-cymatrox`](LICENSE-cymatrox)). The voice drives
it: the played reply's pitch picks the figure (`pitch`, a 0..1 log scale over 80 Hz to 2.4 kHz, written through
`OrbFace::set_pitch` by whoever hears the reply, the played-reply tap; eased in the face so a jumpy estimate still
glides), its level widens the band the sand sits in and lifts each grain onto a smooth orbit (it dances), each onset
tosses it, and silence tightens it back onto the lines (at level 0 the picture depends on no clock). With no pitch the
state's own figure holds. `examples/sand_strip.rs` draws the 64 px still, the figure at six pitches and a twelve-frame
strip of a speaking face from a synthetic level and pitch track (no audio); `src/sand_tests.rs` holds the three promises
on pictures.

**Ripple** and **Spectrogram** (Labs). The scenes' other two audio looks, fed by the fox's own played voice the
way Sand is. Neither fragment can remember, so the face keeps the voice's last moments ([`src/trail.rs`](src/trail.rs))
and pins them as params of packed whole numbers (a float holds an integer under 2^24 exactly): `ring0..ring3` (one ring
per syllable onset: its age, the level and the pitch it began on) for Ripple, and `col0..col31` plus `slide` (16 columns
of 16 band energies, 3 bits each, an eighth of a second a column, two seconds in all; below) for Spectrogram. *Ripple*:
each onset (the kick envelope's rise) sends a wave packet from the center of a round pond; the level at the onset sets
its amplitude, the pitch at the onset sets its wavelength (a high voice is a tight packet), silence is flat water,
thinking is one slow ring from the `drift` clock. *Spectrogram*: a band across the orb, time left to right, the newest
column at the right edge, frequency up on a log scale, in a monotone-lightness ramp. A host with no tap gets each column
painted as a voiced spectrum from the level and pitch the orb already gets; any other host gets the real thing (next
paragraph). These ledger params are the one exception, beside the
onset kick, to "no value pops" (`trail::is_ledger`). `examples/ripple_strip.rs` draws their stills and strips from a
synthetic voice (no audio); `src/ripple_tests.rs` holds the promises on pictures.

**Spectrogram's band tap**. The look draws a real spectrum of the played reply. The host reads 16 log-spaced band
energies (80 Hz to 5 kHz) from the audio as it plays and hands them to `OrbFace::set_bands(Some([f32; 16]))` each frame,
the way it hands the pitch to `set_pitch`: [`src/bands.rs`](src/bands.rs) is the estimate (one Hann-windowed 2048-sample
FFT, power summed per band, dBFS mapped over -60..-6 dB onto 0..1). A host reads it off its playback analyzer every 40
ms and hands the face 16 numbers (anything else is no tap). The face keeps the loudest of each band across a column (an
eighth of a second), quantizes it to 3 bits and pins a column as two whole-number params (the lower and the upper eight
bands). A face told no bands (a host with no tap, a mic-side voice) paints the voice's level and pitch as a voiced
spectrum instead (`bands::voiced`), so the look never goes blank. `examples/spectrogram_bands_strip.rs` draws a two-tone
signal, a sweep and a voiced reply from synthetic audio (nothing played); `src/bands_tests.rs` and the `spectrogram_*`
tests in `src/ripple_tests.rs` hold the promises on numbers and pictures.

**Signal**. The Signal look of Vulpine's web orb, this repository's own style on the
registry's face: a sphere of light cut into fine bands that slide with the voice, a cyan and magenta fringe on its rim,
and each onset of the voice tears it (a few bands thrown, the channels split). The picture is drawn by a beam:
each band is a scan line as wide and as hot as the sphere is bright there (a fat line with a white-hot heart in the
light, a hairline in the shade, a phosphor glow about it), and a voice moves the lines and never the light: listening,
in the web look's teal pair, the hum bar rolls down the bands and your level bends the raster (two waves running down
it); thinking, violet, the beam's head runs down the bands and its wake cools behind it; speaking, amber, the lines are
thrown by the voice and the three guns part with the phrase. The sphere does not swell (`swell` rests at 0). With the
mic off it is no signal: the still sphere through the web look's 4 x 4 ordered dither in its no-signal gray (#8a8a8a),
on cells of whole pixels, instead of the shared gray fade, so it draws its own sleep and is the one style that does not
sleep behind the hex shutter (`sleeps_behind_shutter`).

**The classic disc: the Fold**. Classic keeps its role (the plain, everyday disc a new user sees first), its id, its
drive and its place in the registry; the picture is new and is this repository's own. It is a plate of blue-anodized
alloy creased along the Vulpine mark's V: every crease runs from one point below the center to the rim, so the plate is
a fan of eighteen flat shards about that point and its whole shape is one number a crease (how fast the crease rises).
At rest four planes show: a brow between the two seams, a wing hinged on each seam, a chin. One lamp from the upper left
lights it and its flat light is shared out (a plane's light is its own less the plate's mean). A strip lamp lays one
hard band of sheen on every plane (a flat core with a glint down its middle between two flat shoulders of shade, equal
and opposite, so it carries no light of its own), turned toward each plane's own tilt and so broken at each seam. The
tone is drawn in five inks of the tint pair crossed by a 2 x 2 ordered dither on cells a 128th of the canvas; one small
warm pilot sits where the creases meet. Idle is the still fold. Listening, the wings re-aim as a fox's ears do: each
settles, then turns, on its own uneven beat (now and then an ear stays on its side and only adjusts), the seam it hinges
on swinging a little ahead of it; the plate rocks a little on its pin, so the bands slide and never stand still. A voice
pleats the fan, mountain and valley by turns, as deep as the level (a voice heard a little, the plate's own voice
whole). Thinking, one ridge ticks round the fan, crease to crease, and the fan's ribs sway on the wobble clock, which a
voice speeds. None of it adds light: `src/classic_fold_tests.rs` holds the flat inks, the default pair, the pleats, the
tick and the ribs' order, and `src/classic_signal_tests.rs` the quiet-room bars, the voice's light and thinking's
breath. `src/fold_polish_tests.rs` holds what keeps a quiet room watchable: a wing's tone ranges across its plane, edges
travel across the plate, no wing's light comes round on a short period, and no stretch stands still (read with the
motion kit's `box_means`, `edges`, `edge_travel`, `spread` and `repeat_peak`). The fragment reads the two clocks,
`calm`, `glow`, `voice`, `furl` and `say` (1 while it speaks, new in the drive); `dither` (0 a smooth ramp) and `pilot`
are its two knobs. The pair a host that names no colors gets is Vulpi blue (`#5fd6ff` over `#1257c2`); a host's or a
theme's pair inks it, and a pair whose deep is nearly its tint gets a deep of the tint's own. Three other looks of the
disc, the web orb's, the vellum leaves and the Fold before its light slid, are kept in
`src/fixtures/classic_signal_before_quiet/`, `src/fixtures/classic_before_fold/` and
`src/fixtures/classic_before_polish/`; `examples/look_film.rs --look classic` films the Fold beside the Fold before its
light slid.

**Stills** (feature `stills`). `still_png(id)` is each style's resting look as a 64 px PNG with straight alpha, drawn
from its own shader by `examples/style_cost.rs` on a GPU host and packed into [`stills/`](stills); a picker shows them
before a style is worn. They come from this crate's MIT shaders, so they are redistributable.

**License.** orbkit's runtime and these fourteen orbs are MIT (orbkit's CREDITS.md, "Original orbs"). The notice and the
attribution are in [`LICENSE-orbkit`](LICENSE-orbkit), and every ported file names its source. orbkit's other nineteen
orbs are ports of XorDev's shaders under a non-commercial license ("ask first"). They are not here, not even
re-derived. A test refuses any orbkit key outside the fourteen.

## The faces that are not orbs

[`src/faces.rs`](src/faces.rs) holds the Glyph's other faces as styles on the same contract, so the one face, the one
renderer and the one shutter draw them: the LED face's Scanner and Bar, the SVG face's Line and Bloom, the Cast face's
Seal, Sigil, Corona and Hyphae (eight). A face is an `OrbStyle` that is not in `STYLES`, so no orb picker, voice verb or
remembered orb style meets one; a host asks for it by its `family/variant` id (`faces::find("scanner/scanner")`). Three
things set a face apart from an orb:

- **Its stage.** An orb is clipped to the frame's circle by the prelude's `fs`. A face's shader ends with a
  generated entry point, `fs_face`, that clips it to the face's own `Stage`: round, or the whole frame with rounded
  corners (the Scanner's 24 %, the Bar's 7 %, none for Line, whose tonearm reaches the frame's corner). The mic-off
  shutter fills the same stage (`ShutterLayout::for_style`).
- **Its sleep.** `Sleep::Shutter` faces sleep behind the hex shutter as orbs do; `Sleep::Own` faces (Line, Bloom)
  declare `mute` and draw themselves asleep, as their page faces do, and the shutter never covers them.
- **`u.small`** means a coarser layout to a face (the LED faces draw fewer, larger cells), not the orbs' contrast lift.

A style, orb or face, may also declare `armed` (`face::ARMED`): 1 while the wake word has been heard and the turn is
opening, gliding like any param. A style that does not declare it draws armed as listening, as before.

The page's faces are the reference for the look, in their own units (the shaders' numbers are the page's). What the
page keeps in memory from frame to frame is worked out from the clocks: the Scanner's tail from when the head last
passed a cell, the Cast faces' voice history as a wave moving outward. Hyphae's page face grows by a remembered
random walk; here it is the same mycelium on fixed threads. The Cast faces share one half
([`src/faces/cast.wgsl`](src/faces/cast.wgsl): the cell grid, the glyph shapes of the page's font as 8 x 8 bitmaps,
the brightness ramp, the bezel's rim), joined to each engine's own rule.

`src/faces_tests.rs` holds the faces' own contract (valid WGSL with both entry points, the ids, the schema, the
stage's clip on the GPU, rest at idle, one picture under Reduce Motion); the shared rows of `alive_tests` and
`wiring_tests` walk the faces too. `--example style_cost -- --faces` draws them.

## Alive: a look per state and a motion of its own

The orbs must feel alive, not like copied shaders. Every style on the driver (everything but the
classic disc and the Iris, which run drives of their own) carries:

- **A look per state.** A `Listening` preset and two state weights, `listen` and `talk`, that are 1 in their own
  state and glide on the driver's spring. Listening before the user says a word does not draw as idle. A style may
  add a `think` weight (Radar's beam, Inkblot's loading wipe).
- **The voice's onsets.** `vulpine_gpui_motion::onsets::level`
  ([`../gpui-motion/src/onsets/level.rs`](../gpui-motion/src/onsets/level.rs)): the face reads the voice it
  follows (the mic while the user speaks, the voice while the agent does) against a slow follower of itself, and pins
  the envelope into a style's `kick` param. The wake word heard is an onset too. It fires at most three times a second
  (WCAG 2.3.1), it is 0 under Reduce Motion, and the face is at rest only once it is.
- **One motion of its own**, driven by the user's level while it listens and its own while it speaks. Each is one named
  effect on one element: Orbital's quantum-jump shell, Plasma's fingertip on the glass, Dither's sonar ring, Water's
  drop, Storm's eye and voice-struck lightning, Cloud's lamp inside, Phosphor's terminal lines, Radar's scope beam and
  ping, Inkblot's glint, Galaxy's density wave and Thermal's body heat. Where a motion travels, it goes out from the
  center while the orb speaks and comes in from the rim while it listens.
- **The mic off for colors a style makes itself.** A style whose colors live in its WGSL (Orbital's rainbow,
  Storm's iridescence, Thermal's inks) declares a `mute` param (`face::MUTE`), which the face glides to 1 with the
  mic off.
- **No stepped clocks.** A `floor` of a clock re-rolls a picture in steps, and stutters as the motion eases to rest.
  The grain of Storm and Thermal is crossfaded between frames, and Radar's dots fade between rolls on an integrated
  twinkle rate.

`src/wiring_tests.rs` holds the wiring table, the stepped-clock lint, the onsets' wiring and the no-pop rule through
every state change. `src/alive_tests.rs` draws every style on the GPU and holds four things: the four states read apart
at silence on one clock, the level moves the picture, the mic off grays every style, and nothing flashes more than three
times a second.

## Alive in a quiet room

A look whose motion waits for a voice is a still picture while the orb listens and nobody talks, the state an
assistant's orb shows most. While the face listens it hands the driver no output level, so the flow clock runs at 0.559
of a style's rates (and at a tenth in a pause while the agent speaks;
`driver::tests::quiet_listening_runs_the_flow_clock_at_0_56_and_a_speaking_pause_at_a_tenth` holds it for every driver
style, no GPU). A look is still there when its motion is drawn from the voice (Ripple's rings, Sand's dance,
Spectrogram's columns) or its listening rates are small (Galaxy, Signal).

- **The kit.** [`src/motion_kit.rs`](src/motion_kit.rs) (test-only, factored from the Mercury tests) reads pictures as
  drawn: a blob-scale lattice at any side, correlation, blob change, together-ness (1 a pulse, 0 light moving about),
  the best turn (a pinwheel is given back by one), pixels moved, the mean light's steps and its deepest periodic part (a
  breath). A look's motion claim is a few lines on it.
- **The audit and its gate.** [`src/quiet_motion_tests.rs`](src/quiet_motion_tests.rs) draws every registered look on
  the GPU at 128 px from idle into 20 s of quiet listening and prints the table, worst first, the pinwheel check (the
  best turn 3 s apart) included. A look moves at least 3 levels a second at blob scale, over the 20 s and its first 2 s;
  only the looks named in `FINE` (Orbits, Web, Aura mono, Weather: dots, hairlines, flakes finer than the blob scale),
  each with its reason, may pass on 15 % of their pixels a second instead. Idle holds one frame; Reduce Motion is a
  still. The classic disc and the Iris (ports of the web Glyph's own drives) and Mercury (the rework) are read and not
  held.
- **The livened looks**, each weighted by the listening state so idle, the other states and Reduce Motion draw what
  they drew: Ripple keeps three slow rings a third of a cycle apart (each fades as sin² and thins as it spreads, so
  the pond's light stays near level); Sand's standing wave drifts across the plate on a closed path and its grains
  shiver; Spectrogram shows a faint room hiss in soft patches drifting through its band on the ambient clock; Galaxy
  turns and churns at listening rates of its own; Signal's bands carry a soft swell of light rolling down the sphere
  (on the ambient clock, so its slide and its tear keep their pace) and a deeper slow wave. Each moves at blob scale
  on its own, and a test holds each under a together-ness of a third, a breath of 5 % and a step of the mean light of
  1.5 % a tenth of a second. `src/livened_identity_tests.rs` proves the rest: at idle, thinking, speaking, the mic off
  and under Reduce Motion each draws its base bytes (the base shaders are copies in `src/fixtures/livened_before/`), and
  while it listens it does not.
- `--example quiet_room -- --styles ID,ID --out DIR` films looks side by side in a quiet room for the capture kit.

## The beckon: Fox raises a hand

[`src/beckon.rs`](src/beckon.rs): a host that has something for the person bumps `FaceInputs::beckon` (a count) and the
face, resting at idle with the mic on, wakes into its attentive pose (the classic disc's `Armed` pose; a registry style
reads it as listening) and nods twice (two pulses of the input level, so a style that declares `kick` strikes on each),
then settles on its own in under two seconds. Nothing flashes past three a second. Under Reduce Motion the pose is held
still for 1.8 seconds with no pulse. The mic off (asleep) and every other phase drop the ask. The library knows nothing
of why a host asks. The classic disc and the Iris answer it clearly; a registry style shows only its listening look, so
on some of them (the dither, the voxel earth) the cue is faint, and under Reduce Motion fainter still. `cargo run
--release --features wgpu --example beckon_strip -- --out DIR --style classic,dither` draws the sheet (rest, the cue at
seven moments, settled; with motion, under Reduce Motion, and the listening face beside it).

## The delight beat: the fox chuckles back

[`src/delight.rs`](src/delight.rs): a host whose person just laughed bumps `FaceInputs::delight` (a count) and the face,
at idle or listening with the mic on, is drawn speaking with three quick bounces of the voice level that fall away (a
little "ha-ha-ha", 0.36 s apart, so nothing flashes past three a second) while its tint pair leans toward a warm fox
orange, then settles on its own in about 1.2 seconds. Under Reduce Motion the warm attentive pose is held still for 1.6
seconds. The mic off, thinking and speaking drop the ask; a beckon asked at the same moment wins. The classic disc shows
the warmth and the bounces; a registry style wears its own palette and shows the bounces as its speaking look. The
library knows nothing of why a host asks (Vulpine asks when its gateway hears laughter).
`cargo run --release --features wgpu --example delight_strip -- --out DIR --style classic,iris,dither` draws the sheet.

### Burst accents: rings and petals

[`src/burst.rs`](src/burst.rs) and [`src/burst.wgsl`](src/burst.wgsl): the delight beat also throws a ring from the
face's middle on each of its three bounces (`BurstKind::Triple`, 0.36 s apart, so nothing flashes past three a second),
a ring of six petals trailing inside each, in the beat's warm orange. A host with a verb landed fires one ring with
`OrbFace::burst(BurstKind::Pop, now)`. The timing is closed-form keyframes (an ease-out radius, a thinning band, a fade:
`Burst::ends_at` is the last part's end), the shapes one signed-distance pass over the face's bounds
(`render::BurstPass`, blended over the face after the ring light; `OrbFace::burst_block` is the frame's block, `None` at
rest). The face is not at rest while a burst plays and draws none after it. Reduce Motion draws no burst. The effect is
hand-derived in the manner of [tslfx](https://github.com/verekia/tslfx)'s keyframed SDF accents (MIT; three.js TSL node
graphs, so no source is carried).

**The dotted looks** (Labs). Four of thinking-orbs' figures as registry looks, each over a disc of tinted glass:
**Orbits** (working: particles on tilted dotted orbits), **Ribbon** (composing: an undulating sash of dotted strands on
a faint sphere), **Web** (connecting: a constellation that wires itself, packets running its edges) and **Cube** (the
building state of the megafork, voidfab/orbs, a fork of thinking-orbs that gathers several orb projects; from its Solid
port: a dotted wireframe cube tumbling on two axes). The figures are the ones `thinking` draws on the CPU, at the 128 px
tuning (Cube's 64 px), run per pixel by one shared painter (`src/styles/dotted.wgsl`: thinking's skip, radius floor and
sub-pixel floor, the nearest four dots a pixel composited far to near, the ink mirrored on dark glass and riding the
look's far and near colors). `src/dotted_tests.rs` holds them to the CPU: the shaders' numbers are the engine's tunings,
Orbits' baked orbit table is upstream's sin hash on doubles, and the bare dots on the GPU are the CPU's frame (ink
within 3 %, alpha and gray within 0.06 a marked pixel; a quarter second later reads far apart). Web seeds its drift and
packets with the crate's integer hash (the GPU's sin differs between Macs), its CPU twin a seed of `thinking::web`, and
fades each packet at the ends of its run. The voice swells each figure and lights its glass, each onset flares the dots,
thinking runs the figure at its state's own speed, and the four states wear the family's colors (Signal's): gray at
rest, teal, violet, amber.

## Thinking orbs

`thinking` is thinking-orbs (Jakub Antalik, MIT) as the megafork voidfab/orbs carries it: dotted thought orbs for the
orb while the model works, ported from TypeScript, not re-derived (notices: `LICENSE-thinking-orbs`). Eighteen ported
states (and one of ours, below): the official nine (working, searching, solving, listening, connecting, weaving,
composing, breathing, shaping) and nine fork extras (focusing, pondering, recalling, idle, waiting, presence, cognition,
speaking, and building's tumbling cube from the megafork's Solid port).

- **The shape is upstream's.** A pure engine writes one frame of geometry (depth-shaded dots and stroked edges, far to
  near) into a `Linework` the caller reuses; `paint` draws it through a `Painter`: a GPUI host's `paint_quad` and
  `paint_path` inside one `paint_layer` (the module docs show one), or `raster::Canvas` on the CPU. No GPU here.
- **Frame for frame.** The official nine at 20 and 64 px match upstream's golden vectors (`src/thinking/golden.txt`
  summarizes `spec/orbs-golden.json`: 72 frames and 18 presets, held by `frames_match_the_golden_vectors` and
  `presets_match_the_golden_spec`). Other sizes log-lerp between the 20, 64 and 128 px anchors (12 to 256 px).
- **Sub-pixel safe.** No dot is drawn under half a device pixel: a smaller one is drawn at the floor with its alpha cut
  by the area it gained, so the ink stays and the shimmer goes (`no_dot_under_half_a_pixel_at_20_px`,
  `the_floor_keeps_the_ink`).
- **0 frames at rest.** `ThinkingOrb` asks for frames (30 a second) only while it shows a state; showing nothing it
  draws and asks for nothing, and under Reduce Motion it draws upstream's still (`t = 0.6`) once
  (`zero_frames_at_rest`). A running orb allocates nothing after its first pass (`a_running_frame_reuses_its_buffers`).
- **The still sheet.** `cargo run --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example thinking_sheet --
  <dir>` draws every state at 20, 32 and 64 px, dark and light, 1x and 2x, and each state's motion over eight clocks.

### Ours

A layer over the ported engine that leaves its geometry alone (`ThinkingOrb::new` is still the classic, frame for
frame). `ThinkingOrb::styled(size, look)` is the orb made ours:

- **The dot matrix** (`Stipple::Matrix`, what ships). The engine's loose dots are not drawn: each deposits its ink into
  the cells of a fixed diamond lattice (whole device pixels wide, a cell on the center), and the lattice is drawn. A
  cell's dot only grows, shrinks and fades in place, with a phosphor's rise and afterglow, so no dot ever crosses a
  pixel center: nothing shimmers at 20 px or at 256, at 1x or 2x (`the_dot_matrix_never_moves_a_dot`). The unlit
  cells are a faint panel; the exposure follows the state and eases, so a sparse state is lit as well as a dense one
  (`the_exposure_lights_a_sparse_state_as_well_as_a_dense_one`). `Stipple::Loose` keeps the dots loose, with everything
  below; `lattice(size, scale)` lists the cells.
- **A palette** (`DepthColors`: far, body, near and one hot accent, mixed in OkLab). Every painter marks its state's
  live part with `Dot::heat` (the particles, the scan, the band in hand, a packet); only heat takes the accent. A color
  may run past 0..1 (a Display P3 accent in extended sRGB) and is not clipped here. `paint_marks` draws
  `ThinkingOrb::marks()` through an `InkPainter` (a GPUI host's `paint_quad`, or `raster::Canvas`).
- **The turn** (`Signals { level, tool }`). The voice swells the dots and runs a ripple out from the center, rising
  fast and falling slowly; a tool call launches a spark that holds an orbit just off the sphere and falls back in
  when the call lands, and a ring of the accent leaves the core and runs out to the rim (a band: the orb never turns
  hot whole); the clock breathes on two tempi that never line up, so no loop is even.
- **Hand-offs.** A new state is wagged in over the last (the tail, rooted under the orb, sweeps across; the other way
  each time) in `HAND_OFF_SECONDS`; the first state blooms from the center; the last folds back into it inside
  `FOLD_SECONDS`, and then the orb asks for nothing (`styled_orbs_fold_away_then_ask_nothing`). Reduce Motion is one
  still a state, with no wag and no fold.
- **The chase** (`ThinkingState::Chasing`, the nineteenth state and the one that is ours): a fox after its own tail,
  a hot nose and the pale tip of its brush around a faint little world, the gap between them opening and closing.
- **Plain names** (`ThinkingState::plain`: Chase, Orbits, Globe, Stars, Braid, Puzzle, ...; one short word, so it
  fits under a picker's tile) and the nine
  a picker offers (`ThinkingState::PICKS`: the look-alikes merged, the legs' own states left to their legs).
- **See it.** `cargo run --release --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example thinking_turn -- sheet
  <dir>` draws every look at 20, 32, 64 and 128 px, dark and light, 1x and 2x; `... -- reel matrix <dir>` writes a
  scripted turn's frames.

## Hypercube

`hypercube` is a Labs look: the megafork's presence hypercube (voidfab/orbs, `presence/src/hypercube`, MIT; the n-cube,
Gray cycle and plane rotations are gianlucamazza/hypercube's, MIT; notices `LICENSE-hypercube`) re-derived as one WGSL
fragment. Every pixel builds the 4-cube's sixteen vertices, turns them in three planes (xw at the `spin` clock, yz at
0.73 of it, xz at 0.31), projects 4D to 3D to 2D, and lights the 32 edges by depth (near is bright and thick) and by
w (cool at the back, warm at the front), with a comet that glides along the Gray cycle behind an eight-edge tail.
`spin` and `comet` are rates (the driver integrates them, so a state change never jumps the pose), the flow speed
follows the reply's level, and the mic twists the pose by an angle (a shader cannot integrate a level). Listening
twists and lights it with the mic, thinking runs the comet fastest, speaking swells it with the reply and beats it on
each syllable (`kick`); at rest (Idle, Reduce Motion) every clock stops on a tilted pose and nothing is drawn again.
`cargo test --features wgpu --lib hypercube` reads its pictures; `examples/style_clip.rs --style hypercube` films it.

## Glass

`glass` is a Labs look: a scrying glass, a ball of clear, thick glass in a dark room with light caught inside it. The
glass is a port of the vGPU glass-sculpture example's `trace_glass` and its dispersion loop as Hyalos carries it (MIT,
Copyright (c) 2025 Vercel, Inc.; concept and visual design by Kazuyuki Chinda; notices `LICENSE-glass`): up to three
bounces inside split by Schlick's Fresnel, Beer-Lambert absorption tinted by the `glass` color, and dispersion (red,
green and blue traced at three indices of refraction; at 0, one path). The sculpture is a rigid ball met by its own
formula (no march), the floor is gone, and the studio it bends holds still.

The light inside is this repository's own. Four unseen shells are always on their way between the wall and the center,
each fading in as it leaves and out before it arrives; on each lies a caustic net, the brightness a folded sheet of
light takes (`1 / |det(I - H)|` for the curvature `H` of five slow waves in the shell's own plane, `gl_fold`), and the
bent view ray meets each shell's far side, so the nets are seen as the ball's lens shows them: magnified at the middle,
split into color toward the rim. Listening, the shells fall inward (`fall`); thinking, the fall all but holds and
alternate shells turn against each other (`twist`); speaking, they rise to the wall at the voice's pace (`rise`). A
voice folds the light tighter (`fold`, `fine`) and never brighter; the ball never changes size.
`src/glass_motion_tests.rs` holds that on the kit (no step, no pulse, no breath, no pinwheel, something to see in the
first two seconds, a still at rest and under Reduce Motion); `examples/look_film.rs --look glass` films it beside the
plainer glass kept in `src/fixtures/glass_before_mercury/glass.wgsl`.

## Aura and Aura mono

`aura` and `aura-mono` are Labs looks ported from Libraries.dev's voice-ring 0.2.0 (MIT, Copyright (c) 2026 Jakub
Antalik; notices `LICENSE-voice-ring`), its two aura types. **Aura**: six rings lean a few degrees off the view axis,
each on its own heading, bundled into one glassy ribbon; one skin field (`vulpine_gpui_motion::skin`, the sphere mean
taken out in closed form) bends them together, and the rings' shared mean and first harmonic (a shift, not a bend) are
measured on twelve points a ring and taken out, so a bulge bends the ribbon and never moves or grows it. Upstream
strokes 6 rings of 140 segments eleven times on a 2D canvas; here a tilted circle seen face on is an ellipse about the
center, so each pixel reads every ring's radius along its own ray and lights itself from its distances: four halo bands
and three bloom bands softened by a blur, a teal fringe outside and a deep blue one inside, the core and a white hot
spot low on the left, added as light is and colored by one conic spectrum whose eight stops are the style's colors
(eased round the ring on a Hermite curve in OKLab, upstream's `smoothSpectrum`). Listening turns the spectrum cooler and
the user's level bends, swells and brightens the ribbon; thinking is upstream's processing (drawn in, brighter, a wider
halo, the spectrum spun and the hot spot swept, cross-faded by the thinking weight so it comes home upright); speaking a
touch warmer, the agent's level driving the light and the voice clock. It grays itself with the mic off (`mute`). **Aura
mono**: the rings as two loops of lit gray tube that a voice opens into a turning globe and warps (a saddle, an oval, a
three-lobed wobble); each pixel finds its point on each loop along its ray (the plane's ellipse, then three Newton
steps), the farther loop first, the nearer cutting a clear gap round itself. The states color the tube the way
upstream's emotion does (the state's color fullest at the bottom, fading into the gray at the top). Upstream's `orbit`
and `sash` are already here as Orbits and Ribbon; its `signal` (a tumbling great-circle wireframe) is not this crate's
Signal (a banded lit sphere). Left out: upstream's lean toward the voice's side and its edge lens (no pan in the uniform
block) and the emotion colors (no mood input). `src/aura_tests.rs` holds both looks.

Aura also takes upstream's split of the voice and its hover bend. While a voice is heard the swell and the skin's broad
lobes ride the face's slow envelopes (`voice_soft`, `voice_soft_lo`, `voice_soft_mid`: voice.ts's 0.35 s up, 0.9 s down)
and the light half the fast level and half the slow one, so the shape breathes with phrases and the light follows
syllables; with no voice heard every term is the original's, bit for bit. While the face waits or thinks it bends toward
the pointer like a membrane, its far side put: a host hands the face the pointer (`OrbFace::set_pointer`, the stage's
units), [`src/hover.rs`](src/hover.rs) eases the bend in near the rim (upstream's VoiceOrb.tsx: 0.14 s, the pointer
followed at 0.05 s, none under Reduce Motion, exact 0 at rest) and pins `pointer_x`, `pointer_y` and `pointer_amount`,
and the shader reads each pixel's rings where `vulpine_gpui_motion::pointer::membrane`'s warp brought them from (its
inverse: two fixed-point steps, then four Newton steps; the bend's slider ends at 0.9). Under Reduce Motion the split is
off, so Aura's still is the original's. The Glyph's Look page bends its hero under the pointer. An M3 once drew a white
disc inside the rings at idle and thinking: Opal's box asked Metal's fast tanh for more than about 44, which is a NaN on
Apple GPUs (the M3 and the M2 Max alike), and the composite's `min` and `clamp` made the NaN a full white pixel; the
clamp of `opal_box` to +-30 is the fix, and `src/aura_gpu_tests.rs` holds every knob's ends to a center no brighter than
the ring.

The Mercury treatment made Aura a curtain of light bent into a hoop. The six rings are the folds of one pleated veil:
ring k and ring k + 1 are sheet k's two edges, and a pixel between them sees the sheet as bright as the path through it
(its own length along the ray over the length it shows), so it thins to a veil face on and piles into a line edge on.
The veil is combed with slanted rays in three sizes (5, 31 and 89 cells round the hoop, on the prelude's integer hash)
that stream along it, each sheet its own way and pace: on the ambient clock while it listens, faster on the voice's
clock while it speaks, and all one way with the spectrum while it thinks. A sheet stretched wide thins, and the near
half of each ring is lit a quarter more than the far (light, not hue: it is part of the veil and goes with it at Veil
0). The veil takes the spectrum's color at its pixel like every other band, so Opal is untouched. The voice bends the
hoop, speeds its rays and sharpens them about their own mean (more contrast, the same light); it does not swell it or
brighten it. Three knobs give upstream's look back: `veil` (Veil, 0.15; 0 draws none of it), `zoom` (Swell, 0;
upstream's is 0.17) and `lift` (Voice glow, 0; upstream's 1). With all three at upstream's values Aura draws upstream's
shader byte for byte in every state, the hover bend and a changing phrase included (`src/aura_base_fixture.rs` is that
text). `src/aura_veil_tests.rs` holds it on the GPU by the Mercury method, on the ribbon's own pixels (the annulus 0.40
to 0.94 of the half side; for shape, 36 sectors of 3 bands with each band's mean taken off), every bar taken from the
shader's own two ends (a frozen picture, and pictures 20 s and more apart). Live and quiet for 40 s (128 px, an M2 Max):
the ribbon's light changes 15.4 % between its first and third second where unrelated pictures differ by 11.7 %; three
seconds apart what varies along the ribbon correlates -0.12 (ceiling 0.68) and 0.48 under the best turn (ceiling 0.82:
no pinwheel); the light's mean radius holds within 0.96 %; after the first second the ribbon's light steps at most 1.47
% in a tenth of a second (the bar is what two unrelated pictures' lights differ by, 2.60 %), wanders 9.0 % over 20 s
(bar 15 %), and its deepest periodic part between 0.1 and 1 Hz is 2.08 % (bar 5 %; a 10 % breath put on the series reads
8.96 %). With the bend held off, the loudest phrase leaves the hoop at 87 px of 256 and changes its light by 0.5 % (on
upstream's knobs: 87 to 102 px and +63 %). Over a spoken reply the part of the ribbon's light that follows the voice
swings 2.3 % (bar 5 %; upstream's knobs 13.0 %); the whole swings 7.3 % (upstream's 16.5 %), the rest being the ribbon's
own wander as its pleats slide, which does not follow the voice. Under Reduce Motion every state is one still frame.
`examples/style_clip.rs` films a before and after from one build (`--set veil=0 --set lift=1 --set zoom=0.17` is
upstream's Aura, `--then` starts the next reel). Not ported: nothing; the veil is this repository's own.

## Opal: the Aura's spectrum and light as a palette

Opal offers the Aura's colors as a palette. [`src/opal.rs`](src/opal.rs) and
[`src/opal.wgsl`](src/opal.wgsl) hold the Aura's spectrum and light painter on their own, with no orb in them, for any
look or layer (the glow and the border beam offer it as a palette). The WGSL half is assembled before a caller's own
text (`opal::WGSL`): `opal_ramp(kind, accent)`, `opal_spectrum(ramp, at, hue_deg, chroma, wide)`,
`opal_glow(dist, size, line, soft, halo, bloom, lit)`, `opal_line(dist, half_width, px)`, `opal_hot(r)` and
`opal_light(color, glow, core, outer, inner, spot)` (premultiplied, added as light is). The CPU half is `opal::Ramp`
(`today`, `warm`, `crown`, `Ramp::DEFAULT`), `opal::spectrum` and `opal::glow`, the same curves; `opal_tests` holds the
GPU's spectrum to the CPU's within two levels. The vulpine orange (display-p3 (1, 0.4, 0.06), #ff5a00 on an 8-bit
surface) is `opal::accent(wide)`: `OrbFace::set_wide_gamut` pins its Display P3 twin and `wide` for a style that
declares them, and the Glyph's orb scene calls it with its surface's format (half floats: extended sRGB), so a P3 window
shows the real orange. Three ramps: today's (upstream's gold crown), warm (the orange beside the coral, the gold crown
kept: the default Aura wears) and crown (the orange in the gold's place); `ramp` picks one.

## Mercury

`mercury` is a Labs look and the metal family's orb, Glass's sibling: a ball of heavy liquid mercury inside a glass
shell, this repository's own. It was built up by eye on this crate's own renders. The method is in the header of
`src/styles/mercury.wgsl`: five soft mounds on slow closed paths are summed and stood up through a threshold, so the
liquid stands as domed masses that join by a neck and part again (a bead pinches off and is taken back); a slow
area-keeping stir shears them, a long swell crosses them, and the surface mirrors a made-up studio (bright in front,
dark behind, a soft box, a tall strip, a low strip), which is what makes it read as metal.

It moves while the orb is live with nobody talking: the mix runs on the ambient clock, and the flow clock (a tenth of
its rate in silence) only adds the state's and the voice's extra. Listening is teal, thinking violet and half as fast
again, speaking amber with the mix following the voice; a voice also raises a fine chop on the surface and each onset
stirs one place a little more. The ball never changes size and the voice never lifts its light: nothing pulses. At rest
(Idle) and under Reduce Motion both clocks stop and it holds one frame. `src/mercury_motion_tests.rs` holds this on the
GPU, with the light measured on the liquid alone: the size; the mean light not swinging as a whole (its step, its
together-ness, and no periodic part between 0.1 and 1 Hz as deep as half of a 10 % breath, with a control that shows the
measure sees such a breath); reshaping at blob scale from the first two seconds, judged against the shader's own frozen
and unrelated pictures; no turn of the old picture giving the new one; and the two stills. 0.09 ms a frame at 128 and at
256 px on an M4 (`examples/style_cost.rs`).

## The breathing four: Orbital, Plasma, Cloud, Inkblot

As orbkit drew them, four looks breathe (their whole light swinging every few seconds while the orb listens and nobody
talks): Orbital 21 %, Cloud 20 %, Plasma 11 %, Inkblot 9 %; each also grows brighter or bigger with a voice. Each keeps
its own idea, written down first as one line, and gets the Mercury method: one physical idea, a light of its own, the
voice changing speed, shape and detail and never the light or the size, something to see in the first two seconds of
quiet listening. The breathing versions are kept whole (shader, schema, presets) in
`src/fixtures/breathing_four_before_quiet/`; `--example look_film -- --look orbital,plasma,cloud,inkblot` films each
beside it (`--levels` replays a recorded reply's levels, `--cost` times each beside its base on one host in one run).

- **Orbital** (`orbital`; orbkit's, MIT): *a dark steel ball wearing an electron's orbital as a film of pearl.* orbkit's
  single lobe turned out of sight and the ball went dark. The film is a normalized superposition of even spherical
  harmonics (l = 2 at rest and listening, l = 4 thinking and speaking), so what turns out of sight turns into sight
  opposite, and a film seen at a slant is deeper along the line of sight, so the light on screen stays the film's own.
  The nodes show dark steel under one hard lamp, the film stands a little proud of it, the hue runs with the wave's
  phase at a level brightness and the full rainbow sits only at the film's edges. Your voice tips the orbital toward
  you, its own voice splits the lobes finer, a thinking orbital is a current of two crests running round the ball.
  Rotation speed is an integrated rate (a rate that glides between states must never multiply a clock). The Chrome
  finish still sits over it at 0.
- **Plasma** (`plasma`; orbkit's, MIT; Labs): *a globe packed with crawling lightning round a hot nucleus.*
  orbkit moved its two fields by adding to their phases, which slides each field's lattice through the shell of
  directions: the count of filaments, and the globe's light, rose and fell with every phase (its breath, and a quiver
  of several per cent ten times a second). Here each field is turned about its own axis and the writhe is a twist of
  each shell, both of which keep the shell, so filaments drift, meet and part and their number holds. A slow field
  gathers the discharge into a few white-hot trunks among fine hairs; a filament has one thickness; a patch where
  two are born or join, or where a curve only grazes the shell, is faded instead of flashing; the ball has a glass
  shell (a rim, a glint, a dark body) and keeps its size. Each state is a gas and a behavior: pink and violet-blue
  at rest, calm blue-white arcs leaning to a fingertip while it listens, violet spokes turning together while it
  thinks, rose arcs the voice whips while it speaks.
- **Cloud** (`cloud`; orbkit's, MIT): *light diffusing through a soft cloud.* orbkit's light orbited the cloud (its
  breath), its folds all swung on one phase, and three of its four states washed out to a flat ball. Here the light
  hangs still behind the cloud, a lamp burns a billow's depth inside its near face and the billows in front cut into it,
  a cool fill shows the face that looks at you, and the whole field rolls about a leaning axis (a turn keeps the ball,
  so the cloud's mass holds) with several billows across it. The voice folds a finer billow in and draws the billows'
  edges crisp; each onset is a puff of the same.
- **Inkblot** (`inkblot`; this repository's): *the LED wall folded into a Rorschach blot, a fox surfacing in it.* The
  blot is a few broad masses (three octaves of the blob field) with an edge that wicks tile by tile through three LED
  brightnesses, stirred by four area-keeping eddies (Mercury's twists, each ending short of the fold and the rim) in
  place of rolling round the ball, so no ink is added or lost; the voice does not pump coverage or gain (your level
  draws the edge crisp, its own opens the jaw and makes the edge run).

All four ride the ambient clock, so they move with nobody talking; a state's own rates add on the flow clock.
`src/breathing_four_tests.rs` holds each on the GPU at 128 px with the kit: live and quiet for 40 s there is something
to see in the first 2 s, the mean light has no periodic part between 0.1 and 1 Hz over 5 % (a 10 % breath put on the
same series is read as one), it never steps over 1.5 % in a tenth of a second, the picture changes by moving light about
(together-ness under a third), and against the shader's own two ends (a frozen picture, pictures 20 s to 30 s apart) it
has gone half of the way in 3 s, as drawn and under the best turn; a loud voice against a quiet one on the same clocks
moves the light by at most +5 % and the body's area by at most 2 %; idle and Reduce Motion hold one frame.
`--example look_sweep` draws a look in four states for each of several knob sets, or with `--measure` prints each set's
step, breath and together-ness over 40 s of quiet listening (the loop these four were tuned on).

## Optical frames

`wrap::OpticsSettings` separates the frame, theme tint and small-orb resolution policy. Bare with
both flags off needs no extra pass. For a framed orb, render into `wrap::OpticsPass::target` at
`OpticsSettings::resolution`, then `composite` at the output size **before** painting any shutter.
Only Dots and Scanlines move. Feed `wrap::OpticsClock` the host's visibility on each draw; it borrows
the turn clock and schedules no frames. For theme colors, supply the pair on `FaceInputs`,
call `OrbFace::set_theme_tint` and pass the same colors to the compositor. Restore the
default settings on mute.

`style_cost --timestamp --frames 1 --batches 61 --size 128` requests GPU timestamps for
one isolated pass per submission at 128 and 256 pixels. It fails instead of substituting
wall time on an unsupported GPU.

## Liquid and Wave Silk

`liquid` (Labs) fogs on the incoming voice, rolls two countercurrents while thinking and pulls
the outgoing voice into focus. The frost attenuates five noise octaves and integrates the missing
variance at the ridges, not a second copy of the image. Apply a `LIQUID_FINISHES` entry to the
driver's overrides to choose a current and its idle and thinking colors. `style_cost --liquid-sheet`
shows them in order: Prism, Voice wave, Aurora, Plasma, Chrome, Opal, Spectrum, Frost, Blue drop,
Violet ember, Refraction and Pewter.

`wave-silk` (Labs) mirrors a seeded bank of curves around a fine center line. The input and output
envelopes drive the curves. A silent thinking face ties a knot across the line instead. The wave
bank sleeps at rest; Reduce Motion shows a still. Neither look opens a microphone.

## Petal Halo

`petal-halo` (Labs) opens seven folds of light with the voice. At rest it holds a blue ring. Listening
turns it teal, thinking winds the threads around each other in violet and speaking opens them in amber.
The native renderer writes the face and its wake with one triangle. Only the wake feeds back, via two
alternating half-float textures. Repainting at the same clock does not age it. Idle and Reduce Motion
drop both textures and use the single-output shader. Adapted from Vanta Halo (MIT; see `LICENSE-vanta`).

## Swell, Mosaic and Meridian

`swell`, `mosaic` and `meridian` are Labs looks ported from the same voice-ring (MIT, Copyright (c) 2026 Jakub Antalik;
notices `LICENSE-voice-ring`), its three remaining types (`swell.ts`, `pixel.ts` and `signal.ts`). Each draws upstream's
frame per pixel over the shared [`src/styles/voice_ring.wgsl`](src/styles/voice_ring.wgsl) (fibDir, makeProj, vnoise3 on
the prelude's integer hash, the count and mark scaling, the glass, the ink and Opal), with upstream's own proportions
magnified to the look's `radius` and its CSS px read at 2x. **Swell**: about nine hundred dots on a Fibonacci sphere,
sized by depth and by two octaves of drifting cloud; the voice swells and bulges it (the lows broad lobes, the mids and
highs a finer ripple, the mean taken out in closed form) and a bulging dot grows. Each pixel finds the sphere under it,
front and back, and the lattice cell around each by the inverse spherical Fibonacci mapping (Keinert et al. 2015,
re-derived for upstream's lattice), asks the sixteen lattice points about it and composites the four nearest the viewer
far to near. **Mosaic** (upstream's `pixel`; the Glyph's Look picker already has a Pixel): a sphere sampled on a fixed
grid of square halftone pixels, the lit side big and dense, the limb fading, a texture turning under the grid; the voice
bulges the outline and lights the ball in rings from the center out from the face's spectrum. Each pixel asks only its
own cell. **Meridian** (upstream's `signal`; this crate's Signal is a banded lit sphere): eight great circles tumbling
about the sphere and two rim rings, the far side of each line falling away, bent together by Aura's skin field
([`src/skin.wgsl`](src/skin.wgsl)) on the slow envelopes. A great circle seen orthographically is an ellipse whose major
axis lies in the screen's plane, so its two halves are its near and far arcs; each pixel finds its nearest point on each
arc (Gauss-Newton on the ellipse, then on the bent curve). All three ship on Opal (`palette` 1: the spectrum round the
ring for Swell and Meridian, from the center out for Mosaic, Meridian with Opal's bloom); `palette` 0 is upstream's gray
ink. The face pins the voice's shape they read ([`src/voice_shape.rs`](src/voice_shape.rs): the three bands, the slow
phrase level and two slow bands, an eight-slot spectrum; from the played reply's tap while the agent speaks, otherwise
upstream's life for a plain level), each coming home to exact 0 at rest. `src/voice_ring_tests.rs` holds the geometry to
brute force; `src/voice_ring_gpu_tests.rs` holds each look's ink to upstream's frame on the CPU
(`src/voice_ring_cpu.rs`). Left out, as for Aura: the lean toward the voice's side and the emotion colors; the hover
bend is Aura's alone.

## Ambient backdrops behind the orb

[`src/backdrop/`](src/backdrop/mod.rs) holds slow ambient scenes that fill the orb's frame behind the face, ported
from design-language's ambient backdrops (Apache-2.0; the notice and the changes are
[`LICENSE-design-language`](LICENSE-design-language)): Caustics, Aurora and Bloom so far, of its ten.

- **A scene is a style.** Each `Backdrop` holds an `OrbStyle` outside the orb registry (`backdrop/caustics`): the
  shared half (`common.wgsl`: the clock, the sway, the appearance, the palette, easing, noise and light) and the
  scene's `fn scene(p) -> vec3f`, ending in a generated entry point, `fs_backdrop`, that returns the whole frame
  opaque. `crate::find` never meets one, so no orb picker does.
- **Drawn under the face.** `StyleRenderer::new_under` builds a renderer that loads the target and blends behind what
  is there ("destination over"); a host draws the face, then the backdrop, in the same encoder, and the scene fills
  only what the face leaves clear. `render::picture_layers` reads such a stack back.
- **The window-sway spring** (`backdrop::Sway`, upstream's `sim.rs`, the window's half): a moved or resized window
  leaves the scene behind and it swings back, nearer layers further.
- **0 frames at rest.** `BackdropDrive` runs the scene's clock only while the host says the orb is active (its face
  not at rest), easing the drift in and out over about a second; once the drift and the swing settle,
  `BackdropFrame::settled` is true. Reduce Motion is one still at the rest phase, settled at once.
- **Light and dark.** Each scene brings its own palette for either appearance; a host may pass its own
  (`BackdropColors`).
- **Left out:** upstream's pointer (the lens, the ripples, Aurora's constellations and shooting stars).

`src/backdrop_tests.rs` holds the contract (valid WGSL with its entry point, the registry, at rest with the orb, the
drift and its ease, the wrap, Reduce Motion, the sway); `src/backdrop_gpu_tests.rs` draws every scene in both
appearances, moved by the clock and the sway, and under the classic disc.

## The Scope's real voice

A mono voice has no left and right to draw against each other, so the Scope's X-Y figure is a delay embedding: the
signal against itself a quarter of its pitch period later. [`src/wave.rs`](src/wave.rs) turns the newest played samples
into one `Wave`: 512 samples that start 96 before an edge trigger (a rising zero crossing after a dip, the steepest one
in the newest pitch period, found to a fraction of a sample, after [scope-tui](https://github.com/alemidev/scope-tui)'s
trigger, MIT), scaled to a peak under 1, and the delay in samples. A host hands it to `StyleRenderer::set_wave`, which
writes the 1-row float texture (`orb_wave`, binding 3: the samples, the delay, a live flag) the Scope fragment loads
from; `None` clears it and the look draws its synthesized trace. Every other look ignores the texture. A host captures
it from the reply as it plays; Reduce Motion and a face at rest never draw it. `examples/scope_voice_reel.rs` films the
before and the after from a synthetic reply.

## Who uses it

In Vulpine, the voice assistant it was built for:

- The Mac app's overlay orb: `--style ID`, or a stdin line's `"style"`, picks the style; its scene steps `OrbFace` and
  draws with `StyleRenderer` (a test there holds its pictures to the library's, byte for byte, for every style in every
  face).
- The Mac app keeps one preference, the orb style (classic by default), set from its settings, from the gateway app's
  picker (with this crate's stills) or by voice ("change the orb to phosphor"). Each holds its copy of the ids and
  names to this crate's sources in tests.
- A showcase app's orb tile plays each style through the four states on a scripted sentence's level (never a
  microphone), stepping `OrbFace` (a test holds its pictures to the library's).
- The stills: `examples/style_cost.rs` steps `OrbFace`, so a picker's still is the face a window draws at rest.
- A web page: the `web` feature (`src/web.rs`) is a C-ABI over the public API (each style's id, name, note and whole
  WGSL, the noise field, and one frame's uniform block from `OrbFace`), with no dependency and no binding generator.
  Built as a wasm module (`cargo rustc --lib --crate-type cdylib --features web --profile web --target
  wasm32-unknown-unknown`), it lets a page draw the same WGSL with the browser's WebGPU; Vulpine's site does that.

## Build and test

A member of the GPUI library workspace in the looks layer (`libs/gpui/gpui-library` holds its lock and the browser
module's `web` profile; edition 2024), built on the GPUI toolchain (1.98.1):

```
cargo test --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --features wgpu
cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example style_cost -- --out <dir>
cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example iris_reel -- --out <dir>
```

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), and Apache-2.0 alone for the backdrops (`src/backdrop/`;
`LICENSE-design-language`). Code ported from other projects keeps its notice beside the crate (`LICENSE-caustic`,
`LICENSE-cymatrox`, `LICENSE-design-language`, `LICENSE-glass`, `LICENSE-hypercube`, `LICENSE-orb`,
`LICENSE-orbkit`, `LICENSE-siriwave`, `LICENSE-thinking-orbs`, `LICENSE-vanta`, `LICENSE-voice-ring`).
