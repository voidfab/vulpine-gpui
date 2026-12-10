//! An app that keeps running in the menu bar when its main window closes.
//!
//! The shape a Tauri app's tray and `prevent_close` give (a close button that hides, a status item with Show and
//! Quit), drawn with the kit's [`Tray`] on GPUI's own run loop:
//!
//! - [`hide_on_close`]: the window's close button (and anything that asks AppKit to close it) orders the window out
//!   instead; the GPUI window, its views and its state stay alive, and an ordered-out window draws no frame (the
//!   platform runs a display link only while the window is visible), so a hidden app is 0 frames at rest;
//! - [`install`]: a status item whose glyph is a [`TrayMark`] (an SF Symbol as a template image, and the words that are
//!   its accessible name and the menu's first, disabled line), then Show and Quit. Show orders the window front again;
//!   Quit quits. [`set_mark`] swaps the mark and rebuilds the menu only when the mark changed. An app with its own mark
//!   draws it instead ([`TrayAppSpec::glyph`], a [`TemplateGlyph`]); then a mark's state is its words and whether the
//!   glyph is dimmed ([`TrayMark::dimmed`]), and separators set the status line, Show and Quit apart;
//! - [`hide`] and [`show`]: the same two moves for a caller's own menu (Close Window on the main window, say);
//! - [`reshow`]: the installed item's window shown again, for the application's reopen handler
//!   (`Application::on_reopen`);
//! - [`set_items`] and [`on_item`]: the app's own items between the status line and Show (toggles with their
//!   checkmarks), rebuilt only when they change, and the handler a pick of one of them runs on GPUI's executor.
//!
//! The window is ordered through [`crate::window_order`]: AppKit never animates its hide or show (set as the close is
//! taken over, [`hide_on_close`]), a hide leaves it clear and a show makes it whole.
//!
//! No app type here: the caller says what the mark means. The AppKit calls are made from a spawned task, outside
//! GPUI's update, because ordering a window out or front re-enters GPUI's window callbacks (`appkit::ns_window`).

use std::rc::Rc;

use gpui::{AnyWindowHandle, App, Global, Window};

use crate::appkit::ns_window;
use crate::tray::{TemplateGlyph, Tray, TrayError, TrayItem, TrayMenu, TrayReadback};

/// The menu's ids: the status line (never enabled), Show, Quit.
pub const STATUS: &str = "status";
pub const SHOW: &str = "show";
pub const QUIT: &str = "quit";

/// What the status item shows: an SF Symbol name (drawn as a template image, so the menu bar tints it) and the words
/// that are its accessible name and the menu's first line. Say the state in the words and the shape in the symbol:
/// a template image has no color. With the app's own glyph ([`TrayAppSpec::glyph`]) the symbol is only the fallback
/// and [`TrayMark::dimmed`] carries the shape's half of the state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMark {
    pub symbol: String,
    pub words: String,
    /// The glyph draws dimmed (AppKit's `appearsDisabled`), the menu bar's "not active".
    pub dimmed: bool,
}

impl TrayMark {
    pub fn new(symbol: impl Into<String>, words: impl Into<String>) -> TrayMark {
        TrayMark {
            symbol: symbol.into(),
            words: words.into(),
            dimmed: false,
        }
    }

    /// The same mark, drawn dimmed.
    pub fn dimmed(mut self) -> TrayMark {
        self.dimmed = true;
        self
    }
}

/// The status item's titles and its first mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayAppSpec {
    /// The status button's name before its mark's words (`"<label>: <words>"` is its accessible name).
    pub label: String,
    pub show_title: String,
    pub quit_title: String,
    pub mark: TrayMark,
    /// The app's own mark drawn as the status item's image in place of the mark's symbol (the symbol stays the fallback
    /// when the glyph makes no image). With it, separators set the status line, Show and Quit apart.
    pub glyph: Option<TemplateGlyph>,
    /// Show activates the app as well as ordering the window front (an app's choice; a test keeps the focus where
    /// it is).
    pub activate_on_show: bool,
}

/// The menu for `mark`: the status line, Show, Quit (a separator after each of the first two when the app draws its
/// own glyph).
pub fn menu_items(spec: &TrayAppSpec, mark: &TrayMark) -> Vec<TrayItem> {
    let status = TrayItem::new(STATUS, mark.words.clone()).disabled();
    let show = TrayItem::new(SHOW, spec.show_title.clone());
    let quit = TrayItem::new(QUIT, spec.quit_title.clone());
    if spec.glyph.is_some() {
        vec![
            status,
            TrayItem::separator(),
            show,
            TrayItem::separator(),
            quit,
        ]
    } else {
        vec![status, show, quit]
    }
}

/// The menu with the app's own items between the status line and Show, set apart by separators (none: exactly
/// [`menu_items`]).
pub fn menu_with(spec: &TrayAppSpec, mark: &TrayMark, extra: &[TrayItem]) -> Vec<TrayItem> {
    let mut items = menu_items(spec, mark);
    if extra.is_empty() {
        return items;
    }
    let mut own = extra.to_vec();
    own.push(TrayItem::separator());
    let at = if spec.glyph.is_some() { 2 } else { 1 };
    if spec.glyph.is_none() {
        own.insert(0, TrayItem::separator());
    }
    items.splice(at..at, own);
    items
}

/// The status button's accessible name for `mark`.
pub fn button_label(spec: &TrayAppSpec, mark: &TrayMark) -> String {
    format!("{}: {}", spec.label, mark.words)
}

/// What a pick of one of the app's own items runs (its id).
type ItemHandler = Rc<dyn Fn(&str, &mut App)>;

/// The installed status item, held for the app's life (dropping it would remove the item).
struct Held {
    window: AnyWindowHandle,
    tray: Tray,
    spec: TrayAppSpec,
    mark: TrayMark,
    /// The spec's glyph is the button's image (else the mark's symbol is).
    drawn: bool,
    /// The app's own items and what a pick of one runs.
    extra: Vec<TrayItem>,
    on_item: Option<ItemHandler>,
}

impl Global for Held {}

/// The window's close orders it out instead (the window stays open, hidden). Register it from inside the window
/// (`open_window`'s build closure, or an update of its handle).
pub fn hide_on_close(window: &Window, cx: &App) {
    // No AppKit fade on the hide (or zoom on the show) from here on.
    crate::window_order::at_once_window(window);
    window.on_window_should_close(cx, |window, cx| {
        hide(window, cx);
        false
    });
}

/// Order `window` out (it stays open; a hidden window draws nothing), clear first.
pub fn hide(window: &Window, cx: &mut App) {
    if let Some(ns) = ns_window(window) {
        cx.spawn(async move |_| crate::window_order::order_out(&ns))
            .detach();
    }
}

/// Order `window` front, whole, and make it key, and activate the app when `activate`.
pub fn show(window: &Window, activate: bool, cx: &mut App) {
    if let Some(ns) = ns_window(window) {
        cx.spawn(async move |_| {
            if activate && let Some(mtm) = objc2::MainThreadMarker::new() {
                #[allow(deprecated)]
                objc2_app_kit::NSApplication::sharedApplication(mtm)
                    .activateIgnoringOtherApps(true);
            }
            crate::window_order::order_in_key(&ns);
        })
        .detach();
    }
}

/// Whether `window` is on screen (AppKit's `isVisible`); `None` without an AppKit window.
pub fn is_shown(window: &Window) -> Option<bool> {
    ns_window(window).map(|ns| ns.isVisible())
}

/// The installed status item's window shown again (and the app activated as its spec says): the reopen handler a
/// dock click runs. `false` with no status item.
pub fn reshow(cx: &mut App) -> bool {
    let Some(held) = cx.try_global::<Held>() else {
        return false;
    };
    let (window, activate) = (held.window, held.spec.activate_on_show);
    window
        .update(cx, |_, window, cx| show(window, activate, cx))
        .is_ok()
}

/// Put the status item in the menu bar for `window` (whose close should already hide it, [`hide_on_close`]): Show
/// orders the window front, Quit quits the app. Held for the app's life; a second call replaces the first.
pub fn install(window: AnyWindowHandle, spec: TrayAppSpec, cx: &mut App) -> Result<(), TrayError> {
    let mark = spec.mark.clone();
    let async_app = cx.to_async();
    let executor = cx.foreground_executor().clone();
    let activate = spec.activate_on_show;
    // A pick runs from AppKit's menu tracking; its action is made on GPUI's executor, never inside the pick, so a
    // pick can never land inside an update.
    let on_pick = move |id: &str| {
        let id = id.to_string();
        let app = async_app.clone();
        executor
            .spawn(async move {
                app.update(|cx| match id.as_str() {
                    SHOW => {
                        window
                            .update(cx, |_, window, cx| show(window, activate, cx))
                            .ok();
                    }
                    QUIT => cx.quit(),
                    other => {
                        let handler = cx
                            .try_global::<Held>()
                            .and_then(|held| held.on_item.clone());
                        if let Some(handler) = handler {
                            handler(other, cx);
                        }
                    }
                });
            })
            .detach();
    };
    let label = button_label(&spec, &mark);
    let tray = Tray::new(
        &label,
        &mark.symbol,
        TrayMenu::new(menu_items(&spec, &mark)),
        on_pick,
    )?;
    let drawn = spec
        .glyph
        .as_ref()
        .is_some_and(|glyph| tray.set_glyph(glyph, &label));
    tray.set_dimmed(mark.dimmed);
    cx.set_global(Held {
        window,
        tray,
        spec,
        mark,
        drawn,
        extra: Vec::new(),
        on_item: None,
    });
    Ok(())
}

/// The app's own items (ids other than the status line, Show and Quit). The menu is rebuilt only when they changed, so
/// a caller may call it on every update. `false` with no status item.
pub fn set_items(items: Vec<TrayItem>, cx: &mut App) -> bool {
    let Some(held) = cx.try_global::<Held>() else {
        return false;
    };
    if held.extra == items {
        return true;
    }
    held.tray.update(
        held.tray
            .menu()
            .next(menu_with(&held.spec, &held.mark, &items)),
    );
    cx.global_mut::<Held>().extra = items;
    true
}

/// What a pick of one of the app's own items runs (its id), on GPUI's executor. `false` with no status item.
pub fn on_item(handler: impl Fn(&str, &mut App) + 'static, cx: &mut App) -> bool {
    if cx.try_global::<Held>().is_none() {
        return false;
    }
    cx.global_mut::<Held>().on_item = Some(Rc::new(handler));
    true
}

/// Show `mark`: the glyph, the button's name and the status line. Nothing changes (no menu rebuild, no AppKit call)
/// when it is the mark already shown, so a caller may call it on every update. `false` with no status item.
pub fn set_mark(mark: TrayMark, cx: &mut App) -> bool {
    let Some(held) = cx.try_global::<Held>() else {
        return false;
    };
    if held.mark == mark {
        return true;
    }
    let label = button_label(&held.spec, &mark);
    // The app's drawn glyph stays; a symbol mark swaps its image.
    if held.drawn {
        held.tray.set_label(&label);
    } else {
        held.tray.set_symbol(&mark.symbol, &label);
    }
    held.tray.set_dimmed(mark.dimmed);
    held.tray.update(
        held.tray
            .menu()
            .next(menu_with(&held.spec, &mark, &held.extra)),
    );
    cx.global_mut::<Held>().mark = mark;
    true
}

/// What AppKit holds for the status item now; `None` with no status item.
pub fn read_back(cx: &App) -> Option<TrayReadback> {
    cx.try_global::<Held>().map(|held| held.tray.read_back())
}

/// Act as if the menu item `id` was picked (AppKit's own action; for tests). `false` when no item has that id.
pub fn pick(id: &str, cx: &App) -> bool {
    let Some(held) = cx.try_global::<Held>() else {
        return false;
    };
    match held
        .tray
        .menu()
        .items()
        .iter()
        .position(|item| !item.separator && item.id == id)
    {
        Some(index) => {
            held.tray.pick_at(index);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> TrayAppSpec {
        TrayAppSpec {
            label: "Demo".into(),
            show_title: "Show Demo".into(),
            quit_title: "Quit Demo".into(),
            mark: TrayMark::new("circle", "checking"),
            glyph: None,
            activate_on_show: false,
        }
    }

    #[test]
    fn an_app_glyph_sets_the_menu_apart_with_separators() {
        let mut spec = spec();
        spec.glyph = TemplateGlyph::from_path("M0 0L10 0L10 10L0 10Z", 10.0, 18, 2);
        assert!(spec.glyph.is_some());
        let items = menu_items(&spec, &TrayMark::new("circle", "down").dimmed());
        let shape: Vec<(&str, bool)> = items
            .iter()
            .map(|item| (item.id.as_str(), item.separator))
            .collect();
        assert_eq!(
            shape,
            [
                (STATUS, false),
                ("", true),
                (SHOW, false),
                ("", true),
                (QUIT, false)
            ]
        );
        assert_eq!(items[0].title, "down");
    }

    #[test]
    fn a_dimmed_mark_is_a_new_mark() {
        let up = TrayMark::new("circle", "up");
        assert!(!up.dimmed);
        let dim = up.clone().dimmed();
        assert!(dim.dimmed);
        assert_ne!(up, dim, "set_mark redraws when only the dimming changed");
    }

    #[test]
    fn the_menu_is_the_status_line_then_show_then_quit() {
        let spec = spec();
        let items = menu_items(&spec, &TrayMark::new("circle.fill", "up"));
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, [STATUS, SHOW, QUIT]);
        assert_eq!(items[0].title, "up");
        assert!(!items[0].enabled, "the status line is never a pick");
        assert!(items[1].enabled && items[2].enabled);
        assert_eq!(items[1].title, "Show Demo");
        assert_eq!(items[2].title, "Quit Demo");
    }

    #[test]
    fn the_apps_own_items_sit_between_the_status_line_and_show() {
        let mut spec = spec();
        let mark = TrayMark::new("circle", "up");
        assert_eq!(menu_with(&spec, &mark, &[]), menu_items(&spec, &mark));
        let own = [
            TrayItem::new("mute", "Puck: Mute mic").checked(true),
            TrayItem::new("off", "Puck: Turn off"),
        ];
        let ids = |items: &[TrayItem]| -> Vec<String> {
            items
                .iter()
                .map(|item| {
                    if item.separator {
                        "-".to_string()
                    } else {
                        item.id.clone()
                    }
                })
                .collect()
        };
        assert_eq!(
            ids(&menu_with(&spec, &mark, &own)),
            [STATUS, "-", "mute", "off", "-", SHOW, QUIT]
        );
        spec.glyph = TemplateGlyph::from_path("M0 0L10 0L10 10L0 10Z", 10.0, 18, 2);
        let items = menu_with(&spec, &mark, &own);
        assert_eq!(
            ids(&items),
            [STATUS, "-", "mute", "off", "-", SHOW, "-", QUIT]
        );
        assert!(items[2].checked && !items[3].checked);
        assert!(!TrayItem::new("x", "x").checked, "a new item is unchecked");
    }

    #[test]
    fn the_button_names_the_label_and_the_mark() {
        let spec = spec();
        assert_eq!(button_label(&spec, &spec.mark), "Demo: checking");
    }
}
