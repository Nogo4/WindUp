//! The bar's workspace buttons: one per existing workspace, the shown ones highlighted. A click
//! shows the workspace.

use super::style::Style;
use crate::components::{Action, Response, Widget};
use crate::config::WorkspacesModuleConfig;
use crate::model::{MouseButton, State, Topic, WorkspaceInfo};
use crate::render::*;

pub struct Workspaces {
    config: WorkspacesModuleConfig,
    style: Style,
    /// The monitor the bar is on: only its workspaces are listed.
    monitor: String,
    workspaces: Vec<WorkspaceInfo>,
    hovered: Option<usize>,
}

impl Workspaces {
    pub fn new(config: &WorkspacesModuleConfig, style: Style, monitor: &str) -> Self {
        Self {
            config: config.clone(),
            style,
            monitor: monitor.to_owned(),
            workspaces: Vec::new(),
            hovered: None,
        }
    }

    fn layout(&self, area: Rect) -> Vec<Rect> {
        let step = self.config.button_width + self.config.gap;
        (0..self.workspaces.len())
            .map(|i| Rect {
                x: area.x + self.style.padding + i as f32 * step,
                y: area.y,
                width: self.config.button_width,
                height: area.height,
            })
            .collect()
    }

    fn label(&self, number: u32) -> String {
        self.config
            .labels
            .get(number as usize - 1)
            .cloned()
            .unwrap_or_else(|| number.to_string())
    }
}

impl Widget for Workspaces {
    fn subscriptions(&self) -> &'static [Topic] {
        &[Topic::Workspaces]
    }

    fn natural_size(&self) -> Size {
        let count = self.workspaces.len() as f32;
        Size {
            width: count * self.config.button_width
                + (count - 1.0).max(0.0) * self.config.gap
                + 2.0 * self.style.padding,
            height: 0.0,
        }
    }

    fn update(&mut self, state: &State) -> bool {
        let mine: Vec<WorkspaceInfo> = state
            .workspaces
            .iter()
            .filter(|w| w.monitor == self.monitor)
            .cloned()
            .collect();
        if mine == self.workspaces {
            return false;
        }
        if mine.len() != self.workspaces.len() {
            self.hovered = None;
        }
        self.workspaces = mine;
        true
    }

    fn render(&self, area: Rect) -> Scene {
        let mut scene = self.style.background(Scene::new(), area);
        for (i, (workspace, rect)) in self.workspaces.iter().zip(self.layout(area)).enumerate() {
            let background = if workspace.focused {
                Some(self.config.active)
            } else if workspace.urgent {
                Some(self.config.urgent)
            } else if self.hovered == Some(i) {
                Some(self.config.hover)
            } else if workspace.shown {
                Some(self.config.shown)
            } else {
                None
            };
            if let Some(color) = background {
                scene = scene.rounded_rect(rect, self.config.button_radius, color);
            }
            // Hidden workspaces fade a little, like Waybar's.
            let foreground = if workspace.shown {
                self.style.foreground
            } else {
                self.style.foreground.with_alpha(0.6)
            };
            scene = scene.text(
                self.label(workspace.number),
                rect,
                self.style.font.clone(),
                foreground,
            );
        }
        scene
    }

    fn interactive(&self) -> bool {
        true
    }

    fn pointer(&mut self, input: LayerInput, area: Rect) -> Response {
        if !input.kind.is_pointer() {
            return Response::default();
        }
        let under = match input.kind {
            InputKind::Leave => None,
            _ => self
                .layout(area)
                .iter()
                .position(|rect| rect.contains(input.x, input.y)),
        };
        let mut response = Response {
            redraw: under != self.hovered,
            ..Response::default()
        };
        self.hovered = under;
        if let (InputKind::Release(MouseButton::Left), Some(i)) = (input.kind, under) {
            response.action = Some(Action::Workspace {
                monitor: self.monitor.clone(),
                number: self.workspaces[i].number,
            });
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BarConfig;

    const AREA: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 200.0,
        height: 40.0,
    };

    fn module() -> Workspaces {
        let bar = BarConfig::default();
        let config = WorkspacesModuleConfig {
            padding: Some(0.0),
            labels: vec!["one".into()],
            ..WorkspacesModuleConfig::default()
        };
        let mut module = Workspaces::new(&config, Style::resolve(&bar, &config.style()), "A");
        let info = |monitor: &str, number, shown, focused| WorkspaceInfo {
            monitor: monitor.into(),
            number,
            shown,
            focused,
            urgent: false,
            windows: 1,
        };
        let state = State {
            workspaces: vec![
                info("A", 1, true, true),
                info("A", 3, false, false),
                info("B", 1, true, false),
            ],
            ..State::default()
        };
        assert!(module.update(&state));
        assert!(!module.update(&state));
        module
    }

    #[test]
    fn one_button_per_workspace_of_its_monitor_with_its_label() {
        let module = module();
        assert_eq!(module.natural_size().width, 28.0 * 2.0 + 4.0);
        assert_eq!(module.label(1), "one");
        assert_eq!(module.label(3), "3");
    }

    #[test]
    fn a_click_shows_the_workspace() {
        let mut module = module();
        let second = 28.0 + 4.0 + 10.0;
        let hover = module.pointer(LayerInput::at(InputKind::Move, second, 20.0), AREA);
        assert!(hover.redraw);
        let click = module.pointer(
            LayerInput::at(InputKind::Release(MouseButton::Left), second, 20.0),
            AREA,
        );
        assert_eq!(
            click.action,
            Some(Action::Workspace {
                monitor: "A".into(),
                number: 3
            })
        );
    }
}
