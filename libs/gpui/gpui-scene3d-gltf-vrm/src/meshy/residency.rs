//! Texture residency: what a model's textures cost on the GPU, held to a byte budget.
//!
//! A Meshy export carries three or four 2048-4096 px textures; at RGBA8 with a full mip chain a 4096 px texture costs
//! 85 MiB, so four of them cost more than the 256 MiB a showcase tile or a card should take. [`plan`] reads each
//! texture's size from its header (no decode), bills it (RGBA8, the full mip chain: `w * h * 4 * 4/3`), and holds the
//! total to a [`TextureBudget`]:
//!
//! - [`Policy::Downscale`] halves the costliest texture again and again (never under [`MIN_SIDE`] px) until the total
//!   fits; only if every texture is at the floor and the total is still over does it refuse the costliest.
//! - [`Policy::Refuse`] keeps every texture whole and refuses the costliest until the total fits.
//!
//! A refused texture is not decoded and its material draws with its factor alone (a flat normal, a white mask). Every
//! texture's [`Fate`] is said in the report ([`Residency::lines`]), and a texture wider than the device's limit is
//! brought under it first. The ASTC 4x4 path (a quarter of RGBA8's bytes) waits on an encoder; until then the bill is
//! RGBA8's.

use std::fmt;

/// The smallest side a downscale goes to.
pub const MIN_SIDE: u32 = 64;
/// The default budget: 256 MiB of texture memory for one model.
pub const DEFAULT_BUDGET_BYTES: u64 = 256 << 20;

/// What to do when the textures cost more than the budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    Downscale,
    Refuse,
}

/// A model's texture budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureBudget {
    pub bytes: u64,
    pub policy: Policy,
    /// The device's largest texture side (`Limits::max_texture_dimension_2d`).
    pub max_side: u32,
}

impl Default for TextureBudget {
    fn default() -> TextureBudget {
        TextureBudget {
            bytes: DEFAULT_BUDGET_BYTES,
            policy: Policy::Downscale,
            max_side: 8192,
        }
    }
}

/// What happened to one texture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Resident at its own size.
    Full,
    /// Resident smaller: from the file's size to this one.
    Downscaled { from: (u32, u32), to: (u32, u32) },
    /// Not resident: the budget refused it (its material draws its factor).
    Refused,
    /// Not resident: its header could not be read.
    Unreadable(String),
}

/// One texture's plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    /// Its image's index in the model.
    pub image: usize,
    pub name: String,
    /// Its size in the file (None: unreadable).
    pub source: Option<(u32, u32)>,
    /// Its resident size (None: not resident).
    pub size: Option<(u32, u32)>,
    /// What it costs resident.
    pub bytes: u64,
    pub fate: Fate,
}

/// Every texture's plan and the total.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Residency {
    pub budget: TextureBudget,
    pub textures: Vec<Planned>,
    /// What the file's textures would cost whole.
    pub asked: u64,
    /// What the resident textures cost.
    pub resident: u64,
}

impl Residency {
    /// One plain line per texture and a total, for a report or the tile's side panel.
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.textures.iter().map(Planned::to_string).collect();
        out.push(format!(
            "textures: {} resident of {} asked, budget {} ({:?})",
            mib(self.resident),
            mib(self.asked),
            mib(self.budget.bytes),
            self.budget.policy
        ));
        out
    }

    /// The plan of an image, if it is planned.
    pub fn of(&self, image: usize) -> Option<&Planned> {
        self.textures.iter().find(|t| t.image == image)
    }
}

fn mib(bytes: u64) -> String {
    format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
}

impl fmt::Display for Planned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.fate {
            Fate::Full => {
                let (w, h) = self.size.unwrap_or_default();
                write!(f, "{}: {w}x{h}, {}", self.name, mib(self.bytes))
            }
            Fate::Downscaled { from, to } => write!(
                f,
                "{}: downscaled {}x{} to {}x{}, {}",
                self.name,
                from.0,
                from.1,
                to.0,
                to.1,
                mib(self.bytes)
            ),
            Fate::Refused => {
                let (w, h) = self.source.unwrap_or_default();
                write!(
                    f,
                    "{}: {w}x{h} refused by the budget, drawn with its factor",
                    self.name
                )
            }
            Fate::Unreadable(why) => write!(
                f,
                "{}: unreadable ({why}), drawn with its factor",
                self.name
            ),
        }
    }
}

/// RGBA8 with every mip level down to 1x1.
pub fn bill(size: (u32, u32)) -> u64 {
    let (mut w, mut h) = (u64::from(size.0.max(1)), u64::from(size.1.max(1)));
    let mut total = 0;
    loop {
        total += w * h * 4;
        if w == 1 && h == 1 {
            return total;
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
}

fn halve(size: (u32, u32)) -> (u32, u32) {
    ((size.0 / 2).max(1), (size.1 / 2).max(1))
}

/// An image's size from its header (PNG, JPEG or WebP), without decoding it.
pub fn image_size(bytes: &[u8]) -> Result<(u32, u32), String> {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_dimensions()
        .map_err(|e| e.to_string())
}

/// One texture to plan: its image, its name and its header's size (or why it has none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub image: usize,
    pub name: String,
    pub size: Result<(u32, u32), String>,
}

/// Plans `textures` under `budget`.
pub fn plan(textures: Vec<Asked>, budget: TextureBudget) -> Residency {
    let max_side = budget.max_side.max(MIN_SIDE);
    let mut planned: Vec<Planned> = textures
        .into_iter()
        .map(|Asked { image, name, size }| match size {
            Ok(source) => {
                let mut size = source;
                while size.0 > max_side || size.1 > max_side {
                    size = halve(size);
                }
                Planned {
                    image,
                    name,
                    source: Some(source),
                    size: Some(size),
                    bytes: bill(size),
                    fate: Fate::Full,
                }
            }
            Err(why) => Planned {
                image,
                name,
                source: None,
                size: None,
                bytes: 0,
                fate: Fate::Unreadable(why),
            },
        })
        .collect();
    let asked = planned.iter().filter_map(|p| p.source).map(bill).sum();
    let total = |p: &[Planned]| p.iter().map(|t| t.bytes).sum::<u64>();
    while total(&planned) > budget.bytes {
        let resident = planned.iter_mut().filter(|t| t.size.is_some());
        let shrinkable = |t: &&mut Planned| t.size.is_some_and(|(w, h)| w.max(h) / 2 >= MIN_SIDE);
        let pick = match budget.policy {
            Policy::Downscale => {
                let pool: Vec<&mut Planned> = resident.collect();
                let any_shrinkable = pool.iter().any(&shrinkable);
                pool.into_iter()
                    .filter(|t| !any_shrinkable || shrinkable(t))
                    .max_by_key(|t| t.bytes)
                    .map(|t| (t, any_shrinkable))
            }
            Policy::Refuse => resident.max_by_key(|t| t.bytes).map(|t| (t, false)),
        };
        let Some((t, shrink)) = pick else { break };
        if shrink {
            let size = halve(t.size.unwrap_or((1, 1)));
            t.size = Some(size);
            t.bytes = bill(size);
        } else {
            t.size = None;
            t.bytes = 0;
            t.fate = Fate::Refused;
        }
    }
    for t in &mut planned {
        if let (Some(from), Some(to), Fate::Full) = (t.source, t.size, &t.fate)
            && from != to
        {
            t.fate = Fate::Downscaled { from, to };
        }
    }
    let resident = total(&planned);
    Residency {
        budget,
        textures: planned,
        asked,
        resident,
    }
}

/// One mip level's RGBA8 pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Decodes an image and brings it to `size` (a planned resident size), with its mip chain (a 2x2 box filter).
pub fn decode(bytes: &[u8], size: (u32, u32)) -> Result<Vec<Level>, String> {
    let picture = image::load_from_memory(bytes)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let picture = if picture.dimensions() == size {
        picture
    } else {
        image::imageops::resize(
            &picture,
            size.0,
            size.1,
            image::imageops::FilterType::Triangle,
        )
    };
    let mut levels = vec![Level {
        width: size.0,
        height: size.1,
        rgba: picture.into_raw(),
    }];
    loop {
        let last = levels.last().expect("one level at least");
        if last.width == 1 && last.height == 1 {
            return Ok(levels);
        }
        let next = down(last);
        levels.push(next);
    }
}

/// The next mip level: each pixel the mean of its 2x2 (or 2x1) block.
fn down(level: &Level) -> Level {
    let (w, h) = ((level.width / 2).max(1), (level.height / 2).max(1));
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let at = |x: u32, y: u32| {
        ((y.min(level.height - 1) * level.width + x.min(level.width - 1)) * 4) as usize
    };
    for y in 0..h {
        for x in 0..w {
            let taps = [
                at(2 * x, 2 * y),
                at(2 * x + 1, 2 * y),
                at(2 * x, 2 * y + 1),
                at(2 * x + 1, 2 * y + 1),
            ];
            for c in 0..4 {
                let sum: u32 = taps.iter().map(|t| u32::from(level.rgba[t + c])).sum();
                rgba[((y * w + x) * 4) as usize + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    Level {
        width: w,
        height: h,
        rgba,
    }
}
