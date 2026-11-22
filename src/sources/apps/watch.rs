//! What tells that the list may have changed: the Start menu folders, where installers put the
//! shortcuts of classic programs, and the package catalog for Store apps.

use std::sync::Arc;

use windows::ApplicationModel::{
    PackageCatalog, PackageInstallingEventArgs, PackageUninstallingEventArgs,
    PackageUpdatingEventArgs,
};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Programs, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::{GUID, PCWSTR};

/// An auto-reset event: any thread can set it, the apps thread waits on it.
pub struct Signal(HANDLE);

// An event handle can be used from any thread.
unsafe impl Send for Signal {}
unsafe impl Sync for Signal {}

impl Signal {
    pub fn new() -> windows::core::Result<Self> {
        Ok(Self(unsafe {
            CreateEventW(None, false, false, PCWSTR::null())?
        }))
    }

    pub fn handle(&self) -> HANDLE {
        self.0
    }

    pub fn set(&self) {
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for Signal {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The user's and everyone's Start menu programs folders, subfolders included.
pub struct StartMenu {
    handles: Vec<HANDLE>,
}

impl StartMenu {
    pub fn attach() -> Self {
        let handles = [FOLDERID_Programs, FOLDERID_CommonPrograms]
            .iter()
            .filter_map(|folder| {
                watch_folder(folder)
                    .inspect_err(|e| log::warn!("apps: start menu folder: {e}"))
                    .ok()
            })
            .collect();
        Self { handles }
    }

    pub fn handles(&self) -> &[HANDLE] {
        &self.handles
    }

    /// After a change was reported on `handles()[index]`: without this, it stays signaled.
    pub fn rearm(&self, index: usize) {
        if let Some(handle) = self.handles.get(index) {
            let _ = unsafe { FindNextChangeNotification(*handle) };
        }
    }
}

impl Drop for StartMenu {
    fn drop(&mut self) {
        for handle in &self.handles {
            let _ = unsafe { FindCloseChangeNotification(*handle) };
        }
    }
}

fn watch_folder(folder: &GUID) -> windows::core::Result<HANDLE> {
    unsafe {
        let path = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None)?;
        let handle = FindFirstChangeNotificationW(
            PCWSTR(path.0),
            true,
            FILE_NOTIFY_CHANGE_FILE_NAME
                | FILE_NOTIFY_CHANGE_DIR_NAME
                | FILE_NOTIFY_CHANGE_LAST_WRITE,
        );
        CoTaskMemFree(Some(path.0 as *const _));
        handle
    }
}

/// Store apps being installed, updated or removed. Windows reports their progress: only the
/// end matters.
pub struct Packages {
    catalog: PackageCatalog,
    tokens: [i64; 3],
}

impl Packages {
    pub fn attach(changed: Arc<Signal>) -> windows::core::Result<Self> {
        let catalog = PackageCatalog::OpenForCurrentUser()?;
        let installing = {
            let changed = changed.clone();
            TypedEventHandler::<PackageCatalog, PackageInstallingEventArgs>::new(move |_, args| {
                if let Some(args) = args.as_ref()
                    && args.IsComplete()?
                {
                    changed.set();
                }
                Ok(())
            })
        };
        let updating = {
            let changed = changed.clone();
            TypedEventHandler::<PackageCatalog, PackageUpdatingEventArgs>::new(move |_, args| {
                if let Some(args) = args.as_ref()
                    && args.IsComplete()?
                {
                    changed.set();
                }
                Ok(())
            })
        };
        let uninstalling = TypedEventHandler::<PackageCatalog, PackageUninstallingEventArgs>::new(
            move |_, args| {
                if let Some(args) = args.as_ref()
                    && args.IsComplete()?
                {
                    changed.set();
                }
                Ok(())
            },
        );
        let tokens = [
            catalog.PackageInstalling(&installing)?,
            catalog.PackageUpdating(&updating)?,
            catalog.PackageUninstalling(&uninstalling)?,
        ];
        Ok(Self { catalog, tokens })
    }
}

impl Drop for Packages {
    fn drop(&mut self) {
        let [installing, updating, uninstalling] = self.tokens;
        let _ = self.catalog.RemovePackageInstalling(installing);
        let _ = self.catalog.RemovePackageUpdating(updating);
        let _ = self.catalog.RemovePackageUninstalling(uninstalling);
    }
}
