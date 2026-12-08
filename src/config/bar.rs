use serde::Deserialize;

use super::Edge;
use super::clock::AnimationConfig;
use super::validate::{hex_color, non_negative, positive};
use crate::render::Color;

/// The `[bar]` section: a strip along one edge of the screen.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BarConfig {
    pub edge: Edge,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    /// Between the bar and the screen edges: 0 makes it flush, more makes it float.
    #[serde(deserialize_with = "non_negative")]
    pub margin: f32,
    #[serde(deserialize_with = "non_negative")]
    pub radius: f32,
    #[serde(deserialize_with = "hex_color")]
    pub background: Color,
    /// The side of a program icon.
    #[serde(deserialize_with = "positive")]
    pub icon_size: f32,
    /// Around each icon, inside its button.
    #[serde(deserialize_with = "non_negative")]
    pub button_padding: f32,
    /// Between two buttons.
    #[serde(deserialize_with = "non_negative")]
    pub gap: f32,
    /// Behind the button of the window that has the focus.
    #[serde(deserialize_with = "hex_color")]
    pub active: Color,
    /// Behind the button under the pointer.
    #[serde(deserialize_with = "hex_color")]
    pub hover: Color,
    pub animation: AnimationConfig,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            edge: Edge::Bottom,
            height: 44.0,
            margin: 0.0,
            radius: 0.0,
            background: Color::rgba(0x1e, 0x1e, 0x2e, 0.85),
            icon_size: 24.0,
            button_padding: 8.0,
            gap: 4.0,
            active: Color::rgba(0xff, 0xff, 0xff, 0.18),
            hover: Color::rgba(0xff, 0xff, 0xff, 0.08),
            animation: AnimationConfig::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    fn bar(text: &str) -> BarConfig {
        let loaded = parse(text);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        loaded.config.bar.expect("bar section")
    }

    #[test]
    fn empty_section_uses_defaults() {
        assert_eq!(bar("[bar]"), BarConfig::default());
    }

    #[test]
    fn reads_every_key() {
        let b = bar(r##"
            [bar]
            edge = "top"
            height = 36
            margin = 8
            radius = 12
            background = "#000000"
            icon_size = 20
            button_padding = 6
            gap = 2
            active = "#ffffff40"
            "##);
        assert_eq!(b.edge, Edge::Top);
        assert_eq!((b.height, b.margin, b.radius), (36.0, 8.0, 12.0));
        assert_eq!(b.background, Color::rgba(0, 0, 0, 1.0));
    }

    #[test]
    fn bad_values_fall_back_to_defaults() {
        for text in [
            "[bar]\nheight = 0",
            "[bar]\nedge = \"left\"",
            "[bar]\nmargin = -2",
        ] {
            let loaded = parse(text);
            assert_eq!(loaded.errors.len(), 1, "{text}");
            assert_eq!(loaded.config.bar, Some(BarConfig::default()), "{text}");
        }
    }
}
