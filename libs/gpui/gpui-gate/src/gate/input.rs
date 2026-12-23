//! The gate window's keyboard (the reach and press, split out of `gate.rs`): Tab as the platform moves the focus,
//! reaching a control by role and name, and pressing keystrokes on it as the platform sends them.
//!
//! It also adds the key driver proper: [`Headless::key`] sends one named key (`tab`, `shift-tab`, `down`, `enter`,
//! `space`, `escape`) to the window as the platform does, through the window's own event dispatch, so a binding the
//! window forgot to make is a Tab that moves nothing, not a Tab the gate made up ([`Headless::tab`] calls
//! `Window::focus_next` itself); [`Headless::ring`] reads the focus ring off two frames (the same frame with and
//! without the focus); [`Headless::hover`] puts the mouse over a control by role and name. Nothing in here names an
//! app: a window's own types never reach the kit.

use gpui::{
    point, px, AnyWindowHandle, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
};
use image::RgbaImage;

use super::{GateResult, Headless, Stop};

/// One in-window event. Never moves or clicks the system pointer.
#[derive(Clone, Copy)]
pub enum PointerStep {
    Move,
    Down,
    Drag,
    Up,
}

impl Headless {
    /// Dispatch at logical coordinates, including when the test overrides
    /// the scene scale without resizing the Metal backing.
    pub fn pointer(
        &mut self,
        window: AnyWindowHandle,
        [x, y]: [f32; 2],
        action: PointerStep,
    ) -> GateResult<()> {
        let position = point(px(x), px(y));
        let button = MouseButton::Left;
        let modifiers = Modifiers::default();
        let event = match action {
            PointerStep::Move | PointerStep::Drag => PlatformInput::MouseMove(MouseMoveEvent {
                position,
                modifiers,
                pressed_button: matches!(action, PointerStep::Drag).then_some(button),
            }),
            PointerStep::Down => PlatformInput::MouseDown(MouseDownEvent {
                position,
                button,
                modifiers,
                click_count: 1,
                first_mouse: false,
            }),
            PointerStep::Up => PlatformInput::MouseUp(MouseUpEvent {
                position,
                button,
                modifiers,
                click_count: 1,
            }),
        };
        self.cx
            .update_window(window, |_, w, cx| {
                w.dispatch_event(event, cx);
            })
            .map_err(|e| format!("pointer: {e}"))?;
        self.draw(window)
    }

    /// Center of the focused control, inferred from its actual painted ring.
    pub fn ring_center(&mut self, window: AnyWindowHandle) -> GateResult<[f32; 2]> {
        let [x, y, w, h] = self.ring(window)?.bounds.ok_or("no visible focus ring")?;
        let k = self
            .cx
            .update_window(window, |_, w, _| w.scale_factor())
            .map_err(|e| format!("scale: {e}"))?;
        Ok([(x + w / 2) as f32 / k, (y + h / 2) as f32 / k])
    }

    /// Moves the focus once as Tab does (`Window::focus_next`), draws, and says where it landed.
    pub fn tab(&mut self, window: AnyWindowHandle) -> GateResult<Stop> {
        let focused = self
            .cx
            .update_window(window, |_, window, cx| {
                window.focus_next(cx);
                window.focused(cx).is_some()
            })
            .map_err(|e| format!("tab: {e}"))?;
        self.draw(window)?;
        let tree = self.tree(window)?;
        Ok(Stop {
            focused,
            node: tree.focused().cloned(),
        })
    }

    /// `count` Tabs from where the focus is.
    pub fn tab_walk(&mut self, window: AnyWindowHandle, count: usize) -> GateResult<Vec<Stop>> {
        (0..count).map(|_| self.tab(window)).collect()
    }

    /// Reaches the control with this role and name by Tab and presses Space on it, as a keyboard user would. Fails
    /// when no such control is in the tree, when two are, or when Tab never lands on it.
    pub fn activate(&mut self, window: AnyWindowHandle, role: &str, label: &str) -> GateResult<()> {
        self.reach(window, role, label)?;
        let keystroke = Keystroke::parse("space").map_err(|e| e.to_string())?;
        self.dispatch(window, keystroke)
    }

    /// Moves the focus by Tab to the control with this role and name (a field, a button), as a keyboard user would.
    /// Fails when no such control is in the tree, when two are, or when Tab never lands on it.
    pub fn reach(&mut self, window: AnyWindowHandle, role: &str, label: &str) -> GateResult<()> {
        let tree = self.tree(window)?;
        let target = tree.one(role, label)?.id.clone();
        let stops = tree.tab_stop_count.max(1) as usize + 1;
        let mut reached = tree.focused().is_some_and(|n| n.id == target);
        for _ in 0..stops {
            if reached {
                return Ok(());
            }
            reached = self.tab(window)?.node.is_some_and(|n| n.id == target);
        }
        if reached {
            Ok(())
        } else {
            Err(format!(
                "Tab never reaches the {role} {label:?} ({stops} stops)"
            ))
        }
    }

    /// Presses each space-separated keystroke (`cmd-v`, `shift-cmd-z`, `h`, `backspace`) on the focused control as
    /// the platform sends it (down, then up; a printable key without Command or Control types its character), drawing
    /// after each.
    pub fn press(&mut self, window: AnyWindowHandle, keys: &'static str) -> GateResult<()> {
        for key in keys.split(' ') {
            let keystroke = Keystroke::parse(key).map_err(|e| format!("{key}: {e}"))?;
            self.dispatch(window, keystroke.with_simulated_ime())?;
        }
        Ok(())
    }

    /// One keystroke, down then up, then a frame.
    fn dispatch(&mut self, window: AnyWindowHandle, keystroke: Keystroke) -> GateResult<()> {
        self.cx
            .update_window(window, |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::KeyDown(KeyDownEvent {
                        keystroke: keystroke.clone(),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
                window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
            })
            .map_err(|e| format!("press: {e}"))?;
        self.draw(window)
    }

    /// Sends one named key (`tab`, `shift-tab`, `up`, `down`, `enter`, `space`, `escape`; a modifier prefix as
    /// [`Keystroke::parse`] reads it) to the window as the platform does (down, then up; no character is typed),
    /// draws, and says where the focus is afterwards. The focus moves only when the window's own bindings move it.
    pub fn key(&mut self, window: AnyWindowHandle, key: &'static str) -> GateResult<Stop> {
        let keystroke = Keystroke::parse(key).map_err(|e| format!("{key}: {e}"))?;
        self.dispatch(window, keystroke)?;
        self.stop(window)
    }

    /// `count` presses of one key, a [`Stop`] after each (Tab walked from the keyboard, not by `focus_next`).
    pub fn key_walk(
        &mut self,
        window: AnyWindowHandle,
        key: &'static str,
        count: usize,
    ) -> GateResult<Vec<Stop>> {
        (0..count).map(|_| self.key(window, key)).collect()
    }

    /// Where the focus is now: whether GPUI holds one, and the tree's node for it.
    pub fn stop(&mut self, window: AnyWindowHandle) -> GateResult<Stop> {
        let focused = self
            .cx
            .update_window(window, |_, window, cx| window.focused(cx).is_some())
            .map_err(|e| format!("focus: {e}"))?;
        let tree = self.tree(window)?;
        Ok(Stop {
            focused,
            node: tree.focused().cloned(),
        })
    }

    /// The focus ring as pixels: the frame with the focus, against the same frame with the focus taken away (then
    /// given back). What differs is the ring (and anything else a focus changes); `None` bounds mean nothing drew.
    /// Fails when nothing holds the focus.
    pub fn ring(&mut self, window: AnyWindowHandle) -> GateResult<Ring> {
        self.draw(window)?;
        let with = self.capture(window)?;
        let held = self
            .cx
            .update_window(window, |_, window, cx| {
                let held = window.focused(cx);
                window.blur(cx);
                held
            })
            .map_err(|e| format!("ring: {e}"))?;
        let held = held.ok_or("ring: nothing holds the focus")?;
        self.draw(window)?;
        let without = self.capture(window)?;
        self.cx
            .update_window(window, |_, window, cx| window.focus(&held, cx))
            .map_err(|e| format!("ring: {e}"))?;
        self.draw(window)?;
        Ok(Ring::between(&with, &without))
    }

    /// Puts the mouse over the control with this role and name and draws (the control's hover look), leaving the
    /// focus where it was. The control's place is read off its focus ring, so a control that draws no ring cannot be
    /// hovered here: that is a finding, and the error says so.
    pub fn hover(&mut self, window: AnyWindowHandle, role: &str, label: &str) -> GateResult<()> {
        let held = self
            .cx
            .update_window(window, |_, window, cx| window.focused(cx))
            .map_err(|e| format!("hover: {e}"))?;
        self.reach(window, role, label)?;
        let ring = self.ring(window)?;
        let [x, y, w, h] = ring
            .bounds
            .ok_or_else(|| format!("the {role} {label:?} draws no focus ring to find it by"))?;
        let scale = self.scale(window)?;
        let at = point(
            px((x + w / 2) as f32 / scale),
            px((y + h / 2) as f32 / scale),
        );
        self.cx
            .update_window(window, |_, window, cx| {
                match &held {
                    Some(handle) => window.focus(handle, cx),
                    None => window.blur(cx),
                }
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: at,
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    }),
                    cx,
                );
            })
            .map_err(|e| format!("hover: {e}"))?;
        self.draw(window)?;
        self.draw(window)
    }

    /// Takes the focus off whatever holds it (as a window just shown holds none) and draws.
    pub fn blur(&mut self, window: AnyWindowHandle) -> GateResult<()> {
        self.cx
            .update_window(window, |_, window, cx| window.blur(cx))
            .map_err(|e| format!("blur: {e}"))?;
        self.draw(window)
    }

    /// Takes the mouse off everything (into the window's far corner outside any sheet) and draws.
    pub fn unhover(&mut self, window: AnyWindowHandle) -> GateResult<()> {
        self.cx
            .update_window(window, |_, window, cx| {
                window.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position: point(px(-50.0), px(-50.0)),
                        pressed_button: None,
                        modifiers: Modifiers::default(),
                    }),
                    cx,
                );
            })
            .map_err(|e| format!("unhover: {e}"))?;
        self.draw(window)
    }

    /// Device pixels per logical pixel: the capture's width over the window's.
    fn scale(&mut self, window: AnyWindowHandle) -> GateResult<f32> {
        let logical = self
            .cx
            .update_window(window, |_, window, _| window.viewport_size().width)
            .map_err(|e| format!("scale: {e}"))?;
        let shot = self.capture(window)?;
        Ok(shot.width() as f32 / f32::from(logical).max(1.0))
    }
}

/// Where two frames of one window differ, in device pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    /// The box holding every pixel that differs, `[x, y, width, height]`; None when no pixel does.
    pub bounds: Option<[u32; 4]>,
    /// How many pixels differ (a channel moved by more than 8 of 255).
    pub changed: usize,
    /// The frame's pixel count, for judging how much of it moved.
    pub of: usize,
}

impl Ring {
    /// The difference between two captures of one size.
    pub fn between(a: &RgbaImage, b: &RgbaImage) -> Ring {
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        let mut changed = 0;
        let row = a.width() as usize * 4;
        for (y, (ra, rb)) in a
            .as_raw()
            .chunks_exact(row)
            .zip(b.as_raw().chunks_exact(row))
            .enumerate()
        {
            if ra == rb {
                continue;
            }
            let ((pa, _), (pb, _)) = (ra.as_chunks::<4>(), rb.as_chunks::<4>());
            for (x, (p, q)) in pa.iter().zip(pb).enumerate() {
                if p.iter().zip(q).any(|(l, r)| l.abs_diff(*r) > 8) {
                    let (x, y) = (x as u32, y as u32);
                    changed += 1;
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                }
            }
        }
        Ring {
            bounds: (changed > 0).then(|| [x0, y0, x1 - x0 + 1, y1 - y0 + 1]),
            changed,
            of: (a.width() * a.height()) as usize,
        }
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::Ring;

    #[test]
    fn the_ring_is_the_box_of_what_differs_between_two_frames() {
        let a = RgbaImage::from_pixel(40, 30, Rgba([10, 12, 16, 255]));
        let mut b = a.clone();
        for (x, y) in [(5, 7), (9, 7), (5, 11), (9, 11)] {
            b.put_pixel(x, y, Rgba([240, 240, 240, 255]));
        }
        // A move of 8 or less in a channel is rendering noise, not a ring.
        b.put_pixel(30, 20, Rgba([18, 12, 16, 255]));
        let ring = Ring::between(&a, &b);
        assert_eq!(ring.bounds, Some([5, 7, 5, 5]));
        assert_eq!(ring.changed, 4);
        assert_eq!(ring.of, 40 * 30);
        let same = Ring::between(&a, &a);
        assert_eq!((same.bounds, same.changed), (None, 0));
    }
}
