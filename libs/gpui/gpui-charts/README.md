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

## Live data

- For a rolling trace, feed `chart::live::LiveLine` once per reading. Use a `min_span` in the data's units so
  small differences do not fill the chart. Step with elapsed milliseconds, request another frame only while
  moving, and set `reduce_motion` to land directly. The tip and margins ease; history remains measured.
  Admin's Performance page uses the playback endpoint rather than summing overlapping stage durations.
- For long series, keep the observation clock running across absent readings. Call `Stream::push_after_gap`
  on the next measured value. `chart::interact_plot::InteractivePlot` draws separate runs, sharing the same
  two-extrema budget per bucket. Inspection still treats those runs as one series.
- Give each plot a stable ID, an accessible name and value, and a formatter including units. Tab to the plot,
  use Left/Right or Home/End for readings, Up/Down to zoom and Escape to cancel a drag or reset. Point, pinch,
  Command/Control-scroll or drag for the same inspection. In short table rows the magnifier sits outside the
  cell and queries the source at its own resolution.

## Run and test

- `cargo run --manifest-path libs/gpui/gpui-charts/Cargo.toml --example chart-gallery` opens the chart gallery
  (`-- --panels` for the two sample panels in `chart::inspo`, short for inspiration: panels drawn after design
  references; `-- --live-turn` for the live turn charts, `chart::live_turn`, a fixture turn every 2.5 s);
  `--example voice-contour` and `--features dash --example dash-gallery` the others.
- The native gate runs `chart_kit_gate` and `voice_contour_gate` against `libs/gpui/gpui-charts/tests/visual/kit-charts`
  and `libs/gpui/gpui-charts/tests/visual/voice-contour`.

The card grid's packer follows polterware-ui (`LICENSE-polterware-ui`), the seat flights fibo (`LICENSE-fibo`), the
chart glide Ely GPUI Components (`LICENSE-ely`). The live turn charts: the live line follows liveline
(`LICENSE-liveline`), the level meter flupmix (`LICENSE-flupmix`), the row diagnostics and the waterfall's cascade
generativecharts (`LICENSE-generativecharts`), the replay strata-arch (`LICENSE-strata-arch`) and the flow graph
shard (`LICENSE-shard`), both MIT OR Apache-2.0 and taken under MIT; the binned strip re-derives smelt's trajectory
overview (Apache-2.0, `LICENSE-smelt`) and the chart lint follows tufte-viz's rules (MIT, `LICENSE-tufte-viz`); the
trend badge is gpui-task-manager's technique only (AGPL-3.0, no code).

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), and Apache-2.0 alone for the dashboard grid
(`src/dashboard_grid.rs` and its tests; `LICENSE-polterware-ui`). Code ported from other projects keeps its notice
beside the crate (`LICENSE-ely`, `LICENSE-fibo`, `LICENSE-polterware-ui`, `LICENSE-liveline`, `LICENSE-flupmix`,
`LICENSE-generativecharts`, `LICENSE-shard`, `LICENSE-sinapsi`, `LICENSE-smelt`, `LICENSE-strata-arch`,
`LICENSE-tufte-viz`).
