use std::collections::HashSet;

use crate::components::{Action, Component};
use crate::model::{Event, State, Topic};
use crate::render::{Backend, LayerId, Rect};

struct Mounted {
    component: Component,
    layer: LayerId,
}

/// Ties events, state, components and the rendering backend together.
pub struct App {
    state: State,
    backend: Box<dyn Backend>,
    mounted: Vec<Mounted>,
}

impl App {
    pub fn new(backend: Box<dyn Backend>) -> Self {
        Self {
            state: State::default(),
            backend,
            mounted: Vec::new(),
        }
    }

    pub fn backend(&self) -> &dyn Backend {
        &*self.backend
    }

    pub fn mount(&mut self, mut component: Component, screen: Rect) -> anyhow::Result<()> {
        // A component created after the first events shows the current values right away.
        component.update(&self.state);
        let layer = self
            .backend
            .create_layer(component.bounds(screen), component.interactive())?;
        self.backend.draw(layer, &component.render())?;
        if let Some(animation) = component.entrance() {
            self.backend.animate(layer, &animation)?;
        }
        self.backend.commit()?;
        self.mounted.push(Mounted { component, layer });
        Ok(())
    }

    /// The union of what mounted components need: only these sources get started.
    pub fn topics(&self) -> HashSet<Topic> {
        self.mounted
            .iter()
            .flat_map(|m| m.component.subscriptions())
            .copied()
            .collect()
    }

    /// Hands the pointer input recorded since the last call to the components it happened
    /// over. Returns what they asked the system to do.
    pub fn pointer_input(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut changed = false;
        for (layer, input) in self.backend.take_input() {
            let Some(mounted) = self.mounted.iter_mut().find(|m| m.layer == layer) else {
                continue;
            };
            let response = mounted.component.pointer(input);
            actions.extend(response.action);
            if !response.redraw {
                continue;
            }
            let component = &mounted.component;
            match self.backend.draw(mounted.layer, &component.render()) {
                Ok(()) => changed = true,
                Err(e) => log::error!("drawing {}: {e:#}", component.name),
            }
        }
        if changed && let Err(e) = self.backend.commit() {
            log::error!("commit: {e:#}");
        }
        actions
    }

    pub fn handle(&mut self, event: Event) {
        log::debug!("{event:?}");
        self.state.apply(&event);
        let topic = event.topic();
        let mut changed = false;
        for mounted in &mut self.mounted {
            let component = &mut mounted.component;
            if !component.subscriptions().contains(&topic) || !component.update(&self.state) {
                continue;
            }
            match self.backend.draw(mounted.layer, &component.render()) {
                Ok(()) => changed = true,
                Err(e) => log::error!("drawing {}: {e:#}", component.name),
            }
        }
        if changed && let Err(e) = self.backend.commit() {
            log::error!("commit: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::components::Widget;
    use crate::config::{Length, Position};
    use crate::model::LocalTime;
    use crate::render::{Animation, Scene, Size, TextMeasurer, TextStyle};

    /// Records how many times each layer was drawn.
    #[derive(Default)]
    struct FakeBackend {
        draws: Rc<RefCell<Vec<LayerId>>>,
        layers: usize,
    }

    impl TextMeasurer for FakeBackend {
        fn measure(&self, _: &str, _: &TextStyle) -> anyhow::Result<Size> {
            Ok(Size::default())
        }
    }

    impl Backend for FakeBackend {
        fn create_layer(&mut self, _: Rect, _: bool) -> anyhow::Result<LayerId> {
            self.layers += 1;
            Ok(LayerId(self.layers - 1))
        }
        fn draw(&mut self, layer: LayerId, _: &Scene) -> anyhow::Result<()> {
            self.draws.borrow_mut().push(layer);
            Ok(())
        }
        fn animate(&mut self, _: LayerId, _: &Animation) -> anyhow::Result<()> {
            Ok(())
        }
        fn commit(&mut self) -> anyhow::Result<()> {
            Ok(())
        }
        fn take_input(&mut self) -> Vec<(LayerId, crate::render::PointerInput)> {
            Vec::new()
        }
    }

    /// Shows only the minute, so a tick within the same minute changes nothing.
    #[derive(Default)]
    struct MinuteDisplay {
        minute: Option<u8>,
    }

    impl Widget for MinuteDisplay {
        fn subscriptions(&self) -> &'static [Topic] {
            &[Topic::Time]
        }
        fn natural_size(&self) -> Size {
            Size::default()
        }
        fn update(&mut self, state: &State) -> bool {
            let minute = state.time.map(|t| t.minute);
            let changed = minute != self.minute;
            self.minute = minute;
            changed
        }
        fn render(&self, area: Rect) -> Scene {
            let minute = self.minute.map(|m| m.to_string()).unwrap_or_default();
            Scene::new().text(
                minute,
                area,
                TextStyle {
                    family: String::new(),
                    size: 1.0,
                    weight: 400,
                    align: crate::render::TextAlign::Center,
                },
                crate::render::Color::rgba(0, 0, 0, 1.0),
            )
        }
    }

    fn minutes() -> Component {
        Component {
            name: "minutes".into(),
            position: Position::TopLeft,
            margin: 0.0,
            width: Length::Auto,
            height: Length::Auto,
            entrance: None,
            widget: Box::new(MinuteDisplay::default()),
        }
    }

    fn tick(minute: u8, second: u8) -> Event {
        Event::Tick(LocalTime {
            hour: 0,
            minute,
            second,
        })
    }

    #[test]
    fn redraws_only_when_the_widget_changes() {
        let draws = Rc::new(RefCell::new(Vec::new()));
        let backend = FakeBackend {
            draws: draws.clone(),
            layers: 0,
        };
        let mut app = App::new(Box::new(backend));
        app.mount(minutes(), Rect::default()).unwrap();
        assert_eq!(draws.borrow().len(), 1, "initial draw");

        app.handle(tick(1, 0));
        app.handle(tick(1, 1));
        app.handle(tick(1, 2));
        app.handle(tick(2, 0));
        assert_eq!(draws.borrow().len(), 3, "one draw per distinct minute");
    }

    #[test]
    fn topics_come_from_mounted_components() {
        let mut app = App::new(Box::new(FakeBackend::default()));
        assert!(app.topics().is_empty());
        app.mount(minutes(), Rect::default()).unwrap();
        assert_eq!(app.topics(), HashSet::from([Topic::Time]));
    }
}
