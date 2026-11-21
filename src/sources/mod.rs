//! Event sources. Each one turns a Windows mechanism (timer, hook, notification...) into `Event`s.

mod timer;

use std::collections::HashSet;

use windows::Win32::UI::WindowsAndMessaging::MSG;

use crate::model::{Event, Topic};

/// The sources running for the current set of subscribed topics.
pub struct Sources {
    timer: Option<timer::ClockTimer>,
}

impl Sources {
    pub fn start(topics: &HashSet<Topic>) -> anyhow::Result<Self> {
        let timer = if topics.contains(&Topic::Time) {
            Some(timer::ClockTimer::start()?)
        } else {
            None
        };
        Ok(Self { timer })
    }

    /// Turns a message pulled from the loop into an event, if one of our sources owns it.
    pub fn translate(&self, msg: &MSG) -> Option<Event> {
        self.timer.as_ref().and_then(|t| t.translate(msg))
    }
}
