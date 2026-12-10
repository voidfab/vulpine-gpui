# vulpine-gpui-audio-io: WAV bytes and loudness on std alone

The WAV writer and reader and the ITU-R BS.1770 loudness meter that the GPUI library's two sound crates,
vulpine-gpui-music and vulpine-gpui-cues, share. Each crate carried its own copy. MIT OR Apache-2.0, std alone: no
dependency, no GPUI, no vulpine type. A member of the GPUI library workspace in its motion layer. **Nothing here plays a
sound**: renders go to bytes and numbers.

- `wav::encode(channels, sample_rate, BitDepth)`: a WAV of any number of channels at 16- or 24-bit PCM. A shorter
  channel is padded with silence. Each depth writes byte for byte what the crate that used it wrote before: 16-bit is
  vulpine-gpui-cues' writer (scaled in f64, then clamped), 24-bit is vulpine-gpui-music's (clamped to ±1, then scaled in f32; a
  non-finite sample is silence).
- `wav::decode(bytes) -> Wav`: a WAV of 16- or 24-bit PCM or 32-bit float, plain or `WAVE_FORMAT_EXTENSIBLE`, any
  number of channels. Chunks it does not need are skipped. `Wav::mono()` averages the channels. `WavError` names
  what it cannot read.
- `loudness::KWeighting::at(rate)`: BS.1770's two K-weighting stages at any rate (libebur128's design, which gives
  the standard's table at 48 kHz).
- `loudness::integrated(channels, rate)`: BS.1770-4 integrated loudness in LUFS (400 ms blocks every 100 ms, the
  -70 LUFS absolute gate and the -10 LU relative gate), for a whole render.
- `loudness::loudest(samples, rate, window_seconds)`: the loudest window, K-weighted, in LUFS. This is how a short
  sound is heard: vulpine-gpui-cues sums a cue over its loudest 100 ms, as cuelume level-matches its themes
  (`LICENSE-cuelume`).
- `loudness::peak(samples)`: the sample peak.

## Run and test

- `cargo test --manifest-path libs/gpui/gpui-audio-io/Cargo.toml`. `libs/gpui/gpui-audio-io/tests/wav.rs` round-trips
  the header at 16 and 24 bits, mono and stereo, holds the writer byte for byte to both old copies (pinned in the test)
  over a seeded sweep with every edge, and reads float, extensible and malformed files.
  `libs/gpui/gpui-audio-io/tests/loudness.rs` holds the K-weighting to the standard's table, a full-scale 997 Hz sine to
  -3.01 LUFS through both readings, and checks the gates.
- The two sound crates hold their own renders to the levels their old copies read: `libs/gpui/gpui-cues/tests/meter.rs`
  (every built-in cue, both channels) and `libs/gpui/gpui-music/tests/patches.rs` (every patch), each within 0.01 LU.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). Code ported from other projects keeps its notice beside the crate
(`LICENSE-cuelume`).
