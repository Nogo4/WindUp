use std::collections::HashSet;
use std::time::Instant;

use crate::components::launcher::Launcher;
use crate::components::popup::{self, MenuView, TooltipView};
use crate::components::{Action, Component, MenuRequest, Tip, TooltipRequest};
use crate::config::LauncherConfig;
use crate::model::{Event, State, Topic};
use crate::render::{
    Animation, Backend, InputKind, LayerId, LayerKind, Rect, Scene, Screen, Size, TextStyle,
};

struct Mounted {
    component: Component,
    layer: LayerId,
    /// Where its layer is, in the DIPs of its monitor.
    bounds: Rect,
    /// The monitor it is on: its popups stay within it.
    screen: Screen,
    /// Put away, as last told to the backend.
    hidden: bool,
    /// Lets clicks through, as last told to the backend.
    passive: bool,
    /// The last slide given to the backend and when: where the layer is during it, to start
    /// the next one from there.
    motion: Option<(Animation, Instant)>,
}

/// A popup on screen: its layer, and where its box is in that layer.
struct Shown<V> {
    layer: LayerId,
    area: Rect,
    view: V,
    /// The mounted component it belongs to, which stays out while it is open.
    owner: usize,
}

/// The launcher on screen: its layer, and where its box is in that layer.
struct OpenLauncher {
    layer: LayerId,
    area: Rect,
    view: Launcher,
}

/// Ties events, state, components and the rendering backend together.
pub struct App {
    state: State,
    backend: Box<dyn Backend>,
    mounted: Vec<Mounted>,
    menu: Option<Shown<MenuView>>,
    tooltip: Option<Shown<TooltipView>>,
    /// `None` without a `[launcher]` section.
    launcher_config: Option<LauncherConfig>,
    launcher: Option<OpenLauncher>,
}

impl App {
    pub fn new(backend: Box<dyn Backend>, launcher: Option<LauncherConfig>) -> Self {
        Self {
            state: State::default(),
            backend,
            mounted: Vec::new(),
            menu: None,
            tooltip: None,
            launcher_config: launcher,
            launcher: None,
        }
    }

    pub fn backend(&self) -> &dyn Backend {
        &*self.backend
    }

    pub fn mount(&mut self, mut component: Component, screen: Screen) -> anyhow::Result<()> {
        // A component created after the first events shows the current values right away.
        component.update(&self.state);
        let bounds = component.bounds(screen.bounds);
        let passive = !component.interactive();
        let kind = if passive {
            LayerKind::Passive
        } else {
            LayerKind::Interactive
        };
        let layer = self.backend.create_layer(bounds, screen.scale, kind)?;
        self.backend.draw(layer, &component.render())?;
        let entrance = component.entrance();
        if let Some(animation) = &entrance {
            self.backend.animate(layer, animation)?;
        }
        self.backend.commit()?;
        self.mounted.push(Mounted {
            component,
            layer,
            bounds,
            screen,
            hidden: false,
            passive,
            motion: entrance.map(|animation| (animation, Instant::now())),
        });
        // A component that starts moving (a bar about to go away) needs its first frame.
        self.next_frame(self.mounted.len() - 1);
        Ok(())
    }

    /// Takes everything off the screens, to mount it again elsewhere. What is known about the
    /// system stays.
    pub fn unmount_all(&mut self) {
        self.close_menu();
        self.hide_tooltip();
        self.close_launcher();
        for mounted in std::mem::take(&mut self.mounted) {
            self.backend.remove_layer(mounted.layer);
        }
        self.commit(true);
    }

    /// The union of what the launcher and mounted components need: only these sources get
    /// started.
    pub fn topics(&self) -> HashSet<Topic> {
        self.mounted
            .iter()
            .flat_map(|m| m.component.subscriptions())
            .copied()
            .chain(self.launcher_config.as_ref().map(|_| Topic::Apps))
            .collect()
    }

    /// Hands the input recorded since the last call to the components and popups it happened
    /// over. Returns what they asked the system to do.
    pub fn pointer_input(&mut self) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut changed = false;
        let mut dirty: Vec<usize> = Vec::new();
        for (layer, input) in self.backend.take_input() {
            if let Some(menu) = &mut self.menu
                && menu.layer == layer
            {
                let response = menu.view.input(input, menu.area);
                actions.extend(response.action);
                if response.close {
                    self.close_menu();
                    changed = true;
                } else if response.redraw {
                    let scene = menu.view.render(menu.area);
                    changed |= self.draw(layer, &scene, "menu");
                }
                continue;
            }
            if let Some(launcher) = &mut self.launcher
                && launcher.layer == layer
            {
                let response = launcher
                    .view
                    .input(input, launcher.area, &measure(&*self.backend));
                actions.extend(response.action);
                if response.close {
                    changed |= self.close_launcher();
                } else if response.redraw {
                    changed |= self.draw_launcher();
                }
                continue;
            }
            let Some(index) = self.mounted.iter().position(|m| m.layer == layer) else {
                continue;
            };
            // A click elsewhere closes what is open, as with any menu.
            if matches!(input.kind, InputKind::Press(_)) {
                changed |= self.close_menu() | self.hide_tooltip();
            }
            let mounted = &mut self.mounted[index];
            let response = mounted.component.pointer(input);
            let bounds = mounted.bounds;
            // Drawn once after the whole batch: mouse moves come several at a time.
            if response.redraw && !dirty.contains(&index) {
                dirty.push(index);
            }
            if let Some(delay) = response.timer {
                self.backend.set_timer(layer, delay);
            }
            self.next_frame(index);
            match response.tip {
                Tip::Keep => {}
                // No tooltip over an open menu.
                Tip::Show(request) if self.menu.is_none() => {
                    changed |= self.show_tooltip(*request, bounds, index);
                }
                Tip::Show(_) => {}
                Tip::Hide => changed |= self.hide_tooltip(),
            }
            if let Some(request) = response.menu {
                self.hide_tooltip();
                self.close_menu();
                changed |= self.open_menu(request, bounds, index);
            }
            actions.extend(response.action);
        }
        for index in dirty {
            changed |= self.redraw(index);
        }
        changed |= self.sync_hidden();
        self.commit(changed);
        actions
    }

    pub fn handle(&mut self, event: Event) {
        log::debug!("{event:?}");
        // Another window got the focus: a menu that could not take the focus (Windows can
        // refuse it) never hears that the user clicked elsewhere.
        let mut changed = matches!(event, Event::WindowFocused(_)) && self.close_menu();
        self.state.apply(&event);
        if matches!(event, Event::Apps(_))
            && let Some(launcher) = &mut self.launcher
        {
            launcher.view.set_apps(self.state.apps.clone());
            changed |= self.draw_launcher();
        }
        let topic = event.topic();
        for i in 0..self.mounted.len() {
            let component = &mut self.mounted[i].component;
            if !component.subscriptions().contains(&topic) || !component.update(&self.state) {
                continue;
            }
            changed |= self.redraw(i);
            self.next_frame(i);
        }
        changed |= self.sync_hidden();
        self.commit(changed);
    }

    /// Draws a mounted component again, first moving its layer if its size or place changed
    /// (an `auto` width whose content grew). Returns whether it was drawn.
    fn redraw(&mut self, index: usize) -> bool {
        let mounted = &mut self.mounted[index];
        let bounds = mounted.component.bounds(mounted.screen.bounds);
        if bounds != mounted.bounds {
            match self.backend.resize_layer(mounted.layer, bounds) {
                Ok(()) => mounted.bounds = bounds,
                // Drawn anyway at its old size: cut, but still up to date.
                Err(e) => log::error!("resizing {}: {e:#}", mounted.component.name),
            }
        }
        let mounted = &self.mounted[index];
        let (scene, name) = (mounted.component.render(), mounted.component.name.clone());
        self.draw(mounted.layer, &scene, &name)
    }

    /// `toggle-bar`: every component that can be put away is, or comes back.
    pub fn toggle_hidden(&mut self) {
        let mut changed = false;
        for index in 0..self.mounted.len() {
            if self.mounted[index].component.toggle_hidden() {
                self.next_frame(index);
                changed = true;
            }
        }
        if changed {
            // Away, its menu and tooltip have nothing to belong to.
            self.close_menu();
            self.hide_tooltip();
        }
        changed |= self.sync_hidden();
        self.commit(changed);
    }

    /// Slides the components that were put away or brought back since the last call. One whose
    /// menu or tooltip is open stays out. Returns whether anything changed.
    fn sync_hidden(&mut self) -> bool {
        let mut changed = false;
        for index in 0..self.mounted.len() {
            let owns_popup = self.menu.as_ref().is_some_and(|m| m.owner == index)
                || self.tooltip.as_ref().is_some_and(|t| t.owner == index);
            let mounted = &mut self.mounted[index];
            let hidden = mounted.component.hidden() && !owns_popup;
            if hidden == mounted.hidden {
                continue;
            }
            let now = Instant::now();
            // Turned back halfway: from where it is now.
            let from = mounted
                .motion
                .as_ref()
                .map_or(0.0, |(animation, start)| animation.value(now - *start));
            let Some(animation) = mounted.component.retreat(from, hidden) else {
                continue;
            };
            mounted.hidden = hidden;
            if let Err(e) = self.backend.animate(mounted.layer, &animation) {
                log::error!("sliding {}: {e:#}", mounted.component.name);
            }
            mounted.motion = Some((animation, now));
            changed = true;
        }
        self.sync_passive();
        changed
    }

    /// Away or showing nothing, a component would catch clicks meant for the windows under it.
    fn sync_passive(&mut self) {
        for mounted in &mut self.mounted {
            let passive = mounted.hidden || !mounted.component.interactive();
            if passive != mounted.passive {
                mounted.passive = passive;
                self.backend.set_passive(mounted.layer, passive);
            }
        }
    }

    /// Asks for the next frame while the component moves.
    fn next_frame(&mut self, index: usize) {
        let mounted = &self.mounted[index];
        if mounted.component.animating() {
            self.backend.request_frame(mounted.layer);
        }
    }

    /// Opens the launcher on `screen`, or closes it. Does nothing without `[launcher]`.
    pub fn toggle_launcher(&mut self, screen: Screen) {
        if self.close_launcher() {
            self.commit(true);
            return;
        }
        let Some(config) = self.launcher_config.clone() else {
            return;
        };
        self.close_menu();
        self.hide_tooltip();
        let view = Launcher::new(config, self.state.apps.clone(), screen.bounds);
        let (bounds, area) = view.place(screen.bounds);
        let created = self
            .backend
            .create_layer(bounds, screen.scale, LayerKind::Popup);
        match created {
            Ok(layer) => {
                if let Some(animation) = view.entrance()
                    && let Err(e) = self.backend.animate(layer, &animation)
                {
                    log::error!("sliding the launcher: {e:#}");
                }
                self.launcher = Some(OpenLauncher { layer, area, view });
                self.draw_launcher();
            }
            Err(e) => log::error!("launcher: {e:#}"),
        }
        self.commit(true);
    }

    /// Whether it was open.
    fn close_launcher(&mut self) -> bool {
        let Some(launcher) = self.launcher.take() else {
            return false;
        };
        self.backend.remove_layer(launcher.layer);
        true
    }

    /// Whether it was drawn.
    fn draw_launcher(&mut self) -> bool {
        let Some(launcher) = &self.launcher else {
            return false;
        };
        let (layer, scene) = (launcher.layer, launcher.view.render(launcher.area));
        self.draw(layer, &scene, "launcher")
    }

    /// Creates a popup's layer next to `anchor`, on the monitor of its owner and in its DIPs.
    /// Returns its layer and where its box is in it.
    #[allow(clippy::too_many_arguments)]
    fn open_popup(
        &mut self,
        owner: usize,
        anchor: Rect,
        size: Size,
        frame: &popup::Frame,
        kind: LayerKind,
        scene: impl Fn(Rect) -> Scene,
        name: &str,
    ) -> Option<(LayerId, Rect)> {
        let screen = self.mounted[owner].screen;
        let (rect, direction) = popup::place(anchor, size, screen.bounds, frame.gap);
        let bounds = rect.inflate(popup::MARGIN);
        let area = Rect {
            x: popup::MARGIN,
            y: popup::MARGIN,
            ..rect
        };
        let opened = (|| {
            let layer = self.backend.create_layer(bounds, screen.scale, kind)?;
            self.backend.draw(layer, &scene(area))?;
            if let Some(animation) = popup::entrance(frame, direction) {
                self.backend.animate(layer, &animation)?;
            }
            anyhow::Ok(layer)
        })();
        match opened {
            Ok(layer) => Some((layer, area)),
            Err(e) => {
                log::error!("{name}: {e:#}");
                None
            }
        }
    }

    fn open_menu(&mut self, request: MenuRequest, owner: Rect, index: usize) -> bool {
        let view = MenuView::new(request.menu, request.style, &measure(&*self.backend));
        let anchor = request.anchor.offset(owner.x, owner.y);
        let frame = view.frame().clone();
        let render = |area| view.render(area);
        let Some((layer, area)) = self.open_popup(
            index,
            anchor,
            view.size(),
            &frame,
            LayerKind::Popup,
            render,
            "menu",
        ) else {
            return false;
        };
        self.menu = Some(Shown {
            layer,
            area,
            view,
            owner: index,
        });
        true
    }

    fn show_tooltip(&mut self, request: TooltipRequest, owner: Rect, index: usize) -> bool {
        self.hide_tooltip();
        if !request.style.enabled {
            return false;
        }
        let view = TooltipView::new(request.text, request.style, &measure(&*self.backend));
        let anchor = request.anchor.offset(owner.x, owner.y);
        let frame = view.frame().clone();
        let render = |area| view.render(area);
        let Some((layer, area)) = self.open_popup(
            index,
            anchor,
            view.size(),
            &frame,
            LayerKind::Passive,
            render,
            "tooltip",
        ) else {
            return false;
        };
        self.tooltip = Some(Shown {
            layer,
            area,
            view,
            owner: index,
        });
        true
    }

    /// Whether there was a menu to close.
    fn close_menu(&mut self) -> bool {
        let Some(menu) = self.menu.take() else {
            return false;
        };
        self.backend.remove_layer(menu.layer);
        true
    }

    fn hide_tooltip(&mut self) -> bool {
        let Some(tooltip) = self.tooltip.take() else {
            return false;
        };
        self.backend.remove_layer(tooltip.layer);
        true
    }

    /// Whether it was drawn.
    fn draw(&mut self, layer: LayerId, scene: &Scene, name: &str) -> bool {
        match self.backend.draw(layer, scene) {
            Ok(()) => true,
            Err(e) => {
                log::error!("drawing {name}: {e:#}");
                false
            }
        }
    }

    fn commit(&mut self, changed: bool) {
        if changed && let Err(e) = self.backend.commit() {
            log::error!("commit: {e:#}");
        }
    }
}

/// Text widths, for the popups to size themselves.
fn measure(backend: &dyn Backend) -> impl Fn(&str, &TextStyle) -> f32 + '_ {
    |text, style| match backend.measure(text, style) {
        Ok(size) => size.width,
        // A rough guess beats a popup of no width.
        Err(_) => text.chars().count() as f32 * style.size * 0.6,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::components::Widget;
    use crate::config::{Length, Position, Sides};
    use crate::model::LocalTime;
    use crate::render::{Animation, LayerInput, NavKey, Scene, Size, TextMeasurer, TextStyle};

    /// Records how many times each layer was drawn, and where layers were moved.
    #[derive(Default)]
    struct FakeBackend {
        draws: Rc<RefCell<Vec<LayerId>>>,
        resizes: Rc<RefCell<Vec<Rect>>>,
        passive: Rc<RefCell<Vec<bool>>>,
        removed: Rc<RefCell<Vec<LayerId>>>,
        input: Rc<RefCell<Vec<(LayerId, LayerInput)>>>,
        layers: usize,
    }

    impl TextMeasurer for FakeBackend {
        fn measure(&self, _: &str, _: &TextStyle) -> anyhow::Result<Size> {
            Ok(Size::default())
        }
    }

    impl Backend for FakeBackend {
        fn create_layer(&mut self, _: Rect, _: f32, _: LayerKind) -> anyhow::Result<LayerId> {
            self.layers += 1;
            Ok(LayerId(self.layers - 1))
        }
        fn resize_layer(&mut self, _: LayerId, bounds: Rect) -> anyhow::Result<()> {
            self.resizes.borrow_mut().push(bounds);
            Ok(())
        }
        fn remove_layer(&mut self, layer: LayerId) {
            self.removed.borrow_mut().push(layer);
        }
        fn set_passive(&mut self, _: LayerId, passive: bool) {
            self.passive.borrow_mut().push(passive);
        }
        fn set_timer(&mut self, _: LayerId, _: std::time::Duration) {}
        fn request_frame(&mut self, _: LayerId) {}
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
        fn take_input(&mut self) -> Vec<(LayerId, LayerInput)> {
            self.input.take()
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
        /// As wide as its digits, like a text.
        fn natural_size(&self) -> Size {
            let digits = self.minute.map_or(0, |m| m.to_string().len());
            Size {
                width: 10.0 * digits as f32,
                height: 20.0,
            }
        }
        /// Nothing to click before the first tick.
        fn interactive(&self) -> bool {
            self.minute.is_some_and(|minute| minute < 30)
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

    const SCREEN: Screen = Screen {
        bounds: Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        scale: 1.0,
    };

    fn minutes() -> Component {
        Component {
            name: "minutes".into(),
            position: Position::TopLeft,
            margin: Sides::all(0.0),
            offset: [0.0, 0.0],
            outset: Sides::default(),
            width: Length::Auto,
            height: Length::Auto,
            entrance: None,
            retreat: None,
            widget: Box::new(MinuteDisplay::default()),
        }
    }

    fn tick(minute: u8, second: u8) -> Event {
        Event::Tick(LocalTime {
            hour: 0,
            minute,
            second,
            ..Default::default()
        })
    }

    #[test]
    fn redraws_only_when_the_widget_changes() {
        let draws = Rc::new(RefCell::new(Vec::new()));
        let backend = FakeBackend {
            draws: draws.clone(),
            ..FakeBackend::default()
        };
        let mut app = App::new(Box::new(backend), None);
        app.mount(minutes(), SCREEN).unwrap();
        assert_eq!(draws.borrow().len(), 1, "initial draw");

        app.handle(tick(1, 0));
        app.handle(tick(1, 1));
        app.handle(tick(1, 2));
        app.handle(tick(2, 0));
        assert_eq!(draws.borrow().len(), 3, "one draw per distinct minute");
    }

    #[test]
    fn moves_the_layer_only_when_the_size_changes() {
        let resizes = Rc::new(RefCell::new(Vec::new()));
        let backend = FakeBackend {
            resizes: resizes.clone(),
            ..FakeBackend::default()
        };
        let mut app = App::new(Box::new(backend), None);
        app.mount(minutes(), SCREEN).unwrap();
        app.handle(tick(5, 0));
        app.handle(tick(6, 0));
        app.handle(tick(10, 0));
        let widths: Vec<f32> = resizes.borrow().iter().map(|r| r.width).collect();
        // Empty, then one digit (5 and 6 alike), then two.
        assert_eq!(widths, [10.0, 20.0]);
    }

    #[test]
    fn clicks_go_through_while_there_is_nothing_to_click() {
        let passive = Rc::new(RefCell::new(Vec::new()));
        let backend = FakeBackend {
            passive: passive.clone(),
            ..FakeBackend::default()
        };
        let mut app = App::new(Box::new(backend), None);
        app.mount(minutes(), SCREEN).unwrap();
        app.handle(tick(5, 0));
        app.handle(tick(6, 0));
        app.handle(tick(40, 0));
        assert_eq!(*passive.borrow(), [false, true]);
    }

    #[test]
    fn a_component_mounted_again_shows_what_is_known() {
        let resizes = Rc::new(RefCell::new(Vec::new()));
        let backend = FakeBackend {
            resizes: resizes.clone(),
            ..FakeBackend::default()
        };
        let mut app = App::new(Box::new(backend), None);
        app.mount(minutes(), SCREEN).unwrap();
        app.handle(tick(10, 0));
        app.unmount_all();
        assert!(app.topics().is_empty());
        app.mount(minutes(), SCREEN).unwrap();
        assert_eq!(app.mounted[0].bounds.width, 20.0, "two digits at once");
    }

    #[test]
    fn the_launcher_opens_an_application_then_closes() {
        let backend = FakeBackend::default();
        let (removed, input) = (backend.removed.clone(), backend.input.clone());
        let mut app = App::new(Box::new(backend), Some(LauncherConfig::default()));
        assert_eq!(app.topics(), HashSet::from([Topic::Apps]));
        app.handle(Event::Apps(vec![crate::model::App {
            id: "editor".into(),
            name: "Editor".into(),
            icon: None,
        }]));
        let press = |kind| (LayerId(0), LayerInput::at(kind, 0.0, 0.0));
        app.toggle_launcher(SCREEN);
        *input.borrow_mut() = vec![
            press(InputKind::Char('e')),
            press(InputKind::Key(NavKey::Enter)),
            // Comes after the launcher is gone, as Windows sends it.
            press(InputKind::Deactivated),
        ];
        assert_eq!(
            app.pointer_input(),
            [Action::Launch(r"shell:AppsFolder\editor".into())]
        );
        assert_eq!(*removed.borrow(), [LayerId(0)]);

        // The shortcut opens it, then closes it.
        app.toggle_launcher(SCREEN);
        assert!(app.launcher.is_some());
        app.toggle_launcher(SCREEN);
        assert!(app.launcher.is_none());
    }

    #[test]
    fn topics_come_from_mounted_components() {
        let mut app = App::new(Box::new(FakeBackend::default()), None);
        assert!(app.topics().is_empty());
        app.mount(minutes(), SCREEN).unwrap();
        assert_eq!(app.topics(), HashSet::from([Topic::Time]));
    }
}
