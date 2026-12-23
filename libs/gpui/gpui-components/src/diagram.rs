//! Interactive diagrams. The scene owns placement, outlines, labels and hit
//! geometry. A change of ink or selection never goes back through the parser.
use std::rc::Rc;

use crate::theme::{self, Tone};
pub use limu_ascii::Unsupported;
use limu_scene::{Point, Scene};

mod ink;
mod surface;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiagramLook {
    /// Emphasize boundaries without glow, on either ground.
    pub contrast: bool,
    pub accent: gpui::Rgba,
    pub paper: gpui::Rgba,
    pub foreground: gpui::Rgba,
    pub signal: gpui::Rgba,
}

impl Default for DiagramLook {
    fn default() -> Self {
        Self {
            contrast: false,
            accent: theme::ink(Tone::Accent),
            paper: theme::rgb(theme::SLATE_900),
            foreground: theme::ink(Tone::Strong),
            signal: theme::ink(Tone::Info),
        }
    }
}

type Pick = Rc<dyn Fn(&str, usize)>;

#[derive(Clone)]
pub struct DiagramView {
    scene: Rc<Scene>,
    cells: Rc<Result<String, Unsupported>>,
    look: DiagramLook,
    pick: Option<Pick>,
    width: f32,
    selected: Option<usize>,
    details: Vec<(usize, String)>,
}

impl DiagramView {
    /// Parse a small, application-authored diagram. Do not forward arbitrary
    /// tool strings here. Links, images and embedded configuration are not
    /// an extension mechanism for cards.
    pub fn from_mermaid(source: &str, look: &DiagramLook) -> Result<Self, String> {
        if source.len() > 4096
            || source.lines().count() > 64
            || source.contains("%%{")
            || source.trim_start().starts_with("---")
            || source.chars().any(|c| {
                (c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
                    || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
        {
            return Err("Invalid diagram text".into());
        }
        let graph = limu::parse(
            source,
            &limu::ParseOptions {
                limit: Some(4096),
                max_edges: Some(48),
                ..Default::default()
            },
        )
        .map_err(|e| e.to_string())?;
        let options = limu::layout::Options {
            links: false,
            images: false,
            padding: Some(16.),
            ..Default::default()
        };
        let scene = graph.layout(&options).map_err(|e| e.to_string())?;
        if scene.items.is_empty()
            || scene.items.len() > 256
            || ![scene.width, scene.height]
                .iter()
                .all(|&n| n > 0. && n <= 4096.)
            || scene.items.iter().any(|i| {
                i.picture.is_some()
                    || i.link.is_some()
                    || i.label.as_ref().is_some_and(|l| l.rotate != 0.)
            })
        {
            return Err("Unsupported diagram geometry".into());
        }
        let cells = limu_ascii::Cells::default();
        let text = graph
            .layout(&limu::layout::Options {
                measurer: &cells,
                font_size: cells.font_size(),
                snap: Some(cells.grid()),
                max_width: 80. * cells.width,
                direction_breakpoint: f64::INFINITY,
                padding: None,
                ..options
            })
            .map_err(|_| Unsupported {
                diagram: scene.diagram.clone(),
            })
            .and_then(|s| terminal(&s));
        let width = scene.width as f32;
        Ok(Self {
            scene: Rc::new(scene),
            cells: Rc::new(text),
            look: *look,
            pick: None,
            width,
            selected: None,
            details: Vec::new(),
        })
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Only the named, explorable stops. Indices address the original scene
    /// (including its edges and annotations), not a filtered node list.
    pub fn nodes(&self) -> impl Iterator<Item = (usize, String)> + '_ {
        self.scene
            .items
            .iter()
            .enumerate()
            .filter_map(|(index, item)| {
                if !matches!(item.kind, limu_scene::Kind::Node) {
                    return None;
                }
                let name = item
                    .label
                    .as_ref()
                    .map(|l| l.label.text())
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| item.id.clone())?;
                (!name.trim().is_empty()).then_some((index, name))
            })
    }

    pub fn with_look(mut self, look: DiagramLook) -> Self {
        self.look = look;
        self
    }

    pub fn on_item(mut self, pick: impl Fn(&str, usize) + 'static) -> Self {
        self.pick = Some(Rc::new(pick));
        self
    }

    /// Context for the selected item, also read before a keyboard press.
    pub fn with_details(mut self, details: Vec<(usize, String)>) -> Self {
        self.details = details;
        self
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Refit the same scene without disturbing the person's place. A width
    /// that is not above zero (a pass before layout) keeps the last one.
    pub fn fit(&mut self, width: f32, look: DiagramLook) -> bool {
        let width = if width.is_finite() && width > 0. {
            width
        } else {
            self.width
        };
        if self.width == width && self.look == look {
            return false;
        }
        self.width = width;
        self.look = look;
        true
    }

    pub fn presentation(&self) -> (f32, DiagramLook) {
        (self.width, self.look)
    }

    pub fn item_at(&self, [x, y]: [f64; 2], slop: f64) -> Option<(&str, usize)> {
        let index = self.scene.item_at(Point::new(x, y), slop.max(0.))?;
        Some((self.scene.items[index].role.as_str(), index))
    }

    pub fn text_fallback(&self) -> Result<String, Unsupported> {
        self.cells.as_ref().clone()
    }

    /// Scale to the available column, but never silently shrink a label
    /// into a speck. A host can keep its original table in that case.
    pub fn fits(&self, width: f32) -> bool {
        let scale = self.scale(width);
        width.is_finite()
            && width > 0.
            && self.scene.height * scale <= 600.
            && self
                .scene
                .items
                .iter()
                .filter_map(|i| i.label.as_ref())
                .all(|p| p.label.is_empty() || p.label.size * scale >= 11.5)
    }

    /// Content bounds, excluding the detail strip and horizontal gutters.
    pub fn display_size(&self, width: f32) -> [f32; 2] {
        let scale = self.scale(width);
        [self.scene.width, self.scene.height].map(|n| (n * scale) as f32)
    }

    fn scale(&self, width: f32) -> f64 {
        // Give short chains enough room to inspect. Tall flows retain their
        // previous size rather than pushing the detail strip down the page.
        let ceiling = (340. / self.scene.height).clamp(1.05, 1.7);
        (f64::from(width) / self.scene.width).min(ceiling)
    }
}

pub(crate) fn terminal(scene: &Scene) -> Result<String, Unsupported> {
    if scene.width > 4096. || scene.height > 4096. || !limu_ascii::supports(&scene.diagram) {
        return Err(Unsupported {
            diagram: scene.diagram.clone(),
        });
    }
    limu_ascii::render(scene, &Default::default())
}
