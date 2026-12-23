use serde::Deserialize;

use super::Span;
use super::clock::{AnimationConfig, FontConfig};
use super::validate::{from_str, hex_color, non_negative, positive, positive_count, span};
use crate::model::{Key, Modifiers, Shortcut};
use crate::render::{Color, Corners, Easing, Paint, Shadow};

/// The `[launcher]` section: a search box over the installed applications.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LauncherConfig {
    /// Opens it, and closes it again. Taken from Windows, like the shortcut of a bind.
    #[serde(deserialize_with = "from_str")]
    pub keys: Shortcut,
    /// Shown in the search box while it is empty.
    pub placeholder: String,
    #[serde(deserialize_with = "positive")]
    pub width: f32,
    /// From the top of the monitor.
    #[serde(deserialize_with = "span")]
    pub top: Span,
    /// The most applications in sight at once; the others are reached by scrolling.
    #[serde(deserialize_with = "positive_count")]
    pub rows: usize,
    /// Around the search box and the list.
    #[serde(deserialize_with = "non_negative")]
    pub padding: f32,
    #[serde(deserialize_with = "positive")]
    pub input_height: f32,
    #[serde(deserialize_with = "positive")]
    pub item_height: f32,
    #[serde(deserialize_with = "non_negative")]
    pub item_padding: f32,
    pub item_radius: Corners,
    /// Behind the selected application.
    pub hover: Paint,
    /// 0 hides the icons.
    #[serde(deserialize_with = "non_negative")]
    pub icon_size: f32,
    pub radius: Corners,
    pub background: Paint,
    #[serde(deserialize_with = "hex_color")]
    pub foreground: Color,
    pub border: Option<Paint>,
    #[serde(deserialize_with = "non_negative")]
    pub border_width: f32,
    pub shadow: Option<Shadow>,
    pub font: FontConfig,
    pub animation: AnimationConfig,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            keys: Shortcut {
                modifiers: Modifiers {
                    win: true,
                    ..Modifiers::default()
                },
                key: Key(b'A'.into()),
            },
            placeholder: "Search apps".into(),
            width: 560.0,
            top: Span::Percent(22.0),
            rows: 8,
            padding: 8.0,
            input_height: 48.0,
            item_height: 44.0,
            item_padding: 12.0,
            item_radius: 8.0.into(),
            hover: Color::rgba(0xff, 0xff, 0xff, 0.1).into(),
            icon_size: 24.0,
            radius: 14.0.into(),
            background: Color::rgba(0x1e, 0x1e, 0x2e, 0.96).into(),
            foreground: Color::rgba(0xff, 0xff, 0xff, 1.0),
            border: Some(Color::rgba(0xff, 0xff, 0xff, 0.1).into()),
            border_width: 1.0,
            shadow: Some(Shadow {
                color: Color::rgba(0, 0, 0, 0.4),
                blur: 24.0,
                x: 0.0,
                y: 8.0,
                spread: 0.0,
            }),
            font: FontConfig {
                size: 15.0,
                weight: 400,
                ..FontConfig::default()
            },
            animation: AnimationConfig {
                duration: 120,
                easing: Easing::EaseOutCubic,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    #[test]
    fn an_empty_section_opens_with_win_a() {
        let loaded = parse("[launcher]");
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        let launcher = loaded.config.launcher.unwrap();
        assert_eq!(launcher, LauncherConfig::default());
        assert_eq!(launcher.keys.to_string(), "Win+A");
        assert!(parse("").config.launcher.is_none());
    }

    #[test]
    fn reads_its_keys_and_look() {
        let loaded = parse(
            "[launcher]\nkeys = \"Alt+Space\"\ntop = 100\nrows = 5\nbackground = \"#000000\"\n\
             font = { size = 20 }\n",
        );
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        let launcher = loaded.config.launcher.unwrap();
        assert_eq!(launcher.keys.to_string(), "Alt+Space");
        assert_eq!((launcher.top, launcher.rows), (Span::Fixed(100.0), 5));
        assert_eq!(launcher.background, Color::rgba(0, 0, 0, 1.0));
        assert_eq!(launcher.font.size, 20.0);
    }

    #[test]
    fn a_mistake_leaves_the_default_launcher() {
        for text in ["keys = \"A\"", "rows = 0", "top = \"200%\"", "colour = 1"] {
            let loaded = parse(&format!("[launcher]\n{text}\n"));
            assert_eq!(loaded.errors.len(), 1, "{text}");
            assert!(loaded.errors[0].contains("line 2"), "{}", loaded.errors[0]);
            assert_eq!(loaded.config.launcher, Some(LauncherConfig::default()));
        }
    }
}
