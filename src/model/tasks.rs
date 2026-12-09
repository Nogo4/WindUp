//! The windows and pinned applications a task list shows, as carried by events.

use super::{ImageId, WindowId};

/// A window of the Alt+Tab list: what a taskbar button stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub window: WindowId,
    pub title: String,
    pub app: AppId,
    /// The icon of the application the window belongs to.
    pub icon: Option<ImageId>,
}

/// An application pinned to the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub name: String,
    /// What is opened to start it: a shortcut, a program or `shell:AppsFolder\<AUMID>`.
    pub launch: String,
    pub app: AppId,
    pub icon: Option<ImageId>,
}

/// What tells which application a window or a pin belongs to. Either can be unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppId {
    /// The AppUserModelID Windows groups taskbar buttons by: set by Store apps and by many
    /// programs (`Chrome`, `com.squirrel.Discord.Discord`).
    pub aumid: Option<String>,
    /// The program's full path.
    pub exe: Option<String>,
}

impl AppId {
    /// Whether both stand for the same application. The AUMID decides when both have one:
    /// several applications can share an executable (Store apps share their frame host). The
    /// path decides otherwise. Windows compares both without regard to case.
    pub fn same_app(&self, other: &AppId) -> bool {
        let equal = |a: &Option<String>, b: &Option<String>| match (a, b) {
            (Some(a), Some(b)) => Some(a.eq_ignore_ascii_case(b)),
            _ => None,
        };
        equal(&self.aumid, &other.aumid)
            .or_else(|| equal(&self.exe, &other.exe))
            .unwrap_or(false)
    }

    /// What to open to start the application: Store applications run inside a host process
    /// (or from a protected folder), so their own entry in the Applications folder is opened
    /// rather than the program.
    pub fn launch_target(&self) -> Option<String> {
        match (&self.aumid, &self.exe) {
            (Some(aumid), None) => Some(format!(r"shell:AppsFolder\{aumid}")),
            (Some(aumid), Some(exe)) if is_packaged(exe) => {
                Some(format!(r"shell:AppsFolder\{aumid}"))
            }
            (_, Some(exe)) => Some(exe.clone()),
            (None, None) => None,
        }
    }
}

/// Store applications live in a protected folder, or run inside the frame host.
fn is_packaged(exe: &str) -> bool {
    let exe = exe.to_ascii_lowercase();
    exe.contains(r"\windowsapps\") || exe.ends_with(r"\applicationframehost.exe")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(aumid: Option<&str>, exe: Option<&str>) -> AppId {
        AppId {
            aumid: aumid.map(String::from),
            exe: exe.map(String::from),
        }
    }

    #[test]
    fn aumid_decides_then_path() {
        let chrome = id(Some("Chrome"), Some(r"C:\Chrome\chrome.exe"));
        assert!(chrome.same_app(&id(Some("chrome"), None)));
        assert!(chrome.same_app(&id(None, Some(r"c:\chrome\CHROME.EXE"))));
        // Two Store apps in the same frame host are different applications.
        let host = r"C:\Windows\System32\ApplicationFrameHost.exe";
        assert!(!id(Some("A!App"), Some(host)).same_app(&id(Some("B!App"), Some(host))));
        // Nothing known: never the same.
        assert!(!AppId::default().same_app(&AppId::default()));
    }

    #[test]
    fn store_apps_open_from_the_applications_folder() {
        let spotify = r"shell:AppsFolder\Spotify!App";
        let host = r"C:\Windows\System32\ApplicationFrameHost.exe";
        assert_eq!(
            id(Some("Spotify!App"), Some(host)).launch_target().unwrap(),
            spotify
        );
        let packaged = r"C:\Program Files\WindowsApps\Spotify_1.0_x64\Spotify.exe";
        assert_eq!(
            id(Some("Spotify!App"), Some(packaged))
                .launch_target()
                .unwrap(),
            spotify
        );
        assert_eq!(
            id(Some("Spotify!App"), None).launch_target().unwrap(),
            spotify
        );
        let chrome = r"C:\Program Files\Google\Chrome\chrome.exe";
        assert_eq!(
            id(Some("Chrome"), Some(chrome)).launch_target().unwrap(),
            chrome
        );
        assert_eq!(AppId::default().launch_target(), None);
    }
}
