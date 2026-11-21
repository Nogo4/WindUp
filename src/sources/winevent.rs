//! Top-level window events, through `SetWinEventHook`. Observation only: nothing is changed.
//!
//! Out-of-context hooks are called on the thread that installed them, from inside
//! `GetMessageW`, so the callback hands its events to `queue`. The same events are reported for
//! every accessible object (buttons, carets, the cursor...): only top-level windows are kept.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::queue;
use crate::model::{Event, PixelRect, WindowId};
use crate::platform::window;

/// One hook per range: a single hook from the first to the last would also receive every
/// event in between (value changes, selections...), thousands per second for nothing.
const RANGES: [(u32, u32); 7] = [
    (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
    (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
    (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
    (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE),
    (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
    (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
    (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
];

thread_local! {
    static TRACKER: RefCell<Tracker> = RefCell::default();
}

pub struct WindowEvents(Vec<HWINEVENTHOOK>);

impl WindowEvents {
    pub fn start() -> Self {
        let mut visible = Vec::new();
        TRACKER.with_borrow_mut(|tracker| {
            for hwnd in window::top_level_windows() {
                let shown = window::is_visible(hwnd);
                tracker.created(window::id(hwnd));
                if shown && let Some(bounds) = window::bounds(hwnd) {
                    tracker.moved(window::id(hwnd), bounds);
                }
                if shown {
                    visible.push(window::info(hwnd));
                }
            }
        });
        let mut initial = vec![Event::Windows(visible)];
        initial.extend(window::foreground().map(|hwnd| Event::WindowFocused(window::info(hwnd))));
        queue::push(initial);

        let hooks = RANGES
            .iter()
            .filter_map(|&(min, max)| {
                // SKIPOWNPROCESS: our own layers are not windows to report.
                let hook = unsafe {
                    SetWinEventHook(
                        min,
                        max,
                        None,
                        Some(callback),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    )
                };
                if hook.is_invalid() {
                    log::error!("SetWinEventHook({min:#x}..{max:#x}) failed");
                    return None;
                }
                Some(hook)
            })
            .collect();
        Self(hooks)
    }
}

impl Drop for WindowEvents {
    fn drop(&mut self) {
        for &hook in &self.0 {
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        TRACKER.take();
    }
}

unsafe extern "system" fn callback(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if hwnd.is_invalid() || object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 {
        return;
    }
    let id = window::id(hwnd);
    // A destroyed window can no longer be asked whether it was top-level: rely on the tracker.
    if event == EVENT_OBJECT_DESTROY {
        if TRACKER.with_borrow_mut(|tracker| tracker.destroyed(id)) {
            queue::push([Event::WindowDestroyed(id)]);
        }
        return;
    }
    if !window::is_top_level(hwnd) {
        return;
    }
    let translated = match event {
        EVENT_OBJECT_CREATE => {
            TRACKER.with_borrow_mut(|tracker| tracker.created(id));
            Some(Event::WindowCreated(id))
        }
        EVENT_OBJECT_SHOW => Some(Event::WindowShown(window::info(hwnd))),
        EVENT_OBJECT_HIDE => Some(Event::WindowHidden(id)),
        EVENT_SYSTEM_FOREGROUND => Some(Event::WindowFocused(window::info(hwnd))),
        EVENT_SYSTEM_MINIMIZESTART => Some(Event::WindowMinimized(id)),
        EVENT_SYSTEM_MINIMIZEEND => Some(Event::WindowRestored(id)),
        EVENT_SYSTEM_MOVESIZESTART => Some(Event::WindowMoveStarted(id)),
        EVENT_SYSTEM_MOVESIZEEND => Some(Event::WindowMoveEnded(id)),
        // Also sent for z-order and other changes that move nothing, and for hidden windows.
        EVENT_OBJECT_LOCATIONCHANGE if window::is_visible(hwnd) => window::bounds(hwnd)
            .filter(|&bounds| TRACKER.with_borrow_mut(|tracker| tracker.moved(id, bounds)))
            .map(|bounds| Event::WindowMoved(id, bounds)),
        EVENT_OBJECT_NAMECHANGE => Some(Event::WindowTitleChanged(id, window::title(hwnd))),
        EVENT_OBJECT_CLOAKED => Some(Event::WindowCloaked(id)),
        EVENT_OBJECT_UNCLOAKED => Some(Event::WindowUncloaked(id)),
        _ => None,
    };
    queue::push(translated);
}

/// The top-level windows we know of, with their last reported bounds.
#[derive(Default)]
struct Tracker(HashMap<WindowId, Option<PixelRect>>);

impl Tracker {
    fn created(&mut self, id: WindowId) {
        self.0.entry(id).or_insert(None);
    }

    /// Whether the window was one of ours to report.
    fn destroyed(&mut self, id: WindowId) -> bool {
        self.0.remove(&id).is_some()
    }

    /// Whether the bounds differ from the last reported ones.
    fn moved(&mut self, id: WindowId, bounds: PixelRect) -> bool {
        self.0.insert(id, Some(bounds)) != Some(Some(bounds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECT: PixelRect = PixelRect {
        left: 0,
        top: 0,
        right: 10,
        bottom: 10,
    };

    #[test]
    fn reports_destruction_of_known_windows_only() {
        let mut tracker = Tracker::default();
        tracker.created(WindowId(1));
        assert!(tracker.destroyed(WindowId(1)));
        assert!(!tracker.destroyed(WindowId(1)));
        assert!(!tracker.destroyed(WindowId(2)));
    }

    #[test]
    fn reports_moves_only_when_bounds_change() {
        let mut tracker = Tracker::default();
        assert!(tracker.moved(WindowId(1), RECT));
        assert!(!tracker.moved(WindowId(1), RECT));
        assert!(tracker.moved(WindowId(1), PixelRect { left: 5, ..RECT }));
    }

    #[test]
    fn a_moved_window_is_known() {
        let mut tracker = Tracker::default();
        tracker.moved(WindowId(1), RECT);
        assert!(tracker.destroyed(WindowId(1)));
    }
}
