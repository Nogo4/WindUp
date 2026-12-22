//! The pure core: what happens (events) and what is known (state). No Win32 here.

mod apps;
mod audio;
mod bluetooth;
mod control;
mod event;
mod image;
mod input;
mod media;
mod network;
mod notification;
mod placement;
mod resources;
mod shortcut;
mod state;
mod system;
mod tasks;
mod time;
mod workspaces;

pub use apps::App;
pub use audio::{AudioDevice, AudioSession, Volume};
pub use bluetooth::{BluetoothDevice, BluetoothDeviceId, BluetoothDeviceKind, RadioState};
pub use control::{Control, MediaCommand, VolumeChange};
pub use event::{Event, Topic};
pub use image::{Image, ImageId, ImageStore};
pub use input::{Key, LockKeys, Modifiers, MouseButton, Point};
pub use media::{MediaSession, MediaSessionId, PlaybackStatus, Timeline};
pub use network::{Access, Connection, ConnectionKind, WifiConnection, WifiNetwork};
pub use notification::{Notification, NotificationId};
pub use placement::{Amount, Placement};
pub use resources::{Disk, KeyboardLayout, Memory, Throughput};
pub use shortcut::Shortcut;
pub use state::State;
pub use system::{Mode, Monitor, PixelRect, PowerSource, Rgb, Theme, WindowId, WindowInfo};
pub use tasks::{AppId, Pin, Task};
pub use time::LocalTime;
pub use workspaces::{Effect, Rule, Target, WorkspaceInfo, Workspaces};
