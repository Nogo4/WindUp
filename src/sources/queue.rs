//! Events produced by callbacks that Windows runs from inside `GetMessageW` (window procedures
//! for sent messages, WinEvent hooks). Such calls never return a message to the loop, so they
//! queue their events here and post a wake-up message to the loop thread, which drains the
//! queue when that message comes out of `GetMessageW`.
//!
//! The wake-up is a thread message: it would be lost if a modal loop (message box, window
//! drag) ran on this thread, which WindUp never does.

use std::cell::RefCell;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{MSG, PostThreadMessageW, WM_APP};

use crate::model::{Event, WindowId};

const WM_WAKE: u32 = WM_APP;

thread_local! {
    static PENDING: RefCell<Pending> = RefCell::default();
}

pub fn push(events: impl IntoIterator<Item = Event>) {
    let wake = PENDING.with_borrow_mut(|pending| {
        let was_empty = pending.is_empty();
        events.into_iter().for_each(|event| pending.push(event));
        // One wake-up per batch: the loop drains everything at once.
        was_empty && !pending.is_empty()
    });
    if wake
        && let Err(e) =
            unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_WAKE, WPARAM(0), LPARAM(0)) }
    {
        log::error!("PostThreadMessageW: {e}");
    }
}

/// Whether this message is the wake-up call, meaning `drain` has events.
pub fn is_wake(msg: &MSG) -> bool {
    msg.hwnd.is_invalid() && msg.message == WM_WAKE
}

pub fn drain() -> Vec<Event> {
    PENDING.with_borrow_mut(|pending| std::mem::take(&mut pending.0))
}

#[derive(Default)]
struct Pending(Vec<Event>);

impl Pending {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn push(&mut self, event: Event) {
        // Only the latest position or title matters: dragging a window reports dozens of
        // intermediate bounds between two passes of the loop.
        if let Some(id) = latest_only(&event) {
            self.0.retain(|old| {
                latest_only(old) != Some(id)
                    || std::mem::discriminant(old) != std::mem::discriminant(&event)
            });
            self.0.push(event);
            return;
        }
        // Windows often repeats itself (DBT_DEVNODES_CHANGED comes in bursts): an event equal
        // to the one still waiting adds nothing.
        if self.0.last() != Some(&event) {
            self.0.push(event);
        }
    }
}

/// The window whose earlier event of the same kind this one makes obsolete.
fn latest_only(event: &Event) -> Option<WindowId> {
    match event {
        Event::WindowMoved(id, _) | Event::WindowTitleChanged(id, _) => Some(*id),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PixelRect;

    #[test]
    fn drops_repeats_only_when_consecutive() {
        let mut pending = Pending::default();
        for event in [
            Event::DevicesChanged,
            Event::DevicesChanged,
            Event::SessionLocked,
            Event::DevicesChanged,
        ] {
            pending.push(event);
        }
        assert_eq!(
            pending.0,
            [
                Event::DevicesChanged,
                Event::SessionLocked,
                Event::DevicesChanged
            ]
        );
    }

    #[test]
    fn keeps_only_the_latest_bounds_and_title_per_window() {
        let rect = |left| PixelRect {
            left,
            ..PixelRect::default()
        };
        let mut pending = Pending::default();
        for event in [
            Event::WindowMoved(WindowId(1), rect(1)),
            Event::WindowTitleChanged(WindowId(1), "a".into()),
            Event::WindowMoved(WindowId(2), rect(2)),
            Event::WindowMoved(WindowId(1), rect(3)),
        ] {
            pending.push(event);
        }
        assert_eq!(
            pending.0,
            [
                Event::WindowTitleChanged(WindowId(1), "a".into()),
                Event::WindowMoved(WindowId(2), rect(2)),
                Event::WindowMoved(WindowId(1), rect(3)),
            ]
        );
    }
}
