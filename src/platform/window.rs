//! Reading other applications' windows. Changing them (focus, minimize, close, place) only
//! happens on the user's request: a click, a bind or a setting of the config.

use std::ffi::c_void;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW,
    GetForegroundWindow, GetShellWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, HWND_NOTOPMOST, HWND_TOPMOST, InternalGetWindowText, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOWNA,
    SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow, ShowWindowAsync,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX,
};
use windows::core::BOOL;

use super::display;
use crate::model::{Monitor, PixelRect, Placement, WindowId, WindowInfo};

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

pub fn process_id(hwnd: HWND) -> u32 {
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

/// The monitor the user is working on: that of the focused window, or of the cursor when the
/// desktop, which spans every monitor, has the focus.
pub fn focused_monitor() -> Option<Monitor> {
    let name = foreground()
        .filter(|&hwnd| is_task_window(hwnd))
        .and_then(display::monitor_name_of)
        .or_else(display::monitor_name_at_cursor);
    let mut monitors = display::monitors_left_to_right();
    let index = monitors
        .iter()
        .position(|monitor| Some(&monitor.name) == name.as_ref())
        .or_else(|| monitors.iter().position(|monitor| monitor.primary))?;
    Some(monitors.swap_remove(index))
}

pub fn info(hwnd: HWND) -> WindowInfo {
    WindowInfo {
        id: id(hwnd),
        title: title(hwnd),
        class: class(hwnd),
    }
}

/// The text Windows keeps for the window, read without sending it any message.
/// `GetWindowTextW` would send WM_GETTEXT to a window of WindUp's own process: from another
/// thread, it waits for the thread owning the window, and the slide thread reading the bar's
/// layers while the loop thread waited for the slide deadlocked until a timeout.
pub fn title(hwnd: HWND) -> String {
    // No length function that sends nothing: grow until the text fits.
    let mut text = vec![0u16; 256];
    loop {
        let copied = unsafe { InternalGetWindowText(hwnd, &mut text) }.max(0) as usize;
        if copied + 1 < text.len() || text.len() >= 1 << 15 {
            return String::from_utf16_lossy(&text[..copied]);
        }
        text.resize(text.len() * 2, 0);
    }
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

/// The bounds of the windows a taskbar lists that are in sight: not minimized. Hidden and
/// cloaked ones are not listed.
pub fn areas_in_sight() -> Vec<PixelRect> {
    top_level_windows()
        .into_iter()
        .filter(|&hwnd| is_task_window(hwnd) && !unsafe { IsIconic(hwnd) }.as_bool())
        .filter_map(bounds)
        .collect()
}

/// Whether the window is one a taskbar lists: the Alt+Tab rule. Visible, titled, not a tool
/// window, and either without an owner or explicitly an application window.
pub fn is_task_window(hwnd: HWND) -> bool {
    if !is_visible(hwnd) || !is_top_level(hwnd) || title(hwnd).is_empty() || is_cloaked(hwnd) {
        return false;
    }
    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    if style & WS_EX_TOOLWINDOW.0 != 0 {
        return false;
    }
    let owned = unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok_and(|owner| !owner.is_invalid());
    !owned || style & WS_EX_APPWINDOW.0 != 0
}

/// Windows 10+ keeps the windows of other virtual desktops and suspended Store apps "visible"
/// but cloaked.
pub fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let read = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        )
    };
    read.is_ok() && cloaked != 0
}

pub fn hwnd(id: WindowId) -> HWND {
    HWND(id.0 as *mut c_void)
}

/// Brings the window to the front, restoring it first if it is minimized. Windows only lets a
/// process take the foreground right after the user gave it input, which a click on one of our
/// layers is.
pub fn focus(id: WindowId) {
    let hwnd = hwnd(id);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if !SetForegroundWindow(hwnd).as_bool() {
            log::warn!("SetForegroundWindow({id:?}) refused");
        }
    }
}

pub fn minimize(id: WindowId) {
    // Asynchronous: a frozen application cannot block the loop.
    if !unsafe { ShowWindowAsync(hwnd(id), SW_MINIMIZE) }.as_bool() {
        log::warn!("ShowWindowAsync({id:?}) failed");
    }
}

/// Whether the window can still be maximized: it is not yet, and has a maximize button to
/// press. Dialogs, fixed-size windows and fullscreen games have none.
pub fn can_maximize(id: WindowId) -> bool {
    let window = hwnd(id);
    let style = unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32;
    style & WS_MAXIMIZEBOX.0 != 0 && !unsafe { IsZoomed(window) }.as_bool()
}

/// On the monitor the window is on. Also gives it the focus: `ShowWindow` has no way to
/// maximize without activating.
pub fn maximize(id: WindowId) {
    if !unsafe { ShowWindowAsync(hwnd(id), SW_MAXIMIZE) }.as_bool() {
        log::warn!("maximizing {id:?} failed");
    }
}

/// The AppUserModelID the window was given, which Windows groups taskbar buttons by. Most
/// programs leave it unset: Windows then groups by executable.
pub fn aumid(id: WindowId) -> Option<String> {
    use windows::Win32::UI::Shell::PropertiesSystem::{
        IPropertyStore, SHGetPropertyStoreForWindow,
    };

    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(hwnd(id)) }.ok()?;
    let value = unsafe { store.GetValue(&APP_USER_MODEL_ID) }.ok()?;
    let text = value.to_string();
    (!text.is_empty()).then_some(text)
}

/// `PKEY_AppUserModel_ID`, from a feature of the `windows` crate not worth pulling in for it.
pub const APP_USER_MODEL_ID: windows::Win32::Foundation::PROPERTYKEY =
    windows::Win32::Foundation::PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    };

/// Asks the window to close, as its close button would: it can still ask to save first.
pub fn close(id: WindowId) {
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

    if let Err(e) = unsafe { PostMessageW(Some(hwnd(id)), WM_CLOSE, WPARAM(0), LPARAM(0)) } {
        log::warn!("closing {id:?}: {e}");
    }
}

/// Moves and resizes the focused window, applying the placements one after the other. Only an
/// application window: never the desktop, a shell window or one of WindUp's.
pub fn place_focused(placements: &[Placement]) {
    let Some(window) = foreground() else {
        return;
    };
    if !is_task_window(window) || process_id(window) == unsafe { GetCurrentProcessId() } {
        log::debug!("not placing {:?}: not an application window", id(window));
        return;
    }
    // A maximized window ignores a new position: Windows keeps it maximized.
    if unsafe { IsZoomed(window) }.as_bool() {
        let _ = unsafe { ShowWindow(window, SW_RESTORE) };
    }
    let (Some(visible), Some((area, dpi))) = (bounds(window), display::work_area_of(window)) else {
        return;
    };
    let scale = dpi as f32 / 96.0;
    let target = placements.iter().fold(visible, |rect, placement| {
        placement.apply(rect, area, scale)
    });
    set_visible_bounds(window, visible, target);
}

/// SetWindowPos takes the full window rectangle, invisible borders included: they are added
/// back around the wanted visible frame.
fn set_visible_bounds(window: HWND, visible: PixelRect, target: PixelRect) {
    let mut outer = RECT::default();
    if let Err(e) = unsafe { GetWindowRect(window, &mut outer) } {
        log::warn!("GetWindowRect({:?}): {e}", id(window));
        return;
    }
    let left = target.left - (visible.left - outer.left);
    let top = target.top - (visible.top - outer.top);
    let right = target.right + (outer.right - visible.right);
    let bottom = target.bottom + (outer.bottom - visible.bottom);
    // Asynchronous: a frozen application cannot block the loop.
    let flags = SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let moved = unsafe { SetWindowPos(window, None, left, top, right - left, bottom - top, flags) };
    // An administrator window refuses a non-elevated process (UIPI).
    if let Err(e) = moved {
        log::warn!("placing {:?}: {e}", id(window));
    }
}

pub fn is_minimized(id: WindowId) -> bool {
    unsafe { IsIconic(hwnd(id)) }.as_bool()
}

/// The full window rectangle, invisible resize borders included, as `SetWindowPos` and DWM
/// thumbnails see it.
pub fn outer_bounds(id: WindowId) -> Option<PixelRect> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd(id), &mut rect) }.ok()?;
    Some(PixelRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

pub fn is_task_window_id(id: WindowId) -> bool {
    is_task_window(hwnd(id))
}

/// Whether the handle still names a window: handles of destroyed windows get reused.
pub fn exists(id: WindowId) -> bool {
    unsafe { IsWindow(Some(hwnd(id))) }.as_bool()
}

/// Asynchronous, like every change below that targets another application's window: a
/// frozen application cannot block the loop.
pub fn hide(id: WindowId) {
    if !unsafe { ShowWindowAsync(hwnd(id), SW_HIDE) }.as_bool() {
        log::warn!("hiding {id:?} failed");
    }
}

/// Shows without activating, in the state it was hidden in (minimized stays minimized).
pub fn show(id: WindowId) {
    if !unsafe { ShowWindowAsync(hwnd(id), SW_SHOWNA) }.as_bool() {
        log::warn!("showing {id:?} failed");
    }
}

/// Turns DWM's own show and hide animations (fade and zoom) on or off for the window. They
/// play after the window is reported hidden: removed at that point, the slide's cover revealed
/// the old windows popping back in place to fade out. Windows accepts it on another process's
/// window.
pub fn set_transitions(id: WindowId, enabled: bool) {
    let disabled = BOOL::from(!enabled);
    let set = unsafe {
        DwmSetWindowAttribute(
            hwnd(id),
            DWMWA_TRANSITIONS_FORCEDISABLED,
            &disabled as *const BOOL as *const c_void,
            size_of::<BOOL>() as u32,
        )
    };
    if let Err(e) = set {
        log::debug!("transitions of {id:?}: {e}");
    }
}

/// The visible windows this one owns (dialogs, palettes): hiding a window leaves them on screen.
pub fn owned_windows(owner: WindowId) -> Vec<WindowId> {
    top_level_windows()
        .into_iter()
        .filter(|&w| is_visible(w))
        .filter(|&w| unsafe { GetWindow(w, GW_OWNER) }.is_ok_and(|o| o == hwnd(owner)))
        .map(id)
        .collect()
}

pub fn is_topmost(id: WindowId) -> bool {
    let style = unsafe { GetWindowLongPtrW(hwnd(id), GWL_EXSTYLE) } as u32;
    style & WS_EX_TOPMOST.0 != 0
}

pub fn set_topmost(id: WindowId, topmost: bool) {
    let after = if topmost {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    if let Err(e) = unsafe { SetWindowPos(hwnd(id), Some(after), 0, 0, 0, 0, flags) } {
        log::warn!("topmost {topmost} on {id:?}: {e}");
    }
}

/// Moves the window from one monitor to another, keeping its place and size as shares of the
/// work areas. A maximized window is maximized again on the new monitor.
pub fn move_to_monitor(id: WindowId, from: PixelRect, to: PixelRect) {
    let window = hwnd(id);
    let maximized = unsafe { IsZoomed(window) }.as_bool();
    if maximized {
        // A maximized window ignores a new position. Restoring it shows it: it was about to
        // be shown anyway.
        let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
    }
    let Some(visible) = bounds(window) else {
        return;
    };
    let share = |value: i32, start: i32, len: i32| (value - start) as f32 / len.max(1) as f32;
    let (from_w, from_h) = (from.right - from.left, from.bottom - from.top);
    let (to_w, to_h) = (to.right - to.left, to.bottom - to.top);
    let place = |value: i32, from_start, from_len, to_start, to_len: i32| {
        to_start + (share(value, from_start, from_len) * to_len as f32).round() as i32
    };
    let target = PixelRect {
        left: place(visible.left, from.left, from_w, to.left, to_w),
        top: place(visible.top, from.top, from_h, to.top, to_h),
        right: place(visible.right, from.left, from_w, to.left, to_w),
        bottom: place(visible.bottom, from.top, from_h, to.top, to_h),
    };
    set_visible_bounds(window, visible, target);
    if maximized {
        let _ = unsafe { ShowWindowAsync(window, SW_MAXIMIZE) };
    }
}

/// `SetForegroundWindow` is refused unless this process received the last input, which a bind
/// swallowed by the hook does not always count as. Injecting an empty mouse input makes it so.
pub fn force_focus(id: WindowId) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput};

    let window = hwnd(id);
    if unsafe { SetForegroundWindow(window) }.as_bool() {
        return;
    }
    let input = INPUT {
        r#type: INPUT_MOUSE,
        ..Default::default()
    };
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    if !unsafe { SetForegroundWindow(window) }.as_bool() {
        log::warn!("SetForegroundWindow({id:?}) refused");
    }
}

/// Gives the focus to the desktop, so that no hidden window keeps it.
pub fn focus_desktop() {
    let shell = unsafe { GetShellWindow() };
    if !shell.is_invalid() {
        force_focus(id(shell));
    }
}

pub fn process_id_of(id: WindowId) -> u32 {
    process_id(hwnd(id))
}
