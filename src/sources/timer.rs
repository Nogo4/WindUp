use std::cell::Cell;

use anyhow::bail;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{
    KillTimer, MSG, SetTimer, USER_TIMER_MINIMUM, WM_TIMER,
};

use crate::model::{Event, LocalTime};

/// What the clock of Windows shows.
pub fn now() -> LocalTime {
    read_clock().0
}

/// The time, and the milliseconds past the second.
fn read_clock() -> (LocalTime, u16) {
    let now = unsafe { GetLocalTime() };
    let time = LocalTime {
        hour: now.wHour as u8,
        minute: now.wMinute as u8,
        second: now.wSecond as u8,
        year: now.wYear,
        month: now.wMonth as u8,
        day: now.wDay as u8,
        weekday: now.wDayOfWeek as u8,
    };
    (time, now.wMilliseconds)
}

/// A thread timer firing at the start of every second.
///
/// Created without a window, so `WM_TIMER` lands in the thread queue with a null `hwnd`
/// and the timer id in `wParam`: the loop sees it before any window procedure would.
pub struct ClockTimer {
    id: Cell<usize>,
}

impl ClockTimer {
    pub fn start() -> anyhow::Result<Self> {
        // Fire almost immediately so the clock does not show a placeholder for a whole second.
        let id = unsafe { SetTimer(None, 0, USER_TIMER_MINIMUM, None) };
        if id == 0 {
            bail!("SetTimer failed: {}", windows::core::Error::from_thread());
        }
        Ok(Self { id: Cell::new(id) })
    }

    pub fn translate(&self, msg: &MSG) -> Option<Event> {
        if !(msg.message == WM_TIMER && msg.hwnd.is_invalid() && msg.wParam.0 == self.id.get()) {
            return None;
        }
        let (now, milliseconds) = read_clock();
        self.rearm(milliseconds);
        Some(Event::Tick(now))
    }

    /// A fixed 1000 ms period drifts against the wall clock and the display ends up skipping a
    /// second now and then: aim for the next second boundary each time instead. The extra 10 ms
    /// cover the coarse resolution of the system clock (~15 ms), so we never wake just before it.
    fn rearm(&self, milliseconds: u16) {
        self.set(1010 - u32::from(milliseconds.min(999)));
    }

    /// After the system time jumped, the pending tick aims at a second boundary that no longer
    /// exists: tick right away, which realigns the following ones.
    pub fn resync(&self) {
        self.set(USER_TIMER_MINIMUM);
    }

    fn set(&self, delay: u32) {
        // With no window, SetTimer replaces the timer whose id we pass. Should it ever hand back
        // a new id instead, drop the old timer so we do not end up with two.
        let id = unsafe { SetTimer(None, self.id.get(), delay, None) };
        if id == 0 {
            log::error!("SetTimer failed: {}", windows::core::Error::from_thread());
        } else if id != self.id.get() {
            unsafe {
                let _ = KillTimer(None, self.id.get());
            }
            self.id.set(id);
        }
    }
}

impl Drop for ClockTimer {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(None, self.id.get());
        }
    }
}
