use serde::Deserialize;

use super::validate::{easing, font_weight, from_str, length, non_negative, positive};
use super::{Length, Monitors, Position, TimeFormat};
use crate::render::{Color, Corners, Easing, Paint, Shadow};

/// The `[clock]` section.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClockConfig {
    #[serde(deserialize_with = "from_str")]
    pub format: TimeFormat,
    /// The monitors it is on: the primary one unless told otherwise.
    pub monitors: Monitors,
    pub position: Position,
    #[serde(deserialize_with = "non_negative")]
    pub margin: f32,
    /// Moves it from there: right, down.
    pub offset: [f32; 2],
    /// `auto`: as wide as the time, plus the padding.
    #[serde(deserialize_with = "length")]
    pub width: Length,
    /// `auto`: as tall as the text, plus the padding.
    #[serde(deserialize_with = "length")]
    pub height: Length,
    /// Around the time, for the dimensions set to `auto`.
    #[serde(deserialize_with = "non_negative")]
    pub padding: f32,
    pub radius: Corners,
    pub background: Paint,
    pub foreground: Paint,
    pub border: Option<Paint>,
    #[serde(deserialize_with = "non_negative")]
    pub border_width: f32,
    pub shadow: Option<Shadow>,
    pub font: FontConfig,
    pub animation: AnimationConfig,
}

impl Default for ClockConfig {
    fn default() -> Self {
        Self {
            format: TimeFormat::default(),
            monitors: Monitors::primary(),
            position: Position::TopCenter,
            margin: 12.0,
            offset: [0.0, 0.0],
            width: Length::Auto,
            height: Length::Fixed(40.0),
            padding: 24.0,
            radius: 10.0.into(),
            background: Color::rgba(0x1e, 0x1e, 0x2e, 0.6).into(),
            foreground: Color::rgba(0xff, 0xff, 0xff, 1.0).into(),
            border: None,
            border_width: 1.0,
            shadow: None,
            font: FontConfig::default(),
            animation: AnimationConfig::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FontConfig {
    pub family: String,
    #[serde(deserialize_with = "positive")]
    pub size: f32,
    #[serde(deserialize_with = "font_weight")]
    pub weight: u16,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            family: "Segoe UI".into(),
            size: 15.0,
            weight: 600,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AnimationConfig {
    /// Milliseconds; 0 disables the animation.
    pub duration: u64,
    #[serde(deserialize_with = "easing")]
    pub easing: Easing,
}

impl Default for AnimationConfig {
    fn default() -> Self {
        Self {
            duration: 250,
            easing: Easing::EaseOutCubic,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    fn clock(text: &str) -> ClockConfig {
        let loaded = parse(text);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        loaded.config.clock.expect("clock section")
    }

    #[test]
    fn empty_section_uses_defaults() {
        assert_eq!(clock("[clock]"), ClockConfig::default());
    }

    #[test]
    fn reads_every_key() {
        let c = clock(
            r##"
            [clock]
            format = "%H:%M"
            position = "bottom-right"
            margin = 8
            width = "auto"
            height = 32.5
            padding = 16
            radius = 0
            background = "#11223344"
            foreground = "#abcdef"

            [clock.font]
            family = "JetBrains Mono"
            size = 13
            weight = 400

            [clock.animation]
            duration = 0
            easing = "linear"
            "##,
        );
        assert_eq!(c.format, "%H:%M".parse().unwrap());
        assert_eq!(c.position, Position::BottomRight);
        assert_eq!((c.width, c.height), (Length::Auto, Length::Fixed(32.5)));
        assert_eq!((c.margin, c.padding, c.radius), (8.0, 16.0, 0.0.into()));
        assert_eq!(
            c.background,
            Color::rgba(0x11, 0x22, 0x33, 0x44 as f32 / 255.0)
        );
        assert_eq!(c.foreground, Color::rgba(0xab, 0xcd, 0xef, 1.0));
        assert_eq!(
            c.font,
            FontConfig {
                family: "JetBrains Mono".into(),
                size: 13.0,
                weight: 400
            }
        );
        assert_eq!(
            c.animation,
            AnimationConfig {
                duration: 0,
                easing: Easing::Linear
            }
        );
    }

    #[test]
    fn sizes_are_numbers_or_auto() {
        let c = clock(
            "[clock]
width = 120
height = \"auto\"",
        );
        assert_eq!((c.width, c.height), (Length::Fixed(120.0), Length::Auto));
    }

    #[test]
    fn out_of_range_values_are_rejected() {
        for text in [
            "[clock]\nheight = 0",
            "[clock]\nmargin = -1",
            "[clock.font]\nweight = 1000",
            "[clock.font]\nsize = 0",
            "[clock]\nformat = \"%Y\"",
            "[clock]\nposition = \"middle\"",
            "[clock.animation]\neasing = \"bounce\"",
        ] {
            assert_eq!(parse(text).errors.len(), 1, "{text}");
        }
    }
}
