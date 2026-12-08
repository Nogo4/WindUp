//! The windows a task list shows, with their program's icon.
//!
//! Nothing tells us when a window enters or leaves the Alt+Tab list (a window is shown, then
//! its owner or style changes, a Store app gets cloaked...), so the list is read again twice a
//! second and sent only when it changed. It runs on a thread of its own: reading an icon the
//! first time takes a few milliseconds.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName};
use windows::core::HSTRING;

use super::icon::Encoder;
use super::queue;
use crate::model::{Event, ImageId, ImageStore, Task, WindowId};
use crate::platform::{process, window};

const PERIOD: Duration = Duration::from_millis(500);

pub struct Tasks {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Tasks {
    pub fn start(images: ImageStore) -> anyhow::Result<Self> {
        let (stop, stopped) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("tasks".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
                    log::error!("tasks: CoInitializeEx failed");
                    return;
                }
                match Encoder::new() {
                    Ok(encoder) => run(&encoder, &images, &stopped),
                    Err(e) => log::error!("tasks: {e}"),
                }
                unsafe { CoUninitialize() };
            })?;
        Ok(Self {
            stop: Some(stop),
            thread: Some(thread),
        })
    }
}

impl Drop for Tasks {
    fn drop(&mut self) {
        // Closing the channel wakes the thread up.
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(encoder: &Encoder, images: &ImageStore, stopped: &mpsc::Receiver<()>) {
    // One icon per program, however many windows it has.
    let mut icons: HashMap<String, Option<ImageId>> = HashMap::new();
    let mut order: Vec<WindowId> = Vec::new();
    let mut sent: Option<Vec<Task>> = None;
    loop {
        let open: Vec<(WindowId, String, u32)> = window::top_level_windows()
            .into_iter()
            .filter(|&hwnd| window::is_task_window(hwnd))
            .map(|hwnd| {
                (
                    window::id(hwnd),
                    window::title(hwnd),
                    window::process_id(hwnd),
                )
            })
            .collect();
        let tasks: Vec<Task> = arrange(&mut order, &open)
            .into_iter()
            .map(|(window, title, pid)| Task {
                window,
                title,
                icon: process::exe_path(pid).and_then(|path| {
                    *icons
                        .entry(path.clone())
                        .or_insert_with(|| icon(encoder, images, &path))
                }),
            })
            .collect();
        if sent.as_ref() != Some(&tasks) {
            queue::push([Event::Tasks(tasks.clone())]);
            sent = Some(tasks);
        }
        match stopped.recv_timeout(PERIOD) {
            Err(RecvTimeoutError::Timeout) => {}
            _ => break,
        }
    }
    for icon in icons.into_values().flatten() {
        images.release(icon);
    }
}

fn icon(encoder: &Encoder, images: &ImageStore, path: &str) -> Option<ImageId> {
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }
        .inspect_err(|e| log::debug!("tasks: {path}: {e}"))
        .ok()?;
    let icon = encoder
        .icon(&item)
        .inspect_err(|e| log::debug!("tasks: icon of {path}: {e}"))
        .ok()?;
    Some(images.add(icon))
}

/// The windows in the order they were first seen: z-order changes at every click, and the
/// buttons must not jump around. `order` is updated to what is open now.
fn arrange<T: Clone>(
    order: &mut Vec<WindowId>,
    open: &[(WindowId, String, T)],
) -> Vec<(WindowId, String, T)> {
    order.retain(|id| open.iter().any(|(window, ..)| window == id));
    for (window, ..) in open {
        if !order.contains(window) {
            order.push(*window);
        }
    }
    order
        .iter()
        .filter_map(|id| open.iter().find(|(window, ..)| window == id).cloned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(ids: &[isize]) -> Vec<(WindowId, String, ())> {
        ids.iter()
            .map(|&id| (WindowId(id), id.to_string(), ()))
            .collect()
    }

    fn ids(list: &[(WindowId, String, ())]) -> Vec<isize> {
        list.iter().map(|(window, ..)| window.0).collect()
    }

    #[test]
    fn keeps_the_order_windows_were_opened_in() {
        let mut order = Vec::new();
        assert_eq!(ids(&arrange(&mut order, &open(&[1, 2, 3]))), [1, 2, 3]);
        // Window 3 was clicked: it comes first in z-order, but keeps its place.
        assert_eq!(ids(&arrange(&mut order, &open(&[3, 1, 2]))), [1, 2, 3]);
        // A closed window leaves a gap that closes, a new one goes last.
        assert_eq!(ids(&arrange(&mut order, &open(&[4, 3, 1]))), [1, 3, 4]);
    }
}
