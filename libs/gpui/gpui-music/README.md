# vulpine-gpui-music: generated music on std alone

Filters, reverbs, a limiter, oscillators, drums and genre voices for rendering music offline. MIT OR Apache-2.0,
std alone: no GPUI, no vulpine type, no dependency but `libs/gpui/gpui-audio-io` (std alone too). A member of the GPUI
library workspace in its motion layer, so a window, a test or a command line can render with it. Nothing here plays
sound; renders go to files.

- `osc`: the PolyBLEP saw and pulse, Szabo's supersaw, LFO shapes, pink and brown noise.
- `filter`: the eurorack-js ladder, cookbook biquads with SuperCollider's `rlpf`, k-synth's one-pole pair, a resonator.
- `env`: SuperCollider's `perc` and `asr` (curve -4).
- `fx`: Freeverb and the eurorack-js Verb.
- `drum`: k-synth's 808 kick and clap, the eurorack-js 808 hat, the TR-909 bass drum.
- `patch`: the voices behind one `Patch` trait: vibelang's wobble, dubstep wobble, reese, growl, 808 and dark drone,
  k-synth's dread pad and sub, Sonic Pi's wobble and dark ambience (written from their graphs), a chip lead and a
  supersaw pad.
- `sws`: sine-wave speech (sine_wave_speech's LPC fit, formant tracks and sine bank): a voice line becomes a few sines
  on its formants, snapped to a chromatic, major or pentatonic scale, so speech is sung as a choir in key.
- `chop`: radar's best-splice joins and crossfaded read heads: a sound cut into 16th notes and re-sequenced without
  clicks.
- `pitch`: a frame pitch tracker (YIN's difference function with pYIN's threshold prior and pitch HMM, written from de
  Cheveigné and Kawahara 2002 and Mauch and Dixon 2014): per 5 ms frame, voiced or not, f0 and a confidence.
- `tune`: auto-tune by TD-PSOLA (Moulines and Charpentier 1990, written from the paper): each voiced frame pulled to the
  nearest note of a scale (held against flicker: a new note only once the voice is 60 % of the way to it and the old one
  has sounded 30 ms) or pinned to a melody, with a retune speed (0 ms: the hard snap), drift and vibrato, the formants
  kept so the voice still sounds like itself; unvoiced audio passes untouched; a harmony voice steps along the scale. A
  speech target (`Polish`) never snaps to notes: it puts a tracker's octave slip back, keeps the contour within a range
  around its own slow baseline and can widen it or let a phrase fall (`clean` leaves a voice in range alone, `lively`
  widens it; `steady` also smooths the contour, which lags a voice's accents and is for a voice that wobbles). A hard
  snap, a melody and `steady` place each period at the planned pitch; a slow pull and a reshaped contour scale the
  voice's own periods, so the tracker's reading noise never reaches the sound. A frame asked to move under 5 cents is
  not moved, so a voice already in place comes back sample for sample, and a tune never opens a gap at the edges of a
  voiced run. The grains' pitch marks follow the waveform's own cycle (where a cycle best matches the one before, drawn
  towards the nearest peak), so a moved voice's cycles are as even as the dry voice's; `tune_by` takes a caller's own
  plan.
- `stream`: the same tune as a stream (`TuneStream`): push samples, pull tuned samples a fixed `latency()` later (about
  2.5 of the longest period it tracks: 29.3 ms at 24 kHz with `PitchParams::speech`, 90 Hz and up), nothing allocated
  once it runs, the same output whatever the push size. It decides each frame from the past and that lookahead alone, so
  it is the whole-signal tune's ear with less hindsight; `libs/gpui/gpui-music/tests/stream.rs` holds the two together.
- `vowel`: a five-band vowel filter (the cookbook band-pass at a tenor formant table's a, e, i, o, u) that can sweep
  from one vowel to another.
- `mix`, `master`: the stereo bus and the wavenerd lookahead limiter (latency 256 samples).
- `analysis`: the Schroeder RT60 fit, an FFT, the spectral centroid and FNV-1a golden hashes.
- WAV bytes and loudness come from `libs/gpui/gpui-audio-io`, shared with vulpine-gpui-cues: renders are written with
  `wav::encode` at `BitDepth::Pcm24`, measured with `loudness::integrated` (BS.1770-4) and a voice line is read with
  `wav::decode`. `libs/gpui/gpui-music/tests/patches.rs` holds every patch's loudness through it to what the crate's own
  meter read before (within 0.01 LU).

Every ported file names its upstream file and lines; the upstream notices sit beside this README (`LICENSE-eurorack-js`,
`LICENSE-wavenerd`, `LICENSE-k-synth`, `LICENSE-tr-909`, `LICENSE-vibelang`, `LICENSE-sine-wave-speech`, `LICENSE-radar`,
`NOTICE-freeverb`). GPL, AGPL and EPL sources (synth-designer, Sonic Pi, strudel) were read for technique only.

## Run and test

- `cargo test --manifest-path libs/gpui/gpui-music/Cargo.toml`: golden hashes per unit, impulse responses, RT60, the
  limiter's ceiling, loudness bounds and determinism per seed.
- `cargo run --release --manifest-path libs/gpui/gpui-music/Cargo.toml --example render_genres -- <out dir>` renders
  eight bars each of dubstep (140 BPM half-time), witch house (70 BPM), dark ambient and chip (150 BPM) to 48 kHz
  24-bit WAV, a reel of all four a second apart, a waveform and spectrogram contact sheet and a stats table. The
  patterns are written for the example; none is taken from a song.
- `cargo run --release --manifest-path libs/gpui/gpui-music/Cargo.toml --example render_voice_textures -- <out dir>
  [<voice.wav>]` sings one spoken line (a PCM WAV from vulpine's own TTS; without one, a synthetic vowel line) as a
  four-sine pentatonic choir: a 70 BPM witch-house track with the choir as its hook over chopped 16th-note textures of
  the line, an ambient track on a vowel-filtered pad, and the line beside its choirs; 48 kHz 24-bit WAV, a reel, a
  contact sheet and a stats table. Voice audio stays out of git; the tests use synthetic vowels only.
- `cargo run --release --manifest-path libs/gpui/gpui-music/Cargo.toml --example render_autotune -- <out dir>
  [<line.wav> ...]` retunes vulpine TTS lines (the last one is the hook; without any, a synthetic line): untouched,
  hard-tuned to A minor, gently tuned and sung on an A minor hook with a third above (each of those three dry and with
  a light reverb: Freeverb room 0.35, wet 0.05), tidied as speech (steady and lively), and a 70 BPM witch-house track
  with the sung hook over the sine-wave chirp choir; 48 kHz 24-bit WAV, a contact-sheet row and a pitch panel per clip
  (input pitch, target note, pitch measured on the result) and a stats table with on-note numbers.
- `cargo run --release --manifest-path libs/gpui/gpui-music/Cargo.toml --example tune_probe -- [--trace] <out.md> <line.wav> ...`
  measures what a tune does to the level at syllable edges (the last and first 30 ms of each voiced run against the dry
  line, envelope dips, clicks, plan steps), for an older tune beside today's.
- `cargo run --release --manifest-path libs/gpui/gpui-music/Cargo.toml --example chop_bisect -- <out dir>
  <line.wav> ...` splits a tune's sound by cause: the lines through PSOLA asked for no move, a constant move and
  the hard, gentle and sung plans, the plans smoothed, and every plan again through a reference phase vocoder
  (Laroche and Dolson's identity phase locking, offline, formants not kept), with a table of how even the cycles
  and the level are inside voiced sounds.
- `cargo run --release --manifest-path libs/gpui/gpui-music/Cargo.toml --example polish_lines -- <out dir> <line.wav> ...`
  runs the speech polish over TTS lines through the stream: the steady, clean and lively WAVs, a pitch panel and CSV per
  line, and a JSON row of what changed (roughness, breaks, octave slips, how far the pitch moved, the stream's cost per
  second of audio).

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). Code ported from other projects keeps its notice beside the crate
(`LICENSE-eurorack-js`, `LICENSE-k-synth`, `LICENSE-radar`, `LICENSE-sine-wave-speech`, `LICENSE-tr-909`,
`LICENSE-vibelang`, `LICENSE-wavenerd`, `NOTICE-freeverb`).
