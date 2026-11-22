//! The Bluetooth adapters and whether they are on.

use std::sync::mpsc::Sender;

use windows::Devices::Enumeration::{DeviceInformation, DeviceWatcher};
use windows::Devices::Radios::{Radio, RadioKind, RadioState as State};

use super::Command;
use crate::model::{Event, RadioState};
use crate::sources::queue;
use crate::sources::winrt::forward;

pub struct Radios {
    /// Follows adapters coming and going (a USB dongle, a driver disabled).
    watcher: DeviceWatcher,
    /// The added, removed and updated handlers of the watcher.
    tokens: [i64; 3],
    /// Each Bluetooth radio and its state handler.
    radios: Vec<(Radio, i64)>,
    state: Option<RadioState>,
    commands: Sender<Command>,
}

impl Radios {
    pub fn attach(commands: Sender<Command>) -> windows::core::Result<Self> {
        let watcher = DeviceInformation::CreateWatcherAqsFilter(&Radio::GetDeviceSelector()?)?;
        let tokens = [
            watcher.Added(&forward(&commands, || Command::RadiosChanged))?,
            watcher.Removed(&forward(&commands, || Command::RadiosChanged))?,
            // An adapter's properties changed, maybe its state. The watcher also stops
            // reporting without an Updated handler.
            watcher.Updated(&forward(&commands, || Command::RadioStateChanged))?,
        ];
        watcher.Start()?;
        let mut radios = Self {
            watcher,
            tokens,
            radios: Vec::new(),
            state: None,
            commands,
        };
        radios.refresh()?;
        Ok(radios)
    }

    pub fn refresh(&mut self) -> windows::core::Result<()> {
        self.unsubscribe();
        for radio in Radio::GetRadiosAsync()?.join()? {
            if radio.Kind()? == RadioKind::Bluetooth {
                let token =
                    radio.StateChanged(&forward(&self.commands, || Command::RadioStateChanged))?;
                self.radios.push((radio, token));
            }
        }
        self.report();
        Ok(())
    }

    pub fn report(&mut self) {
        let state = combine(self.radios.iter().filter_map(|(radio, _)| {
            match radio.State().ok()? {
                State::On => Some(RadioState::On),
                // Disabled: turned off by airplane mode or a hardware switch.
                State::Off | State::Disabled => Some(RadioState::Off),
                _ => None,
            }
        }));
        if self.state != Some(state) {
            self.state = Some(state);
            queue::push([Event::BluetoothRadio(state)]);
        }
    }

    fn unsubscribe(&mut self) {
        for (radio, token) in self.radios.drain(..) {
            let _ = radio.RemoveStateChanged(token);
        }
    }
}

impl Drop for Radios {
    fn drop(&mut self) {
        self.unsubscribe();
        let _ = self.watcher.Stop();
        let [added, removed, updated] = self.tokens;
        let _ = self.watcher.RemoveAdded(added);
        let _ = self.watcher.RemoveRemoved(removed);
        let _ = self.watcher.RemoveUpdated(updated);
    }
}

/// With several adapters, Bluetooth is on as soon as one of them is.
fn combine(states: impl Iterator<Item = RadioState>) -> RadioState {
    states.fold(RadioState::Absent, |all, state| match (all, state) {
        (RadioState::On, _) | (_, RadioState::On) => RadioState::On,
        _ => RadioState::Off,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_if_any_adapter_is_on() {
        use RadioState::*;
        assert_eq!(combine([].into_iter()), Absent);
        assert_eq!(combine([Off].into_iter()), Off);
        assert_eq!(combine([Off, On, Off].into_iter()), On);
    }
}
