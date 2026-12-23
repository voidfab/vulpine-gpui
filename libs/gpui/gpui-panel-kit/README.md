# vulpine-gpui-panel-kit: a panel as one folder

A panel contract (the panel half of Vulpine's creator kit, which lets a person add a page of their own to the
gateway app): a panel a person adds to a GPUI host window as **one folder**, with no edit to the
host's source. GPUI alone, no vulpine type.

- `Manifest` and `Feed` (std only): the panel's id, its sidebar word, its header line and the named JSON feeds it
  reads; `Manifest::problems` names every broken rule.
- `Panel` (feature `view`, on by default): the manifest and two functions, `render` (the GPUI view) and `words`
  (every word it draws), over an `Input` of the feeds, the host's `Tones` and `Fonts`, the clock and reduced motion.
- `Fold` and `Folds` (feature `view`): a folding section whose open or closed choice the host keeps (the Admin: per
  page, as its own pages' sections; `Input::new`: on the thread, in memory). `probe` (feature `probe`): where a
  panel's parts land, for a host's gate; nothing without the feature.
- `Links` (feature `view`): the host's other pages, for a panel's read-only jump (`input.links()`: `offers(page)`, then
  `open(page, Some(row), cx)`; the Admin opens its page with that row chosen, a machine's on Fleet). It only moves the
  view. `Input::new` brings `NoLinks`, which offers none, so a gallery draws no jump.
- `parts` (feature `view`): a panel's chrome, so every creator page draws one card corner and one spelling of each
  piece: `card` (the host's card: 8 px corner, the sunken tone inside the edge, `CARD_RADIUS`; `card_of` for a card in
  another role), `eyebrow` (the small mono heading), `status_row` (an eyebrow at each end), `stale_line` (a warning
  under the heading, such as a failed read), `figure` and `hero` (the page's one large number and the line that reads
  it) and `with_alpha` (a tone washed to an alpha). The showcase's Controls page draws them (`part-panel-chrome`).
- `discover` (std only): a host's build script turns every folder under a root that holds `panel.rs` into one registry
  file it includes. A folder whose name starts with `_` is skipped; a broken folder stops the build with its rule.

- `process` (feature `process`, on by default; its GPUI half `ProcessPanel` with `view`): a panel that is a separate
  program in any language, a folder with `panel.json`, spoken to in JSON lines (protocol 1, after pi-gpui's app plugins,
  MIT: `LICENSE-pi-gpui`). Nothing runs until the person trusts it (by a fingerprint of `panel.json` and the folder
  files its `run` names with `./`; not the files those import nor an interpreter found on PATH); it runs in its own
  process group with PATH, HOME, LANG and TMPDIR only and, on macOS, without the host's privacy grants; it stops when
  its page closes, a crash becomes one notice, nothing paints at rest. Unix only.

**Boundary.** On macOS a process panel's program runs inside a Seatbelt profile made from its manifest
(`process::sandbox`): it reads its own folder, a temp folder of its own and the system's libraries, writes only the
temp folder, reaches the network only when the manifest asks and the person grants it, and never sees the home folder.
Where there is no sandbox, nothing starts. Trusting a panel still trusts its whole folder, the files it imports and its
interpreter.

The first host is the Admin of Vulpine Gateway.app; its process panels come from the user's panels folder (a Python
script).

    cargo test --manifest-path libs/gpui/gpui-panel-kit/Cargo.toml

## Plot a reading

`plots` (feature `view`) draws observations supplied by the caller. Use `traces`
for time spans and events, `distributions` for samples on a common scale,
`summaries` for partitions and small meters, and `indicators` for discrete
states. `Network`, `RadarScope`, `Radial`, `matrix` and `funnel` provide
specialized layouts. None of these choose a feed, infer a unit or start a timer.

For example, inside a panel's render function, given the last read's `stale`
flag and the two measured counts:

```rust
use vulpine_gpui_panel_kit::plots::summaries::ReadingBoard;

let tones = input.tones;
let mut board = ReadingBoard::new(tones, input.plot_time(stale), window, app);
let strip = board.ribbon("results", &[(passed, tones.good), (failed, tones.bad)]);
```

Keep the ID and category order stable between renders. Include zeroes to keep
their places; leave out the entire plot when there is no reading. Name the
containing group and show the actual counts in its text, even during motion.
`plot_time` returns `None` for a stale reading or reduced motion. A host that
does not supply an animation clock gets the same settled picture.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`). Code ported from other projects keeps its notice beside the crate
(`LICENSE-gpui-jig`, `LICENSE-pi-gpui`).
