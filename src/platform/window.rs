//! Reading other applications' windows. Nothing here changes them.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::BOOL;

use crate::model::{PixelRect, WindowId, WindowInfo};

pub fn id(hwnd: HWND) -> WindowId {
    WindowId(hwnd.0 as isize)
}

/// Every top-level window, visible or not, except WindUp's own.
pub fn top_level_windows() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::new();
    let data = LPARAM(&mut list as *mut Vec<HWND> as isize);
    if let Err(e) = unsafe { EnumWindows(Some(collect_window), data) } {
        log::error!("EnumWindows: {e}");
    }
    let own = unsafe { GetCurrentProcessId() };
    list.retain(|&hwnd| process_id(hwnd) != own);
    list
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: `data` is the `Vec` borrowed by `top_level_windows`, alive for the enumeration.
    unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(hwnd);
    true.into()
}

fn process_id(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

pub fn is_top_level(hwnd: HWND) -> bool {
    hwnd == unsafe { GetAncestor(hwnd, GA_ROOT) }
}

pub fn is_visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

/// `None` while no window has the focus (desktop being switched, lock screen...).
pub fn foreground() -> Option<HWND> {
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_invalid()).then_some(hwnd)
}

pub fn info(hwnd: HWND) -> WindowInfo {
    WindowInfo {
        id: id(hwnd),
        title: title(hwnd),
        class: class(hwnd),
    }
}

/// For another process's window, GetWindowTextW reads the text Windows keeps for it instead of
/// sending WM_GETTEXT, so a frozen application cannot block us.
pub fn title(hwnd: HWND) -> String {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut text = vec![0u16; len as usize + 1];
    let copied = unsafe { GetWindowTextW(hwnd, &mut text) };
    String::from_utf16_lossy(&text[..copied.max(0) as usize])
}

fn class(hwnd: HWND) -> String {
    // Class names are limited to 256 characters.
    let mut name = [0u16; 257];
    let len = unsafe { GetClassNameW(hwnd, &mut name) };
    String::from_utf16_lossy(&name[..len.max(0) as usize])
}

/// The bounds as seen on screen. Since Windows 10, GetWindowRect includes invisible resize
/// borders of about 7 pixels on the left, right and bottom; DWM knows the visible frame.
pub fn bounds(hwnd: HWND) -> Option<PixelRect> {
    let mut rect = RECT::default();
    let visible = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        )
    };
    if visible.is_err() {
        unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    }
    Some(PixelRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}
