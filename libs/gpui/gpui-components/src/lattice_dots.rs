//! The thinking lattice as GPUI dots: [`LatticeDots`], a view that draws [`vulpine_gpui_looks::lattice`]'s rules
//! through its dot sampler (`lattice::dots`), each dot one GPUI quad, so a window with no 3D view (a phone's) shows the
//! same lattice a Mac window draws on its GPU.
//!
//! ```ignore
//! let lattice = cx.new(|_| LatticeDots::new(LatticeColors::signal()));
//! lattice.update(cx, |l, cx| l.observe(Reading { work: Work::Wait, turn: 1, ..Reading::default() }, cx));
//! ```
//!
//! - **Fed by the host.** Each [`Reading`] the host observes goes to [`LatticeDots::observe`]; a reading that changes
//!   nothing asks for nothing.
//! - **0 frames at rest.** The view asks for a frame only while the lattice moves (the model at work, the 1.2 s fade);
//!   at rest it draws the dim, still lattice once and asks for nothing ([`LatticeDots::frames_asked`] counts the asks).
//! - **Reduce Motion** (its own switch, or `App::reduce_motion`): one still frame per change, lit while the model
//!   works.
//!
//! No vulpine type.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    canvas, div, fill, point, px, size, Bounds, Context, IntoElement, ParentElement, Render, Rgba,
    Styled, Window,
};
use vulpine_gpui_looks::aura::dots::Dot;
use vulpine_gpui_looks::lattice::{
    dots, Animating, Drive, LatticeColors, Observations, Reading, CELL_PT,
};

/// The view's clock: the wall clock, or one a host (a test, a capture) moves by hand.
#[derive(Clone, Copy, Debug)]
enum Clock {
    Live(Instant),
    Manual(f64),
}

/// The thinking lattice over a box, as dots.
pub struct LatticeDots {
    observations: Observations,
    colors: LatticeColors,
    cell: f32,
    reduced: bool,
    clock: Clock,
    frames_asked: u64,
    /// The drive the newest draw drew (a readout).
    drawn: Drive,
    buf: Rc<RefCell<Vec<Dot>>>,
}

impl LatticeDots {
    /// A lattice in `colors`, cells [`CELL_PT`] wide.
    pub fn new(colors: LatticeColors) -> LatticeDots {
        LatticeDots {
            observations: Observations::default(),
            colors,
            cell: CELL_PT,
            reduced: false,
            clock: Clock::Live(Instant::now()),
            frames_asked: 0,
            drawn: Drive::REST,
            buf: Rc::default(),
        }
    }

    /// Cells `cell` points wide (a narrow band wants smaller ones).
    pub fn with_cell(mut self, cell: f32) -> LatticeDots {
        self.cell = cell.max(4.0);
        self
    }

    /// Reduce Motion on (or off) for this lattice alone.
    pub fn with_reduced_motion(mut self, reduced: bool) -> LatticeDots {
        self.reduced = reduced;
        self
    }

    /// Reduce Motion switched while it shows.
    pub fn set_reduced_motion(&mut self, reduced: bool, cx: &mut Context<Self>) {
        if reduced != self.reduced {
            self.reduced = reduced;
            cx.notify();
        }
    }

    /// A clock a host moves by hand ([`LatticeDots::advance`]), from 0.
    pub fn with_manual_clock(mut self) -> LatticeDots {
        self.clock = Clock::Manual(0.0);
        self
    }

    /// The manual clock moved on by `dt` seconds (a live clock ignores it).
    pub fn advance(&mut self, dt: f64, cx: &mut Context<Self>) {
        if let Clock::Manual(t) = &mut self.clock {
            *t += dt;
            cx.notify();
        }
    }

    fn now(&self) -> f64 {
        match self.clock {
            Clock::Live(start) => start.elapsed().as_secs_f64(),
            Clock::Manual(t) => t,
        }
    }

    /// The colors changed (a theme): drawn from the next frame.
    pub fn set_colors(&mut self, colors: LatticeColors, cx: &mut Context<Self>) {
        if colors != self.colors {
            self.colors = colors;
            cx.notify();
        }
    }

    /// One reading of the model's work; a reading that changes nothing asks for nothing.
    pub fn observe(&mut self, reading: Reading, cx: &mut Context<Self>) {
        let now = self.now();
        if self.observations.observe(reading, now) {
            cx.notify();
        }
    }

    /// The reading the lattice draws.
    pub fn reading(&self) -> Reading {
        self.observations.reading()
    }

    /// The drive the newest draw drew.
    pub fn drawn(&self) -> Drive {
        self.drawn
    }

    /// Frames asked for since the view was made (the rest proof's counter).
    pub fn frames_asked(&self) -> u64 {
        self.frames_asked
    }

    fn animating(&self, reduced: bool) -> Animating {
        if reduced {
            Animating::Still
        } else {
            Animating::Live
        }
    }

    /// Whether the lattice moves now (a frame would be asked).
    pub fn moving(&self, reduced: bool) -> bool {
        self.observations
            .drive(self.now(), self.animating(self.reduced || reduced))
            .1
    }
}

/// Paints `dots` (px in `host`) as GPUI quads: a round dot each, or a square cell.
pub fn paint_dots(window: &mut Window, host: Bounds<gpui::Pixels>, dots: &[Dot]) {
    for d in dots {
        let r = px(d.radius);
        let at = point(
            host.origin.x + px(d.center[0]) - r,
            host.origin.y + px(d.center[1]) - r,
        );
        let [red, green, blue, alpha] = d.color;
        let color = Rgba {
            r: red,
            g: green,
            b: blue,
            a: alpha,
        };
        let corner = if d.square { px(0.0) } else { r };
        window
            .paint_quad(fill(Bounds::new(at, size(r * 2.0, r * 2.0)), color).corner_radii(corner));
    }
}

impl Render for LatticeDots {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reduced = self.reduced || cx.reduce_motion();
        let (drive, moving) = self.observations.drive(self.now(), self.animating(reduced));
        self.drawn = drive;
        if moving {
            self.frames_asked += 1;
            window.request_animation_frame();
        }
        let (colors, cell, buf) = (self.colors, self.cell, self.buf.clone());
        div().size_full().child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let host = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
                    let mut buf = buf.borrow_mut();
                    dots::dots_into(&drive, &colors, host, cell, &mut buf);
                    paint_dots(window, bounds, &buf);
                },
            )
            .size_full(),
        )
    }
}
