//! Settings Windows only exposes through the registry.

use anyhow::Context;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD,
    RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, Param};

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
pub fn user_binary(
    subkey: impl Param<PCWSTR> + Copy,
    value: impl Param<PCWSTR> + Copy,
) -> Option<Vec<u8>> {
    user_bytes(subkey, value, RRF_RT_REG_BINARY)
}

/// A text value under `HKEY_CURRENT_USER`, or `None` if it is missing or of another type.
pub fn user_string(subkey: &HSTRING, value: &HSTRING) -> Option<String> {
    let bytes = user_bytes(subkey, value, RRF_RT_REG_SZ)?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .take_while(|unit| *unit != 0)
        .collect();
    Some(String::from_utf16_lossy(&units))
}

/// Writes a text value under `HKEY_CURRENT_USER`, and makes its key if it is missing.
pub fn set_user_string(subkey: &HSTRING, value: &HSTRING, text: &str) -> anyhow::Result<()> {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            subkey,
            value,
            REG_SZ.0,
            Some(units.as_ptr().cast()),
            size_of_val(units.as_slice()) as u32,
        )
    }
    .ok()
    .with_context(|| format!("writing {value} in {subkey}"))
}

/// Removes a value under `HKEY_CURRENT_USER`. One that is not there is fine.
pub fn delete_user_value(subkey: &HSTRING, value: &HSTRING) -> anyhow::Result<()> {
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, subkey, value) };
    if [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND].contains(&status) {
        return Ok(());
    }
    status
        .ok()
        .with_context(|| format!("removing {value} from {subkey}"))
}

fn user_bytes(
    subkey: impl Param<PCWSTR> + Copy,
    value: impl Param<PCWSTR> + Copy,
    kind: REG_ROUTINE_FLAGS,
) -> Option<Vec<u8>> {
    let read = |data: Option<*mut std::ffi::c_void>, size: &mut u32| unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            value,
            kind,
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
