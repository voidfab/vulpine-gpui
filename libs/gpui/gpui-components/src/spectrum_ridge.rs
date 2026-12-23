//! Native, in-frame adapter for the portable history and fragment pass.
use crate::program_frame::{Program, Programmed};
use vulpine_gpui_looks::ridgeline::Print;

static TERRAIN: Program = Program {
    label: "ridgeline",
    wgsl: vulpine_gpui_looks::wgsl::RIDGELINE,
    vertex: "vs_ridge",
    fragment: "fs_ridge",
};

impl Programmed for Print {
    fn program(&self) -> &'static Program {
        &TERRAIN
    }

    fn uniforms(&self, [w, h]: [u32; 2], _: f32) -> Vec<f32> {
        let mut block = vec![w as f32, h as f32, self.pulse, 0.];
        for c in self.palette {
            block.extend([c.r, c.g, c.b, c.a]);
        }
        block
    }

    fn data(&self) -> Vec<f32> {
        self.samples()
    }

    fn clear(&self) -> [f32; 4] {
        let c = self.palette[3];
        [c.r, c.g, c.b, 1.]
    }
}
