//! The registered tier: the toggle chord as a NORMAL global hotkey, Carbon's `RegisterEventHotKey`, which needs no
//! Accessibility and no Input Monitoring grant (nothing reads the keyboard: the window server hands the app the one
//! registered chord) and which is NOT passed on to the app in front. It is the first tier of
//! [`super::ChordPath::TIERS`]; the taps and the monitors stay as the fallback when the chord is already registered by
//! another process.
//!
//! The hold key stays on NSEvent (Carbon cannot see the Globe key); only the toggle chord comes here. An earlier
//! "not Carbon" rule was written when the chord could not be swallowed that way; a ⌘⌥Space toggle wants exactly a
//! registered hotkey: no grant, and the app in front never gets it (amendment 3).
//!
//! Main thread only: the handler runs from the application event target. Dropping a [`Registered`] unregisters the
//! chord and removes its handler.

use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use super::chord::{Chord, Mods};

type OsStatus = i32;
type EventTargetRef = *mut c_void;
type EventHandlerRef = *mut c_void;
type EventHandlerCallRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type EventRef = *mut c_void;
type EventHandlerUpp = extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OsStatus;

#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        target: EventTargetRef,
        handler: EventHandlerUpp,
        count: usize,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        out: *mut EventHandlerRef,
    ) -> OsStatus;
    fn RemoveEventHandler(handler: EventHandlerRef) -> OsStatus;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: EventTargetRef,
        options: u32,
        out: *mut EventHotKeyRef,
    ) -> OsStatus;
    fn UnregisterEventHotKey(hotkey: EventHotKeyRef) -> OsStatus;
    fn GetEventParameter(
        event: EventRef,
        name: u32,
        desired_type: u32,
        actual_type: *mut u32,
        size: usize,
        actual_size: *mut usize,
        data: *mut c_void,
    ) -> OsStatus;
}

const EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const EVENT_HOT_KEY_PRESSED: u32 = 5;
const EVENT_PARAM_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const TYPE_EVENT_HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
const SIGNATURE: u32 = u32::from_be_bytes(*b"vlpn");
const NO_ERR: OsStatus = 0;

/// Carbon's modifier bits (`cmdKey`, `shiftKey`, `optionKey`, `controlKey`).
pub fn carbon_modifiers(mods: Mods) -> u32 {
    let mut bits = 0;
    for (on, bit) in [
        (mods.command, 1 << 8),
        (mods.shift, 1 << 9),
        (mods.option, 1 << 11),
        (mods.control, 1 << 12),
    ] {
        if on {
            bits |= bit;
        }
    }
    bits
}

/// What the handler needs, boxed and handed to Carbon as its user data.
struct Target {
    id: u32,
    on_fire: Rc<dyn Fn()>,
}

extern "C" fn pressed(_call: EventHandlerCallRef, event: EventRef, user: *mut c_void) -> OsStatus {
    let mut id = EventHotKeyId {
        signature: 0,
        id: 0,
    };
    // SAFETY: Carbon hands a live hot-key event; `id` is the size the parameter names.
    let got = unsafe {
        GetEventParameter(
            event,
            EVENT_PARAM_DIRECT_OBJECT,
            TYPE_EVENT_HOT_KEY_ID,
            std::ptr::null_mut(),
            std::mem::size_of::<EventHotKeyId>(),
            std::ptr::null_mut(),
            (&mut id as *mut EventHotKeyId).cast(),
        )
    };
    // SAFETY: `user` is the Box<Target> leaked by `register`, freed only after this handler is removed.
    let target = unsafe { &*user.cast::<Target>() };
    // Not ours (another chord's registration shares the application target): "event not handled" lets it go on.
    const EVENT_NOT_HANDLED: OsStatus = -9874;
    if got != NO_ERR || id.signature != SIGNATURE || id.id != target.id {
        return EVENT_NOT_HANDLED;
    }
    (target.on_fire)();
    NO_ERR
}

/// A chord registered with the window server, live while this value lives.
pub struct Registered {
    hotkey: EventHotKeyRef,
    handler: EventHandlerRef,
    target: *mut Target,
}

impl Registered {
    /// Register `chord` as a global hotkey; each press calls `on_fire` on the main thread. `Err` carries the
    /// `OSStatus` (`eventHotKeyExistsErr` -9878 when another process holds the chord), and nothing stays registered.
    pub fn register(chord: Chord, on_fire: Rc<dyn Fn()>) -> Result<Registered, i32> {
        static NEXT_ID: AtomicU32 = AtomicU32::new(1);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let target = Box::into_raw(Box::new(Target { id, on_fire }));
        let spec = EventTypeSpec {
            event_class: EVENT_CLASS_KEYBOARD,
            event_kind: EVENT_HOT_KEY_PRESSED,
        };
        let mut handler: EventHandlerRef = std::ptr::null_mut();
        // SAFETY: the application target lives for the process; `spec` is read during the call; `target` outlives
        // the handler (freed in Drop after RemoveEventHandler, or below on failure).
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                pressed,
                1,
                &spec,
                target.cast(),
                &mut handler,
            )
        };
        if status != NO_ERR {
            // SAFETY: the handler never installed, so nothing else holds `target`.
            drop(unsafe { Box::from_raw(target) });
            return Err(status);
        }
        let mut hotkey: EventHotKeyRef = std::ptr::null_mut();
        // SAFETY: plain values and an out pointer.
        let status = unsafe {
            RegisterEventHotKey(
                u32::from(chord.keycode),
                carbon_modifiers(chord.mods),
                EventHotKeyId {
                    signature: SIGNATURE,
                    id,
                },
                GetApplicationEventTarget(),
                0,
                &mut hotkey,
            )
        };
        if status != NO_ERR {
            // SAFETY: remove the handler first, then nothing can reach `target`.
            unsafe { RemoveEventHandler(handler) };
            drop(unsafe { Box::from_raw(target) });
            return Err(status);
        }
        Ok(Registered {
            hotkey,
            handler,
            target,
        })
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        // SAFETY: refs Carbon returned; the handler goes before the target it reads.
        unsafe {
            UnregisterEventHotKey(self.hotkey);
            RemoveEventHandler(self.handler);
            drop(Box::from_raw(self.target));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_are_carbons_bits() {
        let chord = Chord::parse("cmd+alt+space").unwrap();
        assert_eq!(carbon_modifiers(chord.mods), (1 << 8) | (1 << 11));
        let all = Chord::parse("ctrl+alt+shift+cmd+f").unwrap();
        assert_eq!(
            carbon_modifiers(all.mods),
            (1 << 8) | (1 << 9) | (1 << 11) | (1 << 12)
        );
    }

    /// The window server takes the chord without a grant (a unit test process holds none), a second registration of
    /// the same chord is refused (`eventHotKeyExistsErr`), and dropping the first frees it.
    #[test]
    fn registering_needs_no_grant_and_drop_frees_the_chord() {
        let chord = Chord::parse("ctrl+alt+shift+cmd+f17").unwrap();
        let first =
            Registered::register(chord, Rc::new(|| {})).expect("a registered chord needs no grant");
        assert_eq!(
            Registered::register(chord, Rc::new(|| {})).err(),
            Some(-9878)
        );
        drop(first);
        assert!(Registered::register(chord, Rc::new(|| {})).is_ok());
    }
}
