use std::time::Duration;

use super::{Action, Component, Entrance, Response, Widget};
use crate::config::{BarConfig, Edge, Length, Position};
use crate::model::{MouseButton, State, Task, Topic, WindowId};
use crate::render::*;

/// A strip along one edge of the screen, with a button per open window in the middle.
pub struct Bar {
    radius: f32,
    background: Color,
    active: Color,
    hover: Color,
    icon_size: f32,
    button_padding: f32,
    gap: f32,
    size: Size,
    tasks: Vec<Task>,
    focused: Option<WindowId>,
    /// The index of the button under the pointer.
    hovered: Option<usize>,
}

impl Bar {
    /// `screen` is the monitor the bar spans, in DIPs.
    pub fn component(config: BarConfig, screen: Rect) -> Component {
        let size = Size {
            width: (screen.width - 2.0 * config.margin).max(0.0),
            height: config.height,
        };
        let bar = Self {
            radius: config.radius,
            background: config.background,
            active: config.active,
            hover: config.hover,
            icon_size: config.icon_size,
            button_padding: config.button_padding,
            gap: config.gap,
            size,
            tasks: Vec::new(),
            focused: None,
            hovered: None,
        };
        Component {
            name: "bar".into(),
            position: match config.edge {
                Edge::Top => Position::TopCenter,
                Edge::Bottom => Position::BottomCenter,
            },
            margin: config.margin,
            width: Length::Fixed(size.width),
            height: Length::Fixed(size.height),
            entrance: Some(Entrance {
                duration: Duration::from_millis(config.animation.duration),
                easing: config.animation.easing,
            }),
            widget: Box::new(bar),
        }
    }

    /// One square button per task, side by side and centered in `area`.
    fn buttons(&self, area: Rect) -> Vec<Rect> {
        let side = self.icon_size + 2.0 * self.button_padding;
        let count = self.tasks.len() as f32;
        let total = count * side + (count - 1.0).max(0.0) * self.gap;
        let start = area.x + ((area.width - total) / 2.0).max(0.0);
        let y = area.y + (area.height - side) / 2.0;
        (0..self.tasks.len())
            .map(|i| Rect {
                x: start + i as f32 * (side + self.gap),
                y,
                width: side,
                height: side,
            })
            .collect()
    }
}

impl Widget for Bar {
    fn subscriptions(&self) -> &'static [Topic] {
        // Windows: the focus moves.
        &[Topic::Tasks, Topic::Windows]
    }

    fn natural_size(&self) -> Size {
        self.size
    }

    fn update(&mut self, state: &State) -> bool {
        let changed = self.tasks != state.tasks || self.focused != state.focused;
        if changed {
            if self.tasks.len() != state.tasks.len() {
                // The buttons moved: the pointer is over another one, known at its next move.
                self.hovered = None;
            }
            self.tasks = state.tasks.clone();
            self.focused = state.focused;
        }
        changed
    }

    fn interactive(&self) -> bool {
        true
    }

    fn pointer(&mut self, input: PointerInput, area: Rect) -> Response {
        let under = match input.kind {
            PointerKind::Leave => None,
            _ => self
                .buttons(area)
                .iter()
                .position(|button| button.contains(input.x, input.y)),
        };
        let redraw = under != self.hovered;
        self.hovered = under;
        // Like Windows: a click on the focused window's button minimizes it.
        let action = match (input.kind, under) {
            (PointerKind::Release(MouseButton::Left), Some(i)) => {
                let window = self.tasks[i].window;
                Some(if self.focused == Some(window) {
                    Action::Minimize(window)
                } else {
                    Action::Focus(window)
                })
            }
            _ => None,
        };
        Response { redraw, action }
    }

    fn render(&self, area: Rect) -> Scene {
        let mut scene = Scene::new().rounded_rect(area, self.radius, self.background);
        for (i, (task, button)) in self.tasks.iter().zip(self.buttons(area)).enumerate() {
            let color = if self.focused == Some(task.window) {
                Some(self.active)
            } else if self.hovered == Some(i) {
                Some(self.hover)
            } else {
                None
            };
            if let Some(color) = color {
                scene = scene.rounded_rect(button, 8.0, color);
            }
            if let Some(icon) = task.icon {
                let inset = self.button_padding;
                scene = scene.image(
                    icon,
                    Rect {
                        x: button.x + inset,
                        y: button.y + inset,
                        width: self.icon_size,
                        height: self.icon_size,
                    },
                );
            }
        }
        scene
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };

    fn task(id: isize) -> Task {
        Task {
            window: WindowId(id),
            title: id.to_string(),
            icon: None,
        }
    }

    fn state(ids: &[isize], focused: Option<isize>) -> State {
        State {
            tasks: ids.iter().map(|&id| task(id)).collect(),
            focused: focused.map(WindowId),
            ..State::default()
        }
    }

    fn bar() -> Component {
        Bar::component(BarConfig::default(), SCREEN)
    }

    #[test]
    fn flush_bar_spans_the_bottom_edge() {
        let bounds = bar().bounds(SCREEN);
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (0.0, 1080.0 - 44.0, 1920.0, 44.0)
        );
    }

    #[test]
    fn margin_makes_it_float() {
        let config = BarConfig {
            edge: Edge::Top,
            margin: 10.0,
            ..BarConfig::default()
        };
        let bounds = Bar::component(config, SCREEN).bounds(SCREEN);
        assert_eq!((bounds.x, bounds.y, bounds.width), (10.0, 0.0, 1900.0));
        // The margin on the edge side belongs to the layer.
        assert_eq!(bounds.height, 54.0);
    }

    #[test]
    fn redraws_only_when_tasks_or_focus_change() {
        let mut bar = bar();
        assert!(!bar.update(&State::default()));
        assert!(bar.update(&state(&[1, 2], None)));
        assert!(!bar.update(&state(&[1, 2], None)));
        assert!(bar.update(&state(&[1, 2], Some(2))));
        assert!(bar.update(&state(&[1], Some(2))));
    }

    #[test]
    fn buttons_are_centered_side_by_side() {
        let mut bar = bar();
        bar.update(&state(&[1, 2, 3], None));
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 44.0,
        };
        // 24 + 2 × 8 = 40 per button, 4 between: 128 in all.
        let widget = Bar {
            radius: 0.0,
            background: Color::rgba(0, 0, 0, 1.0),
            active: Color::rgba(0, 0, 0, 1.0),
            hover: Color::rgba(0, 0, 0, 1.0),
            icon_size: 24.0,
            button_padding: 8.0,
            gap: 4.0,
            size: Size::default(),
            tasks: vec![task(1), task(2), task(3)],
            focused: None,
            hovered: None,
        };
        let buttons = widget.buttons(area);
        assert_eq!(buttons.len(), 3);
        assert_eq!(buttons[0].x, (1000.0 - 128.0) / 2.0);
        assert_eq!(buttons[1].x - buttons[0].x, 44.0);
        assert_eq!(buttons[0].y, 2.0);
    }

    /// The center of the `index`-th of `count` buttons of the default bar on `SCREEN`.
    fn center(index: usize, count: usize) -> (f32, f32) {
        let (side, gap) = (40.0, 4.0);
        let total = count as f32 * side + (count as f32 - 1.0) * gap;
        let x = (1920.0 - total) / 2.0 + index as f32 * (side + gap) + side / 2.0;
        (x, 22.0)
    }

    fn input(kind: PointerKind, (x, y): (f32, f32)) -> PointerInput {
        PointerInput { kind, x, y }
    }

    #[test]
    fn click_focuses_or_minimizes() {
        let mut bar = bar();
        bar.update(&state(&[1, 2], Some(1)));
        let left = PointerKind::Release(MouseButton::Left);
        let response = bar.pointer(input(left, center(1, 2)));
        assert_eq!(response.action, Some(Action::Focus(WindowId(2))));
        let response = bar.pointer(input(left, center(0, 2)));
        assert_eq!(response.action, Some(Action::Minimize(WindowId(1))));
        // Between buttons, or another button of the mouse: nothing.
        let right = PointerKind::Release(MouseButton::Right);
        assert_eq!(bar.pointer(input(right, center(1, 2))).action, None);
        assert_eq!(bar.pointer(input(left, (5.0, 22.0))).action, None);
    }

    #[test]
    fn hover_redraws_only_when_the_button_changes() {
        let mut bar = bar();
        bar.update(&state(&[1, 2], None));
        assert!(bar.pointer(input(PointerKind::Move, center(0, 2))).redraw);
        let (x, y) = center(0, 2);
        assert!(!bar.pointer(input(PointerKind::Move, (x + 1.0, y))).redraw);
        assert!(bar.pointer(input(PointerKind::Move, center(1, 2))).redraw);
        assert!(bar.pointer(input(PointerKind::Leave, (0.0, 0.0))).redraw);
    }
}
