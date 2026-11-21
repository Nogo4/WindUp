use std::time::Duration;

use super::Component;
use crate::config::{ClockConfig, Position};
use crate::event::{LocalTime, Topic};
use crate::render::*;
use crate::state::State;

/// A floating pill showing the time, placed against an edge of the screen.
pub struct Clock {
    config: ClockConfig,
    style: TextStyle,
    width: f32,
}

impl Clock {
    pub fn new(config: ClockConfig, measurer: &dyn TextMeasurer) -> anyhow::Result<Self> {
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
        };
        let text = measurer.measure(&config.format.format(zeros), &style)?;
        let width = (text.width + 2.0 * config.padding).ceil();
        Ok(Self {
            config,
            style,
            width,
        })
    }

    fn at_top(&self) -> bool {
        matches!(
            self.config.position,
            Position::TopLeft | Position::TopCenter | Position::TopRight
        )
    }

    /// The layer reaches the screen edge so the pill can slide in from beyond it: the margin is
    /// on the edge side of the layer.
    fn pill(&self) -> Rect {
        Rect {
            x: 0.0,
            y: if self.at_top() {
                self.config.margin
            } else {
                0.0
            },
            width: self.width,
            height: self.config.height,
        }
    }
}

impl Component for Clock {
    fn subscriptions(&self) -> &'static [Topic] {
        &[Topic::Time]
    }

    fn bounds(&self, screen: Rect) -> Rect {
        let margin = self.config.margin;
        let height = margin + self.config.height;
        let x = match self.config.position {
            Position::TopLeft | Position::BottomLeft => screen.x + margin,
            Position::TopCenter | Position::BottomCenter => {
                screen.x + ((screen.width - self.width) / 2.0).round()
            }
            Position::TopRight | Position::BottomRight => {
                screen.x + screen.width - margin - self.width
            }
        };
        let y = if self.at_top() {
            screen.y
        } else {
            screen.y + screen.height - height
        };
        Rect {
            x,
            y,
            width: self.width,
            height,
        }
    }

    fn render(&self, state: &State) -> Scene {
        let text = match state.time {
            Some(time) => self.config.format.format(time),
            // Before the first tick: keep the layout, hide the digits.
            None => String::new(),
        };
        Scene::new()
            .rounded_rect(self.pill(), self.config.radius, self.config.background)
            .text(
                text,
                self.pill(),
                self.style.clone(),
                self.config.foreground,
            )
    }

    fn entrance(&self) -> Option<Animation> {
        let animation = &self.config.animation;
        if animation.duration == 0 {
            return None;
        }
        let distance = self.config.margin + self.config.height;
        Some(Animation {
            property: AnimatedProperty::OffsetY,
            from: if self.at_top() { -distance } else { distance },
            to: 0.0,
            duration: Duration::from_millis(animation.duration),
            easing: animation.easing,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AnimationConfig;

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

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 600.0,
    };

    fn clock(config: ClockConfig) -> Clock {
        Clock::new(config, &FixedWidth).unwrap()
    }

    fn at(position: Position) -> Clock {
        clock(ClockConfig {
            position,
            margin: 10.0,
            height: 30.0,
            padding: 0.0,
            ..Default::default()
        })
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
        let clock = clock(ClockConfig {
            format: "%Hh%M".parse().unwrap(),
            ..Default::default()
        });
        let state = State {
            time: Some(LocalTime {
                hour: 7,
                minute: 3,
                second: 9,
            }),
        };
        assert_eq!(texts(&clock.render(&state)), ["07h03"]);
    }

    #[test]
    fn shows_no_digits_before_first_tick() {
        let clock = clock(ClockConfig::default());
        assert_eq!(texts(&clock.render(&State::default())), [""]);
    }

    #[test]
    fn width_follows_format_and_padding() {
        let config = ClockConfig {
            format: "%H:%M".parse().unwrap(),
            padding: 5.0,
            ..Default::default()
        };
        assert_eq!(clock(config).bounds(SCREEN).width, 5.0 * 8.0 + 2.0 * 5.0);
    }

    #[test]
    fn placed_against_the_configured_edge() {
        let width = 8.0 * 8.0;
        let cases = [
            (Position::TopLeft, 10.0, 0.0),
            (Position::TopCenter, (1000.0 - width) / 2.0, 0.0),
            (Position::TopRight, 1000.0 - 10.0 - width, 0.0),
            (Position::BottomLeft, 10.0, 600.0 - 40.0),
            (Position::BottomCenter, (1000.0 - width) / 2.0, 600.0 - 40.0),
            (Position::BottomRight, 1000.0 - 10.0 - width, 600.0 - 40.0),
        ];
        for (position, x, y) in cases {
            let bounds = at(position).bounds(SCREEN);
            assert_eq!(
                (bounds.x, bounds.y, bounds.height),
                (x, y, 40.0),
                "{position:?}"
            );
        }
    }

    #[test]
    fn pill_keeps_the_margin_on_the_edge_side() {
        assert_eq!(at(Position::TopCenter).pill().y, 10.0);
        assert_eq!(at(Position::BottomCenter).pill().y, 0.0);
    }

    #[test]
    fn slides_in_from_its_edge() {
        assert_eq!(at(Position::TopLeft).entrance().unwrap().from, -40.0);
        assert_eq!(at(Position::BottomLeft).entrance().unwrap().from, 40.0);
    }

    #[test]
    fn zero_duration_disables_the_entrance() {
        let animation = AnimationConfig {
            duration: 0,
            ..Default::default()
        };
        assert!(
            clock(ClockConfig {
                animation,
                ..Default::default()
            })
            .entrance()
            .is_none()
        );
    }
}
