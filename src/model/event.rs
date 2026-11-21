use std::path::PathBuf;

use super::{LocalTime, Monitor, PowerSource, Rgb, Theme, WindowId};

/// Everything WindUp reacts to, whatever its source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A new second has started.
    Tick(LocalTime),
    /// The clock or the time zone was changed by hand or synchronized.
    TimeChanged,

    /// The monitors, their resolution, scale or work area changed. Always the full list.
    Displays(Vec<Monitor>),
    /// `None` for a plain color background.
    Wallpaper(Option<PathBuf>),
    Theme(Theme),
    Accent(Rgb),

    PowerSource(PowerSource),
    /// Percentage. Never sent on machines without a battery.
    Battery(u8),
    BatterySaver(bool),
    Suspend,
    Resume,

    /// A drive letter appeared (USB stick, disc inserted...).
    DriveAdded(char),
    DriveRemoved(char),
    /// Some device was plugged or unplugged, without telling which.
    DevicesChanged,

    SessionLocked,
    SessionUnlocked,
    /// Explorer (re)started: anything registered with the shell must be registered again.
    ShellRestarted,

    /// A window asks for attention (its taskbar button would flash).
    WindowFlash(WindowId),
}

impl Event {
    pub fn topic(&self) -> Topic {
        match self {
            Event::Tick(_) | Event::TimeChanged => Topic::Time,
            Event::Displays(_) => Topic::Displays,
            Event::Wallpaper(_) | Event::Theme(_) | Event::Accent(_) => Topic::Appearance,
            Event::PowerSource(_)
            | Event::Battery(_)
            | Event::BatterySaver(_)
            | Event::Suspend
            | Event::Resume => Topic::Power,
            Event::DriveAdded(_) | Event::DriveRemoved(_) | Event::DevicesChanged => Topic::Devices,
            Event::SessionLocked | Event::SessionUnlocked | Event::ShellRestarted => Topic::Session,
            Event::WindowFlash(_) => Topic::Windows,
        }
    }
}

/// A family of events a component can subscribe to. Sources are only started for the topics
/// someone needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    Time,
    Displays,
    Appearance,
    Power,
    Devices,
    Session,
    Windows,
}

impl Topic {
    pub const ALL: [Topic; 7] = [
        Topic::Time,
        Topic::Displays,
        Topic::Appearance,
        Topic::Power,
        Topic::Devices,
        Topic::Session,
        Topic::Windows,
    ];
}
