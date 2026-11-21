use anyhow::bail;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, MSG, SetTimer, WM_TIMER};

use crate::event::Event;

/// A thread timer firing every second.
///
/// Created without a window, so `WM_TIMER` lands in the thread queue with a null `hwnd`
/// and the timer id in `wParam`: the loop sees it before any window procedure would.
pub struct ClockTimer {
    id: usize,
}

impl ClockTimer {
    pub fn start() -> anyhow::Result<Self> {
        let id = unsafe { SetTimer(None, 0, 1000, None) };
        if id == 0 {
            bail!("SetTimer failed: {}", windows::core::Error::from_thread());
        }
        Ok(Self { id })
    }

    pub fn translate(&self, msg: &MSG) -> Option<Event> {
        (msg.message == WM_TIMER && msg.hwnd.is_invalid() && msg.wParam.0 == self.id)
            .then_some(Event::Tick)
    }
}

impl Drop for ClockTimer {
    fn drop(&mut self) {
        unsafe {
            let _ = KillTimer(None, self.id);
        }
    }
}
