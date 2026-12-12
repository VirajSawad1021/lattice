//! ⌘. pressed in a page (macOS).
//!
//! In the key window AppKit takes ⌘. as Cancel: it sends the first responder
//! `cancelOperation:` in place of the press, so WebKit never has the key and
//! the page gets no keydown. The visual Markdown page binds it (fold or
//! unfold the list item: `engine-shortcuts.ts`), and gets it as a key in a
//! window that is not key and in the Tauri app. So Wry's view answers
//! `cancelOperation:` for a ⌘. press WebKit has not had by giving WebKit the
//! press. Every other `cancelOperation:` goes on up the responder chain as
//! before: WebKit's own, for an Escape or a ⌘. the page left alone, and the
//! window's answer to it.
//!
//! The press is the application's current event: AppKit sends
//! `cancelOperation:` while it handles the press the run loop took from the
//! queue. A press handed straight to `-[NSWindow sendEvent:]` or
//! `-[NSApplication sendEvent:]` never becomes the current event, so a
//! scenario posts its ⌘. to the queue, as the keyboard does.

#![cfg(target_os = "macos")]

use std::cell::Cell;

use objc2::{
    class, ffi, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
    sel,
};
use objc2_foundation::NSString;

/// `NSEventTypeKeyDown`.
const KEY_DOWN: usize = 10;
/// `NSEventModifierFlagControl`, `…Option` and `…Command`.
const CONTROL: usize = 1 << 18;
const OPTION: usize = 1 << 19;
const COMMAND: usize = 1 << 20;

/// A key press, by what tells it from the next one: its time, key and
/// modifiers. Kept by value: a press held by address could be freed, and its
/// address given to the next.
#[derive(Clone, Copy, PartialEq)]
struct Press {
    time: u64,
    key: u16,
    flags: usize,
}

thread_local! {
    /// The press WebKit last had through the page's view's `keyDown:`.
    static HAD: Cell<Option<Press>> = const { Cell::new(None) };
}

/// `event` as a press, when it is one.
fn press(event: &AnyObject) -> Option<Press> {
    // SAFETY: `event` is an NSEvent; `keyCode` is asked only of a key event,
    // the one kind that answers it.
    unsafe {
        let kind: usize = msg_send![event, type];
        if kind != KEY_DOWN {
            return None;
        }
        let time: f64 = msg_send![event, timestamp];
        Some(Press {
            time: time.to_bits(),
            key: msg_send![event, keyCode],
            flags: msg_send![event, modifierFlags],
        })
    }
}

/// Whether `press` (of `event`) is ⌘. with neither ⌃ nor ⌥: the press AppKit
/// turns into Cancel.
fn is_command_period(event: &AnyObject, press: Press) -> bool {
    if press.flags & COMMAND == 0 || press.flags & (CONTROL | OPTION) != 0 {
        return false;
    }
    // SAFETY: `event` is a key event, which has characters.
    let characters: Option<Retained<NSString>> =
        unsafe { msg_send![event, charactersIgnoringModifiers] };
    characters.is_some_and(|characters| characters.to_string() == ".")
}

extern "C-unwind" fn key_down(this: &AnyObject, _: Sel, event: &AnyObject) {
    HAD.set(press(event));
    // SAFETY: on the main thread, on an instance of Wry's class or of a
    // subclass Key-Value Observing made of it, so WKWebView's own answer is
    // the next one up from Wry's class, not from the instance's.
    unsafe {
        let Some(superclass) = AnyClass::get(c"WryWebView").and_then(AnyClass::superclass) else {
            return;
        };
        let _: () = msg_send![super(this, superclass), keyDown: event];
    }
}

extern "C-unwind" fn cancel_operation(this: &AnyObject, _: Sel, sender: *mut AnyObject) {
    // SAFETY: on the main thread, on an instance of Wry's class; every object
    // is checked before it is used.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let event: Option<Retained<AnyObject>> = msg_send![app, currentEvent];
        if let Some(event) = event
            && let Some(press) = press(&event)
            && HAD.get() != Some(press)
            && is_command_period(&event, press)
        {
            let _: () = msg_send![this, keyDown: &*event];
            return;
        }
        let next: *mut AnyObject = msg_send![this, nextResponder];
        if !next.is_null() {
            let _: Bool = msg_send![next, tryToPerform: sel!(cancelOperation:), with: sender];
        }
    }
}

/// Put both answers on Wry's view class, once per process: neither Wry's
/// class nor WKWebView answers `cancelOperation:`, and Wry's class leaves
/// `keyDown:` to WKWebView. Without `keyDown:` noting each press WebKit has,
/// a ⌘. the page left alone would be given to it again.
///
/// # Safety
///
/// On the main thread, with `class` Wry's registered view class.
pub(crate) unsafe fn install(class: *mut AnyClass) {
    // SAFETY: each function matches its method's signature
    // (`- (void)keyDown:(NSEvent *)event`, `- (void)cancelOperation:(id)sender`).
    unsafe {
        let down_imp: Imp =
            std::mem::transmute(key_down as extern "C-unwind" fn(&AnyObject, Sel, &AnyObject));
        let cancel_imp: Imp = std::mem::transmute(
            cancel_operation as extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject),
        );
        let installed = ffi::class_addMethod(class, sel!(keyDown:), down_imp, c"v@:@".as_ptr())
            .as_bool()
            && ffi::class_addMethod(class, sel!(cancelOperation:), cancel_imp, c"v@:@".as_ptr())
                .as_bool();
        if !installed {
            log::warn!(
                "WryWebView already answers keyDown: or cancelOperation:; ⌘. stays out of pages"
            );
        }
    }
}
