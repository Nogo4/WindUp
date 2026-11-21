use std::sync::Once;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const CLASS: windows::core::PCWSTR = w!("WindUpLayer");

/// Creates the window hosting one layer, in physical pixels.
///
/// - `WS_EX_NOREDIRECTIONBITMAP`: no opaque backing bitmap, only our DirectComposition visuals
///   show, which is what gives real per-pixel transparency.
/// - `WS_EX_LAYERED | WS_EX_TRANSPARENT`: clicks go through to the windows underneath. Without
///   `WS_EX_LAYERED`, `WS_EX_TRANSPARENT` alone does not affect hit-testing.
/// - `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`: no taskbar or Alt+Tab entry, never steals focus.
pub fn create(x: i32, y: i32, width: i32, height: i32) -> windows::core::Result<HWND> {
    static REGISTER: Once = Once::new();
    unsafe {
        let instance = GetModuleHandleW(None)?;
        REGISTER.call_once(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                log::error!("RegisterClassW: {}", windows::core::Error::from_thread());
            }
        });
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE,
            CLASS,
            w!("WindUp"),
            WS_POPUP,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // A layered window stays invisible until its attributes are set once.
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Ok(hwnd)
    }
}

pub fn destroy(hwnd: HWND) {
    unsafe {
        if let Err(e) = DestroyWindow(hwnd) {
            log::warn!("DestroyWindow: {e}");
        }
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
