//! Sound values, as carried by events.

/// An output device, such as speakers or a headset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    /// Stable across restarts while the device stays installed.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    /// Percent, as the Windows volume slider shows it.
    pub level: u8,
    pub muted: bool,
}

/// One application's stream on the default device, as listed in the Windows volume mixer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioSession {
    /// Unique for the session's lifetime.
    pub id: String,
    pub process: u32,
    pub name: String,
    pub volume: Volume,
    /// Currently playing. An inactive session stays listed until the application closes it.
    pub active: bool,
}
