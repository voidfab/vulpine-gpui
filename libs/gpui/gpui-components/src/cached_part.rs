//! cached_part: a retained sub-tree, so a parent's repaint reuses a part that did not change.
//!
//! GPUI builds every element of a view again on each of its renders. A part of a page that changes on its own clock (a
//! long log, a table under a live header, a chart beside a ticking number) can sit in its own view and be drawn
//! `cached`: gpui-fast reuses the part's last layout and paint while its entity is not notified (`Entity::cached`,
//! the fork's splice). [`CachedPart`] is that view around a plain input and a draw function: [`CachedPart::set`]
//! notifies only when the input differs, so a parent that sets the same input every render costs the part nothing.
//! [`keep`] holds one in the window under a key, set from the parent's render.
//!
//! A part whose size follows its contents (a section body whose rows wrap at the window's width) is held with [`hold`]
//! and drawn [`retained`]: an uncached view, which gpui-fast's view retention draws again from its last frame while its
//! entity is not notified and nothing it read changed, laid out as it was. It needs no size.
//!
//! The part's own render count ([`CachedPart::renders`]) is the proof a gate reads: N parent repaints with an equal
//! input render the part once. A retained part keeps its hit areas and accessibility nodes with its paint (the fork
//! replays them); a part whose size depends on its input must say its size in the style it is drawn with, as any cached
//! view. The draw is a plain `fn` (a closure that captures nothing): everything it draws from is in the input, so an
//! equal input always draws the same (a captured palette or callback changing under an equal input would show stale;
//! of). The pattern is apinata's `cached_part.rs` (a sub-tree kept across frames and rebuilt on a changed input),
//! re-derived here; no code of it is in this file.

use gpui::{AnyElement, App, Context, Entity, IntoElement, Render, StyleRefinement, Window};

/// How a part draws its input: a plain function, so nothing outside the input can change what it draws.
pub type Draw<I> = fn(&I, &mut Window, &mut App) -> AnyElement;

/// A part drawn from `input` by `draw`, rendered again only when its input changes.
pub struct CachedPart<I> {
    input: I,
    draw: Draw<I>,
    renders: u64,
}

impl<I: PartialEq + 'static> CachedPart<I> {
    /// A part showing `input` through `draw` (a closure that captures nothing coerces to it).
    pub fn new(input: I, draw: Draw<I>) -> Self {
        CachedPart {
            input,
            draw,
            renders: 0,
        }
    }

    /// Shows `input`: notifies (the part renders again) only when it differs from what is shown. Returns whether it did.
    pub fn set(&mut self, input: I, cx: &mut Context<Self>) -> bool {
        if self.input == input {
            return false;
        }
        self.input = input;
        cx.notify();
        true
    }

    /// What the part shows.
    pub fn input(&self) -> &I {
        &self.input
    }

    /// How many times the part rendered.
    pub fn renders(&self) -> u64 {
        self.renders
    }
}

impl<I: 'static> Render for CachedPart<I> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        (self.draw)(&self.input, window, cx)
    }
}

/// The part as its parent's child, retained at `style` (its box: a retained view is laid out by it).
pub fn element<I: 'static>(part: &Entity<CachedPart<I>>, style: StyleRefinement) -> AnyElement {
    part.clone().cached(style).into_any_element()
}

/// The part as its parent's child, sized by its contents rather than a style. An uncached view: gpui-fast's view
/// retention draws it again from its last frame (its layout, hit areas and accessibility nodes too) while its entity is
/// not notified and nothing it read changed. Hold it with [`hold`], never [`keep`]: a write to an uncached view from
/// its parent's render draws it again (gpui-fast counts the write, as upstream renders the view again with its parent).
pub fn retained<I: 'static>(part: &Entity<CachedPart<I>>) -> AnyElement {
    part.clone().into_any_element()
}

/// [`keep`] for a [`retained`] part: the window's part under `key` (made on first use), written only when `input`
/// differs from what it shows, so a parent's repaint with an equal input leaves the part as it was and it is drawn from
/// its last frame. A changed input is drawn in that frame (its notify, made during the parent's render, costs GPUI one
/// more frame, as [`keep`]'s does).
pub fn hold<I: PartialEq + 'static>(
    key: impl Into<gpui::ElementId>,
    input: I,
    draw: Draw<I>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<CachedPart<I>> {
    let mut first = Some(input);
    let part = window.use_keyed_state(key, cx, |_, _| {
        CachedPart::new(first.take().expect("made once"), draw)
    });
    if let Some(input) = first
        && part.read(cx).input != input
    {
        part.update(cx, |p, cx| {
            p.draw = draw;
            p.set(input, cx);
        });
    }
    part
}

/// The window's part under `key` (made on first use), set to `input`: call it from the parent's render. A changed
/// input is drawn in that frame; its notify, made during the parent's render, costs GPUI one more frame (a host that
/// changes the input outside its render, on the model's change, saves it).
pub fn keep<I: PartialEq + 'static>(
    key: impl Into<gpui::ElementId>,
    input: I,
    draw: Draw<I>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<CachedPart<I>> {
    let mut first = Some(input);
    let part = window.use_keyed_state(key, cx, |_, _| {
        CachedPart::new(first.take().expect("made once"), draw)
    });
    if let Some(input) = first {
        part.update(cx, |p, cx| {
            // the draw is taken every call too: the function a caller names now is the one that draws
            p.draw = draw;
            p.set(input, cx);
        });
    }
    part
}
