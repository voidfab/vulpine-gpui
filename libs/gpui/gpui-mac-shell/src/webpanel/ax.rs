//! The AX join: a web panel's page in the window's accessibility tree, under the panel's own node.
//!
//! **Why it is missing.** gpui-fast 0.1.9 puts AccessKit on each window
//! (`accesskit_macos::SubclassingAdapter:: for_window`, gpui-fast-macos `window.rs`). The adapter swaps the content
//! view's class for a subclass whose `accessibilityChildren` returns AccessKit's nodes (`AccessKitNode`) and nothing
//! else, so AppKit never walks the content view's subviews, the web view's composition surface among them. Without
//! it, the window read with the page in it has no `AXWebArea`.
//!
//! **Why not an AccessKit node.** AccessKit 0.24's tree has no way to name a platform object as a node's child (its
//! nodes hold only node ids; `accesskit_macos` builds every child from them), and gpui-fast exposes no hook between
//! its tree and the adapter. So the join is made at the platform layer, where AccessKit's nodes answer AppKit:
//!
//! - `AccessKitNode`'s `accessibilityChildren` and `accessibilityChildrenInNavigationOrder` call AccessKit's own
//!   implementation, then append the web view to the node whose `accessibilityIdentifier` (AccessKit's `author_id`,
//!   which GPUI sets from `.accessibility_id(..)`) is a live panel's. The web view's `accessibilityParent` is set to
//!   that node on the way, so a reader walking up from the page arrives at the panel, not at the content view.
//! - The content view's `accessibilityHitTest:` asks the web view when AccessKit's answer is the panel's node, so a
//!   point over the page lands on the page's element.
//! - `AccessKitNode` is registered lazily, when the first node is made. The content view's `accessibilityChildren`
//!   (the call every reader makes first) installs the node hooks right after AccessKit's answer, so the hooks are in
//!   before a reader reaches any node.
//!
//! Each original method is kept and called first; the hooks change nothing for a node that is not a panel's, and
//! replace methods only on the exact class that defines them (never an inherited NSView or NSObject method). All of
//! it runs on the main thread, where AppKit asks.

use std::cell::RefCell;
use std::ffi::CStr;
use std::sync::Mutex;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{msg_send, sel};
use objc2_foundation::NSPoint;

/// AccessKit's node class (`accesskit_macos` 0.26.3, `node.rs`).
const NODE_CLASS: &CStr = c"AccessKitNode";
/// The prefix of the content view's class once AccessKit subclassed it (`accesskit_macos` `subclass.rs`).
const VIEW_SUBCLASS_PREFIX: &str = "AccessKitSubclassOf";

struct Panel {
    identifier: String,
    web: Retained<AnyObject>,
}

thread_local! {
    /// The live panels on this (the main) thread: the node identifier and the web view to put under it.
    static PANELS: RefCell<Vec<Panel>> = const { RefCell::new(Vec::new()) };
}

/// The original implementations, by the class that defines them and the selector.
static ORIGINALS: Mutex<Vec<(usize, Sel, usize)>> = Mutex::new(Vec::new());

/// Registers a panel: the node whose identifier is `identifier` gets `web` (a WKWebView) as its last child.
pub fn register(identifier: String, web: Retained<AnyObject>) {
    PANELS.with(|panels| {
        let mut panels = panels.borrow_mut();
        panels.retain(|p| p.identifier != identifier);
        panels.push(Panel { identifier, web });
    });
}

/// Forgets a panel (its window closed or the panel was dropped).
pub fn forget(identifier: &str) {
    PANELS.with(|panels| panels.borrow_mut().retain(|p| p.identifier != identifier));
}

/// How many panels are joined on this thread.
pub fn joined() -> usize {
    PANELS.with(|panels| panels.borrow().len())
}

/// Installs the hooks for the window whose content view is `view`. `Err` says why the page cannot join (AccessKit
/// is not on this window's view, or the class is not the one this module knows).
pub fn install(view: &AnyObject) -> Result<(), String> {
    let class = accesskit_view_class(view.class()).ok_or_else(|| {
        format!(
            "the content view ({}) has no AccessKit subclass",
            name(view.class())
        )
    })?;
    hook(
        class,
        sel!(accessibilityChildren),
        children_imp(view_children),
    )?;
    // SAFETY of the cast: `view_hit_test` has `accessibilityHitTest:`'s signature (self, _cmd, NSPoint) -> id.
    let hit: Imp = unsafe { std::mem::transmute::<HitTestFn, Imp>(view_hit_test) };
    hook(class, sel!(accessibilityHitTest:), hit)?;
    install_node_hooks();
    Ok(())
}

fn name(class: &AnyClass) -> String {
    class.name().to_string_lossy().into_owned()
}

/// The AccessKit subclass in `class`'s chain (KVO may have put its own subclass on top).
fn accesskit_view_class(class: &'static AnyClass) -> Option<&'static AnyClass> {
    let mut c = Some(class);
    while let Some(k) = c {
        if name(k).starts_with(VIEW_SUBCLASS_PREFIX) {
            return Some(k);
        }
        c = k.superclass();
    }
    None
}

/// Whether `class` itself defines `sel` (not an inherited method).
fn defines(class: &AnyClass, sel: Sel) -> bool {
    class.instance_methods().iter().any(|m| m.name() == sel)
}

/// Replaces `class`'s own `sel` with `imp`, once; the original is kept for the hook to call.
fn hook(class: &'static AnyClass, sel: Sel, imp: Imp) -> Result<(), String> {
    let key = class as *const AnyClass as usize;
    let mut originals = ORIGINALS
        .lock()
        .map_err(|_| "the hook table is poisoned".to_string())?;
    if originals.iter().any(|(c, s, _)| *c == key && *s == sel) {
        return Ok(());
    }
    if !defines(class, sel) {
        return Err(format!(
            "{} does not define {}",
            name(class),
            sel.name().to_string_lossy()
        ));
    }
    let method = class
        .instance_method(sel)
        .ok_or_else(|| format!("{} has no {}", name(class), sel.name().to_string_lossy()))?;
    // SAFETY: `imp` has the same signature as the method it replaces (each hook below is written for its selector),
    // and the original is stored before any call can reach the hook (both on the main thread, under the lock).
    let original = unsafe { method.set_implementation(imp) };
    originals.push((key, sel, original as usize));
    Ok(())
}

/// The original implementation of `sel` for `this`'s class chain.
fn original(this: *mut AnyObject, sel: Sel) -> Option<Imp> {
    // SAFETY: `this` is the receiver AppKit passed to the hook: a live object.
    let mut class = Some(unsafe { &*this }.class());
    let originals = ORIGINALS.lock().ok()?;
    while let Some(k) = class {
        let key = k as *const AnyClass as usize;
        if let Some((_, _, imp)) = originals.iter().find(|(c, s, _)| *c == key && *s == sel) {
            // SAFETY: stored from `Method::set_implementation`, which returned an `Imp`.
            return Some(unsafe { std::mem::transmute::<usize, Imp>(*imp) });
        }
        class = k.superclass();
    }
    None
}

fn install_node_hooks() {
    let Some(class) = AnyClass::get(NODE_CLASS) else {
        return; // not registered yet: the content view's children hook installs them after AccessKit makes a node
    };
    for sel in [
        sel!(accessibilityChildren),
        sel!(accessibilityChildrenInNavigationOrder),
    ] {
        if let Err(why) = hook(class, sel, children_imp(node_children)) {
            eprintln!("webpanel: the AX join cannot hook AccessKit's nodes: {why}");
        }
    }
}

type ChildrenFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel) -> *mut AnyObject;
type HitTestFn = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, NSPoint) -> *mut AnyObject;

/// A children-shaped hook as an `Imp` (the runtime's untyped function pointer).
fn children_imp(f: ChildrenFn) -> Imp {
    // SAFETY: only a cast between function pointer types; the runtime calls it with the selector's signature.
    unsafe { std::mem::transmute::<ChildrenFn, Imp>(f) }
}

fn call_children(this: *mut AnyObject, sel: Sel) -> *mut AnyObject {
    match original(this, sel) {
        // SAFETY: the stored original of an `accessibilityChildren`-shaped method, called with its own receiver.
        Some(imp) => unsafe { std::mem::transmute::<Imp, ChildrenFn>(imp)(this, sel) },
        None => std::ptr::null_mut(),
    }
}

/// The content view's children: AccessKit's answer, after which `AccessKitNode` exists and its hooks go in.
unsafe extern "C-unwind" fn view_children(this: *mut AnyObject, sel: Sel) -> *mut AnyObject {
    let children = call_children(this, sel);
    install_node_hooks();
    children
}

/// A node's children: AccessKit's answer, plus the web view under a panel's node.
unsafe extern "C-unwind" fn node_children(this: *mut AnyObject, sel: Sel) -> *mut AnyObject {
    let children = call_children(this, sel);
    match panel_web(this) {
        // SAFETY: `this` is a live AccessKit node and `children` its autoreleased array (or nil).
        Some(web) => unsafe { with_web(this, children, &web) },
        None => children,
    }
}

/// The content view's hit test: AccessKit's answer, or the page's element when that answer is a panel's node.
unsafe extern "C-unwind" fn view_hit_test(
    this: *mut AnyObject,
    sel: Sel,
    point: NSPoint,
) -> *mut AnyObject {
    let hit = match original(this, sel) {
        // SAFETY: the stored original of `accessibilityHitTest:`, called with its own receiver and argument.
        Some(imp) => unsafe { std::mem::transmute::<Imp, HitTestFn>(imp)(this, sel, point) },
        None => return std::ptr::null_mut(),
    };
    if hit.is_null() {
        return hit;
    }
    match panel_web(hit) {
        Some(web) => {
            // SAFETY: a live WKWebView; AppKit's own hit test over the page, on the main thread.
            let deeper: *mut AnyObject = unsafe { msg_send![&*web, accessibilityHitTest: point] };
            if deeper.is_null() {
                hit
            } else {
                deeper
            }
        }
        None => hit,
    }
}

/// The web view of the panel whose node `node` is, if it is one.
fn panel_web(node: *mut AnyObject) -> Option<Retained<AnyObject>> {
    if node.is_null() || PANELS.with(|p| p.borrow().is_empty()) {
        return None;
    }
    // SAFETY: a live accessibility element; `accessibilityIdentifier` is part of NSAccessibility (nil when unset).
    let identifier: Option<Retained<AnyObject>> =
        unsafe { msg_send![&*node, accessibilityIdentifier] };
    let identifier = identifier?;
    // SAFETY: an NSString (NSAccessibility's identifier type); UTF8String lives as long as it.
    let text = unsafe {
        let utf8: *const std::ffi::c_char = msg_send![&*identifier, UTF8String];
        if utf8.is_null() {
            return None;
        }
        CStr::from_ptr(utf8).to_string_lossy().into_owned()
    };
    PANELS.with(|panels| {
        panels
            .borrow()
            .iter()
            .find(|p| p.identifier == text)
            .map(|p| p.web.clone())
    })
}

/// `children` with `web` appended (once), and `web`'s accessibility parent set to `node`.
///
/// # Safety
/// `node` is a live accessibility element and `children` an `NSArray` or nil, on the main thread.
unsafe fn with_web(
    node: *mut AnyObject,
    children: *mut AnyObject,
    web: &AnyObject,
) -> *mut AnyObject {
    unsafe {
        let _: () = msg_send![web, setAccessibilityParent: node];
        if children.is_null() {
            let Some(array) = AnyClass::get(c"NSArray") else {
                return children;
            };
            let one: *mut AnyObject = msg_send![array, arrayWithObject: web];
            return one;
        }
        let has: bool = msg_send![children, containsObject: web];
        if has {
            return children;
        }
        let more: *mut AnyObject = msg_send![children, arrayByAddingObject: web];
        more
    }
}
