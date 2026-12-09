//! What the shell knows about applications: the Windows taskbar's pins, names and icons. Runs
//! on the tasks thread, which has joined a single-threaded apartment as the shell wants.

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    IShellItem, IShellLinkW, SHCreateItemFromIDList, SHCreateItemFromParsingName, SIGDN,
    SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, ShellLink,
};
use windows::core::{HSTRING, Interface, w};

use super::pins::{self, Entry};
use crate::model::{ImageId, ImageStore};
use crate::platform::{registry, window};
use crate::sources::icon::Encoder;

/// The applications pinned to the Windows taskbar, in its order. Entries the shell cannot
/// read any more (an uninstalled application) are left out.
pub fn windows_pins() -> Vec<Entry> {
    let Some(blob) = registry::user_binary(
        w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband"),
        w!("Favorites"),
    ) else {
        log::info!("tasks: no pins in the Windows taskbar");
        return Vec::new();
    };
    pins::favorites(&blob)
        .into_iter()
        .filter_map(|list| {
            // SAFETY: the bytes are a whole item ID list, ending with its zero terminator.
            let item: IShellItem =
                unsafe { SHCreateItemFromIDList(list.as_ptr().cast::<ITEMIDLIST>()) }
                    .inspect_err(|e| log::debug!("tasks: pinned item: {e}"))
                    .ok()?;
            entry(&item)
        })
        .collect()
}

/// A shortcut, a program, or an entry of the Applications folder (Store apps).
fn entry(item: &IShellItem) -> Option<Entry> {
    let name = display_name(item, SIGDN_NORMALDISPLAY).ok()?;
    if let Ok(path) = display_name(item, SIGDN_FILESYSPATH) {
        let (aumid, exe) = if path.to_ascii_lowercase().ends_with(".lnk") {
            shortcut(&path)
        } else {
            (None, Some(path.clone()))
        };
        return Some(Entry {
            name,
            launch: path,
            aumid,
            exe,
        });
    }
    let aumid = display_name(item, SIGDN_PARENTRELATIVEPARSING).ok()?;
    Some(Entry {
        name,
        launch: format!(r"shell:AppsFolder\{aumid}"),
        aumid: Some(aumid),
        exe: None,
    })
}

/// The AppUserModelID a shortcut gives the program it starts, and the program.
fn shortcut(path: &str) -> (Option<String>, Option<String>) {
    let read = || -> windows::core::Result<(Option<String>, Option<String>)> {
        let link: IShellLinkW =
            unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
        unsafe {
            link.cast::<IPersistFile>()?
                .Load(&HSTRING::from(path), STGM_READ)?
        };
        let mut target = [0u16; 1024];
        unsafe { link.GetPath(&mut target, std::ptr::null_mut(), 0)? };
        let len = target.iter().position(|&c| c == 0).unwrap_or(target.len());
        let exe = String::from_utf16_lossy(&target[..len]);
        let aumid = unsafe {
            link.cast::<IPropertyStore>()?
                .GetValue(&window::APP_USER_MODEL_ID)
        }
        .map(|value| value.to_string())
        .ok();
        Ok((
            aumid.filter(|a| !a.is_empty()),
            (!exe.is_empty()).then_some(exe),
        ))
    };
    read()
        .inspect_err(|e| log::debug!("tasks: shortcut {path}: {e}"))
        .unwrap_or_default()
}

/// The shell's item for a path, a shortcut or `shell:AppsFolder\<AUMID>`.
fn item(target: &str) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(target), None) }
        .inspect_err(|e| log::debug!("tasks: {target}: {e}"))
        .ok()
}

/// The name the shell shows for it: "Google Chrome", "Spotify".
pub fn name(target: &str) -> Option<String> {
    display_name(&item(target)?, SIGDN_NORMALDISPLAY).ok()
}

/// Its icon, added to the store.
pub fn icon(encoder: &Encoder, images: &ImageStore, target: &str) -> Option<ImageId> {
    let icon = encoder
        .icon(&item(target)?)
        .inspect_err(|e| log::debug!("tasks: icon of {target}: {e}"))
        .ok()?;
    Some(images.add(icon))
}

fn display_name(item: &IShellItem, kind: SIGDN) -> windows::core::Result<String> {
    unsafe {
        let name = item.GetDisplayName(kind)?;
        let text = name.to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
        text.map_err(|_| windows::core::Error::empty())
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    /// Reads this machine's taskbar pins: run by hand with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn prints_the_windows_pins() {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
        for entry in super::windows_pins() {
            println!("{entry:?}");
        }
    }
}
