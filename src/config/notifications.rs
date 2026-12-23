use serde::Deserialize;

use super::clock::FontConfig;
use super::validate::{hex_color, length, non_negative, positive_count};
use super::{Length, Monitors, Position};
use crate::render::{Color, Corners, Paint, Shadow};

/// The `[notifications]` section.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NotificationsConfig {
    /// The monitors it is on: the primary one unless told otherwise.
    pub monitors: Monitors,
    pub position: Position,
    #[serde(deserialize_with = "non_negative")]
    pub margin: f32,
    /// Moves them from there: right, down.
    pub offset: [f32; 2],
    /// `auto`: 360 DIPs.
    #[serde(deserialize_with = "length")]
    pub width: Length,
    /// `auto`: room for `max` notifications.
    #[serde(deserialize_with = "length")]
    pub height: Length,
    /// Seconds a notification stays on screen; 0 keeps it until it is dismissed in Windows.
    pub duration: u32,
    /// How many notifications are shown at once; older ones make room for newer ones.
    #[serde(deserialize_with = "positive_count")]
    pub max: usize,
    /// Between two notifications.
    #[serde(deserialize_with = "non_negative")]
    pub gap: f32,
    /// Inside each notification, around its text.
    #[serde(deserialize_with = "non_negative")]
    pub padding: f32,
    pub radius: Corners,
    pub background: Paint,
    #[serde(deserialize_with = "hex_color")]
    pub foreground: Color,
    pub border: Option<Paint>,
    #[serde(deserialize_with = "non_negative")]
    pub border_width: f32,
    pub shadow: Option<Shadow>,
    /// The size of the title and body; the weight is the title's. The application name is
    /// smaller.
    pub font: FontConfig,
}

impl Default for NotificationsConfig {
    fn default() -> Self {
        Self {
            monitors: Monitors::primary(),
            position: Position::TopRight,
            margin: 12.0,
            offset: [0.0, 0.0],
            width: Length::Auto,
            height: Length::Auto,
            duration: 5,
            max: 3,
            gap: 8.0,
            padding: 12.0,
            radius: 10.0.into(),
            background: Color::rgba(0x1e, 0x1e, 0x2e, 0.85).into(),
            foreground: Color::rgba(0xff, 0xff, 0xff, 1.0),
            border: None,
            border_width: 1.0,
            shadow: None,
            font: FontConfig {
                family: "Segoe UI".into(),
                size: 14.0,
                weight: 600,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    fn notifications(text: &str) -> NotificationsConfig {
        let loaded = parse(text);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        loaded.config.notifications.expect("notifications section")
    }

    #[test]
    fn empty_section_uses_defaults() {
        assert_eq!(
            notifications("[notifications]"),
            NotificationsConfig::default()
        );
    }

    #[test]
    fn reads_every_key() {
        let n = notifications(
            r##"
            [notifications]
            position = "bottom-left"
            margin = 4
            width = 300
            height = "auto"
            duration = 0
            max = 5
            gap = 2
            padding = 6
            radius = 0
            background = "#000000"
            foreground = "#ff0000"

            [notifications.font]
            family = "Inter"
            size = 12
            weight = 700
            "##,
        );
        assert_eq!(n.position, Position::BottomLeft);
        assert_eq!((n.width, n.height), (Length::Fixed(300.0), Length::Auto));
        assert_eq!((n.duration, n.max), (0, 5));
        assert_eq!(
            (n.margin, n.gap, n.padding, n.radius),
            (4.0, 2.0, 6.0, 0.0.into())
        );
        assert_eq!(n.background, Color::rgba(0, 0, 0, 1.0));
        assert_eq!(n.foreground, Color::rgba(0xff, 0, 0, 1.0));
        assert_eq!(
            n.font,
            FontConfig {
                family: "Inter".into(),
                size: 12.0,
                weight: 700
            }
        );
    }

    #[test]
    fn out_of_range_values_are_rejected() {
        for text in [
            "[notifications]\nmax = 0",
            "[notifications]\nduration = -1",
            "[notifications]\ngap = -1",
        ] {
            assert_eq!(parse(text).errors.len(), 1, "{text}");
        }
    }
}
