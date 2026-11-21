//! Screen information. Temporary: only the primary monitor at the system scale, until the
//! display source (monitors, DPI changes) exists.

use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

use crate::render::Rect;

/// Without this, Windows virtualizes coordinates on scaled screens and stretches our output,
/// which makes it blurry. Must run before any window is created.
pub fn init_dpi_awareness() {
    if let Err(e) =
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
    {
        log::warn!("SetProcessDpiAwarenessContext: {e}");
    }
}

/// Physical pixels per DIP.
pub fn system_scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

/// The primary monitor, in DIPs.
pub fn primary_screen(scale: f32) -> Rect {
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    Rect {
        x: 0.0,
        y: 0.0,
        width: width as f32 / scale,
        height: height as f32 / scale,
    }
}
