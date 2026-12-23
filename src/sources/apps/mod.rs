//! The installed applications, with their icons, and the changes to that list.
//!
//! Everything runs on a thread of its own: reading the list and drawing every icon takes a
//! while. The shell wants a single-threaded apartment, so the thread waits with
//! `CoWaitForMultipleHandles`, which keeps COM calls to it flowing.

mod list;
mod watch;

use std::sync::Arc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{HANDLE, RPC_S_CALLPENDING};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, CoWaitForMultipleHandles,
};
use windows::Win32::System::Threading::INFINITE;

use crate::model::{App, Event};
use crate::sources::icon::Encoder;
use crate::sources::{ImageStore, queue};
use watch::{Packages, Signal, StartMenu};

/// Installers write their files over a few seconds: the list is read again once that long
/// passed without a change.
const QUIET_MS: u32 = 2000;

pub struct Apps {
    stop: Arc<Signal>,
    thread: Option<JoinHandle<()>>,
}

impl Apps {
    pub fn start(images: ImageStore) -> anyhow::Result<Self> {
        let stop = Arc::new(Signal::new()?);
        let thread = {
            let stop = stop.clone();
            std::thread::Builder::new()
                .name("apps".into())
                .spawn(move || {
                    // A failure here only costs the application list: log it and let WindUp run.
                    if let Err(e) = run(&images, &stop) {
                        log::error!("apps: {e}");
                    }
                })?
        };
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Apps {
    fn drop(&mut self) {
        self.stop.set();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(images: &ImageStore, stop: &Signal) -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    let result = follow(images, stop);
    unsafe { CoUninitialize() };
    result
}

fn follow(images: &ImageStore, stop: &Signal) -> windows::core::Result<()> {
    let encoder = Encoder::new()?;
    let packages_changed = Arc::new(Signal::new()?);
    // Without one of them, only its kind of application goes unnoticed.
    let _packages = Packages::attach(packages_changed.clone())
        .inspect_err(|e| log::warn!("apps: package catalog: {e}"))
        .ok();
    let start_menu = StartMenu::attach();
    let mut handles = vec![stop.handle(), packages_changed.handle()];
    handles.extend_from_slice(start_menu.handles());

    // Drawing every icon takes seconds: the names go first, so that the launcher works at once.
    match list::read(None) {
        Ok(names) => queue::push([Event::Apps(names)]),
        Err(e) => log::warn!("apps: {e}"),
    }
    let mut apps = report(&encoder, images, Vec::new());
    loop {
        let mut timeout = INFINITE;
        // Waits for a first change, then for things to settle.
        loop {
            match wait(&handles, timeout)? {
                Some(0) => {
                    release(images, &apps);
                    return Ok(());
                }
                Some(index) => {
                    // The first two are events that reset themselves.
                    if index >= 2 {
                        start_menu.rearm(index - 2);
                    }
                    timeout = QUIET_MS;
                }
                None => break,
            }
        }
        apps = report(&encoder, images, apps);
    }
}

/// The index of the signaled handle, `None` on timeout.
fn wait(handles: &[HANDLE], timeout: u32) -> windows::core::Result<Option<usize>> {
    match unsafe { CoWaitForMultipleHandles(0, timeout, handles) } {
        Ok(index) => Ok(Some(index as usize)),
        Err(e) if e.code() == RPC_S_CALLPENDING => Ok(None),
        Err(e) => Err(e),
    }
}

/// Reads the list again and sends it if it changed. Returns the list now held, whose icons
/// stay in the store.
fn report(encoder: &Encoder, images: &ImageStore, old: Vec<App>) -> Vec<App> {
    match list::read(Some((encoder, images))) {
        Ok(apps) => {
            if apps != old {
                queue::push([Event::Apps(apps.clone())]);
            }
            // After the new icons were added, so that unchanged ones keep their id.
            release(images, &old);
            apps
        }
        Err(e) => {
            log::warn!("apps: {e}");
            old
        }
    }
}

fn release(images: &ImageStore, apps: &[App]) {
    for icon in apps.iter().filter_map(|app| app.icon) {
        images.release(icon);
    }
}
