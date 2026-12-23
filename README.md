# vulpine-gpui

Visual libraries for [GPUI]: an engine, renderers, looks, components and motion, built for Vulpine (a self-hosted voice
assistant) and usable without it. One Cargo workspace, one lockfile, one GPUI pin.

![One chart dashboard drawn in six looks (flat, dither, dot matrix, CRT, pixel, ASCII) above ten orb styles from vulpine-gpui-orb-styles](media/looks-and-orbs.png)

This is the first iteration. It builds on macOS with Metal; several crates also build for iOS. GPUI comes from the
[gpui-fast](https://github.com/voidfab/gpui-fast) fork at one pinned revision.

## Add it to a project

The crates are not on crates.io yet; take them from git. Cargo reads a `[patch]` table only from the root of the
workspace it builds, so your workspace root must carry the same GPUI pin as this one. Without it Cargo resolves the
published gpui-fast, and the crates fail to build on the fork's APIs (the backdrop blur, smoothed quads, a hidden
window's held display link).

```toml
[dependencies]
vulpine-gpui-components = { git = "https://github.com/voidfab/vulpine-gpui" }

[patch.crates-io]
gpui-fast = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
gpui-fast-apple = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
gpui-fast-ios = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
gpui-fast-linux = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
gpui-fast-macos = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
gpui-fast-macros = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
gpui-fast-platform = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
gpui-fast-web = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
gpui-fast-wgpu = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
gpui-fast-windows = { git = "https://github.com/voidfab/gpui-fast", rev = "841167883bd7be1ea70507d5ed3621168b9e8593" }
```

The toolchain is Rust 1.98.1 (`rust-toolchain.toml` at the root pins it, with rustfmt and clippy); the fork needs
1.98 or newer. macOS is the platform: the drawing crates need Metal.

Pin the git dependency to a commit (`rev = "<commit>"`) so a later push to this repository does not change your build.
[CHANGELOG.md](CHANGELOG.md) says what each update adds and what it asks of your code.
vulpine-gpui-scene3d-three also pulls [voidfab/three-rs](https://github.com/voidfab/three-rs) from git, at a pinned
revision, behind its `three` feature.

**GPUI itself.** The crates name GPUI as `gpui`, the gpui-fast package renamed:

```toml
gpui = { package = "gpui-fast", version = "=0.1.17" }
```

With the `[patch]` table above that resolves to the fork. Or take the one the kit links, re-exported as
`vulpine_gpui_components::gpui` (with `gpui_platform` and `gpui_component` beside it).

**The fork.** gpui-fast is a fork of Zed's GPUI published on crates.io; voidfab/gpui-fast adds commits on top of it: a
display link that idles when nothing moves, two list fixes, an in-frame GPU painter, wide-gamut output, a backdrop
blur, half-float surfaces, continuous corners, a wake for hidden windows and an offscreen read-back (behind a
feature). The library builds only on that fork: there is no build against Zed's own GPUI.

**The kit** is vulpine-gpui-components: theme tokens, controls that carry their accessibility names, and the windows'
building blocks. A window with one of its components:

```rust
use vulpine_gpui_components::elements;
use vulpine_gpui_components::gpui::{
    div, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render, Styled,
    Window, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::theme::Tone;

struct Hello;

impl Render for Hello {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(24.0))
            .child(elements::status("link", "Link", "online", Tone::Ok))
            .child(elements::button("hello", "Say hello", "Hello"))
    }
}

fn main() {
    vulpine_gpui_components::gpui_platform::application().run(|cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        let bounds = Bounds::centered(None, size(px(360.0), px(160.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            let hello = cx.new(|_| Hello);
            cx.new(|cx| Root::new(hello, window, cx))
        })
        .expect("a window opens");
        cx.activate(true);
    });
}
```

The `close::install` line is vulpine-gpui-mac-shell's (add that crate beside the kit): it frees a closed window at
once, where AppKit would otherwise keep it, its view and its Metal layer until the app's next event.

It is the kit's `hello` example. To see more, run the galleries from a clone:

```sh
cargo run --manifest-path libs/gpui/gpui-components/Cargo.toml --example hello
cargo run --manifest-path libs/gpui/gpui-components/Cargo.toml --example kit-gallery
cargo run --manifest-path libs/gpui/gpui-charts/Cargo.toml --example chart-gallery
```

[GPUI]: https://www.gpui.rs

## Crates

One picture per crate family:

![Six tiles, one per crate family: the Mercury orb from vulpine-gpui-orb-styles, the echo pass over a hypercube orb from vulpine-gpui-looks, a fox drawn in light strands from vulpine-gpui-scene3d-scenes, a dashboard in the dot-matrix look from vulpine-gpui-charts, forecast and heat-grid cards from vulpine-gpui-cards, and a wire landscape under stars from vulpine-gpui-scene3d-three](media/crate-families.png)

| crate | what it is |
|---|---|
| `vulpine-gpui-motion` | analytic springs with velocity hand-off, CSS easings, keyframes and reduce-motion, with no toolkit |
| `vulpine-gpui-music` | generated music rendered offline: filters, reverbs, a limiter, oscillators, drums and genre patches |
| `vulpine-gpui-audio-io` | WAV in and out and the ITU-R BS.1770 loudness meter, on std alone |
| `vulpine-gpui-cues` | themed interface sounds as data, rendered offline |
| `vulpine-gpui-surface` | the engine: a Metal composition surface on GPUI, a shared wgpu device, a frame producer and color output |
| `vulpine-gpui-scene3d` | the renderers' core: a model's rig posed on the CPU, framing, and the avatar and 2D-puppet traits |
| `vulpine-gpui-scene3d-gltf-vrm` | the glTF and VRM loader and its scenes |
| `vulpine-gpui-scene3d-live2d` | a Live2D loader and 2D puppet on an MIT model core (no Cubism code) |
| `vulpine-gpui-scene3d-three` | scenes on three-rs (a Rust port of three.js) drawn on the engine's device, with scripted scenes |
| `vulpine-gpui-looks` | post passes and looks over any GPUI subtree: dither, ASCII, CRT, dot matrix, pixel, wide-gamut HDR, bloom, palettes |
| `vulpine-gpui-orb-styles` | voice-orb styles as data: WGSL fragments with a param schema and per-state presets |
| `vulpine-gpui-components` | the component kit ("the kit" in these READMEs): theme tokens, labeled accessible nodes, controls, tables, cards and 3D views |
| `vulpine-gpui-charts` | charts and dashboards painted in every look |
| `vulpine-gpui-cards` | cards with looks, materials, lit pictures, a border beam and an entrance |
| `vulpine-gpui-convo-panel` | a conversation panel: a protocol-neutral view-model and its view, for macOS and iOS |
| `vulpine-gpui-episode` | a player for short branching episodes: a folder of data (a manifest, an ink story, glTF scenes) played on three-rs |
| `vulpine-gpui-panel-kit` | a panel contract: one folder per panel, registered by a build script |
| `vulpine-gpui-scene3d-scenes` | ready 3D scenes: filaments, lattices, Chladni figures, a starfield, a spectrogram, a ripple field |
| `vulpine-gpui-mac-shell` | a macOS app shell: AppKit helpers, a menu-bar app, hot keys, an overlay panel, a web panel |
| `vulpine-gpui-gate` | proof tools, dev-only: a headless Metal gate against blessed baselines, a capture kit for stills and reels |

Each crate's folder is `libs/gpui/gpui-<name>` (its package is `vulpine-gpui-<name>`) and has its own README; the
workspace root is `libs/gpui/gpui-library`, and `libs/gpui/vendor` holds the vendored upstream crates, each with its
upstream URL and license.

## Words the crate READMEs use

The crates were built for Vulpine, and their READMEs name the places in it where a crate is used. None of those places
is in this repository; read each as an example of a host app.

- **The kit** is vulpine-gpui-components.
- **Vulpine's windows and apps:** the orb window (the voice orb) and the conversation window (the transcript and its
  cards) of the Mac app, Glyph; the fox window (a 3D fox avatar); the gateway app and its Admin; the phone app;
  Vigil, the web frontend.
- **Vulpine's wire shapes:** card.v1 (a card the assistant shows), chart.v1 (a chart block in a card) and decision.v1
  (typed questions in, typed answers out; a `noul` is one answer, a 0 to 1 reading of one proposition). A crate that
  takes data in one of these shapes links none of Vulpine's code.
- **The model** is the language model or agent behind the assistant; a view that shows "the model's work" draws what a
  host reports about it.
- **The megafork** is voidfab/orbs, a fork of thinking-orbs (MIT) that gathers several orb projects; the orb styles and
  the conversation panel port looks from it.
- **Meshy** is a text-to-3D service. vulpine-gpui-scene3d-gltf-vrm's `meshy` module and feature are named for it: they
  were first built to show its GLB exports, and they read any GLB within the reader's bounds.
- **The showcase** is Vulpine's gallery app: a window of tiles, one for each look, scene or control in these crates.
- **The showdown** was a side-by-side measurement of UI toolkits (frame rate, wakeups, accessibility) run before these
  crates were written; a comment that cites it gives the number it measured.
- **Labs** marks an experimental look, offered after the everyday ones.
- **Inspo** (in vulpine-gpui-charts' `chart::inspo` and `InspoPanels`) is short for inspiration: sample panels drawn
  after design references.

## Build and test

```sh
cargo build --manifest-path libs/gpui/gpui-library/Cargo.toml --workspace
cargo test --manifest-path libs/gpui/gpui-library/Cargo.toml --workspace
```

That run skips the episode crate's `story` and `player` tests, which need its `ink-source` feature;
`libs/gpui/gpui-episode/README.md` gives the command that runs them.

Tests that draw use the Metal headless renderer and need no display. A few tests open real windows: they need a
logged-in macOS session. The ones that also need a screen that draws (`draw_occluded`, `surface3d_producer` and the gate's
own targets) are left out of `cargo test` and run by name.

## License

Dual-licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option; each crate's folder
carries both texts, so a crate is complete on its own. Code ported from other projects keeps its notice in a
`LICENSE-<project>` file beside the crate that carries it; those notices apply whichever of the two licenses a user
chooses. Seven crates carry files ported from Apache-2.0 code that stay under that license alone, so their expression
is `(MIT OR Apache-2.0) AND Apache-2.0`: vulpine-gpui-charts (the dashboard grid), vulpine-gpui-components (the knob
and the spectrum), vulpine-gpui-convo-panel (the inline runs), vulpine-gpui-looks (the seed palette and the liquid
metal), vulpine-gpui-motion (the water, the koi and the ghost pointer), vulpine-gpui-orb-styles (the backdrops) and
vulpine-gpui-surface (the native view). Each names the files in its manifest.

The tree also redistributes, each with its own notice beside it:

- **Fonts under the SIL Open Font License 1.1 (OFL-1.1):** Inter and JetBrains Mono (`libs/gpui/gpui-cards/fonts`) and
  IBM Plex Mono (`libs/gpui/gpui-looks/fonts`).
- **A model under CC-BY-4.0:** the Khronos sample fox (`libs/gpui/gpui-scene3d-gltf-vrm/tests/fixtures/fox`: the model
  CC0, its rig and animation CC-BY 4.0), a test fixture.
- **Public-domain map data:** Natural Earth's land outlines, through world-atlas (ISC), for the planet pass
  (`libs/gpui/gpui-looks/LICENSE-horizon`).
- **0BSD code:** audio-borealis's voice envelope and aura (`libs/gpui/gpui-motion/LICENSE-audio-borealis` and
  `libs/gpui/gpui-looks/LICENSE-audio-borealis`).
- **Public-domain code:** Freeverb's reverb (`libs/gpui/gpui-music/NOTICE-freeverb`) and Timothy Lottes's CRT filter
  (vulpine-gpui-looks' CRT beam, as WickedEngine carries it under MIT, `libs/gpui/gpui-looks/LICENSE-wickedengine`;
  the source names both in `libs/gpui/gpui-looks/src/crt.rs`).
- **MIT shader ports:** FSR1 (AMD) through @pmndrs/upscaler
  (`libs/gpui/gpui-components/src/view3d/LICENSE.upscaler.txt`, beside its files) and cymatrox's grain dynamics
  (`libs/gpui/gpui-scene3d-scenes/LICENSE-cymatrox`, and `libs/gpui/gpui-orb-styles/LICENSE-cymatrox` for the orb's
  sand).
- **Lens prescriptions:** the three `.lens` files (`libs/gpui/gpui-looks/src/passes/flare/`) are typed from US patents
  1,849,681, 1,998,704 and 4,621,909; their apertures are our own estimates (`lenses.py` beside them).
- **Vendored crates:** A.R.I.A's model core (MIT), dXn.VectorAnimation and omuzaki (MIT OR Apache-2.0), under
  `libs/gpui/vendor`.

One dependency is outside the MIT/Apache set: `option-ext` 0.2.0 (MPL-2.0), used unmodified through `dirs-sys`.
