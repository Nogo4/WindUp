//! The TOML config. Pure: reading the file is the only I/O, everything else is unit-tested.

mod bar;
mod binds;
mod cards;
mod click;
mod clock;
mod hide;
mod launcher;
mod layout;
pub mod load;
mod monitors;
mod notifications;
mod opening;
mod paint;
mod paths;
mod shortcuts;
mod theme;
mod time_format;
mod validate;
mod wallpapers;
mod widgets;
mod workspaces;

use serde::Deserialize;

pub use bar::{
    AutohideConfig, BarConfig, FontOverride, HideMode, Indicator, MenuConfig, ModuleKind,
    MultiWindow, StackClick, StyleOverride, TaskWindows, TasksConfig, TooltipConfig,
    WorkspacesModuleConfig,
};
pub use binds::{Bind, BindAction};
pub use cards::{BlockConfig, BlockLength, CardConfig, Layout, Place, When};
pub use click::ClickAction;
pub use clock::{ClockConfig, FontConfig};
pub use hide::HideConfig;
pub use launcher::LauncherConfig;
pub use layout::{Edge, EdgeAlign, Length, Position, Sides, Span, Width};
pub use load::load;
pub use monitors::Monitors;
pub use notifications::NotificationsConfig;
pub use opening::{OpenState, WindowsConfig};
pub use paths::default_path;
pub use shortcuts::ShortcutsConfig;
pub use time_format::TimeFormat;
pub use wallpapers::{WallpaperConfig, wallpaper_for};
pub use widgets::{
    Align, GaugeConfig, MONTHS, Piece, Sample, Style, Units, WEEKDAYS, WidgetConfig, WidgetKind,
    default_label, parse_format, parse_format_with,
};
pub use workspaces::{SwitchStyle, WorkspacesConfig};

/// One field per component: a component exists only if its section is in the file.
#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub bar: Option<BarConfig>,
    pub clock: Option<ClockConfig>,
    pub notifications: Option<NotificationsConfig>,
    pub launcher: Option<LauncherConfig>,
    pub hide: Option<HideConfig>,
    pub shortcuts: Option<ShortcutsConfig>,
    pub workspaces: Option<WorkspacesConfig>,
    pub windows: Option<WindowsConfig>,
    /// `[[binds]]`: not a component, so a list rather than an optional section.
    #[serde(default)]
    pub binds: Vec<Bind>,
    /// `[[widgets]]`: as many as wanted, each a component of its own.
    #[serde(default)]
    pub widgets: Vec<WidgetConfig>,
    /// `[[cards]]`: free layouts, each a component of its own.
    #[serde(default)]
    pub cards: Vec<CardConfig>,
    /// `[[wallpapers]]`: the last one naming a monitor is the one it gets.
    #[serde(default)]
    pub wallpapers: Vec<WallpaperConfig>,
}
