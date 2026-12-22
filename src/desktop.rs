//! What is shown on which monitor: mounts every component of the config on its monitors, and
//! does it again when monitors are plugged in, unplugged, moved or scaled.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use anyhow::Context;

use crate::app::App;
use crate::components::Component;
use crate::components::bar::Bar;
use crate::components::cards::Card;
use crate::components::clock::Clock;
use crate::components::notifications::Notifications;
use crate::components::widgets::SystemWidget;
use crate::config::{
    BarConfig, CardConfig, ClockConfig, Config, HideMode, Monitors, NotificationsConfig,
    WidgetConfig,
};
use crate::model::{Event, Image, ImageId, ImageStore, Monitor, Topic};
use crate::platform::appbar::AppBar;
use crate::platform::display;
use crate::render::{Backend, Screen};

pub struct Desktop {
    bar: Option<BarConfig>,
    clock: Option<ClockConfig>,
    notifications: Option<NotificationsConfig>,
    widgets: Vec<WidgetConfig>,
    cards: Vec<CardConfig>,
    pictures: Pictures,
    /// Left to right: the first one is number 1 in the config.
    monitors: Vec<Monitor>,
    /// Dropped with the rest: the room is given back.
    app_bars: Vec<AppBar>,
}

impl Desktop {
    /// Takes its sections out of `config`. Relative paths of pictures start from `folder`.
    pub fn new(config: &mut Config, folder: PathBuf, images: ImageStore) -> Self {
        Self {
            bar: config.bar.take(),
            clock: config.clock.take(),
            notifications: config.notifications.take(),
            widgets: std::mem::take(&mut config.widgets),
            cards: std::mem::take(&mut config.cards),
            pictures: Pictures {
                folder,
                images,
                loaded: HashMap::new(),
            },
            monitors: Vec::new(),
            app_bars: Vec::new(),
        }
    }

    /// Puts every component on its monitors, in place of what was there.
    pub fn show(&mut self, monitors: Vec<Monitor>, app: &mut App) {
        app.unmount_all();
        // Before asking for room again: two bars on one edge would push each other.
        self.app_bars.clear();
        self.monitors = monitors;
        for (number, monitor) in (1..).zip(self.monitors.clone()) {
            log::info!(
                "monitor {number}: {} {}x{} at {} %{}",
                monitor.name,
                monitor.bounds.right - monitor.bounds.left,
                monitor.bounds.bottom - monitor.bounds.top,
                monitor.dpi * 100 / 96,
                if monitor.primary { ", primary" } else { "" }
            );
            let screen = Screen::of(&monitor);
            if let Some(bar) = self.bar.as_ref().and_then(|bar| bar.on(number, &monitor)) {
                mount(
                    app,
                    Bar::component(bar.clone(), screen.bounds, &monitor),
                    screen,
                );
                if bar.reserves() {
                    let thickness = (bar.reserved() * screen.scale).round() as i32;
                    // Without it the bar still shows, over the windows.
                    match AppBar::reserve(monitor.bounds, bar.edge, thickness) {
                        Ok(app_bar) => self.app_bars.push(app_bar),
                        Err(e) => log::error!("reserving room for the bar: {e:#}"),
                    }
                } else if bar.reserve {
                    log::warn!("bar: `reserve` is ignored with `autohide`");
                }
            }
            let wanted = |monitors: &Monitors| monitors.include(number, &monitor);
            for component in self.floating(app.backend(), wanted) {
                mount(app, component, screen);
            }
        }
    }

    /// Shows everything again when the monitors are no longer the same.
    pub fn on_event(&mut self, event: &Event, app: &mut App) {
        for app_bar in &self.app_bars {
            app_bar.on_event(event);
        }
        let Event::Displays(monitors) = event else {
            return;
        };
        let mut monitors = monitors.clone();
        display::sort_left_to_right(&mut monitors);
        // None at all is a passing state (the screens go to sleep, the session is locked).
        if !monitors.is_empty() && !same_layout(&self.monitors, &monitors) {
            log::info!("the monitors changed");
            self.show(monitors, app);
        }
    }

    /// What the components need, those of monitors not plugged in yet included: sources are
    /// only started once.
    pub fn topics(&mut self, app: &App) -> HashSet<Topic> {
        let mut topics = app.topics();
        // Any monitor does: which topics a component needs does not depend on it.
        if let Some(monitor) = self.monitors.first() {
            for bar in self.bar.iter().flat_map(BarConfig::variants) {
                let bar = Bar::component(bar.clone(), Screen::of(monitor).bounds, monitor);
                topics.extend(bar.subscriptions());
            }
        }
        let monitors = self.monitors.clone();
        let nowhere = |wanted: &Monitors| {
            !(1..)
                .zip(&monitors)
                .any(|(number, monitor)| wanted.include(number, monitor))
        };
        for component in self.floating(app.backend(), nowhere) {
            topics.extend(component.subscriptions());
        }
        topics.insert(Topic::Displays);
        if self.bars_any(BarConfig::reserves) {
            // Explorer restarting.
            topics.insert(Topic::Session);
        }
        topics
    }

    /// Whether some bar goes away when a window covers it, and needs to know where they are.
    pub fn watches_windows(&self) -> bool {
        self.bars_any(|bar| bar.autohide.mode == HideMode::Overlap)
    }

    fn bars_any(&self, test: impl Fn(&BarConfig) -> bool) -> bool {
        self.bar.iter().flat_map(BarConfig::variants).any(test)
    }

    /// The components other than bars whose `monitors` are `wanted`. A mistake in one (a bad
    /// placeholder, a font that fails) leaves the others.
    fn floating(
        &mut self,
        backend: &dyn Backend,
        wanted: impl Fn(&Monitors) -> bool,
    ) -> Vec<Component> {
        let mut built = Vec::new();
        if let Some(clock) = self.clock.as_ref().filter(|c| wanted(&c.monitors)) {
            built.push(Clock::component(clock.clone(), backend));
        }
        if let Some(config) = self.notifications.as_ref().filter(|n| wanted(&n.monitors)) {
            built.push(Notifications::component(config.clone(), backend));
        }
        for (index, widget) in self.widgets.iter().enumerate() {
            if wanted(&widget.monitors) {
                built.push(SystemWidget::component(widget.clone(), index, backend));
            }
        }
        let pictures = &mut self.pictures;
        let mut picture = |file: &str| pictures.load(file);
        for (index, card) in self.cards.iter().enumerate() {
            if wanted(&card.monitors) {
                built.push(Card::component(card.clone(), index, backend, &mut picture));
            }
        }
        built
            .into_iter()
            .filter_map(|component| {
                component
                    .inspect_err(|e: &anyhow::Error| log::error!("{e:#}"))
                    .ok()
            })
            .collect()
    }
}

fn mount(app: &mut App, component: Component, screen: Screen) {
    let name = component.name.clone();
    if let Err(e) = app.mount(component, screen) {
        log::error!("showing {name}: {e:#}");
    }
}

/// Whether nothing that places or draws components differs. Work areas do not count: they
/// change with the room the bars themselves ask for.
fn same_layout(a: &[Monitor], b: &[Monitor]) -> bool {
    let key = |m: &Monitor| (m.name.clone(), m.bounds, m.dpi, m.primary);
    a.iter().map(key).eq(b.iter().map(key))
}

/// The pictures of the cards. Each stays in the store as long as WindUp runs: a card shown on
/// several monitors, or again after a change, reads its file once.
struct Pictures {
    folder: PathBuf,
    images: ImageStore,
    loaded: HashMap<String, ImageId>,
}

impl Pictures {
    fn load(&mut self, file: &str) -> anyhow::Result<ImageId> {
        if let Some(&id) = self.loaded.get(file) {
            return Ok(id);
        }
        let path = self.folder.join(file);
        let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let id = self.images.add(Image {
            bytes: bytes.into(),
            // The decoder finds out by itself.
            format: String::new(),
        });
        self.loaded.insert(file.to_owned(), id);
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PixelRect;

    fn monitor(left: i32, dpi: u32) -> Monitor {
        let bounds = PixelRect {
            left,
            top: 0,
            right: left + 1920,
            bottom: 1080,
        };
        Monitor {
            name: format!("at {left}"),
            bounds,
            work_area: bounds,
            dpi,
            primary: left == 0,
        }
    }

    #[test]
    fn room_kept_for_a_bar_is_no_change_of_monitors() {
        let before = [monitor(0, 96), monitor(1920, 96)];
        let mut after = before.clone();
        after[0].work_area.top = 40;
        assert!(same_layout(&before, &after));
        // Unplugged, scaled, no longer the primary one.
        assert!(!same_layout(&before, &before[..1]));
        after[1].dpi = 144;
        assert!(!same_layout(&before, &after));
        let mut after = before.clone();
        after[0].primary = false;
        assert!(!same_layout(&before, &after));
    }

    #[test]
    fn each_monitor_is_measured_at_its_own_scale() {
        let screen = Screen::of(&monitor(1920, 144));
        assert_eq!(screen.scale, 1.5);
        assert_eq!((screen.bounds.x, screen.bounds.width), (1280.0, 1280.0));
    }
}
