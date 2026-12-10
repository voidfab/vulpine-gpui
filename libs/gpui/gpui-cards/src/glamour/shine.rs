//! The lit pictures' program: `shine.wgsl`, one fragment program for the four pictures of [`super::picture`], drawn
//! inside GPUI's frame by the kit's program surface (`vulpine_gpui_components::view3d::program_frame`), as the chart
//! is.
//!
//! - **Lit, not flat.** Every mark is a rounded shape shaded toward its foot with a highlight band under its top and
//!   a fine grain, and its color falls as light on the well around it: the forecast's glow and stripes, as a
//!   vocabulary any picture can speak.
//! - **An arrival with a leading edge.** [`Shine::intro`] runs 0 to 1: marks land left to right behind a bright
//!   edge, each swelling a little as it lands; a comet's head travels from where the value was; a gauge's head glows
//!   brighter while it fills. At 1 the picture is whole and never drawn again.
//! - **The pointer lifts.** With [`Shine::pointer`] over a ribbon or a rail, the part under it stands taller and the
//!   others fall back; a comet's and a gauge's head glow wider near it.
//! - **Light has room.** The program answers premultiplied color over nothing; the view's texture is the picture's box
//!   and [`Picture::bleed`] points around it, and every halo dies inside that room by its own falloff. Nothing is cut
//!   at the box.

use vulpine_gpui_components::view3d::program_frame::{Program, Programmed};

use super::picture::{uniform_floats, Paint, Picture};

/// The lit pictures' WGSL.
pub const SHADER: &str = include_str!("shine.wgsl");

/// The program, for the kit's in-frame surface.
pub static PROGRAM: Program = Program {
    label: "shine",
    wgsl: SHADER,
    vertex: "vs_full",
    fragment: "fs_shine",
};

/// One frame of a lit picture: the body in a card's colors, its arrival at `intro`, the pointer over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shine {
    pub picture: Picture,
    pub paint: Paint,
    /// How far the arrival has run, 0..=1; 1 is the whole picture.
    pub intro: f32,
    /// The pointer, points from the picture's top left (`None`: not over it).
    pub pointer: Option<[f32; 2]>,
}

impl Programmed for Shine {
    fn program(&self) -> &'static Program {
        &PROGRAM
    }

    fn check(&self) -> Result<(), String> {
        self.picture.check()
    }

    fn uniforms(&self, size: [u32; 2], scale: f32) -> Vec<f32> {
        uniform_floats(
            &self.picture,
            &self.paint,
            size,
            scale,
            self.intro,
            self.pointer,
        )
        .to_vec()
    }

    fn data(&self) -> Vec<f32> {
        self.picture.pack()
    }

    /// Nothing. The picture is premultiplied light over whatever its card painted under it, in a texture bigger than
    /// its box ([`Picture::bleed`]); before, it was an opaque box in the well's color and its light was cut at the
    /// box's edge.
    fn clear(&self) -> [f32; 4] {
        [0.0; 4]
    }
}

#[cfg(test)]
mod tests {
    use vulpine_gpui_surface::wgpu::naga;

    use super::{PROGRAM, SHADER};

    /// The program is valid WGSL with the two entry points and the two bindings the kit's surface binds.
    #[test]
    fn the_lit_program_parses_validates_and_has_its_entry_points_and_bindings() {
        let module = naga::front::wgsl::parse_str(SHADER)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(SHADER)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{e:?}"));
        let entries: Vec<&str> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        assert!(entries.contains(&PROGRAM.vertex) && entries.contains(&PROGRAM.fragment));
        let bindings: Vec<u32> = module
            .global_variables
            .iter()
            .filter_map(|(_, v)| v.binding.as_ref().map(|b| b.binding))
            .collect();
        assert_eq!(bindings, vec![0, 1], "the uniform block and the data");
    }

    /// The uniform block the Rust side fills is the size the program declares (nine vec4s).
    #[test]
    fn the_uniform_block_is_the_programs_size() {
        let fields = SHADER
            .split("struct U {")
            .nth(1)
            .and_then(|rest| rest.split("};").next())
            .expect("the uniform block")
            .lines()
            .filter(|line| line.contains(": vec4f"))
            .count();
        assert_eq!(fields * 4, super::super::picture::UNIFORM_FLOATS);
    }
}
