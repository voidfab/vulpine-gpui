# vulpine-gpui-charts: the GPUI library's charts and dashboards

Charts and dashboard parts on the kit (`libs/gpui/gpui-components`), in the components layer of the GPUI library
(`libs/gpui/gpui-library`). Numbers, words and colors go in; nothing about what they mean, and no vulpine type. Every
chart paints through the kit's looks (flat, dither, dot matrix, CRT, pixel, ASCII) in the kit's tokens and is a labeled
node.

| module | what |
|---|---|
| `chart` | small CPU charts at Admin sizes (spark, bars, heat, gauges, a treemap, radar, pips, the hex charts, the budget lanes), each painted in every look; `chart::gallery::ChartGallery` draws them all |
| `plot` | a small line plot (lines, guides, marked points) and its live stream |
| `tile` | stat tiles and gauge tiles, the top row of a dashboard |
| `dash` (behind its own Cargo feature) | the dashboard cards (`DashCard` over a `DashBody`) and their motion |
| `dashboard_grid`, `seats` (feature `dashboard-grid`) | a drag-reorder card grid whose cards glide to new places, and where each keyed element was last drawn |
| `contour` | a live voice contour (pitch and level) in three looks, and a weekly card |
| `hex_voice` | the hex backdrop that rises with the speaking level |
| `look_picker` | a tile per look over one sample chart, the chosen one marked |

The shader chart (`vulpine_gpui_components::view3d::chart`) stays in the kit.

## Run and test

- `cargo run --manifest-path libs/gpui/gpui-charts/Cargo.toml --example chart-gallery` opens the chart gallery
  (`-- --panels` for the two sample panels in `chart::inspo`, short for inspiration: panels drawn after design
  references); `--example voice-contour` and `--features dash --example dash-gallery` the
  others.
- The native gate runs `chart_kit_gate` and `voice_contour_gate` against `libs/gpui/gpui-charts/tests/visual/kit-charts`
  and `libs/gpui/gpui-charts/tests/visual/voice-contour`.

The card grid's packer follows polterware-ui (`LICENSE-polterware-ui`), the seat flights fibo (`LICENSE-fibo`).

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), and Apache-2.0 alone for the dashboard grid
(`src/dashboard_grid.rs` and its tests; `LICENSE-polterware-ui`). Code ported from other projects keeps its notice
beside the crate (`LICENSE-fibo`, `LICENSE-polterware-ui`).
