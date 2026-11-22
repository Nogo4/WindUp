//! Keyboard and mouse, through low-level hooks. Observation only: every key and click is passed
//! on with `CallNextHookEx`, nothing is ever blocked.
//!
//! Windows calls a low-level hook through the message loop of the thread that installed it, and
//! the whole system's input waits for the answer. On the main thread, a slow redraw would make
//! the keyboard and mouse lag, and past ~1 s Windows would silently remove the hook. So the
//! hooks get a thread of their own that does nothing else, and hand their events to `queue`.

mod keyboard;
mod mouse;

use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;

use anyhow::Context;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_CAPITAL, VK_NUMLOCK, VK_SCROLL,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::queue;
use crate::model::{Key, LockKeys, Point};
use keyboard::Keyboard;

thread_local! {
    /// Lives on the hook thread, the only one calling the keyboard hook.
    static KEYBOARD: RefCell<Option<Keyboard>> = const { RefCell::new(None) };
}

pub struct InputHooks {
    thread: u32,
    handle: Option<JoinHandle<()>>,
}

impl InputHooks {
    pub fn start(keyboard: bool, mouse: bool) -> anyhow::Result<Self> {
        let (started, thread) = mpsc::channel();
        let handle = std::thread::Builder::new()
            .name("input hooks".into())
            .spawn(move || run(keyboard, mouse, started))?;
        let thread = thread
            .recv()
            .context("the input hook thread stopped at startup")?;
        Ok(Self {
            thread,
            handle: Some(handle),
        })
    }
}

impl Drop for InputHooks {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn run(keyboard: bool, mouse: bool, started: mpsc::Sender<u32>) {
    let mut msg = MSG::default();
    // A thread only gets a message queue once it calls a message function: create it now, so
    // the WM_QUIT posted by `drop` cannot be lost.
    let _ = unsafe { PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE) };
    let _ = started.send(unsafe { GetCurrentThreadId() });

    let mut hooks = Vec::new();
    if keyboard {
        let state = Keyboard::new(lock_keys());
        queue::push(state.initial());
        KEYBOARD.set(Some(state));
        hooks.extend(install(WH_KEYBOARD_LL, keyboard_hook));
    }
    if mouse {
        hooks.extend(install(WH_MOUSE_LL, mouse_hook));
    }

    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {}

    for hook in hooks {
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
}

fn install(
    id: WINDOWS_HOOK_ID,
    hook: unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT,
) -> Option<HHOOK> {
    let instance = unsafe { GetModuleHandleW(None) }.ok()?;
    unsafe { SetWindowsHookExW(id, Some(hook), Some(instance.into()), 0) }
        .inspect_err(|e| log::error!("SetWindowsHookExW({}): {e}", id.0))
        .ok()
}

/// Read once at startup; the keyboard state then follows the lock key presses.
fn lock_keys() -> LockKeys {
    // The low bit of GetKeyState is the toggle state.
    let on = |key: VIRTUAL_KEY| (unsafe { GetKeyState(key.0.into()) } & 1) != 0;
    LockKeys {
        caps: on(VK_CAPITAL),
        num: on(VK_NUMLOCK),
        scroll: on(VK_SCROLL),
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // A negative code means "not for you": pass it on untouched.
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lParam points to a KBDLLHOOKSTRUCT valid during the call.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = !info.flags.contains(LLKHF_UP);
        let events = KEYBOARD.with_borrow_mut(|keyboard| {
            keyboard
                .as_mut()
                .map(|keyboard| keyboard.key(Key(info.vkCode as u16), down))
        });
        queue::push(events.into_iter().flatten());
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lParam points to a MSLLHOOKSTRUCT valid during the call.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        // Physical pixels: the process is per-monitor DPI aware.
        let at = Point {
            x: info.pt.x,
            y: info.pt.y,
        };
        queue::push(mouse::translate(wparam.0 as u32, info.mouseData, at));
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
