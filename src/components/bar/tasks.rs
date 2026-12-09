//! The pinned applications and the open windows, as a row of buttons.

use std::collections::HashSet;

use super::style::Style;
use crate::components::{Action, MenuItem, Response, Widget};
use crate::config::{Indicator, MultiWindow, StackClick, TasksConfig};
use crate::model::{AppId, ImageId, MouseButton, Pin, State, Task, Topic, WindowId};
use crate::render::*;

/// How far the pointer must travel with the button down before a press becomes a drag, so a
/// shaky click stays a click.
const DRAG_THRESHOLD: f32 = 5.0;

/// The faded indicator of a window that does not have the focus.
const INACTIVE_ALPHA: f32 = 0.5;

pub struct Tasks {
    style: Style,
    config: TasksConfig,
    /// The title, drawn after the icon.
    title_style: TextStyle,
    buttons: Vec<Button>,
    focused: Option<WindowId>,
    attention: HashSet<WindowId>,
    /// The index of the button under the pointer.
    hovered: Option<usize>,
    press: Press,
}

/// What one button stands for.
#[derive(Debug, Clone, PartialEq)]
struct Button {
    /// The pin it stands for, as an index in `Tasks::pins`.
    pin: Option<usize>,
    app: AppId,
    /// What a click opens when no window is open, and what a middle click opens.
    launch: Option<String>,
    /// The pin's name, or the title of the window shown.
    title: String,
    icon: Option<ImageId>,
    /// In the order they were opened.
    windows: Vec<(WindowId, String)>,
}

/// The left button, held down over a button.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Press {
    None,
    /// Not moved far enough yet to be a drag: releasing it is a click.
    Down {
        button: usize,
        x: f32,
    },
    /// A pinned button being dragged to another place; `x` is where the pointer is.
    Drag {
        button: usize,
        x: f32,
    },
}

impl Tasks {
    pub fn new(config: &TasksConfig, style: Style) -> Self {
        let title_style = TextStyle {
            align: TextAlign::Leading,
            ..style.font.clone()
        };
        Self {
            style,
            config: config.clone(),
            title_style,
            buttons: Vec::new(),
            focused: None,
            attention: HashSet::new(),
            hovered: None,
            press: Press::None,
        }
    }

    /// A square around the icon, plus the title when titles are shown.
    fn button_size(&self) -> Size {
        let side = self.config.icon_size + 2.0 * self.config.button_padding;
        let title = if self.config.titles {
            self.config.title_width
        } else {
            0.0
        };
        Size {
            width: side + title,
            height: side,
        }
    }

    /// The buttons side by side, from the left of `area`, centered vertically.
    fn layout(&self, area: Rect) -> Vec<Rect> {
        let size = self.button_size();
        let y = area.y + ((area.height - size.height) / 2.0).round();
        (0..self.buttons.len())
            .map(|i| Rect {
                x: area.x + self.style.padding + i as f32 * (size.width + self.config.gap),
                y,
                width: size.width,
                height: size.height,
            })
            .collect()
    }

    fn is_active(&self, button: &Button) -> bool {
        self.focused
            .is_some_and(|f| button.windows.iter().any(|(w, _)| *w == f))
    }

    /// What a left click on `button` does, as on Windows: start a pinned application that does
    /// not run, bring the window forward, minimize it if it is already in front. With several
    /// windows on one button, go through them or list them.
    fn click(&self, button: &Button) -> Option<Action> {
        let windows = &button.windows;
        let focused = self
            .focused
            .and_then(|f| windows.iter().position(|(w, _)| *w == f));
        match (windows.len(), focused) {
            (0, _) => button.launch.clone().map(Action::Launch),
            (1, Some(_)) => Some(Action::Minimize(windows[0].0)),
            (1, None) => Some(Action::Focus(windows[0].0)),
            _ if self.config.stack_click == StackClick::List => Some(Action::Menu(
                windows
                    .iter()
                    .map(|(window, title)| MenuItem {
                        label: title.clone(),
                        action: Action::Focus(*window),
                    })
                    .collect(),
            )),
            (count, Some(i)) => Some(Action::Focus(windows[(i + 1) % count].0)),
            (_, None) => Some(Action::Focus(windows[0].0)),
        }
    }

    /// The right-click menu, in the order Windows uses.
    fn menu(&self, button: &Button) -> Action {
        let labels = &self.config.labels;
        let mut items = Vec::new();
        if let Some(launch) = &button.launch {
            items.push(MenuItem {
                label: labels.new_window.clone(),
                action: Action::Launch(launch.clone()),
            });
        }
        if button.pin.is_some() {
            items.push(MenuItem {
                label: labels.unpin.clone(),
                action: Action::Unpin(button.app.clone()),
            });
        } else if button.launch.is_some() {
            items.push(MenuItem {
                label: labels.pin.clone(),
                action: Action::Pin(button.app.clone()),
            });
        }
        match button.windows.as_slice() {
            [] => {}
            [(window, _)] => items.push(MenuItem {
                label: labels.close.clone(),
                action: Action::Close(*window),
            }),
            windows => items.push(MenuItem {
                label: labels.close_all.clone(),
                action: Action::CloseAll(windows.iter().map(|(w, _)| *w).collect()),
            }),
        }
        Action::Menu(items)
    }

    /// Where a dragged pin would go if dropped at `x`, as an index among the pins, and the
    /// position of the gap it would fill.
    fn drop_target(&self, area: Rect, x: f32) -> Option<(usize, f32)> {
        let rects = self.layout(area);
        // Each pin, once, at the first of its buttons.
        let mut pins: Vec<(usize, Rect)> = Vec::new();
        for (button, rect) in self.buttons.iter().zip(&rects) {
            if let Some(pin) = button.pin
                && !pins.iter().any(|(p, _)| *p == pin)
            {
                pins.push((pin, *rect));
            }
        }
        let last = pins.last()?.1;
        let before = pins
            .iter()
            .position(|(_, rect)| x < rect.x + rect.width / 2.0);
        let half_gap = self.config.gap / 2.0;
        Some(match before {
            Some(i) => (i, pins[i].1.x - half_gap),
            None => (pins.len(), last.x + last.width + half_gap),
        })
    }

    fn render_button(&self, mut scene: Scene, button: &Button, rect: Rect, hovered: bool) -> Scene {
        let config = &self.config;
        let active = self.is_active(button);
        let attention = button
            .windows
            .iter()
            .any(|(w, _)| self.attention.contains(w));
        // A stack of several windows shows a card behind its button.
        if button.windows.len() > 1 {
            let card = Rect {
                x: rect.x + 3.0,
                y: rect.y + 3.0,
                ..rect
            };
            scene = scene.rounded_rect(card, config.button_radius, config.hover);
        }
        let background = if attention {
            Some(config.attention)
        } else if active {
            Some(config.active)
        } else if hovered {
            Some(config.hover)
        } else {
            None
        };
        if let Some(color) = background {
            scene = scene.rounded_rect(rect, config.button_radius, color);
        }

        let icon = Rect {
            x: rect.x + config.button_padding,
            y: rect.y + config.button_padding,
            width: config.icon_size,
            height: config.icon_size,
        };
        scene = match button.icon {
            Some(id) => scene.image(id, icon),
            // An application without an icon gets the first letter of its name.
            None => {
                let letter: String = button.title.chars().take(1).collect();
                scene
                    .rounded_rect(icon, 4.0, self.style.foreground.with_alpha(0.2))
                    .text(letter, icon, self.style.font.clone(), self.style.foreground)
            }
        };

        if config.titles {
            let left = icon.x + icon.width + config.button_padding;
            let title = Rect {
                x: left,
                y: rect.y,
                width: (rect.x + rect.width - config.button_padding - left).max(0.0),
                height: rect.height,
            };
            scene = scene.text(
                button.title.clone(),
                title,
                self.title_style.clone(),
                self.style.foreground,
            );
        }

        // Pinned applications that do not run have no indicator.
        if button.windows.is_empty() {
            return scene;
        }
        let color = config.indicator_color.unwrap_or(self.style.foreground);
        let color = if active {
            color
        } else {
            color.with_alpha(color.a * INACTIVE_ALPHA)
        };
        let center = icon.x + icon.width / 2.0;
        let bottom = rect.y + rect.height - 2.0;
        match config.indicator {
            Indicator::Line => {
                let width = if active { 16.0 } else { 6.0 };
                let line = Rect {
                    x: center - width / 2.0,
                    y: bottom - 3.0,
                    width,
                    height: 3.0,
                };
                scene.rounded_rect(line, 1.5, color)
            }
            Indicator::Dot => {
                let dot = Rect {
                    x: center - 2.0,
                    y: bottom - 4.0,
                    width: 4.0,
                    height: 4.0,
                };
                scene.rounded_rect(dot, 2.0, color)
            }
            Indicator::None => scene,
        }
    }
}

/// The pinned applications first, in their order, with their windows; then the other
/// applications in the order they were opened. `Stack` gives an application one button for
/// all its windows, `Chain` one button per window.
fn buttons(
    pins: &[Pin],
    tasks: &[Task],
    show_pins: bool,
    multi: MultiWindow,
    focused: Option<WindowId>,
) -> Vec<Button> {
    let mut groups: Vec<Button> = Vec::new();
    if show_pins {
        for (index, pin) in pins.iter().enumerate() {
            groups.push(Button {
                pin: Some(index),
                app: pin.app.clone(),
                launch: Some(pin.launch.clone()),
                title: pin.name.clone(),
                icon: pin.icon,
                windows: Vec::new(),
            });
        }
    }
    for task in tasks {
        let window = (task.window, task.title.clone());
        let group = groups.iter_mut().find(|g| match g.pin {
            // A pinned application gathers its windows in both modes, the windows its
            // launcher opened too.
            Some(_) => task.app.belongs_to(&g.app),
            // The others only in `Stack`, and never when the application is unknown.
            None => multi == MultiWindow::Stack && g.app.same_app(&task.app),
        });
        match group {
            Some(group) => group.windows.push(window),
            None => groups.push(Button {
                pin: None,
                app: task.app.clone(),
                launch: task.app.launch_target(),
                title: task.title.clone(),
                icon: task.icon,
                windows: vec![window],
            }),
        }
    }
    let mut buttons = Vec::new();
    for mut group in groups {
        // The title shown is the focused window's, or the first one's.
        if let Some((_, title)) = group
            .windows
            .iter()
            .find(|(w, _)| Some(*w) == focused)
            .or(group.windows.first())
        {
            group.title = title.clone();
        }
        if multi == MultiWindow::Chain && group.windows.len() > 1 {
            for window in &group.windows {
                buttons.push(Button {
                    title: window.1.clone(),
                    windows: vec![window.clone()],
                    ..group.clone()
                });
            }
        } else {
            buttons.push(group);
        }
    }
    buttons
}

impl Widget for Tasks {
    fn subscriptions(&self) -> &'static [Topic] {
        // Windows: the focus moves, windows flash.
        &[Topic::Tasks, Topic::Windows]
    }

    fn natural_size(&self) -> Size {
        let count = self.buttons.len() as f32;
        let size = self.button_size();
        Size {
            width: count * size.width
                + (count - 1.0).max(0.0) * self.config.gap
                + 2.0 * self.style.padding,
            height: size.height,
        }
    }

    fn update(&mut self, state: &State) -> bool {
        let buttons = buttons(
            &state.pins,
            &state.tasks,
            self.config.pinned,
            self.config.multi_window,
            state.focused,
        );
        let changed = buttons != self.buttons
            || state.focused != self.focused
            || state.attention != self.attention;
        if buttons.len() != self.buttons.len() {
            // The buttons moved: which one is under the pointer is known at its next move, and
            // a press on a button that moved is forgotten.
            self.hovered = None;
            self.press = Press::None;
        }
        self.buttons = buttons;
        self.focused = state.focused;
        self.attention = state.attention.clone();
        changed
    }

    fn render(&self, area: Rect) -> Scene {
        let mut scene = self.style.background(Scene::new(), area);
        let rects = self.layout(area);
        let dragged = match self.press {
            Press::Drag { button, x } => Some((button, x)),
            _ => None,
        };
        for (i, rect) in rects.iter().enumerate() {
            if dragged.is_some_and(|(button, _)| button == i) {
                continue;
            }
            scene = self.render_button(scene, &self.buttons[i], *rect, self.hovered == Some(i));
        }
        // The dragged button follows the pointer, over the others, with a mark where it would
        // land.
        if let Some((button, x)) = dragged {
            if let Some((_, gap)) = self.drop_target(area, x) {
                let mark = Rect {
                    x: gap - 1.0,
                    y: rects[button].y,
                    width: 2.0,
                    height: rects[button].height,
                };
                scene = scene.rounded_rect(mark, 1.0, self.style.foreground);
            }
            let rect = Rect {
                x: x - rects[button].width / 2.0,
                ..rects[button]
            };
            scene = self.render_button(scene, &self.buttons[button], rect, true);
        }
        scene
    }

    fn interactive(&self) -> bool {
        true
    }

    fn pointer(&mut self, input: PointerInput, area: Rect) -> Response {
        let under = match input.kind {
            PointerKind::Leave => None,
            _ => self
                .layout(area)
                .iter()
                .position(|rect| rect.contains(input.x, input.y)),
        };
        let mut redraw = under != self.hovered;
        self.hovered = under;
        let mut action = None;
        match (input.kind, self.press) {
            // Left the bar: a drag in progress is dropped where it started.
            (PointerKind::Leave, press) => {
                if matches!(press, Press::Drag { .. }) {
                    redraw = true;
                }
                self.press = Press::None;
            }
            (PointerKind::Press(MouseButton::Left), _) => {
                self.press = match under {
                    Some(button) => Press::Down { button, x: input.x },
                    None => Press::None,
                };
            }
            (PointerKind::Move, Press::Down { button, x }) => {
                // Only pins have a place of their own to be moved to.
                if (input.x - x).abs() > DRAG_THRESHOLD && self.buttons[button].pin.is_some() {
                    self.press = Press::Drag { button, x: input.x };
                    redraw = true;
                }
            }
            (PointerKind::Move, Press::Drag { button, .. }) => {
                self.press = Press::Drag { button, x: input.x };
                redraw = true;
            }
            (PointerKind::Release(MouseButton::Left), Press::Down { button, .. }) => {
                self.press = Press::None;
                if under == Some(button) {
                    action = self.click(&self.buttons[button]);
                }
            }
            (PointerKind::Release(MouseButton::Left), Press::Drag { button, x }) => {
                self.press = Press::None;
                redraw = true;
                if let (Some(from), Some((to, _))) =
                    (self.buttons[button].pin, self.drop_target(area, x))
                {
                    // Dropped after itself: the pins after it shift back one place.
                    let to = if to > from { to - 1 } else { to };
                    if to != from {
                        action = Some(Action::MovePin { from, to });
                    }
                }
            }
            (PointerKind::Release(MouseButton::Right), _) => {
                action = under.map(|i| self.menu(&self.buttons[i]));
            }
            // Like Windows: a middle click opens a new window of the application.
            (PointerKind::Release(MouseButton::Middle), _) => {
                action = under
                    .and_then(|i| self.buttons[i].launch.clone())
                    .map(Action::Launch);
            }
            _ => {}
        }
        Response { redraw, action }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BarConfig;

    fn app(name: &str) -> AppId {
        AppId {
            aumid: None,
            exe: (!name.is_empty()).then(|| format!(r"C:\{name}.exe")),
        }
    }

    fn task(id: isize, name: &str) -> Task {
        Task {
            window: WindowId(id),
            title: format!("window {id}"),
            app: app(name),
            app_name: name.to_uppercase(),
            icon: None,
        }
    }

    fn pin(name: &str) -> Pin {
        Pin {
            name: name.into(),
            launch: format!(r"C:\{name}.lnk"),
            app: app(name),
            icon: None,
        }
    }

    fn tasks(config: TasksConfig) -> Tasks {
        let style = Style::resolve(&BarConfig::default(), &config.style());
        Tasks::new(&config, style)
    }

    fn stack() -> Tasks {
        tasks(TasksConfig::default())
    }

    fn state(pins: Vec<Pin>, tasks: Vec<Task>, focused: Option<isize>) -> State {
        State {
            pins,
            tasks,
            focused: focused.map(WindowId),
            ..State::default()
        }
    }

    const AREA: Rect = Rect {
        x: 100.0,
        y: 0.0,
        width: 500.0,
        height: 40.0,
    };

    /// The center of the `i`-th button with the default sizes: 40 wide, 4 apart, after a
    /// padding of 6.
    fn center(i: usize) -> (f32, f32) {
        (AREA.x + 6.0 + i as f32 * 44.0 + 20.0, 20.0)
    }

    fn at(kind: PointerKind, (x, y): (f32, f32)) -> PointerInput {
        PointerInput { kind, x, y }
    }

    fn click(tasks: &mut Tasks, button: MouseButton, i: usize) -> Option<Action> {
        tasks.pointer(at(PointerKind::Press(button), center(i)), AREA);
        tasks
            .pointer(at(PointerKind::Release(button), center(i)), AREA)
            .action
    }

    fn windows(button: &Button) -> Vec<isize> {
        button.windows.iter().map(|(w, _)| w.0).collect()
    }

    #[test]
    fn pins_come_first_and_gather_their_windows() {
        let pins = [pin("chrome"), pin("code")];
        let list = [task(1, "discord"), task(2, "chrome"), task(3, "chrome")];
        let stacked = buttons(&pins, &list, true, MultiWindow::Stack, None);
        assert_eq!(stacked.len(), 3);
        assert_eq!(
            (stacked[0].pin, windows(&stacked[0])),
            (Some(0), vec![2, 3])
        );
        assert_eq!((stacked[1].pin, windows(&stacked[1])), (Some(1), vec![]));
        assert_eq!(stacked[1].title, "code");
        assert_eq!((stacked[2].pin, windows(&stacked[2])), (None, vec![1]));
        // Without the pins shown, only what runs.
        assert_eq!(
            buttons(&pins, &list, false, MultiWindow::Stack, None).len(),
            2
        );
    }

    #[test]
    fn chain_gives_each_window_its_button() {
        let pins = [pin("chrome")];
        let list = [
            task(1, "chrome"),
            task(2, "discord"),
            task(3, "discord"),
            task(4, "chrome"),
        ];
        let chained = buttons(&pins, &list, true, MultiWindow::Chain, None);
        let all: Vec<(Option<usize>, Vec<isize>)> =
            chained.iter().map(|b| (b.pin, windows(b))).collect();
        assert_eq!(
            all,
            [
                (Some(0), vec![1]),
                (Some(0), vec![4]),
                (None, vec![2]),
                (None, vec![3]),
            ]
        );
        // Unknown applications are never stacked together.
        let unknown = [task(1, ""), task(2, "")];
        assert_eq!(
            buttons(&[], &unknown, true, MultiWindow::Stack, None).len(),
            2
        );
    }

    #[test]
    fn click_launches_focuses_minimizes_or_cycles() {
        let mut tasks = stack();
        let list = vec![task(1, "a"), task(2, "b"), task(3, "b")];
        tasks.update(&state(vec![pin("code")], list.clone(), Some(1)));
        let left = MouseButton::Left;
        assert_eq!(
            click(&mut tasks, left, 0),
            Some(Action::Launch(r"C:\code.lnk".into()))
        );
        assert_eq!(
            click(&mut tasks, left, 1),
            Some(Action::Minimize(WindowId(1)))
        );
        assert_eq!(click(&mut tasks, left, 2), Some(Action::Focus(WindowId(2))));
        tasks.update(&state(vec![pin("code")], list, Some(2)));
        assert_eq!(click(&mut tasks, left, 2), Some(Action::Focus(WindowId(3))));
    }

    #[test]
    fn list_mode_offers_each_window() {
        let mut tasks = tasks(TasksConfig {
            stack_click: StackClick::List,
            ..TasksConfig::default()
        });
        tasks.update(&state(vec![], vec![task(1, "a"), task(2, "a")], None));
        let Some(Action::Menu(items)) = click(&mut tasks, MouseButton::Left, 0) else {
            panic!("expected a menu");
        };
        let actions: Vec<Action> = items.into_iter().map(|item| item.action).collect();
        assert_eq!(
            actions,
            [Action::Focus(WindowId(1)), Action::Focus(WindowId(2))]
        );
    }

    #[test]
    fn right_click_pins_or_unpins() {
        let mut tasks = stack();
        tasks.update(&state(vec![pin("code")], vec![task(1, "a")], None));
        let menu = |action: Option<Action>| -> Vec<Action> {
            let Some(Action::Menu(items)) = action else {
                panic!("expected a menu");
            };
            items.into_iter().map(|item| item.action).collect()
        };
        assert_eq!(
            menu(click(&mut tasks, MouseButton::Right, 0)),
            [
                Action::Launch(r"C:\code.lnk".into()),
                Action::Unpin(app("code"))
            ]
        );
        assert_eq!(
            menu(click(&mut tasks, MouseButton::Right, 1)),
            [
                Action::Launch(r"C:\a.exe".into()),
                Action::Pin(app("a")),
                Action::Close(WindowId(1)),
            ]
        );
    }

    #[test]
    fn dragging_a_pin_moves_it() {
        let mut tasks = stack();
        tasks.update(&state(vec![pin("a"), pin("b"), pin("c")], vec![], None));
        let (x, y) = center(0);
        tasks.pointer(at(PointerKind::Press(MouseButton::Left), (x, y)), AREA);
        // A small shake is still a click.
        tasks.pointer(at(PointerKind::Move, (x + 3.0, y)), AREA);
        assert!(matches!(tasks.press, Press::Down { .. }));
        // Past the middle of the last pin: dropped at the end.
        let (end, _) = center(2);
        assert!(
            tasks
                .pointer(at(PointerKind::Move, (end + 5.0, y)), AREA)
                .redraw
        );
        let release = tasks.pointer(
            at(PointerKind::Release(MouseButton::Left), (end + 5.0, y)),
            AREA,
        );
        assert_eq!(release.action, Some(Action::MovePin { from: 0, to: 2 }));
        // Dropped where it was: nothing to do.
        tasks.pointer(at(PointerKind::Press(MouseButton::Left), center(1)), AREA);
        let (x, _) = center(1);
        tasks.pointer(at(PointerKind::Move, (x + 10.0, y)), AREA);
        let release = tasks.pointer(
            at(PointerKind::Release(MouseButton::Left), (x + 10.0, y)),
            AREA,
        );
        assert_eq!(release.action, None);
    }

    #[test]
    fn running_apps_cannot_be_dragged() {
        let mut tasks = stack();
        tasks.update(&state(vec![], vec![task(1, "a"), task(2, "b")], None));
        let (x, y) = center(0);
        tasks.pointer(at(PointerKind::Press(MouseButton::Left), (x, y)), AREA);
        tasks.pointer(at(PointerKind::Move, (x + 40.0, y)), AREA);
        assert!(matches!(tasks.press, Press::Down { .. }));
    }

    #[test]
    fn redraws_when_attention_or_focus_change() {
        let mut tasks = stack();
        let list = vec![task(1, "a")];
        assert!(tasks.update(&state(vec![], list.clone(), None)));
        assert!(!tasks.update(&state(vec![], list.clone(), None)));
        let mut flashing = state(vec![], list.clone(), None);
        flashing.attention.insert(WindowId(1));
        assert!(tasks.update(&flashing));
        assert!(tasks.update(&state(vec![], list, Some(1))));
    }
}
