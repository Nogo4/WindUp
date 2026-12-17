use std::path::PathBuf;

use super::{
    App, AudioDevice, AudioSession, BluetoothDevice, BluetoothDeviceId, Connection, Disk, Key,
    KeyboardLayout, LocalTime, LockKeys, MediaSession, MediaSessionId, Memory, Modifiers, Monitor,
    MouseButton, Notification, NotificationId, Pin, PixelRect, Point, PowerSource, RadioState, Rgb,
    Shortcut, Task, Theme, Throughput, Volume, WifiConnection, WifiNetwork, WindowId, WindowInfo,
    WorkspaceInfo,
};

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

    /// The visible top-level windows when WindUp starts.
    Windows(Vec<WindowInfo>),
    /// Most windows are created hidden and shown later: `WindowShown` is when they appear.
    WindowCreated(WindowId),
    WindowDestroyed(WindowId),
    WindowShown(WindowInfo),
    WindowHidden(WindowId),
    WindowFocused(WindowInfo),
    WindowMinimized(WindowId),
    WindowRestored(WindowId),
    /// The user started dragging or resizing a window.
    WindowMoveStarted(WindowId),
    WindowMoveEnded(WindowId),
    /// The visible bounds, without the invisible resize borders.
    WindowMoved(WindowId, PixelRect),
    WindowTitleChanged(WindowId, String),
    /// Hidden by Windows itself while staying "visible": on another virtual desktop, or a
    /// suspended Store app.
    WindowCloaked(WindowId),
    WindowUncloaked(WindowId),
    /// A window asks for attention (its taskbar button would flash).
    WindowFlash(WindowId),

    /// Sent once per press: holding the key does not repeat it.
    KeyDown(Key),
    KeyUp(Key),
    /// Sent when one of them changes, and at startup.
    Modifiers(Modifiers),
    /// Sent when one of them changes, and at startup.
    LockKeys(LockKeys),
    /// A bound shortcut was pressed, or repeats while held. Never reaches Windows.
    Shortcut(Shortcut),

    MouseButton {
        button: MouseButton,
        pressed: bool,
        at: Point,
    },
    /// In multiples of 120 for a classic wheel notch; positive is away from the user, or to the
    /// right when horizontal.
    MouseWheel {
        delta: i16,
        horizontal: bool,
        at: Point,
    },
    MouseMoved(Point),

    /// The layout of the focused window: each window has its own input language.
    KeyboardLayout(KeyboardLayout),
    /// Seconds since the last keyboard or mouse input, from any application.
    Idle(u32),
    /// Total CPU usage in percent.
    Cpu(u8),
    Memory(Memory),
    Disks(Vec<Disk>),
    Network(Throughput),
    /// The connection to the Internet changed. `None` when disconnected.
    NetworkConnection(Option<Connection>),
    /// The Wi-Fi connection or its signal changed. `None` when not connected or Wi-Fi is off.
    /// Never sent on machines without a Wi-Fi adapter.
    Wifi(Option<WifiConnection>),
    /// The networks in range, strongest first, after each scan Windows makes. Empty when
    /// Wi-Fi is off.
    WifiNetworks(Vec<WifiNetwork>),

    /// The default output device. `None` when there is none (all unplugged or disabled).
    AudioDevice(Option<AudioDevice>),
    /// The volume of the default output device.
    Volume(Volume),
    /// An application started playing on the default device, or its volume or state changed.
    AudioSession(AudioSession),
    /// The session with this id is gone (application closed, or default device changed).
    AudioSessionEnded(String),

    /// A player appeared, or its track, playback state, position or cover changed.
    MediaSession(MediaSession),
    /// The player with this id is gone.
    MediaSessionEnded(MediaSessionId),
    /// The player Windows shows first in its media panel, `None` when nothing plays.
    MediaCurrent(Option<MediaSessionId>),

    BluetoothRadio(RadioState),
    /// A paired device, at startup or when paired, or its name or connection changed.
    BluetoothDevice(BluetoothDevice),
    /// The device with this id is no longer paired.
    BluetoothDeviceRemoved(BluetoothDeviceId),

    /// The applications of the Start menu, sorted by name. Always the full list: sent at
    /// startup and after an application is installed, updated or removed.
    Apps(Vec<App>),

    /// The windows a task list shows, in the order they were opened. Always the full list,
    /// sent when it changes.
    Tasks(Vec<Task>),
    /// The applications pinned to the bar, in their order. Always the full list.
    Pins(Vec<Pin>),

    /// The notifications in the notification center when WindUp starts, newest first.
    Notifications(Vec<Notification>),
    /// An application just showed a notification.
    Notification(Notification),
    /// The notification was dismissed, or removed by its application.
    NotificationRemoved(NotificationId),

    /// The bounds of the application windows in sight (not minimized, hidden or cloaked), in
    /// physical pixels. Read by WindUp itself after window events, when a bar hides as soon as
    /// a window covers it.
    WindowAreas(Vec<PixelRect>),

    /// WindUp's own workspaces, in order. Always the full list, sent when it changes.
    Workspaces(Vec<WorkspaceInfo>),
    /// A workspace slide played to its end, on its own thread: what waits for it (hiding the
    /// windows that left) can happen.
    SlideDone(u64),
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
            Event::SessionLocked
            | Event::SessionUnlocked
            | Event::ShellRestarted
            | Event::Idle(_) => Topic::Session,
            Event::Cpu(_) | Event::Memory(_) | Event::Disks(_) => Topic::Resources,
            Event::Network(_)
            | Event::NetworkConnection(_)
            | Event::Wifi(_)
            | Event::WifiNetworks(_) => Topic::Network,
            Event::AudioDevice(_)
            | Event::Volume(_)
            | Event::AudioSession(_)
            | Event::AudioSessionEnded(_) => Topic::Audio,
            Event::MediaSession(_) | Event::MediaSessionEnded(_) | Event::MediaCurrent(_) => {
                Topic::Media
            }
            Event::BluetoothRadio(_)
            | Event::BluetoothDevice(_)
            | Event::BluetoothDeviceRemoved(_) => Topic::Bluetooth,
            Event::Apps(_) => Topic::Apps,
            Event::Tasks(_) | Event::Pins(_) => Topic::Tasks,
            Event::Notifications(_) | Event::Notification(_) | Event::NotificationRemoved(_) => {
                Topic::Notifications
            }
            Event::Workspaces(_) | Event::SlideDone(_) => Topic::Workspaces,
            Event::Windows(_)
            | Event::WindowAreas(_)
            | Event::WindowCreated(_)
            | Event::WindowDestroyed(_)
            | Event::WindowShown(_)
            | Event::WindowHidden(_)
            | Event::WindowFocused(_)
            | Event::WindowMinimized(_)
            | Event::WindowRestored(_)
            | Event::WindowMoveStarted(_)
            | Event::WindowMoveEnded(_)
            | Event::WindowMoved(..)
            | Event::WindowTitleChanged(..)
            | Event::WindowCloaked(_)
            | Event::WindowUncloaked(_)
            | Event::WindowFlash(_) => Topic::Windows,
            Event::KeyDown(_)
            | Event::KeyUp(_)
            | Event::Modifiers(_)
            | Event::LockKeys(_)
            | Event::Shortcut(_)
            | Event::KeyboardLayout(_) => Topic::Keyboard,
            Event::MouseButton { .. } | Event::MouseWheel { .. } | Event::MouseMoved(_) => {
                Topic::Mouse
            }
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
    Keyboard,
    Mouse,
    Resources,
    Network,
    Audio,
    Media,
    Bluetooth,
    Apps,
    Tasks,
    Notifications,
    /// Produced by WindUp itself, not by a source: no source to start.
    Workspaces,
}

impl Topic {
    pub const ALL: [Topic; 18] = [
        Topic::Time,
        Topic::Displays,
        Topic::Appearance,
        Topic::Power,
        Topic::Devices,
        Topic::Session,
        Topic::Windows,
        Topic::Keyboard,
        Topic::Mouse,
        Topic::Resources,
        Topic::Network,
        Topic::Audio,
        Topic::Media,
        Topic::Bluetooth,
        Topic::Apps,
        Topic::Tasks,
        Topic::Notifications,
        Topic::Workspaces,
    ];
}
