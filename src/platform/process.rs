//! Reading information about other processes.

use std::path::Path;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

/// The full path of the executable, or `None` if the process is gone or protected. The
/// limited access right is granted even for most elevated processes.
pub fn exe_path(pid: u32) -> Option<String> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    let read = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        )
    };
    let _ = unsafe { CloseHandle(process) };
    read.ok()?;
    Some(String::from_utf16_lossy(&path[..len as usize]))
}

/// The executable name without extension (`spotify`).
pub fn exe_name(pid: u32) -> Option<String> {
    let path = exe_path(pid)?;
    Some(Path::new(&path).file_stem()?.to_string_lossy().into_owned())
}

/// Starts a program, the way a double click in Explorer would.
///
/// On a thread of its own: `ShellExecuteW` runs a message loop of its own while it works,
/// which takes the loop thread's thread messages and drops them. On the loop thread, it ate
/// the event queue's wake-up: no key, window or task event was handled again after a launch
/// from the bar.
pub fn launch(path: &str) {
    let path = path.to_owned();
    let spawned = std::thread::Builder::new()
        .name("launch".into())
        .spawn(move || launch_here(&path));
    if let Err(e) = spawned {
        log::warn!("launching: {e}");
    }
}

fn launch_here(path: &str) {
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{HSTRING, w};

    // ShellExecute may hand the work to a shell extension, which needs COM (single-threaded).
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(path),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // Values above 32 mean success.
    if result.0 as isize <= 32 {
        log::warn!("launching {path}: error {}", result.0 as isize);
    }
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
}
