# The GPUI libraries' vendored crates

The GPUI libraries' one vendor folder: upstream crates that are not on crates.io, kept here unchanged (or with one
recorded trim) and taken by path by the libraries that need them. They sit in one folder
so no library reaches into another library's folder for them.

| folder | upstream | license | taken by |
|---|---|---|---|
| [`omuzaki/`](omuzaki/README.md) | Dazsel's omuzaki, fifteen crates of a VRM engine, one trim | MIT OR Apache-2.0 | vulpine-gpui-scene3d-gltf-vrm (`vrm`) |
| [`aria/`](aria/README.md) | A.R.I.A's model core and three files of aria-core | MIT | vulpine-gpui-scene3d-live2d |
| [`dxn-vector-animation/`](dxn-vector-animation/README.md) | dXn.VectorAnimation's scene model and importers | MIT OR Apache-2.0 | vulpine-gpui-surface (`vector`) |

- Each folder keeps its upstream license files, an `UPSTREAM.sha256` of every upstream file and a README that says
  where the bytes come from and how to change them. Newer bytes come only after a fresh license read.
- The crates are path dependencies and never members.
- The bytes stay upstream's: a change to a vendored crate goes into its folder's recorded patch, never into its files.
  These crates' licenses are judged with the library that takes them, and their non-test Rust names nothing of this
  repository and reaches no path outside this folder.
