# vulpine-gpui-cues: interface sounds as data

Themed interface sounds as data, rendered offline to samples. A port of [cuelume](https://github.com/danielwh2/cuelume)
0.2.8 (MIT, Daniel Belyi; `LICENSE-cuelume`), re-derived in Rust from its TypeScript and its offline renderer. A member
of the GPUI library workspace in the motion layer: pure DSP, no GPU, no GPUI, no vulpine type, and **nothing here plays
a sound**. An app renders a cue once and plays the samples itself, behind its own policy (off by default, silent in
quiet hours and when muted).

- `Cue`: fourteen interface jobs (tap, type, select, toggle, open, close, success, error, navigate, warning, loading,
  ready, attention, count). A cue names a job, never a synthesis style; every theme carries all fourteen.
- `Emphasis`: subtle leaves out a cue's ornament, strong adds a layer of its own; the shape leans level, length,
  brightness and pitch a little.
- `SoundTheme`: one JSON file (`themes/*.json`: default, bubble, mech and press, cuelume's four). A recipe is a master gain,
  layers (`{"kind": "tone", "waveform": "sine", "frequency", ...}` or `{"kind": "noise", "filterType", "filterFrequency",
  "filterQ", ...}`, each with `attack`, `decay` (the 60 dB fall), `peak`, an optional `glideTo`/`glideTime` and `from`),
  a room send and a `vary`. `SoundTheme::from_json` reads a person's own file and refuses unknown fields, a missing cue and
  any out-of-range value with the cue and layer they belong to: a master gain above 2 (`MAX_MASTER_GAIN`), a peak above
  1, a lowpass or highpass Q more than 40 dB from flat and any frequency above 20 kHz among them. Whatever reaches the
  output stage, its soft clip holds every sample within full scale.
- `render(cue, emphasis, &theme, seed, sample_rate) -> Vec<f32>`: one play, mono. The seed decides the play's noise and
  its strike (pitch and level within the recipe's `vary`, each tone's modes and each ring a little more), so no two
  plays match and the same seed renders the same samples. `Renderer` holds what renders at one rate share, renders
  stereo, gives the shaped layers of a play and a cue's K-weighted level (how one theme is level-matched to another).
- A cue's WAV bytes and its K-weighted level come from `libs/gpui/gpui-audio-io`, the writer and BS.1770 meter it shares
  with vulpine-gpui-music: `wav::encode` at `BitDepth::Pcm16`, and `loudness::loudest` over `LEVEL_WINDOW_SECONDS` (the
  loudest 100 ms, as cuelume level-matches its themes).
- `policy`: what a sound is for and when it may play. Seventeen `Role`s after sensory-ui's contract (MIT, Satyam Vyas;
  `LICENSE-sensory-ui`), each mapped to a cue, an emphasis and a direction, and `Policy::may_play`, which an app asks
  before every play: off by default, silent while muted and inside `QuietHours` (the app passes them in), celebration
  roles off unless turned on.

The tests hold the port to cuelume: `libs/gpui/gpui-cues/tests/parity.rs` compares every built-in cue at every emphasis
with what cuelume's own renderer made of it (sample count, peak, energy, both channels' level and probe samples;
`libs/gpui/gpui-cues/tests/fixtures/cuelume-reference.json`, exported once from cuelume's TypeScript), and
`libs/gpui/gpui-cues/tests/bounds.rs` keeps cuelume's level tests (every theme within 1.5 dB of the default palette, no
cue at the soft clip in 64 varied plays at its strongest, going back too, the room leaning no cue past 0.5 dB) and adds
that every cue is heard and emphasis only leans one way. `libs/gpui/gpui-cues/tests/meter.rs` holds every built-in cue's
level through the shared meter to what the crate's own meter read before the change (both channels, within 0.01 LU).

    cargo test --manifest-path libs/gpui/gpui-cues/Cargo.toml
    cargo run --release --manifest-path libs/gpui/gpui-cues/Cargo.toml --example reel -- <out dir>

The `reel` example is the ear test. Rendering is offline and cacheable: no frame, never on the turn path.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). Code ported from other projects keeps its notice beside the crate
(`LICENSE-cuelume`, `LICENSE-sensory-ui`).
