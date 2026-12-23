//! vulpine-gpui-charts: the GPUI library's charts and dashboards, beside the kit (libs/gpui/gpui-components) in the
//! components layer. Numbers, words and colors in; nothing about what they mean; no vulpine type. Every chart paints
//! through the kit's looks ([`vulpine_gpui_components::look`]: flat, dither, dot matrix, CRT, pixel, ASCII) in the
//! kit's tokens ([`vulpine_gpui_components::theme`]) and is a labeled node ([`vulpine_gpui_components::a11y`]).
//!
//! - [`chart`]: small CPU charts at Admin sizes (spark, bars, heat, gauges, a treemap, the inspo panels' charts, the
//!   hex charts, the budget lanes and the interactive spark), each painted in every look;
//! - [`plot`]: a small line plot (lines, guides, marked points) and its live stream;
//! - [`tile`]: stat tiles (a number, its detail, a spark or bars under it) and gauge tiles (a ring beside the number),
//!   the top row of a dashboard;
//! - [`look_picker`]: a tile per look over one sample chart, the chosen one marked;
//! - [`contour`]: a live voice contour (pitch and level) in three looks and a weekly card;
//! - [`hex_voice`]: the honeycomb voice backdrop (an envelope, an inner-out growth, energy to height, under the WCAG
//!   three-flash line) and its flash counter, drawn with [`chart::hex_cells`];
//! - `dash` (feature `dash`): dashboard cards after six reference panels, with selective treatments and
//!   micro-animations on their own motion;
//! - `dashboard_grid` and `seats` (feature `dashboard-grid`): a drag-reorder card grid whose cards glide to new places,
//!   and where each keyed element was last drawn.
//!
//! These were
//! `vulpine_gpui_components::{chart, plot, tile, look_picker, contour, hex_voice, dash, dashboard_grid, seats}`; paths
//! keep their shape (`vulpine_gpui_components::X` is `vulpine_gpui_charts::X`), with no re-export left in the kit. The
//! shader chart (`vulpine_gpui_components::view3d::chart`) stays on the kit's 3D view host (`view3d`).

// Small CPU charts (spark, bars, heat, gauge beside `plot`), each painted in the kit's looks; numbers and colors in, no
// vulpine type.
pub mod chart;
pub mod intervals;
// A live voice contour (pitch and level) in three looks and a weekly card of rates and ranges; synthetic fixtures,
// wired into no window (examples/voice-contour.rs shows it).
pub mod contour;
// Dashboard cards after six reference panels (terminal metrics and routes, a latency budget ring and beeswarm, a run's
// tracks, a week's dot grid, a fleet score, a fan-out burst), with selective treatments and micro-animations on their
// own motion; words and numbers in, no vulpine type. Behind `dash` (vulpine-gpui-motion).
#[cfg(feature = "dash")]
pub mod dash;
// The drag-reorder card grid and the seats registry its glides measure from.
#[cfg(feature = "dashboard-grid")]
pub mod dashboard_grid;
#[cfg(feature = "dashboard-grid")]
pub mod seats;
// The honeycomb voice backdrop (an envelope, an inner-out growth, energy to height, under the WCAG three-flash line)
// and its flash counter.
pub mod hex_voice;
// Height lines over a grid (marching squares, stitched, saddles settled by the cell mean), a ladder of levels traced
// once with every fifth heavy, and where their heights are written; numbers in, polylines out.
pub mod isolines;
// A vector map's camera (zoom about a point on a spring, drag and coast), its level-of-detail pyramid and culling, its
// names, and an invented island from a seed; numbers in, polylines out.
pub mod map_view;
// A follow camera over the map: a moving target's fixes in, its centre and zoom out on critically damped springs, a
// dead zone, a zoom that keeps the trail in frame, a continuous catch-up after a far jump, and a hand that ends it.
pub mod follow_cam;
// The land rises: a height grid cut along its height lines into slabs that lift off the flat map to their levels, then
// ease into smooth land, on one progress with the camera's tip; numbers in, triangles out.
pub mod terrain_lift;
// The look picker (a tile per look over one sample chart); the light token files, the appearance and the active palette
// are the kit's `theme`.
pub mod look_picker;
// A small line plot (lines, guides, marked points) on a canvas, named for the accessibility tree.
pub mod plot;
// Stat tiles (a number, its detail and a spark or bars) and gauge tiles (a ring beside the number); words, numbers and
// colors in, no vulpine type.
pub mod tile;
