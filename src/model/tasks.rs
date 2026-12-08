//! The windows a task list shows, as carried by events.

use super::{ImageId, WindowId};

/// A window of the Alt+Tab list: what a taskbar button stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub window: WindowId,
    pub title: String,
    /// The icon of the program the window belongs to.
    pub icon: Option<ImageId>,
}
