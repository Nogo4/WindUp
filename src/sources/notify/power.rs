//! Power source, battery level, battery saver, sleep and wake (`WM_POWERBROADCAST`).

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Power::{
    HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification,
    UnregisterPowerSettingNotification,
};
use windows::Win32::System::SystemServices::{
    GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING, GUID_POWER_SAVING_STATUS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DEVICE_NOTIFY_WINDOW_HANDLE, PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE,
};
use windows::core::GUID;

use crate::model::{Event, PowerSource};

const SETTINGS: [GUID; 3] = [
    GUID_ACDC_POWER_SOURCE,
    GUID_BATTERY_PERCENTAGE_REMAINING,
    GUID_POWER_SAVING_STATUS,
];

/// The power settings this window is notified about. Windows sends each current value right
/// after registering, so the state starts complete without reading anything ourselves.
pub struct PowerNotifications(Vec<HPOWERNOTIFY>);

impl PowerNotifications {
    pub fn register(hwnd: HWND) -> Self {
        let handles = SETTINGS
            .iter()
            .filter_map(|guid| {
                let registered = unsafe {
                    RegisterPowerSettingNotification(
                        HANDLE(hwnd.0),
                        guid,
                        DEVICE_NOTIFY_WINDOW_HANDLE,
                    )
                };
                registered
                    .inspect_err(|e| log::error!("RegisterPowerSettingNotification({guid:?}): {e}"))
                    .ok()
            })
            .collect();
        Self(handles)
    }
}

impl Drop for PowerNotifications {
    fn drop(&mut self) {
        for &handle in &self.0 {
            let _ = unsafe { UnregisterPowerSettingNotification(handle) };
        }
    }
}

pub fn translate(wparam: WPARAM, lparam: LPARAM) -> Option<Event> {
    match wparam.0 as u32 {
        PBT_APMSUSPEND => Some(Event::Suspend),
        // Sent on every wake, whether or not the user is there. `PBT_APMRESUMESUSPEND` only
        // follows when the wake was caused by the user.
        PBT_APMRESUMEAUTOMATIC => Some(Event::Resume),
        PBT_POWERSETTINGCHANGE => {
            // SAFETY: for this event, lParam points to a POWERBROADCAST_SETTING followed by
            // `DataLength` bytes of data, valid while the message is handled.
            let setting = unsafe { &*(lparam.0 as *const POWERBROADCAST_SETTING) };
            if setting.DataLength < 4 {
                return None;
            }
            let value = unsafe { std::ptr::read_unaligned(setting.Data.as_ptr().cast::<u32>()) };
            setting_changed(setting.PowerSetting, value)
        }
        _ => None,
    }
}

fn setting_changed(setting: GUID, value: u32) -> Option<Event> {
    match setting {
        GUID_ACDC_POWER_SOURCE => Some(Event::PowerSource(match value {
            0 => PowerSource::Ac,
            1 => PowerSource::Battery,
            _ => PowerSource::Ups,
        })),
        GUID_BATTERY_PERCENTAGE_REMAINING => Some(Event::Battery(value.min(100) as u8)),
        GUID_POWER_SAVING_STATUS => Some(Event::BatterySaver(value != 0)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_power_settings() {
        assert_eq!(
            setting_changed(GUID_ACDC_POWER_SOURCE, 1),
            Some(Event::PowerSource(PowerSource::Battery))
        );
        assert_eq!(
            setting_changed(GUID_BATTERY_PERCENTAGE_REMAINING, 42),
            Some(Event::Battery(42))
        );
        assert_eq!(
            setting_changed(GUID_POWER_SAVING_STATUS, 1),
            Some(Event::BatterySaver(true))
        );
        assert_eq!(setting_changed(GUID::zeroed(), 1), None);
    }
}
