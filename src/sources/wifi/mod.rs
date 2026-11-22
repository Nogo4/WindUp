//! Wi-Fi: the network this PC is connected to with its signal, and the networks in range,
//! through the Native Wifi API (`wlanapi.dll`).
//!
//! Windows calls the notification callback on its thread pool; it only tells this thread what
//! to read again, as a `Command`.

mod networks;
mod wlan;

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use crate::model::{Event, WifiConnection, WifiNetwork};
use crate::sources::queue;
use wlan::Client;

pub enum Command {
    /// An adapter came or went, or its radio was turned on or off: read everything again.
    Refresh,
    ConnectionChanged,
    ScanCompleted,
    Stop,
}

pub struct Wifi {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Wifi {
    pub fn start() -> anyhow::Result<Self> {
        let (commands, received) = mpsc::channel();
        let sender = commands.clone();
        let thread = std::thread::Builder::new()
            .name("wifi".into())
            .spawn(move || {
                // A failure here only costs the Wi-Fi events: log it and let WindUp run.
                if let Err(e) = follow(&received, sender) {
                    log::error!("wifi: {e}");
                }
            })?;
        Ok(Self {
            commands,
            thread: Some(thread),
        })
    }
}

impl Drop for Wifi {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn follow(received: &Receiver<Command>, commands: Sender<Command>) -> windows::core::Result<()> {
    let client = Client::open(commands)?;
    let mut state = State::default();
    state.refresh(&client, true, true);
    // Ends when Stop is received, or when every sender is gone.
    while let Ok(command) = received.recv() {
        match command {
            Command::Refresh => state.refresh(&client, true, true),
            Command::ConnectionChanged => state.refresh(&client, true, false),
            Command::ScanCompleted => state.refresh(&client, false, true),
            Command::Stop => break,
        }
    }
    Ok(())
}

/// What was last reported, so that only changes go out: Windows notifies the same connection
/// several times while joining a network.
#[derive(Default)]
struct State {
    connection: Option<Option<WifiConnection>>,
    networks: Option<Vec<WifiNetwork>>,
}

impl State {
    fn refresh(&mut self, client: &Client, connection: bool, networks: bool) {
        let interfaces = match client.interfaces() {
            Ok(interfaces) => interfaces,
            Err(e) => {
                log::warn!("wifi: {e}");
                return;
            }
        };
        // Without an adapter there is nothing to tell, unless one was there before.
        if interfaces.is_empty() && self.connection.is_none() {
            return;
        }
        if connection {
            // With several adapters, the first connected one is the one shown.
            let current = interfaces.iter().find_map(|interface| {
                client
                    .connection(interface)
                    .inspect_err(|e| log::debug!("wifi connection: {e}"))
                    .ok()
                    .flatten()
            });
            if self.connection.as_ref() != Some(&current) {
                self.connection = Some(current.clone());
                queue::push([Event::Wifi(current)]);
            }
        }
        if networks {
            // A radio turned off makes the list fail: nothing is in range then.
            let seen = interfaces.iter().flat_map(|interface| {
                client
                    .networks(interface)
                    .inspect_err(|e| log::debug!("wifi networks: {e}"))
                    .unwrap_or_default()
            });
            let networks = networks::merge(seen);
            if self.networks.as_ref() != Some(&networks) {
                self.networks = Some(networks.clone());
                queue::push([Event::WifiNetworks(networks)]);
            }
        }
    }
}
