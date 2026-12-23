use std::time::Duration;

use super::{Component, Entrance, Widget, outset};
use crate::config::{ClockConfig, Sides, TimeFormat};
use crate::model::{LocalTime, State, Topic};
use crate::render::*;

/// A floating pill showing the time.
pub struct Clock {
    format: TimeFormat,
    style: TextStyle,
    frame: Frame,
    foreground: Paint,
    natural: Size,
    /// What is shown: empty before the first tick.
    text: String,
}

impl Clock {
    pub fn component(
        config: ClockConfig,
        measurer: &dyn TextMeasurer,
    ) -> anyhow::Result<Component> {
        let style = TextStyle {
            family: config.font.family.clone(),
            size: config.font.size,
            weight: config.font.weight,
            align: TextAlign::Center,
        };
        // Sized once, for a time made of zeros: digits share the same width in most UI fonts,
        // so the pill does not change width every second.
        let zeros = LocalTime {
            hour: 0,
            minute: 0,
            second: 0,
            ..Default::default()
        };
        let text = measurer.measure(&config.format.format(zeros), &style)?;
        let natural = Size {
            width: (text.width + 2.0 * config.padding).ceil(),
            height: (text.height + 2.0 * config.padding).ceil(),
        };
        let frame = Frame {
            background: Some(config.background),
            border: config.border,
            border_width: config.border_width,
            corners: config.radius,
            shadow: config.shadow,
        };
        let clock = Self {
            format: config.format,
            style,
            frame,
            foreground: config.foreground,
            natural,
            text: String::new(),
        };
        Ok(Component {
            name: "clock".into(),
            position: config.position,
            margin: Sides::all(config.margin),
            offset: config.offset,
            outset: outset(&frame),
            width: config.width,
            height: config.height,
            entrance: Some(Entrance {
                duration: Duration::from_millis(config.animation.duration),
                easing: config.animation.easing,
            }),
            retreat: None,
            widget: Box::new(clock),
        })
    }
}

impl Widget for Clock {
    fn subscriptions(&self) -> &'static [Topic] {
        &[Topic::Time]
    }

    fn natural_size(&self) -> Size {
        self.natural
    }

    fn update(&mut self, state: &State) -> bool {
        let text = match state.time {
            Some(time) => self.format.format(time),
            // Before the first tick: keep the layout, hide the digits.
            None => String::new(),
        };
        if text == self.text {
            return false;
        }
        self.text = text;
        true
    }

    fn render(&self, area: Rect) -> Scene {
        Scene::new().framed(area, &self.frame).text(
            self.text.clone(),
            area,
            self.style.clone(),
            self.foreground,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character is 8 DIPs wide.
    struct FixedWidth;

    impl TextMeasurer for FixedWidth {
        fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size> {
            Ok(Size {
                width: 8.0 * text.chars().count() as f32,
                height: style.size,
            })
        }
    }

    fn clock(config: ClockConfig) -> Component {
        Clock::component(config, &FixedWidth).unwrap()
    }

    fn at(hour: u8, minute: u8, second: u8) -> State {
        State {
            time: Some(LocalTime {
                hour,
                minute,
                second,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn texts(scene: &Scene) -> Vec<&str> {
        scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn uses_configured_format() {
        let mut clock = clock(ClockConfig {
            format: "%Hh%M".parse().unwrap(),
            ..Default::default()
        });
        assert!(clock.update(&at(7, 3, 9)));
        assert_eq!(texts(&clock.render()), ["07h03"]);
    }

    #[test]
    fn shows_no_digits_before_first_tick() {
        let mut clock = clock(ClockConfig::default());
        assert!(!clock.update(&State::default()));
        assert_eq!(texts(&clock.render()), [""]);
    }

    #[test]
    fn changes_only_when_the_text_does() {
        let mut clock = clock(ClockConfig {
            format: "%H:%M".parse().unwrap(),
            ..Default::default()
        });
        assert!(clock.update(&at(7, 3, 0)));
        assert!(!clock.update(&at(7, 3, 1)));
        assert!(clock.update(&at(7, 4, 0)));
    }

    #[test]
    fn width_follows_format_and_padding() {
        let config = ClockConfig {
            format: "%H:%M".parse().unwrap(),
            padding: 5.0,
            ..Default::default()
        };
        assert_eq!(clock(config).size().width, 5.0 * 8.0 + 2.0 * 5.0);
    }

    #[test]
    fn fixed_sizes_ignore_the_text() {
        let config = ClockConfig {
            width: crate::config::Length::Fixed(200.0),
            ..Default::default()
        };
        assert_eq!(clock(config).size().width, 200.0);
    }
}
