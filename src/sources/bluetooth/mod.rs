//! Bluetooth: whether the radio is on, and the paired devices with their connection state,
//! through WinRT (`Windows.Devices.Radios`, `Windows.Devices.Bluetooth`).
//!
//! Everything runs on a thread of its own: opening a device means waiting for an asynchronous
//! WinRT call. Windows raises the change events on its thread pool; they only tell this thread
//! what to read again, as a `Command`.

mod devices;
mod kind;
mod radios;

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

use devices::Devices;
use radios::Radios;

/// Classic Bluetooth and Low Energy devices are separate objects in WinRT.
#[derive(Debug, Clone, Copy)]
pub enum Transport {
    Classic,
    LowEnergy,
}

pub enum Command {
    /// An adapter appeared or went away.
    RadiosChanged,
    RadioStateChanged,
    /// Windows' own device id, which the watchers give.
    DeviceAdded(String, Transport),
    DeviceRemoved(String),
    DeviceChanged(String),
    Stop,
}

pub struct Bluetooth {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Bluetooth {
    pub fn start() -> anyhow::Result<Self> {
        let (commands, received) = mpsc::channel();
        let sender = commands.clone();
        let thread = std::thread::Builder::new()
            .name("bluetooth".into())
            .spawn(move || {
                // A failure here only costs the Bluetooth events: log it and let WindUp run.
                if let Err(e) = run(&received, sender) {
                    log::error!("bluetooth: {e}");
                }
            })?;
        Ok(Self {
            commands,
            thread: Some(thread),
        })
    }
}

impl Drop for Bluetooth {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(received: &Receiver<Command>, commands: Sender<Command>) -> windows::core::Result<()> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let result = follow(received, commands);
    unsafe { RoUninitialize() };
    result
}

fn follow(received: &Receiver<Command>, commands: Sender<Command>) -> windows::core::Result<()> {
    let mut radios = Radios::attach(commands.clone())?;
    let mut devices = Devices::attach(commands)?;
    // Ends when Stop is received, or when every sender is gone.
    while let Ok(command) = received.recv() {
        let result = match command {
            Command::RadiosChanged => radios.refresh(),
            Command::RadioStateChanged => {
                radios.report();
                Ok(())
            }
            Command::DeviceAdded(id, transport) => devices.add(id, transport),
            Command::DeviceRemoved(id) => {
                devices.remove(&id);
                Ok(())
            }
            Command::DeviceChanged(id) => devices.update(&id),
            Command::Stop => break,
        };
        // A device going away while being read fails that read only.
        if let Err(e) = result {
            log::warn!("bluetooth: {e}");
        }
    }
    Ok(())
}
