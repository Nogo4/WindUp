//! The windows and pinned applications a task list shows, as carried by events.

use super::{ImageId, WindowId};

/// A window of the Alt+Tab list: what a taskbar button stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub window: WindowId,
    pub title: String,
    pub app: AppId,
    /// The name the shell gives the application ("Google Chrome"), or its program's.
    pub app_name: String,
    /// The icon of the application the window belongs to.
    pub icon: Option<ImageId>,
    /// The device name of the monitor the window is mostly on, or was before being minimized.
    pub monitor: Option<String>,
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
    /// The application of a window, from what Windows tells about it. File Explorer windows
    /// carry no AppUserModelID, but the shell pins Explorer under its own.
    pub fn of_window(aumid: Option<String>, exe: Option<String>) -> Self {
        let explorer = exe.as_deref().is_some_and(|exe| {
            exe.to_ascii_lowercase()
                .ends_with(r":\windows\explorer.exe")
        });
        let aumid = match aumid {
            None if explorer => Some(EXPLORER.to_owned()),
            aumid => aumid,
        };
        Self { aumid, exe }
    }

    /// Whether a window of this application goes on the button of `pin`. As `same_app`, and
    /// also when the pin starts a launcher that runs the real program from its own folder:
    /// Discord's shortcut starts `Discord\Update.exe`, whose windows belong to
    /// `Discord\app-1.0.9272\Discord.exe`. Windows knows through an AppUserModelID the program
    /// sets on its process, which cannot be read from outside.
    pub fn belongs_to(&self, pin: &AppId) -> bool {
        if self.aumid.is_some() && pin.aumid.is_some() {
            return self.same_app(pin);
        }
        self.same_app(pin)
            || matches!(
                (&pin.exe, &self.exe),
                (Some(launcher), Some(exe)) if launched_from(launcher, exe)
            )
    }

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

/// The AppUserModelID the shell gives File Explorer.
const EXPLORER: &str = "Microsoft.Windows.Explorer";

/// Whether `exe` is in the folder of `launcher`, or below it. Never for the folders many
/// programs share (Windows, Program Files...), where it would join unrelated programs.
fn launched_from(launcher: &str, exe: &str) -> bool {
    const SHARED: [&str; 11] = [
        "windows",
        "system32",
        "syswow64",
        "program files",
        "program files (x86)",
        "programs",
        "appdata",
        "local",
        "roaming",
        "bin",
        "windowsapps",
    ];
    let (launcher, exe) = (launcher.to_ascii_lowercase(), exe.to_ascii_lowercase());
    let Some((folder, _)) = launcher.rsplit_once('\\') else {
        return false;
    };
    let parts: Vec<&str> = folder.split('\\').collect();
    // `C:\Tools` is too close to the root to belong to one program.
    let shared = parts.len() < 3
        || parts[1] == "windows"
        || parts.last().is_some_and(|last| SHARED.contains(last));
    !shared && exe.starts_with(&format!("{folder}\\"))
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
    fn windows_go_to_the_pin_of_their_launcher() {
        let local = r"C:\Users\me\AppData\Local";
        let discord = id(
            Some("com.squirrel.Discord.Discord"),
            Some(&format!(r"{local}\Discord\Update.exe")),
        );
        let window = id(
            None,
            Some(&format!(r"{local}\Discord\app-1.0.9272\Discord.exe")),
        );
        assert!(window.belongs_to(&discord));
        // Shared folders join nothing.
        let notepad = id(None, Some(r"C:\Windows\notepad.exe"));
        assert!(!id(None, Some(r"C:\Windows\explorer.exe")).belongs_to(&notepad));
        let tool = id(None, Some(r"C:\Program Files\tool.exe"));
        assert!(!id(None, Some(r"C:\Program Files\Other\other.exe")).belongs_to(&tool));
        let launcher = id(None, Some(&format!(r"{local}\launcher.exe")));
        assert!(!window.belongs_to(&launcher));
        // Two AppUserModelIDs decide alone.
        let other = id(
            Some("Other"),
            Some(&format!(r"{local}\Discord\x\other.exe")),
        );
        assert!(!other.belongs_to(&discord));
    }

    #[test]
    fn explorer_windows_get_the_explorer_id() {
        let window = AppId::of_window(None, Some(r"C:\Windows\explorer.exe".into()));
        assert!(window.belongs_to(&id(Some("Microsoft.Windows.Explorer"), None)));
        let chrome = AppId::of_window(None, Some(r"C:\Chrome\chrome.exe".into()));
        assert_eq!(chrome.aumid, None);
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
