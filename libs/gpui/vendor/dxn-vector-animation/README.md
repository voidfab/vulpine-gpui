# dXn.VectorAnimation, vendored for vulpine-gpui-surface's vector player

The folders here are three crates of dXn.VectorAnimation (dXn contributors, MIT OR Apache-2.0: `LICENSE-MIT` and
`LICENSE-APACHE` are the workspace's, kept beside them): the scene model (`dxn_vector_animation`) and its Lottie /
dotLottie and animated-SVG importers (`dxn_vector_animation_lottie`, `dxn_vector_animation_svg`). The project is not on
crates.io, so the crates are in git here. vulpine-gpui-surface's `vector` feature links them by path for
`vulpine_gpui_surface::vector::VectorPlayer` (`libs/gpui/gpui-surface/src/vector.rs`), which maps the scene's display
list onto GPUI's `PathBuilder`.

Upstream: https://github.com/dXnSix/dXn.VectorAnimation (MIT OR Apache-2.0).

## Where the bytes come from

The source is `dXn.VectorAnimation-main.zip`, a source archive of upstream's repository (zip sha256
`87ba7dba057500e77697e38d03e152b612ec58ecbc34920106cd9c1c3b3ee30a`, commit b73531cbac). `UPSTREAM.sha256` gives the
sha256 of every upstream file taken (37 files, under the names they have here). Each crate brings its `src/` unchanged;
upstream's manifest is kept as `Cargo.toml.orig`. Not vendored: upstream's tests, the renderer
(`dxn_vector_animation_render`, tiny-skia), the CLI, the NSH player and its check tool, the website and the examples.

## What changed

Only the manifests. Each `Cargo.toml` is upstream's, normalized: the workspace's fields written out; the siblings
named by their vendored folders; `base64` at 0.22 and `roxmltree` at 0.21.1, the versions the GPUI library's lock
already holds (the APIs used are the same); lints, dev-dependencies and metadata dropped. The code builds unchanged
on the GPUI toolchain (1.98.1; upstream asks for 1.99 in its toolchain file and 1.97 as its MSRV, edition 2024).

## What the player leaves out

GPUI paint has no masks, blend modes or layer filters, so a scene's masks and mattes draw unmasked, blends draw
normal, shadows, blurs and color effects are dropped, clips are not applied, gradients draw as the mean of their
stops, and pattern fills, images and text spans are skipped (a text span needs a font path GPUI's text system does
not hand out as an outline). A dash offset is not applied (GPUI's stroke takes none), a dash pattern under half a
pixel a period or with more than 10,000 periods along its stroke draws solid, and a shape with a point past a finite
32-bit float is not drawn. `vulpine_gpui_surface::vector::draws_counted` counts each of them per frame.

## What the player adds to the limits

The scene's own count reads a star's or polygon's points only when they are a constant. vulpine-gpui-surface also counts an
animated one at the largest value its keyframes reach, Bézier overshoot included, and refuses the file when those
points pass `max_path_points` (an animated `pt` from 5 to a billion would otherwise outline a billion points a frame).
Marks (the conversation panel's badge, a card's reading line) are read within `vulpine_gpui_surface::vector::mark_limits`:
512 KiB, 2,000 nodes, 50,000 keyframes, 32 levels, 50,000 path points, 60 s.
