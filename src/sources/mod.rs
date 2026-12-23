//! Event sources. Each one turns a Windows mechanism (timer, hook, notification...) into `Event`s.

mod apps;
mod audio;
mod bluetooth;
mod icon;
mod input;
mod media;
mod network;
mod notifications;
mod notify;
mod poll;
mod queue;

/// For WindUp's own threads (the workspace slide): the event comes out of the loop like any
/// source's.
pub use queue::push as post;
mod tasks;
mod timer;
mod wifi;
mod winevent;
mod winrt;

use std::collections::HashSet;
use std::path::PathBuf;

use windows::Win32::UI::WindowsAndMessaging::MSG;

pub use crate::model::ImageStore;
use crate::model::{Control, Event, Topic};
pub use input::SwallowedShortcuts;
pub use tasks::{Command as TasksCommand, pinned};
pub use timer::now;

/// The sources running for the current set of subscribed topics.
pub struct Sources {
    topics: HashSet<Topic>,
    timer: Option<timer::ClockTimer>,
    _notify: Option<notify::NotifyWindow>,
    _windows: Option<winevent::WindowEvents>,
    _input: Option<input::InputHooks>,
    poller: Option<poll::Poller>,
    audio: Option<audio::Audio>,
    media: Option<media::Media>,
    _network: Option<network::NetworkStatus>,
    _wifi: Option<wifi::Wifi>,
    _bluetooth: Option<bluetooth::Bluetooth>,
    _apps: Option<apps::Apps>,
    _notifications: Option<notifications::Notifications>,
    tasks: Option<tasks::Tasks>,
    images: ImageStore,
}

impl Sources {
    /// `shortcuts` are swallowed: unlike the topics, they change what the user can do. The
    /// bound ones arrive as `Event::Shortcut`, under `Topic::Keyboard`.
    /// `pins` is the file the pinned applications are kept in.
    pub fn start(
        topics: &HashSet<Topic>,
        shortcuts: SwallowedShortcuts,
        images: ImageStore,
        pins: PathBuf,
    ) -> anyhow::Result<Self> {
        queue::init();
        let timer = if topics.contains(&Topic::Time) {
            Some(timer::ClockTimer::start()?)
        } else {
            None
        };
        // Every topic has events coming from the notification window: even the clock wants
        // `TimeChanged`, to resync its timer.
        let notify = if topics.is_empty() {
            None
        } else {
            Some(notify::NotifyWindow::start(topics)?)
        };
        let windows = topics
            .contains(&Topic::Windows)
            .then(winevent::WindowEvents::start);
        let (keyboard, mouse) = (
            topics.contains(&Topic::Keyboard),
            topics.contains(&Topic::Mouse),
        );
        let input = if keyboard || mouse || !shortcuts.is_empty() {
            Some(input::InputHooks::start(keyboard, mouse, shortcuts)?)
        } else {
            None
        };
        let poller = if poll::TOPICS.iter().any(|topic| topics.contains(topic)) {
            Some(poll::Poller::start(topics)?)
        } else {
            None
        };
        let audio = if topics.contains(&Topic::Audio) {
            Some(audio::Audio::start()?)
        } else {
            None
        };

        let media = if topics.contains(&Topic::Media) {
            Some(media::Media::start(images.clone())?)
        } else {
            None
        };
        let network = if topics.contains(&Topic::Network) {
            Some(network::NetworkStatus::start()?)
        } else {
            None
        };
        let wifi = if topics.contains(&Topic::Network) {
            Some(wifi::Wifi::start()?)
        } else {
            None
        };
        let bluetooth = if topics.contains(&Topic::Bluetooth) {
            Some(bluetooth::Bluetooth::start()?)
        } else {
            None
        };
        let apps = if topics.contains(&Topic::Apps) {
            Some(apps::Apps::start(images.clone())?)
        } else {
            None
        };
        let notifications = if topics.contains(&Topic::Notifications) {
            Some(notifications::Notifications::start()?)
        } else {
            None
        };
        let tasks = if topics.contains(&Topic::Tasks) {
            Some(tasks::Tasks::start(images.clone(), pins)?)
        } else {
            None
        };
        Ok(Self {
            topics: topics.clone(),
            timer,
            _notify: notify,
            _windows: windows,
            _input: input,
            poller,
            audio,
            media,
            _network: network,
            _wifi: wifi,
            _bluetooth: bluetooth,
            _apps: apps,
            _notifications: notifications,
            tasks,
            images,
        })
    }

    /// Asks the tasks source to change the pins. Does nothing when it does not run.
    pub fn tasks(&self, command: TasksCommand) {
        if let Some(tasks) = &self.tasks {
            tasks.send(command);
        }
    }

    /// Changes the volume, or drives the media player. The new value comes back as an event.
    pub fn control(&self, control: Control) {
        match control {
            Control::Volume(change) => {
                if let Some(audio) = &self.audio {
                    audio.change_volume(change);
                }
            }
            Control::Media(command) => {
                if let Some(media) = &self.media {
                    media.control(command);
                }
            }
        }
    }

    /// Where the images that events refer to by id can be fetched.
    pub fn images(&self) -> &ImageStore {
        &self.images
    }

    /// Turns a message pulled from the loop into the events of the sources owning it.
    pub fn translate(&self, msg: &MSG, mut emit: impl FnMut(Event)) {
        if let Some(event) = self.timer.as_ref().and_then(|t| t.translate(msg)) {
            emit(event);
        }
        if let Some(poller) = &self.poller {
            poller.translate(msg).into_iter().for_each(&mut emit);
        }
        if queue::is_wake(msg) || queue::has_pending() {
            for event in queue::drain() {
                if event == Event::TimeChanged
                    && let Some(timer) = &self.timer
                {
                    timer.resync();
                }
                // The notification window receives broadcasts whether we want them or not.
                if self.topics.contains(&event.topic()) {
                    emit(event);
                }
            }
        }
    }
}
