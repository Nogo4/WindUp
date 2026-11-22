//! Readings that need no previous value: memory, disks, idle time, keyboard layout.

use windows::Win32::Globalization::LCIDToLocaleName;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::SystemInformation::{
    GetTickCount, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::SystemServices::LOCALE_NAME_MAX_LENGTH;
use windows::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetLastInputInfo, LASTINPUTINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::HSTRING;

use crate::model::{Disk, KeyboardLayout, Memory};

const MIB: u64 = 1024 * 1024;

pub fn memory() -> Option<Memory> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if let Err(e) = unsafe { GlobalMemoryStatusEx(&mut status) } {
        log::warn!("GlobalMemoryStatusEx: {e}");
        return None;
    }
    Some(Memory {
        used_mib: (status.ullTotalPhys - status.ullAvailPhys) / MIB,
        total_mib: status.ullTotalPhys / MIB,
    })
}

/// Fixed and removable drives only: asking a disconnected network drive can block for seconds,
/// and this runs on the loop thread.
pub fn disks() -> Vec<Disk> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|bit| mask & (1 << bit) != 0)
        .filter_map(|bit| {
            let letter = (b'A' + bit) as char;
            let root = HSTRING::from(format!("{letter}:\\"));
            let kind = unsafe { GetDriveTypeW(&root) };
            if kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE {
                return None;
            }
            let (mut free, mut total) = (0u64, 0u64);
            // Fails for a card reader with no card in it: not a disk to show.
            unsafe { GetDiskFreeSpaceExW(&root, Some(&mut free), Some(&mut total), None) }.ok()?;
            Some(Disk {
                letter,
                free_mib: free / MIB,
                total_mib: total / MIB,
            })
        })
        .collect()
}

pub fn idle_seconds() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
        return None;
    }
    // Both are tick counts that wrap after 49 days: the difference stays right across a wrap.
    Some(unsafe { GetTickCount() }.wrapping_sub(info.dwTime) / 1000)
}

/// `None` while no window has the focus.
pub fn keyboard_layout() -> Option<KeyboardLayout> {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    let thread = unsafe { GetWindowThreadProcessId(window, None) };
    let layout = unsafe { GetKeyboardLayout(thread) }.0 as usize as u32;
    // The low word is the language; the high word tells layouts of one language apart.
    let mut name = [0u16; LOCALE_NAME_MAX_LENGTH as usize];
    let len = unsafe { LCIDToLocaleName(layout & 0xffff, Some(&mut name), 0) };
    // The length counts the terminating null; 0 means the language has no name.
    let language = String::from_utf16_lossy(&name[..(len.max(1) - 1) as usize]);
    Some(KeyboardLayout {
        language,
        id: layout,
    })
}
