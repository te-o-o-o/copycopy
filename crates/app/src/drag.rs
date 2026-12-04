//! Dragging a row straight out of the window, into another application — a
//! chat window, an editor, a file manager.
//!
//! Built on the `drag` crate, which wraps the native drag-source APIs
//! (Windows OLE `IDropSource`, macOS `NSDraggingSession`). Its own
//! documentation rules Linux out: "winit currently cannot leverage this
//! crate on Linux yet" — it needs a real GTK window there, which an iced
//! window is not. Windows and macOS only; a row still copies normally
//! everywhere, drag or no drag.
//!
//! Only files travel: the crate's `DragItem::Data` — raw bytes, no file on
//! disk — is a documented no-op on Windows, real only on macOS, so it would
//! carry nothing on the platform this ships to first. That leaves images and
//! file entries — the two kinds a row can point at real paths for. An image
//! lives on disk by the time it can be selected (see `Message::Captured` in
//! `main.rs`); a file entry already carries the paths it was copied with.
//! Text, code and URL rows stay copy-only rather than routed through a
//! throwaway temp file for a platform this can't yet verify.

use std::path::PathBuf;

use iced::window::Window;

/// Longest side of the ghost image shown under the cursor while dragging.
/// The source file can be a full screenshot; carrying it around at that size
/// looks like the drag glitched rather than like a hand holding a picture.
#[cfg(any(target_os = "windows", target_os = "macos"))]
const GHOST: u32 = 160;

/// Starts the OS drag for `paths` and blocks until it ends — `DoDragDrop`
/// does not return early, and this is called from inside `window::run`
/// precisely so that blocking happens off the update loop's own return path.
///
/// Returns whether something was actually dropped somewhere, so the caller
/// can close the window exactly when a paste-and-switch by hand would have
/// left it: on a real drop, not on a cancelled one — and not on a drop back
/// into our own window either, on Windows (see `win32::contains`): nothing
/// was exported, so it must count the same as a cancel.
#[cfg(target_os = "windows")]
pub fn start(window: &dyn Window, paths: Vec<PathBuf>) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    let hwnd = win32::hwnd(window);
    let icon = ghost(&paths);
    let dropped = Arc::new(AtomicBool::new(false));
    let flag = dropped.clone();
    if let Err(e) = drag::start_drag(
        &window,
        drag::DragItem::Files(paths),
        icon,
        move |result, cursor_position| {
            let real = matches!(result, drag::DragResult::Dropped)
                && !hwnd.is_some_and(|h| win32::contains(h, &cursor_position));
            flag.store(real, Ordering::SeqCst);
        },
        drag::Options::default(),
    ) {
        eprintln!("glisser-déposer : {e}");
        return false;
    }
    dropped.load(Ordering::SeqCst)
}

/// AppKit reports problems by throwing Objective-C exceptions, and one thrown
/// inside the `drag` crate unwinds through Rust frames that cannot unwind: the
/// process aborted, with "panic in a function that cannot unwind" and no Rust
/// panic message before it. Caught here, a failed drag is one log line.
///
/// Always returns `false`: on macOS the drag session is asynchronous, so
/// `start_drag` returns before anything is dropped. The outcome arrives later,
/// in the callback, which wakes the application with `Wake::Dropped` — and only
/// for a drop outside our own window, like on Windows.
#[cfg(target_os = "macos")]
pub fn start(window: &dyn Window, paths: Vec<PathBuf>) -> bool {
    let icon = ghost(&paths);
    let view = appkit::view(window);
    let started = objc2::exception::catch(std::panic::AssertUnwindSafe(|| {
        drag::start_drag(
            &window,
            drag::DragItem::Files(paths),
            icon,
            move |result, _cursor_position| {
                if matches!(result, drag::DragResult::Dropped)
                    && !view.is_some_and(appkit::under_pointer)
                {
                    crate::wake(crate::Wake::Dropped);
                }
            },
            drag::Options::default(),
        )
    }));
    match started {
        Ok(Ok(())) => {}
        Ok(Err(e)) => eprintln!("glisser-déposer : {e}"),
        Err(exception) => eprintln!("glisser-déposer : exception AppKit {exception:?}"),
    }
    false
}

/// The macOS side of "was it dropped back into our own window". The pointer is
/// read when the drag ends rather than taken from the crate's callback, whose
/// position mixes points and pixels on a Retina screen; `mouseLocation` and the
/// window frame are both in screen points.
#[cfg(target_os = "macos")]
mod appkit {
    use objc2_app_kit::{NSEvent, NSView};

    /// The raw `NSView`, as an address: the drop callback must be `Send`, and a
    /// view reference is not.
    pub fn view(window: &dyn super::Window) -> Option<usize> {
        use iced::window::raw_window_handle::RawWindowHandle;
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr() as usize),
            _ => None,
        }
    }

    /// Whether the pointer is over the window holding `view`. Called from the
    /// drag callback, which AppKit runs on the main thread; the view is still
    /// alive then, since the window is created once and only ever hidden.
    pub fn under_pointer(view: usize) -> bool {
        // SAFETY: see above — a live view, on the main thread.
        let view = unsafe { &*(view as *const NSView) };
        let Some(window) = view.window() else {
            return false;
        };
        let frame = window.frame();
        let at = NSEvent::mouseLocation();
        at.x >= frame.origin.x
            && at.x < frame.origin.x + frame.size.width
            && at.y >= frame.origin.y
            && at.y < frame.origin.y + frame.size.height
    }
}

/// Moves the window with the pointer, from a press on the header.
///
/// winit's `drag_window` hands AppKit `NSApp.currentEvent`, but iced runs the
/// task later, outside the mouse-down's dispatch. After the window has been
/// hidden by Escape and shown again, activation events land in between, the
/// "current" event is no longer the press, and AppKit anchors the drag on a
/// bogus point: the window's corner jumps under the pointer. So the press is
/// rebuilt here from where the pointer really is.
#[cfg(target_os = "macos")]
pub fn move_window(window: &dyn Window) {
    use iced::window::raw_window_handle::RawWindowHandle;
    use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSView};
    use objc2_foundation::MainThreadMarker;

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: `window::run` calls this on the main thread, with the window alive.
    let view = unsafe { &*(handle.ns_view.as_ptr() as *const NSView) };
    let (Some(ns_window), Some(mtm)) = (view.window(), MainThreadMarker::new()) else {
        return;
    };
    let time = NSApplication::sharedApplication(mtm)
        .currentEvent()
        .map_or(0.0, |e| e.timestamp());
    let press = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseDown,
        ns_window.convertPointFromScreen(NSEvent::mouseLocation()),
        NSEventModifierFlags::empty(),
        time,
        ns_window.windowNumber(),
        None,
        0,
        1,
        1.0,
    );
    if let Some(press) = press {
        ns_window.performWindowDragWithEvent(&press);
    }
}

/// Whether a screen point still falls inside our own window — queried fresh
/// at drop time rather than cached, since the window can itself be dragged
/// or resized during the gesture. The raw `HWND`, not `window`, is what
/// crosses into the drop closure: that closure must be `'static`, and a
/// borrowed `&dyn Window` cannot be.
#[cfg(target_os = "windows")]
mod win32 {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

    pub fn hwnd(window: &dyn super::Window) -> Option<isize> {
        use iced::window::raw_window_handle::RawWindowHandle;
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }

    pub fn contains(hwnd: isize, pos: &drag::CursorPosition) -> bool {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let ok = unsafe { GetWindowRect(hwnd as _, &mut rect) };
        ok != 0
            && pos.x >= rect.left
            && pos.x < rect.right
            && pos.y >= rect.top
            && pos.y < rect.bottom
    }
}

/// The ghost shown under the cursor. A single picture gets a scaled-down
/// copy of itself, encoded in memory — the source file on disk stays the
/// drag payload untouched, only this preview shrinks. Anything else (several
/// files, or one that is not a picture) falls back to that first path's own
/// file, which the OS already knows how to draw an icon for.
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn ghost(paths: &[PathBuf]) -> drag::Image {
    if let [only] = paths {
        if let Some(thumb) = thumbnail(only) {
            return thumb;
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(icon) = finder_icon(&paths[0]) {
        return icon;
    }
    // `paths` is never empty: both callers build it from a `ClipItem` that
    // is already known to carry at least one path.
    drag::Image::File(paths[0].clone())
}

/// The file's icon as the Finder draws it. On macOS `drag::Image::File` asks
/// AppKit to load the file itself *as an image*, which a text file, a PDF or a
/// folder is not. TIFF because that is what `NSImage` hands out and what the
/// crate's `Image::Raw` reads back.
///
/// Redrawn at `GHOST` first: the icon holds every size up to 1024 pixels, and
/// read back from TIFF it took the largest, a ghost covering the screen
/// beside the 160-pixel thumbnails of pictures.
#[cfg(target_os = "macos")]
fn finder_icon(path: &std::path::Path) -> Option<drag::Image> {
    use objc2::AllocAnyThread;
    use objc2_app_kit::{NSImage, NSWorkspace};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

    let path = NSString::from_str(path.to_str()?);
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
    let size = NSSize::new(f64::from(GHOST), f64::from(GHOST));
    let ghost = NSImage::initWithSize(NSImage::alloc(), size);
    // Deprecated for resolution independence, which is beside the point here:
    // one bitmap at one size is exactly what is wanted.
    #[allow(deprecated)]
    {
        ghost.lockFocus();
        icon.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), size));
        ghost.unlockFocus();
    }
    Some(drag::Image::Raw(ghost.TIFFRepresentation()?.to_vec()))
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn thumbnail(path: &std::path::Path) -> Option<drag::Image> {
    let scaled = image::open(path).ok()?.thumbnail(GHOST, GHOST);
    let mut bytes = Vec::new();
    scaled
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .ok()?;
    Some(drag::Image::Raw(bytes))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn start(_window: &dyn Window, _paths: Vec<PathBuf>) -> bool {
    false
}
