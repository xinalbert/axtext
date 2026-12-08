//! Align AppKit's window buttons with the tab strip and let egui own tab drags.

use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSView, NSWindow, NSWindowButton, NSWindowStyleMask};
use raw_window_handle::{
    AppKitWindowHandle, DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle,
    RawWindowHandle, WindowHandle,
};

const CONTENT_VIEW_CLASS: &std::ffi::CStr = c"AxtextTabContentView";
const DEFERRED_VIEW_CLASS: &std::ffi::CStr = c"AxtextDeferredTabContentView";
const BUTTONS_LEFT_MARGIN: f64 = 12.0;

struct SheetParent<'a>(&'a NSView);

impl HasWindowHandle for SheetParent<'_> {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let view = std::ptr::NonNull::from(self.0).cast();
        let handle = AppKitWindowHandle::new(view);
        // SAFETY: The parent retains the AppKit view for this borrowed handle.
        Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
    }
}

impl HasDisplayHandle for SheetParent<'_> {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::appkit())
    }
}

pub(super) fn open_save_sheet(
    mut dialog: rfd::AsyncFileDialog,
) -> impl std::future::Future<Output = Option<rfd::FileHandle>> {
    if let Some(main_thread) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(main_thread);
        let window = app.keyWindow().or_else(|| app.mainWindow());
        if let Some(view) = window.and_then(|window| window.contentView()) {
            dialog = dialog.set_parent(&SheetParent(&view));
        }
    }
    dialog.save_file()
}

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
    configure_content_view(view, CONTENT_VIEW_CLASS)
}

fn configure_content_view(view: &NSView, name: &std::ffi::CStr) -> Result<(), &'static str> {
    let original = view.class();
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

/// Look up the AppKit views because eframe exposes a native handle for the
/// root viewport only. AccessKit has already subclassed the root Winit view.
pub(super) fn layout_titlebars(tab_bar: egui::Rangef) {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let root_view = AnyClass::get(CONTENT_VIEW_CLASS);
    let winit_view = AnyClass::get(c"WinitView");
    let mut deferred_view = AnyClass::get(DEFERRED_VIEW_CLASS);
    let app = NSApplication::sharedApplication(main_thread);
    for window in app.windows().iter() {
        let mask = window.styleMask();
        if !mask.contains(NSWindowStyleMask::FullSizeContentView)
            || mask.contains(NSWindowStyleMask::FullScreen)
        {
            continue;
        }
        let Some(view) = window.contentView() else {
            continue;
        };
        let class = Some(view.class());
        if class != root_view && class != deferred_view {
            if class != winit_view || configure_content_view(&view, DEFERRED_VIEW_CLASS).is_err() {
                continue;
            }
            deferred_view = Some(view.class());
        }
        position_buttons(&window, tab_bar);
    }
}

fn position_buttons(window: &NSWindow, tab_bar: egui::Rangef) -> Option<()> {
    let close = window.standardWindowButton(NSWindowButton::CloseButton)?;
    // SAFETY: The retained views are used on the main thread during layout.
    let titlebar = unsafe { close.superview()? };
    let container = unsafe { titlebar.superview()? };
    let theme_frame = unsafe { container.superview()? };
    let bounds = theme_frame.bounds();
    let close_frame = close.frame();
    let half_height = close_frame.size.height * 0.5;
    let center = f64::from(tab_bar.center()).max(half_height);
    let height = f64::from(tab_bar.max).max(center + half_height);
    let mut frame = container.frame();
    frame.size.height = height;
    frame.origin.y = if theme_frame.isFlipped() {
        bounds.origin.y
    } else {
        bounds.origin.y + bounds.size.height - height
    };
    if frame != container.frame() {
        container.setFrame(frame);
    }
    if titlebar.frame() != container.bounds() {
        titlebar.setFrame(container.bounds());
    }

    let horizontal_offset = BUTTONS_LEFT_MARGIN - close_frame.origin.x;
    let bounds = titlebar.bounds();
    for button in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        let button = window.standardWindowButton(button)?;
        let frame = button.frame();
        let top = center - frame.size.height * 0.5;
        let mut origin = frame.origin;
        origin.x += horizontal_offset;
        origin.y = if titlebar.isFlipped() {
            bounds.origin.y + top
        } else {
            bounds.origin.y + bounds.size.height - top - frame.size.height
        };
        if origin != frame.origin {
            button.setFrameOrigin(origin);
        }
    }
    Some(())
}
