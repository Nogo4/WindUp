//! The wallpaper of each monitor, changed while WindUp runs and put back when it stops.
//!
//! Unlike the taskbar, this is a Windows setting: it outlives WindUp. What was there is written
//! down before each change, so that a WindUp that was killed puts it back at its next start.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::Win32::UI::Shell::{DSS_SLIDESHOW, DesktopWallpaper, IDesktopWallpaper};
use windows::core::{HSTRING, PWSTR};

use super::display;
use crate::config::{WallpaperConfig, wallpaper_for};
use crate::model::{Event, Monitor, PixelRect};

/// Sets the wallpapers on creation, and puts the previous ones back when dropped.
///
/// On a thread of its own: Windows takes a while to change a wallpaper and tells every window
/// about it, which would hold up the message loop, and the keyboard hook with it.
pub struct Wallpapers {
    /// Left to right. `None` once stopping.
    monitors: Option<Sender<Vec<Monitor>>>,
    thread: Option<JoinHandle<()>>,
}

impl Wallpapers {
    /// Relative paths start from `folder`. `None` if there is nothing to set, nor to put back
    /// after a crash.
    pub fn start(
        config: Vec<WallpaperConfig>,
        folder: PathBuf,
        monitors: Vec<Monitor>,
    ) -> Option<Self> {
        let Some(record) = record_path() else {
            if !config.is_empty() {
                log::error!("wallpapers: no LOCALAPPDATA to write the previous ones down");
            }
            return None;
        };
        if config.is_empty() && !record.exists() {
            return None;
        }
        let (sender, receiver) = channel();
        let _ = sender.send(monitors);
        let thread = std::thread::Builder::new()
            .name("wallpapers".into())
            .spawn(move || {
                if let Err(e) = run(&config, &folder, record, receiver) {
                    log::error!("wallpapers: {e:#}");
                }
            })
            .inspect_err(|e| log::error!("wallpapers: {e}"))
            .ok()?;
        Some(Self {
            monitors: Some(sender),
            thread: Some(thread),
        })
    }

    pub fn on_event(&self, event: &Event) {
        if let (Event::Displays(monitors), Some(sender)) = (event, &self.monitors)
            // None at all is a passing state (the screens go to sleep, the session is locked).
            && !monitors.is_empty()
        {
            let mut monitors = monitors.clone();
            display::sort_left_to_right(&mut monitors);
            let _ = sender.send(monitors);
        }
    }
}

impl Drop for Wallpapers {
    fn drop(&mut self) {
        // Closing the channel is what tells the thread to put everything back.
        self.monitors = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(
    config: &[WallpaperConfig],
    folder: &Path,
    record: PathBuf,
    monitors: Receiver<Vec<Monitor>>,
) -> anyhow::Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    let result = Shell::connect().and_then(|shell| {
        let mut changer = Changer::new(shell, record)?;
        for monitors in monitors {
            changer.apply(&wanted(config, folder, &monitors));
        }
        changer.put_all_back();
        Ok(())
    });
    // Every COM object is gone with the closure.
    unsafe { CoUninitialize() };
    result
}

/// Each monitor that gets a picture, by its bounds.
fn wanted(
    config: &[WallpaperConfig],
    folder: &Path,
    monitors: &[Monitor],
) -> Vec<(PixelRect, PathBuf)> {
    (1..)
        .zip(monitors)
        .filter_map(|(number, monitor)| {
            let file = wallpaper_for(config, number, monitor)?;
            // The shell wants a full path; the config's folder may come from a relative one.
            let path = std::path::absolute(folder.join(file))
                .inspect_err(|e| log::error!("wallpaper {file}: {e}"))
                .ok()?;
            if !path.is_file() {
                log::error!("wallpaper of monitor {number}: no file {}", path.display());
                return None;
            }
            Some((monitor.bounds, path))
        })
        .collect()
}

/// What Windows knows about wallpapers. Monitors go by the id Windows gives them, which stays
/// the same when they are plugged in again.
trait Desktop {
    /// The monitors plugged in.
    fn monitors(&self) -> anyhow::Result<Vec<(String, PixelRect)>>;
    /// Empty for a plain color.
    fn wallpaper(&self, monitor: &str) -> anyhow::Result<String>;
    fn set_wallpaper(&self, monitor: &str, file: &str) -> anyhow::Result<()>;
}

/// A wallpaper WindUp changed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Change {
    monitor: String,
    /// Empty for a plain color.
    original: String,
    /// What WindUp set: anything else there now is the user's own choice, to be left alone.
    applied: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Record {
    #[serde(default)]
    changes: Vec<Change>,
}

struct Changer<D> {
    desktop: D,
    record: PathBuf,
    /// Those of a previous WindUp that did not put them back included.
    changes: Vec<Change>,
    /// What this WindUp set, by monitor: never set twice, so that a wallpaper the user picks
    /// meanwhile stays.
    done: HashMap<String, String>,
}

impl<D: Desktop> Changer<D> {
    fn new(desktop: D, record: PathBuf) -> anyhow::Result<Self> {
        let changes = match std::fs::read_to_string(&record) {
            // Going on would overwrite the only trace of the user's wallpapers.
            Ok(text) => {
                toml::from_str::<Record>(&text)
                    .with_context(|| format!("reading {}", record.display()))?
                    .changes
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", record.display())),
        };
        Ok(Self {
            desktop,
            record,
            changes,
            done: HashMap::new(),
        })
    }

    /// Sets the wanted wallpapers, and puts back those of the other monitors plugged in.
    fn apply(&mut self, wanted: &[(PixelRect, PathBuf)]) {
        let monitors = match self.desktop.monitors() {
            Ok(monitors) => monitors,
            Err(e) => return log::error!("wallpapers: listing the monitors: {e:#}"),
        };
        for (bounds, file) in wanted {
            if !monitors.iter().any(|(_, at)| at == bounds) {
                log::warn!("no monitor at {bounds:?} for {}", file.display());
            }
        }
        for (monitor, bounds) in monitors {
            let file = wanted.iter().find(|(at, _)| *at == bounds);
            let result = match file {
                Some((_, file)) => self.set(&monitor, &file.to_string_lossy()),
                None => self.put_back(&monitor),
            };
            if let Err(e) = result {
                log::error!("wallpaper of {monitor}: {e:#}");
            }
        }
    }

    fn set(&mut self, monitor: &str, file: &str) -> anyhow::Result<()> {
        if self.done.get(monitor).is_some_and(|done| done == file) {
            return Ok(());
        }
        let current = self.desktop.wallpaper(monitor)?;
        let known = self.changes.iter().find(|c| c.monitor == monitor);
        let original = match known {
            Some(change) if same_file(&change.applied, &current) => change.original.clone(),
            _ => current,
        };
        // Windows shows a copy of its own, so the file may be long gone.
        ensure!(
            original.is_empty() || Path::new(&original).is_file(),
            "left as it is: {original} no longer exists, it could not be put back"
        );
        let before = self.changes.clone();
        self.changes.retain(|c| c.monitor != monitor);
        self.changes.push(Change {
            monitor: monitor.to_owned(),
            original,
            applied: file.to_owned(),
        });
        // Written first: a change that is not written down could not be undone.
        let result = self
            .save()
            .and_then(|()| self.desktop.set_wallpaper(monitor, file));
        if let Err(e) = result {
            self.changes = before;
            self.save()?;
            return Err(e);
        }
        self.done.insert(monitor.to_owned(), file.to_owned());
        log::info!("wallpaper of {monitor}: {file}");
        Ok(())
    }

    /// Does nothing if WindUp did not change it, or if the user has since.
    fn put_back(&mut self, monitor: &str) -> anyhow::Result<()> {
        let Some(change) = self.changes.iter().find(|c| c.monitor == monitor) else {
            return Ok(());
        };
        if same_file(&self.desktop.wallpaper(monitor)?, &change.applied) {
            self.desktop.set_wallpaper(monitor, &change.original)?;
            log::info!("wallpaper of {monitor} put back");
        }
        self.changes.retain(|c| c.monitor != monitor);
        self.done.remove(monitor);
        self.save()
    }

    /// Those that fail stay written down for the next start.
    fn put_all_back(&mut self) {
        for change in self.changes.clone() {
            if let Err(e) = self.put_back(&change.monitor) {
                log::error!("putting back the wallpaper of {}: {e:#}", change.monitor);
            }
        }
    }

    fn save(&self) -> anyhow::Result<()> {
        let result = if self.changes.is_empty() {
            match std::fs::remove_file(&self.record) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            }
        } else {
            let text = toml::to_string(&Record {
                changes: self.changes.clone(),
            })?;
            self.record
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&self.record, text))
        };
        result.with_context(|| format!("writing {}", self.record.display()))
    }
}

/// `%LOCALAPPDATA%\windup\wallpapers.toml`: state, not settings, so not next to the config.
fn record_path() -> Option<PathBuf> {
    Some(super::recovery::path()?.with_file_name("wallpapers.toml"))
}

/// The picture Windows shows on the monitor at `bounds`. `None` for a plain color, or a file that
/// is gone. The thread must have joined COM.
pub fn current(bounds: PixelRect) -> Option<PathBuf> {
    let read = || -> anyhow::Result<Option<PathBuf>> {
        let shell: IDesktopWallpaper =
            unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }?;
        let shell = Shell(shell);
        let monitor = shell.monitors()?.into_iter().find(|(_, at)| *at == bounds);
        let Some((monitor, _)) = monitor else {
            return Ok(None);
        };
        let file = PathBuf::from(shell.wallpaper(&monitor)?);
        Ok(Some(file).filter(|file| file.is_file()))
    };
    read()
        .inspect_err(|e| log::warn!("reading the wallpaper: {e:#}"))
        .ok()?
}

fn same_file(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

struct Shell(IDesktopWallpaper);

impl Shell {
    fn connect() -> anyhow::Result<Self> {
        let shell: IDesktopWallpaper =
            unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
                .context("IDesktopWallpaper")?;
        if unsafe { shell.GetStatus() }.is_ok_and(|status| status.0 & DSS_SLIDESHOW.0 != 0) {
            log::warn!("wallpapers: Windows shows a slideshow, changing a wallpaper ends it");
        }
        Ok(Self(shell))
    }
}

impl Desktop for Shell {
    fn monitors(&self) -> anyhow::Result<Vec<(String, PixelRect)>> {
        let mut monitors = Vec::new();
        for index in 0..unsafe { self.0.GetMonitorDevicePathCount() }? {
            let id = take_string(unsafe { self.0.GetMonitorDevicePathAt(index) }?);
            // Windows also lists monitors that are no longer plugged in: these have no place.
            let Ok(rect) = (unsafe { self.0.GetMonitorRECT(&HSTRING::from(&id)) }) else {
                continue;
            };
            if rect.right > rect.left {
                let bounds = PixelRect {
                    left: rect.left,
                    top: rect.top,
                    right: rect.right,
                    bottom: rect.bottom,
                };
                monitors.push((id, bounds));
            }
        }
        Ok(monitors)
    }

    fn wallpaper(&self, monitor: &str) -> anyhow::Result<String> {
        let path = unsafe { self.0.GetWallpaper(&HSTRING::from(monitor)) };
        Ok(take_string(path.context("GetWallpaper")?))
    }

    fn set_wallpaper(&self, monitor: &str, file: &str) -> anyhow::Result<()> {
        unsafe {
            self.0
                .SetWallpaper(&HSTRING::from(monitor), &HSTRING::from(file))
        }
        .context("SetWallpaper")
    }
}

/// Copies a string the shell allocated, and frees it.
fn take_string(string: PWSTR) -> String {
    if string.is_null() {
        return String::new();
    }
    // SAFETY: not null, so a nul-terminated string that is ours to free.
    unsafe {
        let copy = String::from_utf16_lossy(string.as_wide());
        CoTaskMemFree(Some(string.0 as *const _));
        copy
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    const LEFT: &str = "left";
    const RIGHT: &str = "right";

    /// Two monitors side by side. Clones share their wallpapers.
    #[derive(Clone, Default)]
    struct Fake(Rc<RefCell<HashMap<String, String>>>);

    impl Fake {
        fn shows(&self, monitor: &str) -> String {
            self.0.borrow().get(monitor).cloned().unwrap_or_default()
        }

        fn show(&self, monitor: &str, file: &str) {
            self.0.borrow_mut().insert(monitor.into(), file.into());
        }
    }

    impl Desktop for Fake {
        fn monitors(&self) -> anyhow::Result<Vec<(String, PixelRect)>> {
            Ok(vec![(LEFT.into(), at(0)), (RIGHT.into(), at(1920))])
        }

        fn wallpaper(&self, monitor: &str) -> anyhow::Result<String> {
            Ok(self.shows(monitor))
        }

        fn set_wallpaper(&self, monitor: &str, file: &str) -> anyhow::Result<()> {
            ensure!(file != "broken.png", "not a picture");
            self.show(monitor, file);
            Ok(())
        }
    }

    fn at(left: i32) -> PixelRect {
        PixelRect {
            left,
            top: 0,
            right: left + 1920,
            bottom: 1080,
        }
    }

    /// A record file of its own for each test, removed at the end.
    struct Setup {
        desktop: Fake,
        record: PathBuf,
        mine: String,
    }

    impl Setup {
        fn new(test: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("windup-{}-{test}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let mine = folder.join("mine.png");
            std::fs::write(&mine, "").unwrap();
            let mine = mine.to_string_lossy().into_owned();
            let desktop = Fake::default();
            desktop.show(LEFT, &mine);
            desktop.show(RIGHT, &mine);
            Self {
                desktop,
                record: folder.join("wallpapers.toml"),
                mine,
            }
        }

        fn changer(&self) -> Changer<Fake> {
            Changer::new(self.desktop.clone(), self.record.clone()).unwrap()
        }

        fn shown(&self) -> [String; 2] {
            [LEFT, RIGHT].map(|monitor| self.desktop.shows(monitor))
        }
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.record.parent().unwrap());
        }
    }

    #[test]
    fn changes_one_monitor_and_puts_it_back() {
        let setup = Setup::new("one");
        let mut changer = setup.changer();
        changer.apply(&[(at(1920), "a.png".into())]);
        assert_eq!(setup.shown(), [setup.mine.as_str(), "a.png"]);
        assert!(setup.record.exists());
        changer.put_all_back();
        assert_eq!(setup.shown(), [setup.mine.as_str(); 2]);
        assert!(!setup.record.exists());
    }

    #[test]
    fn a_killed_windup_does_not_lose_the_original() {
        let setup = Setup::new("killed");
        setup.changer().apply(&[(at(0), "a.png".into())]);
        // The next one wants another picture, and stops properly.
        let mut changer = setup.changer();
        changer.apply(&[(at(0), "b.png".into())]);
        assert_eq!(setup.shown()[0], "b.png");
        changer.put_all_back();
        assert_eq!(setup.shown()[0], setup.mine);

        // The next one wants none.
        setup.changer().apply(&[(at(0), "a.png".into())]);
        setup.changer().apply(&[]);
        assert_eq!(setup.shown()[0], setup.mine);
    }

    #[test]
    fn a_wallpaper_picked_meanwhile_stays() {
        let setup = Setup::new("picked");
        let mut changer = setup.changer();
        let wanted = [(at(0), "a.png".into())];
        changer.apply(&wanted);
        setup.desktop.show(LEFT, "picked.png");
        // The monitors changed.
        changer.apply(&wanted);
        assert_eq!(setup.shown()[0], "picked.png");
        changer.put_all_back();
        assert_eq!(setup.shown()[0], "picked.png");
        assert!(!setup.record.exists());
    }

    #[test]
    fn leaves_what_it_could_not_put_back() {
        let setup = Setup::new("gone");
        setup.desktop.show(LEFT, r"C:\nowhere\gone.png");
        setup.changer().apply(&[(at(0), "a.png".into())]);
        assert_eq!(setup.shown()[0], r"C:\nowhere\gone.png");
    }

    #[test]
    fn a_picture_windows_refuses_changes_nothing() {
        let setup = Setup::new("refused");
        let wanted = [(at(0), "broken.png".into()), (at(1920), "a.png".into())];
        let mut changer = setup.changer();
        changer.apply(&wanted);
        assert_eq!(setup.shown(), [setup.mine.as_str(), "a.png"]);
        assert_eq!(changer.changes.len(), 1);
    }

    #[test]
    fn an_unreadable_record_is_kept() {
        let setup = Setup::new("record");
        std::fs::write(&setup.record, "not toml").unwrap();
        assert!(Changer::new(setup.desktop.clone(), setup.record.clone()).is_err());
        assert!(setup.record.exists());
    }

    /// Only reads: run by hand with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_this_machine() {
        display::init_dpi_awareness();
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.unwrap();
        let shell = Shell::connect().unwrap();
        println!("status {:?}", unsafe { shell.0.GetStatus() });
        for (id, bounds) in shell.monitors().unwrap() {
            let file = shell.wallpaper(&id).unwrap();
            let exists = Path::new(&file).is_file();
            println!("{id} {bounds:?}: {file:?}, exists: {exists}");
            assert!(display::monitors().iter().any(|m| m.bounds == bounds));
        }
    }
}
