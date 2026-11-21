//! Plain values describing the system, as carried by events.

use std::fmt;

/// A rectangle in physical pixels, as Windows reports monitors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    /// The device name (`\\.\DISPLAY1`), stable while the monitor stays plugged in.
    pub name: String,
    pub bounds: PixelRect,
    /// The bounds minus the taskbar and other app bars.
    pub work_area: PixelRect,
    pub dpi: u32,
    pub primary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

/// Windows has separate light/dark settings for apps and for the shell (taskbar, Start).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub apps: Mode,
    pub system: Mode,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl fmt::Debug for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSource {
    Ac,
    Battery,
    /// Short-term power, such as a UPS.
    Ups,
}

/// A top-level window handle, kept as a number so the model stays free of Win32 types.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId(pub isize);

impl fmt::Debug for WindowId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "WindowId({:#x})", self.0)
    }
}

/// What is shown about a window when it appears or gets the focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub id: WindowId,
    pub title: String,
    /// The window class name, the most reliable way to recognize an application's windows.
    pub class: String,
}
