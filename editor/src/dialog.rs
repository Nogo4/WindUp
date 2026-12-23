//! The file dialog of Windows: the page cannot know the path of a file.

use std::path::PathBuf;

use windows::Win32::Foundation::ERROR_CANCELLED;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::w;

/// Asks for a picture. `None` if the user gives up. The thread must have joined COM.
pub fn pick_picture() -> windows::core::Result<Option<PathBuf>> {
    let pictures = [COMDLG_FILTERSPEC {
        pszName: w!("Pictures"),
        pszSpec: w!("*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.tif;*.tiff;*.webp"),
    }];
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(w!("Choose a wallpaper"))?;
        dialog.SetFileTypes(&pictures)?;
        // The user has just clicked in the editor: its window is the one in front.
        if let Err(e) = dialog.Show(Some(GetForegroundWindow())) {
            return match e.code() == ERROR_CANCELLED.to_hresult() {
                true => Ok(None),
                false => Err(e),
            };
        }
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(Some(PathBuf::from(path?)))
    }
}
