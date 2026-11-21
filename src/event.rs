/// Everything WindUp reacts to, whatever its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// One second has passed.
    Tick,
}

/// A family of events a component can subscribe to. Sources are only started for the topics
/// someone needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    Time,
}
