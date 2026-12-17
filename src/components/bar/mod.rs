//! The bar: a strip along one edge of the screen holding modules in three slots (left, center,
//! right). Each module is a `Widget` of its own, drawn in the area the bar gives it.

mod autohide;
mod style;
mod tasks;
mod workspaces;

use std::collections::HashSet;
use std::time::Duration;

use super::popup::{MenuStyle, TooltipStyle};
use super::{Component, Entrance, Response, Retreat, Widget};
use crate::config::{
    BarConfig, Edge, EdgeAlign, HideMode, Length, ModuleKind, Position, Sides, Width,
};
use crate::model::{Monitor, PixelRect, State, Topic};
use crate::render::*;
use autohide::AutoHide;
use style::Style;

/// Index of each slot in `Bar::slots`.
const LEFT: usize = 0;
const CENTER: usize = 1;
const RIGHT: usize = 2;

/// What places the bar on its monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    /// In DIPs.
    screen: Rect,
    /// The same, in physical pixels.
    monitor: PixelRect,
    margin: Sides,
    edge: Edge,
}

/// How the bar's width is set, in DIPs.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Sizing {
    Fixed(f32),
    /// As wide as the modules, kept between the two.
    Auto {
        min: f32,
        max: f32,
    },
}

pub struct Bar {
    radius: f32,
    background: Color,
    border_width: f32,
    border_color: Color,
    padding: Sides,
    spacing: f32,
    sizing: Sizing,
    height: f32,
    align: EdgeAlign,
    /// Milliseconds to glide to a new width.
    resize: u64,
    /// The width drawn, gliding towards `target()`. `None` until the modules first showed
    /// something: the bar then takes its width at once.
    shown: Option<f32>,
    /// The layer's width during a glide: the widest of where it went from and where it goes.
    /// Resizing the window at every frame would cost too much: it is resized once at the start
    /// and once at the end, the background moving inside it.
    hold: f32,
    /// `None` when it never goes away by itself.
    autohide: Option<AutoHide>,
    /// Where it is placed, to know in pixels where it is.
    place: Place,
    /// Set by `toggle-bar`: put away (`true`), or kept out whatever the pointer does.
    forced: Option<bool>,
    slots: [Vec<Box<dyn Widget>>; 3],
    /// What any of the modules subscribes to.
    topics: &'static [Topic],
    /// The module under the pointer, as (slot, index), so it hears when the pointer leaves it.
    hovered: Option<(usize, usize)>,
}

impl Bar {
    /// `screen` is the monitor the bar spans, in DIPs.
    pub fn component(config: BarConfig, screen: Rect, monitor: &Monitor) -> Component {
        let room = (screen.width - config.margin.horizontal()).max(0.0);
        let sizing = match config.width {
            Width::Span(span) => Sizing::Fixed(span.resolve(room)),
            Width::Auto => Sizing::Auto {
                min: config.min_width.map_or(0.0, |span| span.resolve(room)),
                max: config.max_width.map_or(room, |span| span.resolve(room)),
            },
        };
        let mut slots: [Vec<Box<dyn Widget>>; 3] = Default::default();
        for (slot, kinds) in [
            (LEFT, &config.left),
            (CENTER, &config.center),
            (RIGHT, &config.right),
        ] {
            for &kind in kinds {
                slots[slot].push(module(kind, &config, &monitor.name));
            }
        }
        let autohide = (config.autohide.mode != HideMode::Never)
            .then(|| AutoHide::new(&config.autohide, monitor.bounds, config.edge));
        let mut topics: HashSet<Topic> = slots
            .iter()
            .flatten()
            .flat_map(|module| module.subscriptions())
            .copied()
            .collect();
        if autohide.is_some() && config.autohide.edge {
            // Where the pointer is.
            topics.insert(Topic::Mouse);
        }
        if config.autohide.mode == HideMode::Overlap {
            // Where the windows are.
            topics.insert(Topic::Windows);
        }
        let bar = Self {
            radius: config.radius,
            background: config.background,
            border_width: config.border_width,
            border_color: config.border_color,
            padding: config.padding,
            spacing: config.spacing,
            sizing,
            height: config.height,
            align: config.align,
            resize: config.resize,
            shown: None,
            hold: 0.0,
            autohide,
            forced: None,
            place: Place {
                screen,
                monitor: monitor.bounds,
                margin: config.margin,
                edge: config.edge,
            },
            slots,
            // Built once per bar, which lives as long as WindUp: leaking it is how the bar
            // gets the `'static` list every widget hands out.
            topics: Box::leak(topics.into_iter().collect()),
            hovered: None,
        };
        Component {
            name: "bar".into(),
            position: match (config.edge, config.align) {
                (Edge::Top, EdgeAlign::Start) => Position::TopLeft,
                (Edge::Top, EdgeAlign::Center) => Position::TopCenter,
                (Edge::Top, EdgeAlign::End) => Position::TopRight,
                (Edge::Bottom, EdgeAlign::Start) => Position::BottomLeft,
                (Edge::Bottom, EdgeAlign::Center) => Position::BottomCenter,
                (Edge::Bottom, EdgeAlign::End) => Position::BottomRight,
            },
            margin: config.margin,
            offset: [0.0, 0.0],
            width: Length::Auto,
            height: Length::Fixed(config.height),
            entrance: Some(Entrance {
                duration: Duration::from_millis(config.animation.duration),
                easing: config.animation.easing,
            }),
            // Even a bar that never goes away by itself can be put away with `toggle-bar`.
            retreat: Some(Retreat {
                peek: config.autohide.peek,
                duration: Duration::from_millis(config.autohide.animation.duration),
                easing: config.autohide.animation.easing,
            }),
            widget: Box::new(bar),
        }
    }

    /// The width of each module of `slot` that has something to show, as (index, width). A
    /// module with nothing to show (no battery...) takes no room, not even its spacing.
    fn widths(&self, slot: usize) -> Vec<(usize, f32)> {
        self.slots[slot]
            .iter()
            .map(|module| module.natural_size().width)
            .enumerate()
            .filter(|&(_, width)| width > 0.0)
            .collect()
    }

    /// How wide a row of these modules is, spacing included.
    fn total(&self, widths: &[(usize, f32)]) -> f32 {
        widths.iter().map(|(_, w)| w).sum::<f32>()
            + (widths.len() as f32 - 1.0).max(0.0) * self.spacing
    }

    /// The width the bar is going to.
    fn target(&self) -> f32 {
        match self.sizing {
            Sizing::Fixed(width) => width,
            // The max wins over the min: the bar never leaves the screen.
            Sizing::Auto { min, max } => self.content_width().max(min).min(max).round(),
        }
    }

    fn gliding(&self) -> bool {
        self.shown.is_some_and(|shown| shown != self.target())
    }

    /// One step of the glide: each frame closes the same share of what is left, like the
    /// buttons of the tasks module.
    fn step(&mut self, elapsed: Duration) -> bool {
        let (Some(shown), target) = (self.shown, self.target()) else {
            return false;
        };
        let keep = if self.resize == 0 {
            0.0
        } else {
            // 95 % of the way done in `resize`, whatever the frame rate.
            (-elapsed.as_secs_f32() * 1000.0 * 3.0 / self.resize as f32).exp()
        };
        let next = if (target - shown).abs() < 0.5 {
            target
        } else {
            target + (shown - target) * keep
        };
        self.shown = Some(next);
        next != shown
    }

    /// Where the bar's background is drawn in the layer, which can be wider during a glide.
    fn frame(&self, area: Rect) -> Rect {
        let width = self.shown.unwrap_or(area.width).min(area.width);
        let x = match self.align {
            EdgeAlign::Start => area.x,
            EdgeAlign::Center => area.x + (area.width - width) / 2.0,
            EdgeAlign::End => area.x + area.width - width,
        };
        Rect { x, width, ..area }
    }

    /// Where the bar is going to be, in physical pixels, its margin to the edge included.
    fn zone(&self) -> PixelRect {
        let Place {
            screen,
            monitor,
            margin,
            edge,
        } = self.place;
        let scale = (monitor.right - monitor.left) as f32 / screen.width.max(1.0);
        let px = |dips: f32| (dips * scale).round() as i32;
        let width = self.target();
        let room = screen.width - margin.horizontal();
        let x = margin.left
            + match self.align {
                EdgeAlign::Start => 0.0,
                EdgeAlign::Center => ((room - width) / 2.0).round(),
                EdgeAlign::End => room - width,
            };
        let left = monitor.left + px(x);
        let right = left + px(width);
        match edge {
            Edge::Top => PixelRect {
                left,
                top: monitor.top,
                right,
                bottom: monitor.top + px(margin.top + self.height),
            },
            Edge::Bottom => PixelRect {
                left,
                top: monitor.bottom - px(margin.bottom + self.height),
                right,
                bottom: monitor.bottom,
            },
        }
    }

    /// What the modules need side by side, padding included.
    fn content_width(&self) -> f32 {
        let rows: Vec<f32> = [LEFT, CENTER, RIGHT]
            .into_iter()
            .map(|slot| self.widths(slot))
            .filter(|row| !row.is_empty())
            .map(|row| self.total(&row))
            .collect();
        self.padding.horizontal()
            + rows.iter().sum::<f32>()
            + (rows.len() as f32 - 1.0).max(0.0) * self.spacing
    }

    /// Where each module draws, as (slot, index, area). Left modules start at the left edge,
    /// right ones end at the right edge, center ones are centered on the bar as long as they
    /// do not run into the others.
    fn layout(&self, area: Rect) -> Vec<(usize, usize, Rect)> {
        let inner = Rect {
            x: area.x + self.padding.left,
            y: area.y + self.padding.top,
            width: (area.width - self.padding.horizontal()).max(0.0),
            height: (area.height - self.padding.vertical()).max(0.0),
        };
        let mut placed = Vec::new();
        let mut row = |slot: usize, start: f32, widths: &[(usize, f32)]| {
            let mut x = start;
            for &(index, width) in widths {
                let rect = Rect {
                    x: x.round(),
                    y: inner.y,
                    width,
                    height: inner.height,
                };
                placed.push((slot, index, rect));
                x += width + self.spacing;
            }
        };
        let (left, center, right) = (self.widths(LEFT), self.widths(CENTER), self.widths(RIGHT));
        let gap = |row: &[(usize, f32)]| if row.is_empty() { 0.0 } else { self.spacing };
        let left_end = inner.x + self.total(&left) + gap(&left);
        let right_start = inner.x + inner.width - self.total(&right);
        let center_width = self.total(&center);
        // Short of room, the left side wins: it is read first.
        let center_start = (inner.x + (inner.width - center_width) / 2.0)
            .min(right_start - gap(&right) - center_width)
            .max(left_end);
        row(LEFT, inner.x, &left);
        row(CENTER, center_start, &center);
        row(RIGHT, right_start, &right);
        placed
    }

    fn module_mut(&mut self, (slot, index): (usize, usize)) -> &mut dyn Widget {
        &mut *self.slots[slot][index]
    }
}

fn module(kind: ModuleKind, config: &BarConfig, monitor: &str) -> Box<dyn Widget> {
    match kind {
        ModuleKind::Tasks => Box::new(tasks::Tasks::new(
            &config.tasks,
            Style::resolve(config, &config.tasks.style()),
            MenuStyle::resolve(&config.menu, config),
            TooltipStyle::resolve(&config.tooltip, config),
        )),
        ModuleKind::Workspaces => Box::new(workspaces::Workspaces::new(
            &config.workspaces,
            Style::resolve(config, &config.workspaces.style()),
            monitor,
        )),
    }
}

impl Widget for Bar {
    fn subscriptions(&self) -> &'static [Topic] {
        self.topics
    }

    fn natural_size(&self) -> Size {
        let target = self.target();
        let width = if self.gliding() {
            self.hold.max(target)
        } else {
            target
        };
        Size {
            width,
            height: self.height,
        }
    }

    fn update(&mut self, state: &State) -> bool {
        let before = self.natural_size().width;
        // Every module must see the new state, even after one of them changed.
        let mut changed = false;
        for module in self.slots.iter_mut().flatten() {
            changed |= module.update(state);
        }
        // The layer keeps its width until the glide is over: at least what it had, which is
        // never narrower than what is drawn.
        self.hold = before;
        let target = self.target();
        if self.shown.is_none() || self.resize == 0 {
            changed |= self.shown != Some(target);
            self.shown = Some(target);
        }
        // A wait needs frames, which come after a change.
        let zone = self.zone();
        if let Some(autohide) = &mut self.autohide {
            changed |= autohide.update(state, zone);
        }
        changed
    }

    fn hidden(&self) -> bool {
        self.forced
            .unwrap_or_else(|| self.autohide.as_ref().is_some_and(AutoHide::hidden))
    }

    fn toggle_hidden(&mut self) -> bool {
        self.forced = match (self.hidden(), &mut self.autohide) {
            (true, _) => Some(false),
            // Kept out until now: back to coming and going with the pointer, starting away.
            (false, Some(autohide)) => {
                autohide.hide_now();
                None
            }
            (false, None) => Some(true),
        };
        true
    }

    fn render(&self, area: Rect) -> Scene {
        let area = self.frame(area);
        let mut scene = Scene::new().rounded_rect(area, self.radius, self.background);
        if self.border_width > 0.0 {
            scene =
                scene.rounded_rect_outline(area, self.radius, self.border_color, self.border_width);
        }
        for (slot, index, rect) in self.layout(area) {
            for command in self.slots[slot][index].render(rect).into_commands() {
                scene = scene.command(command);
            }
        }
        scene
    }

    fn animating(&self) -> bool {
        self.gliding()
            || self.autohide.as_ref().is_some_and(AutoHide::waiting)
            || self.slots.iter().flatten().any(|module| module.animating())
    }

    fn interactive(&self) -> bool {
        self.slots
            .iter()
            .flatten()
            .any(|module| module.interactive())
    }

    fn pointer(&mut self, input: LayerInput, area: Rect) -> Response {
        let layout = self.layout(self.frame(area));
        // The bar and every module that moves get their frame.
        if let InputKind::Frame(elapsed) = input.kind {
            let mut response = Response {
                redraw: self.step(elapsed),
                ..Response::default()
            };
            if let Some(autohide) = &mut self.autohide {
                autohide.step(elapsed);
            }
            for (slot, index, rect) in layout {
                let module = self.module_mut((slot, index));
                if module.animating() {
                    response.redraw |= module.pointer(input, rect).redraw;
                }
            }
            return response;
        }
        // A timer has no position: it goes to the module under the pointer, which asked for it.
        if !input.kind.is_pointer() {
            let Some(&(slot, index, rect)) = self
                .hovered
                .and_then(|key| layout.iter().find(|(s, i, _)| (*s, *i) == key))
            else {
                return Response::default();
            };
            return self.module_mut((slot, index)).pointer(input, rect);
        }
        if let Some(autohide) = &mut self.autohide {
            autohide.pointer(input.kind != InputKind::Leave);
        }
        let under = match input.kind {
            InputKind::Leave => None,
            _ => layout
                .iter()
                .find(|(.., rect)| rect.contains(input.x, input.y))
                .map(|&(slot, index, rect)| ((slot, index), rect)),
        };
        let mut response = Response::default();
        // The module the pointer just left hears it, to drop its hover.
        if let Some(left) = self.hovered
            && Some(left) != under.map(|(key, _)| key)
            && let Some(&(.., rect)) = layout.iter().find(|(s, i, _)| (*s, *i) == left)
        {
            let leave = LayerInput {
                kind: InputKind::Leave,
                ..input
            };
            let left = self.module_mut(left).pointer(leave, rect);
            response.redraw |= left.redraw;
            response.tip = left.tip;
        }
        self.hovered = under.map(|(key, _)| key);
        if let Some((key, rect)) = under {
            let inner = self.module_mut(key).pointer(input, rect);
            response = Response {
                redraw: response.redraw || inner.redraw,
                tip: match inner.tip {
                    crate::components::Tip::Keep => response.tip,
                    tip => tip,
                },
                ..inner
            };
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Action;
    use crate::config::AutohideConfig;
    use crate::config::Span;
    use crate::model::{AppId, MouseButton, PixelRect, Point, Task, WindowId};

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };

    fn monitor() -> Monitor {
        let bounds = PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        Monitor {
            name: "A".into(),
            bounds,
            work_area: bounds,
            dpi: 96,
            primary: true,
        }
    }

    fn bar(config: BarConfig) -> Component {
        Bar::component(config, SCREEN, &monitor())
    }

    /// A module of a fixed width that shows nothing.
    struct Fixed(f32);

    impl Widget for Fixed {
        fn subscriptions(&self) -> &'static [Topic] {
            &[]
        }
        fn natural_size(&self) -> Size {
            Size {
                width: self.0,
                height: 0.0,
            }
        }
        fn update(&mut self, _: &State) -> bool {
            false
        }
        fn render(&self, _: Rect) -> Scene {
            Scene::new()
        }
    }

    fn with_tasks(ids: &[isize]) -> State {
        State {
            tasks: ids
                .iter()
                .map(|&id| Task {
                    window: WindowId(id),
                    title: String::new(),
                    app: AppId::default(),
                    app_name: String::new(),
                    icon: None,
                })
                .collect(),
            ..State::default()
        }
    }

    #[test]
    fn flush_bar_spans_the_bottom_edge() {
        let bounds = bar(BarConfig::default()).bounds(SCREEN);
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (0.0, 1080.0 - 48.0, 1920.0, 48.0)
        );
    }

    #[test]
    fn margin_makes_it_float() {
        let config = BarConfig {
            edge: Edge::Top,
            margin: Sides::all(10.0),
            ..BarConfig::default()
        };
        let bounds = bar(config).bounds(SCREEN);
        assert_eq!((bounds.x, bounds.y, bounds.width), (10.0, 0.0, 1900.0));
        // The margin on the edge side belongs to the layer.
        assert_eq!(bounds.height, 58.0);
    }

    #[test]
    fn width_is_a_share_of_the_room_between_the_margins() {
        let config = BarConfig {
            width: Width::Span(Span::Percent(50.0)),
            margin: Sides {
                left: 20.0,
                right: 100.0,
                ..Sides::all(0.0)
            },
            ..BarConfig::default()
        };
        let bounds = bar(config).bounds(SCREEN);
        // 1800 of room, from 20 to 1820.
        assert_eq!((bounds.x, bounds.width), (20.0 + 450.0, 900.0));
    }

    #[test]
    fn align_puts_a_narrow_bar_along_its_edge() {
        let at = |align| {
            let config = BarConfig {
                width: Width::Span(Span::Fixed(600.0)),
                align,
                margin: Sides::all(10.0),
                ..BarConfig::default()
            };
            bar(config).bounds(SCREEN).x
        };
        assert_eq!(at(EdgeAlign::Start), 10.0);
        assert_eq!(at(EdgeAlign::Center), 660.0);
        assert_eq!(at(EdgeAlign::End), 1920.0 - 10.0 - 600.0);
    }

    #[test]
    fn a_fixed_width_never_overflows_the_screen() {
        let config = BarConfig {
            width: Width::Span(Span::Fixed(5000.0)),
            margin: Sides::all(10.0),
            ..BarConfig::default()
        };
        assert_eq!(bar(config).bounds(SCREEN).width, 1900.0);
    }

    #[test]
    fn subscribes_to_what_its_modules_need() {
        let topics = bar(BarConfig::default()).subscriptions();
        for topic in [Topic::Tasks, Topic::Windows] {
            assert!(topics.contains(&topic), "{topic:?}");
        }
        let empty = BarConfig {
            center: Vec::new(),
            ..BarConfig::default()
        };
        assert!(bar(empty).subscriptions().is_empty());
    }

    /// A bar without modules, 4 of padding and 6 of spacing.
    fn test_bar() -> Bar {
        Bar {
            radius: 0.0,
            background: Color::rgba(0, 0, 0, 1.0),
            border_width: 0.0,
            border_color: Color::rgba(0, 0, 0, 1.0),
            padding: Sides::all(4.0),
            spacing: 6.0,
            sizing: Sizing::Fixed(1000.0),
            height: 48.0,
            align: EdgeAlign::Center,
            resize: 200,
            shown: None,
            hold: 0.0,
            autohide: None,
            forced: None,
            place: Place {
                screen: SCREEN,
                monitor: monitor().bounds,
                margin: Sides::all(0.0),
                edge: Edge::Bottom,
            },
            slots: Default::default(),
            topics: &[],
            hovered: None,
        }
    }

    #[test]
    fn slots_are_placed_left_center_and_right() {
        let fixed = |width: f32| -> Box<dyn Widget> { Box::new(Fixed(width)) };
        let bar = Bar {
            // A module with nothing to show (width 0) takes no room, not even its spacing.
            slots: [
                vec![fixed(50.0), fixed(0.0)],
                vec![fixed(100.0)],
                vec![fixed(30.0), fixed(0.0), fixed(20.0)],
            ],
            ..test_bar()
        };
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 48.0,
        };
        let placed: Vec<(usize, usize, f32)> = bar
            .layout(area)
            .iter()
            .map(|&(slot, index, rect)| (slot, index, rect.x))
            .collect();
        assert_eq!(
            placed,
            [
                (LEFT, 0, 4.0),
                (CENTER, 0, 450.0),
                (RIGHT, 0, 1000.0 - 4.0 - 20.0 - 6.0 - 30.0),
                (RIGHT, 2, 1000.0 - 4.0 - 20.0),
            ]
        );
    }

    #[test]
    fn center_never_runs_into_the_sides() {
        let fixed = |width: f32| -> Box<dyn Widget> { Box::new(Fixed(width)) };
        let bar = Bar {
            slots: [vec![fixed(400.0)], vec![fixed(300.0)], vec![fixed(50.0)]],
            ..test_bar()
        };
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 48.0,
        };
        let center = |bar: &Bar| {
            let placed = bar.layout(area);
            placed
                .iter()
                .find(|(slot, ..)| *slot == CENTER)
                .unwrap()
                .2
                .x
        };
        // Centered, it would start at 350, inside the left module (4 to 404).
        assert_eq!(center(&bar), 4.0 + 400.0 + 6.0);
        let bar = Bar {
            slots: [vec![], vec![fixed(300.0)], vec![fixed(400.0)]],
            ..bar
        };
        assert_eq!(center(&bar), 1000.0 - 4.0 - 400.0 - 6.0 - 300.0);
    }

    #[test]
    fn auto_width_follows_the_modules() {
        let fixed = |width: f32| -> Box<dyn Widget> { Box::new(Fixed(width)) };
        let auto = |min, max| Bar {
            sizing: Sizing::Auto { min, max },
            slots: [vec![fixed(50.0), fixed(0.0)], vec![fixed(100.0)], vec![]],
            ..test_bar()
        };
        // 4 + 50 + 6 + 100 + 4: an empty module or side takes no spacing.
        assert_eq!(auto(0.0, 1000.0).natural_size().width, 164.0);
        assert_eq!(auto(300.0, 1000.0).natural_size().width, 300.0);
        assert_eq!(auto(0.0, 120.0).natural_size().width, 120.0);
    }

    #[test]
    fn an_auto_bar_grows_with_its_windows() {
        let config = BarConfig {
            width: Width::Auto,
            min_width: Some(Span::Fixed(10.0)),
            ..BarConfig::default()
        };
        let mut bar = bar(config);
        let empty = bar.bounds(SCREEN).width;
        bar.update(&with_tasks(&[1]));
        let one = bar.bounds(SCREEN);
        bar.update(&with_tasks(&[1, 2]));
        let two = bar.bounds(SCREEN);
        assert!(empty < one.width && one.width < two.width);
        // Still centered.
        assert_eq!(two.x, ((1920.0 - two.width) / 2.0).round());
    }

    /// Plays frames until the bar stops moving; returns how many.
    fn settle(bar: &mut Component) -> usize {
        let frame = LayerInput::at(InputKind::Frame(Duration::from_millis(16)), 0.0, 0.0);
        let mut frames = 0;
        while bar.animating() {
            bar.pointer(frame);
            frames += 1;
            assert!(frames < 1000, "never settles");
        }
        frames
    }

    #[test]
    fn an_auto_bar_glides_to_its_new_width() {
        let config = BarConfig {
            width: Width::Auto,
            ..BarConfig::default()
        };
        let mut bar = bar(config);
        bar.update(&with_tasks(&[1]));
        // The first width is taken at once.
        assert!(!bar.animating());
        let one = bar.bounds(SCREEN).width;

        bar.update(&with_tasks(&[1, 2, 3]));
        let three = bar.bounds(SCREEN).width;
        assert!(three > one);
        // The layer is already as wide as where it goes, the background still as before.
        assert!(bar.animating());
        assert!(settle(&mut bar) > 1);
        assert_eq!(bar.bounds(SCREEN).width, three);

        // Shrinking, the layer keeps its width until the background is done.
        bar.update(&with_tasks(&[1]));
        assert_eq!(bar.bounds(SCREEN).width, three);
        settle(&mut bar);
        assert_eq!(bar.bounds(SCREEN).width, one);
    }

    #[test]
    fn the_background_follows_the_alignment_during_a_glide() {
        let frame = |align| {
            let bar = Bar {
                align,
                shown: Some(100.0),
                ..test_bar()
            };
            let area = Rect {
                x: 0.0,
                y: 0.0,
                width: 300.0,
                height: 48.0,
            };
            bar.frame(area).x
        };
        assert_eq!(frame(EdgeAlign::Start), 0.0);
        assert_eq!(frame(EdgeAlign::Center), 100.0);
        assert_eq!(frame(EdgeAlign::End), 200.0);
    }

    #[test]
    fn zero_resize_takes_the_new_width_at_once() {
        let config = BarConfig {
            width: Width::Auto,
            resize: 0,
            ..BarConfig::default()
        };
        let mut bar = bar(config);
        bar.update(&with_tasks(&[1]));
        bar.update(&with_tasks(&[1, 2]));
        assert!(!bar.animating());
    }

    #[test]
    fn an_autohide_bar_goes_away_and_comes_back_at_the_edge() {
        let config = BarConfig {
            autohide: AutohideConfig {
                mode: HideMode::Always,
                ..AutohideConfig::default()
            },
            ..BarConfig::default()
        };
        let mut bar = bar(config);
        assert!(bar.subscriptions().contains(&Topic::Mouse));
        assert!(!bar.hidden());
        settle(&mut bar);
        assert!(bar.hidden());
        let at_edge = State {
            cursor: Some(Point { x: 500, y: 1079 }),
            ..State::default()
        };
        assert!(bar.update(&at_edge));
        settle(&mut bar);
        assert!(!bar.hidden());
        // Over the bar, it stays.
        bar.pointer(LayerInput::at(InputKind::Move, 500.0, 20.0));
        bar.update(&State::default());
        assert!(!bar.animating());
    }

    #[test]
    fn zone_is_where_the_bar_is_in_pixels() {
        let bar = Bar {
            place: Place {
                // A 1920 px monitor at 150 %.
                screen: Rect {
                    width: 1280.0,
                    height: 720.0,
                    ..SCREEN
                },
                margin: Sides {
                    bottom: 8.0,
                    ..Sides::all(0.0)
                },
                ..test_bar().place
            },
            sizing: Sizing::Fixed(400.0),
            align: EdgeAlign::End,
            ..test_bar()
        };
        assert_eq!(
            bar.zone(),
            PixelRect {
                left: 1920 - 600,
                top: 1080 - 84,
                right: 1920,
                bottom: 1080,
            }
        );
    }

    #[test]
    fn toggle_puts_any_bar_away_and_back() {
        let mut bar = bar(BarConfig::default());
        assert!(bar.toggle_hidden());
        assert!(bar.hidden());
        bar.toggle_hidden();
        assert!(!bar.hidden());
    }

    #[test]
    fn toggle_keeps_an_autohide_bar_out_then_lets_it_go() {
        let config = BarConfig {
            autohide: AutohideConfig {
                mode: HideMode::Always,
                ..AutohideConfig::default()
            },
            ..BarConfig::default()
        };
        let mut bar = bar(config);
        settle(&mut bar);
        assert!(bar.hidden());
        bar.toggle_hidden();
        assert!(!bar.hidden());
        // Out for good, even with the pointer elsewhere.
        bar.pointer(LayerInput::at(InputKind::Leave, 0.0, 0.0));
        settle(&mut bar);
        assert!(!bar.hidden());
        bar.toggle_hidden();
        assert!(bar.hidden());
    }

    #[test]
    fn clicks_reach_the_module_under_the_pointer() {
        let mut bar = bar(BarConfig::default());
        bar.update(&with_tasks(&[1]));
        // One 40 wide button, centered: the tasks module is 52 wide with its padding.
        let x: f32 = (1920.0 - 52.0) / 2.0 + 6.0 + 20.0;
        let at = |kind| LayerInput::at(kind, x.round(), 24.0);
        bar.pointer(at(InputKind::Press(MouseButton::Left)));
        let response = bar.pointer(at(InputKind::Release(MouseButton::Left)));
        assert_eq!(response.action, Some(Action::Focus(WindowId(1))));
    }
}
