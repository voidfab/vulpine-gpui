//! The pointer's dent: metal-fx's bend (ports/ios MetalBend.swift `stepPointer`, the web's `useMetalBend`): two
//! gaussian blobs at the contact, a directional dent chasing a spring (pressed in while the pointer is inside the edge,
//! pulled out toward it while it is just outside, kicked by its speed) and a divergent liquid push that thins the rim
//! under the contact. Pure: the caller steps it with its own `dt`; at rest it holds no field.

/// The pointer seam: the offset that moves `point` toward `pointer` by `amount` of the way, falling off as a
/// gaussian of their distance with σ = `radius` (a negative amount pushes it away). The dent's liquid push is this
/// with the contact as the pointer.
pub fn membrane(point: [f32; 2], pointer: [f32; 2], radius: f32, amount: f32) -> [f32; 2] {
    let d = [pointer[0] - point[0], pointer[1] - point[1]];
    let s = radius.abs().max(1e-3);
    let g = (-(d[0] * d[0] + d[1] * d[1]) / (2.0 * s * s)).exp();
    [d[0] * amount * g, d[1] * amount * g]
}

/// metal-fx's bend settings (MetalBendConfig), tuned for a 40 pt button; [`DentConfig::scaled`] fits another size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DentConfig {
    /// A multiplier on the whole dent.
    pub strength: f32,
    /// σ of the directional dent, px.
    pub blob: f32,
    /// σ of the liquid push, px.
    pub liquid_blob: f32,
    /// The displacement's cap, px.
    pub max_disp: f32,
    /// The radial stretch under the contact, px.
    pub liquid: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub mass: f32,
    pub liquid_stiffness: f32,
    pub liquid_damping: f32,
    /// How fast the contact follows the pointer, per 60 Hz frame (0..1).
    pub follow: f32,
    /// The targets' low-pass, ms.
    pub smooth_ms: f32,
    pub fade_in_ms: f32,
    pub fade_out_ms: f32,
    /// How far past the edge the pointer is still felt, px.
    pub reach: f32,
    /// Displacement per 100 px/s of pointer speed.
    pub gain: f32,
    /// Dent per px the pointer sits inside the edge.
    pub press_gain: f32,
    /// Bulge per px the pointer sits outside the edge (within the reach).
    pub pull_gain: f32,
    /// The extra dent toward the centre while pressed, px.
    pub press: f32,
    /// The distance from the edge over which the liquid pressure fades, px.
    pub liquid_reach: f32,
}

impl Default for DentConfig {
    fn default() -> DentConfig {
        DentConfig {
            strength: 0.74,
            blob: 13.0,
            liquid_blob: 10.0,
            max_disp: 9.0,
            liquid: 7.5,
            stiffness: 260.0,
            damping: 13.0,
            mass: 1.0,
            liquid_stiffness: 53.0,
            liquid_damping: 9.0,
            follow: 0.32,
            smooth_ms: 140.0,
            fade_in_ms: 200.0,
            fade_out_ms: 350.0,
            reach: 36.0,
            gain: 0.6,
            press_gain: 0.55,
            pull_gain: 0.49,
            press: 5.0,
            liquid_reach: 8.0,
        }
    }
}

impl DentConfig {
    /// The same dent for a shape `k` times the 40 px button's size: every length times `k`.
    pub fn scaled(mut self, k: f32) -> DentConfig {
        let k = if k.is_finite() && k > 0.0 { k } else { 1.0 };
        self.blob *= k;
        self.liquid_blob *= k;
        self.max_disp *= k;
        self.liquid *= k;
        self.reach *= k;
        self.press *= k;
        self.liquid_reach *= k;
        self
    }

    /// The dent for a box `size` px: scaled by its height over metal-fx's 40.
    pub fn for_size(size: [f32; 2]) -> DentConfig {
        DentConfig::default().scaled((size[1] / 40.0).clamp(0.3, 3.0))
    }
}

/// One frame's dent: displaces a point of the rim ([`Field::displacement`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    /// The contact, px in the box.
    pub center: [f32; 2],
    /// The directional push at the contact, px.
    pub push: [f32; 2],
    /// The liquid push's gain (per px from the contact).
    pub liquid: f32,
    /// 2σ² of the directional blob and of the liquid one.
    pub s2b: f32,
    pub s2l: f32,
    /// How far any point can travel, px: the padding the shape needs.
    pub reach: f32,
}

impl Field {
    /// How far `p` moves.
    pub fn displacement(&self, p: [f32; 2]) -> [f32; 2] {
        let d = [p[0] - self.center[0], p[1] - self.center[1]];
        let gb = (-(d[0] * d[0] + d[1] * d[1]) / self.s2b.max(1e-3)).exp();
        let sigma = (self.s2l.max(1e-3) * 0.5).sqrt();
        let liquid = membrane(p, self.center, sigma, -self.liquid);
        [self.push[0] * gb + liquid[0], self.push[1] * gb + liquid[1]]
    }

    /// Where `p` moves to.
    pub fn deform(&self, p: [f32; 2]) -> [f32; 2] {
        let d = self.displacement(p);
        [p[0] + d[0], p[1] + d[1]]
    }
}

/// Where a ray from the box's centre in direction `dir` leaves a rounded box `size` px with corners of `radius`.
pub fn boundary_point(size: [f32; 2], radius: f32, dir: [f32; 2]) -> [f32; 2] {
    let (hw, hh) = (size[0] / 2.0, size[1] / 2.0);
    let r = radius.min(hw.min(hh)).max(0.0);
    let len = dir[0].hypot(dir[1]);
    if len <= 1e-6 {
        return [hw, hh];
    }
    let (nx, ny) = (dir[0] / len, dir[1] / len);
    let tx = if nx.abs() > 1e-6 {
        hw / nx.abs()
    } else {
        f32::INFINITY
    };
    let ty = if ny.abs() > 1e-6 {
        hh / ny.abs()
    } else {
        f32::INFINITY
    };
    let mut t = tx.min(ty);
    let (px, py) = (nx * t, ny * t);
    if px.abs() > hw - r && py.abs() > hh - r && r > 0.0 {
        let cx = px.signum() * (hw - r);
        let cy = py.signum() * (hh - r);
        let b = -2.0 * (nx * cx + ny * cy);
        let c = cx * cx + cy * cy - r * r;
        let disc = b * b - 4.0 * c;
        if disc >= 0.0 {
            t = (-b + disc.sqrt()) / 2.0;
        }
    }
    [hw + nx * t, hh + ny * t]
}

/// One element's dent simulation (MetalBendModel).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dent {
    c: [f32; 2],
    a: [f32; 2],
    va: [f32; 2],
    la: f32,
    vla: f32,
    st: [f32; 2],
    stl: f32,
    env: f32,
    active: bool,
    sv: [f32; 2],
    last_pointer: Option<[f32; 2]>,
    field: Option<Field>,
}

impl Dent {
    /// This frame's field (none at rest).
    pub fn field(&self) -> Option<Field> {
        self.field
    }

    /// Whether the dent holds nothing and asks for no frame.
    pub fn at_rest(&self) -> bool {
        self.field.is_none()
    }

    pub fn reset(&mut self) {
        *self = Dent::default();
    }

    /// Advances the dent by `dt` seconds (clamped to 1..32 ms) with the pointer at `pointer` (px in the box `size`
    /// with corners of `radius`; none when it is gone); answers this frame's field, none once at rest.
    pub fn step(
        &mut self,
        dt: f32,
        pointer: Option<[f32; 2]>,
        pressed: bool,
        size: [f32; 2],
        radius: f32,
        cfg: &DentConfig,
    ) -> Option<Field> {
        let dt = if dt.is_finite() {
            dt.clamp(0.001, 0.032)
        } else {
            1.0 / 60.0
        };
        let (w, h) = (size[0], size[1]);
        let (ecx, ecy) = (w / 2.0, h / 2.0);

        if let (Some(p), Some(lp)) = (pointer, self.last_pointer) {
            let a = 1.0 - (-dt / 0.04).exp();
            self.sv[0] += ((p[0] - lp[0]) / dt - self.sv[0]) * a;
            self.sv[1] += ((p[1] - lp[1]) / dt - self.sv[1]) * a;
        }
        self.last_pointer = pointer;

        let (mut tx, mut ty, mut pressure) = (0.0f32, 0.0f32, 0.0f32);
        match pointer {
            Some(p) => {
                let (ddx, ddy) = (p[0] - ecx, p[1] - ecy);
                let d = ddx.hypot(ddy);
                let b = boundary_point(size, radius, [ddx, ddy]);
                let r = if d > 0.001 {
                    (b[0] - ecx).hypot(b[1] - ecy)
                } else {
                    w.min(h) / 2.0
                };
                let reach = w.max(h) / 2.0 + cfg.reach;
                let was_active = self.active;
                self.active = d < reach;
                let u = (1.0 - (d - r).abs() / cfg.liquid_reach.max(1.0)).max(0.0);
                pressure = u * u * (3.0 - 2.0 * u);
                if self.active {
                    if !was_active {
                        self.c = p;
                    }
                    let fa = 1.0 - (1.0 - cfg.follow.min(0.999)).powf(dt * 60.0);
                    self.c[0] += (p[0] - self.c[0]) * fa;
                    self.c[1] += (p[1] - self.c[1]) * fa;
                    let edge_fade =
                        1.0 - ((d - (reach - cfg.reach)) / cfg.reach.max(1e-3)).max(0.0);
                    tx = self.sv[0] * (cfg.gain / 100.0) * edge_fade;
                    ty = self.sv[1] * (cfg.gain / 100.0) * edge_fade;
                    let (ux, uy) = if d > 0.001 {
                        (ddx / d, ddy / d)
                    } else {
                        (0.0, 0.0)
                    };
                    let pen = r - d;
                    if pen > 0.0 {
                        let m = pen * cfg.press_gain;
                        tx -= ux * m;
                        ty -= uy * m;
                    } else {
                        let out = -pen;
                        let f = (1.0 - out / cfg.reach.max(1.0)).max(0.0);
                        let m = out * cfg.pull_gain * (f * f * (3.0 - 2.0 * f));
                        tx += ux * m;
                        ty += uy * m;
                    }
                    let tm = tx.hypot(ty);
                    if tm > cfg.max_disp {
                        tx *= cfg.max_disp / tm;
                        ty *= cfg.max_disp / tm;
                    }
                }
            }
            None => self.active = false,
        }
        self.sv[0] *= (-dt * 12.0).exp();
        self.sv[1] *= (-dt * 12.0).exp();

        let sa = 1.0 - (-(dt * 1000.0) / cfg.smooth_ms.max(1.0)).exp();
        self.st[0] += (tx - self.st[0]) * sa;
        self.st[1] += (ty - self.st[1]) * sa;

        let mass = cfg.mass.max(0.05);
        for k in 0..2 {
            self.va[k] += ((-cfg.stiffness * (self.a[k] - self.st[k]) - cfg.damping * self.va[k])
                / mass)
                * dt;
            self.a[k] += self.va[k] * dt;
        }

        let press_amt = if pressed && self.active {
            cfg.press
        } else {
            0.0
        };
        let tl = if self.active {
            cfg.liquid * (pressure + if pressed { 0.5 } else { 0.0 })
        } else {
            0.0
        };
        self.stl += (tl - self.stl) * sa;
        self.vla +=
            ((-cfg.liquid_stiffness * (self.la - self.stl) - cfg.liquid_damping * self.vla) / mass)
                * dt;
        self.la += self.vla * dt;

        let env_target = if self.active { 1.0 } else { 0.0 };
        let tau = (if env_target > 0.0 {
            cfg.fade_in_ms
        } else {
            cfg.fade_out_ms
        })
        .max(1.0)
            / 3.0;
        self.env += (env_target - self.env) * (1.0 - (-(dt * 1000.0) / tau).exp());
        if self.env < 0.002 && env_target == 0.0 {
            self.env = 0.0;
        }

        let amp = self.a[0].hypot(self.a[1]);
        let idle = !self.active
            && self.env == 0.0
            && amp < 0.05
            && self.va[0].hypot(self.va[1]) < 1.0
            && self.la.abs() < 0.05
            && press_amt == 0.0;
        if idle {
            let last = self.last_pointer;
            *self = Dent::default();
            self.last_pointer = last;
            return None;
        }

        let k = cfg.strength.max(0.0) * self.env;
        let (mut pdx, mut pdy) = (ecx - self.c[0], ecy - self.c[1]);
        let pl = pdx.hypot(pdy);
        let pl = if pl > 0.0 { pl } else { 1.0 };
        pdx /= pl;
        pdy /= pl;
        let sb = cfg.blob.max(0.5);
        let sl = cfg.liquid_blob.max(0.5);
        let reach = ((cfg.max_disp + cfg.liquid * 1.5) * cfg.strength.max(1.0)).ceil() + 4.0;
        self.field = Some(Field {
            center: self.c,
            push: [
                (self.a[0] + pdx * press_amt) * k,
                (self.a[1] + pdy * press_amt) * k,
            ],
            liquid: (self.la / sl) * k,
            s2b: 2.0 * sb * sb,
            s2l: 2.0 * sl * sl,
            reach,
        });
        self.field
    }
}
