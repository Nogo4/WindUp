use super::{Event, LocalTime};

/// Everything known about the system, built from events. Components render from it, so a
/// component created later (e.g. after a config reload) sees the current values right away.
#[derive(Debug, Default)]
pub struct State {
    pub time: Option<LocalTime>,
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Tick(time) => self.time = Some(*time),
            // Not kept yet: no component reads them. Each gets a field when one does.
            Event::TimeChanged
            | Event::Displays(_)
            | Event::Wallpaper(_)
            | Event::Theme(_)
            | Event::Accent(_)
            | Event::PowerSource(_)
            | Event::Battery(_)
            | Event::BatterySaver(_)
            | Event::Suspend
            | Event::Resume
            | Event::DriveAdded(_)
            | Event::DriveRemoved(_)
            | Event::DevicesChanged
            | Event::SessionLocked
            | Event::SessionUnlocked
            | Event::ShellRestarted
            | Event::Windows(_)
            | Event::WindowCreated(_)
            | Event::WindowDestroyed(_)
            | Event::WindowShown(_)
            | Event::WindowHidden(_)
            | Event::WindowFocused(_)
            | Event::WindowMinimized(_)
            | Event::WindowRestored(_)
            | Event::WindowMoveStarted(_)
            | Event::WindowMoveEnded(_)
            | Event::WindowMoved(..)
            | Event::WindowTitleChanged(..)
            | Event::WindowCloaked(_)
            | Event::WindowUncloaked(_)
            | Event::WindowFlash(_)
            | Event::KeyDown(_)
            | Event::KeyUp(_)
            | Event::Modifiers(_)
            | Event::LockKeys(_)
            | Event::MouseButton { .. }
            | Event::MouseWheel { .. }
            | Event::MouseMoved(_)
            | Event::KeyboardLayout(_)
            | Event::Idle(_)
            | Event::Cpu(_)
            | Event::Memory(_)
            | Event::Disks(_)
            | Event::Network(_)
            | Event::NetworkConnection(_)
            | Event::Wifi(_)
            | Event::WifiNetworks(_)
            | Event::AudioDevice(_)
            | Event::Volume(_)
            | Event::AudioSession(_)
            | Event::AudioSessionEnded(_)
            | Event::MediaSession(_)
            | Event::MediaSessionEnded(_)
            | Event::MediaCurrent(_)
            | Event::BluetoothRadio(_)
            | Event::BluetoothDevice(_)
            | Event::BluetoothDeviceRemoved(_)
            | Event::Apps(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_updates_time() {
        let mut state = State::default();
        let time = LocalTime {
            hour: 9,
            minute: 5,
            second: 30,
        };
        state.apply(&Event::Tick(time));
        assert_eq!(state.time, Some(time));
    }
}
