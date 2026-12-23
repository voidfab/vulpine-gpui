# vulpine-gpui-motion: the motion the native views share

Springs, easing, keyframes and a frame stepper with no toolkit in them, for GPUI's native views. The
conversation window and the cards (`libs/gpui/gpui-cards`) depend on it by path. It depends on nothing
beyond std, so the same maths drives either GPUI line (`gpui-pre` or `gpui-fast`) and its tests run without a window.

Why a crate: GPUI has the primitives but no shared motion crate, and GPUI apps fall into one trap. A
repeating `with_animation` asks for a frame every frame, moving or not:
[ferrite-design](https://github.com/rwetz/ferrite-design) measured 99 % of a core (3.8 % once fixed), and
[goddard](https://github.com/goddard-ai/goddard) reports about 36 % at 120 Hz.
[gpui_animotion](https://github.com/astrimid/gpui_animotion)'s spring core is GPUI-free but its element asks for an
animation frame unconditionally. This crate keeps the maths and drops that defect: the stepper asks for a frame only
while something moves.

`pointer::GhostPointer` is a visual guide, not an input device. Resolve a measured box with
`TargetKind::aim`, then `go` or `batch` on the host's monotonic clock. `sample` returns the tip, wake,
destination index, pulse and phase. Retargeting starts at the current tip; `fail` stops the tour there.
Only `Wake::Frame` needs continuous frames. `Wake::At` schedules one redraw at the absolute expiry time.
Reduced motion skips travel and pulse. See `NOTICE.txt` for the Apache-2.0 timing source.

| module | what |
|---|---|
| `text_fx::Karaoke<T>` | A seekable word track. `at(position)` locates one filling word, a gap or the end. `T` can be byte ranges, so the window keeps its shaped text and links. The GPUI side lives in `vulpine_gpui_components::aura::CaptionInk`. |
| `rated::frame_is_due` | A deadline cap for sampled clocks. It carries a small overrun into the next interval and drops missed frames rather than catching up in a burst. |
| `Spring`, `SpringConfig` | the damped spring `m x'' + c x' + k x = 0` in closed form: under-damped (a decaying cosine), critically damped (within 1e-6 of ζ = 1), over-damped (two decaying exponentials). A value at any time is one evaluation: no Euler steps, no substeps, the same curve at 60 Hz, at 120 Hz or after a stall. `retarget` starts a new segment at the current value with the current velocity, so neither jumps. Presets `DEFAULT` (170/26), `GENTLE`, `WOBBLY`, `STIFF` and `SNAPPY` (900/36), or `from_response(period, damping_ratio)` |
| `Easing` | the CSS set: `linear`, `ease`, `ease-in`, `ease-out`, `ease-in-out`, `cubic-bezier(x1, y1, x2, y2)` (WebKit's Newton-then-bisection solver), `steps(n, jump-start / jump-end / jump-none / jump-both)`, `step-start`, `step-end`; `css()` gives the text back. `easing::smoothstep(e0, e1, x)` (and `smoothstep_f64`) is GLSL's smoothstep written as its formula, reversed edges kept: the one copy every library's Rust calls |
| `Tween`, `Keyframes`, `Stop`, `Repeat` | time-based motion: one eased segment, or stops over a duration with a per-segment easing, a delay and a repeat count (`Forever` for a spinner, which moves the whole time by design) |
| `Rated` | a value with a rate: `value + rate × (now − at)` inside `bounded(lo, hi)` for at most `horizon(seconds)` after `at`, then held; `settles_at()` and `moving(t)` say when the host stops asking for frames. A puppeteer deciding at 2 to 5 Hz drives every frame between its decisions (the 3D fox's face and gaze) |
| `follow` | stick to the bottom: `Follow` is a list's tail followed on one spring, `content_moved` after a layout moved the bottom, `tick` in each frame, `user_scrolled` and `set_following` for the reader; it answers `TailStep::Spring` (ask for a frame), `TailStep::Jump(y)` (set the offset: a tail beyond `snap_beyond`, or reduce-motion) or `TailStep::Still`. `FollowConfig::log()` is the conversation window's (0.25 s, always sprung), `FollowConfig::feed()` the Admin timeline's (0.2 s, a tail over 600 points away is jumped to). Both windows carried a copy |
| `Stepper`, `Wake`, `Motion` | many values on one clock, keyed by anything hashable. `spring_to`, `tween_to`, `play`, `set`, `stop`; `step(now)` once per frame; `needs_frame()` and `next_wake()` (`Frame`, `At(t)` for a delayed start, `Idle`) |
| `ripple::Ring`, `ripple::Voice` | water on a closed rim (after earwig, MIT, `LICENSE-earwig`): a damped wave ring on a fixed 1/240 s step (the same water at any frame rate), kicked by a per-node field high-passed so a kick adds no water, swollen by a loudness, and snapped exactly to rest once calm, so `needs_frame()` turns false. `Voice` drives one from a level a frame (it jumps up with the voice, falls under gravity, and each rise kicks a few drifting spots). Reduce Motion holds it at rest. `vulpine_gpui_components::wave_edge` paints it |
| `ripple::switch_off` | a closing chip's CRT switch-off as pure curves of the seconds since the close: a squeeze to a line on a spring, the line to a dot, the dot's close and one faint ripple, then `None` and `needs_frame` false (0.38 s); `Collapse::reduced` is Reduce Motion's plain fade |
| `morph` | shape morphs (after gpui-material's loading indicator, re-derived): `Shape` is a closed outline of cubics in the unit box (`rounded_polygon`, `star`, `regular`, `ellipse`, the seven `shapes`); `Morph::new(a, b)` cuts both by arc length to the same cubics, so `at(0)` is `a` and `at(1)` is `b` cubic for cubic; `Thinking` cycles the seven, `STEP` (0.6 s) a morph with a smoothstep and a quarter turn a shape, `wants_frame` only while thinking and never under Reduce Motion; `wavy` and `Indeterminate` are the wavy indeterminate bar. `vulpine_gpui_components::path_motion` paints them |
| `write` | write-on (ported from tellur, MIT, `LICENSE-tellur`): `Writing` holds paths and their pen lengths (measured once); `Writing::frame(&Write)` answers each path's partial stroke, its opacity (a fill's temporary stroke held at 0.35 once drawn) and its fill's opacity; `Pacing::PerPath` (equal slots, staggered by `lag_ratio`) or `Pacing::ByLength` (one pen speed); outlines done by `stroke_end`, fills landing over `fill_duration`; `wants_frame` false once progress is 1; `parse_svg` reads an SVG path's M, L, H, V, Q, C and Z |
| `character::Character` | one motion character for every panel (after takumi-motion, MIT, `LICENSE-takumi-motion`): `CALM` (the default, today's 160 / 120 ms fade, no overshoot), `SNAPPY` and `PLAYFUL` (a rise on a spring that overshoots), each with its entrance, exit, fade and overshoot curves, its stagger (`stagger_ms`: `Even` or the front-loaded `Out`), its hold bias, its ambient level and its glide spring. `enter(i, n, since, reduced)` is where unit `i` of a run is drawn (opacity, offset, done); `entrance_ends(n)` is when the host stops asking for frames. Under Reduce Motion every character is one plain 120 ms fade |
| `seam::check` | the loop seam gate: a `seam::Timeline` of named `Keyframes` tracks over one period; strict (every track ends where it began) or wrapped (`Timeline::wrapped`, a fade dark at both ends), and the period a whole number of frames; a `SeamReport` names each track that does not meet with its diff and a note phrased as the fix |
| `trace::Trace` | a motion as a golden time/value table (after ginga, MIT, `LICENSE-ginga`): `Trace::of(&motion, from, step)` rows to the first settled one (at most 2,000), printed as `ms value ... settled`; `Traceable` is open (Spring, Tween, Keyframes, Presence, Glide and Throw implement it) |
| `coast::Coast` | throw-to-glide (after ginga): `QUICK` (0.1 s) and `SLOW` (0.5 s); `rest(from, v)` in closed form; `release` glides free, `release_to_nearest` and `release_within` hand over to a `Spring` with the same speed, so the release never jolts |
| `flight::Flight` | a shared element's flight (after fibo, MIT, `LICENSE-fibo`): from the seat it was drawn in to its new one (exact at both ends), its chrome only in the air, the landing seat coming up as it lands and one glow; `turn` mid-flight starts from where it is; Reduce Motion lands at once; `needs_frame` false once landed. `vulpine_gpui_charts::seats` records the seats |
| `feed_overlay::FeedOverlay` | marks over a video feed from a sidecar of tracks. `TrackSheet::parse` reads `feed-tracks 1` (plain lines, documented in the module); `marks(at, fit, area, reveal)` answers boxes with closing brackets, trails, dashed last-known boxes and callout's tags at the shown frame's own `pts`, so nothing drifts off the picture; `FeedFit` maps the clip into a tile and back; `pick` finds the thing under a press; `needs_frame` is false while paused and once a lost track has faded; `ruler` and `odometer` are the telemetry strip. It detects nothing |
| `no_alloc` (the test) | a counting global allocator over every per-frame read above (after ginga): 10,000 frames, 0 allocations |
| `wgsl` | the WGSL every library's shaders share, text a shader puts in front of its own since WGSL has no include: `NOISE` is the integer hash (`pcg`, `hash_word`, `hash_unit`, `hash_u2`, `hash`, `hash1`, `hash3`, `hash22`, the same bits on every GPU, the CPU twin `vulpine_gpui_orb_styles::hash`) and `EASE` is `sstep`, the WGSL smoothstep as its formula. Neither binds anything. Here because every crate with a shader already depends on vulpine-gpui-motion, the orb styles' browser build included |
| `system_prefers_reduced_motion()` | feature `macos`: NSWorkspace's `accessibilityDisplayShouldReduceMotion`, read through the Objective-C runtime (no crate added) |

## When a spring is at rest

`is_settled` uses the spring's energy, not the distance and speed alone. `k x² + m v²` has to be under both
`k·rest_delta²` and `m·rest_speed²`. Damping only takes energy out, so once this holds the value can never again
leave `rest_delta` of its target or go faster than `rest_speed`. The stepper can snap the value exactly onto its
target and stop asking for frames, and nothing is left to move. A plain `|x| < δ and |v| < s` test can pass while a
stiff, light spring sweeps slowly through its target and then speeds up again. The property sweep catches that
version (a mutant using it fails `any_positive_spring_settles_and_stays_settled`). The defaults are a hundredth of
a unit and a tenth of a unit per second.

A critically or over-damped spring released from rest, or moving away from its target, never crosses the target.
One thrown toward its target faster than ω0 times its distance does cross it once. That is physics, not overshoot
from the spring.

## Reduce-motion

The caller passes the setting: `Stepper::new(reduce_motion)` and `set_reduce_motion`. With it on, every motion
snaps to where it would rest: a spring to its target, a tween to its end, and keyframes to their last stop (a
`Forever` loop to its first, its rest pose). Turning it on mid-flight snaps whatever is moving, so nothing is left
halfway. On macOS, read the setting with `system_prefers_reduced_motion()`. Read it again when
`NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification` fires; the toolkit owns that observer.

## The host loop

```rust
// after any change, and in each frame the stepper asked for:
match stepper.next_wake() {
    Wake::Frame => { /* ask the toolkit for one frame; in it: */ stepper.step(now) }
    Wake::At(t) => { /* a timer for t, not a frame loop */ }
    Wake::Idle => { /* nothing: draw nothing, schedule nothing */ }
}
```

In GPUI that is one `window.request_animation_frame()` per frame while `needs_frame()` is true, and none after. Wiring
it into a GPUI view is the job of the crates that build on this one, such as vulpine-gpui-components.

## The idle proof

`examples/idle.rs` springs one value from 0 to 100 in a plain loop on the real clock and retargets it to 60 at 0.15 s.
After the value settles, the loop keeps a 60 Hz tick for 5 more seconds and counts the frames the stepper asks for. On
a laptop (three runs) it settled after 0.995 to 1.007 s and 50 frames. The retarget jumped by 0. Over about 250 idle
ticks it asked for **0 frames and 0 timers**, so the run passed.

## Build and test

A member of the library workspace, whose root (`libs/gpui/gpui-library`) holds the one `Cargo.lock`; edition 2024, no
dependencies. It is not `no_std`. The closed forms need `exp`, `sin` and `cos`,
which `core` lacks without a libm dependency.

```
CARGO_TARGET_DIR=<a target dir> CARGO_BUILD_JOBS=3 CARGO_INCREMENTAL=0 \
cargo test --manifest-path libs/gpui/gpui-motion/Cargo.toml --features macos
cargo run --release --manifest-path libs/gpui/gpui-motion/Cargo.toml --example idle -- --json
```

- The unit tests hold the following. The three closed forms solve the spring equation (by a central difference),
  and they agree across ζ = 1. The CSS curves hit the browsers' values (ease at 0.5 is 0.8024) and are monotone.
  `steps()` follows the four jump positions. Keyframes hold their ends and wrap without a velocity spike.
  Reduce-motion snaps both new and running motion, and a delay is a timer, not a frame loop.
- `libs/gpui/gpui-motion/tests/rest.rs` is the first test. A settled spring asks for no frame, over 600 ticks after it
  settles, and a retarget hands its velocity over without a jump.
- `libs/gpui/gpui-motion/tests/properties.rs` is a seeded sweep of 2,000 cases per property, with no dependency
  (SplitMix64; a failure names its case). Stiffness runs 1 to 10,000, damping 0.1 to 2,000 and mass 0.05 to 20,
  log-uniform. Any such spring settles and stays settled, and the stepper then lands it exactly on target, idle.
  Critically and over-damped springs from rest never cross the target. Random springs solve the equation. Retargets
  never jump. Under reduce-motion the stepper never asks for a frame.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), and Apache-2.0 alone for the water, the koi and the ghost pointer
(`NOTICE.txt` names the files and their sources). Code ported from other projects keeps its notice beside the crate
(`LICENSE-audio-borealis`, `LICENSE-audio-viz`, `LICENSE-distortion-waves`, `LICENSE-earwig`, `LICENSE-fibo`,
`LICENSE-ginga`, `LICENSE-koi-no-yume`, `LICENSE-liquid-gooey`, `LICENSE-siriwave`, `LICENSE-takumi-motion`,
`LICENSE-tellur`, `LICENSE-voice-glow`, `LICENSE-voice-ring`).
