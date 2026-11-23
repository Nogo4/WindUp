//! The notifications other applications show, read from the notification center through WinRT
//! (`Windows.UI.Notifications.Management.UserNotificationListener`).
//!
//! The listener works without package identity, but Windows only raises its
//! `NotificationChanged` event for packaged apps: unpackaged, subscribing fails, and the
//! notification center is read again every second instead.
//!
//! Everything runs on a thread of its own: reading the notification center means waiting for
//! asynchronous WinRT calls. When the event works, Windows raises it on its thread pool, and it
//! only tells this thread to read again, as a `Command`.

use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

use super::queue;
use super::winrt::forward;
use crate::model::{Event, Notification, NotificationId};

/// How often the notification center is read when Windows does not report changes.
const POLL_INTERVAL: Duration = Duration::from_secs(1);

pub enum Command {
    Changed,
    Stop,
}

pub struct Notifications {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Notifications {
    pub fn start() -> anyhow::Result<Self> {
        let (commands, received) = mpsc::channel();
        let sender = commands.clone();
        let thread = std::thread::Builder::new()
            .name("notifications".into())
            .spawn(move || {
                // A failure here only costs the notification events: log it and let WindUp run.
                if let Err(e) = run(&received, sender) {
                    log::error!("notifications: {e}");
                }
            })?;
        Ok(Self {
            commands,
            thread: Some(thread),
        })
    }
}

impl Drop for Notifications {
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
    let listener = UserNotificationListener::Current()?;
    // The user can turn off notification access for apps in the privacy settings.
    let access = listener.RequestAccessAsync()?.join()?;
    if access != UserNotificationListenerAccessStatus::Allowed {
        log::warn!("notifications: access to the notification center is {access:?}");
        return Ok(());
    }
    let token = match listener.NotificationChanged(&forward(&commands, || Command::Changed)) {
        Ok(token) => Some(token),
        Err(e) => {
            log::debug!("notifications: no change events ({e}), polling instead");
            None
        }
    };
    let timeout = if token.is_some() {
        Duration::MAX
    } else {
        POLL_INTERVAL
    };

    let mut center = Center::default();
    center.read(&listener, true);
    // Ends when Stop is received, or when every sender is gone.
    while let Ok(Command::Changed) | Err(RecvTimeoutError::Timeout) = received.recv_timeout(timeout)
    {
        center.read(&listener, false);
    }
    if let Some(token) = token {
        let _ = listener.RemoveNotificationChanged(token);
    }
    Ok(())
}

/// The notifications already reported, to send only what changed.
#[derive(Default)]
struct Center {
    known: HashSet<u32>,
}

impl Center {
    /// The first read reports the whole list at once; later ones only the differences.
    fn read(&mut self, listener: &UserNotificationListener, first: bool) {
        let all = match listener
            .GetNotificationsAsync(NotificationKinds::Toast)
            .and_then(|operation| operation.join())
        {
            Ok(all) => all,
            Err(e) => {
                log::warn!("notifications: {e}");
                return;
            }
        };
        let current: Vec<UserNotification> = all.into_iter().collect();
        let ids: Vec<u32> = current.iter().filter_map(|n| n.Id().ok()).collect();
        let (added, removed) = changes(&self.known, &ids);
        self.known = ids.iter().copied().collect();

        // Windows lists them oldest first.
        let read = current
            .iter()
            .filter(|n| n.Id().is_ok_and(|id| added.contains(&id)))
            // One removed while being read is simply skipped: its removal comes next time.
            .filter_map(|n| read_notification(n).ok());

        let events: Vec<Event> = if first {
            vec![Event::Notifications(read.rev().collect())]
        } else {
            removed
                .into_iter()
                .map(|id| Event::NotificationRemoved(NotificationId(id)))
                // Oldest first, so the newest ends up on top.
                .chain(read.map(Event::Notification))
                .collect()
        };
        if !events.is_empty() {
            queue::push(events);
        }
    }
}

/// The ids that appeared and the ones that are gone, in the order of `current`.
fn changes(known: &HashSet<u32>, current: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let added = current
        .iter()
        .copied()
        .filter(|id| !known.contains(id))
        .collect();
    let current: HashSet<u32> = current.iter().copied().collect();
    let mut removed: Vec<u32> = known.difference(&current).copied().collect();
    removed.sort_unstable();
    (added, removed)
}

fn read_notification(notification: &UserNotification) -> windows::core::Result<Notification> {
    let app = notification
        .AppInfo()
        .and_then(|info| info.DisplayInfo())
        .and_then(|display| display.DisplayName())
        .map(|name| name.to_string())
        // Some system notifications have no application behind them.
        .unwrap_or_default();
    let binding = notification
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let mut lines = binding
        .GetTextElements()?
        .into_iter()
        .filter_map(|text| text.Text().ok())
        .map(|text| text.to_string());
    let title = lines.next().unwrap_or_default();
    let body = lines.collect::<Vec<_>>().join("\n");
    Ok(Notification {
        id: NotificationId(notification.Id()?),
        app,
        title,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_what_appeared_and_what_is_gone() {
        let known = HashSet::from([1, 2, 3]);
        assert_eq!(changes(&known, &[2, 4, 3, 5]), (vec![4, 5], vec![1]));
        assert_eq!(changes(&HashSet::new(), &[7]), (vec![7], vec![]));
        assert_eq!(changes(&known, &[]), (vec![], vec![1, 2, 3]));
    }
}
