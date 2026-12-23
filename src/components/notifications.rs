use std::collections::HashSet;

use super::{Component, Widget, outset};
use crate::config::{NotificationsConfig, Position, Sides};
use crate::model::{LocalTime, Notification, NotificationId, State, Topic};
use crate::render::*;

/// Used when the width is `auto`: notifications have no natural width, their text is cut.
const AUTO_WIDTH: f32 = 360.0;

/// The application name is drawn smaller than the title and body.
const APP_SCALE: f32 = 0.8;

/// The notifications that just arrived, stacked from the edge the component is placed against,
/// newest nearest to it. Each one goes away after a while, or when dismissed in Windows.
///
/// The ones already in the notification center when WindUp starts are not shown: they are old
/// news.
pub struct Notifications {
    duration: u32,
    max: usize,
    gap: f32,
    padding: f32,
    frame: Frame,
    foreground: Color,
    /// The application name: the foreground, faded.
    secondary: Color,
    app_style: TextStyle,
    title_style: TextStyle,
    body_style: TextStyle,
    /// The height of one line in each style, in the same order.
    lines: [f32; 3],
    from_top: bool,
    /// Newest first.
    shown: Vec<Shown>,
    /// What the notification center held at the last update; `None` until it was read.
    known: Option<HashSet<NotificationId>>,
    /// To count the seconds: each new tick is one.
    last_tick: Option<LocalTime>,
}

struct Shown {
    notification: Notification,
    /// Seconds left on screen; `None` stays until dismissed.
    remaining: Option<u32>,
}

impl Notifications {
    pub fn component(
        config: NotificationsConfig,
        measurer: &dyn TextMeasurer,
    ) -> anyhow::Result<Component> {
        let style = |size: f32, weight: u16| TextStyle {
            family: config.font.family.clone(),
            size,
            weight,
            align: TextAlign::Leading,
        };
        let app_style = style(config.font.size * APP_SCALE, 400);
        let title_style = style(config.font.size, config.font.weight);
        let body_style = style(config.font.size, 400);
        // A line with an ascender and a descender gives the height of any line.
        let line = |style: &TextStyle| -> anyhow::Result<f32> {
            Ok(measurer.measure("Ag", style)?.height.ceil())
        };
        let lines = [line(&app_style)?, line(&title_style)?, line(&body_style)?];
        let foreground = config.foreground;
        let frame = Frame {
            background: Some(config.background),
            border: config.border,
            border_width: config.border_width,
            corners: config.radius,
            shadow: config.shadow,
        };
        let notifications = Self {
            duration: config.duration,
            max: config.max,
            gap: config.gap,
            padding: config.padding,
            frame,
            foreground,
            secondary: Color {
                a: foreground.a * 0.7,
                ..foreground
            },
            app_style,
            title_style,
            body_style,
            lines,
            from_top: matches!(
                config.position,
                Position::TopLeft | Position::TopCenter | Position::TopRight
            ),
            shown: Vec::new(),
            known: None,
            last_tick: None,
        };
        Ok(Component {
            name: "notifications".into(),
            position: config.position,
            margin: Sides::all(config.margin),
            offset: config.offset,
            outset: outset(&frame),
            width: config.width,
            height: config.height,
            // The layer is empty when it appears: each notification would need its own.
            entrance: None,
            retreat: None,
            widget: Box::new(notifications),
        })
    }

    fn card_height(&self) -> f32 {
        2.0 * self.padding + self.lines.iter().sum::<f32>()
    }

    /// One second passed for each new tick.
    fn count_down(&mut self, time: Option<LocalTime>) -> bool {
        let ticked = self.last_tick.is_some() && time != self.last_tick;
        self.last_tick = time;
        if !ticked {
            return false;
        }
        for shown in &mut self.shown {
            if let Some(remaining) = &mut shown.remaining {
                *remaining = remaining.saturating_sub(1);
            }
        }
        let before = self.shown.len();
        self.shown.retain(|s| s.remaining != Some(0));
        self.shown.len() != before
    }

    /// Shows what arrived since the last update and drops what was dismissed.
    fn follow(&mut self, center: &[Notification]) -> bool {
        let ids: HashSet<NotificationId> = center.iter().map(|n| n.id).collect();
        let mut changed = false;
        if let Some(known) = &self.known {
            // The center is newest first: the oldest new one goes in first, so the newest
            // ends up on top.
            for notification in center.iter().rev().filter(|n| !known.contains(&n.id)) {
                self.shown.insert(
                    0,
                    Shown {
                        notification: notification.clone(),
                        remaining: (self.duration > 0).then_some(self.duration),
                    },
                );
                changed = true;
            }
        }
        self.known = Some(ids);
        let known = self.known.as_ref().expect("just set");
        let before = self.shown.len();
        self.shown.retain(|s| known.contains(&s.notification.id));
        self.shown.truncate(self.max);
        changed || self.shown.len() != before
    }

    fn card(&self, scene: Scene, notification: &Notification, rect: Rect) -> Scene {
        let x = rect.x + self.padding;
        let width = (rect.width - 2.0 * self.padding).max(0.0);
        let [app_line, title_line, body_line] = self.lines;
        let line = |y: f32, height: f32| Rect {
            x,
            y,
            width,
            height,
        };
        let top = rect.y + self.padding;
        // Each text is one line, cut with an ellipsis: line breaks in the body would overflow.
        let body = notification
            .body
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        scene
            .framed(rect, &self.frame)
            .text(
                notification.app.clone(),
                line(top, app_line),
                self.app_style.clone(),
                self.secondary,
            )
            .text(
                notification.title.clone(),
                line(top + app_line, title_line),
                self.title_style.clone(),
                self.foreground,
            )
            .text(
                body,
                line(top + app_line + title_line, body_line),
                self.body_style.clone(),
                self.foreground,
            )
    }
}

impl Widget for Notifications {
    fn subscriptions(&self) -> &'static [Topic] {
        &[Topic::Notifications, Topic::Time]
    }

    fn natural_size(&self) -> Size {
        let count = self.max as f32;
        Size {
            width: AUTO_WIDTH,
            height: count * self.card_height() + (count - 1.0) * self.gap,
        }
    }

    fn update(&mut self, state: &State) -> bool {
        let expired = self.count_down(state.time);
        let followed = match &state.notifications {
            Some(center) => self.follow(center),
            None => false,
        };
        expired || followed
    }

    fn render(&self, area: Rect) -> Scene {
        let height = self.card_height();
        self.shown
            .iter()
            .enumerate()
            .fold(Scene::new(), |scene, (i, shown)| {
                let offset = i as f32 * (height + self.gap);
                let y = if self.from_top {
                    area.y + offset
                } else {
                    area.y + area.height - offset - height
                };
                let rect = Rect {
                    x: area.x,
                    y,
                    width: area.width,
                    height,
                };
                self.card(scene, &shown.notification, rect)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line is as tall as the font size.
    struct FixedHeight;

    impl TextMeasurer for FixedHeight {
        fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size> {
            Ok(Size {
                width: 8.0 * text.chars().count() as f32,
                height: style.size,
            })
        }
    }

    fn config() -> NotificationsConfig {
        NotificationsConfig {
            duration: 3,
            max: 2,
            gap: 4.0,
            padding: 10.0,
            ..Default::default()
        }
    }

    fn component(config: NotificationsConfig) -> Component {
        Notifications::component(config, &FixedHeight).unwrap()
    }

    fn notification(id: u32) -> Notification {
        Notification {
            id: NotificationId(id),
            app: "Mail".into(),
            title: format!("title {id}"),
            body: format!("line one\nline two {id}"),
        }
    }

    /// The notification center holding `ids`, newest first, at second `second`.
    fn state(ids: &[u32], second: u8) -> State {
        State {
            time: Some(LocalTime {
                hour: 0,
                minute: 0,
                second,
                ..Default::default()
            }),
            notifications: Some(ids.iter().copied().map(notification).collect()),
            ..State::default()
        }
    }

    fn titles(component: &Component) -> Vec<String> {
        component
            .render()
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::Text { text, .. } if text.starts_with("title") => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn notifications_found_at_startup_are_not_shown() {
        let mut c = component(config());
        assert!(!c.update(&State::default()));
        assert!(!c.update(&state(&[2, 1], 0)));
        assert!(titles(&c).is_empty());
    }

    #[test]
    fn new_notifications_are_stacked_newest_first() {
        let mut c = component(config());
        c.update(&state(&[1], 0));
        assert!(c.update(&state(&[3, 2, 1], 0)));
        assert_eq!(titles(&c), ["title 3", "title 2"]);
    }

    #[test]
    fn only_the_newest_fit() {
        let mut c = component(config());
        c.update(&state(&[], 0));
        c.update(&state(&[1], 0));
        c.update(&state(&[2, 1], 0));
        c.update(&state(&[3, 2, 1], 0));
        assert_eq!(titles(&c), ["title 3", "title 2"]);
    }

    #[test]
    fn notifications_go_away_after_their_duration() {
        let mut c = component(config());
        c.update(&state(&[], 0));
        c.update(&state(&[1], 0));
        assert!(!c.update(&state(&[1], 1)));
        assert!(!c.update(&state(&[1], 2)));
        assert!(c.update(&state(&[1], 3)));
        assert!(titles(&c).is_empty());
    }

    #[test]
    fn zero_duration_keeps_them_until_dismissed() {
        let mut c = component(NotificationsConfig {
            duration: 0,
            ..config()
        });
        c.update(&state(&[], 0));
        c.update(&state(&[1], 0));
        for second in 1..60 {
            c.update(&state(&[1], second));
        }
        assert_eq!(titles(&c), ["title 1"]);
        assert!(c.update(&state(&[], 0)));
        assert!(titles(&c).is_empty());
    }

    #[test]
    fn dismissed_notifications_go_away() {
        let mut c = component(config());
        c.update(&state(&[], 0));
        c.update(&state(&[2, 1], 0));
        assert!(c.update(&state(&[2], 0)));
        assert_eq!(titles(&c), ["title 2"]);
    }

    #[test]
    fn body_is_drawn_on_one_line() {
        let mut c = component(config());
        c.update(&state(&[], 0));
        c.update(&state(&[1], 0));
        let scene = c.render();
        assert!(scene.commands().iter().any(
            |cmd| matches!(cmd, DrawCommand::Text { text, .. } if text == "line one line two 1")
        ));
    }

    #[test]
    fn auto_height_has_room_for_max_notifications() {
        // Lines of 14 × 0.8, 14 and 14, rounded up, plus twice the padding.
        let card = 12.0 + 14.0 + 14.0 + 20.0;
        assert_eq!(component(config()).size().height, 2.0 * card + 4.0);
    }

    #[test]
    fn stacks_from_the_bottom_when_placed_at_the_bottom() {
        let mut c = component(NotificationsConfig {
            position: Position::BottomRight,
            ..config()
        });
        c.update(&state(&[], 0));
        c.update(&state(&[1], 0));
        let scene = c.render();
        let Some(DrawCommand::RoundedRect { rect, .. }) = scene.commands().first() else {
            panic!("no card");
        };
        let size = c.size();
        // At the bottom, the margin is below the area: the card touches the area's bottom.
        assert_eq!(rect.y + rect.height, size.height);
    }
}
