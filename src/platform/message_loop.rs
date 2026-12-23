use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Console::{
    CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, SetConsoleCtrlHandler,
};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MSG, PostThreadMessageW, TranslateMessage, WM_QUIT,
};
use windows::core::BOOL;

static LOOP_THREAD: AtomicU32 = AtomicU32::new(0);

/// Runs the Win32 message loop on the current thread until Ctrl+C, the console closing or
/// `quitter`.
/// Hooks and `WM_*` notifications are only delivered while this loop pumps.
pub fn run(mut on_message: impl FnMut(&MSG)) -> anyhow::Result<()> {
    LOOP_THREAD.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
    unsafe { SetConsoleCtrlHandler(Some(on_console_ctrl), true)? };

    let mut msg = MSG::default();
    // GetMessageW returns -1 on error, which is "true" for as_bool(): compare to 0 explicitly.
    loop {
        let result = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        match result.0 {
            0 => break,
            -1 => return Err(windows::core::Error::from_thread().into()),
            _ => {}
        }
        on_message(&msg);
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

/// Ends the loop of the current thread when called, from any thread.
pub fn quitter() -> impl FnOnce() + Send + 'static {
    let thread = unsafe { GetCurrentThreadId() };
    move || quit(thread)
}

fn quit(thread: u32) {
    let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
}

/// Windows calls this on a thread of its own: we only ask the loop thread to stop.
extern "system" fn on_console_ctrl(ctrl_type: u32) -> BOOL {
    match ctrl_type {
        CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT => {
            quit(LOOP_THREAD.load(Ordering::SeqCst));
            true.into()
        }
        _ => false.into(),
    }
}
