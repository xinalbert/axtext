//! Keep AppKit's titlebar dragging out of the egui tab gestures.

use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{sel, MainThreadMarker};
use objc2_app_kit::NSView;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

extern "C-unwind" fn content_can_move_window(_view: &NSView, _selector: Sel) -> Bool {
    // A tab drag can cross a blank titlebar area. Its ownership stays with egui
    // until release. The blank area explicitly requests window dragging.
    Bool::NO
}

pub(super) fn configure(cc: &eframe::CreationContext<'_>) -> Result<(), &'static str> {
    MainThreadMarker::new().ok_or("window setup must run on the main thread")?;
    let handle = cc
        .window_handle()
        .map_err(|_| "missing native window handle")?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return Err("unexpected native window handle");
    };
    // SAFETY: eframe keeps this AppKit view alive for the borrowed window handle.
    // This function runs on the main thread before the window receives input.
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let window = view.window().ok_or("content view has no window")?;
    window.setMovableByWindowBackground(false);
    let original = view.class();
    let name = c"AxtextTabContentView";
    let subclass = if let Some(class) = AnyClass::get(name) {
        if original == class {
            return Ok(());
        }
        if class.superclass() != Some(original) {
            return Err("unexpected content view class");
        }
        class
    } else {
        let mut builder =
            ClassBuilder::new(name, original).ok_or("could not subclass content view")?;
        // SAFETY: NSView declares this no-argument BOOL getter. The subclass
        // adds no instance variables and inherits the window backend's handlers.
        unsafe {
            builder.add_method(
                sel!(mouseDownCanMoveWindow),
                content_can_move_window as extern "C-unwind" fn(_, _) -> _,
            );
        }
        builder.register()
    };
    // SAFETY: The subclass directly extends the live view class without changing
    // its instance layout. Its only override changes native drag-region behavior.
    unsafe {
        AnyObject::set_class(view, subclass);
    }
    debug_assert!(!view.mouseDownCanMoveWindow());
    Ok(())
}
