//! Messages from Explorer: its restart (`TaskbarCreated`) and windows asking for attention
//! (shell hook `HSHELL_FLASH`).
//!
//! Both are registered window messages: their number is only known at run time.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DeregisterShellHookWindow, HSHELL_HIGHBIT, HSHELL_REDRAW, RegisterShellHookWindow,
    RegisterWindowMessageW,
};
use windows::core::w;

use crate::model::{Event, WindowId};

/// The shell sends `HSHELL_REDRAW` with the high bit set when a window flashes.
const HSHELL_FLASH: usize = (HSHELL_REDRAW | HSHELL_HIGHBIT) as usize;

/// Broadcast to every top-level window when Explorer creates the taskbar, so also after it
/// crashed or was restarted.
pub fn taskbar_created_message() -> u32 {
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

/// Receives the shell hook messages, which Explorer posts to the windows it knows about.
pub struct ShellHook {
    hwnd: HWND,
    pub message: u32,
}

impl ShellHook {
    pub fn register(hwnd: HWND) -> Option<Self> {
        let message = unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) };
        if message == 0 || !unsafe { RegisterShellHookWindow(hwnd) }.as_bool() {
            log::error!(
                "RegisterShellHookWindow: {}",
                windows::core::Error::from_thread()
            );
            return None;
        }
        Some(Self { hwnd, message })
    }
}

impl Drop for ShellHook {
    fn drop(&mut self) {
        let _ = unsafe { DeregisterShellHookWindow(self.hwnd) };
    }
}

pub fn translate_hook(wparam: WPARAM, lparam: LPARAM) -> Option<Event> {
    (wparam.0 == HSHELL_FLASH).then_some(Event::WindowFlash(WindowId(lparam.0)))
}
