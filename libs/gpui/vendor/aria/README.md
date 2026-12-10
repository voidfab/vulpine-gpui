# A.R.I.A's model core, vendored for vulpine-gpui-scene3d-live2d

The folder `aria-model-core-0.37.0-alpha.1/` is the model core of A.R.I.A, NekoUnix's VTuber app (MIT, `LICENSE-MIT` is
the repo's, kept beside it). It reads a Live2D `.moc3` file and poses it in Rust: deformers, keyforms, blend shapes,
glue, part opacity, multiply and screen colors, and the draw-group order. It is independently written. It does not
contain or call Cubism Core, and it has no Cubism Framework code. A.R.I.A is unpublished, so the crate is in git here.
vulpine-gpui-scene3d-live2d links it by path
(`libs/gpui/gpui-scene3d-live2d/src/lib.rs`). A web host can keep Cubism Core for its
own models; the native tile runs on A.R.I.A.

Upstream: A.R.I.A by NekoUnix (https://github.com/NekoUnix/A.R.I.A), MIT. It is not published as a crate.

## The physics and motion subset

The folder `aria-core-0.37.0-alpha.1/` holds three files of A.R.I.A's `aria-core` crate from the same zip,
unchanged: `src/physics.rs` (a particle-chain solver for physics3 files, fixed steps with interpolation, written by
A.R.I.A from the public file format, not VTube Studio's or Live2D's solver), `src/motion.rs` (motion3 curves:
linear, Bezier, stepped and inverse-stepped segments with fades and loops) and `src/asset_limits.rs` (the import
ceilings both cite). `src/lib.rs` and `src/rig.rs` are vulpine's: the module list, and the one type the three files
name from upstream's `rig.rs` (`RigParameter`, same fields and derives), whose tracking bindings are not taken. The
manifest is normalized as the model core's is (`Cargo.toml.orig` is upstream's): serde with derive, serde_json and
anyhow, all already in the library's lock. vulpine-gpui-scene3d-live2d links it for its `life` module.
Each file's own test module comes with it unchanged and runs only in this crate (upstream's physics and motion
tests need nothing else).

## Where the bytes come from

The source is `A.R.I.A-main.zip`, a source archive of upstream's repository, whose sha256 is
`f4f0cf42cdd7b6200db8b5c8dd793c2b1a83d8a618d4965bbfc51177f7379fdb`. The
zip's commit is 14973e63e8 and the workspace version 0.37.0-alpha.1. `UPSTREAM.sha256` gives the sha256 of every
file taken, under the names they have here.

- **Taken unchanged:** the model core's `src/` (13 files), aria-core's `src/physics.rs`, `src/motion.rs` and
  `src/asset_limits.rs`, and the repo's `LICENSE` as `LICENSE-MIT`.
- **Normalized:** the manifest. Upstream's (kept as `Cargo.toml.orig`) inherits its workspace's fields; `Cargo.toml`
  writes them out (edition 2024, rust-version 1.95, license MIT) with the same two dependencies (anyhow, bytemuck).
  It builds unchanged on the library's toolchain (1.98.1).
- **Not taken:** upstream's one integration test (a timing run on a model file named by an environment variable),
  the desktop app, its renderer and its other crates.

## What may and may not come here

The license reading (not legal advice): A.R.I.A's model core is MIT and may be linked and shipped with its notice
(`gpui-scene3d-live2d/LICENSE-aria`). Cubism Core, in any form, and any Cubism Framework source never come here or
anywhere in git. Nor does any model: no `.moc3`, no texture page, no `.model3.json`. A user's own model is read in
place, by an `#[ignore]` local test or the showcase's `--live2d` flag.

## Updating

Take a newer source archive only after reading its license again. Copy `src/` and `LICENSE` again, write a new `UPSTREAM.sha256`, keep the
normalized manifest, and run vulpine-gpui-scene3d-live2d's tests
(`cargo test --manifest-path libs/gpui/gpui-scene3d-live2d/Cargo.toml`).
