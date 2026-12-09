//! Reading settings Windows only exposes through the registry.

use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RegGetValueW,
};
use windows::core::PCWSTR;

/// A `DWORD` value under `HKEY_CURRENT_USER`, or `None` if it is missing or of another type.
pub fn user_dword(subkey: PCWSTR, value: PCWSTR) -> Option<u32> {
    let mut data = 0u32;
    let mut size = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            value,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(data)
}

/// A binary value under `HKEY_CURRENT_USER`, or `None` if it is missing or of another type.
pub fn user_binary(subkey: PCWSTR, value: PCWSTR) -> Option<Vec<u8>> {
    let read = |data: Option<*mut std::ffi::c_void>, size: &mut u32| unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            value,
            RRF_RT_REG_BINARY,
            None,
            data,
            Some(size),
        )
    };
    let mut size = 0u32;
    read(None, &mut size).ok().ok()?;
    let mut data = vec![0u8; size as usize];
    read(Some(data.as_mut_ptr().cast()), &mut size).ok().ok()?;
    data.truncate(size as usize);
    Some(data)
}
