//! The pinned applications and the open windows, as a row of buttons.

use std::collections::HashSet;
use std::time::Duration;

use super::style::Style;
use crate::components::popup::{MenuStyle, TooltipStyle};
use crate::components::{
    Action, Menu, MenuItem, MenuRequest, Response, Tip, TooltipRequest, Widget,
};
use crate::config::{Indicator, MultiWindow, StackClick, TaskWindows, TasksConfig};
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
    /// The monitor the bar is on.
    monitor: String,
    menu_style: MenuStyle,
    tooltip_style: TooltipStyle,
    /// The title, drawn after the icon.
    title_style: TextStyle,
    buttons: Vec<Button>,
    focused: Option<WindowId>,
    attention: HashSet<WindowId>,
    /// The index of the button under the pointer.
    hovered: Option<usize>,
    press: Press,
    /// A tooltip is on screen: moving to another button shows its own at once.
    tooltip: bool,
    /// How far each button is drawn from its place, in DIPs: buttons glide to their place
    /// instead of jumping when the row changes, and make room for a dragged pin.
    offsets: Vec<f32>,
    /// What the buttons were built from, to build them again after a drop.
    pins: Vec<Pin>,
    tasks: Vec<Task>,
    /// The pins in the order a drop gave them, until the tasks source sends that order back:
    /// events sent meanwhile still have the old one.
    moved: Option<Vec<Pin>>,
}

/// What one button stands for.
#[derive(Debug, Clone, PartialEq)]
struct Button {
    /// The pin it stands for, as an index among the pins.
    pin: Option<usize>,
    app: AppId,
    /// The application's name: the pin's, or the one the shell gives its program.
    name: String,
    /// What a click opens when no window is open, and what a middle click opens.
    launch: Option<String>,
    /// The pin's name, or the title of the window shown.
    title: String,
    icon: Option<ImageId>,
    /// In the order they were opened.
    windows: Vec<(WindowId, String)>,
}

/// What tells a button apart from the others when the row changes.
type ButtonKey = (Option<String>, Option<WindowId>);

impl Button {
    /// A pin by what it opens, a window by its id.
    fn key(&self) -> ButtonKey {
        let launch = self.pin.and(self.launch.clone());
        (launch, self.windows.first().map(|(w, _)| *w))
    }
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
    /// A pin being dragged to another place: `block` is its first button, `x` where the
    /// pointer is from the left of the module, `grab` where it holds the pin from its left edge.
    Drag {
        block: usize,
        x: f32,
        grab: f32,
    },
}

impl Tasks {
    pub fn new(
        config: &TasksConfig,
        monitor: &str,
        style: Style,
        menu_style: MenuStyle,
        tooltip_style: TooltipStyle,
    ) -> Self {
        let title_style = TextStyle {
            align: TextAlign::Leading,
            ..style.font.clone()
        };
        Self {
            style,
            config: config.clone(),
            monitor: monitor.to_owned(),
            menu_style,
            tooltip_style,
            title_style,
            buttons: Vec::new(),
            focused: None,
            attention: HashSet::new(),
            hovered: None,
            press: Press::None,
            tooltip: false,
            offsets: Vec::new(),
            pins: Vec::new(),
            tasks: Vec::new(),
            moved: None,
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
    /// windows on one button, go through them or list them. Shift opens a new window, Ctrl goes
    /// through the windows whatever `stack_click` says.
    fn click(&self, button: &Button, rect: Rect, input: LayerInput) -> Response {
        let windows = &button.windows;
        let focused = self
            .focused
            .and_then(|f| windows.iter().position(|(w, _)| *w == f));
        let action = match (windows.len(), focused) {
            _ if input.shift => button.launch.clone().map(Action::Launch),
            (0, _) => button.launch.clone().map(Action::Launch),
            (1, Some(_)) => Some(Action::Minimize(windows[0].0)),
            (1, None) => Some(Action::Focus(windows[0].0)),
            _ if self.config.stack_click == StackClick::List && !input.ctrl => {
                let menu = Menu {
                    sections: vec![self.window_items(button)],
                };
                return self.menu_response(menu, rect);
            }
            (count, Some(i)) => Some(Action::Focus(windows[(i + 1) % count].0)),
            (_, None) => Some(Action::Focus(windows[0].0)),
        };
        Response {
            action,
            ..Response::default()
        }
    }

    /// One item per window, to bring it forward.
    fn window_items(&self, button: &Button) -> Vec<MenuItem> {
        button
            .windows
            .iter()
            .map(|(window, title)| MenuItem {
                label: title.clone(),
                icon: button.icon,
                action: Action::Focus(*window),
            })
            .collect()
    }

    /// The right-click menu, laid out as Windows does: the windows when there are several, a new
    /// window (the application's name) and the pin, then closing.
    fn menu(&self, button: &Button) -> Menu {
        let labels = &self.config.labels;
        let windows = if button.windows.len() > 1 {
            self.window_items(button)
        } else {
            Vec::new()
        };
        let mut app = Vec::new();
        if let Some(launch) = &button.launch {
            app.push(MenuItem {
                label: button.name.clone(),
                icon: button.icon,
                action: Action::Launch(launch.clone()),
            });
        }
        if button.pin.is_some() {
            app.push(MenuItem {
                label: labels.unpin.clone(),
                icon: None,
                action: Action::Unpin(button.app.clone()),
            });
        } else if button.launch.is_some() {
            app.push(MenuItem {
                label: labels.pin.clone(),
                icon: None,
                action: Action::Pin(button.app.clone()),
            });
        }
        let close = match button.windows.as_slice() {
            [] => Vec::new(),
            [(window, _)] => vec![MenuItem {
                label: labels.close.clone(),
                icon: None,
                action: Action::Close(*window),
            }],
            windows => vec![MenuItem {
                label: labels.close_all.clone(),
                icon: None,
                action: Action::CloseAll(windows.iter().map(|(w, _)| *w).collect()),
            }],
        };
        Menu {
            sections: vec![windows, app, close],
        }
    }

    fn menu_response(&self, menu: Menu, anchor: Rect) -> Response {
        Response {
            menu: Some(MenuRequest {
                menu,
                anchor,
                style: self.menu_style.clone(),
            }),
            ..Response::default()
        }
    }

    /// What the tooltip of a button says: the window's title, or the application's name with
    /// how many windows it has.
    fn tooltip_text(button: &Button) -> String {
        match button.windows.as_slice() {
            [] => button.name.clone(),
            [(_, title)] => title.clone(),
            windows => format!("{} ({})", button.name, windows.len()),
        }
    }

    fn show_tooltip(&mut self, button: usize, area: Rect) -> Tip {
        let Some(anchor) = self.layout(area).get(button).copied() else {
            return Tip::Hide;
        };
        self.tooltip = true;
        Tip::Show(Box::new(TooltipRequest {
            text: Self::tooltip_text(&self.buttons[button]),
            anchor,
            style: self.tooltip_style.clone(),
        }))
    }

    fn hide_tooltip(&mut self) -> Tip {
        if std::mem::take(&mut self.tooltip) {
            Tip::Hide
        } else {
            Tip::Keep
        }
    }

    /// From one button's left edge to the next one's.
    fn stride(&self) -> f32 {
        self.button_size().width + self.config.gap
    }

    /// Where button `i` belongs, from the left of the module.
    fn slot(&self, i: usize) -> f32 {
        self.style.padding + i as f32 * self.stride()
    }

    /// The pins on the bar, in order, as (first button, number of buttons): a pin has one
    /// button per window in `chain`.
    fn blocks(&self) -> Vec<(usize, usize)> {
        let mut blocks: Vec<(usize, usize)> = Vec::new();
        let mut last = None;
        for (i, button) in self.buttons.iter().enumerate() {
            let Some(pin) = button.pin else { break };
            match blocks.last_mut() {
                Some((_, len)) if last == Some(pin) => *len += 1,
                _ => blocks.push((i, 1)),
            }
            last = Some(pin);
        }
        blocks
    }

    /// While a pin is dragged: where it would land among the pins, and how far each button is
    /// to be drawn from its place. The dragged pin follows the pointer, kept within the pins,
    /// and the pins it passes make room for it.
    fn drag_plan(&self) -> Option<(usize, usize, Vec<f32>)> {
        let Press::Drag { block, x, grab } = self.press else {
            return None;
        };
        let blocks = self.blocks();
        let from = blocks.iter().position(|&(start, _)| start == block)?;
        let (_, len) = blocks[from];
        let pinned = blocks.iter().map(|&(_, len)| len).sum::<usize>();
        let stride = self.stride();
        let left = (x - grab).clamp(self.slot(0), self.slot(pinned - len));
        let half = |len: usize| (len as f32 * stride - self.config.gap) / 2.0;
        // The pins whose middle the dragged one's middle has passed go before it.
        let to = blocks
            .iter()
            .enumerate()
            .filter(|&(i, &(start, len))| {
                i != from && self.slot(start) + half(len) <= left + half(blocks[from].1)
            })
            .count();
        let mut order: Vec<usize> = (0..blocks.len()).filter(|&i| i != from).collect();
        order.insert(to, from);
        let mut offsets = vec![0.0; self.buttons.len()];
        let mut place = 0;
        for i in order {
            let (start, len) = blocks[i];
            for k in 0..len {
                offsets[start + k] = if i == from {
                    left + k as f32 * stride - self.slot(start + k)
                } else {
                    self.slot(place + k) - self.slot(start + k)
                };
            }
            place += len;
        }
        Some((from, to, offsets))
    }

    /// Where each button should be drawn from its place.
    fn targets(&self) -> Vec<f32> {
        match self.drag_plan() {
            Some((_, _, offsets)) => offsets,
            None => vec![0.0; self.buttons.len()],
        }
    }

    /// The buttons being dragged, which follow the pointer without delay.
    fn dragged(&self) -> std::ops::Range<usize> {
        match self.press {
            Press::Drag { block, .. } => {
                let len = self
                    .blocks()
                    .iter()
                    .find(|&&(start, _)| start == block)
                    .map_or(0, |&(_, len)| len);
                block..block + len
            }
            _ => 0..0,
        }
    }

    /// Puts the dragged buttons under the pointer at once.
    fn follow_pointer(&mut self) {
        let targets = self.targets();
        for i in self.dragged() {
            self.offsets[i] = targets[i];
        }
    }

    /// One step of the glide to `targets`: each frame closes the same share of what is left,
    /// fast at first and slowing down, like an ease-out.
    fn step(&mut self, elapsed: Duration) -> bool {
        let targets = self.targets();
        let keep = if self.config.slide == 0 {
            0.0
        } else {
            // What is left after this frame, for 95 % of the way to be done in `slide`
            // whatever the frame rate.
            (-elapsed.as_secs_f32() * 1000.0 * 3.0 / self.config.slide as f32).exp()
        };
        let dragged = self.dragged();
        let mut changed = false;
        for (i, (offset, target)) in self.offsets.iter_mut().zip(targets).enumerate() {
            let next = if dragged.contains(&i) || (target - *offset).abs() < 0.5 {
                target
            } else {
                target + (*offset - target) * keep
            };
            changed |= next != *offset;
            *offset = next;
        }
        changed
    }

    /// Builds the buttons again from the pins and windows.
    /// Each button that was already there starts from where it was drawn, and glides.
    fn rebuild(&mut self) {
        let buttons = buttons(
            &self.pins,
            &self.tasks,
            self.config.pinned,
            self.config.multi_window,
            self.focused,
        );
        let drawn: Vec<(ButtonKey, f32)> = self
            .buttons
            .iter()
            .enumerate()
            .map(|(i, button)| {
                (
                    button.key(),
                    self.slot(i) + self.offsets.get(i).copied().unwrap_or(0.0),
                )
            })
            .collect();
        self.offsets = buttons
            .iter()
            .enumerate()
            .map(|(i, button)| {
                let key = button.key();
                drawn
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map_or(0.0, |(_, x)| x - self.slot(i))
            })
            .collect();
        if self.config.slide == 0 {
            self.offsets.fill(0.0);
        }
        self.buttons = buttons;
    }

    fn render_button(&self, mut scene: Scene, index: usize, rect: Rect, floating: bool) -> Scene {
        let config = &self.config;
        let button = &self.buttons[index];
        let hovered = floating || self.hovered == Some(index);
        let pressed =
            hovered && matches!(self.press, Press::Down { button, .. } if button == index);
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
        let background = if pressed {
            Some(config.pressed)
        } else if attention {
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

        // Held down, the icon sinks a little, as on Windows.
        let shrink = if pressed { 2.0 } else { 0.0 };
        let icon = Rect {
            x: rect.x + config.button_padding + shrink / 2.0,
            y: rect.y + config.button_padding + shrink / 2.0,
            width: config.icon_size - shrink,
            height: config.icon_size - shrink,
        };
        scene = match button.icon {
            Some(id) => scene.image(id, icon),
            // An application without an icon gets the first letter of its name.
            None => {
                let letter: String = button.name.chars().take(1).collect();
                scene
                    .rounded_rect(icon, 4.0, self.style.foreground.with_alpha(0.2))
                    .text(letter, icon, self.style.font.clone(), self.style.foreground)
            }
        };

        if config.titles {
            let left = rect.x + config.button_padding * 2.0 + config.icon_size;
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
        let center = rect.x + config.button_padding + config.icon_size / 2.0;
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
                name: pin.name.clone(),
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
                name: task.app_name.clone(),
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
        // After a drop, the pins keep their new order until the source sends it back.
        match &self.moved {
            Some(shown) if *shown != state.pins => {}
            _ => {
                self.moved = None;
                self.pins = state.pins.clone();
            }
        }
        self.tasks = state
            .tasks
            .iter()
            .filter(|task| match self.config.windows {
                TaskWindows::All => true,
                // A window on no known monitor is on every bar rather than on none.
                TaskWindows::Monitor => task.monitor.as_ref().is_none_or(|m| *m == self.monitor),
            })
            .cloned()
            .collect();
        let before = self.buttons.clone();
        let changed_focus = state.focused != self.focused || state.attention != self.attention;
        self.focused = state.focused;
        self.attention = state.attention.clone();
        self.rebuild();
        if self.buttons.len() != before.len() {
            // The buttons moved: which one is under the pointer is known at its next move, and
            // a press on a button that moved is forgotten.
            self.hovered = None;
            self.press = Press::None;
        }
        self.buttons != before || changed_focus
    }

    fn render(&self, area: Rect) -> Scene {
        let mut scene = self.style.background(Scene::new(), area);
        let rects: Vec<Rect> = self
            .layout(area)
            .into_iter()
            .zip(&self.offsets)
            .map(|(rect, offset)| rect.offset(*offset, 0.0))
            .collect();
        let dragged = self.dragged();
        for (i, rect) in rects.iter().enumerate() {
            if !dragged.contains(&i) {
                scene = self.render_button(scene, i, *rect, false);
            }
        }
        // The dragged pin over the others.
        for i in dragged {
            scene = self.render_button(scene, i, rects[i], true);
        }
        scene
    }

    fn interactive(&self) -> bool {
        true
    }

    fn animating(&self) -> bool {
        self.offsets
            .iter()
            .zip(self.targets())
            .any(|(offset, target)| *offset != target)
    }

    fn pointer(&mut self, input: LayerInput, area: Rect) -> Response {
        let mut response = Response::default();
        match input.kind {
            InputKind::Frame(elapsed) => {
                response.redraw = self.step(elapsed);
                return response;
            }
            // The pointer rested on a button long enough.
            InputKind::Timer => {
                if let (Some(button), Press::None) = (self.hovered, self.press) {
                    response.tip = self.show_tooltip(button, area);
                }
                return response;
            }
            kind if !kind.is_pointer() => return response,
            _ => {}
        }
        let rects = self.layout(area);
        let under = match input.kind {
            InputKind::Leave => None,
            _ => rects
                .iter()
                .position(|rect| rect.contains(input.x, input.y)),
        };
        if under != self.hovered {
            response.redraw = true;
            response.tip = match under {
                Some(button) if self.tooltip => self.show_tooltip(button, area),
                Some(_) if self.tooltip_style.enabled => {
                    response.timer = Some(self.tooltip_style.delay);
                    Tip::Keep
                }
                _ => self.hide_tooltip(),
            };
        }
        self.hovered = under;
        // From the left of the module, as the slots are.
        let x = input.x - area.x;
        match (input.kind, self.press) {
            // Left the bar: a dragged pin glides back to its place.
            (InputKind::Leave, press) => {
                response.redraw |= press != Press::None;
                self.press = Press::None;
            }
            (InputKind::Press(button), _) => {
                if response.tip == Tip::Keep {
                    response.tip = self.hide_tooltip();
                }
                if button == MouseButton::Left {
                    self.press = match under {
                        Some(button) => Press::Down { button, x },
                        None => Press::None,
                    };
                    response.redraw = true;
                }
            }
            (InputKind::Move, Press::Down { button, x: down }) => {
                // Only pins have a place of their own to be moved to.
                let block = self
                    .blocks()
                    .into_iter()
                    .find(|&(start, len)| (start..start + len).contains(&button));
                if (x - down).abs() > DRAG_THRESHOLD
                    && let Some((block, _)) = block
                {
                    // Held where it was grabbed, rather than jumping under the pointer.
                    let grab = down - (self.slot(block) + self.offsets[block]);
                    self.press = Press::Drag { block, x, grab };
                    self.follow_pointer();
                    response.redraw = true;
                }
            }
            (InputKind::Move, Press::Drag { block, grab, .. }) => {
                self.press = Press::Drag { block, x, grab };
                self.follow_pointer();
                response.redraw = true;
            }
            (InputKind::Release(MouseButton::Left), Press::Down { button, .. }) => {
                self.press = Press::None;
                response.redraw = true;
                if under == Some(button) {
                    let click = self.click(&self.buttons[button], rects[button], input);
                    response.action = click.action;
                    response.menu = click.menu;
                }
            }
            (InputKind::Release(MouseButton::Left), Press::Drag { .. }) => {
                let plan = self.drag_plan();
                self.press = Press::None;
                response.redraw = true;
                if let Some((from, to, _)) = plan
                    && from != to
                {
                    // Shown at once in the new order; the pin glides from where it was dropped
                    // into its place.
                    let mut pins = self.pins.clone();
                    let pin = pins.remove(from);
                    pins.insert(to, pin);
                    self.pins = pins.clone();
                    self.moved = Some(pins);
                    self.rebuild();
                    response.action = Some(Action::MovePin { from, to });
                }
            }
            (InputKind::Release(MouseButton::Right), _) => {
                if let Some(i) = under {
                    let menu = self.menu(&self.buttons[i]);
                    response.menu = self.menu_response(menu, rects[i]).menu;
                }
            }
            // Like Windows: a middle click opens a new window of the application.
            (InputKind::Release(MouseButton::Middle), _) => {
                response.action = under
                    .and_then(|i| self.buttons[i].launch.clone())
                    .map(Action::Launch);
            }
            _ => {}
        }
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BarConfig;

    fn app(name: &str) -> AppId {
        AppId {
            aumid: None,
            exe: (!name.is_empty()).then(|| format!(r"C:\Apps\{name}\{name}.exe")),
        }
    }

    /// The monitor of the bar.
    const MONITOR: &str = "left";

    fn task(id: isize, name: &str) -> Task {
        Task {
            window: WindowId(id),
            title: format!("window {id}"),
            app: app(name),
            app_name: name.to_uppercase(),
            icon: None,
            monitor: Some(MONITOR.into()),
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
        let bar = BarConfig::default();
        let style = Style::resolve(&bar, &config.style());
        let menu = MenuStyle::resolve(&bar.menu, &bar);
        let tooltip = TooltipStyle::resolve(&bar.tooltip, &bar);
        Tasks::new(&config, MONITOR, style, menu, tooltip)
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

    #[test]
    fn lists_the_windows_of_its_monitor() {
        let elsewhere = Task {
            monitor: Some("right".into()),
            ..task(2, "b")
        };
        let state = state(vec![pin("b")], vec![task(1, "a"), elsewhere], None);
        let windows = |tasks: &Tasks| -> Vec<Vec<isize>> {
            let ids = |b: &Button| b.windows.iter().map(|(w, _)| w.0).collect();
            tasks.buttons.iter().map(ids).collect()
        };
        let mut own = stack();
        own.update(&state);
        // The pin stays, as if its application did not run.
        assert_eq!(windows(&own), [vec![], vec![1]]);
        let mut all = tasks(TasksConfig {
            windows: TaskWindows::All,
            ..TasksConfig::default()
        });
        all.update(&state);
        assert_eq!(windows(&all), [vec![2], vec![1]]);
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

    fn at(kind: InputKind, (x, y): (f32, f32)) -> LayerInput {
        LayerInput::at(kind, x, y)
    }

    fn click_with(tasks: &mut Tasks, button: MouseButton, i: usize, shift: bool) -> Response {
        tasks.pointer(at(InputKind::Press(button), center(i)), AREA);
        let release = LayerInput {
            shift,
            ..at(InputKind::Release(button), center(i))
        };
        tasks.pointer(release, AREA)
    }

    fn click(tasks: &mut Tasks, button: MouseButton, i: usize) -> Option<Action> {
        click_with(tasks, button, i, false).action
    }

    fn menu_actions(response: Response) -> Vec<Vec<Action>> {
        let request = response.menu.expect("a menu");
        request
            .menu
            .sections
            .into_iter()
            .map(|section| section.into_iter().map(|item| item.action).collect())
            .collect()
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
        assert_eq!(stacked[2].name, "DISCORD");
        // Without the pins shown, only what runs.
        assert_eq!(
            buttons(&pins, &list, false, MultiWindow::Stack, None).len(),
            2
        );
    }

    #[test]
    fn pins_gather_the_windows_of_their_launcher() {
        let mut launcher = pin("discord");
        launcher.app.exe = Some(r"C:\Apps\discord\Update.exe".into());
        let list = [task(1, "discord")];
        let all = buttons(&[launcher], &list, true, MultiWindow::Chain, None);
        assert_eq!(all.len(), 1);
        assert_eq!(windows(&all[0]), [1]);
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
        // Shift opens a new window instead.
        let shifted = click_with(&mut tasks, left, 2, true).action;
        assert_eq!(shifted, Some(Action::Launch(r"C:\Apps\b\b.exe".into())));
    }

    #[test]
    fn list_mode_offers_each_window() {
        let mut tasks = tasks(TasksConfig {
            stack_click: StackClick::List,
            ..TasksConfig::default()
        });
        tasks.update(&state(vec![], vec![task(1, "a"), task(2, "a")], None));
        let response = click_with(&mut tasks, MouseButton::Left, 0, false);
        assert_eq!(
            menu_actions(response),
            [[Action::Focus(WindowId(1)), Action::Focus(WindowId(2))]]
        );
    }

    #[test]
    fn right_click_menu_follows_windows() {
        let mut tasks = stack();
        let list = vec![task(1, "a"), task(2, "b"), task(3, "b")];
        tasks.update(&state(vec![pin("code")], list, None));
        let right = MouseButton::Right;
        assert_eq!(
            menu_actions(click_with(&mut tasks, right, 0, false)),
            [
                vec![],
                vec![
                    Action::Launch(r"C:\code.lnk".into()),
                    Action::Unpin(app("code"))
                ],
                vec![],
            ]
        );
        assert_eq!(
            menu_actions(click_with(&mut tasks, right, 1, false)),
            [
                vec![],
                vec![
                    Action::Launch(r"C:\Apps\a\a.exe".into()),
                    Action::Pin(app("a"))
                ],
                vec![Action::Close(WindowId(1))],
            ]
        );
        let stack = menu_actions(click_with(&mut tasks, right, 2, false));
        assert_eq!(
            stack[0],
            [Action::Focus(WindowId(2)), Action::Focus(WindowId(3))]
        );
        assert_eq!(stack[2], [Action::CloseAll(vec![WindowId(2), WindowId(3)])]);
    }

    #[test]
    fn tooltip_waits_then_follows_the_pointer() {
        let mut tasks = stack();
        let list = vec![task(1, "a"), task(2, "b"), task(3, "b")];
        tasks.update(&state(vec![pin("code")], list, None));
        let enter = tasks.pointer(at(InputKind::Move, center(0)), AREA);
        assert_eq!(enter.timer, Some(tasks.tooltip_style.delay));
        assert_eq!(enter.tip, Tip::Keep);
        let text = |tip: Tip| match tip {
            Tip::Show(request) => request.text,
            other => panic!("expected a tooltip, got {other:?}"),
        };
        let shown = tasks.pointer(LayerInput::at(InputKind::Timer, 0.0, 0.0), AREA);
        assert_eq!(text(shown.tip), "code");
        // Once shown, the next button's comes at once.
        let next = tasks.pointer(at(InputKind::Move, center(1)), AREA);
        assert_eq!(text(next.tip), "window 1");
        let stack = tasks.pointer(at(InputKind::Move, center(2)), AREA);
        assert_eq!(text(stack.tip), "B (2)");
        let left = tasks.pointer(at(InputKind::Leave, (0.0, 0.0)), AREA);
        assert_eq!(left.tip, Tip::Hide);
        // A timer that fires after the pointer left shows nothing.
        let late = tasks.pointer(LayerInput::at(InputKind::Timer, 0.0, 0.0), AREA);
        assert_eq!(late.tip, Tip::Keep);
    }

    #[test]
    fn dragging_a_pin_moves_it() {
        let mut tasks = stack();
        tasks.update(&state(vec![pin("a"), pin("b"), pin("c")], vec![], None));
        let (x, y) = center(0);
        tasks.pointer(at(InputKind::Press(MouseButton::Left), (x, y)), AREA);
        // A small shake is still a click.
        tasks.pointer(at(InputKind::Move, (x + 3.0, y)), AREA);
        assert!(matches!(tasks.press, Press::Down { .. }));
        // Held where it was grabbed: it moves by as much as the pointer, without jumping.
        tasks.pointer(at(InputKind::Move, (x + 10.0, y)), AREA);
        assert_eq!(tasks.offsets[0], 10.0);
        // Past the middle of the last pin: the others make room, gliding there.
        let (end, _) = center(2);
        assert!(
            tasks
                .pointer(at(InputKind::Move, (end + 5.0, y)), AREA)
                .redraw
        );
        assert!(tasks.animating());
        settle(&mut tasks);
        assert_eq!(tasks.offsets, [88.0, -44.0, -44.0]);
        let release = InputKind::Release(MouseButton::Left);
        let dropped = tasks.pointer(at(release, (end + 5.0, y)), AREA);
        assert_eq!(dropped.action, Some(Action::MovePin { from: 0, to: 2 }));
        // Shown in the new order at once, nothing left to glide.
        let names: Vec<&str> = tasks.buttons.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["b", "c", "a"]);
        assert!(!tasks.animating());
        // Until the source sends the new order back, events keep the drop's order.
        tasks.update(&state(vec![pin("a"), pin("b"), pin("c")], vec![], None));
        assert_eq!(tasks.buttons[2].name, "a");
        // Dropped where it was: nothing to do, and it glides back.
        tasks.pointer(at(InputKind::Press(MouseButton::Left), center(1)), AREA);
        let (x, _) = center(1);
        tasks.pointer(at(InputKind::Move, (x + 10.0, y)), AREA);
        let dropped = tasks.pointer(at(release, (x + 10.0, y)), AREA);
        assert_eq!(dropped.action, None);
        assert!(tasks.animating());
        settle(&mut tasks);
        assert_eq!(tasks.offsets, [0.0, 0.0, 0.0]);
    }

    /// Plays the frames until nothing moves.
    fn settle(tasks: &mut Tasks) {
        for _ in 0..100 {
            if !tasks.animating() {
                return;
            }
            let frame = InputKind::Frame(Duration::from_millis(16));
            tasks.pointer(LayerInput::at(frame, 0.0, 0.0), AREA);
        }
        panic!("still moving: {:?}", tasks.offsets);
    }

    #[test]
    fn buttons_glide_when_a_window_opens() {
        let mut tasks = stack();
        tasks.update(&state(vec![pin("b")], vec![task(1, "a")], None));
        // A window of a new application before the others would push them.
        tasks.update(&state(vec![pin("x"), pin("b")], vec![task(1, "a")], None));
        assert!(tasks.animating());
        assert_eq!(tasks.offsets[1], -44.0);
        settle(&mut tasks);
    }

    #[test]
    fn running_apps_cannot_be_dragged() {
        let mut tasks = stack();
        tasks.update(&state(vec![], vec![task(1, "a"), task(2, "b")], None));
        let (x, y) = center(0);
        tasks.pointer(at(InputKind::Press(MouseButton::Left), (x, y)), AREA);
        tasks.pointer(at(InputKind::Move, (x + 40.0, y)), AREA);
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
