//! Prints the ASCII face's shader table, `src/faces/ascii_grid.wgsl`, from its design
//! (`vulpine_gpui_orb_styles::faces::ascii_grid`); `--preview` prints the face as text instead.
//!
//!     cargo run --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example ascii_grid > \
//!         libs/gpui/gpui-orb-styles/src/faces/ascii_grid.wgsl

use vulpine_gpui_orb_styles::faces::ascii_grid;

fn main() {
    if std::env::args().any(|a| a == "--preview") {
        println!("{}", ascii_grid::preview());
    } else {
        print!("{}", ascii_grid::wgsl());
    }
}
