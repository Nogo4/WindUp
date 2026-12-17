//! Room kept along a screen edge for a bar: maximized windows stop before it, as they do before
//! the Windows taskbar. Windows calls such a bar an app bar.
//!
//! Nothing persistent is touched: the room is given back when WindUp stops, and Windows gives
//! it back by itself if the process dies.

use std::sync::Once;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABN_POSCHANGED, APPBARDATA,
    SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use crate::config::Edge;
use crate::model::{Event, PixelRect};

/// Sent by the shell to the app bar's window when other app bars or the taskbar move.
const CALLBACK: u32 = WM_APP + 0x20;

/// What is kept: `thickness` pixels of `monitor` along `edge`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Reservation {
    monitor: PixelRect,
    edge: Edge,
    thickness: i32,
}

/// Keeps the room while it lives.
pub struct AppBar {
    /// Hidden: the shell only needs a window to talk to, the bar's own layer is drawn apart.
    hwnd: HWND,
    /// Read back by the window procedure: boxed so that its address stays the same.
    reservation: Box<Reservation>,
}

impl AppBar {
    pub fn reserve(monitor: PixelRect, edge: Edge, thickness: i32) -> anyhow::Result<Self> {
        let reservation = Box::new(Reservation {
            monitor,
            edge,
            thickness,
        });
        let hwnd = create_window()?;
        unsafe {
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                &*reservation as *const Reservation as isize,
            )
        };
        let bar = Self { hwnd, reservation };
        bar.register();
        Ok(bar)
    }

    /// Explorer forgets the app bars when it restarts.
    pub fn on_event(&self, event: &Event) {
        if matches!(event, Event::ShellRestarted) {
            self.register();
        }
    }

    fn register(&self) {
        let mut data = data(self.hwnd);
        data.uCallbackMessage = CALLBACK;
        // Fails when the window is already registered: the position is set again anyway.
        unsafe { SHAppBarMessage(ABM_NEW, &mut data) };
        set_pos(self.hwnd, &self.reservation);
    }
}

impl Drop for AppBar {
    fn drop(&mut self) {
        let mut data = data(self.hwnd);
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &mut data);
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            if let Err(e) = DestroyWindow(self.hwnd) {
                log::warn!("app bar: DestroyWindow: {e}");
            }
        }
        log::info!("app bar: room given back");
    }
}

/// The strip of `monitor` along `edge`, `thickness` pixels deep.
fn strip(monitor: PixelRect, edge: Edge, thickness: i32) -> PixelRect {
    match edge {
        Edge::Top => PixelRect {
            bottom: monitor.top + thickness,
            ..monitor
        },
        Edge::Bottom => PixelRect {
            top: monitor.bottom - thickness,
            ..monitor
        },
    }
}

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        ..Default::default()
    }
}

/// Asks for the strip, then takes what the shell grants. Another app bar on the same edge (the
/// taskbar, even hidden) moves the strip away from itself: it is then kept as deep, further in.
fn set_pos(hwnd: HWND, reservation: &Reservation) {
    let Reservation {
        monitor,
        edge,
        thickness,
    } = *reservation;
    let wanted = strip(monitor, edge, thickness);
    let mut data = data(hwnd);
    data.uEdge = match edge {
        Edge::Top => ABE_TOP,
        Edge::Bottom => ABE_BOTTOM,
    };
    data.rc = RECT {
        left: wanted.left,
        top: wanted.top,
        right: wanted.right,
        bottom: wanted.bottom,
    };
    unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut data) };
    match edge {
        Edge::Top => data.rc.bottom = data.rc.top + thickness,
        Edge::Bottom => data.rc.top = data.rc.bottom - thickness,
    }
    unsafe { SHAppBarMessage(ABM_SETPOS, &mut data) };
    log::info!(
        "app bar: {thickness} px kept along the {edge:?} edge ({}, {}, {}, {})",
        data.rc.left,
        data.rc.top,
        data.rc.right,
        data.rc.bottom
    );
}

fn create_window() -> windows::core::Result<HWND> {
    static REGISTER: Once = Once::new();
    const CLASS: windows::core::PCWSTR = w!("WindUpAppBar");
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
        // Never shown. A tool window, so that it would not get a taskbar button if it were.
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("WindUp app bar"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == CALLBACK && wparam.0 as u32 == ABN_POSCHANGED {
        let pointer = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Reservation;
        // Set by `AppBar::reserve` and cleared before the box is freed.
        if let Some(reservation) = unsafe { pointer.as_ref() } {
            set_pos(hwnd, reservation);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: PixelRect = PixelRect {
        left: 1920,
        top: 0,
        right: 3840,
        bottom: 1080,
    };

    #[test]
    fn the_strip_runs_along_the_edge() {
        assert_eq!(
            strip(MONITOR, Edge::Bottom, 60),
            PixelRect {
                top: 1020,
                ..MONITOR
            }
        );
        assert_eq!(
            strip(MONITOR, Edge::Top, 40),
            PixelRect {
                bottom: 40,
                ..MONITOR
            }
        );
    }
}
