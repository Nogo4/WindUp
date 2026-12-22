//! Maximizes the windows applications open (`[windows] open = "maximized"`), each once: after
//! that its size is the user's.

use std::collections::HashSet;

use super::{recovery, window};
use crate::model::{Event, WindowId, WindowInfo};

pub struct MaximizeOnOpen {
    opened: Opened,
}

impl MaximizeOnOpen {
    /// Leaves the windows already open alone. To be called before the workspaces start: they
    /// show again, a moment later, the windows a crashed WindUp left hidden, which are not new
    /// either.
    pub fn start() -> Self {
        // Visible ones only: an application waiting in the notification area, or one of the
        // frames Windows prepares for Store apps, has yet to open its window. The titleless
        // visible ones are such frames too, cloaked.
        let open = window::top_level_windows()
            .into_iter()
            .filter(|&hwnd| window::is_visible(hwnd) && !window::title(hwnd).is_empty())
            .map(window::id);
        Self {
            opened: Opened(open.chain(recovery::left_hidden()).collect()),
        }
    }

    pub fn on_event(&mut self, event: &Event) {
        match event {
            // Which of them comes last, when the window is ready, depends on the application:
            // Chromium shows, names and focuses its windows while they are still cloaked.
            Event::WindowShown(WindowInfo { id, .. })
            | Event::WindowFocused(WindowInfo { id, .. })
            | Event::WindowTitleChanged(id, _)
            | Event::WindowUncloaked(id) => self.check(*id),
            // Handles are reused: the next window with this one is new.
            Event::WindowDestroyed(id) => self.opened.forget(*id),
            _ => {}
        }
    }

    fn check(&mut self, id: WindowId) {
        // One started minimized is left so, for good: it was asked for.
        if self.opened.is_new(id, || window::is_task_window_id(id))
            && window::can_maximize(id)
            && !window::is_minimized(id)
        {
            log::debug!("maximizing {id:?}, just opened");
            window::maximize(id);
        }
    }
}

/// The windows that have been on screen, until they are destroyed: hidden and shown again, by
/// their application or by a workspace switch, they are not new.
struct Opened(HashSet<WindowId>);

impl Opened {
    /// Whether the window is on screen (`ready`) for the first time.
    fn is_new(&mut self, id: WindowId, ready: impl FnOnce() -> bool) -> bool {
        !self.0.contains(&id) && ready() && self.0.insert(id)
    }

    fn forget(&mut self, id: WindowId) {
        self.0.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: WindowId = WindowId(1);
    const NEW: WindowId = WindowId(2);

    fn opened() -> Opened {
        Opened(HashSet::from([OLD]))
    }

    #[test]
    fn a_window_is_new_once() {
        let mut opened = opened();
        assert!(opened.is_new(NEW, || true));
        assert!(!opened.is_new(NEW, || true));
    }

    #[test]
    fn windows_already_open_are_not_new() {
        assert!(!opened().is_new(OLD, || true));
    }

    #[test]
    fn a_window_not_ready_is_new_later() {
        let mut opened = opened();
        assert!(!opened.is_new(NEW, || false));
        assert!(opened.is_new(NEW, || true));
    }

    #[test]
    fn a_reused_handle_is_a_new_window() {
        let mut opened = opened();
        opened.forget(OLD);
        assert!(opened.is_new(OLD, || true));
    }
}
