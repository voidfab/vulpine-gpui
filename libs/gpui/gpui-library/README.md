# The GPUI library workspace

The Cargo workspace root of the vulpine-gpui crates: one lockfile, one gpui-fast pin and one `[patch.crates-io]` table
over every member, with no package of its own. The members stay in their own folders beside this one
(`../gpui-<name>`) and name it in `package.workspace`; the vendored upstream crates (`../vendor`) are path
dependencies, never members, so the workspace's lints and tests never judge upstream's code.

## Layers

A member depends only on its own layer or the ones below it:

| layer | members |
|---|---|
| motion | `gpui-motion`, `gpui-music`, `gpui-audio-io`, `gpui-cues` (no GPUI) |
| engine | `gpui-surface` |
| renderers | `gpui-scene3d`, `gpui-scene3d-gltf-vrm`, `gpui-scene3d-live2d`, `gpui-scene3d-three` |
| looks | `gpui-looks`, `gpui-orb-styles` |
| components | `gpui-components`, `gpui-charts`, `gpui-cards`, `gpui-convo-panel`, `gpui-panel-kit`, `gpui-episode` |
| components, on the kit | `gpui-scene3d-scenes`, `gpui-mac-shell`, `gpui-gate` (dev-only) |

## Build and test

```sh
cargo build --manifest-path libs/gpui/gpui-library/Cargo.toml --workspace
cargo test --manifest-path libs/gpui/gpui-library/Cargo.toml --workspace
cargo clippy --manifest-path libs/gpui/gpui-library/Cargo.toml --workspace --all-targets -- -D warnings
```

`cargo <cmd> --manifest-path libs/gpui/<member>/Cargo.toml` works too: Cargo finds this root from the member. Never run
`cargo test --workspace --all-features` here: it turns on vulpine-gpui-gate's `kit` feature inside the kit's own test
build, so the kit links twice and every headless app panics.

The toolchain is pinned in `rust-toolchain.toml` (Rust 1.98.1, with rustfmt and clippy).

## Moving the GPUI pin

The `[patch.crates-io]` table in `Cargo.toml` points every gpui-fast crate at one revision of the
[gpui-fast](https://github.com/voidfab/gpui-fast) fork. Cargo applies a `[patch]` only from the root of the workspace
it builds, so an application that takes these crates repeats the same table at its own root. To move the pin, change
the `rev` on every line at once, run `cargo update -p gpui-fast`, and build and test the workspace.
