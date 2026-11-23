//! Notifications of other applications, as carried by events.

/// Windows' own id for a notification, unique while it stays in the notification center.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NotificationId(pub u32);

/// A toast an application showed, still in the notification center.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    pub id: NotificationId,
    /// The application's display name.
    pub app: String,
    /// The first line of the toast, empty when it has none.
    pub title: String,
    /// The other lines, joined by newlines.
    pub body: String,
}
