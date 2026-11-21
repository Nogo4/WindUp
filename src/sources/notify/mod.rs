//! A hidden window receiving the system notifications that Windows only delivers to windows:
//! display, appearance, time, power, device, session and shell changes.
//!
//! It must be a real top-level window: broadcasts (`WM_SETTINGCHANGE`, `WM_DISPLAYCHANGE`,
//! `TaskbarCreated`...) skip message-only windows. Most of these messages are *sent*, not
//! posted, so they never reach the loop: the window procedure hands its events to `queue`.

mod devices;
mod power;
mod session;
mod settings;
mod shell;

use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::Once;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use super::queue;
use crate::model::{Event, Topic};
use power::PowerNotifications;
use session::SessionNotifications;
use settings::Settings;
use shell::ShellHook;

const CLASS: PCWSTR = w!("WindUpNotify");

/// What the window procedure needs between two messages. It runs on the loop thread.
#[derive(Default)]
struct Shared {
    settings: Option<Settings>,
    taskbar_created: u32,
    /// 0 when the shell hook is not registered.
    shell_hook: u32,
}

thread_local! {
    static SHARED: RefCell<Shared> = RefCell::default();
}

pub struct NotifyWindow {
    _power: Option<PowerNotifications>,
    _session: Option<SessionNotifications>,
    _shell: Option<ShellHook>,
    /// Last, so it is destroyed after the registrations above are undone.
    _window: HiddenWindow,
}

impl NotifyWindow {
    pub fn start(topics: &HashSet<Topic>) -> anyhow::Result<Self> {
        let window = HiddenWindow::create()?;
        let hwnd = window.0;
        let shell = if topics.contains(&Topic::Windows) {
            ShellHook::register(hwnd)
        } else {
            None
        };
        SHARED.with_borrow_mut(|shared| {
            shared.taskbar_created = shell::taskbar_created_message();
            shared.shell_hook = shell.as_ref().map_or(0, |hook| hook.message);
        });
        // The current values, so the state is complete before anything changes.
        refresh();
        Ok(Self {
            _power: topics
                .contains(&Topic::Power)
                .then(|| PowerNotifications::register(hwnd)),
            _session: if topics.contains(&Topic::Session) {
                SessionNotifications::register(hwnd)
            } else {
                None
            },
            _shell: shell,
            _window: window,
        })
    }
}

fn refresh() {
    let current = Settings::read();
    let events = SHARED.with_borrow_mut(|shared| {
        let events = settings::changes(shared.settings.as_ref(), &current);
        shared.settings = Some(current);
        events
    });
    queue::push(events);
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
            refresh()
        }
        WM_TIMECHANGE => queue::push([Event::TimeChanged]),
        WM_POWERBROADCAST => {
            queue::push(power::translate(wparam, lparam));
            return LRESULT(1);
        }
        WM_DEVICECHANGE => {
            queue::push(devices::translate(wparam, lparam));
            return LRESULT(1);
        }
        WM_WTSSESSION_CHANGE => queue::push(session::translate(wparam)),
        _ => {
            let (taskbar_created, shell_hook) =
                SHARED.with_borrow(|shared| (shared.taskbar_created, shared.shell_hook));
            if msg != 0 && msg == taskbar_created {
                queue::push([Event::ShellRestarted]);
            } else if msg != 0 && msg == shell_hook {
                queue::push(shell::translate_hook(wparam, lparam));
            }
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Never shown. `WS_EX_TOOLWINDOW` keeps it out of Alt+Tab should anything list hidden windows.
struct HiddenWindow(HWND);

impl HiddenWindow {
    fn create() -> windows::core::Result<Self> {
        static REGISTER: Once = Once::new();
        unsafe {
            let instance = GetModuleHandleW(None)?;
            REGISTER.call_once(|| {
                let class = WNDCLASSW {
                    lpfnWndProc: Some(wndproc),
                    hInstance: instance.into(),
                    lpszClassName: CLASS,
                    ..Default::default()
                };
                if RegisterClassW(&class) == 0 {
                    log::error!("RegisterClassW: {}", windows::core::Error::from_thread());
                }
            });
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("WindUp notifications"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            Ok(Self(hwnd))
        }
    }
}

impl Drop for HiddenWindow {
    fn drop(&mut self) {
        SHARED.take();
        if let Err(e) = unsafe { DestroyWindow(self.0) } {
            log::warn!("DestroyWindow: {e}");
        }
    }
}
