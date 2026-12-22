//! `[[wallpapers]]`: the picture behind the windows, monitor by monitor.

use serde::Deserialize;

use super::Monitors;
use crate::model::Monitor;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallpaperConfig {
    /// Relative paths start from the config's folder.
    pub file: String,
    #[serde(default = "Monitors::all")]
    pub monitors: Monitors,
}

/// The picture for `monitor`, the `number`th from the left: the last entry naming it wins, as
/// with `[[bar.override]]`.
pub fn wallpaper_for<'a>(
    wallpapers: &'a [WallpaperConfig],
    number: usize,
    monitor: &Monitor,
) -> Option<&'a str> {
    wallpapers
        .iter()
        .rev()
        .find(|wallpaper| wallpaper.monitors.include(number, monitor))
        .map(|wallpaper| wallpaper.file.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;
    use crate::model::PixelRect;

    /// What each of two monitors gets, the first being the primary one.
    fn on_two_monitors(text: &str) -> [Option<String>; 2] {
        let loaded = parse(text);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        let bounds = PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        [1, 2].map(|number| {
            let monitor = Monitor {
                name: format!(r"\\.\DISPLAY{number}"),
                bounds,
                work_area: bounds,
                dpi: 96,
                primary: number == 1,
            };
            wallpaper_for(&loaded.config.wallpapers, number, &monitor).map(str::to_owned)
        })
    }

    #[test]
    fn is_on_every_monitor_unless_told_otherwise() {
        let both = on_two_monitors("[[wallpapers]]\nfile = \"a.png\"\n");
        assert_eq!(both, [Some("a.png".into()), Some("a.png".into())]);
        assert_eq!(on_two_monitors(""), [None, None]);
    }

    #[test]
    fn can_be_on_one_monitor_only() {
        let second = on_two_monitors("[[wallpapers]]\nfile = \"a.png\"\nmonitors = 2\n");
        assert_eq!(second, [None, Some("a.png".into())]);
    }

    #[test]
    fn the_last_entry_wins() {
        let each = on_two_monitors(
            "[[wallpapers]]\nfile = \"a.png\"\n\
             [[wallpapers]]\nfile = \"b.png\"\nmonitors = \"others\"\n",
        );
        assert_eq!(each, [Some("a.png".into()), Some("b.png".into())]);
    }

    #[test]
    fn an_entry_with_a_mistake_leaves_the_others() {
        let loaded = parse("[[wallpapers]]\nmonitors = 1\n[[wallpapers]]\nfile = \"b.png\"\n");
        assert!(loaded.errors[0].contains("file"), "{}", loaded.errors[0]);
        assert_eq!(loaded.config.wallpapers.len(), 1);
        assert_eq!(loaded.config.wallpapers[0].file, "b.png");
    }
}
