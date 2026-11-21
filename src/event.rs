/// Wall-clock time, as shown to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Everything WindUp reacts to, whatever its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A new second has started.
    Tick(LocalTime),
}

impl Event {
    pub fn topic(&self) -> Topic {
        match self {
            Event::Tick(_) => Topic::Time,
        }
    }
}

/// A family of events a component can subscribe to. Sources are only started for the topics
/// someone needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    Time,
}
