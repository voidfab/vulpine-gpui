//! The dashboard grid's view: the cards drawn in their resolved order, wrapping like a row of equal cells; in Rearrange
//! mode each wears a grip bar (drag it onto another card's place, or press Move earlier / Move later), the place under
//! a dragged card shows as a quiet well, and a drop reorders, glides the neighbours and flies the dropped card home.
//! Only the grip's name end lifts a card (the arrows beside it stay buttons, however the press wobbles). A move's
//! glides are aimed at the slots the cards will hold, then re-aimed at the places measured on the next frame (a row
//! whose height changed). The host owns the layout ([`GridState`] keeps the drawn one and reports each change through
//! `on_change`) and the clock (`GridOptions::now`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    div, px, AnyElement, App, AppContext, BoxShadow, Context, Entity, InteractiveElement,
    IntoElement, ParentElement, Pixels, Point, Render, Rgba, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use super::{DashboardLayout, GridMotion};
use crate::seats::Seats;
use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_motion::flight::Rect as Box2;

/// One card: its persisted name (never changed once chosen), its name in words and its body.
pub struct GridCard {
    pub key: &'static str,
    pub label: SharedString,
    pub body: AnyElement,
}

/// The grid's colors.
#[derive(Clone, Copy, Debug)]
pub struct GridInk {
    /// The grip bar's ground and its words.
    pub grip: Rgba,
    pub grip_text: Rgba,
    /// The drop well's edge, and the landing glow.
    pub well: Rgba,
    pub glow: Rgba,
}

/// What the host hears when a drop or a step leaves a new layout (it keeps it).
pub type OnChange = Rc<dyn Fn(&DashboardLayout, &mut Window, &mut App)>;

/// What the grid draws with this frame.
pub struct GridOptions {
    /// The host's animation time (seconds), and a clock the grid reads when a drop lands.
    pub now: f64,
    pub clock: Rc<dyn Fn() -> f64>,
    pub rearrange: bool,
    /// A cell's basis width and the gap between cells (points).
    pub basis: f32,
    pub gap: f32,
    pub ink: GridInk,
    pub on_change: OnChange,
}

/// While a card is held: its name, where the pointer took it (from the grip's corner, as GPUI measures it), its size,
/// and the grip's corner within the card (the ghost is drawn card-shaped over the card, not over the grip). Shared with
/// the drag's ghost, which clears it when the drag ends however it ends.
type HeldCard = Rc<RefCell<Option<(String, Point<Pixels>, (f64, f64), (f64, f64))>>>;

/// What the grid keeps between frames: the layout it draws, its motion and the seats its cards were drawn in.
pub struct GridState {
    pub layout: DashboardLayout,
    pub motion: GridMotion,
    seats: Seats,
    held: HeldCard,
    /// The host's last entrance cue (a page opened at this time), so one cue enters the cards once.
    cue: Option<f64>,
    /// The cards drawn so far: one drawn for the first time after the first frame enters on its own.
    seen: HashSet<String>,
    /// The slots a move aimed its cards at, and the seats frame they were aimed in (re-aimed once measured).
    aimed: HashMap<String, Box2>,
    aimed_in: u64,
}

impl GridState {
    pub fn new(layout: DashboardLayout, motion: GridMotion) -> GridState {
        GridState {
            layout,
            motion,
            seats: Seats::new(),
            held: HeldCard::default(),
            cue: None,
            seen: HashSet::new(),
            aimed: HashMap::new(),
            aimed_in: 0,
        }
    }

    /// The cards enter from `at` unless they already entered for that cue.
    pub fn enter_on(&mut self, at: f64) {
        if self.cue != Some(at) {
            self.cue = Some(at);
            self.motion.enter(at);
        }
    }

    /// The card held by a running drag, if any.
    pub fn held(&self) -> Option<String> {
        self.held.borrow().as_ref().map(|(k, _, _, _)| k.clone())
    }

    pub fn seats(&self) -> &Seats {
        &self.seats
    }

    /// Applies `next` (a drop, a step) at `now`: the moved cards glide home from where they were drawn.
    pub fn apply(&mut self, registered: &[&str], next: DashboardLayout, now: f64) {
        let before = self.layout.resolve(registered);
        let after = next.resolve(registered);
        if before != after {
            let seats = self.seats.snapshot();
            self.motion.reorder(&before, &after, &seats, now);
            // Each card is aimed at the slot it now holds; the next frame measures where it really is.
            self.aimed.clear();
            for (index, key) in after.iter().enumerate() {
                if let Some(slot) = before.get(index).and_then(|holder| seats.get(*holder)) {
                    self.aimed.insert((*key).to_string(), *slot);
                }
            }
            self.aimed_in = self.seats.frame();
        }
        self.layout = next;
    }

    /// Re-aims each moved card at the place measured since the move.
    fn re_aim(&mut self, now: f64) {
        if self.aimed.is_empty() {
            return;
        }
        let measured: Vec<(String, Box2, Box2)> = self
            .aimed
            .iter()
            .filter_map(|(key, slot)| {
                self.seats
                    .get_since(key, self.aimed_in)
                    .map(|m| (key.clone(), *slot, m))
            })
            .collect();
        for (key, slot, m) in measured {
            self.motion.correct(&key, slot, m, now);
            self.aimed.remove(&key);
        }
    }
}

/// The ghost a held card draws under the pointer: its name on a card-shaped well.
struct Ghost {
    label: SharedString,
    size: (f64, f64),
    /// The grip's corner within the card: GPUI draws the ghost at the grip's corner, so it is shifted back by this.
    grip: (f64, f64),
    ink: GridInk,
    held: HeldCard,
}

/// The drag ended (a drop, or a release anywhere else): no card is held any more.
impl Drop for Ghost {
    fn drop(&mut self) {
        self.held.borrow_mut().take();
    }
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .left(px(-self.grip.0 as f32))
            .top(px(-self.grip.1 as f32))
            .w(px(self.size.0 as f32))
            .h(px(self.size.1 as f32))
            .rounded(px(10.0))
            .border_1()
            .border_color(self.ink.well)
            .bg(self.ink.grip)
            .shadow(vec![BoxShadow {
                color: gpui::black().opacity(0.35),
                offset: gpui::point(px(0.0), px(20.0)),
                blur_radius: px(56.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .flex()
            .items_center()
            .justify_center()
            .text_color(self.ink.grip_text)
            .child(self.label.clone())
    }
}

/// What a drag carries: the held card's name.
#[derive(Clone)]
struct Held(&'static str);

/// The seat of a card's grip (its name end), beside the card's own.
pub fn grip_seat(key: &str) -> String {
    format!("{key}/grip")
}

#[allow(clippy::too_many_arguments)]
fn grip(
    id: &'static str,
    key: &'static str,
    seats: &Seats,
    // The offset the card is drawn at this frame, taken off the grip's seat as the card's own seat takes it off.
    less: (f64, f64),
    label: &SharedString,
    state: &Entity<GridState>,
    registered: Rc<Vec<&'static str>>,
    options: &GridOptions,
) -> AnyElement {
    let ink = options.ink;
    let grip_seats = seats.clone();
    // Only the name end of the bar lifts the card: a press on an arrow that wobbles stays a press.
    let (drag_state, ghost_label) = (state.clone(), label.clone());
    let handle = div()
        .id(SharedString::from(format!("{id}-{key}-grip")))
        .relative()
        .flex_1()
        .min_w(px(0.))
        .cursor_grab()
        .child(grip_seats.seat(grip_seat(key), less))
        .child(format!("⠿ {label}"))
        .on_drag(Held(key), move |held, at, _window, cx| {
            let (size, grip, cell) = drag_state.update(cx, |s, _| {
                let card = s.seats.get(held.0);
                let size = card.map_or((240.0, 160.0), |r| (r.w, r.h));
                let grip = match (card, s.seats.get(&grip_seat(held.0))) {
                    (Some(c), Some(g)) => (g.x - c.x, g.y - c.y),
                    _ => (0.0, 0.0),
                };
                *s.held.borrow_mut() = Some((held.0.to_string(), at, size, grip));
                (size, grip, s.held.clone())
            });
            cx.new(|_| Ghost {
                label: ghost_label.clone(),
                size,
                grip,
                ink,
                held: cell,
            })
        });
    let step = |delta: isize, word: &'static str, mark: &'static str| {
        let (state, registered, clock, on_change) = (
            state.clone(),
            registered.clone(),
            options.clock.clone(),
            options.on_change.clone(),
        );
        labeled(
            SharedString::from(format!("grid-{key}-{word}")),
            Role::Button,
            format!("Move {label} {word}"),
        )
        .cursor_pointer()
        .px(px(6.0))
        .rounded(px(4.0))
        .child(mark)
        .on_click(move |_, window, cx| {
            let next = state.update(cx, |s, cx| {
                let next = s.layout.step(&registered, key, delta);
                s.apply(&registered, next.clone(), clock());
                cx.notify();
                next
            });
            on_change(&next, window, cx);
        })
    };
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .py(px(4.0))
        .rounded_t(px(10.0))
        .bg(ink.grip)
        .text_color(ink.grip_text)
        .text_size(px(12.0))
        .child(handle)
        .child(
            div()
                .flex()
                .flex_row()
                .gap(px(4.0))
                .child(step(-1, "earlier", "◀"))
                .child(step(1, "later", "▶")),
        )
        .into_any_element()
}

/// The grid: `cards` in their resolved order (the registered order is `cards`' own), wrapping in rows of cells at
/// least `basis` wide.
pub fn dashboard_grid(
    id: &'static str,
    state: &Entity<GridState>,
    cards: Vec<GridCard>,
    options: GridOptions,
    window: &mut Window,
    app: &mut App,
) -> AnyElement {
    let registered: Rc<Vec<&'static str>> = Rc::new(cards.iter().map(|c| c.key).collect());
    let (order, seats, moving) = {
        let s = state.read(app);
        let order: Vec<&'static str> = s.layout.resolve(&registered);
        (
            order.clone(),
            s.seats.clone(),
            s.motion.needs_frame(order.len(), options.now),
        )
    };
    seats.tick();
    state.update(app, |s, _| {
        s.re_aim(options.now);
        // A card drawn for the first time after the first frame (its data arrived late) enters on its own, when the
        // host cued an entrance.
        let first = s.seen.is_empty();
        for key in &order {
            if s.seen.insert((*key).to_string()) && !first && s.cue.is_some() {
                s.motion.enter_one(key, options.now);
            }
        }
    });
    let moving = moving || state.read(app).motion.needs_frame(order.len(), options.now);
    if moving {
        window.request_animation_frame();
    } else {
        state.update(app, |s, _| s.motion.settle(order.len(), options.now));
    }
    let n = order.len();
    let mut by_key: Vec<Option<GridCard>> = cards.into_iter().map(Some).collect();
    let mut cells: Vec<AnyElement> = Vec::with_capacity(n);
    for (index, key) in order.iter().enumerate() {
        let Some(card) = by_key
            .iter_mut()
            .find(|c| c.as_ref().is_some_and(|c| c.key == *key))
            .and_then(Option::take)
        else {
            continue;
        };
        let pose = state.read(app).motion.pose(key, index, n, options.now);
        // A held card dims in its place while its drag runs (the ghost clears it when the drag ends).
        let held = app.has_active_drag()
            && state
                .read(app)
                .held
                .borrow()
                .as_ref()
                .is_some_and(|(h, _, _, _)| h == key);
        let ink = options.ink;
        let mut cell = div()
            .id(SharedString::from(format!("{id}-{key}")))
            .relative()
            .flex()
            .flex_col()
            .flex_grow(1.0)
            .flex_basis(px(options.basis))
            .min_w(px(0.))
            .left(px(pose.dx as f32))
            .top(px(pose.dy as f32))
            .opacity(if held { 0.35 } else { pose.opacity as f32 })
            .child(seats.seat(*key, (pose.dx, pose.dy)));
        if options.rearrange {
            let drop_state = state.clone();
            let (registered_drop, clock, on_change) = (
                registered.clone(),
                options.clock.clone(),
                options.on_change.clone(),
            );
            let target: &'static str = key;
            cell = cell
                .child(grip(
                    id,
                    key,
                    &seats,
                    (pose.dx, pose.dy),
                    &card.label,
                    state,
                    registered.clone(),
                    &options,
                ))
                .drag_over::<Held>(move |style, _, _, _| {
                    style.border_2().border_color(ink.well).rounded(px(10.0))
                })
                .on_drop(move |held: &Held, window, cx| {
                    let pointer = window.mouse_position();
                    let next = drop_state.update(cx, |s, cx| {
                        let now = clock();
                        let next = s.layout.dropped_on(&registered_drop, held.0, target);
                        let grab = s.held.borrow_mut().take();
                        let before = s.layout.resolve(&registered_drop);
                        s.apply(&registered_drop, next.clone(), now);
                        // The dropped card flies from where it was let go to the slot it now holds.
                        let after = next.resolve(&registered_drop);
                        if let (Some((_, at, (w, h), (gx, gy))), Some(slot)) = (
                            grab,
                            after
                                .iter()
                                .position(|k| *k == held.0)
                                .and_then(|i| before.get(i))
                                .and_then(|holder| s.seats.get(holder)),
                        ) {
                            // Where the ghost was drawn: the pointer less the grab, less the grip's corner in the card.
                            let from = vulpine_gpui_motion::flight::Rect::new(
                                f64::from(f32::from(pointer.x - at.x)) - gx,
                                f64::from(f32::from(pointer.y - at.y)) - gy,
                                w,
                                h,
                            );
                            s.motion.land(held.0, from, slot, now);
                        }
                        cx.notify();
                        next
                    });
                    on_change(&next, window, cx);
                });
        }
        cell = cell.child(card.body);
        if pose.chrome > 0.0 {
            cell = cell.shadow(vec![BoxShadow {
                color: gpui::black().opacity(0.3 * pose.chrome as f32),
                offset: gpui::point(px(0.0), px(12.0)),
                blur_radius: px(32.0),
                spread_radius: px(0.0),
                inset: false,
            }]);
        }
        if pose.glow > 0.0 {
            cell = cell.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .rounded(px(10.0))
                    .border_2()
                    .border_color(Rgba {
                        a: ink.glow.a * pose.glow as f32,
                        ..ink.glow
                    }),
            );
        }
        cells.push(cell.into_any_element());
    }
    div()
        .flex()
        .flex_wrap()
        .items_stretch()
        .gap(px(options.gap))
        .children(cells)
        .into_any_element()
}
