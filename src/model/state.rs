use std::collections::HashSet;

use super::{
    App, AudioDevice, BluetoothDevice, Connection, Disk, Event, KeyboardLayout, LocalTime,
    LockKeys, MediaSession, MediaSessionId, Memory, Notification, Pin, PixelRect, Point,
    PowerSource, RadioState, Task, Throughput, Volume, WifiConnection, WindowId, WorkspaceInfo,
};

/// Everything known about the system, built from events. Components render from it, so a
/// component created later (e.g. after a config reload) sees the current values right away.
#[derive(Debug, Default)]
pub struct State {
    pub time: Option<LocalTime>,
    /// The notification center, newest first. `None` until the source has read it, so the
    /// notifications found at startup can be told apart from the ones arriving afterwards.
    pub notifications: Option<Vec<Notification>>,
    /// The installed applications, by name. `None` until the source has read them.
    pub apps: Option<Vec<App>>,
    /// The windows a task list shows.
    pub tasks: Vec<Task>,
    /// The applications pinned to the bar, in their order.
    pub pins: Vec<Pin>,
    /// The window that has the focus, if any.
    pub focused: Option<WindowId>,
    /// The windows that flashed to ask for attention and have not had the focus since.
    pub attention: HashSet<WindowId>,
    /// Empty without `[workspaces]`.
    pub workspaces: Vec<WorkspaceInfo>,
    /// Percent of the processor time used since the previous reading. `None` before the second
    /// reading: the first one has nothing to compare with.
    pub cpu: Option<u8>,
    pub memory: Option<Memory>,
    pub disks: Vec<Disk>,
    pub throughput: Option<Throughput>,
    /// The outer `None` until the source has told; the inner one when disconnected.
    pub connection: Option<Option<Connection>>,
    /// Same: the outer `None` also stays on machines without a Wi-Fi adapter.
    pub wifi: Option<Option<WifiConnection>>,
    pub volume: Option<Volume>,
    pub audio_device: Option<Option<AudioDevice>>,
    pub bluetooth_radio: Option<RadioState>,
    /// The paired devices, in the order they were reported.
    pub bluetooth_devices: Vec<BluetoothDevice>,
    /// `None` on machines without a battery: Windows never reports one.
    pub battery: Option<u8>,
    pub power_source: Option<PowerSource>,
    pub battery_saver: bool,
    pub keyboard_layout: Option<KeyboardLayout>,
    pub lock_keys: Option<LockKeys>,
    pub media_sessions: Vec<MediaSession>,
    /// The player Windows shows first.
    pub media_current: Option<MediaSessionId>,
    /// Where the pointer is, in physical pixels. `None` until it first moved.
    pub cursor: Option<Point>,
    /// The application windows in sight, in physical pixels.
    pub window_areas: Vec<PixelRect>,
}

impl State {
    /// The player Windows shows first, if it still exists.
    pub fn current_media(&self) -> Option<&MediaSession> {
        let id = self.media_current?;
        self.media_sessions.iter().find(|s| s.id == id)
    }
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Tick(time) => self.time = Some(*time),
            Event::MouseMoved(at) | Event::MouseButton { at, .. } => self.cursor = Some(*at),
            Event::Tasks(tasks) => self.tasks = tasks.clone(),
            Event::Apps(apps) => self.apps = Some(apps.clone()),
            Event::Pins(pins) => self.pins = pins.clone(),
            Event::WindowFocused(window) => {
                self.focused = Some(window.id);
                self.attention.remove(&window.id);
            }
            Event::WindowFlash(id) => {
                // Windows also reports a flash for the focused window, which needs no attention.
                if self.focused != Some(*id) {
                    self.attention.insert(*id);
                }
            }
            // The focus goes elsewhere, but Windows reports no new focused window when it
            // is the desktop.
            Event::WindowMinimized(id) => {
                if self.focused == Some(*id) {
                    self.focused = None;
                }
            }
            Event::WindowDestroyed(id) => {
                if self.focused == Some(*id) {
                    self.focused = None;
                }
                self.attention.remove(id);
            }
            Event::Notifications(all) => self.notifications = Some(all.clone()),
            Event::Notification(notification) => {
                let all = self.notifications.get_or_insert_default();
                all.retain(|n| n.id != notification.id);
                all.insert(0, notification.clone());
            }
            Event::NotificationRemoved(id) => {
                if let Some(all) = &mut self.notifications {
                    all.retain(|n| n.id != *id);
                }
            }
            Event::Workspaces(all) => self.workspaces = all.clone(),
            Event::WindowAreas(areas) => self.window_areas = areas.clone(),
            Event::Cpu(usage) => self.cpu = Some(*usage),
            Event::Memory(memory) => self.memory = Some(*memory),
            Event::Disks(disks) => self.disks = disks.clone(),
            Event::Network(throughput) => self.throughput = Some(*throughput),
            Event::NetworkConnection(connection) => self.connection = Some(connection.clone()),
            Event::Wifi(wifi) => self.wifi = Some(wifi.clone()),
            Event::Volume(volume) => self.volume = Some(*volume),
            Event::AudioDevice(device) => self.audio_device = Some(device.clone()),
            Event::BluetoothRadio(radio) => self.bluetooth_radio = Some(*radio),
            Event::BluetoothDevice(device) => {
                match self
                    .bluetooth_devices
                    .iter_mut()
                    .find(|d| d.id == device.id)
                {
                    Some(known) => *known = device.clone(),
                    None => self.bluetooth_devices.push(device.clone()),
                }
            }
            Event::BluetoothDeviceRemoved(id) => self.bluetooth_devices.retain(|d| d.id != *id),
            Event::Battery(percent) => self.battery = Some(*percent),
            Event::PowerSource(source) => self.power_source = Some(*source),
            Event::BatterySaver(on) => self.battery_saver = *on,
            Event::KeyboardLayout(layout) => self.keyboard_layout = Some(layout.clone()),
            Event::LockKeys(locks) => self.lock_keys = Some(*locks),
            Event::MediaSession(session) => {
                match self.media_sessions.iter_mut().find(|s| s.id == session.id) {
                    Some(known) => *known = session.clone(),
                    None => self.media_sessions.push(session.clone()),
                }
            }
            Event::MediaSessionEnded(id) => self.media_sessions.retain(|s| s.id != *id),
            Event::MediaCurrent(id) => self.media_current = *id,
            Event::SlideDone(_) => {}
            // A command, not a fact: `main` runs the binds.
            Event::Shortcut(_) => {}
            // Not kept yet: no component reads them. Each gets a field when one does.
            Event::TimeChanged
            | Event::Displays(_)
            | Event::Wallpaper(_)
            | Event::Theme(_)
            | Event::Accent(_)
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
            | Event::WindowShown(_)
            | Event::WindowHidden(_)
            | Event::WindowRestored(_)
            | Event::WindowMoveStarted(_)
            | Event::WindowMoveEnded(_)
            | Event::WindowMoved(..)
            | Event::WindowTitleChanged(..)
            | Event::WindowCloaked(_)
            | Event::WindowUncloaked(_)
            | Event::KeyDown(_)
            | Event::KeyUp(_)
            | Event::Modifiers(_)
            | Event::MouseWheel { .. }
            | Event::Idle(_)
            | Event::WifiNetworks(_)
            | Event::AudioSession(_)
            | Event::AudioSessionEnded(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NotificationId;

    #[test]
    fn tick_updates_time() {
        let mut state = State::default();
        let time = LocalTime {
            hour: 9,
            minute: 5,
            second: 30,
            ..Default::default()
        };
        state.apply(&Event::Tick(time));
        assert_eq!(state.time, Some(time));
    }

    fn notification(id: u32) -> Notification {
        Notification {
            id: NotificationId(id),
            app: "Mail".into(),
            title: format!("#{id}"),
            body: String::new(),
        }
    }

    fn ids(state: &State) -> Option<Vec<u32>> {
        state
            .notifications
            .as_ref()
            .map(|all| all.iter().map(|n| n.id.0).collect())
    }

    #[test]
    fn notifications_are_kept_newest_first() {
        let mut state = State::default();
        assert_eq!(ids(&state), None);
        state.apply(&Event::Notifications(vec![
            notification(2),
            notification(1),
        ]));
        state.apply(&Event::Notification(notification(3)));
        assert_eq!(ids(&state), Some(vec![3, 2, 1]));
        state.apply(&Event::NotificationRemoved(NotificationId(2)));
        assert_eq!(ids(&state), Some(vec![3, 1]));
    }

    #[test]
    fn bluetooth_devices_are_updated_in_place_and_removed() {
        use crate::model::{BluetoothDeviceId, BluetoothDeviceKind};
        let device = |id, connected| BluetoothDevice {
            id: BluetoothDeviceId(id),
            address: id,
            name: format!("#{id}"),
            kind: BluetoothDeviceKind::Audio,
            connected,
        };
        let mut state = State::default();
        state.apply(&Event::BluetoothDevice(device(1, false)));
        state.apply(&Event::BluetoothDevice(device(2, false)));
        state.apply(&Event::BluetoothDevice(device(1, true)));
        assert_eq!(state.bluetooth_devices, [device(1, true), device(2, false)]);
        state.apply(&Event::BluetoothDeviceRemoved(BluetoothDeviceId(1)));
        assert_eq!(state.bluetooth_devices, [device(2, false)]);
    }

    #[test]
    fn the_current_player_is_found_among_the_sessions() {
        use crate::model::PlaybackStatus;
        let session = |id, title: &str| MediaSession {
            id: MediaSessionId(id),
            app: "Spotify.exe".into(),
            title: title.into(),
            artist: String::new(),
            album: String::new(),
            status: PlaybackStatus::Playing,
            timeline: None,
            cover: None,
        };
        let mut state = State::default();
        state.apply(&Event::MediaSession(session(1, "a")));
        state.apply(&Event::MediaSession(session(2, "b")));
        assert_eq!(state.current_media(), None);
        state.apply(&Event::MediaCurrent(Some(MediaSessionId(2))));
        state.apply(&Event::MediaSession(session(2, "c")));
        assert_eq!(state.current_media().map(|s| s.title.as_str()), Some("c"));
        state.apply(&Event::MediaSessionEnded(MediaSessionId(2)));
        assert_eq!(state.current_media(), None);
    }

    #[test]
    fn a_notification_shown_again_moves_to_the_top() {
        let mut state = State::default();
        state.apply(&Event::Notifications(vec![
            notification(2),
            notification(1),
        ]));
        state.apply(&Event::Notification(notification(1)));
        assert_eq!(ids(&state), Some(vec![1, 2]));
    }
}
