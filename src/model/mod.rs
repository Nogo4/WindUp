//! The pure core: what happens (events) and what is known (state). No Win32 here.

mod event;
mod state;
mod time;

pub use event::{Event, Topic};
pub use state::State;
pub use time::LocalTime;
