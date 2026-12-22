use crate::config::{BarConfig, StyleOverride};
use crate::render::{Color, Corners, Paint, Rect, Scene, TextAlign, TextStyle};

/// A module's look, once what it leaves out was taken from the bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// `None`: the module draws no background, the bar shows through.
    pub background: Option<Paint>,
    pub foreground: Color,
    pub radius: Corners,
    /// Left and right, between the module's background and its content.
    pub padding: f32,
    pub font: TextStyle,
}

/// Used when neither the module nor the bar sets it.
const DEFAULT_PADDING: f32 = 6.0;

impl Style {
    pub fn resolve(bar: &BarConfig, module: &StyleOverride) -> Self {
        Self {
            background: module.background,
            foreground: module.foreground.unwrap_or(bar.foreground),
            // Nested corners look right when the inner radius is the outer one minus the gap.
            radius: module
                .radius
                .unwrap_or(bar.radius.grow(-bar.padding.smallest())),
            padding: module.padding.unwrap_or(DEFAULT_PADDING),
            font: TextStyle {
                family: module
                    .font
                    .family
                    .clone()
                    .unwrap_or_else(|| bar.font.family.clone()),
                size: module.font.size.unwrap_or(bar.font.size),
                weight: module.font.weight.unwrap_or(bar.font.weight),
                align: TextAlign::Center,
            },
        }
    }

    /// The module's background, if it has one.
    pub fn background(&self, scene: Scene, area: Rect) -> Scene {
        match self.background {
            Some(color) => scene.rounded_rect(area, self.radius, color),
            None => scene,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{FontOverride, Sides};

    #[test]
    fn module_keys_win_over_the_bar() {
        let bar = BarConfig {
            radius: 12.0.into(),
            padding: Sides::all(4.0),
            ..BarConfig::default()
        };
        let inherited = Style::resolve(&bar, &StyleOverride::default());
        assert_eq!(inherited.background, None);
        assert_eq!(inherited.foreground, bar.foreground);
        assert_eq!(inherited.radius, Corners::from(8.0));
        assert_eq!(inherited.font.family, bar.font.family);

        let red = Color::rgba(0xff, 0, 0, 1.0);
        let own = Style::resolve(
            &bar,
            &StyleOverride {
                background: Some(red.into()),
                foreground: Some(red),
                radius: Some(2.0.into()),
                padding: Some(10.0),
                font: FontOverride {
                    family: Some("Cascadia Code".into()),
                    size: None,
                    weight: Some(700),
                },
            },
        );
        assert_eq!((own.background, own.foreground), (Some(red.into()), red));
        assert_eq!((own.radius, own.padding), (2.0.into(), 10.0));
        assert_eq!(own.font.family, "Cascadia Code");
        assert_eq!((own.font.size, own.font.weight), (bar.font.size, 700));
    }
}
