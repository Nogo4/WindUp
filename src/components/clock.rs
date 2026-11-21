use std::time::Duration;

use super::Component;
use crate::event::Topic;
use crate::render::*;
use crate::state::State;

// Hard-coded until the config exists.
const MARGIN_TOP: f32 = 12.0;
const HEIGHT: f32 = 40.0;
const PADDING_X: f32 = 24.0;
const RADIUS: f32 = 10.0;
const BACKGROUND: Color = Color::rgba(0x1e, 0x1e, 0x2e, 0.6);
const FOREGROUND: Color = Color::rgba(0xff, 0xff, 0xff, 1.0);
const PLACEHOLDER: &str = "--:--:--";

/// A floating pill at the top center of the screen showing the time.
pub struct Clock {
    style: TextStyle,
    width: f32,
}

impl Clock {
    pub fn new(measurer: &dyn TextMeasurer) -> anyhow::Result<Self> {
        let style = TextStyle {
            family: "Segoe UI".into(),
            size: 15.0,
            weight: 600,
            align: TextAlign::Center,
        };
        // Sized for the widest time so the pill does not change width every second.
        let text = measurer.measure("00:00:00", &style)?;
        Ok(Self {
            width: (text.width + 2.0 * PADDING_X).ceil(),
            style,
        })
    }

    fn pill(&self) -> Rect {
        Rect {
            x: 0.0,
            y: MARGIN_TOP,
            width: self.width,
            height: HEIGHT,
        }
    }
}

impl Component for Clock {
    fn subscriptions(&self) -> &'static [Topic] {
        &[Topic::Time]
    }

    fn bounds(&self, screen: Rect) -> Rect {
        // The layer starts at the very top of the screen so the pill can slide in from above it.
        Rect {
            x: screen.x + ((screen.width - self.width) / 2.0).round(),
            y: screen.y,
            width: self.width,
            height: MARGIN_TOP + HEIGHT,
        }
    }

    fn render(&self, state: &State) -> Scene {
        let text = match state.time {
            Some(t) => format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second),
            None => PLACEHOLDER.into(),
        };
        Scene::new()
            .rounded_rect(self.pill(), RADIUS, BACKGROUND)
            .text(text, self.pill(), self.style.clone(), FOREGROUND)
    }

    fn entrance(&self) -> Option<Animation> {
        Some(Animation {
            property: AnimatedProperty::OffsetY,
            from: -(MARGIN_TOP + HEIGHT),
            to: 0.0,
            duration: Duration::from_millis(250),
            easing: Easing::EaseOutCubic,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::LocalTime;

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
    fn shows_zero_padded_time() {
        let clock = Clock::new(&FixedWidth).unwrap();
        let state = State {
            time: Some(LocalTime {
                hour: 7,
                minute: 3,
                second: 9,
            }),
        };
        assert_eq!(texts(&clock.render(&state)), ["07:03:09"]);
    }

    #[test]
    fn shows_placeholder_before_first_tick() {
        let clock = Clock::new(&FixedWidth).unwrap();
        assert_eq!(texts(&clock.render(&State::default())), [PLACEHOLDER]);
    }

    #[test]
    fn is_sized_from_text_and_centered() {
        let clock = Clock::new(&FixedWidth).unwrap();
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 600.0,
        };
        let bounds = clock.bounds(screen);
        assert_eq!(bounds.width, 8.0 * 8.0 + 2.0 * PADDING_X);
        assert_eq!(bounds.x, (1000.0 - bounds.width) / 2.0);
        assert_eq!(bounds.y, 0.0);
    }

    #[test]
    fn same_time_gives_same_scene() {
        let clock = Clock::new(&FixedWidth).unwrap();
        let state = State {
            time: Some(LocalTime {
                hour: 1,
                minute: 2,
                second: 3,
            }),
        };
        assert_eq!(clock.render(&state), clock.render(&state));
    }
}
