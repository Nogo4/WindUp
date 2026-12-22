//! The Windows taskbar, hidden while WindUp runs and shown again when it stops.
//!
//! Nothing persistent is touched: no Windows setting, only the visibility of Explorer's windows.
//! The Task View button and the notification and clock flyouts are part of the taskbar, so they
//! go with it.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, SW_HIDE, SW_SHOWNA, ShowWindow};
use windows::core::{PCWSTR, w};

use crate::model::Event;

/// The primary taskbar, then the one of each other monitor.
const CLASSES: [(&str, PCWSTR); 2] = [
    ("Shell_TrayWnd", w!("Shell_TrayWnd")),
    ("Shell_SecondaryTrayWnd", w!("Shell_SecondaryTrayWnd")),
];

/// Hides the taskbars on creation, and shows them again when dropped.
///
/// A killed process cannot run `Drop`: the taskbar then stays hidden until Explorer restarts.
pub struct Taskbar;

impl Taskbar {
    pub fn hide() -> Self {
        let taskbar = Self;
        taskbar.hide_all();
        taskbar
    }

    /// Explorer shows its taskbar again by itself on some occasions, and creates a new one when
    /// it restarts. Both are visible as events.
    pub fn on_event(&self, event: &Event) {
        let reappeared = match event {
            Event::ShellRestarted => true,
            Event::WindowShown(window) => is_taskbar_class(&window.class),
            _ => false,
        };
        if reappeared {
            self.hide_all();
        }
    }

    /// Hiding the primary taskbar can make Explorer show the others again, a few milliseconds
    /// later. `on_event` only hears of it once the window events have started: call this again
    /// then.
    pub fn hide_all(&self) {
        set_visible(false);
    }
}

impl Drop for Taskbar {
    fn drop(&mut self) {
        set_visible(true);
    }
}

pub fn is_taskbar_class(class: &str) -> bool {
    CLASSES.iter().any(|(name, _)| *name == class)
}

fn set_visible(visible: bool) {
    let command = if visible { SW_SHOWNA } else { SW_HIDE };
    for hwnd in taskbar_windows() {
        // The return value is the previous visibility, not a success flag.
        let _ = unsafe { ShowWindow(hwnd, command) };
    }
    log::info!("taskbar {}", if visible { "shown" } else { "hidden" });
}

fn taskbar_windows() -> Vec<HWND> {
    let mut found = Vec::new();
    for (_, class) in CLASSES {
        let mut previous = None;
        // The secondary taskbars share one class: walk the top-level windows having it.
        while let Ok(hwnd) = unsafe { FindWindowExW(None, previous, class, PCWSTR::null()) } {
            found.push(hwnd);
            previous = Some(hwnd);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_the_taskbar_classes_only() {
        assert!(is_taskbar_class("Shell_TrayWnd"));
        assert!(is_taskbar_class("Shell_SecondaryTrayWnd"));
        assert!(!is_taskbar_class("Chrome_WidgetWin_1"));
        assert!(!is_taskbar_class(""));
    }
}
