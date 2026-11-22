//! Installed applications, as carried by events.

use super::ImageId;

/// An application of the Start menu's "All apps" list: a classic program or a Store app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// What Windows launches it by (`shell:AppsFolder\<id>`): an AppUserModelID for Store
    /// apps and most programs, a path otherwise.
    pub id: String,
    pub name: String,
    pub icon: Option<ImageId>,
}
