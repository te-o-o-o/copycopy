//! Event-driven Windows backend.
//!
//! `AddClipboardFormatListener` posts `WM_CLIPBOARDUPDATE` to a message-only
//! window: no polling, no visible window, no hook. It is the API designed for
//! exactly this use case.

use std::sync::mpsc::Sender;

use copycopy_core::ClipEvent;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, GetClipboardData, GetClipboardOwner,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetMessageW,
    GetWindowThreadProcessId, RegisterClassW, TranslateMessage, CW_USEDEFAULT, HWND_MESSAGE, MSG,
    WM_CLIPBOARDUPDATE, WNDCLASSW,
};

use crate::Capture;

const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_DIB: u32 = 8;
const MAX_BYTES: usize = 32 * 1024 * 1024;

// The channel lives here because the Win32 window procedure is a free
// function: it has no `self` to hold it.
thread_local! {
    static SENDER: std::cell::RefCell<Option<Sender<Capture>>> =
        const { std::cell::RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn spawn(tx: Sender<Capture>) -> Result<(), String> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("copycopy-win32".into())
        .spawn(move || {
            SENDER.with(|s| *s.borrow_mut() = Some(tx));
            match create_listener_window() {
                Ok(hwnd) => {
                    let _ = ready_tx.send(Ok(()));
                    pump(hwnd);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        })
        .map_err(|e| e.to_string())?;

    ready_rx
        .recv()
        .map_err(|_| "the Win32 thread stopped".to_string())?
}

fn create_listener_window() -> Result<HWND, String> {
    unsafe {
        let class_name = wide("copycopy_clipboard_listener");
        let instance = GetModuleHandleW(std::ptr::null());

        let class = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // An already-registered class is not an error; we reuse it.
        RegisterClassW(&class);

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            wide("copycopy").as_ptr(),
            0,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            0,
            0,
            HWND_MESSAGE, // message-only window: never shown
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return Err("CreateWindowExW failed".into());
        }
        if AddClipboardFormatListener(hwnd) == 0 {
            return Err("AddClipboardFormatListener failed".into());
        }
        Ok(hwnd)
    }
}

fn pump(_hwnd: HWND) {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        if let Some((event, source)) = unsafe { read_clipboard(hwnd) } {
            SENDER.with(|s| {
                if let Some(tx) = s.borrow().as_ref() {
                    let _ = tx.send(Capture {
                        event,
                        source,
                        icon: None,
                    });
                }
            });
        }
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// The clipboard is a global resource locked by one process at a time, so
/// another application may be holding it when we arrive.
unsafe fn open_clipboard_retrying(hwnd: HWND) -> bool {
    for attempt in 0..10 {
        if unsafe { OpenClipboard(hwnd) } != 0 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10 * (attempt + 1)));
    }
    false
}

unsafe fn read_clipboard(hwnd: HWND) -> Option<(ClipEvent, String)> {
    if !unsafe { open_clipboard_retrying(hwnd) } {
        return None;
    }
    let result = unsafe { read_clipboard_locked() };
    unsafe { CloseClipboard() };
    result
}

/// Whether the clipboard carries a password manager's "do not record" marker.
/// The clipboard must already be open.
unsafe fn secret_marked_locked() -> bool {
    // Password managers set these formats to ask clipboard managers not to
    // retain the content. We obey.
    let exclude = unsafe {
        RegisterClipboardFormatW(wide("ExcludeClipboardContentFromMonitorProcessing").as_ptr())
    };
    let can_include =
        unsafe { RegisterClipboardFormatW(wide("CanIncludeInClipboardHistory").as_ptr()) };
    if exclude != 0 && unsafe { IsClipboardFormatAvailable(exclude) } != 0 {
        return true;
    }
    if can_include != 0 && unsafe { IsClipboardFormatAvailable(can_include) } != 0 {
        // Present with value 0 means "do not record in history".
        if let Some(bytes) = unsafe { clipboard_bytes(can_include) } {
            if bytes.first().is_some_and(|b| *b == 0) {
                return true;
            }
        }
    }
    false
}

/// The same check from outside the listener, for the polling fallback, which
/// cannot see clipboard formats through `arboard`. A clipboard that cannot be
/// opened counts as secret: when in doubt, nothing is recorded.
pub(crate) fn clipboard_is_secret() -> bool {
    if !unsafe { open_clipboard_retrying(std::ptr::null_mut()) } {
        return true;
    }
    let secret = unsafe { secret_marked_locked() };
    unsafe { CloseClipboard() };
    secret
}

unsafe fn read_clipboard_locked() -> Option<(ClipEvent, String)> {
    if unsafe { secret_marked_locked() } {
        return None;
    }

    let source = unsafe { owner_process_name() }.unwrap_or_default();

    // PNG first: that is what browsers and the Snipping Tool provide.
    let png_format = unsafe { RegisterClipboardFormatW(wide("PNG").as_ptr()) };
    if png_format != 0 && unsafe { IsClipboardFormatAvailable(png_format) } != 0 {
        if let Some(png) = unsafe { clipboard_bytes(png_format) } {
            if !png.is_empty() {
                let size = crate::png_size(&png);
                return Some((ClipEvent::Image { png, size }, source));
            }
        }
    }

    if unsafe { IsClipboardFormatAvailable(CF_HDROP) } != 0 {
        if let Some(paths) = unsafe { read_hdrop() } {
            if !paths.is_empty() {
                return Some((ClipEvent::Files(paths), source));
            }
        }
    }

    if unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) } != 0 {
        if let Some(text) = unsafe { read_unicode_text() } {
            if !text.trim().is_empty() {
                return Some((ClipEvent::Text(text), source));
            }
        }
    }

    // Last resort for images: a raw DIB, repackaged as a BMP — a DIB is just
    // a BMP stripped of its 14-byte file header — so it can be converted to
    // PNG.
    if unsafe { IsClipboardFormatAvailable(CF_DIB) } != 0 {
        if let Some(dib) = unsafe { clipboard_bytes(CF_DIB) } {
            if let Some(png) = dib_to_png(&dib) {
                let size = crate::png_size(&png);
                return Some((ClipEvent::Image { png, size }, source));
            }
        }
    }

    None
}

unsafe fn clipboard_bytes(format: u32) -> Option<Vec<u8>> {
    let handle = unsafe { GetClipboardData(format) };
    if handle.is_null() {
        return None;
    }
    let ptr = unsafe { GlobalLock(handle as _) };
    if ptr.is_null() {
        return None;
    }
    let len = unsafe { GlobalSize(handle as _) };
    let out = if len == 0 || len > MAX_BYTES {
        None
    } else {
        Some(unsafe { std::slice::from_raw_parts(ptr as *const u8, len) }.to_vec())
    };
    unsafe { GlobalUnlock(handle as _) };
    out
}

unsafe fn read_unicode_text() -> Option<String> {
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT) };
    if handle.is_null() {
        return None;
    }
    let ptr = unsafe { GlobalLock(handle as _) } as *const u16;
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while len < MAX_BYTES / 2 && unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    let text = String::from_utf16_lossy(slice);
    unsafe { GlobalUnlock(handle as _) };
    Some(text)
}

unsafe fn read_hdrop() -> Option<Vec<std::path::PathBuf>> {
    let handle = unsafe { GetClipboardData(CF_HDROP) };
    if handle.is_null() {
        return None;
    }
    let hdrop = handle as HDROP;
    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, std::ptr::null_mut(), 0) };
    let mut paths = Vec::with_capacity(count as usize);
    for i in 0..count {
        let needed = unsafe { DragQueryFileW(hdrop, i, std::ptr::null_mut(), 0) };
        if needed == 0 {
            continue;
        }
        let mut buf = vec![0u16; needed as usize + 1];
        let written = unsafe { DragQueryFileW(hdrop, i, buf.as_mut_ptr(), buf.len() as u32) };
        if written > 0 {
            buf.truncate(written as usize);
            paths.push(std::path::PathBuf::from(String::from_utf16_lossy(&buf)));
        }
    }
    Some(paths)
}

/// Name of the executable owning the clipboard, without path or extension.
unsafe fn owner_process_name() -> Option<String> {
    unsafe { process_name(GetClipboardOwner()) }
}

/// The same name for the window in front, `None` when it is ours.
pub(crate) fn front_app() -> Option<String> {
    unsafe { process_name(GetForegroundWindow()) }
}

/// Name of the executable behind a window, unless that is copycopy.
unsafe fn process_name(window: HWND) -> Option<String> {
    if window.is_null() {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let handle: HANDLE = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut buf = vec![0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) };
    unsafe { CloseHandle(handle) };
    if ok == 0 {
        return None;
    }
    buf.truncate(len as usize);
    let full = String::from_utf16_lossy(&buf);
    std::path::Path::new(&full)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
}

/// A CF_DIB is a BMP missing its file header: we give it back, then let
/// `image` do the conversion.
fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?) as usize;
    let bit_count = u16::from_le_bytes(dib[14..16].try_into().ok()?) as usize;
    let clr_used = u32::from_le_bytes(dib[32..36].try_into().ok()?) as usize;
    let palette = if bit_count <= 8 {
        let entries = if clr_used == 0 {
            1usize << bit_count
        } else {
            clr_used
        };
        entries * 4
    } else {
        0
    };

    let file_size = 14 + dib.len();
    let pixel_offset = 14 + header_size + palette;
    let mut bmp = Vec::with_capacity(file_size);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(file_size as u32).to_le_bytes());
    bmp.extend_from_slice(&0u16.to_le_bytes());
    bmp.extend_from_slice(&0u16.to_le_bytes());
    bmp.extend_from_slice(&(pixel_offset as u32).to_le_bytes());
    bmp.extend_from_slice(dib);

    let decoded = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp).ok()?;
    let mut png = Vec::new();
    decoded
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some(png)
}

/// Whether a rectangle overlaps a connected monitor. Windows places a window
/// wherever it is told, so a position remembered on a screen since unplugged
/// opens the popup where nobody can see it.
// ponytail: the remembered position is logical and monitor bounds physical; an
// overlap test absorbs the gap at the scales in use. Convert if one shows up.
pub fn on_screen(x: f32, y: f32, w: f32, h: f32) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
    let rect = RECT {
        left: x as i32,
        top: y as i32,
        right: (x + w) as i32,
        bottom: (y + h) as i32,
    };
    // SAFETY: reads the rectangle and nothing else.
    !unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) }.is_null()
}
