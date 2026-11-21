//! Event sources. Each one turns a Windows mechanism (timer, hook, notification...) into `Event`s.

mod notify;
mod queue;
mod timer;
mod winevent;

use std::collections::HashSet;

use windows::Win32::UI::WindowsAndMessaging::MSG;

use crate::model::{Event, Topic};

/// The sources running for the current set of subscribed topics.
pub struct Sources {
    topics: HashSet<Topic>,
    timer: Option<timer::ClockTimer>,
    _notify: Option<notify::NotifyWindow>,
    _windows: Option<winevent::WindowEvents>,
}

impl Sources {
    pub fn start(topics: &HashSet<Topic>) -> anyhow::Result<Self> {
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
        Ok(Self {
            topics: topics.clone(),
            timer,
            _notify: notify,
            _windows: windows,
        })
    }

    /// Turns a message pulled from the loop into the events of the sources owning it.
    pub fn translate(&self, msg: &MSG, mut emit: impl FnMut(Event)) {
        if let Some(event) = self.timer.as_ref().and_then(|t| t.translate(msg)) {
            emit(event);
        }
        if queue::is_wake(msg) {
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
