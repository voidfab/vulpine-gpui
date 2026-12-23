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
- `SoundTheme`: one JSON file (`themes/*.json`: default, bubble, mech and press, cuelume's four, `SoundTheme::builtin`;
  and Contact Call, `SoundTheme::contact_call`, the direction picked for vulpine's own sounds). A recipe is a master gain,
  layers (`{"kind": "tone", "waveform": "sine", "frequency", ...}` or `{"kind": "noise", "filterType", "filterFrequency",
  "filterQ", ...}`, each with `attack`, `decay` (the 60 dB fall), `peak`, an optional `glideTo`/`glideTime` and `from`),
  a room send, a `vary` and an optional `trimDb` (`{"normal": -3.2, "normalBack": -1.0, ...}`: a gain per emphasis and
  direction within 40 dB, `MAX_TRIM_DB`, so each play lands on the level its moment is designed for). `SoundTheme::from_json` reads a person's own file and refuses unknown fields, a missing cue and
  any out-of-range value with the cue and layer they belong to: a master gain above 2 (`MAX_MASTER_GAIN`), a peak above
  1, a lowpass or highpass Q more than 40 dB from flat and any frequency above 20 kHz among them. Whatever reaches the
  output stage, its soft clip holds every sample within full scale.
- Texture on a layer: `contour` (`[[seconds, ratio], ...]`, the pitch moving exponentially through points, so a
  sound can rise and settle like a call; a layer has a contour or a glide, never both; going back, the ratios invert),
  `grain` (`{"levels": 2-256, "dither": bool}`, a tone's wave held to that many levels before its envelope, so the grain
  keeps its place against the sound and dies with it; tone layers only) and `pulse` (`{"rate": up to 100, "depth":
  0-1}`, the level gated that many times a second). `libs/gpui/gpui-cues/tests/texture.rs` holds each to what it
  should sound like and every bound to its refusal; a theme without them renders as before
  (`libs/gpui/gpui-cues/tests/parity.rs`).
- `render(cue, emphasis, &theme, seed, sample_rate) -> Vec<f32>`: one play, mono. The seed decides the play's noise and
  its strike (pitch and level within the recipe's `vary`, each tone's modes and each ring a little more), so no two
  plays match and the same seed renders the same samples. `Renderer` holds what renders at one rate share, renders
  stereo, gives the shaped layers of a play and a cue's K-weighted level (how one theme is level-matched to another).
- A cue's WAV bytes and its K-weighted level come from `libs/gpui/gpui-audio-io`, the writer and BS.1770 meter it shares
  with vulpine-gpui-music: `wav::encode` at `BitDepth::Pcm16`, and `loudness::loudest` over `LEVEL_WINDOW_SECONDS` (the
  loudest 100 ms, as cuelume level-matches its themes).
- `Bank` and `Sink`: what an app holds once it turns sounds on. `Bank::render` renders every play it may make once
  (takes of each, so repeats differ), never on a frame; `Bank::play` hands a take to a `Sink`. The app brings its own
  device sink; tests and examples use `NullSink` (counts plays, keeps nothing) or `FileSink` (one numbered WAV per play),
  so no test reaches a speaker.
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

    cargo run --release --manifest-path libs/gpui/gpui-cues/Cargo.toml --example score -- \
      libs/gpui/gpui-cues/examples/scores/moments.txt <out dir> libs/gpui/gpui-cues/examples/themes/*.json

The `reel` example is the ear test. The `score` example hears themes in a scripted sequence: a plain-text score places
cues on a timeline at the level each should play at, optionally over a speech-shaped stand-in for a voice (tones through
four formants and consonants of shaped noise up to about 9 kHz; no voice), and writes the mix, the mix through a 200 Hz
high-pass (what a small speaker keeps), each sound alone with its picture (the speech band's edges dotted across the
spectrogram) and an index of levels, crest, bands, the 3.5-6 kHz share, the small-speaker loss and which way each sound
moves. A cue marked `on` (or `on-hiss`) lands on the stand-in's loudest syllable (or consonant) near where it is
written, and the index says how far it sits over the speech in the octave band where it gets out most.
`examples/scores/moments.txt` holds the usage map's moments and their levels. Contact Call is the direction picked:
it lives in `themes/contact-call.json` (`SoundTheme::contact_call`, outside `BUILTIN`, which stays
cuelume's four and their parity tests); `examples/themes/` keeps the three directions not picked (underfoot, pounce,
bayer). `libs/gpui/gpui-cues/tests/directions.rs` holds all four to a crest bound (the sample peak within 18 dB of the
level, the alarm's within 13), so no quiet cue hides a click, and `libs/gpui/gpui-cues/tests/contact_call.rs` holds
Contact Call to every measured claim: each moment at its designed level as rendered (within 0.5 LU), the over-speech
moments out of the voice band, mute on over a talking voice and mute off over a hiss, the pips' bark-like rise, the rare
calls' cry-like scoop, and a day of cues at the usage map's rates far under the voice.

    cargo run --release --manifest-path libs/gpui/gpui-cues/Cargo.toml --example levels -- \
      libs/gpui/gpui-cues/examples/scores/moments.txt libs/gpui/gpui-cues/themes/contact-call.json --write

The `levels` example bakes a score's levels into a theme: it renders each moment's play exactly, says how far it sits
from its level, and with `--write` (or `--write-to <file>`) writes each cue's `trimDb`, so an app that plays the samples
as rendered plays the designed level. Rendering is offline and cacheable: no
frame, never on the turn path.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). Code ported from other projects keeps its notice beside the crate
(`LICENSE-cuelume`, `LICENSE-sensory-ui`).
