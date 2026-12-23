use std::cell::{Cell, RefCell};
use std::sync::Once;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VIRTUAL_KEY, VK_DOWN,
    VK_ESCAPE, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::frames;
use crate::model::MouseButton;
use crate::platform;
use crate::render::{InputKind, LayerKind, NavKey, Wheel};

/// The longest step an animation takes at once.
const MAX_FRAME: std::time::Duration = std::time::Duration::from_millis(50);

const CLASS: windows::core::PCWSTR = w!("WindUpLayer");

/// Posted to the loop thread after pointer input was recorded, so that the loop wakes up and
/// hands it to the components. Its value only has to differ from the sources' wake-up.
const WM_INPUT_WAKE: u32 = WM_APP + 1;

/// Lives in the `Win32_UI_Controls` feature of the `windows` crate, which is not worth
/// pulling in for one constant.
const WM_MOUSELEAVE: u32 = 0x02A3;

/// Each layer has one timer at most: setting it again replaces it.
const TIMER: usize = 1;

/// Input recorded by the window procedure, in physical pixels: the backend turns it into DIPs.
/// Everything runs on the loop thread.
pub struct RawInput {
    pub hwnd: HWND,
    pub kind: InputKind,
    pub x: i32,
    pub y: i32,
    pub shift: bool,
    pub ctrl: bool,
}

thread_local! {
    static INPUT: RefCell<Vec<RawInput>> = const { RefCell::new(Vec::new()) };
    /// The layer the pointer is over, so `WM_MOUSELEAVE` is asked for once per visit.
    static TRACKED: Cell<Option<HWND>> = const { Cell::new(None) };
    /// The layer the wheel last turned over, and the part of a notch left over.
    static WHEEL: Cell<(Option<HWND>, i32)> = const { Cell::new((None, 0)) };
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
/// - Popups (menus) do take the focus: it is how they get keys, and hear that the user clicked
///   elsewhere (they lose it) without a mouse hook.
pub fn create(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    kind: LayerKind,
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
        let mut style =
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        match kind {
            LayerKind::Passive => style |= WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            LayerKind::Interactive => style |= WS_EX_NOACTIVATE,
            LayerKind::Popup => {}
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
        if kind == LayerKind::Popup {
            let _ = ShowWindow(hwnd, SW_SHOW);
            // If Windows refuses anyway, the popup still works with the mouse.
            platform::window::force_focus(platform::window::id(hwnd));
        } else {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        Ok(hwnd)
    }
}

/// Moves and resizes the window without changing its place among the topmost windows nor
/// activating it.
pub fn place(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) -> windows::core::Result<()> {
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        )
    }
}

/// Adds or removes `WS_EX_TRANSPARENT`, which lets clicks through a layered window.
pub fn set_click_through(hwnd: HWND, through: bool) {
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let style = if through {
            style | WS_EX_TRANSPARENT.0
        } else {
            style & !WS_EX_TRANSPARENT.0
        };
        SetWindowLongW(hwnd, GWL_EXSTYLE, style as i32);
    }
}

pub fn destroy(hwnd: HWND) {
    unsafe {
        if let Err(e) = DestroyWindow(hwnd) {
            log::warn!("DestroyWindow: {e}");
        }
    }
}

/// Sends `InputKind::Timer` to the layer once `delay_ms` are over.
pub fn set_timer(hwnd: HWND, delay_ms: u32) {
    if unsafe { SetTimer(Some(hwnd), TIMER, delay_ms.max(USER_TIMER_MINIMUM), None) } == 0 {
        log::warn!("SetTimer: {}", windows::core::Error::from_thread());
    }
}

pub fn is_foreground(hwnd: HWND) -> bool {
    unsafe { GetForegroundWindow() == hwnd }
}

/// The input recorded since the last call.
pub fn take_input() -> Vec<RawInput> {
    INPUT.with_borrow_mut(std::mem::take)
}

/// `MK_SHIFT` and `MK_CONTROL` in the `wParam` of mouse messages.
const MK_SHIFT: usize = 0x0004;
const MK_CONTROL: usize = 0x0008;

/// Adds a turn of the wheel to the part of a notch left over by the previous ones: touchpads and
/// smooth wheels send many small turns. Returns the whole notches, positive away from the user,
/// and what is left.
fn notches(left: i32, delta: i32) -> (i32, i32) {
    let notch = WHEEL_DELTA as i32;
    // Turned back: what was left the other way no longer counts.
    let total = if left.signum() == -delta.signum() {
        delta
    } else {
        left + delta
    };
    (total / notch, total % notch)
}

fn record_wheel(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
    let left = match WHEEL.get() {
        (Some(layer), left) if layer == hwnd => left,
        _ => 0,
    };
    let (count, left) = notches(left, ((wparam.0 >> 16) & 0xffff) as i16 as i32);
    WHEEL.set((Some(hwnd), left));
    // Unlike the other mouse messages, this one has screen coordinates.
    let (x, y) = position(lparam);
    let mut at = POINT { x, y };
    let _ = unsafe { ScreenToClient(hwnd, &mut at) };
    let wheel = if count > 0 { Wheel::Up } else { Wheel::Down };
    for _ in 0..count.abs() {
        record(RawInput {
            hwnd,
            kind: InputKind::Scroll(wheel),
            x: at.x,
            y: at.y,
            shift: wparam.0 & MK_SHIFT != 0,
            ctrl: wparam.0 & MK_CONTROL != 0,
        });
    }
}

/// The signed low and high words of the `lParam` of mouse messages.
fn position(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 & 0xffff) as i16 as i32,
        ((lparam.0 >> 16) & 0xffff) as i16 as i32,
    )
}

fn record(input: RawInput) {
    INPUT.with_borrow_mut(|queue| queue.push(input));
    let thread = unsafe { GetCurrentThreadId() };
    let _ = unsafe { PostThreadMessageW(thread, WM_INPUT_WAKE, WPARAM(0), LPARAM(0)) };
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let kind = match msg {
        // A click on a WS_EX_NOACTIVATE window can still activate it on some paths: refuse.
        // Popups are meant to be activated.
        WM_MOUSEACTIVATE if !is_popup(hwnd) => return LRESULT(MA_NOACTIVATE as isize),
        // The monitor changed scale: the default is to resize the window, but the layers are
        // created again for the new scale.
        WM_DPICHANGED => return LRESULT(0),
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            Some(InputKind::Move)
        }
        WM_MOUSELEAVE => {
            TRACKED.set(None);
            Some(InputKind::Leave)
        }
        // Captured while held, so that the release reaches us even off the layer: a drag ends
        // where the pointer is.
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(hwnd) };
            Some(InputKind::Press(MouseButton::Left))
        }
        WM_LBUTTONUP => {
            let _ = unsafe { ReleaseCapture() };
            Some(InputKind::Release(MouseButton::Left))
        }
        WM_RBUTTONDOWN => Some(InputKind::Press(MouseButton::Right)),
        WM_RBUTTONUP => Some(InputKind::Release(MouseButton::Right)),
        WM_MBUTTONDOWN => Some(InputKind::Press(MouseButton::Middle)),
        WM_MBUTTONUP => Some(InputKind::Release(MouseButton::Middle)),
        WM_MOUSEWHEEL => {
            record_wheel(hwnd, wparam, lparam);
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == TIMER => {
            let _ = unsafe { KillTimer(Some(hwnd), TIMER) };
            Some(InputKind::Timer)
        }
        // A long pause (the window was busy) counts as one frame, so nothing leaps.
        frames::WM_FRAME => Some(InputKind::Frame(
            std::time::Duration::from_micros(wparam.0 as u64).min(MAX_FRAME),
        )),
        WM_ACTIVATE if (wparam.0 & 0xffff) as u32 == WA_INACTIVE => Some(InputKind::Deactivated),
        WM_KEYDOWN => match VIRTUAL_KEY(wparam.0 as u16) {
            VK_UP => Some(InputKind::Key(NavKey::Up)),
            VK_DOWN => Some(InputKind::Key(NavKey::Down)),
            VK_PRIOR => Some(InputKind::Key(NavKey::PageUp)),
            VK_NEXT => Some(InputKind::Key(NavKey::PageDown)),
            VK_RETURN => Some(InputKind::Key(NavKey::Enter)),
            VK_SPACE => Some(InputKind::Key(NavKey::Space)),
            VK_ESCAPE => Some(InputKind::Key(NavKey::Escape)),
            _ => None,
        },
        // What `TranslateMessage` made of the keys: layout, dead keys and AltGr included.
        WM_CHAR => match wparam.0 as u32 {
            0x08 => Some(InputKind::Key(NavKey::Backspace)),
            0x7F => Some(InputKind::Key(NavKey::DeleteWord)),
            // Half of a surrogate pair is no `char`: emojis are left out.
            code => char::from_u32(code)
                .filter(|c| !c.is_control())
                .map(InputKind::Char),
        },
        _ => None,
    };
    if let Some(kind) = kind {
        let mut input = RawInput {
            hwnd,
            kind,
            x: 0,
            y: 0,
            shift: false,
            ctrl: false,
        };
        if kind.is_pointer() {
            (input.x, input.y) = position(lparam);
            input.shift = wparam.0 & MK_SHIFT != 0;
            input.ctrl = wparam.0 & MK_CONTROL != 0;
        }
        record(input);
        if msg == WM_ACTIVATE {
            // Activation also goes through the default handling (focus, caption state).
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn is_popup(hwnd: HWND) -> bool {
    let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    style & WS_EX_NOACTIVATE.0 == 0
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_turns_of_the_wheel_add_up_to_notches() {
        assert_eq!(notches(0, 120), (1, 0));
        assert_eq!(notches(0, -240), (-2, 0));
        assert_eq!(notches(0, 50), (0, 50));
        assert_eq!(notches(100, 50), (1, 30));
        assert_eq!(notches(-100, -50), (-1, -30));
        // Turned back.
        assert_eq!(notches(100, -30), (0, -30));
    }
}
