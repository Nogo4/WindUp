//! Native popup menus, shown at the pointer.

use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

use super::window;

/// Shows a menu of `labels` at the pointer and waits for a choice: the index of the chosen
/// label, `None` when the menu was dismissed.
///
/// The menu runs its own message loop until it closes: messages posted to the thread itself
/// meanwhile (no window) are dropped by that loop, so the caller must check for work it may
/// have missed.
pub fn show(labels: &[String]) -> Option<usize> {
    let owner = owner()?;
    let previous = window::foreground_id();
    let chosen = unsafe {
        let menu = CreatePopupMenu().ok()?;
        for (i, label) in labels.iter().enumerate() {
            let _ = AppendMenuW(menu, MF_STRING, i + 1, &HSTRING::from(label.as_str()));
        }
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        // Without the foreground, the menu would not close when clicking elsewhere. Allowed:
        // the user just clicked one of our layers.
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY).0,
            cursor.x,
            cursor.y,
            owner,
            None,
        );
        // Documented workaround: lets the menu close properly the next time.
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        chosen.0 as usize
    };
    // The owner took the foreground: hand it back to the window that had it.
    if let Some(previous) = previous {
        window::focus(previous);
    }
    chosen.checked_sub(1)
}

extern "system" fn default_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// A hidden window owning the menus: a menu needs a window that can take the foreground,
/// which our layers never do.
fn owner() -> Option<HWND> {
    static OWNER: OnceLock<isize> = OnceLock::new();
    let hwnd = *OWNER.get_or_init(|| unsafe {
        let Ok(instance) = GetModuleHandleW(None) else {
            return 0;
        };
        let class = WNDCLASSW {
            lpfnWndProc: Some(default_proc),
            hInstance: instance.into(),
            lpszClassName: w!("WindUpMenuOwner"),
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("WindUpMenuOwner"),
            w!("WindUp"),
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
        .map_or(0, |hwnd| hwnd.0 as isize)
    });
    (hwnd != 0).then_some(HWND(hwnd as *mut _))
}
