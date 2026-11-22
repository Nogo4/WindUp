//! The pure core: what happens (events) and what is known (state). No Win32 here.

mod event;
mod input;
mod state;
mod system;
mod time;

pub use event::{Event, Topic};
pub use input::{Key, LockKeys, Modifiers, MouseButton, Point};
pub use state::State;
pub use system::{Mode, Monitor, PixelRect, PowerSource, Rgb, Theme, WindowId, WindowInfo};
pub use time::LocalTime;
