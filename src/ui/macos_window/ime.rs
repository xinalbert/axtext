//! Route text transformed directly by a macOS input method through winit's IME commit.

use objc2::runtime::{AnyClass, Bool, ClassBuilder, Sel};
use objc2::{msg_send, sel};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSView};
use objc2_foundation::{NSArray, NSAttributedString, NSObject, NSRange, NSString};
use std::cell::RefCell;

const SPACE_KEY_CODE: u16 = 49;

thread_local! {
    static KEY: RefCell<Option<(*const NSView, String)>> = const { RefCell::new(None) };
}

pub(super) fn install(builder: &mut ClassBuilder) {
    // SAFETY: These signatures match NSResponder and NSTextInputClient.
    unsafe {
        builder.add_method(
            sel!(interpretKeyEvents:),
            interpret_keys as extern "C-unwind" fn(_, _, _),
        );
        builder.add_method(
            sel!(insertText:replacementRange:),
            insert_text as extern "C-unwind" fn(_, _, _, _),
        );
    }
}

fn superclass(view: &NSView) -> &'static AnyClass {
    // Start super dispatch below the class that owns these overrides even if
    // the live view has been subclassed again, for example by accessibility.
    let mut class = view.class();
    loop {
        let parent = class
            .superclass()
            .expect("axtext content view has a superclass");
        if class.name() == super::CONTENT_VIEW_CLASS || class.name() == super::DEFERRED_VIEW_CLASS {
            return parent;
        }
        class = parent;
    }
}

extern "C-unwind" fn interpret_keys(view: &NSView, _selector: Sel, events: &NSArray<NSEvent>) {
    let key = events.firstObject().and_then(|event| {
        if event
            .modifierFlags()
            .intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control)
        {
            return None;
        }
        let raw = if event.keyCode() == SPACE_KEY_CODE {
            // winit reports the physical Space key as the named key Space.
            " ".to_owned()
        } else {
            event
                .characters()
                .map_or_else(String::new, |text| text.to_string())
        };
        Some((std::ptr::from_ref(view), raw))
    });
    let previous = KEY.replace(key);
    // SAFETY: The superclass accepts the same array of NSEvents.
    let _: () = unsafe { msg_send![super(view, superclass(view)), interpretKeyEvents: events] };
    KEY.replace(previous);
}

extern "C-unwind" fn insert_text(
    view: &NSView,
    _selector: Sel,
    value: &NSObject,
    replacement: NSRange,
) {
    let parent = superclass(view);
    if replacement.length == 0
        && KEY.with_borrow(|key| {
            let Some((owner, raw)) = key else {
                return false;
            };
            if !std::ptr::eq(*owner, view) {
                return false;
            }
            let attributed = value
                .downcast_ref::<NSAttributedString>()
                .map(NSAttributedString::string);
            let Some(text) = attributed
                .as_deref()
                .or_else(|| value.downcast_ref::<NSString>())
            else {
                return false;
            };
            let text = text.to_string();
            text != *raw && text.chars().next().is_some_and(|ch| !ch.is_control())
        })
    {
        // winit 0.30 only accepts insertText as an IME commit when marked text
        // exists. Give a direct commit a marked range for that same key so
        // that winit also suppresses the original keyboard text.
        // SAFETY: These methods are implemented by the superclass's text input client.
        let marked: Bool = unsafe { msg_send![view, hasMarkedText] };
        if !marked.as_bool() {
            let selection = NSRange::new(0, 0);
            let _: () = unsafe {
                msg_send![view, setMarkedText: value, selectedRange: selection, replacementRange: replacement]
            };
        }
    }
    // SAFETY: Forward the original AppKit value and replacement range.
    let _: () =
        unsafe { msg_send![super(view, parent), insertText: value, replacementRange: replacement] };
}
