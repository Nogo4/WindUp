//! A hidden window receiving the system notifications that Windows only delivers to windows:
//! display, appearance, time, power, device, session and shell changes.
//!
//! It must be a real top-level window: broadcasts (`WM_SETTINGCHANGE`, `WM_DISPLAYCHANGE`,
//! `TaskbarCreated`...) skip message-only windows. Most of these messages are *sent*, not
//! posted: Windows calls the window procedure from inside `GetMessageW`, which never returns
//! them to the loop. So the procedure queues events and posts a wake-up message, and the loop
//! drains the queue when that one comes out of `GetMessageW`.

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

use crate::model::{Event, Topic};
use power::PowerNotifications;
use session::SessionNotifications;
use settings::Settings;
use shell::ShellHook;

const CLASS: PCWSTR = w!("WindUpNotify");
const WM_WAKE: u32 = WM_APP;

/// What the window procedure shares with the loop. Both run on the loop thread.
#[derive(Default)]
struct Shared {
    hwnd: HWND,
    pending: Vec<Event>,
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
    window: HiddenWindow,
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
            shared.hwnd = hwnd;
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
            window,
        })
    }

    /// Whether this message is our wake-up call, meaning `drain` has events.
    pub fn owns(&self, msg: &MSG) -> bool {
        msg.hwnd == self.window.0 && msg.message == WM_WAKE
    }

    pub fn drain(&self) -> Vec<Event> {
        SHARED.with_borrow_mut(|shared| std::mem::take(&mut shared.pending))
    }
}

fn push(events: impl IntoIterator<Item = Event>) {
    let wake = SHARED.with_borrow_mut(|shared| {
        let was_empty = shared.pending.is_empty();
        for event in events {
            // Windows often repeats itself (DBT_DEVNODES_CHANGED comes in bursts): an event
            // equal to the one still waiting adds nothing.
            if shared.pending.last() != Some(&event) {
                shared.pending.push(event);
            }
        }
        // One wake-up per batch: the loop drains everything at once.
        (was_empty && !shared.pending.is_empty()).then_some(shared.hwnd)
    });
    if let Some(hwnd) = wake
        && let Err(e) = unsafe { PostMessageW(Some(hwnd), WM_WAKE, WPARAM(0), LPARAM(0)) }
    {
        log::error!("PostMessageW: {e}");
    }
}

fn refresh() {
    let current = Settings::read();
    let events = SHARED.with_borrow_mut(|shared| {
        let events = settings::changes(shared.settings.as_ref(), &current);
        shared.settings = Some(current);
        events
    });
    push(events);
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
            refresh()
        }
        WM_TIMECHANGE => push([Event::TimeChanged]),
        WM_POWERBROADCAST => {
            push(power::translate(wparam, lparam));
            return LRESULT(1);
        }
        WM_DEVICECHANGE => {
            push(devices::translate(wparam, lparam));
            return LRESULT(1);
        }
        WM_WTSSESSION_CHANGE => push(session::translate(wparam)),
        _ => {
            let (taskbar_created, shell_hook) =
                SHARED.with_borrow(|shared| (shared.taskbar_created, shared.shell_hook));
            if msg != 0 && msg == taskbar_created {
                push([Event::ShellRestarted]);
            } else if msg != 0 && msg == shell_hook {
                push(shell::translate_hook(wparam, lparam));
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
