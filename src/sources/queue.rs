//! Events produced outside the loop's own `translate`: by callbacks that Windows runs from
//! inside `GetMessageW` (window procedures for sent messages, WinEvent hooks), which never
//! return a message to the loop, and by other threads (input hooks). They queue their events
//! here and post a wake-up message to the loop thread, which drains the queue when that
//! message comes out of `GetMessageW`.
//!
//! The wake-up is a thread message: a message loop that is not ours running on the loop thread
//! (`ShellExecuteW` runs one) takes it and drops it. The loop therefore also drains whenever
//! events are waiting, on any message, so the periodic timers recover a lost wake-up.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{MSG, PostThreadMessageW, WM_APP};

use crate::model::Event;

const WM_WAKE: u32 = WM_APP;

static PENDING: Mutex<Pending> = Mutex::new(Pending(Vec::new()));
static LOOP_THREAD: AtomicU32 = AtomicU32::new(0);

/// Must be called on the loop thread, before any source starts.
pub fn init() {
    LOOP_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
}

/// Can be called from any thread.
pub fn push(events: impl IntoIterator<Item = Event>) {
    let wake = {
        let mut pending = pending();
        let was_empty = pending.is_empty();
        events.into_iter().for_each(|event| pending.push(event));
        // One wake-up per batch: the loop drains everything at once.
        was_empty && !pending.is_empty()
    };
    let thread = LOOP_THREAD.load(Ordering::SeqCst);
    if wake && let Err(e) = unsafe { PostThreadMessageW(thread, WM_WAKE, WPARAM(0), LPARAM(0)) } {
        log::error!("PostThreadMessageW: {e}");
    }
}

/// Whether this message is the wake-up call, meaning `drain` has events.
pub fn is_wake(msg: &MSG) -> bool {
    msg.hwnd.is_invalid() && msg.message == WM_WAKE
}

/// Whether events are waiting. The loop also drains on any other message when they are: a
/// wake-up taken by a message loop that is not ours (a shell call, a system dialog) would
/// otherwise leave the queue full forever, as `push` only wakes the loop when it was empty.
pub fn has_pending() -> bool {
    !pending().is_empty()
}

pub fn drain() -> Vec<Event> {
    std::mem::take(&mut pending().0)
}

/// A panic while holding the lock leaves the queue usable: it only ever holds whole events.
fn pending() -> MutexGuard<'static, Pending> {
    PENDING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Default)]
struct Pending(Vec<Event>);

impl Pending {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn push(&mut self, event: Event) {
        // Only the latest value matters: dragging a window or a volume slider, or just moving
        // the mouse, reports dozens of intermediate values between two passes of the loop.
        if latest_only(&event) {
            self.0.retain(|old| !supersedes(&event, old));
            self.0.push(event);
            return;
        }
        // Windows often repeats itself (DBT_DEVNODES_CHANGED comes in bursts): an event equal
        // to the one still waiting adds nothing. A bind pressed twice is two presses, though:
        // holding a nudge must nudge each time.
        if matches!(event, Event::Shortcut(_)) || self.0.last() != Some(&event) {
            self.0.push(event);
        }
    }
}

fn latest_only(event: &Event) -> bool {
    matches!(
        event,
        Event::WindowMoved(..)
            | Event::WindowTitleChanged(..)
            | Event::MouseMoved(_)
            | Event::Volume(_)
            | Event::AudioSession(_)
            | Event::MediaSession(_)
            | Event::Wifi(_)
    )
}

/// Whether `new` makes `old` obsolete.
fn supersedes(new: &Event, old: &Event) -> bool {
    match (new, old) {
        (Event::WindowMoved(a, _), Event::WindowMoved(b, _))
        | (Event::WindowTitleChanged(a, _), Event::WindowTitleChanged(b, _)) => a == b,
        (Event::AudioSession(a), Event::AudioSession(b)) => a.id == b.id,
        (Event::MediaSession(a), Event::MediaSession(b)) => a.id == b.id,
        (Event::MouseMoved(_), Event::MouseMoved(_))
        | (Event::Volume(_), Event::Volume(_))
        | (Event::Wifi(_), Event::Wifi(_)) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{PixelRect, Point, WindowId};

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

    #[test]
    fn keeps_every_press_of_a_bind() {
        let shortcut: crate::model::Shortcut = "Win+Alt+L".parse().unwrap();
        let mut pending = Pending::default();
        pending.push(Event::Shortcut(shortcut));
        pending.push(Event::Shortcut(shortcut));
        assert_eq!(pending.0.len(), 2);
    }

    #[test]
    fn keeps_only_the_latest_mouse_position() {
        let at = |x| Point { x, y: 0 };
        let mut pending = Pending::default();
        for event in [Event::MouseMoved(at(1)), Event::MouseMoved(at(2))] {
            pending.push(event);
        }
        assert_eq!(pending.0, [Event::MouseMoved(at(2))]);
    }
}
