//! The tray: an NSStatusItem with a template glyph and a menu built from a snapshot.
//!
//! The shape is gpui-tray's (an NSStatusItem made on GPUI's own run loop, no second loop;
//! gpui-tray's macos.rs:95-176) with the template flag it lacks, and wormhole's generation-stamped menu: every
//! item's tag is `generation << 24 | index`, so a pick from a menu that was rebuilt meanwhile resolves to nothing
//! instead of to whatever now sits at that index. The status button is labeled for accessibility; the menu items'
//! titles are their accessible names.
//!
//! Main thread only, like every AppKit call. Dropping the [`Tray`] removes the status item. [`anchor`] turns a click on
//! the item into a dropdown's place under it ([`Tray::on_click`]).

pub mod anchor;

use std::cell::RefCell;
use std::fmt;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{
    define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSAccessibility, NSBitmapImageRep, NSDeviceRGBColorSpace, NSImage, NSImageRep, NSMenu,
    NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{NSObjectProtocol, NSSize, NSString};

/// Bits of a tag that hold the item's index; the generation sits above them.
const INDEX_BITS: u32 = 24;

/// One menu entry: a stable id (what a pick reports), its title (also its accessible name) and whether it is enabled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    pub id: String,
    pub title: String,
    pub enabled: bool,
    /// A separator line, never a pick (its id and title are empty).
    pub separator: bool,
    /// The item draws AppKit's checkmark (`NSControlStateValueOn`), a toggle that is on.
    pub checked: bool,
}

impl TrayItem {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        TrayItem {
            id: id.into(),
            title: title.into(),
            enabled: true,
            separator: false,
            checked: false,
        }
    }

    /// A separator line between groups of items (AppKit's `separatorItem`); it resolves to no pick.
    pub fn separator() -> Self {
        TrayItem {
            id: String::new(),
            title: String::new(),
            enabled: false,
            separator: true,
            checked: false,
        }
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }

    /// The item with its checkmark on or off (a toggle's state).
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }
}

/// A snapshot of the menu: its items and the generation that stamps their tags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenu {
    generation: u32,
    items: Vec<TrayItem>,
}

impl TrayMenu {
    /// The first snapshot (generation 1).
    pub fn new(items: Vec<TrayItem>) -> Self {
        TrayMenu {
            generation: 1,
            items,
        }
    }

    /// The next snapshot: the same ids keep meaning the same picks; every tag changes generation.
    pub fn next(&self, items: Vec<TrayItem>) -> Self {
        let generation = (self.generation + 1) & 0x7f_ffff;
        TrayMenu {
            generation: generation.max(1),
            items,
        }
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub fn items(&self) -> &[TrayItem] {
        &self.items
    }

    /// The tag of the item at `index`.
    pub fn tag(&self, index: usize) -> isize {
        ((self.generation as isize) << INDEX_BITS) | (index as isize & ((1 << INDEX_BITS) - 1))
    }

    /// The id a tag picks in THIS snapshot; a tag of another generation, or past the end, picks nothing.
    pub fn resolve(&self, tag: isize) -> Option<&str> {
        if tag < 0 || (tag >> INDEX_BITS) as u32 != self.generation {
            return None;
        }
        let index = (tag & ((1 << INDEX_BITS) - 1)) as usize;
        self.items
            .get(index)
            .filter(|item| !item.separator)
            .map(|item| item.id.as_str())
    }
}

/// The conversation window's tray: Open conversation window, Quit.
pub fn conversation_menu() -> TrayMenu {
    TrayMenu::new(vec![
        TrayItem::new("open-conversation", "Open conversation window"),
        TrayItem::new("quit", "Quit"),
    ])
}

/// Why the tray could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayError {
    NotMainThread,
    /// The status item came without a button (AppKit gives one to every variable-length item).
    NoButton,
}

impl fmt::Display for TrayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrayError::NotMainThread => write!(f, "the tray is made on the main thread"),
            TrayError::NoButton => write!(f, "the status item has no button"),
        }
    }
}

impl std::error::Error for TrayError {}

/// What AppKit holds, read back: the generation shown, whether the glyph is a template image, the button's
/// accessibility label, and each item's title, tag and enabled flag (a separator reads as an empty, disabled title).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayReadback {
    pub generation: u32,
    pub has_image: bool,
    pub template: bool,
    pub label: Option<String>,
    pub items: Vec<(String, isize, bool)>,
    /// The image's size in whole points (`None` without one).
    pub image_points: Option<(u32, u32)>,
    /// The button draws dimmed (AppKit's `appearsDisabled`).
    pub dimmed: bool,
    /// The titles of the items that draw a checkmark.
    pub checked: Vec<String>,
}

struct TargetIvars {
    menu: RefCell<TrayMenu>,
    on_pick: Box<dyn Fn(&str)>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the target is main-thread-only like its menu.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VulpineTrayTarget"]
    #[ivars = TargetIvars]
    struct TrayTarget;

    unsafe impl NSObjectProtocol for TrayTarget {}

    impl TrayTarget {
        /// Every item's action: resolve the item's tag in the current snapshot and report the id.
        #[unsafe(method(pick:))]
        fn pick(&self, sender: &NSMenuItem) {
            let id = self
                .ivars()
                .menu
                .borrow()
                .resolve(sender.tag())
                .map(str::to_owned);
            // The snapshot borrow ends before the callback, which may rebuild the menu.
            if let Some(id) = id {
                (self.ivars().on_pick)(&id);
            }
        }
    }
);

impl TrayTarget {
    fn new(mtm: MainThreadMarker, ivars: TargetIvars) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSObject's designated initializer.
        unsafe { msg_send![super(this), init] }
    }
}

/// An NSStatusItem in the menu bar with a menu built from a [`TrayMenu`].
pub struct Tray {
    item: Retained<NSStatusItem>,
    menu: Retained<NSMenu>,
    target: Retained<TrayTarget>,
    mtm: MainThreadMarker,
    /// The click's target once [`Tray::on_click`] took the click from the menu.
    click: Option<Retained<anchor::ClickTarget>>,
}

impl Tray {
    /// Put a status item in the menu bar: the SF Symbol `symbol` as a template image (the menu bar tints it for
    /// light, dark and highlighted), `label` as the button's accessible name (and its title when the symbol is
    /// missing), the menu from `menu`; a pick calls `on_pick` with the item's id.
    pub fn new(
        label: &str,
        symbol: &str,
        menu: TrayMenu,
        on_pick: impl Fn(&str) + 'static,
    ) -> Result<Tray, TrayError> {
        let mtm = MainThreadMarker::new().ok_or(TrayError::NotMainThread)?;
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let Some(button) = item.button(mtm) else {
            NSStatusBar::systemStatusBar().removeStatusItem(&item);
            return Err(TrayError::NoButton);
        };
        let name = NSString::from_str(label);
        match NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&name),
        ) {
            Some(image) => {
                image.setTemplate(true);
                button.setImage(Some(&image));
            }
            None => button.setTitle(&name),
        }
        NSAccessibility::setAccessibilityLabel(&*button, Some(&name));
        let target = TrayTarget::new(
            mtm,
            TargetIvars {
                menu: RefCell::new(menu),
                on_pick: Box::new(on_pick),
            },
        );
        let ns_menu = NSMenu::new(mtm);
        ns_menu.setAutoenablesItems(false);
        let tray = Tray {
            item,
            menu: ns_menu,
            target,
            mtm,
            click: None,
        };
        tray.fill();
        tray.item.setMenu(Some(&tray.menu));
        Ok(tray)
    }

    /// The snapshot shown now (build the next one with [`TrayMenu::next`]).
    pub fn menu(&self) -> TrayMenu {
        self.target.ivars().menu.borrow().clone()
    }

    /// Show a new snapshot: the NSMenu is rebuilt from it in place (the status item keeps its menu object).
    pub fn update(&self, menu: TrayMenu) {
        *self.target.ivars().menu.borrow_mut() = menu;
        self.fill();
    }

    fn fill(&self) {
        self.menu.removeAllItems();
        let snapshot = self.target.ivars().menu.borrow().clone();
        let target: &AnyObject = &self.target;
        for (index, entry) in snapshot.items().iter().enumerate() {
            if entry.separator {
                self.menu.addItem(&NSMenuItem::separatorItem(self.mtm));
                continue;
            }
            // SAFETY: `pick:` is the target's action, taking the sender.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(self.mtm),
                    &NSString::from_str(&entry.title),
                    Some(sel!(pick:)),
                    &NSString::from_str(""),
                )
            };
            // SAFETY: the target outlives the menu (both are the tray's).
            unsafe { item.setTarget(Some(target)) };
            item.setTag(snapshot.tag(index));
            item.setEnabled(entry.enabled);
            // AppKit's checkmark (NSControlStateValueOn is 1, Off 0); `setState:` is NSMenuItem's own.
            let state: isize = isize::from(entry.checked);
            // SAFETY: `setState:` takes an NSInteger and returns nothing.
            let _: () = unsafe { msg_send![&*item, setState: state] };
            self.menu.addItem(&item);
        }
    }

    /// Show the SF Symbol `symbol` (a template image) and name the button `label`, as [`Tray::new`] does; a missing
    /// symbol leaves `label` as the button's title. `false` when the item has no button.
    pub fn set_symbol(&self, symbol: &str, label: &str) -> bool {
        let Some(button) = self.item.button(self.mtm) else {
            return false;
        };
        let name = NSString::from_str(label);
        match NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(symbol),
            Some(&name),
        ) {
            Some(image) => {
                image.setTemplate(true);
                button.setImage(Some(&image));
                button.setTitle(&NSString::from_str(""));
            }
            None => {
                button.setImage(None);
                button.setTitle(&name);
            }
        }
        NSAccessibility::setAccessibilityLabel(&*button, Some(&name));
        true
    }

    /// Show a drawn template image instead of the symbol: `alpha` (one byte a pixel, row after row, `width` x `height`
    /// device pixels at `scale` pixels a point) is the image's coverage, and the menu bar tints it for light, dark and
    /// highlighted bars. A dot-matrix readout (`surface3d::dotmatrix::readout`) is one. `false` when the bytes do not
    /// make an image (the symbol stays).
    pub fn set_template_alpha(&self, width: u32, height: u32, scale: u32, alpha: &[u8]) -> bool {
        self.set_template(width, height, scale, alpha, None)
    }

    /// Show a drawn [`TemplateGlyph`] (an app's own mark) and name the button `label`; `false` when the glyph's bytes
    /// do not make an image (the button keeps what it showed).
    pub fn set_glyph(&self, glyph: &TemplateGlyph, label: &str) -> bool {
        self.set_template(
            glyph.width,
            glyph.height,
            glyph.scale,
            &glyph.alpha,
            Some(label),
        )
    }

    /// Rename the button (its accessible name) and keep its image.
    pub fn set_label(&self, label: &str) -> bool {
        let Some(button) = self.item.button(self.mtm) else {
            return false;
        };
        NSAccessibility::setAccessibilityLabel(&*button, Some(&NSString::from_str(label)));
        true
    }

    /// Words beside the button's image (a count: "3"); empty leaves the image alone. `false` when the item has no
    /// button.
    pub fn set_title(&self, title: &str) -> bool {
        let Some(button) = self.item.button(self.mtm) else {
            return false;
        };
        button.setTitle(&NSString::from_str(title));
        // NSImageLeft (2): the title sits right of the image; `setImagePosition:` takes an NSCellImagePosition (an
        // NSUInteger) and returns nothing.
        let position: usize = if title.is_empty() { 1 } else { 2 };
        // SAFETY: `setImagePosition:` is NSButton's own, called on the main thread with a valid position.
        let _: () = unsafe { msg_send![&*button, setImagePosition: position] };
        true
    }

    /// Draw the button dimmed (AppKit's `appearsDisabled`, how the menu bar says "inactive": a template image has no
    /// color) or not. The menu still opens.
    pub fn set_dimmed(&self, dimmed: bool) -> bool {
        let Some(button) = self.item.button(self.mtm) else {
            return false;
        };
        button.setAppearsDisabled(dimmed);
        true
    }

    fn set_template(
        &self,
        width: u32,
        height: u32,
        scale: u32,
        alpha: &[u8],
        label: Option<&str>,
    ) -> bool {
        let scale = f64::from(scale.max(1));
        let points = NSSize::new(f64::from(width) / scale, f64::from(height) / scale);
        let Some(image) = template_image(width, height, points, alpha) else {
            return false;
        };
        let Some(button) = self.item.button(self.mtm) else {
            return false;
        };
        if let Some(label) = label {
            let name = NSString::from_str(label);
            image.setAccessibilityDescription(Some(&name));
            button.setTitle(&NSString::from_str(""));
            NSAccessibility::setAccessibilityLabel(&*button, Some(&name));
        }
        button.setImage(Some(&image));
        true
    }

    /// Act as if the item at `index` was picked (AppKit's own `performActionForItemAtIndex:`; for tests).
    pub fn pick_at(&self, index: usize) {
        self.menu.performActionForItemAtIndex(index as isize);
    }

    /// What AppKit holds now.
    pub fn read_back(&self) -> TrayReadback {
        let button = self.item.button(self.mtm);
        let image = button.as_ref().and_then(|button| button.image());
        let label = button.as_ref().and_then(|button| {
            NSAccessibility::accessibilityLabel(&**button).map(|label| label.to_string())
        });
        let items = (0..self.menu.numberOfItems())
            .filter_map(|index| self.menu.itemAtIndex(index))
            .map(|item| (item.title().to_string(), item.tag(), item.isEnabled()))
            .collect();
        let dimmed = button
            .as_ref()
            .is_some_and(|button| button.appearsDisabled());
        let checked = (0..self.menu.numberOfItems())
            .filter_map(|index| self.menu.itemAtIndex(index))
            .filter(|item| {
                // SAFETY: `state` takes nothing and returns an NSInteger.
                let state: isize = unsafe { msg_send![&**item, state] };
                state == 1
            })
            .map(|item| item.title().to_string())
            .collect();
        TrayReadback {
            generation: self.target.ivars().menu.borrow().generation(),
            has_image: image.is_some(),
            template: image.as_ref().is_some_and(|image| image.isTemplate()),
            label,
            items,
            image_points: image.map(|image| {
                let size = image.size();
                (size.width.round() as u32, size.height.round() as u32)
            }),
            dimmed,
            checked,
        }
    }
}

/// A template image of `width` x `height` black pixels whose coverage is `alpha` (one byte a pixel), `points` in size,
/// built as raw pixels in an NSBitmapImageRep. No codec runs: an NSImage read from TIFF bytes went through ImageIO's
/// TIFF reader, which crashed a sandboxed launch (SIGBUS in `SetupTIFFErrorHandler`). `None` when `alpha` is not
/// `width` x `height`, the image is empty, or AppKit gives no buffer.
fn template_image(
    width: u32,
    height: u32,
    points: NSSize,
    alpha: &[u8],
) -> Option<Retained<NSImage>> {
    let pixels = (width as usize).checked_mul(height as usize)?;
    if pixels == 0 || alpha.len() != pixels {
        return None;
    }
    let (wide, high) = (isize::try_from(width).ok()?, isize::try_from(height).ok()?);
    // SAFETY: null planes ask AppKit to allocate the buffer; the color space name is AppKit's own constant.
    let rep = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            wide,
            high,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            wide.checked_mul(4)?,
            32,
        )
    }?;
    let data = rep.bitmapData();
    if data.is_null() {
        return None;
    }
    // SAFETY: AppKit allocated bytesPerRow (4 * width) x height bytes for the rep, which outlives this borrow.
    let buffer = unsafe { std::slice::from_raw_parts_mut(data, pixels * 4) };
    // Black with the coverage as alpha (premultiplied black is still all zeros), as a template image wants.
    for (pixel, coverage) in buffer.as_chunks_mut::<4>().0.iter_mut().zip(alpha) {
        *pixel = [0, 0, 0, *coverage];
    }
    rep.setSize(points);
    let image = NSImage::initWithSize(NSImage::alloc(), points);
    let rep: &NSImageRep = &rep;
    image.addRepresentation(rep);
    image.setTemplate(true);
    Some(image)
}

/// An uncompressed little-endian TIFF of a black image whose alpha is `alpha` (one byte a pixel); `None` when `alpha`
/// is not `width` x `height` or the image is empty. (The tray drew from these bytes before the change; kept for callers
/// that want the bytes, such as a file a review opens.)
pub fn template_tiff(width: u32, height: u32, alpha: &[u8]) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || alpha.len() != (width as usize) * (height as usize) {
        return None;
    }
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    // the header (8 bytes), eleven directory entries, the four bits-per-sample shorts, then the pixels
    let entries = 11u32;
    let ifd = 8u32;
    let bits_at = ifd + 2 + entries * 12 + 4;
    let pixels_at = bits_at + 8;
    let bytes = width.checked_mul(height)?.checked_mul(4)?;
    let mut out = Vec::with_capacity(pixels_at as usize + bytes as usize);
    out.extend_from_slice(b"II");
    out.extend_from_slice(&42u16.to_le_bytes());
    out.extend_from_slice(&ifd.to_le_bytes());
    out.extend_from_slice(&(entries as u16).to_le_bytes());
    let mut entry = |tag: u16, kind: u16, count: u32, value: u32| {
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    };
    entry(256, LONG, 1, width); // ImageWidth
    entry(257, LONG, 1, height); // ImageLength
    entry(258, SHORT, 4, bits_at); // BitsPerSample: 8, 8, 8, 8
    entry(259, SHORT, 1, 1); // Compression: none
    entry(262, SHORT, 1, 2); // PhotometricInterpretation: RGB
    entry(273, LONG, 1, pixels_at); // StripOffsets
    entry(277, SHORT, 1, 4); // SamplesPerPixel
    entry(278, LONG, 1, height); // RowsPerStrip
    entry(279, LONG, 1, bytes); // StripByteCounts
    entry(284, SHORT, 1, 1); // PlanarConfiguration: chunky
    entry(338, SHORT, 1, 2); // ExtraSamples: unassociated alpha
    out.extend_from_slice(&0u32.to_le_bytes());
    for _ in 0..4 {
        out.extend_from_slice(&8u16.to_le_bytes());
    }
    for a in alpha {
        out.extend_from_slice(&[0, 0, 0, *a]);
    }
    Some(out)
}

/// Straight pieces a `Q` curve is flattened into.
const QUAD_STEPS: u32 = 8;

/// Samples a pixel takes along each axis when a path is filled (4 x 4 = 16 coverage levels).
const SAMPLES: u32 = 4;

/// A drawn template image for a status item, such as an app's own mark: coverage bytes (one a pixel, row after row) at
/// `scale` pixels a point, which the menu bar tints for light, dark and highlighted bars.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateGlyph {
    pub width: u32,
    pub height: u32,
    pub scale: u32,
    pub alpha: Vec<u8>,
}

impl TemplateGlyph {
    /// Fill an SVG path made of straight segments (absolute `M`, `L`, `H`, `V` and `Z`, even-odd as
    /// `fill-rule="evenodd"`) drawn in a `view_box` square into a `points` x `points` image at `scale` pixels a
    /// point, 4 x 4 samples a pixel. `None` for a curve or any other command, a path with no area, or a zero size.
    pub fn from_path(d: &str, view_box: f32, points: u32, scale: u32) -> Option<TemplateGlyph> {
        Self::from_paths(&[(d, (0.0, 0.0))], view_box, points, scale)
    }

    /// Several paths, each moved by its `(x, y)` offset (an SVG `translate`), filled together even-odd: a path inside
    /// another is a hole in it. The same limits as `from_path`, whose `d` may also hold `Q` curves (flattened).
    pub fn from_paths(
        parts: &[(&str, (f32, f32))],
        view_box: f32,
        points: u32,
        scale: u32,
    ) -> Option<TemplateGlyph> {
        let side = points.checked_mul(scale).filter(|side| *side > 0)?;
        if view_box.is_nan() || view_box <= 0.0 {
            return None;
        }
        let to_px = side as f32 / view_box;
        let mut rings = Vec::new();
        for (d, (dx, dy)) in parts {
            for ring in straight_subpaths(d)? {
                rings.push(
                    ring.iter()
                        .map(|(x, y)| ((x + dx) * to_px, (y + dy) * to_px))
                        .collect::<Vec<(f32, f32)>>(),
                );
            }
        }
        let edges: Vec<[(f32, f32); 2]> = rings
            .iter()
            .flat_map(|ring| (0..ring.len()).map(move |i| [ring[i], ring[(i + 1) % ring.len()]]))
            .filter(|[a, b]| a.1 != b.1)
            .collect();
        if edges.is_empty() {
            return None;
        }
        let per_side = (side * SAMPLES) as usize;
        let mut hits = vec![0u32; (side * side) as usize];
        let mut crossings = Vec::new();
        for row in 0..per_side {
            let y = (row as f32 + 0.5) / SAMPLES as f32;
            crossings.clear();
            crossings.extend(
                edges
                    .iter()
                    .filter(|[(_, y0), (_, y1)]| (*y0 <= y) != (*y1 <= y))
                    .map(|[(x0, y0), (x1, y1)]| x0 + (y - y0) * (x1 - x0) / (y1 - y0)),
            );
            crossings.sort_by(f32::total_cmp);
            let line = (row / SAMPLES as usize) * side as usize;
            for [enter, leave] in crossings.as_chunks::<2>().0 {
                // the sample columns whose centers sit inside the span
                let first = (enter * SAMPLES as f32 - 0.5).ceil().max(0.0) as usize;
                let end = ((leave * SAMPLES as f32 - 0.5).ceil().max(0.0) as usize).min(per_side);
                for column in first..end {
                    hits[line + column / SAMPLES as usize] += 1;
                }
            }
        }
        let full = SAMPLES * SAMPLES;
        let alpha: Vec<u8> = hits
            .iter()
            .map(|hit| ((hit * 255 + full / 2) / full) as u8)
            .collect();
        alpha.iter().any(|a| *a > 0).then_some(TemplateGlyph {
            width: side,
            height: side,
            scale,
            alpha,
        })
    }

    /// The coverage at pixel (`x`, `y`); 0 outside the image.
    pub fn coverage(&self, x: u32, y: u32) -> u8 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        self.alpha[(y * self.width + x) as usize]
    }
}

/// The closed rings of a straight-segment SVG path, or `None` when it holds another command or a bad number.
fn straight_subpaths(d: &str) -> Option<Vec<Vec<(f32, f32)>>> {
    let mut rings: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut ring: Vec<(f32, f32)> = Vec::new();
    let mut numbers: Vec<f32> = Vec::new();
    let mut command: Option<char> = None;
    let mut at = (0.0f32, 0.0f32);
    // Applies `command` to the numbers read since it (an `M` with more pairs goes on as `L`, as SVG says).
    let mut flush = |command: Option<char>,
                     numbers: &mut Vec<f32>,
                     ring: &mut Vec<(f32, f32)>,
                     rings: &mut Vec<Vec<(f32, f32)>>|
     -> Option<()> {
        let Some(command) = command else {
            return numbers.is_empty().then_some(());
        };
        match command {
            'M' | 'L' => {
                if !numbers.len().is_multiple_of(2) || numbers.is_empty() {
                    return None;
                }
                for (index, [x, y]) in numbers.as_chunks::<2>().0.iter().enumerate() {
                    if command == 'M' && index == 0 && !ring.is_empty() {
                        rings.push(std::mem::take(ring));
                    }
                    at = (*x, *y);
                    ring.push(at);
                }
            }
            'Q' => {
                if !numbers.len().is_multiple_of(4) || numbers.is_empty() {
                    return None;
                }
                for [cx, cy, x, y] in numbers.as_chunks::<4>().0 {
                    let from = at;
                    for step in 1..=QUAD_STEPS {
                        let t = step as f32 / QUAD_STEPS as f32;
                        let u = 1.0 - t;
                        ring.push((
                            u * u * from.0 + 2.0 * u * t * cx + t * t * x,
                            u * u * from.1 + 2.0 * u * t * cy + t * t * y,
                        ));
                    }
                    at = (*x, *y);
                }
            }
            'H' | 'V' => {
                if numbers.is_empty() {
                    return None;
                }
                for value in numbers.iter() {
                    at = if command == 'H' {
                        (*value, at.1)
                    } else {
                        (at.0, *value)
                    };
                    ring.push(at);
                }
            }
            'Z' => {
                if !numbers.is_empty() {
                    return None;
                }
                if let Some(start) = ring.first().copied() {
                    rings.push(std::mem::take(ring));
                    at = start;
                }
            }
            _ => return None,
        }
        numbers.clear();
        Some(())
    };
    let mut token = String::new();
    let end_number = |token: &mut String, numbers: &mut Vec<f32>| -> Option<()> {
        if !token.is_empty() {
            numbers.push(token.parse().ok()?);
            token.clear();
        }
        Some(())
    };
    for c in d.chars() {
        match c {
            '0'..='9' | '.' => token.push(c),
            '-' | '+' if !token.ends_with(['e', 'E']) => {
                end_number(&mut token, &mut numbers)?;
                token.push(c);
            }
            '-' | '+' | 'e' | 'E' if !token.is_empty() => token.push(c),
            ' ' | ',' | '\n' | '\t' | '\r' => end_number(&mut token, &mut numbers)?,
            'M' | 'L' | 'Q' | 'H' | 'V' | 'Z' | 'z' => {
                end_number(&mut token, &mut numbers)?;
                flush(command, &mut numbers, &mut ring, &mut rings)?;
                command = Some(c.to_ascii_uppercase());
            }
            _ => return None,
        }
    }
    end_number(&mut token, &mut numbers)?;
    flush(command, &mut numbers, &mut ring, &mut rings)?;
    if !ring.is_empty() {
        rings.push(ring);
    }
    rings.retain(|ring| ring.len() >= 3);
    Some(rings)
}

impl Drop for Tray {
    fn drop(&mut self) {
        NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_carry_the_generation() {
        let first = conversation_menu();
        assert_eq!(first.generation(), 1);
        assert_eq!(first.resolve(first.tag(0)), Some("open-conversation"));
        assert_eq!(first.resolve(first.tag(1)), Some("quit"));
        assert_eq!(first.resolve(first.tag(2)), None, "past the end");
        let second = first.next(first.items().to_vec());
        assert_eq!(second.generation(), 2);
        assert_ne!(first.tag(0), second.tag(0));
        assert_eq!(second.resolve(first.tag(0)), None, "a stale generation");
        assert_eq!(second.resolve(second.tag(1)), Some("quit"));
        assert_eq!(second.resolve(-1), None);
    }

    #[test]
    fn a_template_image_is_raw_pixels_at_its_point_size() {
        let points = NSSize::new(2.0, 1.0);
        assert!(
            template_image(2, 2, points, &[255; 3]).is_none(),
            "the wrong size"
        );
        assert!(template_image(0, 1, points, &[]).is_none(), "empty");
        let image =
            template_image(4, 2, points, &[255, 0, 128, 0, 0, 255, 0, 64]).expect("an image");
        assert!(image.isTemplate());
        assert_eq!((image.size().width, image.size().height), (2.0, 1.0));
        let reps = image.representations();
        assert_eq!(reps.count(), 1, "one bitmap, no decoded file");
        let rep = reps.objectAtIndex(0);
        assert_eq!((rep.pixelsWide(), rep.pixelsHigh()), (4, 2));
    }

    #[test]
    fn a_template_tiff_holds_the_alpha_after_its_directory() {
        assert_eq!(template_tiff(2, 2, &[255; 3]), None, "the wrong size");
        assert_eq!(template_tiff(0, 1, &[]), None, "empty");
        let tiff = template_tiff(3, 2, &[255, 0, 255, 0, 255, 0]).expect("a tiff");
        assert_eq!(&tiff[..4], b"II\x2a\x00");
        let pixels = u32::from_le_bytes(
            tiff[8 + 2 + 5 * 12 + 8..8 + 2 + 5 * 12 + 12]
                .try_into()
                .unwrap(),
        );
        assert_eq!(
            pixels as usize,
            tiff.len() - 3 * 2 * 4,
            "StripOffsets points at the pixels"
        );
        assert_eq!(
            &tiff[pixels as usize..pixels as usize + 8],
            &[0, 0, 0, 255, 0, 0, 0, 0]
        );
    }

    #[test]
    fn the_generation_wraps_without_reaching_zero() {
        let mut menu = conversation_menu();
        menu.generation = 0x7f_ffff;
        let next = menu.next(menu.items().to_vec());
        assert_eq!(next.generation(), 1);
        assert!(next.tag(0) > 0);
    }

    #[test]
    fn a_separator_is_never_a_pick() {
        let menu = TrayMenu::new(vec![
            TrayItem::new("open", "Open"),
            TrayItem::separator(),
            TrayItem::new("quit", "Quit"),
        ]);
        assert_eq!(menu.resolve(menu.tag(0)), Some("open"));
        assert_eq!(menu.resolve(menu.tag(1)), None, "the separator");
        assert_eq!(menu.resolve(menu.tag(2)), Some("quit"));
        let line = TrayItem::separator();
        assert!(line.separator && !line.enabled && line.id.is_empty());
    }

    /// A path inside another is a hole (even-odd), a `translate` moves it, and a `Q` curve is filled.
    #[test]
    fn paths_fill_together_with_holes_offsets_and_quadratic_curves() {
        // a 10-unit box at 1 point = 1 unit (scale 1): a full box with a 2 x 2 hole at (2..4, 2..4)
        let outer = "M0 0L10 0L10 10L0 10Z";
        let hole = "M0 0L2 0L2 2L0 2Z";
        let glyph =
            TemplateGlyph::from_paths(&[(outer, (0.0, 0.0)), (hole, (2.0, 2.0))], 10.0, 10, 1)
                .expect("a glyph");
        assert_eq!(glyph.coverage(1, 1), 255);
        assert_eq!(glyph.coverage(2, 2), 0, "the moved hole");
        assert_eq!(glyph.coverage(3, 3), 0, "the moved hole");
        assert_eq!(glyph.coverage(4, 4), 255, "past the hole");
        // a half-box triangle's hypotenuse as a Q curve with its control point on the line: the same fill
        let curved = TemplateGlyph::from_path("M0 0L10 0Q5 5 0 10Z", 10.0, 10, 1).expect("a glyph");
        let straight = TemplateGlyph::from_path("M0 0L10 0L0 10Z", 10.0, 10, 1).expect("a glyph");
        assert_eq!(curved, straight);
        assert_eq!(
            TemplateGlyph::from_path("M0 0L10 0Q5 5 0Z", 10.0, 10, 1),
            None,
            "a Q needs its four numbers"
        );
    }

    #[test]
    fn a_square_path_fills_its_pixels_and_only_them() {
        // the left half of a 10-unit box, into 4 x 4 points at 2x: columns 0..4 full, 4..8 empty
        let glyph = TemplateGlyph::from_path("M0 0L5 0L5 10L0 10Z", 10.0, 4, 2).expect("a glyph");
        assert_eq!((glyph.width, glyph.height, glyph.scale), (8, 8, 2));
        assert_eq!(glyph.alpha.len(), 64);
        for y in 0..8 {
            for x in 0..8 {
                let want = if x < 4 { 255 } else { 0 };
                assert_eq!(glyph.coverage(x, y), want, "pixel ({x}, {y})");
            }
        }
        assert_eq!(glyph.coverage(8, 0), 0, "outside the image");
        // a pixel half covered reads half
        let half =
            TemplateGlyph::from_path("M0 0L1.25 0L1.25 10L0 10Z", 10.0, 4, 2).expect("a glyph");
        assert_eq!(half.coverage(0, 0), 255);
        assert_eq!(half.coverage(1, 0), 0);
        let mid =
            TemplateGlyph::from_path("M0 0L0.625 0L0.625 10L0 10Z", 10.0, 4, 2).expect("a glyph");
        assert_eq!(
            mid.coverage(0, 3),
            128,
            "half the samples of the first column"
        );
    }

    #[test]
    fn a_second_ring_cuts_a_hole_even_odd() {
        // the outer box and an inner box, the mono mark's shape (one path, the ears and the V cut out)
        let glyph = TemplateGlyph::from_path(
            "M0 0L10 0L10 10L0 10ZM2.5 2.5L7.5 2.5L7.5 7.5L2.5 7.5Z",
            10.0,
            8,
            1,
        )
        .expect("a glyph");
        assert_eq!(glyph.coverage(0, 0), 255);
        assert_eq!(glyph.coverage(4, 4), 0, "the hole");
        assert_eq!(glyph.coverage(7, 7), 255);
        // H and V, numbers with commas and signs, and pairs after M going on as lines
        let hv = TemplateGlyph::from_path("M0,0 10,0V10H0z", 10.0, 2, 1).expect("H and V");
        assert!(hv.alpha.iter().all(|a| *a == 255), "{:?}", hv.alpha);
        let signed =
            TemplateGlyph::from_path("M-5 -5L10 -5L10 1e1L-5 10Z", 10.0, 2, 1).expect("signs");
        assert!(signed.alpha.iter().all(|a| *a == 255), "{:?}", signed.alpha);
    }

    #[test]
    fn a_curve_or_an_empty_path_draws_nothing() {
        assert_eq!(
            TemplateGlyph::from_path("M0 0C1 1 2 2 3 3Z", 10.0, 4, 2),
            None
        );
        assert_eq!(
            TemplateGlyph::from_path("M0 0L10 0", 10.0, 4, 2),
            None,
            "no area"
        );
        assert_eq!(TemplateGlyph::from_path("", 10.0, 4, 2), None);
        assert_eq!(
            TemplateGlyph::from_path("M0 0L10 0L10 10Z", 10.0, 0, 2),
            None
        );
        assert_eq!(
            TemplateGlyph::from_path("M0 0L10 0L10 10Z", 0.0, 4, 2),
            None
        );
        assert_eq!(
            TemplateGlyph::from_path("M0 0L10", 10.0, 4, 2),
            None,
            "an odd pair"
        );
        assert_eq!(
            TemplateGlyph::from_path("M0 0L1..2 3 4Z", 10.0, 4, 2),
            None,
            "a bad number"
        );
    }
}
