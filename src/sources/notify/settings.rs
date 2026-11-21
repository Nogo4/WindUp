//! Monitors, wallpaper, theme and accent color.
//!
//! Windows announces these changes with several broadcasts (`WM_SETTINGCHANGE` with various
//! parameters, `WM_DISPLAYCHANGE`, `WM_DWMCOLORIZATIONCOLORCHANGED`...), often more than once
//! per change and not always with the parameter one would expect. Rather than decoding each one,
//! we read everything again on any of them and only report what actually changed.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::Foundation::MAX_PATH;
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::w;

use crate::model::{Event, Mode, Monitor, Rgb, Theme};
use crate::platform::{display, registry};

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub displays: Vec<Monitor>,
    pub wallpaper: Option<PathBuf>,
    pub theme: Theme,
    /// `None` if Windows has not stored one (never personalized).
    pub accent: Option<Rgb>,
}

impl Settings {
    pub fn read() -> Self {
        Self {
            displays: display::monitors(),
            wallpaper: wallpaper(),
            theme: theme(),
            accent: registry::user_dword(w!(r"Software\Microsoft\Windows\DWM"), w!("AccentColor"))
                .map(rgb_from_abgr),
        }
    }
}

/// The events turning `previous` into `current`. With no previous reading, everything is new.
pub fn changes(previous: Option<&Settings>, current: &Settings) -> Vec<Event> {
    let mut events = Vec::new();
    if previous.map(|p| &p.displays) != Some(&current.displays) {
        events.push(Event::Displays(current.displays.clone()));
    }
    if previous.map(|p| &p.wallpaper) != Some(&current.wallpaper) {
        events.push(Event::Wallpaper(current.wallpaper.clone()));
    }
    if previous.map(|p| p.theme) != Some(current.theme) {
        events.push(Event::Theme(current.theme));
    }
    if let Some(accent) = current.accent
        && previous.and_then(|p| p.accent) != Some(accent)
    {
        events.push(Event::Accent(accent));
    }
    events
}

fn wallpaper() -> Option<PathBuf> {
    let mut path = [0u16; MAX_PATH as usize];
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path.len() as u32,
            Some(path.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if let Err(e) = read {
        log::warn!("reading the wallpaper path: {e}");
        return None;
    }
    let len = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    // An empty path means a plain color background.
    (len > 0).then(|| PathBuf::from(OsString::from_wide(&path[..len])))
}

fn theme() -> Theme {
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    Theme {
        apps: mode(registry::user_dword(key, w!("AppsUseLightTheme"))),
        system: mode(registry::user_dword(key, w!("SystemUsesLightTheme"))),
    }
}

/// The values are missing until the user first changes the theme: Windows is light by default.
fn mode(uses_light: Option<u32>) -> Mode {
    match uses_light {
        Some(0) => Mode::Dark,
        _ => Mode::Light,
    }
}

/// The registry stores the accent as `0xAABBGGRR`.
fn rgb_from_abgr(value: u32) -> Rgb {
    let [r, g, b, _] = value.to_le_bytes();
    Rgb { r, g, b }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            displays: Vec::new(),
            wallpaper: None,
            theme: Theme {
                apps: Mode::Light,
                system: Mode::Dark,
            },
            accent: Some(Rgb { r: 1, g: 2, b: 3 }),
        }
    }

    #[test]
    fn first_reading_reports_everything() {
        assert_eq!(changes(None, &settings()).len(), 4);
    }

    #[test]
    fn reports_only_what_changed() {
        let before = settings();
        assert_eq!(changes(Some(&before), &before), []);

        let mut after = before.clone();
        after.theme.apps = Mode::Dark;
        assert_eq!(
            changes(Some(&before), &after),
            [Event::Theme(Theme {
                apps: Mode::Dark,
                system: Mode::Dark
            })]
        );
    }

    #[test]
    fn missing_accent_is_not_reported() {
        let mut current = settings();
        current.accent = None;
        assert!(
            !changes(None, &current)
                .iter()
                .any(|e| matches!(e, Event::Accent(_)))
        );
    }

    #[test]
    fn decodes_registry_values() {
        assert_eq!(
            rgb_from_abgr(0xff_30_20_10),
            Rgb {
                r: 0x10,
                g: 0x20,
                b: 0x30
            }
        );
        assert_eq!(mode(Some(0)), Mode::Dark);
        assert_eq!(mode(Some(1)), Mode::Light);
        assert_eq!(mode(None), Mode::Light);
    }
}
