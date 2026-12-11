use std::collections::HashSet;

use super::{Event, LocalTime, Memory, Notification, Pin, Task, WindowId, WorkspaceInfo};

/// Everything known about the system, built from events. Components render from it, so a
/// component created later (e.g. after a config reload) sees the current values right away.
#[derive(Debug, Default)]
pub struct State {
    pub time: Option<LocalTime>,
    /// The notification center, newest first. `None` until the source has read it, so the
    /// notifications found at startup can be told apart from the ones arriving afterwards.
    pub notifications: Option<Vec<Notification>>,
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
}

impl State {
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Tick(time) => self.time = Some(*time),
            Event::Tasks(tasks) => self.tasks = tasks.clone(),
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
            Event::Cpu(usage) => self.cpu = Some(*usage),
            Event::Memory(memory) => self.memory = Some(*memory),
            Event::SlideDone(_) => {}
            // A command, not a fact: `main` runs the binds.
            Event::Shortcut(_) => {}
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
            | Event::LockKeys(_)
            | Event::MouseButton { .. }
            | Event::MouseWheel { .. }
            | Event::MouseMoved(_)
            | Event::KeyboardLayout(_)
            | Event::Idle(_)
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
    use crate::model::NotificationId;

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
