//! A safe wrapper over the few Native Wifi calls WindUp needs.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::mpsc::Sender;

use windows::Win32::Foundation::{ERROR_INVALID_STATE, HANDLE, WIN32_ERROR};
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_SSID, L2_NOTIFICATION_DATA, WLAN_AVAILABLE_NETWORK_CONNECTED,
    WLAN_AVAILABLE_NETWORK_HAS_PROFILE, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES,
    WLAN_INTERFACE_INFO_LIST, WLAN_NOTIFICATION_SOURCE_ACM, WLAN_NOTIFICATION_SOURCE_MSM,
    WLAN_NOTIFICATION_SOURCE_NONE, WLAN_NOTIFICATION_SOURCES, WlanCloseHandle, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanQueryInterface,
    WlanRegisterNotification, wlan_interface_state_connected, wlan_intf_opcode_current_connection,
    wlan_notification_acm_connection_complete, wlan_notification_acm_disconnected,
    wlan_notification_acm_interface_arrival, wlan_notification_acm_interface_removal,
    wlan_notification_acm_scan_complete, wlan_notification_msm_connected,
    wlan_notification_msm_disconnected, wlan_notification_msm_radio_state_change,
    wlan_notification_msm_signal_quality_change,
};
use windows::core::GUID;

use super::Command;
use crate::model::{WifiConnection, WifiNetwork};

/// The API version of Windows Vista and later.
const CLIENT_VERSION: u32 = 2;

pub struct Client {
    handle: HANDLE,
    /// The context of the notification callback: it must outlive the registration.
    commands: *mut Sender<Command>,
}

impl Client {
    pub fn open(commands: Sender<Command>) -> windows::core::Result<Self> {
        let (mut negotiated, mut handle) = (0, HANDLE::default());
        check(unsafe { WlanOpenHandle(CLIENT_VERSION, None, &mut negotiated, &mut handle) })?;
        let client = Self {
            handle,
            commands: Box::into_raw(Box::new(commands)),
        };
        let sources = WLAN_NOTIFICATION_SOURCES(
            WLAN_NOTIFICATION_SOURCE_ACM.0 | WLAN_NOTIFICATION_SOURCE_MSM.0,
        );
        check(unsafe {
            WlanRegisterNotification(
                handle,
                sources,
                true,
                Some(notified),
                Some(client.commands as *const c_void),
                None,
                None,
            )
        })?;
        Ok(client)
    }

    pub fn interfaces(&self) -> windows::core::Result<Vec<GUID>> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        check(unsafe { WlanEnumInterfaces(self.handle, None, &mut list) })?;
        let list = Owned(list);
        let items = unsafe {
            std::slice::from_raw_parts(
                (*list.0).InterfaceInfo.as_ptr(),
                (*list.0).dwNumberOfItems as usize,
            )
        };
        Ok(items.iter().map(|info| info.InterfaceGuid).collect())
    }

    /// `None` when this adapter is not connected.
    pub fn connection(&self, interface: &GUID) -> windows::core::Result<Option<WifiConnection>> {
        let (mut size, mut data) = (0, null_mut());
        let code = unsafe {
            WlanQueryInterface(
                self.handle,
                interface,
                wlan_intf_opcode_current_connection,
                None,
                &mut size,
                &mut data,
                None,
            )
        };
        // What Windows answers for an adapter that is not connected.
        if code == ERROR_INVALID_STATE.0 {
            return Ok(None);
        }
        check(code)?;
        let data = Owned(data.cast::<WLAN_CONNECTION_ATTRIBUTES>());
        let attributes = unsafe { &*data.0 };
        if attributes.isState != wlan_interface_state_connected {
            return Ok(None);
        }
        let association = &attributes.wlanAssociationAttributes;
        Ok(Some(WifiConnection {
            ssid: ssid(&association.dot11Ssid),
            signal: percent(association.wlanSignalQuality),
        }))
    }

    /// From the last scan: this does not scan.
    pub fn networks(&self, interface: &GUID) -> windows::core::Result<Vec<WifiNetwork>> {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = null_mut();
        check(unsafe { WlanGetAvailableNetworkList(self.handle, interface, 0, None, &mut list) })?;
        let list = Owned(list);
        let items = unsafe {
            std::slice::from_raw_parts(
                (*list.0).Network.as_ptr(),
                (*list.0).dwNumberOfItems as usize,
            )
        };
        Ok(items
            .iter()
            .map(|network| WifiNetwork {
                ssid: ssid(&network.dot11Ssid),
                signal: percent(network.wlanSignalQuality),
                secured: network.bSecurityEnabled.as_bool(),
                known: network.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0,
                connected: network.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
            })
            .collect())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // Both wait for the callbacks still running, after which the context can go.
        unsafe {
            WlanRegisterNotification(
                self.handle,
                WLAN_NOTIFICATION_SOURCE_NONE,
                true,
                None,
                None,
                None,
                None,
            );
            WlanCloseHandle(self.handle, None);
            drop(Box::from_raw(self.commands));
        }
    }
}

/// Memory that Windows allocated for an answer.
struct Owned<T>(*mut T);

impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { WlanFreeMemory(self.0 as *const c_void) };
        }
    }
}

unsafe extern "system" fn notified(data: *mut L2_NOTIFICATION_DATA, context: *mut c_void) {
    let (Some(data), Some(commands)) = (unsafe { data.as_ref() }, unsafe {
        context.cast::<Sender<Command>>().as_ref()
    }) else {
        return;
    };
    if let Some(command) = command(data.NotificationSource, data.NotificationCode) {
        let _ = commands.send(command);
    }
}

fn command(source: WLAN_NOTIFICATION_SOURCES, code: u32) -> Option<Command> {
    let code = code as i32;
    if source == WLAN_NOTIFICATION_SOURCE_ACM {
        match code {
            c if c == wlan_notification_acm_scan_complete.0 => Some(Command::ScanCompleted),
            c if c == wlan_notification_acm_interface_arrival.0
                || c == wlan_notification_acm_interface_removal.0 =>
            {
                Some(Command::Refresh)
            }
            c if c == wlan_notification_acm_connection_complete.0
                || c == wlan_notification_acm_disconnected.0 =>
            {
                Some(Command::ConnectionChanged)
            }
            _ => None,
        }
    } else if source == WLAN_NOTIFICATION_SOURCE_MSM {
        match code {
            c if c == wlan_notification_msm_radio_state_change.0 => Some(Command::Refresh),
            c if c == wlan_notification_msm_connected.0
                || c == wlan_notification_msm_disconnected.0
                || c == wlan_notification_msm_signal_quality_change.0 =>
            {
                Some(Command::ConnectionChanged)
            }
            _ => None,
        }
    } else {
        None
    }
}

fn check(code: u32) -> windows::core::Result<()> {
    WIN32_ERROR(code).ok()
}

/// Windows gives the name as raw bytes: nearly always UTF-8, but not enforced.
fn ssid(raw: &DOT11_SSID) -> String {
    let length = (raw.uSSIDLength as usize).min(raw.ucSSID.len());
    String::from_utf8_lossy(&raw.ucSSID[..length]).into_owned()
}

fn percent(quality: u32) -> u8 {
    quality.min(100) as u8
}
