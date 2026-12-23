# vulpine-gpui-cards: cards drawn in GPUI

What a card is made of and how it is lit, in GPUI on the native kit: the looks, the materials, the painters, the lit
pictures and the stage they stand on, the border beam, the entrance and the number formats, over plain look tokens and
plain numbers. A member of the GPUI library ([`libs/gpui/gpui-library`](../gpui-library/README.md)), in its components
layer beside the kit ([`libs/gpui/gpui-components`](../gpui-components/README.md)), whose GPUI it links
(`vulpine_gpui_components::gpui`), never a second copy.

No card format lives here. A card format (its frame, block drawers, view-model, gallery and stream) lives in the host
project's own crate, which draws its cards with these parts.

| module | what |
|---|---|
| `look` | Vigil's three panel looks (graphite, field kit, porcelain) as tokens (`PanelTokens`) and a few shape flags. And Fox, the Gateway app's look (vulpine-gpui-components's fox.json, held equal token by token), native only and not in `PanelLook::ALL` |
| `material` | What a card or a button is made of (flat, glass, bevel, well, neumorphic, clay, chrome), static quads painted inside its bounds, chosen beside the look |
| `paint` | the words, the chips, the state dots and the canvas shapes (circles, rings, lines, dashes, hatching), and an icon's document drawn as an image |
| `glamour`, `lit`, `staged` | The lit pictures a block's bars become where a host has a stage, the stage and the parts they are made of, the builders and the dress (see "Glamour" below) |
| `beam` | A light traveling a card's border, Libraries.dev border-beam's rotate family read from its own spec (see "The border beam" below) |
| `aperture`, `dot_field` | A share drawn still, from plain numbers and the host's colors: an iris of eight blades opened that far inside a stop ring (`aperture`, `ApertureInk`), or a grid of dots with the marked ones spread through the plain and the flagged ones between (`dot_field`, `spread`, `FieldDot`, `FieldGrid`, `FieldInk`). Each paints once and asks for no frame. Lifted from two dashboard pages, which draw them through these modules |
| `motion` | a card's entrance (`CardEntrance`, Vigil's `pnlIn`: 0.2 s, `cubic-bezier(0.2, 0.7, 0.3, 1)`) on vulpine-gpui-motion's stepper; none under reduce-motion |
| `format`, `tone`, `icons` | numbers and units as Vigil writes them (`number_parts`, `text_parts`, `format_value`, `format_delta`), the tones a look colors (`DeltaTone`, `StateTone`), and a line icon's inert SVG document (`icon_svg`) |
| `fonts` | The wasm font map (see "On wasm32" below) |

## Glamour: lit pictures on a stage

The forecast's and the heatmap's craft used to live in the conversation window. It is library parts now, and four more
blocks wear them.

| part | where | what |
|---|---|---|
| the surface | `vulpine_gpui_components::view3d::program_frame` | one WGSL fragment program drawn inside GPUI's frame: a `Program` (its source and entry points), a `Programmed` snapshot (uniform floats, data floats, clear color), `ProgramContent` for a `GpuView`, and `gpu_ms` to time a draw. The chart's in-frame content is one of its users. |
| the choreography | `vulpine_gpui_components::view3d::arrival` | `Arrival<T: Morph>`: a picture arrives once when it is first seen, moves once to a body that replaces it, then rests and asks for no frame; whole at once under Reduce Motion. `chart_frame::Reveal` is an `Arrival` of a chart. |
| the stage | `glamour::stage` | a window's pictures: one in-frame view per place, stepped by the card that draws it, the pointer's place over a lit picture, hooks for a host's frame counter and log, a hand-set clock for films and tests. |
| the lit pictures | `glamour::picture`, `glamour::shine` (`shine.wgsl`) | a ribbon (parts of a whole), a rail (steps), a comet (a value that moved) and a gauge (a share), as plain data and the program that draws them: shaded shapes with a highlight band and a fine grain, their color spilled as light on the well, an arrival behind a bright leading edge, a lift under the pointer. |
| the value tween | `glamour::tween` | a word counted from an old number to a new one at the new one's own precision, for the figures beside a picture that moves. |
| the dress | `staged` | what a stage's pictures wear for a look: the chart program's palette and tile shape (`palette`, `shape`), the lit pictures' paint (`dress`), a heat grid's height and the place a picture holds while its view opens (`placeholder`). |
| the builders | `lit` | a block's bar as a lit picture from a look and its numbers (`meter`, `segments`, `track`, `proportions`, `beacons`, `node`, `now_line`, `share_bar`), each asking the host's `Spots` for its place; `None` means the flat drawing. |

`glamour::picture` and `glamour::tween` are std only and build everywhere (wasm32 too). The stage, the program and
`staged` need the kit's `view3d` (feature `glamour`, macOS). Nothing in this crate names a protocol type or a vulpine
type.

## The border beam

`vulpine_gpui_cards::beam` is Libraries.dev border-beam's traveling beam (MIT, Copyright (c) 2026 Jakub Antalik;
`LICENSE-border-beam`): the rotate family, `sm` and `md`.

- **Spec-driven.** `fixtures/beam-spec.json` is upstream's spec byte for byte (123,195 B, kept whole);
  `BeamSpec::from_json` decodes it and every palette, opacity, stop, blur and duration comes from it.
- **The frame.** `Beam { size, theme, palette, travel, strength, .. }.paint(size, radius, t)` gives `BeamLayers`: the
  inner glow, the stroke on the 1 pt border and the bloom ring, each windowed by the traveling mask and run through
  the CSS filter matrix. `BeamLayers::shade` is its CPU twin.
- **The GPU.** Feature `beam` (macOS): `beam::gpu::paint` draws the three layers in one pass on the in-frame painter,
  its shader (`src/beam/beam.metal`) compiled after the aura's (`vulpine_gpui_looks::aura::MSL`), whose SDF, source-over, erf
  and rounded clips it calls; only the ring of strips the beam can light is drawn. `BeamView` drives it: it fades in
  (0.6 s) and travels while on, slows to a still glow after its laps, fades out (0.5 s) when off, and asks for no frame
  at rest or under Reduce Motion. `src/beam/beam.wgsl` holds the same geometry as WGSL functions.
- **Travel.** `Travel::Conic` is upstream's conic window; `Travel::ArcLength` places it by the border's arc length,
  so a tall window's beam keeps one speed down its long sides.
- **Palettes** (`Spectrum`). Colorful, mono, ocean, sunset, and Opal (the spectrum, `vulpine_gpui_orb_styles::opal`) on
  colorful's blobs.
- **Where it shows.** The conversation window's border while a reply is worked on (the header's Beam switch) and the
  Admin's Looks page (a sample card, folded at first).
- **The gate.** `libs/gpui/gpui-cards/tests/beam_gate.rs` (features `beam,reel`): rest, travel, the still glow and the exact return to the
  ground; the GPU's pixels against the twin; Reduce Motion; and, ignored and run by name, the stills, the reels and the
  cost a frame.

## On wasm32: the font map

The crate builds for `wasm32-unknown-unknown` on the kit's split (libs/gpui/gpui-components/README.md, "The two
halves"). The cards' words on macOS are CoreText's SF (`.AppleSystemUIFont`), which cannot ship, and a browser's GPUI
shapes only with loaded fonts. So on wasm32 `paint::SANS` and `paint::MONO` name the first faces of Vigil's own panel
stacks that can ship, Inter and JetBrains Mono, and `fonts::load(cx)` gives GPUI the static files in
`libs/gpui/gpui-cards/fonts` (SIL OFL 1.1, the licenses beside them): Inter 400, 500 and 600 and JetBrains Mono 400 and
600, 1,799,676 bytes, resolved by family name and weight with no system lookup.

## Build and test

A member of the GPUI library workspace (`libs/gpui/gpui-library`: its one `Cargo.lock` and `[patch]`), edition 2024,
tested by its own manifest on the GPUI toolchain (with `glamour` once more; the beam's gate with
`--features beam,reel --test beam_gate`). It keeps the library's rules: no vulpine dependency, nothing
read outside its folder, one public type per name.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). Code ported from other projects keeps its notice beside the crate
(`LICENSE-border-beam`).
