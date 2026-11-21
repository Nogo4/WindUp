//! Screen information. `primary_screen` and `system_scale` are temporary: components only use
//! the primary monitor at the system scale until they follow the `Displays` events.

use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetDpiForSystem,
    MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, MONITORINFOF_PRIMARY, SM_CXSCREEN, SM_CYSCREEN,
};
use windows::core::BOOL;

use crate::model::{Monitor, PixelRect};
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

/// Every monitor, sorted by device name so two lists can be compared. Coordinates are physical
/// pixels: the process is per-monitor DPI aware, so Windows does not scale them.
pub fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    let data = LPARAM(&mut list as *mut Vec<Monitor> as isize);
    if !unsafe { EnumDisplayMonitors(None, None, Some(collect_monitor), data) }.as_bool() {
        log::error!("EnumDisplayMonitors failed");
    }
    list.sort_by(|a, b| a.name.cmp(&b.name));
    list
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> BOOL {
    // SAFETY: `data` is the `Vec` borrowed by `monitors`, alive for the whole enumeration.
    let list = unsafe { &mut *(data.0 as *mut Vec<Monitor>) };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) }.as_bool() {
        log::warn!("GetMonitorInfoW: {}", windows::core::Error::from_thread());
        return true.into();
    }
    let (mut dpi, mut unused) = (96, 0);
    if let Err(e) = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused) } {
        log::warn!("GetDpiForMonitor: {e}");
    }
    let name_len = info
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szDevice.len());
    list.push(Monitor {
        name: String::from_utf16_lossy(&info.szDevice[..name_len]),
        bounds: pixel_rect(info.monitorInfo.rcMonitor),
        work_area: pixel_rect(info.monitorInfo.rcWork),
        dpi,
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
    });
    true.into()
}

fn pixel_rect(rect: RECT) -> PixelRect {
    PixelRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}
