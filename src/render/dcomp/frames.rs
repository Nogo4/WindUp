//! Animation frames paced by the compositor: a layer that asks for a frame gets
//! `InputKind::Frame` right after the next composition, at the monitor's own rate (60, 144 Hz...).
//!
//! A `SetTimer` of 16 ms looks like 60 frames per second but fires on the system clock tick
//! (15.6 ms): after 31 ms in practice, out of step with the screen, which shows as stutter.
//! Waiting for the compositor clock blocks, so it happens on a thread of its own, which posts
//! the frame to each layer that asked; the layers draw it on the loop thread as usual.

use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WAIT_FAILED, WPARAM};
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Posted to a layer for each frame, with the microseconds since the previous one.
pub const WM_FRAME: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;

/// When the compositor clock cannot be waited for (Windows 10): about 60 frames per second.
const FALLBACK: Duration = Duration::from_millis(16);

struct Pacer {
    /// The layers waiting for the next frame, as raw handles (`HWND` is not `Send`).
    wanted: Mutex<Vec<isize>>,
    wake: Condvar,
}

fn pacer() -> &'static Pacer {
    static PACER: OnceLock<&'static Pacer> = OnceLock::new();
    PACER.get_or_init(|| {
        let pacer: &'static Pacer = Box::leak(Box::new(Pacer {
            wanted: Mutex::new(Vec::new()),
            wake: Condvar::new(),
        }));
        // Lives as long as WindUp: it sleeps when nothing moves.
        let spawned = std::thread::Builder::new()
            .name("frames".into())
            .spawn(move || run(pacer));
        if let Err(e) = spawned {
            log::error!("frames: {e}");
        }
        pacer
    })
}

/// The layer gets one `WM_FRAME` after the next composition.
pub fn request(hwnd: HWND) {
    let pacer = pacer();
    let mut wanted = pacer.wanted.lock().unwrap_or_else(|e| e.into_inner());
    if !wanted.contains(&(hwnd.0 as isize)) {
        wanted.push(hwnd.0 as isize);
    }
    pacer.wake.notify_one();
}

fn run(pacer: &Pacer) {
    let mut last = Instant::now();
    loop {
        {
            let mut wanted = pacer.wanted.lock().unwrap_or_else(|e| e.into_inner());
            if wanted.is_empty() {
                while wanted.is_empty() {
                    wanted = pacer.wake.wait(wanted).unwrap_or_else(|e| e.into_inner());
                }
                // Starting again after a pause: the first frame counts from now.
                last = Instant::now();
            }
        }
        // Wakes up when the compositor starts its next frame.
        if unsafe { DCompositionWaitForCompositorClock(None, 100) } == WAIT_FAILED.0 {
            std::thread::sleep(FALLBACK);
        }
        let now = Instant::now();
        let elapsed = now - last;
        last = now;
        let wanted = std::mem::take(&mut *pacer.wanted.lock().unwrap_or_else(|e| e.into_inner()));
        let micros = WPARAM(elapsed.as_micros().min(u32::MAX as u128) as usize);
        for hwnd in wanted {
            let _ =
                unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_FRAME, micros, LPARAM(0)) };
        }
    }
}
