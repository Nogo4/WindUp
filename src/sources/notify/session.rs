//! Session lock and unlock (`WM_WTSSESSION_CHANGE`).

use windows::Win32::Foundation::{HWND, WPARAM};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::UI::WindowsAndMessaging::{WTS_SESSION_LOCK, WTS_SESSION_UNLOCK};

use crate::model::Event;

pub struct SessionNotifications(HWND);

impl SessionNotifications {
    /// Can fail right after boot, while the Terminal Services are still starting: logged, and the
    /// lock events are then missing until WindUp restarts.
    pub fn register(hwnd: HWND) -> Option<Self> {
        match unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) } {
            Ok(()) => Some(Self(hwnd)),
            Err(e) => {
                log::error!("WTSRegisterSessionNotification: {e}");
                None
            }
        }
    }
}

impl Drop for SessionNotifications {
    fn drop(&mut self) {
        let _ = unsafe { WTSUnRegisterSessionNotification(self.0) };
    }
}

pub fn translate(wparam: WPARAM) -> Option<Event> {
    match wparam.0 as u32 {
        WTS_SESSION_LOCK => Some(Event::SessionLocked),
        WTS_SESSION_UNLOCK => Some(Event::SessionUnlocked),
        _ => None,
    }
}
