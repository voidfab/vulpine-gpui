# omuzaki, vendored for vulpine-gpui-scene3d-gltf-vrm's VRM import and scene

The folders here are fifteen crates of omuzaki, Dazsel's VTuber studio (Dazsel and Omuzaki contributors, MIT OR
Apache-2.0: `LICENSE-MIT` and `LICENSE-APACHE` are the workspace's, kept beside them). omuzaki is unpublished and early
in its development, so the crates are in git here. vulpine-gpui-scene3d-gltf-vrm links them by path: its `vrm` feature
for the import, `vrm-scene` for `vulpine_gpui_scene3d_gltf_vrm::vrm_scene`
(`libs/gpui/gpui-scene3d-gltf-vrm/src/vrm_scene.rs`). That scene draws a VRM character with MToon, morph targets, a rig
and spring bones on the view's own device.

Upstream: https://github.com/dazsel/omuzaki (MIT OR Apache-2.0).

## Where the bytes come from

The source is `omuzaki-main.zip`, a source archive of upstream's repository at commit d290d3f836; the workspace
version is 0.0.0. It was unpacked once and built against that copy by path. The files here were copied from
that copy, and `UPSTREAM.sha256` gives the sha256 of
every upstream file the copy took (283 files, under the names they have here), and that list's own sha256 is
`e57442c10396edc214691788d5e3a57a7b32d6f2c23476f2f97ccec14194f9f7`.

Fifteen crates are vendored, each as `<crate>-0.0.0/`:

- **The ten crates the scene uses:**
  - the renderer and its contract: `omuzaki-render`, `omuzaki-render-api`;
  - the VRM importer and the glTF reader under it: `omuzaki-io-vrm`, `omuzaki-gltf`;
  - the import contract: `omuzaki-io-api`;
  - the avatar preparation, trimmed (below): `omuzaki-io-ops`;
  - the expression evaluator and the avatar contract: `omuzaki-avatar`, `omuzaki-avatar-api`;
  - the rig with spring bones and its contract: `omuzaki-rig`, `omuzaki-anim-api`.
- **The five crates those ten need to build:** `omuzaki-core`, `omuzaki-store-api`, `omuzaki-char-api`,
  `omuzaki-face-api` and `omuzaki-doc-api`.

Each crate brings its `src/`, and `omuzaki-face-api` also brings its `library/`, the expression table it compiles in.
Upstream's manifest is kept as `Cargo.toml.orig`. The renderer's shader notices (`src/shader/NOTICES.md` upstream:
the ACES constants `post_resolve.wgsl` copies from three.js, under three.js's MIT license) are kept as `NOTICES.txt`,
a plain-text name. Not vendored:

- upstream's tests, benches and examples, and `omuzaki-rig`'s `src/spring/testdata/` (a three-vrm golden generator
  and its numbers, which only its tests read);
- `omuzaki-io-ops`'s `build.rs` and `data/`;
- the other crates of the workspace, `omuzaki-stage` among them. The stage is the frame loop. It brings 39 crates, most
  of the 36.8 MiB it adds, and vulpine-gpui-scene3d-gltf-vrm writes its own loop in its place
  (`libs/gpui/gpui-scene3d-gltf-vrm/src/vrm_scene/stage.rs`).

## What changed

- **The manifests.** Each `Cargo.toml` is upstream's, normalized:
  - the workspace's fields are written out, and the siblings are named by their vendored folders;
  - `rust-version` is 1.97, because the code builds unchanged on the library's 1.98.1 (upstream asks for 1.99);
  - dev-dependencies, build-dependencies, benches, lints and metadata are dropped;
  - wgpu is pinned to the library's `=30.0.1` with the library's features (`std`, `metal`, `wgsl`), so there is one wgpu
    in the graph and no other backend's packages.
- **`omuzaki-io-ops`, trimmed.** It keeps only what `prepare::avatar::to_avatar` reaches: the `prepare` module and four
  of the `convert` modules (`bones`, `colour`, `material`, `texture`). The ops, gather, fit, limits and messages are
  dropped, and with them nine API crates and their packages (the l10n stack, the library's signatures, the tray's
  connector): the untrimmed closure is 24 crates. `omuzaki-vulpine.patch` is the whole source change against upstream,
  three files and 95 lines:
  - `src/lib.rs` declares the two kept modules by hand. Upstream generated them with `build.rs`.
  - `src/convert/mod.rs` lists the four kept conversions.
  - `src/prepare/avatar/mod.rs` drops one re-export that only the removed gather used.

## Checks

The upstream bytes are not judged by the repo's Rust checks:

- the library's `[workspace]` (`libs/gpui/gpui-library/Cargo.toml`) excludes `libs/gpui/vendor`, so the kit's clippy and
  tests never take these crates as members;
- `cargo fmt` formats the library's workspace only.

Upstream is not rustfmt-formatted, so an edit here goes into the patch, applied to the upstream copy, rather than
through a formatter.
