# vulpine-gpui-convo-panel: the conversation panel as a GPUI component

The conversation panel shared by a macOS conversation window and an iOS app. A member of the GPUI library workspace, in
its components layer: GPUI alone (not the kit), no vulpine type and no protocol, and it builds for macOS and
`aarch64-apple-ios-sim`.

## The two halves

It mirrors a web voice UI's split of a view-model package and a view package:

- **The view-model** (`libs/gpui/gpui-convo-panel/src/model.rs`, `libs/gpui/gpui-convo-panel/src/blocks.rs`): a
  `Transcript` of entries (a turn, a divider, a notice), each turn with the user's line (`Hearing`, `Sending` or
  `Settled`), its tool chips, the reply (its state, a voice badge, its words cut into paragraph, heading, list item and
  code blocks), cards as already-typed blocks (`Text`, `Facts`, `Table`, `Bars`, and `Line`, `Links` and `Picture`) and
  a question asked back; the input row's `Input` (read only with its reason, or open with a draft); and `PanelEvent`,
  the panel's own events, which `Transcript::apply` reduces. Plain data: an app maps its own events into it.
- **The view** (`libs/gpui/gpui-convo-panel/src/view.rs`, `libs/gpui/gpui-convo-panel/src/panel.rs`): each piece as a
  labeled GPUI element (an id, a role and a stable name on every node; live words in the value or the description) drawn
  with a `Tokens`, the app's tokens (colors, two families, three sizes, the bubble radius and the turn gap); and
  `ConvoPanel`, the whole panel as one view (a header with the listening light, the transcript that scrolls to its
  newest turn, the input row at the foot), whose Send is a callback and whose text field is the app's own view. A
  finished reply shows Play when the host lists its turn key in `set_replayable` and wired `on_replay` (the host keeps
  the audio; the panel only asks for it again). A host that publishes to assistive technology itself (a window that
  builds no accessibility tree of its own) wires `on_placed` (`libs/gpui/gpui-convo-panel/src/place.rs`): the panel
  records each readable or pressable piece's id, role, name, words and frame while it draws, hands the list over when
  it changed, and `reveal` scrolls a piece out of the transcript's sight into it. Without the hook nothing is recorded.
  A card's link row with an address is pressable only when the host wired `on_open_link`: a press hands the host the
  address and the host decides whether to open it (the phone opens a `page.v1` page's registry address in the system
  browser and nothing else); `view::card_opening` is `view::card` with that opener.

**Inline Markdown** (`libs/gpui/gpui-convo-panel/src/inline.rs`): a paragraph's, a heading's or a list item's **bold**,
_italic_, ~~strike~~, inline code and links are read by `inline::parse` (our own reader, no dependency; an unclosed mark
stays literal until its closer streams in) and drawn by `view::text_block` as one styled text: code in the mono family
on the card's ground, links in the running accent and underlined, opening in the browser on a click (http, https and
mailto only). Emphasis is matched as CommonMark matches it (two marks may close on one run), except that a closing run
ending the text and shorter than its opener waits for more. The node publishes the words without the marks.
`view::text_block_read` takes the `inline::Runs` the host keeps (the macOS window builds them again only when its words
change); `view::text_block` builds them on every render (the phone panel and the site stage). The GPUI half
(`libs/gpui/gpui-convo-panel/src/inline_runs.rs`) is ported from mdhtml2gpui (AnswerDotAI, Apache-2.0). The reply's own
text, what is spoken, is never changed.

**Pictures** (`libs/gpui/gpui-convo-panel/src/pictures.rs`, with the view): a `Picture` block names its pixels by a key
(the host's content hash) and carries none, so a card never changes when they arrive. The host fetches the bytes its own
way, decodes them off the UI thread with `pictures::decode` (the longest edge cut to `EDGE_MAX`, 1,280 pixels; the
decode's allocation capped), and puts them in the store on the UI thread (`pictures::put`, or `fail` with the words to
show), which draws the windows again. The store keeps the newest twelve and releases an evicted picture's GPU image.
Until then the block shows its words.

The view is the crate's default feature, `view`. With `default-features = false` the crate is the view-model alone and
depends on nothing, as a web view-model builds without React: a host on another toolkit (a terminal, a
test, a web view) reduces the same `PanelEvent`s. `cargo check -p vulpine-gpui-convo-panel --no-default-features`
builds it that way, and `libs/gpui/gpui-convo-panel/tests/panel_draws.rs` runs only with
the view.

Three features nest, all on by default:

| feature | what it adds | what it links |
|---|---|---|
| `inline` | the GPUI half of the inline Markdown (`inline::runs`, `inline::styled`, `InlineLook`) | GPUI |
| `view` | the panel (`ConvoPanel`, `view`, `look`, `pictures`), its header without a mark | `inline`, `image` |
| `mark` | the header's animated mark (`mark`, `ConvoPanel::with_mark`, `load_mark`, `mark_view`) | `view`, vulpine-gpui-surface's vector player |

A host that wants only the Markdown names `default-features = false, features = ["inline"]` and links no panel and no
vector player. The check step builds `inline` alone and `view` alone too.

**A theme file** (feature `serde`, off by default): `Tokens::from_theme_json` reads the token file the Mac's windows
read (`color`, `conversation`, `font` and `space`, `#rrggbb` colors; `libs/gpui/gpui-convo-panel/src/look_file.rs` lists
the keys) into a `Tokens`. A key the file leaves out keeps `Tokens::slate()`'s value; a value the panel cannot draw
refuses the whole file with that key's name (`ThemeFileError`). It links serde_json, already in GPUI's graph. The
crate's own tests take it through a dev-dependency on the crate itself, so the default test step runs them.

**The Conversation Seam** (`libs/gpui/gpui-convo-panel/src/seam/`): the seam from the thinking-orbs megafork (MIT; its
notice is `libs/gpui/gpui-convo-panel/LICENSE-thinking-orbs-mega`), a field of dots with two bodies: your voice lights
the inside (an orb, a helix or a cube), the reply walks the outside (a closed trefoil, or the first generation's globe)
as a wave, and the model's work opens a rift and winds rails. The geometry (`seam::field`, `seam::knot`, `seam::knobs`:
every knob by name, its phase defaults and its bindings to a bus reading) is std only and seeded, so the same steps draw
the same frames; `seam::SeamView` is the live view (no frame at rest, one still under Reduce Motion, a hidden host
pauses it) and `seam::board` the read-only board a settings window shows (each phase as a still beside its knobs). The
conversation window shows the view under its header with Labs.

## Who uses it

- **The macOS window** draws its user lines, reply heads and blocks, tool chips, questions, dividers, notices and the
  read-only input row with these pieces, fed by its adapter. It keeps its own composition: the virtual list, the
  stick-to-bottom follow, the header's toggles, the jobs and the native cards. The window looks as it did.
- **The phone app** holds a `ConvoPanel` on its Talk screen, restyled live through
  `set_look` when the appearance or the Dynamic Type size changes; its adapter (over the shared edge below) replays the
  recorded rig fixtures with the launch argument `--demo`, and its own soft-keyboard field sits in the input row. A
  user's `Documents/theme.json` draws the phone's panel through the `serde` feature.
- **The app edge**: the gateway's `ServerEvent`s mapped into `PanelEvent`s and a rendered card's body into the panel's
  typed blocks, and a tool's chip words, once for every host. It takes this crate without its default features (the
  view-model alone), so the vulpine side stays out of the library.

A new host maps its events into `PanelEvent`s (or builds the pieces from a reducer it has), fills a `Tokens` (or takes
`Tokens::slate()`, the conversation window's slate tokens) and opens a `ConvoPanel` or composes the pieces itself.

## Run and test

- `cargo clippy -p vulpine-gpui-convo-panel --all-targets` and `cargo test -p vulpine-gpui-convo-panel`: the lints, the
  unit and integration tests (the reducer in `libs/gpui/gpui-convo-panel/tests/transcript.rs`, the whole panel laid out in GPUI's
  headless test context at a phone's size and a window's in `libs/gpui/gpui-convo-panel/tests/panel_draws.rs`); the crate also builds for the iOS simulator.
- The crate keeps to the library rules: no application dependency, nothing reached outside its folder, and only
  MIT/Apache-compatible packages in its graph.

## License

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), and Apache-2.0 alone for the inline runs (`src/inline_runs.rs`;
`LICENSE-mdhtml2gpui`). Code ported from other projects keeps its notice beside the crate (`LICENSE-mdhtml2gpui`,
`LICENSE-thinking-orbs-mega`).
