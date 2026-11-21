//! Drives and devices plugged or unplugged (`WM_DEVICECHANGE`).
//!
//! Volume arrivals and removals are broadcast to every top-level window without registering.
//! Other devices only come as `DBT_DEVNODES_CHANGED`, which says nothing about the device:
//! knowing which one needs `RegisterDeviceNotification`, left for when a component wants it.

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVNODES_CHANGED, DBT_DEVTYP_VOLUME,
    DEV_BROADCAST_HDR, DEV_BROADCAST_VOLUME,
};

use crate::model::Event;

pub fn translate(wparam: WPARAM, lparam: LPARAM) -> Vec<Event> {
    let added = match wparam.0 as u32 {
        DBT_DEVNODES_CHANGED => return vec![Event::DevicesChanged],
        DBT_DEVICEARRIVAL => true,
        DBT_DEVICEREMOVECOMPLETE => false,
        _ => return Vec::new(),
    };
    if lparam.0 == 0 {
        return Vec::new();
    }
    // SAFETY: for arrivals and removals, lParam points to a header whose type tells the full
    // structure, valid while the message is handled.
    let header = unsafe { &*(lparam.0 as *const DEV_BROADCAST_HDR) };
    if header.dbch_devicetype != DBT_DEVTYP_VOLUME {
        return Vec::new();
    }
    let volume = unsafe { &*(lparam.0 as *const DEV_BROADCAST_VOLUME) };
    drive_letters(volume.dbcv_unitmask)
        .map(|letter| {
            if added {
                Event::DriveAdded(letter)
            } else {
                Event::DriveRemoved(letter)
            }
        })
        .collect()
}

/// Bit 0 is drive A, bit 1 drive B, and so on.
fn drive_letters(mask: u32) -> impl Iterator<Item = char> {
    (0..26u8)
        .filter(move |bit| mask & (1 << bit) != 0)
        .map(|bit| (b'A' + bit) as char)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_drive_mask() {
        assert_eq!(drive_letters(0b1_0000_0101).collect::<String>(), "ACI");
        assert_eq!(drive_letters(0).count(), 0);
    }
}
