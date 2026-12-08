//! Receives document URLs from Launch Services before and after the editor starts.

use objc2::runtime::{AnyObject, Imp, Sel};
use objc2::{ffi, sel, MainThreadMarker};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSArray, NSURL};
use std::cell::RefCell;
use std::ffi::{CStr, OsStr};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

#[derive(Default)]
struct Documents {
    pending: Vec<PathBuf>,
    context: Option<egui::Context>,
}

thread_local! {
    static DOCUMENTS: RefCell<Documents> = RefCell::new(Documents::default());
}

pub(crate) fn run(
    options: eframe::NativeOptions,
    create: eframe::AppCreator<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop =
        winit::event_loop::EventLoop::<eframe::UserEvent>::with_user_event().build()?;
    install()?;
    let create: eframe::AppCreator<'_> = Box::new(move |cc| {
        DOCUMENTS.with_borrow_mut(|documents| documents.context = Some(cc.egui_ctx.clone()));
        create(cc)
    });
    let mut app = eframe::create_native("axtext", options, create, &event_loop);
    event_loop.run_app(&mut app)?;
    Ok(())
}

fn install() -> io::Result<()> {
    let main_thread =
        MainThreadMarker::new().ok_or_else(|| io::Error::other("expected main thread"))?;
    let app = NSApplication::sharedApplication(main_thread);
    let delegate = app
        .delegate()
        .ok_or_else(|| io::Error::other("winit did not install its application delegate"))?;
    let object: &AnyObject = (*delegate).as_ref();
    let class = object.class();
    let selector = sel!(application:openURLs:);

    // Keep winit's delegate and its lifecycle methods. Add just the missing
    // callback before NSApplication starts handling the initial open event.
    // SAFETY: The method encoding and callback signature match NSApplicationDelegate.
    // The runtime stores the implementation for the lifetime of the program.
    let added = class.instance_method(selector).is_none()
        && unsafe {
            let callback: extern "C" fn(&AnyObject, Sel, &NSApplication, &NSArray<NSURL>) =
                open_urls;
            ffi::class_addMethod(
                std::ptr::from_ref(class).cast_mut(),
                selector,
                std::mem::transmute::<_, Imp>(callback),
                c"v@:@@".as_ptr(),
            )
            .as_bool()
        };
    if !added {
        return Err(io::Error::other(
            "could not attach the macOS document callback",
        ));
    }

    // Refresh AppKit's cached delegate capabilities without replacing its object.
    app.setDelegate(None);
    app.setDelegate(Some(&delegate));
    Ok(())
}

extern "C" fn open_urls(
    _delegate: &AnyObject,
    _selector: Sel,
    _app: &NSApplication,
    urls: &NSArray<NSURL>,
) {
    let context = DOCUMENTS.with_borrow_mut(|documents| {
        for url in urls.iter().filter(|url| url.isFileURL()) {
            // SAFETY: A file URL provides a NUL-terminated representation valid
            // while the URL is alive. PathBuf copies the bytes before it drops.
            let path = unsafe { CStr::from_ptr(url.fileSystemRepresentation().as_ptr()) };
            documents
                .pending
                .push(PathBuf::from(OsStr::from_bytes(path.to_bytes())));
        }
        documents.context.clone()
    });
    if let Some(context) = context {
        context.request_repaint_of(egui::ViewportId::ROOT);
    }
}

pub(crate) fn has_pending() -> bool {
    DOCUMENTS.with_borrow(|documents| !documents.pending.is_empty())
}

pub(crate) fn take_pending() -> Vec<PathBuf> {
    DOCUMENTS.with_borrow_mut(|documents| std::mem::take(&mut documents.pending))
}
