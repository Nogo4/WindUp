use std::cell::{Cell, RefCell};
use std::sync::Once;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use crate::model::MouseButton;
use crate::render::PointerKind;

const CLASS: windows::core::PCWSTR = w!("WindUpLayer");

/// Posted to the loop thread after pointer input was recorded, so that the loop wakes up and
/// hands it to the components. Its value only has to differ from the sources' wake-up.
const WM_INPUT_WAKE: u32 = WM_APP + 1;

/// Lives in the `Win32_UI_Controls` feature of the `windows` crate, which is not worth
/// pulling in for one constant.
const WM_MOUSELEAVE: u32 = 0x02A3;

/// Pointer input recorded by the window procedure, in physical pixels: the backend turns it
/// into DIPs. Everything runs on the loop thread.
pub struct RawInput {
    pub hwnd: HWND,
    pub kind: PointerKind,
    pub x: i32,
    pub y: i32,
}

thread_local! {
    static INPUT: RefCell<Vec<RawInput>> = const { RefCell::new(Vec::new()) };
    /// The layer the pointer is over, so `WM_MOUSELEAVE` is asked for once per visit.
    static TRACKED: Cell<Option<HWND>> = const { Cell::new(None) };
}

/// Creates the window hosting one layer, in physical pixels.
///
/// - `WS_EX_NOREDIRECTIONBITMAP`: no opaque backing bitmap, only our DirectComposition visuals
///   show, which is what gives real per-pixel transparency.
/// - `WS_EX_LAYERED | WS_EX_TRANSPARENT`: clicks go through to the windows underneath. Without
///   `WS_EX_LAYERED`, `WS_EX_TRANSPARENT` alone does not affect hit-testing. Interactive layers
///   leave `WS_EX_TRANSPARENT` out.
/// - `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`: no taskbar or Alt+Tab entry, never steals focus,
///   even when clicked: the window that had the focus keeps it.
pub fn create(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    interactive: bool,
) -> windows::core::Result<HWND> {
    static REGISTER: Once = Once::new();
    unsafe {
        let instance = GetModuleHandleW(None)?;
        REGISTER.call_once(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                log::error!("RegisterClassW: {}", windows::core::Error::from_thread());
            }
        });
        let mut style = WS_EX_NOREDIRECTIONBITMAP
            | WS_EX_LAYERED
            | WS_EX_TOPMOST
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE;
        if !interactive {
            style |= WS_EX_TRANSPARENT;
        }
        let hwnd = CreateWindowExW(
            style,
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

/// The input recorded since the last call.
pub fn take_input() -> Vec<RawInput> {
    INPUT.with_borrow_mut(std::mem::take)
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let kind = match msg {
        // A click on a WS_EX_NOACTIVATE window can still activate it on some paths: refuse.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            Some(PointerKind::Move)
        }
        WM_MOUSELEAVE => {
            TRACKED.set(None);
            Some(PointerKind::Leave)
        }
        // Captured while held, so that the release reaches us even off the layer: a drag ends
        // where the pointer is.
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(hwnd) };
            Some(PointerKind::Press(MouseButton::Left))
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            Some(PointerKind::Release(MouseButton::Left))
        }
        WM_RBUTTONDOWN => Some(PointerKind::Press(MouseButton::Right)),
        WM_RBUTTONUP => Some(PointerKind::Release(MouseButton::Right)),
        WM_MBUTTONDOWN => Some(PointerKind::Press(MouseButton::Middle)),
        WM_MBUTTONUP => Some(PointerKind::Release(MouseButton::Middle)),
        _ => None,
    };
    if let Some(kind) = kind {
        // Client coordinates, signed: the low and high words of lParam.
        let x = (lparam.0 & 0xffff) as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
        INPUT.with_borrow_mut(|input| input.push(RawInput { hwnd, kind, x, y }));
        let thread = unsafe { GetCurrentThreadId() };
        let _ = unsafe { PostThreadMessageW(thread, WM_INPUT_WAKE, WPARAM(0), LPARAM(0)) };
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Windows only sends `WM_MOUSELEAVE` when asked, and forgets after sending it once.
fn track_leave(hwnd: HWND) {
    if TRACKED.get() == Some(hwnd) {
        return;
    }
    TRACKED.set(Some(hwnd));
    let mut track = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    if let Err(e) = unsafe { TrackMouseEvent(&mut track) } {
        log::warn!("TrackMouseEvent: {e}");
    }
}
