//! The rig model behind [`super::Puppet2d`], on the CPU and pure: parameters, keyforms, warp and rotation deformers and
//! art meshes, the shape of a Live2D model written from the public concept (no Cubism code, no moc3 reader). A rig is
//! posed by its parameter values: every keyed form is blended between the keys that bracket the values (multilinear
//! over the form's parameters, clamped at the ends), and each mesh's points are carried through its deformer chain to
//! canvas units (y up, the head about the origin).

/// A parameter: a named axis the rig is posed on (`angle_x`, `eye_open`, ...).
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    pub id: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

/// A form blended over one or more parameters: `keys[k]` are the key values of `params[k]` (ascending), and `forms`
/// holds one form per combination of keys, the first parameter's key varying fastest.
#[derive(Clone, Debug, PartialEq)]
pub struct Keyed<T> {
    pub params: Vec<usize>,
    pub keys: Vec<Vec<f32>>,
    pub forms: Vec<T>,
}

/// What a keyed form can be blended as: a weighted sum of forms.
pub trait Blend: Clone {
    fn scaled_add(&mut self, other: &Self, weight: f32);
    fn zeroed(&self) -> Self;
}

impl Blend for f32 {
    fn scaled_add(&mut self, other: &f32, weight: f32) {
        *self += other * weight;
    }
    fn zeroed(&self) -> f32 {
        0.0
    }
}

impl Blend for Vec<[f32; 2]> {
    fn scaled_add(&mut self, other: &Vec<[f32; 2]>, weight: f32) {
        for (a, b) in self.iter_mut().zip(other) {
            a[0] += b[0] * weight;
            a[1] += b[1] * weight;
        }
    }
    fn zeroed(&self) -> Vec<[f32; 2]> {
        vec![[0.0, 0.0]; self.len()]
    }
}

/// A rotation deformer's form: its children turn by `angle` degrees about `origin` and grow by `scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rotation {
    pub origin: [f32; 2],
    pub angle: f32,
    pub scale: f32,
}

impl Blend for Rotation {
    fn scaled_add(&mut self, other: &Rotation, weight: f32) {
        self.origin[0] += other.origin[0] * weight;
        self.origin[1] += other.origin[1] * weight;
        self.angle += other.angle * weight;
        self.scale += other.scale * weight;
    }
    fn zeroed(&self) -> Rotation {
        Rotation {
            origin: [0.0, 0.0],
            angle: 0.0,
            scale: 0.0,
        }
    }
}

/// Where a value falls among ascending keys: the lower key's index and the fraction toward the next (clamped to the
/// ends, so a value past the last key holds the last form).
pub fn bracket(keys: &[f32], value: f32) -> (usize, f32) {
    if keys.len() < 2 || value <= keys[0] {
        return (0, 0.0);
    }
    let last = keys.len() - 1;
    if value >= keys[last] {
        return (last - 1, 1.0);
    }
    let i = keys
        .windows(2)
        .position(|w| value < w[1])
        .unwrap_or(last - 1);
    let span = keys[i + 1] - keys[i];
    let t = if span > 0.0 {
        (value - keys[i]) / span
    } else {
        0.0
    };
    (i, t)
}

impl<T: Blend> Keyed<T> {
    /// One form held at every value.
    pub fn fixed(form: T) -> Keyed<T> {
        Keyed {
            params: Vec::new(),
            keys: Vec::new(),
            forms: vec![form],
        }
    }

    /// Forms keyed on one parameter.
    pub fn on(param: usize, keys: Vec<f32>, forms: Vec<T>) -> Keyed<T> {
        Keyed {
            params: vec![param],
            keys: vec![keys],
            forms,
        }
    }

    /// The forms a full table needs: the product of each parameter's key count.
    pub fn table_len(&self) -> usize {
        self.keys.iter().map(Vec::len).product()
    }

    /// The form at these parameter values: the multilinear blend of the forms at the corners that bracket them.
    pub fn at(&self, values: &[f32]) -> T {
        if self.params.is_empty() {
            return self.forms[0].clone();
        }
        let spots: Vec<(usize, f32, usize)> = self
            .params
            .iter()
            .zip(&self.keys)
            .map(|(&p, keys)| {
                let (i, t) = bracket(keys, values.get(p).copied().unwrap_or(0.0));
                (i, t, keys.len())
            })
            .collect();
        let mut out = self.forms[0].zeroed();
        for corner in 0..(1usize << spots.len()) {
            let mut weight = 1.0;
            let mut index = 0;
            let mut stride = 1;
            for (bit, &(i, t, len)) in spots.iter().enumerate() {
                let up = corner >> bit & 1 == 1;
                weight *= if up { t } else { 1.0 - t };
                let k = if up { (i + 1).min(len - 1) } else { i };
                index += k * stride;
                stride *= len;
            }
            if weight > 0.0 {
                out.scaled_add(&self.forms[index], weight);
            }
        }
        out
    }
}

/// A deformer: a warp (a lattice its children's points are placed in, by their place in the unit square) or a
/// rotation (its children turn and grow about its origin). Each sits in its parent's space, or the canvas's.
#[derive(Clone, Debug, PartialEq)]
pub enum Deformer {
    /// `cols` x `rows` cells; each form holds the `(cols + 1) * (rows + 1)` lattice points, row by row from the
    /// bottom, in the parent's space.
    Warp {
        name: &'static str,
        parent: Option<usize>,
        cols: usize,
        rows: usize,
        grid: Keyed<Vec<[f32; 2]>>,
    },
    /// Its children's points are in its own units about its origin.
    Rotation {
        name: &'static str,
        parent: Option<usize>,
        turn: Keyed<Rotation>,
    },
}

impl Deformer {
    pub fn parent(&self) -> Option<usize> {
        match self {
            Deformer::Warp { parent, .. } | Deformer::Rotation { parent, .. } => *parent,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Deformer::Warp { name, .. } | Deformer::Rotation { name, .. } => name,
        }
    }
}

/// A deformer's form at the current pose.
#[derive(Clone, Debug, PartialEq)]
pub enum Posed {
    Warp {
        cols: usize,
        rows: usize,
        grid: Vec<[f32; 2]>,
    },
    Rotation(Rotation),
}

impl Posed {
    /// A point of this deformer's space carried into its parent's.
    pub fn place(&self, p: [f32; 2]) -> [f32; 2] {
        match self {
            Posed::Warp { cols, rows, grid } => warp_point(*cols, *rows, grid, p),
            Posed::Rotation(turn) => {
                let (s, c) = turn.angle.to_radians().sin_cos();
                let (x, y) = (p[0] * turn.scale, p[1] * turn.scale);
                [
                    turn.origin[0] + c * x - s * y,
                    turn.origin[1] + s * x + c * y,
                ]
            }
        }
    }
}

/// `p` (the unit square, x right, y up) placed in a lattice by bilinear blending in its cell; a point outside the
/// square is extrapolated from the nearest edge cell, so a mesh may hang past its warp.
pub fn warp_point(cols: usize, rows: usize, grid: &[[f32; 2]], p: [f32; 2]) -> [f32; 2] {
    let cell = |v: f32, n: usize| -> (usize, f32) {
        let scaled = v * n as f32;
        let i = (scaled.floor() as isize).clamp(0, n as isize - 1) as usize;
        (i, scaled - i as f32)
    };
    let (cx, u) = cell(p[0], cols);
    let (cy, v) = cell(p[1], rows);
    let at = |x: usize, y: usize| grid[y * (cols + 1) + x];
    let (a, b, c, d) = (
        at(cx, cy),
        at(cx + 1, cy),
        at(cx, cy + 1),
        at(cx + 1, cy + 1),
    );
    let lerp =
        |p: [f32; 2], q: [f32; 2], t: f32| [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
    lerp(lerp(a, b, u), lerp(c, d, u), v)
}

/// A regular lattice over `[x0, x1] x [y0, y1]`, the rest form of a warp.
pub fn lattice(cols: usize, rows: usize, x: [f32; 2], y: [f32; 2]) -> Vec<[f32; 2]> {
    let mut points = Vec::with_capacity((cols + 1) * (rows + 1));
    for j in 0..=rows {
        for i in 0..=cols {
            points.push([
                x[0] + (x[1] - x[0]) * i as f32 / cols as f32,
                y[0] + (y[1] - y[0]) * j as f32 / rows as f32,
            ]);
        }
    }
    points
}

/// An art mesh: a coloured, ordered set of triangles whose points sit in its parent deformer's space.
#[derive(Clone, Debug, PartialEq)]
pub struct ArtMesh {
    pub name: &'static str,
    pub parent: Option<usize>,
    pub points: Keyed<Vec<[f32; 2]>>,
    pub triangles: Vec<[u16; 3]>,
    /// Straight (not premultiplied) RGBA, display values.
    pub color: [f32; 4],
    pub opacity: Keyed<f32>,
    /// Lower draws first.
    pub order: i32,
}

/// A rig: its parameters, deformers (a parent before its children) and meshes.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    pub params: Vec<Param>,
    pub deformers: Vec<Deformer>,
    pub meshes: Vec<ArtMesh>,
}

/// Why a rig cannot be posed.
#[derive(Clone, Debug, PartialEq)]
pub enum RigError {
    /// A keyed form's table does not match its parameters' keys, or names a parameter that does not exist.
    Table(String),
    /// A parent that comes after its child (or does not exist), so the chain could loop.
    Parent(String),
    /// A triangle names a point the mesh does not have.
    Triangle(String),
    /// A warp's lattice is not `(cols + 1) * (rows + 1)` points, or has no cells.
    Lattice(String),
}

/// A mesh posed in canvas units.
#[derive(Clone, Debug, PartialEq)]
pub struct PosedMesh {
    pub points: Vec<[f32; 2]>,
    pub opacity: f32,
}

fn check_table<T: Blend>(what: &str, keyed: &Keyed<T>, params: usize) -> Result<(), RigError> {
    let bad = keyed.params.len() != keyed.keys.len()
        || keyed.params.iter().any(|&p| p >= params)
        || keyed.forms.len() != keyed.table_len()
        || keyed
            .keys
            .iter()
            .any(|k| k.is_empty() || k.windows(2).any(|w| w[0] >= w[1]));
    if bad {
        Err(RigError::Table(what.into()))
    } else {
        Ok(())
    }
}

impl Rig {
    /// Every parameter at its default.
    pub fn defaults(&self) -> Vec<f32> {
        self.params.iter().map(|p| p.default).collect()
    }

    /// The parameter named `id`.
    pub fn param(&self, id: &str) -> Option<usize> {
        self.params.iter().position(|p| p.id == id)
    }

    /// The rig is whole: tables match, parents come first, triangles and lattices fit.
    pub fn validate(&self) -> Result<(), RigError> {
        let n = self.params.len();
        for (i, d) in self.deformers.iter().enumerate() {
            if d.parent().is_some_and(|p| p >= i) {
                return Err(RigError::Parent(d.name().into()));
            }
            match d {
                Deformer::Warp {
                    name,
                    cols,
                    rows,
                    grid,
                    ..
                } => {
                    check_table(name, grid, n)?;
                    let want = (cols + 1) * (rows + 1);
                    if *cols == 0 || *rows == 0 || grid.forms.iter().any(|g| g.len() != want) {
                        return Err(RigError::Lattice((*name).into()));
                    }
                }
                Deformer::Rotation { name, turn, .. } => check_table(name, turn, n)?,
            }
        }
        for m in &self.meshes {
            check_table(m.name, &m.points, n)?;
            check_table(m.name, &m.opacity, n)?;
            if m.parent.is_some_and(|p| p >= self.deformers.len()) {
                return Err(RigError::Parent(m.name.into()));
            }
            let len = m.points.forms[0].len();
            if m.points.forms.iter().any(|f| f.len() != len)
                || m.triangles.iter().flatten().any(|&i| usize::from(i) >= len)
            {
                return Err(RigError::Triangle(m.name.into()));
            }
        }
        Ok(())
    }

    /// Each deformer's form at `values`.
    pub fn pose_deformers(&self, values: &[f32]) -> Vec<Posed> {
        self.deformers
            .iter()
            .map(|d| match d {
                Deformer::Warp {
                    cols, rows, grid, ..
                } => Posed::Warp {
                    cols: *cols,
                    rows: *rows,
                    grid: grid.at(values),
                },
                Deformer::Rotation { turn, .. } => Posed::Rotation(turn.at(values)),
            })
            .collect()
    }

    /// A point of deformer `from`'s space carried up its chain to the canvas.
    pub fn to_canvas(&self, posed: &[Posed], from: Option<usize>, mut p: [f32; 2]) -> [f32; 2] {
        let mut at = from;
        while let Some(d) = at {
            p = posed[d].place(p);
            at = self.deformers[d].parent();
        }
        p
    }

    /// Every mesh at `values`, in canvas units, in the rig's mesh order.
    pub fn pose(&self, values: &[f32]) -> Vec<PosedMesh> {
        let posed = self.pose_deformers(values);
        self.meshes
            .iter()
            .map(|m| PosedMesh {
                points: m
                    .points
                    .at(values)
                    .into_iter()
                    .map(|p| self.to_canvas(&posed, m.parent, p))
                    .collect(),
                opacity: m.opacity.at(values).clamp(0.0, 1.0),
            })
            .collect()
    }
}

/// A mesh's area (the sum of its triangles', canvas units squared): how open an eye or a mouth is.
pub fn area(points: &[[f32; 2]], triangles: &[[u16; 3]]) -> f32 {
    triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| points[usize::from(i)]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
        })
        .sum()
}
