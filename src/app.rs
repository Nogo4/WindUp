use std::collections::HashSet;

use crate::components::Component;
use crate::event::{Event, Topic};
use crate::render::{Backend, LayerId, Rect, Scene};
use crate::state::State;

struct Mounted {
    component: Box<dyn Component>,
    layer: LayerId,
    /// What is currently on screen, to skip redraws that would change nothing.
    scene: Scene,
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

    pub fn mount(&mut self, component: Box<dyn Component>, screen: Rect) -> anyhow::Result<()> {
        let layer = self.backend.create_layer(component.bounds(screen))?;
        let scene = component.render(&self.state);
        self.backend.draw(layer, &scene)?;
        if let Some(animation) = component.entrance() {
            self.backend.animate(layer, &animation)?;
        }
        self.backend.commit()?;
        self.mounted.push(Mounted {
            component,
            layer,
            scene,
        });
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

    pub fn handle(&mut self, event: Event) {
        log::debug!("{event:?}");
        self.state.apply(&event);
        let topic = event.topic();
        let mut changed = false;
        for mounted in &mut self.mounted {
            if !mounted.component.subscriptions().contains(&topic) {
                continue;
            }
            let scene = mounted.component.render(&self.state);
            if scene == mounted.scene {
                continue;
            }
            match self.backend.draw(mounted.layer, &scene) {
                Ok(()) => {
                    mounted.scene = scene;
                    changed = true;
                }
                Err(e) => log::error!("drawing {:?}: {e:#}", mounted.layer),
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
    use crate::event::LocalTime;
    use crate::render::{Animation, Size, TextMeasurer, TextStyle};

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
        fn create_layer(&mut self, _: Rect) -> anyhow::Result<LayerId> {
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
    }

    /// Shows only the minute, so a tick within the same minute changes nothing.
    struct MinuteDisplay;

    impl Component for MinuteDisplay {
        fn subscriptions(&self) -> &'static [Topic] {
            &[Topic::Time]
        }
        fn bounds(&self, _: Rect) -> Rect {
            Rect::default()
        }
        fn render(&self, state: &State) -> Scene {
            let minute = state.time.map(|t| t.minute.to_string()).unwrap_or_default();
            Scene::new().text(
                minute,
                Rect::default(),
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

    fn tick(minute: u8, second: u8) -> Event {
        Event::Tick(LocalTime {
            hour: 0,
            minute,
            second,
        })
    }

    #[test]
    fn redraws_only_when_the_scene_changes() {
        let draws = Rc::new(RefCell::new(Vec::new()));
        let backend = FakeBackend {
            draws: draws.clone(),
            layers: 0,
        };
        let mut app = App::new(Box::new(backend));
        app.mount(Box::new(MinuteDisplay), Rect::default()).unwrap();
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
        app.mount(Box::new(MinuteDisplay), Rect::default()).unwrap();
        assert_eq!(app.topics(), HashSet::from([Topic::Time]));
    }
}
