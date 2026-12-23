//! The windows a task list shows, with their application's icon, and the pinned applications.
//!
//! Nothing tells us when a window enters or leaves the Alt+Tab list (a window is shown, then
//! its owner or style changes, a Store app gets cloaked...), so the list is read again twice a
//! second and sent only when it changed. It runs on a thread of its own: reading an icon the
//! first time takes a few milliseconds.
//!
//! The pins are WindUp's own, kept in a file next to the config. The first time, that file is
//! filled from the Windows taskbar's pins; the Windows taskbar itself is never changed.

mod pins;
mod shell;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

use super::icon::Encoder;
use super::queue;
use crate::model::{AppId, Event, ImageId, ImageStore, Pin, Task, WindowId};
use crate::platform::{display, process, window};
use pins::Entry;

const PERIOD: Duration = Duration::from_millis(500);

/// A change to the pins, asked for from the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Pin(AppId),
    Unpin(AppId),
    Move { from: usize, to: usize },
}

pub struct Tasks {
    commands: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
}

impl Tasks {
    /// `pins` is the file WindUp keeps its pins in.
    pub fn start(images: ImageStore, pins: PathBuf) -> anyhow::Result<Self> {
        let (commands, received) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("tasks".into())
            .spawn(move || {
                if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
                    log::error!("tasks: CoInitializeEx failed");
                    return;
                }
                match Encoder::new() {
                    Ok(encoder) => Worker::new(&encoder, &images, pins).run(&received),
                    Err(e) => log::error!("tasks: {e}"),
                }
                unsafe { CoUninitialize() };
            })?;
        Ok(Self {
            commands: Some(commands),
            thread: Some(thread),
        })
    }

    pub fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }
}

impl Drop for Tasks {
    fn drop(&mut self) {
        // Closing the channel wakes the thread up and stops it.
        self.commands.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Worker<'a> {
    encoder: &'a Encoder,
    images: &'a ImageStore,
    path: PathBuf,
    pins: Vec<Entry>,
    /// One icon per application, however many windows and pins it has, keyed by what it was
    /// read from.
    icons: HashMap<String, Option<ImageId>>,
    /// The same for names.
    names: HashMap<String, Option<String>>,
    /// The windows in the order they were first seen.
    order: Vec<WindowId>,
    sent: Option<Vec<Task>>,
}

impl<'a> Worker<'a> {
    fn new(encoder: &'a Encoder, images: &'a ImageStore, path: PathBuf) -> Self {
        let pins = load(&path);
        Self {
            encoder,
            images,
            path,
            pins,
            icons: HashMap::new(),
            names: HashMap::new(),
            order: Vec::new(),
            sent: None,
        }
    }

    fn run(mut self, commands: &Receiver<Command>) {
        self.send_pins();
        loop {
            self.send_tasks();
            match commands.recv_timeout(PERIOD) {
                Ok(command) => {
                    if self.apply(command) {
                        save(&self.path, &self.pins);
                        self.send_pins();
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        for icon in self.icons.into_values().flatten() {
            self.images.release(icon);
        }
    }

    /// Whether the pins changed.
    fn apply(&mut self, command: Command) -> bool {
        match command {
            Command::Pin(app) => {
                if self.pins.iter().any(|pin| pin.app().same_app(&app)) {
                    return false;
                }
                let Some(launch) = app.launch_target() else {
                    return false;
                };
                let name = shell::name(&launch).unwrap_or_else(|| launch.clone());
                self.pins.push(Entry {
                    name,
                    launch,
                    aumid: app.aumid,
                    exe: app.exe,
                });
                true
            }
            Command::Unpin(app) => {
                let before = self.pins.len();
                self.pins.retain(|pin| !pin.app().same_app(&app));
                self.pins.len() != before
            }
            Command::Move { from, to } => {
                if from == to || from >= self.pins.len() {
                    return false;
                }
                pins::move_item(&mut self.pins, from, to);
                true
            }
        }
    }

    fn send_pins(&mut self) {
        let pins: Vec<Pin> = self
            .pins
            .clone()
            .into_iter()
            .map(|entry| Pin {
                icon: self.icon(&entry.launch),
                app: entry.app(),
                name: entry.name,
                launch: entry.launch,
            })
            .collect();
        queue::push([Event::Pins(pins)]);
    }

    fn send_tasks(&mut self) {
        let open: Vec<(WindowId, String, ())> = window::top_level_windows()
            .into_iter()
            .filter(|&hwnd| window::is_task_window(hwnd))
            .map(|hwnd| (window::id(hwnd), window::title(hwnd), ()))
            .collect();
        let tasks: Vec<Task> = arrange(&mut self.order, &open)
            .into_iter()
            .map(|(id, title, ())| {
                let app = AppId::of_window(
                    window::aumid(id),
                    process::exe_path(window::process_id_of(id)),
                );
                // A pinned application has the pin's name and icon, so both look the same.
                let pin = self.pins.iter().find(|pin| app.belongs_to(&pin.app()));
                let (target, name) = match pin {
                    Some(pin) => (Some(pin.launch.clone()), Some(pin.name.clone())),
                    None => (app.launch_target(), None),
                };
                let icon = target.as_deref().and_then(|target| self.icon(target));
                let app_name = name
                    .or_else(|| target.as_deref().and_then(|target| self.name(target)))
                    .unwrap_or_else(|| title.clone());
                Task {
                    window: id,
                    title,
                    app,
                    app_name,
                    icon,
                    monitor: display::monitor_name_of(window::hwnd(id)),
                }
            })
            .collect();
        if self.sent.as_ref() != Some(&tasks) {
            queue::push([Event::Tasks(tasks.clone())]);
            self.sent = Some(tasks);
        }
    }

    fn icon(&mut self, target: &str) -> Option<ImageId> {
        let (encoder, images) = (self.encoder, self.images);
        *self
            .icons
            .entry(target.to_ascii_lowercase())
            .or_insert_with(|| shell::icon(encoder, images, target))
    }

    /// The shell's name for a program: its description ("Google Chrome"), not its file name.
    fn name(&mut self, target: &str) -> Option<String> {
        self.names
            .entry(target.to_ascii_lowercase())
            .or_insert_with(|| shell::name(target).map(|name| strip_exe(&name)))
            .clone()
    }
}

/// The shell shows `chrome.exe` for programs without a description, when extensions are shown.
fn strip_exe(name: &str) -> String {
    match name.len().checked_sub(4) {
        Some(end) if name[end..].eq_ignore_ascii_case(".exe") => name[..end].to_owned(),
        _ => name.to_owned(),
    }
}

/// The pinned applications with their icons, for a picture of the bar. Read only: the file is not
/// created. The thread must have joined COM.
pub fn pinned(path: &Path, images: &ImageStore) -> Vec<Pin> {
    let entries = match std::fs::read_to_string(path) {
        Ok(text) => pins::parse(&text).unwrap_or_default(),
        Err(_) => shell::windows_pins(),
    };
    let encoder = Encoder::new()
        .inspect_err(|e| log::warn!("icons: {e}"))
        .ok();
    entries
        .into_iter()
        .map(|entry| Pin {
            icon: encoder
                .as_ref()
                .and_then(|encoder| shell::icon(encoder, images, &entry.launch)),
            app: entry.app(),
            name: entry.name,
            launch: entry.launch,
        })
        .collect()
}

/// WindUp's pins. The first time, the Windows taskbar's, written to the file so that they are
/// WindUp's own from then on.
fn load(path: &PathBuf) -> Vec<Entry> {
    match std::fs::read_to_string(path) {
        Ok(text) => match pins::parse(&text) {
            Ok(entries) => entries,
            // Kept as it is, so a typo made by hand does not lose the list on the next save.
            Err(e) => {
                log::error!("{}: {e}", path.display());
                Vec::new()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let entries = shell::windows_pins();
            log::info!(
                "tasks: {} pins taken from the Windows taskbar into {}",
                entries.len(),
                path.display()
            );
            save(path, &entries);
            entries
        }
        Err(e) => {
            log::error!("{}: {e}", path.display());
            Vec::new()
        }
    }
}

fn save(path: &PathBuf, entries: &[Entry]) {
    if let Err(e) = std::fs::write(path, pins::write(entries)) {
        log::error!("{}: {e}", path.display());
    }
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

    /// Lists the open windows and the pin each one belongs to: run by hand with
    /// `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn prints_windows_and_their_pins() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
        let pins = shell::windows_pins();
        for hwnd in window::top_level_windows() {
            if !window::is_task_window(hwnd) {
                continue;
            }
            let id = window::id(hwnd);
            let app = AppId::of_window(
                window::aumid(id),
                process::exe_path(window::process_id_of(id)),
            );
            let pin = pins.iter().find(|pin| app.belongs_to(&pin.app()));
            println!(
                "{:?}
    {app:?}
    pin: {:?}",
                window::title(hwnd),
                pin.map(|p| &p.name)
            );
        }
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
