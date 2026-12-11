# vulpine-gpui-gate

Proof tools for GPUI views, dev-only. Nothing here ships: a crate names vulpine-gpui-gate in its `[dev-dependencies]`,
or as an optional dependency behind its own test feature.

## What is here

- **The native gate** (`gate`, feature `gate`): a GPUI view drawn headless on Metal and compared with a blessed set of
  baseline PNGs, its accessibility tree read in process. No window is shown and no display is needed: glyphs are
  rasterized into bitmap contexts and the frame into an offscreen Metal texture in Display P3. A check fails on a pixel
  difference past the tolerance (8 of 255 in a channel, one pixel in a thousand) and writes the draw and a diff beside
  the baseline.
- **The renderer stamp** (`gate_host`): each blessed set records the machine and the OS it was drawn on. Its
  `manifest.json` carries a `renderer` block with the chip (`machine`, for example `Apple M2 Max`), the macOS version
  (`os`) and a digest of the fonts installed beside the OS, and nothing else about the machine. It is there because the
  same view draws differently on another chip (text edges, particle paths) or with other fonts installed: a failed
  check on another machine says that it is another machine, rather than reading as a regression, and a bless refuses
  to overwrite a set another machine drew unless `VULPINE_NATIVE_GATE_REHOST=1` moves it on purpose. The committed sets
  were drawn on one Apple M2 Max.
- **The capture kit** (`capture`, feature `capture`): a scripted timeline filmed into numbered PNG frames, at 1x or 2x,
  for a GPUI view headless (with `gate`) or a surface3d scene off screen (with `scene`), and helpers for stills. An
  encoder such as ffmpeg turns a reel's folder into a film.
- **The occlusion probe** (`occlusion_probe`, features `gate` and `kit`): what `NSWindow.occlusionState()` reports for
  a GPUI window, state by state.
- **The draw-while-occluded switch** (`draw_occluded`, feature `test-draw-occluded`): keeps a test window drawing while
  macOS reports it occluded, so on-screen proofs run with the session locked.
- **Benchmarks** (`shader_bench`; with feature `bench`, `profile_bench` and the audio, pixel and words cases): the
  component kit's shaders and scenes timed off screen.

The gate and the capture kit draw any GPUI view and need no component kit; the `kit` feature adds
vulpine-gpui-components' set-up app (`Headless::new`).

## Use

The kit's gate target is `test = false`, so a plain `cargo test` leaves it out; run it by name:

```sh
# check every set against its baselines
cargo test --release --manifest-path libs/gpui/gpui-components/Cargo.toml --test native_gate
# bless: write the draws as the new baselines
VULPINE_NATIVE_GATE=update cargo test --release --manifest-path libs/gpui/gpui-components/Cargo.toml --test native_gate
```

Never test the workspace with `--all-features`: the `kit` feature inside the component kit's own test build links the
kit twice, and GPUI refuses the app.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).
