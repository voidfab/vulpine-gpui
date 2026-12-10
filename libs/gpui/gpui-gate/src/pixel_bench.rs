//! The pixel look's profile cases (its GPU ms): the 2D fox drawn plain at the
//! showcase stage's size, then through the pixel pass at each canvas height and present, mid-pulse, on a clear ground,
//! and the cards' board. A headless device, nothing on screen.

use crate::profile_bench::{Case, SIZE};
use vulpine_gpui_looks::passes::pixel::sprite::{texel, Board, SpriteLink, SpriteScene};
use vulpine_gpui_looks::passes::pixel::{
    Canvas, Ground, PixelControl, PixelLook, PixelPass, Ramp, Scaling, EMBER,
};
use vulpine_gpui_scene3d_live2d::puppet2d::{self, Puppet2d};
use vulpine_gpui_surface::{Gpu, OutputColor, Scene3d, FORMAT};

fn fox(gpu: &Gpu) -> Puppet2d {
    Puppet2d::fox(gpu, FORMAT).expect("the kit's fox rig validates")
}

fn case(name: &'static str, scene: Box<dyn Scene3d>, size: (u32, u32)) -> Case {
    Case {
        name,
        scene,
        size,
        scale: 2.0,
        color: OutputColor::Srgb,
    }
}

fn pixel(gpu: &Gpu, look: PixelLook) -> Box<dyn Scene3d> {
    Box::new(PixelPass::new(
        gpu,
        FORMAT,
        fox(gpu),
        PixelControl::new(Some(look), Ramp::ember()),
    ))
}

/// A pass that pulses without end: a pulse is armed every 29 frames (one pulse on the bench's sixty-a-second clock),
/// so the frames walk every divisor (2, 4, 8 and back).
struct Pulsing(PixelPass<Puppet2d>);

impl Scene3d for Pulsing {
    fn draw(&mut self, frame: &mut vulpine_gpui_surface::Frame<'_>) -> vulpine_gpui_surface::Wake {
        if self.0.control().counts().frames.is_multiple_of(29) {
            self.0.control().pulse();
        }
        self.0.draw(frame)
    }
}

/// The cases, at the showcase stage's size (the cards at the share of it their view takes).
pub fn cases(gpu: &Gpu) -> Vec<Case> {
    let mut board = Board::new(
        vulpine_gpui_looks::passes::pixel::sprite::FRAME_SIDE * 4,
        84,
        texel(EMBER[0]),
    );
    board.text(3, 2, "THINKING", texel(EMBER[8]));
    let cards = PixelPass::new(
        gpu,
        FORMAT,
        SpriteScene::new(gpu, FORMAT, SpriteLink::new(board.into_sprite())),
        PixelControl::new(
            Some(PixelLook {
                canvas: Canvas::Fixed(96, 84),
                ..PixelLook::default()
            }),
            Ramp::ember(),
        ),
    );
    let clear = Puppet2d::new(
        gpu,
        FORMAT,
        puppet2d::fox::fox(),
        puppet2d::ClearColor { ground: [0.0; 4] },
    )
    .expect("the kit's fox rig validates");
    vec![
        case(
            "pixel: the 2D fox plain (full resolution)",
            Box::new(fox(gpu)),
            SIZE,
        ),
        case(
            "pixel: nearest, 72 rows, snapped",
            pixel(gpu, PixelLook::rows(72)),
            SIZE,
        ),
        case(
            "pixel: nearest, 96 rows, snapped",
            pixel(gpu, PixelLook::rows(96)),
            SIZE,
        ),
        case(
            "pixel: sharp bilinear, 72 rows",
            pixel(gpu, PixelLook::rows(72).present(Scaling::Sharp)),
            SIZE,
        ),
        case(
            "pixel: nearest, 72 rows, no snap",
            pixel(
                gpu,
                PixelLook {
                    snap: false,
                    ..PixelLook::rows(72)
                },
            ),
            SIZE,
        ),
        case(
            "pixel: nearest, 72 rows, pulsing",
            Box::new(Pulsing(PixelPass::new(
                gpu,
                FORMAT,
                fox(gpu),
                PixelControl::new(Some(PixelLook::rows(72)), Ramp::ember()),
            ))),
            SIZE,
        ),
        case(
            "pixel: nearest, 72 rows, clear ground",
            Box::new(PixelPass::new(
                gpu,
                FORMAT,
                clear,
                PixelControl::new(
                    Some(PixelLook::rows(72).ground(Ground::Clear)),
                    Ramp::ember(),
                ),
            )),
            SIZE,
        ),
        case("pixel: the cards' board", Box::new(cards), (644, 1040)),
    ]
}
