//! Popups: a menu and a tooltip, each drawn in a layer of its own above the bar. Widgets ask
//! for them in their `Response`; the app places, shows and closes them.

use std::time::Duration;

use super::Action;
use crate::config::{BarConfig, FontOverride, MenuConfig, TooltipConfig};
use crate::model::{ImageId, MouseButton};
use crate::render::*;

/// Room around a popup's box inside its layer: for the shadow, and so that the slide-in is not
/// cut by the layer's edge.
pub const MARGIN: f32 = 16.0;

/// How far a popup slides when it opens.
const SLIDE: f32 = 6.0;

/// The height of the line between two groups of items.
const SEPARATOR: f32 = 9.0;

/// Between an item's icon and its label.
const ICON_GAP: f32 = 10.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    /// Groups of items, with a line between two groups. Empty groups are left out.
    pub sections: Vec<Vec<MenuItem>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuItem {
    pub label: String,
    pub icon: Option<ImageId>,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuRequest {
    pub menu: Menu,
    /// What the menu belongs to (a button), in the widget's layer: the menu opens next to it.
    pub anchor: Rect,
    pub style: MenuStyle,
}

/// What a widget wants done with its tooltip.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Tip {
    #[default]
    Keep,
    Show(Box<TooltipRequest>),
    Hide,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TooltipRequest {
    pub text: String,
    /// What the tooltip is about, in the widget's layer.
    pub anchor: Rect,
    pub style: TooltipStyle,
}

/// The box every popup is drawn in, once what its section leaves out was taken from the bar.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub background: Paint,
    pub foreground: Color,
    pub radius: f32,
    pub border_width: f32,
    pub border_color: Paint,
    pub shadow: Color,
    pub gap: f32,
    pub font: TextStyle,
    pub duration: Duration,
    pub easing: Easing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuStyle {
    pub frame: Frame,
    pub padding: f32,
    pub item_height: f32,
    pub item_padding: f32,
    pub item_radius: f32,
    pub hover: Paint,
    pub separator: Color,
    pub icon_size: f32,
    pub min_width: f32,
    pub max_width: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TooltipStyle {
    pub frame: Frame,
    pub enabled: bool,
    pub delay: Duration,
    pub height: f32,
    pub padding: f32,
    pub max_width: f32,
}

macro_rules! frame {
    ($config:expr, $bar:expr, $align:expr) => {
        Frame {
            background: $config.background,
            foreground: $config.foreground.unwrap_or($bar.foreground),
            radius: $config.radius,
            border_width: $config.border_width,
            border_color: $config.border_color,
            shadow: $config.shadow,
            gap: $config.gap,
            font: font(&$config.font, $bar, $align),
            duration: Duration::from_millis($config.animation.duration),
            easing: $config.animation.easing,
        }
    };
}

impl MenuStyle {
    pub fn resolve(config: &MenuConfig, bar: &BarConfig) -> Self {
        Self {
            frame: frame!(config, bar, TextAlign::Leading),
            padding: config.padding,
            item_height: config.item_height,
            item_padding: config.item_padding,
            item_radius: config.item_radius,
            hover: config.hover,
            separator: config.separator,
            icon_size: config.icon_size,
            min_width: config.min_width,
            max_width: config.max_width.max(config.min_width),
        }
    }
}

impl TooltipStyle {
    pub fn resolve(config: &TooltipConfig, bar: &BarConfig) -> Self {
        Self {
            frame: frame!(config, bar, TextAlign::Center),
            enabled: config.enabled,
            delay: Duration::from_millis(config.delay),
            height: config.height,
            padding: config.padding,
            max_width: config.max_width,
        }
    }
}

fn font(own: &FontOverride, bar: &BarConfig, align: TextAlign) -> TextStyle {
    TextStyle {
        family: own
            .family
            .clone()
            .unwrap_or_else(|| bar.font.family.clone()),
        size: own.size.unwrap_or(bar.font.size),
        weight: own.weight.unwrap_or(bar.font.weight),
        align,
    }
}

/// Which way a popup opens from what it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
}

/// Where a popup's box of `size` goes for `anchor`, both in screen DIPs: centered on it, on the
/// side with more room (above a bar at the bottom), and kept on the screen.
pub fn place(anchor: Rect, size: Size, screen: Rect, gap: f32) -> (Rect, Direction) {
    let above = anchor.y - screen.y;
    let below = screen.y + screen.height - (anchor.y + anchor.height);
    let direction = if above >= below {
        Direction::Up
    } else {
        Direction::Down
    };
    let y = match direction {
        Direction::Up => anchor.y - gap - size.height,
        Direction::Down => anchor.y + anchor.height + gap,
    };
    let x = anchor.x + (anchor.width - size.width) / 2.0;
    let x = x
        .min(screen.x + screen.width - gap - size.width)
        .max(screen.x + gap);
    let rect = Rect {
        x: x.round(),
        y: y.round(),
        width: size.width,
        height: size.height,
    };
    (rect, direction)
}

/// The slide a popup opens with: from a little towards what it belongs to.
pub fn entrance(frame: &Frame, direction: Direction) -> Option<Animation> {
    if frame.duration.is_zero() {
        return None;
    }
    Some(Animation {
        property: AnimatedProperty::OffsetY,
        from: match direction {
            Direction::Up => SLIDE,
            Direction::Down => -SLIDE,
        },
        to: 0.0,
        duration: frame.duration,
        easing: frame.easing,
    })
}

/// The box: a soft shadow, the background and the border.
fn draw_frame(mut scene: Scene, rect: Rect, frame: &Frame) -> Scene {
    if frame.shadow.a > 0.0 {
        // Rings growing outwards, each fainter: a cheap blur, shifted down as if lit from above.
        const RINGS: usize = 5;
        for ring in (1..=RINGS).rev() {
            let spread = ring as f32 * 2.0;
            let alpha = frame.shadow.a / RINGS as f32 * (1.0 - (ring - 1) as f32 / RINGS as f32);
            scene = scene.rounded_rect(
                rect.inflate(spread).offset(0.0, 2.0),
                frame.radius + spread,
                frame.shadow.with_alpha(alpha),
            );
        }
    }
    scene = scene.rounded_rect(rect, frame.radius, frame.background);
    if frame.border_width > 0.0 {
        scene =
            scene.rounded_rect_outline(rect, frame.radius, frame.border_color, frame.border_width);
    }
    scene
}

/// Measures a text's width in DIPs.
pub type Measure<'a> = &'a dyn Fn(&str, &TextStyle) -> f32;

/// An open menu.
pub struct MenuView {
    style: MenuStyle,
    /// The items, in order; `separators[i]` is whether a line comes before item `i`.
    items: Vec<MenuItem>,
    separators: Vec<bool>,
    size: Size,
    /// The item under the pointer or chosen with the arrow keys.
    hovered: Option<usize>,
}

/// What the app must do after input on a menu.
#[derive(Debug, Default, PartialEq)]
pub struct MenuResponse {
    pub redraw: bool,
    pub close: bool,
    pub action: Option<Action>,
}

impl MenuView {
    pub fn new(menu: Menu, style: MenuStyle, measure: Measure) -> Self {
        let mut items = Vec::new();
        let mut separators = Vec::new();
        for section in menu.sections.into_iter().filter(|s| !s.is_empty()) {
            let first = items.len();
            for item in section {
                separators.push(first != 0 && items.len() == first);
                items.push(item);
            }
        }
        let icons = style.icon_size > 0.0 && items.iter().any(|item| item.icon.is_some());
        let label = items
            .iter()
            .map(|item| measure(&item.label, &style.frame.font))
            .fold(0.0, f32::max);
        let content = label
            + 2.0 * style.item_padding
            + if icons {
                style.icon_size + ICON_GAP
            } else {
                0.0
            };
        let width = content.clamp(style.min_width, style.max_width) + 2.0 * style.padding;
        let lines = separators.iter().filter(|&&line| line).count() as f32;
        let height =
            2.0 * style.padding + items.len() as f32 * style.item_height + lines * SEPARATOR;
        Self {
            style,
            items,
            separators,
            size: Size { width, height },
            hovered: None,
        }
    }

    /// The box, without the margin around it.
    pub fn size(&self) -> Size {
        self.size
    }

    pub fn frame(&self) -> &Frame {
        &self.style.frame
    }

    /// Each item's rectangle, and the separator lines, in `area` (the box).
    fn layout(&self, area: Rect) -> (Vec<Rect>, Vec<Rect>) {
        let style = &self.style;
        let mut y = area.y + style.padding;
        let (mut items, mut lines) = (Vec::new(), Vec::new());
        for &line in &self.separators {
            if line {
                lines.push(Rect {
                    x: area.x + style.padding + style.item_padding,
                    y: (y + SEPARATOR / 2.0).floor(),
                    width: area.width - 2.0 * (style.padding + style.item_padding),
                    height: 1.0,
                });
                y += SEPARATOR;
            }
            items.push(Rect {
                x: area.x + style.padding,
                y,
                width: area.width - 2.0 * style.padding,
                height: style.item_height,
            });
            y += style.item_height;
        }
        (items, lines)
    }

    pub fn render(&self, area: Rect) -> Scene {
        let style = &self.style;
        let mut scene = draw_frame(Scene::new(), area, &style.frame);
        let (items, lines) = self.layout(area);
        for line in lines {
            scene = scene.rounded_rect(line, 0.0, style.separator);
        }
        let icons = style.icon_size > 0.0 && self.items.iter().any(|item| item.icon.is_some());
        for (i, (item, rect)) in self.items.iter().zip(items).enumerate() {
            if self.hovered == Some(i) {
                scene = scene.rounded_rect(rect, style.item_radius, style.hover);
            }
            let mut left = rect.x + style.item_padding;
            if icons {
                if let Some(icon) = item.icon {
                    let side = style.icon_size;
                    let at = Rect {
                        x: left,
                        y: rect.y + ((rect.height - side) / 2.0).round(),
                        width: side,
                        height: side,
                    };
                    scene = scene.image(icon, at);
                }
                left += style.icon_size + ICON_GAP;
            }
            let label = Rect {
                x: left,
                y: rect.y,
                width: (rect.x + rect.width - style.item_padding - left).max(0.0),
                height: rect.height,
            };
            scene = scene.text(
                item.label.clone(),
                label,
                style.frame.font.clone(),
                style.frame.foreground,
            );
        }
        scene
    }

    pub fn input(&mut self, input: LayerInput, area: Rect) -> MenuResponse {
        let mut response = MenuResponse::default();
        let under = self
            .layout(area)
            .0
            .iter()
            .position(|rect| rect.contains(input.x, input.y));
        let hover = match input.kind {
            InputKind::Move => under,
            InputKind::Leave => None,
            InputKind::Key(NavKey::Up) => Some(match self.hovered {
                Some(0) | None => self.items.len().saturating_sub(1),
                Some(i) => i - 1,
            }),
            InputKind::Key(NavKey::Down) => Some(match self.hovered {
                Some(i) if i + 1 < self.items.len() => i + 1,
                _ => 0,
            }),
            _ => self.hovered,
        };
        response.redraw = hover != self.hovered;
        self.hovered = hover.filter(|&i| i < self.items.len());
        let chosen = match input.kind {
            // A right click chooses too, as in Windows menus.
            InputKind::Release(MouseButton::Left | MouseButton::Right) => under,
            InputKind::Key(NavKey::Enter | NavKey::Space) => self.hovered,
            InputKind::Key(NavKey::Escape) | InputKind::Deactivated => {
                response.close = true;
                None
            }
            _ => None,
        };
        if let Some(i) = chosen {
            response.action = Some(self.items[i].action.clone());
            response.close = true;
        }
        response
    }
}

/// An open tooltip.
pub struct TooltipView {
    text: String,
    style: TooltipStyle,
    size: Size,
}

impl TooltipView {
    pub fn new(text: String, style: TooltipStyle, measure: Measure) -> Self {
        let width = (measure(&text, &style.frame.font) + 2.0 * style.padding)
            .min(style.max_width)
            .ceil();
        let size = Size {
            width,
            height: style.height,
        };
        Self { text, style, size }
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn frame(&self) -> &Frame {
        &self.style.frame
    }

    pub fn render(&self, area: Rect) -> Scene {
        let frame = &self.style.frame;
        let text = Rect {
            x: area.x + self.style.padding,
            width: (area.width - 2.0 * self.style.padding).max(0.0),
            ..area
        };
        draw_frame(Scene::new(), area, frame).text(
            self.text.clone(),
            text,
            frame.font.clone(),
            frame.foreground,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::WindowId;

    const SCREEN: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 800.0,
    };

    fn style() -> MenuStyle {
        MenuStyle::resolve(&MenuConfig::default(), &BarConfig::default())
    }

    /// Each character is 7 DIPs wide.
    fn measure(text: &str, _: &TextStyle) -> f32 {
        text.chars().count() as f32 * 7.0
    }

    fn item(label: &str, window: isize) -> MenuItem {
        MenuItem {
            label: label.into(),
            icon: None,
            action: Action::Focus(WindowId(window)),
        }
    }

    fn menu() -> MenuView {
        let sections = vec![
            vec![item("one", 1), item("two", 2)],
            vec![],
            vec![item("three", 3)],
        ];
        MenuView::new(Menu { sections }, style(), &measure)
    }

    #[test]
    fn opens_above_a_bottom_bar_and_stays_on_screen() {
        let size = Size {
            width: 200.0,
            height: 100.0,
        };
        let button = Rect {
            x: 950.0,
            y: 760.0,
            width: 40.0,
            height: 40.0,
        };
        let (rect, direction) = place(button, size, SCREEN, 8.0);
        assert_eq!(direction, Direction::Up);
        assert_eq!(
            (rect.x, rect.y),
            (1000.0 - 8.0 - 200.0, 760.0 - 8.0 - 100.0)
        );
        let top = Rect { y: 0.0, ..button };
        let (rect, direction) = place(top, size, SCREEN, 8.0);
        assert_eq!(direction, Direction::Down);
        assert_eq!(rect.y, 48.0);
    }

    #[test]
    fn sizes_itself_to_its_items() {
        let menu = menu();
        let style = style();
        // Two groups: one line between them; the empty group is left out.
        assert_eq!(
            menu.size().height,
            2.0 * style.padding + 3.0 * style.item_height + SEPARATOR
        );
        assert_eq!(menu.size().width, style.min_width + 2.0 * style.padding);
        let long = MenuView::new(
            Menu {
                sections: vec![vec![item(&"x".repeat(100), 1)]],
            },
            style.clone(),
            &measure,
        );
        assert_eq!(long.size().width, style.max_width + 2.0 * style.padding);
    }

    #[test]
    fn clicks_and_keys_choose_an_item() {
        let mut menu = menu();
        let area = Rect {
            x: 0.0,
            y: 0.0,
            width: menu.size().width,
            height: menu.size().height,
        };
        let (items, _) = menu.layout(area);
        let center = |r: Rect| (r.x + r.width / 2.0, r.y + r.height / 2.0);
        let (x, y) = center(items[2]);
        assert!(
            menu.input(LayerInput::at(InputKind::Move, x, y), area)
                .redraw
        );
        let release = InputKind::Release(MouseButton::Left);
        let chosen = menu.input(LayerInput::at(release, x, y), area);
        assert_eq!(chosen.action, Some(Action::Focus(WindowId(3))));
        assert!(chosen.close);

        let mut menu = self::menu();
        let key = |k| LayerInput::at(InputKind::Key(k), 0.0, 0.0);
        menu.input(key(NavKey::Up), area);
        menu.input(key(NavKey::Down), area);
        let chosen = menu.input(key(NavKey::Enter), area);
        assert_eq!(chosen.action, Some(Action::Focus(WindowId(1))));
        let closed = self::menu().input(LayerInput::at(InputKind::Deactivated, 0.0, 0.0), area);
        assert_eq!((closed.close, closed.action), (true, None));
    }
}
