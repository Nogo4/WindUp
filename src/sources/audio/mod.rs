//! Sound: the default output device, its volume and each application's volume, through the
//! Core Audio COM interfaces.
//!
//! Everything runs on a thread of its own in the multithreaded COM apartment. Windows calls
//! our callbacks on its threads; they forward events to `queue`, and hand anything needing
//! audio calls (following a new default device, a new session) to this thread as a `Command`.

mod callbacks;
mod endpoint;

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use windows::Win32::Media::Audio::{
    IMMDeviceEnumerator, IMMNotificationClient, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};

use crate::model::VolumeChange;
use callbacks::DeviceNotifications;
use endpoint::Endpoint;

pub enum Command {
    DefaultDeviceChanged,
    RefreshSessions,
    ChangeVolume(VolumeChange),
    Stop,
}

pub struct Audio {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Audio {
    pub fn start() -> anyhow::Result<Self> {
        let (commands, received) = mpsc::channel();
        let sender = commands.clone();
        let thread = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                // A failure here only costs the sound events: log it and let WindUp run.
                if let Err(e) = run(&received, sender) {
                    log::error!("audio: {e}");
                }
            })?;
        Ok(Self {
            commands,
            thread: Some(thread),
        })
    }

    pub fn change_volume(&self, change: VolumeChange) {
        let _ = self.commands.send(Command::ChangeVolume(change));
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(received: &Receiver<Command>, commands: Sender<Command>) -> windows::core::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let result = follow(received, commands);
    unsafe { CoUninitialize() };
    result
}

fn follow(received: &Receiver<Command>, commands: Sender<Command>) -> windows::core::Result<()> {
    let devices: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let notifications: IMMNotificationClient = DeviceNotifications(commands.clone()).into();
    unsafe { devices.RegisterEndpointNotificationCallback(&notifications)? };

    let mut endpoint = attach(&devices, &commands);
    // Ends when Stop is received, or when every sender is gone.
    while let Ok(command) = received.recv() {
        match command {
            Command::DefaultDeviceChanged => {
                // Dropped first, so the old device's sessions are reported ended before the
                // new device's ones appear.
                drop(endpoint.take());
                endpoint = attach(&devices, &commands);
            }
            Command::RefreshSessions => {
                if let Some(endpoint) = &mut endpoint
                    && let Err(e) = endpoint.refresh_sessions()
                {
                    log::warn!("audio sessions: {e}");
                }
            }
            Command::ChangeVolume(change) => {
                if let Some(endpoint) = &endpoint
                    && let Err(e) = endpoint.change_volume(change)
                {
                    log::warn!("audio volume: {e}");
                }
            }
            Command::Stop => break,
        }
    }
    drop(endpoint);
    unsafe { devices.UnregisterEndpointNotificationCallback(&notifications)? };
    Ok(())
}

fn attach(devices: &IMMDeviceEnumerator, commands: &Sender<Command>) -> Option<Endpoint> {
    Endpoint::attach(devices, commands.clone())
        .inspect_err(|e| log::error!("audio device: {e}"))
        .ok()
        .flatten()
}

/// Windows gives volumes as 0.0 to 1.0, and its slider shows them rounded to a percent.
fn percent(scalar: f32) -> u8 {
    (scalar.clamp(0.0, 1.0) * 100.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_scalar_becomes_a_rounded_percent() {
        assert_eq!(percent(0.0), 0);
        assert_eq!(percent(0.425), 43);
        assert_eq!(percent(1.2), 100);
    }
}
