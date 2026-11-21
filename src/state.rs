use crate::event::{Event, LocalTime};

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
