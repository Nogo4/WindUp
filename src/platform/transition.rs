//! The animation between two workspaces of a monitor.
//!
//! Other applications' windows cannot be moved smoothly (each step makes them repaint), so a
//! WindUp window covers the monitor for the duration and shows DWM thumbnails of them: the
//! same live previews as Alt+Tab, composed by DWM at the screen's rate. The desktop (wallpaper,
//! icons) is a thumbnail too and stays still, the outgoing windows slide out, the incoming ones
//! slide in. Meanwhile the real windows are switched underneath, so removing the cover reveals
//! exactly what the last frame showed.
//!
//! The cover is topmost, just under WindUp's own layers: the bar stays in sight above it. It
//! runs on its own thread, so the bar goes on drawing meanwhile.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, mpsc};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::DirectComposition::DCompositionWaitForCompositorClock;
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
    DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmFlush, DwmRegisterThumbnail,
    DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::window;
use crate::model::{PixelRect, WindowId};
use crate::render::Easing;

/// TEMPORARY diagnostic (windows vanishing during the slide, 2026-12-11): every transition is
/// written to `%LOCALAPPDATA%\windup\transition.log`, so it can be read after the user tries,
/// without asking them to copy logs. Remove once the slide is right.
macro_rules! diag {
    ($($arg:tt)*) => {
        diag_line(format!($($arg)*))
    };
}

fn diag_line(line: String) {
    use std::io::Write;
    log::debug!("{line}");
    let Some(base) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let path = std::path::PathBuf::from(base)
        .join("windup")
        .join("transition.log");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() % 1_000_000);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{stamp:>6} {line}");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Horizontal,
    Vertical,
    Fade,
}

struct Thumb {
    window: WindowId,
    handle: isize,
    /// Slides with its workspace; false for the windows that stay (the regular workspace under
    /// a special one, windows of no workspace), shown in place.
    moves: bool,
    /// Where the window is, relative to the monitor's top-left corner.
    rect: RECT,
}

pub struct Transition {
    cover: HWND,
    monitor: PixelRect,
    size: (i32, i32),
    desktop: Option<isize>,
    outgoing: Vec<Thumb>,
    incoming: Vec<Thumb>,
}

/// What a slide needs, sent to its thread.
pub struct Plan {
    /// Comes back in `Event::SlideDone` when the slide is over.
    pub id: u64,
    pub monitor: PixelRect,
    pub outgoing: Vec<WindowId>,
    pub incoming: Vec<WindowId>,
    /// Incoming windows WindUp makes topmost once the slide is over: the cover stays until they
    /// are, or the regular windows would show over them for a moment.
    pub raise: Vec<WindowId>,
    pub motion: Motion,
    /// 1 when going to a higher workspace: the old one leaves to the left (or the top).
    pub direction: f32,
    pub duration: Duration,
    pub easing: Easing,
}

/// A slide playing on its own thread.
pub struct Slide {
    cancel: Arc<AtomicBool>,
}

impl Slide {
    /// Starts the slide and returns once the cover hides the monitor: the caller then shows the
    /// incoming windows under it, and hides the outgoing ones when `Event::SlideDone` comes.
    /// `None` if the cover could not be put up: the caller switches without animation.
    ///
    /// The slide has its own thread so that the loop thread stays free: WindUp's bar goes on
    /// drawing (and animating its buttons) during the slide instead of freezing, then jumping.
    pub fn start(plan: Plan) -> Option<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let (covered, wait) = mpsc::channel();
        let thread_cancel = cancel.clone();
        let spawned = std::thread::Builder::new()
            .name("workspace slide".into())
            .spawn(move || {
                let Some(mut transition) = Transition::begin(plan.monitor, &plan.outgoing) else {
                    let _ = covered.send(false);
                    return;
                };
                let _ = covered.send(true);
                if thread_cancel.load(Ordering::Relaxed) {
                    return;
                }
                transition.add_incoming(plan.monitor, &plan.incoming);
                transition.play(
                    plan.motion,
                    plan.direction,
                    plan.duration,
                    plan.easing,
                    &thread_cancel,
                );
                crate::sources::post([crate::model::Event::SlideDone(plan.id)]);
                transition.finish(&plan.raise);
            });
        if let Err(e) = spawned {
            log::warn!("transition: {e}");
            return None;
        }
        match wait.recv_timeout(Duration::from_millis(250)) {
            Ok(true) => Some(Self { cancel }),
            _ => {
                // Too late now: the switch happens at once, and the cover goes away by itself.
                cancel.store(true, Ordering::Relaxed);
                None
            }
        }
    }

    /// Ends the slide early: it posts `SlideDone` at once.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Transition {
    /// Covers the monitor with what it shows now: the desktop, `outgoing` and the windows that
    /// stay, in place.
    fn begin(monitor: PixelRect, outgoing: &[WindowId]) -> Option<Self> {
        let started = Instant::now();
        // Dialogs and palettes are hidden along with their owner: they slide with it.
        let outgoing = &with_owned(outgoing);
        diag!("transition: begin on {monitor:?}");
        let size = (monitor.right - monitor.left, monitor.bottom - monitor.top);
        let cover = create_cover(monitor)
            .inspect_err(|e| log::warn!("transition: {e}"))
            .ok()?;
        let mut transition = Self {
            cover,
            monitor,
            size,
            desktop: desktop_thumbnail(cover, monitor),
            outgoing: Vec::new(),
            incoming: Vec::new(),
        };
        let created = started.elapsed();
        // Without them, the cover would hide every other window of the monitor for the slide:
        // the regular workspace under a special one, windows of no workspace.
        let still = staying(monitor, outgoing);
        let mut shown = outgoing.clone();
        shown.extend(&still);
        transition.outgoing = transition.thumbnails(monitor, &shown, outgoing);
        transition.report("outgoing", outgoing, &transition.outgoing);
        diag!(
            "transition: staying: {:?}",
            still.iter().map(|w| describe(*w)).collect::<Vec<_>>()
        );
        for thumb in &transition.outgoing {
            update(thumb.handle, thumb.rect, 255);
        }
        let registered = started.elapsed();
        // Over every window, even the foreground one: Windows does not let a process that is not
        // in the foreground put an ordinary window above it (the log showed the active window
        // staying over the cover, then vanishing). Under WindUp's own layers, so the bar stays
        // in sight. Without taking the focus.
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let after = lowest_own_layer().unwrap_or(HWND_TOPMOST);
        let shown = unsafe {
            SetWindowPos(
                cover,
                Some(after),
                monitor.left,
                monitor.top,
                size.0,
                size.1,
                flags,
            )
        };
        if let Err(e) = shown {
            log::warn!("transition: {e}");
            return None;
        }
        pump(cover);
        // The cover must be on screen before anything changes under it: `SetWindowPos` only
        // asks, DWM shows it at its next composition. Without this, the incoming windows could
        // flash for a frame before the cover hides them.
        flush();
        diag!(
            "transition: cover created {created:?}, thumbnails {registered:?}, on screen {:?}",
            started.elapsed()
        );
        diag!(
            "transition: above the cover at the start: {:?}",
            above(cover, monitor)
        );
        Some(transition)
    }

    /// The windows coming in, already asked to show under the cover. Waits for them to be shown
    /// and painted: a window that was hidden has no content until its application repaints it,
    /// and its thumbnail would slide in empty, then pop.
    fn add_incoming(&mut self, monitor: PixelRect, incoming: &[WindowId]) {
        let started = Instant::now();
        // `ShowWindowAsync`: each application shows its window when its own thread gets to it.
        wait_until(Duration::from_millis(150), self.cover, || {
            incoming
                .iter()
                .all(|&id| window::is_visible(window::hwnd(id)))
        });
        let incoming = &with_owned(incoming);
        self.incoming = self.thumbnails(monitor, incoming, incoming);
        self.restack_topmost();
        // A couple of compositions for the applications to paint.
        for _ in 0..2 {
            flush();
            pump(self.cover);
        }
        self.report("incoming", incoming, &self.incoming);
        diag!("transition: incoming ready in {:?}", started.elapsed());
    }

    /// Registered last, the incoming thumbnails are drawn over everything, but the topmost
    /// windows that stay (an open special workspace, a picture-in-picture) are over them on
    /// screen: registered again, they come back on top.
    fn restack_topmost(&mut self) {
        for thumb in self.outgoing.iter_mut() {
            if thumb.moves || !window::is_topmost(thumb.window) {
                continue;
            }
            let again = unsafe { DwmRegisterThumbnail(self.cover, window::hwnd(thumb.window)) };
            if let Ok(handle) = again {
                let _ = unsafe { DwmUnregisterThumbnail(thumb.handle) };
                thumb.handle = handle;
                update(handle, thumb.rect, 255);
            }
        }
    }

    /// Plays the animation to its end. `direction` is 1 when going to a higher workspace: the
    /// old one leaves to the left (or the top), as in Hyprland.
    fn play(
        &self,
        motion: Motion,
        direction: f32,
        duration: Duration,
        easing: Easing,
        cancel: &AtomicBool,
    ) {
        // The clock starts on a frame boundary: started between two frames, the first frame
        // shown would already be some way in, a visible jump with an ease-out curve.
        wait_for_frame();
        let start = Instant::now();
        let (mut frames, mut last, mut longest) = (0, start, Duration::ZERO);
        loop {
            let u = (start.elapsed().as_secs_f32() / duration.as_secs_f32().max(0.001)).min(1.0);
            self.frame(motion, direction, progress(easing, u));
            pump(self.cover);
            frames += 1;
            // Another switch came: it jumps to the end, the next slide starts from there.
            if u >= 1.0 || cancel.load(Ordering::Relaxed) {
                break;
            }
            wait_for_frame();
            longest = longest.max(last.elapsed());
            last = Instant::now();
        }
        diag!(
            "transition: {frames} frames in {:?}, longest {longest:?}",
            start.elapsed()
        );
    }

    /// Removes the cover once the outgoing windows are really hidden and the windows to raise
    /// are topmost: `ShowWindowAsync` returns at once, and a slow application would show its
    /// window again for a moment once the cover is gone.
    fn finish(self, raise: &[WindowId]) {
        let started = Instant::now();
        diag!(
            "transition: above the cover at the end: {:?}",
            above(self.cover, self.monitor)
        );
        let leaving = || self.outgoing.iter().filter(|t| t.moves).map(|t| t.window);
        let settled = || {
            leaving().all(|w| !window::is_visible(window::hwnd(w)))
                && raise.iter().all(|&w| window::is_topmost(w))
        };
        if !wait_until(Duration::from_millis(500), self.cover, settled) {
            let late: Vec<String> = leaving()
                .filter(|w| window::is_visible(window::hwnd(*w)))
                .chain(raise.iter().copied().filter(|w| !window::is_topmost(*w)))
                .map(describe)
                .collect();
            diag!("transition: not settled when the cover goes: {late:?}");
        }
        // The composition that drops them, before the one that drops the cover.
        flush();
        diag!("transition: outgoing hidden in {:?}", started.elapsed());
    }

    fn frame(&self, motion: Motion, direction: f32, p: f32) {
        let span = match motion {
            Motion::Vertical => self.size.1,
            _ => self.size.0,
        } as f32;
        let shift = |rect: RECT, by: f32| -> RECT {
            let by = by.round() as i32;
            match motion {
                Motion::Horizontal => RECT {
                    left: rect.left + by,
                    right: rect.right + by,
                    ..rect
                },
                Motion::Vertical => RECT {
                    top: rect.top + by,
                    bottom: rect.bottom + by,
                    ..rect
                },
                Motion::Fade => rect,
            }
        };
        let (out_alpha, in_alpha) = match motion {
            Motion::Fade => (((1.0 - p) * 255.0) as u8, (p * 255.0) as u8),
            _ => (255, 255),
        };
        // The windows that stay were placed once, at the start.
        for thumb in self.outgoing.iter().filter(|t| t.moves) {
            update(
                thumb.handle,
                shift(thumb.rect, -direction * span * p),
                out_alpha,
            );
        }
        for thumb in &self.incoming {
            update(
                thumb.handle,
                shift(thumb.rect, direction * span * (1.0 - p)),
                in_alpha,
            );
        }
    }

    /// Thumbnails of the windows in their z-order, the bottom one first: DWM draws the
    /// thumbnails registered later over the earlier ones. Those in `moving` slide.
    fn thumbnails(
        &self,
        monitor: PixelRect,
        windows: &[WindowId],
        moving: &[WindowId],
    ) -> Vec<Thumb> {
        let mut ordered: Vec<WindowId> = window::top_level_windows()
            .into_iter()
            .map(window::id)
            .filter(|id| windows.contains(id) && !window::is_minimized(*id))
            .collect();
        ordered.reverse();
        ordered
            .into_iter()
            .filter_map(|id| {
                let outer = window::outer_bounds(id)?;
                let handle = unsafe { DwmRegisterThumbnail(self.cover, window::hwnd(id)) }
                    .inspect_err(|e| diag!("thumbnail of {id:?}: {e}"))
                    .ok()?;
                let rect = RECT {
                    left: outer.left - monitor.left,
                    top: outer.top - monitor.top,
                    right: outer.right - monitor.left,
                    bottom: outer.bottom - monitor.top,
                };
                // Hidden until its first position is set.
                update(handle, offscreen(rect), 0);
                Some(Thumb {
                    window: id,
                    handle,
                    moves: moving.contains(&id),
                    rect,
                })
            })
            .collect()
    }

    /// Diagnostic (window popping): which windows that move got no thumbnail.
    fn report(&self, what: &str, asked: &[WindowId], got: &[Thumb]) {
        let missing: Vec<String> = asked
            .iter()
            .filter(|id| !got.iter().any(|t| t.window == **id))
            .map(|id| describe(*id))
            .collect();
        diag!(
            "transition: {what}: {} asked, {} thumbnails, without: {missing:?}",
            asked.len(),
            got.iter().filter(|t| t.moves).count()
        );
    }
}

/// The visible windows of the monitor that do not move: neither the desktop (its own
/// thumbnail), nor cloaked ones (other virtual desktops, suspended apps), nor windows only
/// touching the monitor (a maximized window spills a few invisible pixels onto its
/// neighbour). WindUp's own windows (bar, cover) are never listed.
fn staying(monitor: PixelRect, moving: &[WindowId]) -> Vec<WindowId> {
    let shell = unsafe { GetShellWindow() };
    window::top_level_windows()
        .into_iter()
        .filter(|&w| w != shell && window::is_visible(w) && !window::is_cloaked(w))
        .filter(|&w| !matches!(window::info(w).class.as_str(), "Progman" | "WorkerW"))
        .map(window::id)
        .filter(|id| !moving.contains(id) && !window::is_minimized(*id))
        .filter(|&id| {
            window::bounds(window::hwnd(id)).is_some_and(|b| {
                b.left < monitor.right
                    && b.right > monitor.left
                    && b.top < monitor.bottom
                    && b.bottom > monitor.top
            })
        })
        .collect()
}

impl Drop for Transition {
    fn drop(&mut self) {
        let handles = self
            .desktop
            .into_iter()
            .chain(self.outgoing.iter().map(|t| t.handle))
            .chain(self.incoming.iter().map(|t| t.handle));
        for handle in handles {
            let _ = unsafe { DwmUnregisterThumbnail(handle) };
        }
        let _ = unsafe { DestroyWindow(self.cover) };
    }
}

/// The lowest of WindUp's visible topmost layers (bar, clock...), to slip the cover under.
fn lowest_own_layer() -> Option<HWND> {
    let own = unsafe { windows::Win32::System::Threading::GetCurrentProcessId() };
    let mut lowest = None;
    let mut next = unsafe { GetTopWindow(None) }.ok();
    while let Some(hwnd) = next {
        next = unsafe { GetWindow(hwnd, GW_HWNDNEXT) }.ok();
        let id = window::id(hwnd);
        if !window::is_topmost(id) {
            break;
        }
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process)) };
        if process == own && window::is_visible(hwnd) && window::info(hwnd).class == "WindUpLayer" {
            lowest = Some(hwnd);
        }
    }
    lowest
}

/// The windows and the visible windows they own.
fn with_owned(windows: &[WindowId]) -> Vec<WindowId> {
    let mut all = windows.to_vec();
    for &id in windows {
        for owned in window::owned_windows(id) {
            if !all.contains(&owned) {
                all.push(owned);
            }
        }
    }
    all
}

/// Diagnostic: the visible windows over the cover on its monitor, which it cannot hide.
fn above(cover: HWND, monitor: PixelRect) -> Vec<String> {
    let mut list = Vec::new();
    let mut next = unsafe { GetWindow(cover, GW_HWNDPREV) }.ok();
    while let Some(hwnd) = next {
        next = unsafe { GetWindow(hwnd, GW_HWNDPREV) }.ok();
        let id = window::id(hwnd);
        let on_monitor = window::outer_bounds(id).is_some_and(|b| {
            b.left < monitor.right
                && b.right > monitor.left
                && b.top < monitor.bottom
                && b.bottom > monitor.top
        });
        if window::is_visible(hwnd) && on_monitor {
            list.push(describe(id));
        }
    }
    list
}

/// Diagnostic: a window as the logs show it.
fn describe(id: WindowId) -> String {
    let flags = [
        (window::is_visible(window::hwnd(id)), "visible"),
        (window::is_minimized(id), "minimized"),
        (window::is_topmost(id), "topmost"),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| *name)
    .collect::<Vec<_>>()
    .join(",");
    let info = window::info(window::hwnd(id));
    format!("{:?} {:?} [{}] {}", id, info.title, info.class, flags)
}

/// `p` of an easing at `u`, both in `[0, 1]`.
fn progress(easing: Easing, u: f32) -> f32 {
    let [c0, c1, c2, c3] = easing.cubic();
    c0 + c1 * u + c2 * u * u + c3 * u * u * u
}

fn offscreen(rect: RECT) -> RECT {
    RECT {
        left: -100_000,
        right: -100_000 + rect.right - rect.left,
        ..rect
    }
}

fn update(handle: isize, destination: RECT, opacity: u8) {
    let properties = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_OPACITY
            | DWM_TNP_VISIBLE
            | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: destination,
        opacity,
        fVisible: true.into(),
        fSourceClientAreaOnly: false.into(),
        ..Default::default()
    };
    if let Err(e) = unsafe { DwmUpdateThumbnailProperties(handle, &properties) } {
        diag!("DwmUpdateThumbnailProperties: {e}");
    }
}

/// The wallpaper and the icons, from the shell's desktop window, which spans every monitor.
/// Without it the cover is black.
fn desktop_thumbnail(cover: HWND, monitor: PixelRect) -> Option<isize> {
    let shell = unsafe { GetShellWindow() };
    if shell.is_invalid() {
        return None;
    }
    let desktop = window::outer_bounds(window::id(shell))?;
    let handle = unsafe { DwmRegisterThumbnail(cover, shell) }
        .inspect_err(|e| diag!("desktop thumbnail: {e}"))
        .ok()?;
    let properties = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE,
        rcDestination: RECT {
            left: 0,
            top: 0,
            right: monitor.right - monitor.left,
            bottom: monitor.bottom - monitor.top,
        },
        rcSource: RECT {
            left: monitor.left - desktop.left,
            top: monitor.top - desktop.top,
            right: monitor.right - desktop.left,
            bottom: monitor.bottom - desktop.top,
        },
        fVisible: true.into(),
        ..Default::default()
    };
    let _ = unsafe { DwmUpdateThumbnailProperties(handle, &properties) };
    Some(handle)
}

fn create_cover(monitor: PixelRect) -> windows::core::Result<HWND> {
    static REGISTER: Once = Once::new();
    const CLASS: windows::core::PCWSTR = w!("WindUpTransition");
    unsafe {
        let instance = GetModuleHandleW(None)?;
        REGISTER.call_once(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(cover_proc),
                hInstance: instance.into(),
                lpszClassName: CLASS,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                log::error!("RegisterClassW: {}", windows::core::Error::from_thread());
            }
        });
        // Not shown yet: `begin` places it once the thumbnails are ready.
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            CLASS,
            w!("WindUp transition"),
            WS_POPUP,
            monitor.left,
            monitor.top,
            monitor.right - monitor.left,
            monitor.bottom - monitor.top,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
}

unsafe extern "system" fn cover_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // A click during the animation must not reach (or activate) anything.
    if msg == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize);
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// Handles the cover's own messages (painting). Only those: the loop thread's other messages,
/// like the event queue's wake-up, must wait for the main loop or they would be lost.
fn pump(cover: HWND) {
    let mut msg = MSG::default();
    while unsafe { PeekMessageW(&mut msg, Some(cover), 0, 0, PM_REMOVE) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Until DWM has composed a frame with every change made so far.
fn flush() {
    if unsafe { DwmFlush() }.is_err() {
        wait_for_frame();
    }
}

/// Frame by frame until `done` holds or `limit` is over. Whether it holds.
fn wait_until(limit: Duration, cover: HWND, done: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if done() {
            return true;
        }
        if start.elapsed() >= limit {
            return false;
        }
        wait_for_frame();
        pump(cover);
    }
}

/// Until the screen's next frame: the same clock DWM composes with.
fn wait_for_frame() {
    if unsafe { DCompositionWaitForCompositorClock(None, 50) } == u32::MAX {
        std::thread::sleep(Duration::from_millis(16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_goes_from_zero_to_one() {
        for easing in [Easing::Linear, Easing::EaseOutCubic] {
            assert_eq!(progress(easing, 0.0), 0.0);
            assert!((progress(easing, 1.0) - 1.0).abs() < 1e-6);
        }
    }
}
