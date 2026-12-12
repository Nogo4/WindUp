//! `[[widgets]]`: a card showing one system reading, with an optional icon, gauge, and styles
//! that change with the reading.

use std::time::Duration;

use anyhow::anyhow;

use super::{Action, Component, Entrance, Response, Widget};
use crate::config::{Align, GaugeConfig, Level, Piece, WidgetConfig, WidgetKind, parse_format};
use crate::model::{MouseButton, State, Topic};
use crate::render::*;

/// One reading of what a widget shows.
#[derive(Debug, Clone, PartialEq)]
struct Reading {
    /// What the gauge and the levels follow, from 0 to 100.
    percent: f32,
    /// The value of each placeholder, already formatted.
    fields: Vec<(&'static str, String)>,
}

pub struct SystemWidget {
    kind: WidgetKind,
    pieces: Vec<Piece>,
    decimals: usize,
    icon: String,
    text_style: TextStyle,
    icon_style: TextStyle,
    /// Measured with the widest values, so the layout stays put as the readings change.
    text_width: f32,
    icon_width: f32,
    row_height: f32,
    natural: Size,
    padding: f32,
    spacing: f32,
    align: Align,
    radius: f32,
    background: Color,
    foreground: Color,
    icon_color: Option<Color>,
    border: Option<Color>,
    border_width: f32,
    hover_background: Option<Color>,
    gauge: Option<GaugeConfig>,
    /// Sorted by `from`.
    levels: Vec<Level>,
    on_click: Option<String>,
    on_right_click: Option<String>,
    on_middle_click: Option<String>,
    reading: Option<Reading>,
    hovered: bool,
}

impl SystemWidget {
    /// `index` tells widgets apart in the logs.
    pub fn component(
        config: WidgetConfig,
        index: usize,
        measurer: &dyn TextMeasurer,
    ) -> anyhow::Result<Component> {
        let name = format!("widget {} ({:?})", index + 1, config.kind).to_lowercase();
        let names: Vec<&str> = config.kind.fields().iter().map(|(n, _)| *n).collect();
        let pieces =
            parse_format(config.format(), &names).map_err(|e| anyhow!("{name}: format: {e}"))?;
        let align = match config.align {
            Align::Left => TextAlign::Leading,
            Align::Center => TextAlign::Center,
            Align::Right => TextAlign::Trailing,
        };
        let text_style = TextStyle {
            family: config.font.family.clone(),
            size: config.font.size,
            weight: config.font.weight,
            align,
        };
        let icon_style = TextStyle {
            family: config.icon_font.family.clone(),
            size: config.icon_font.size,
            weight: config.icon_font.weight,
            align: TextAlign::Center,
        };

        let widest = fill(&pieces, config.kind.fields());
        let text = measurer.measure(&widest, &text_style)?;
        // Every icon a level may switch to gets the same box: the widest of them.
        let mut icon = Size::default();
        for glyph in std::iter::once(&config.icon).chain(config.levels.iter().flat_map(|l| &l.icon))
        {
            if !glyph.is_empty() {
                let size = measurer.measure(glyph, &icon_style)?;
                icon.width = icon.width.max(size.width);
                icon.height = icon.height.max(size.height);
            }
        }
        let row_height = text.height.max(icon.height);
        let gauge_height = config.gauge.as_ref().map_or(0.0, |g| g.gap + g.height);
        let spacing = if icon.width > 0.0 {
            config.spacing
        } else {
            0.0
        };
        let natural = Size {
            width: (icon.width + spacing + text.width + 2.0 * config.padding).ceil(),
            height: (row_height + gauge_height + 2.0 * config.padding).ceil(),
        };

        let mut levels = config.levels;
        levels.sort_by(|a, b| a.from.total_cmp(&b.from));
        let widget = Self {
            kind: config.kind,
            pieces,
            decimals: config.decimals.into(),
            icon: config.icon,
            text_style,
            icon_style,
            text_width: text.width,
            icon_width: icon.width,
            row_height,
            natural,
            padding: config.padding,
            spacing,
            align: config.align,
            radius: config.radius,
            background: config.background,
            foreground: config.foreground,
            icon_color: config.icon_color,
            border: config.border,
            border_width: config.border_width,
            hover_background: config.hover_background,
            gauge: config.gauge,
            levels,
            on_click: config.on_click,
            on_right_click: config.on_right_click,
            on_middle_click: config.on_middle_click,
            reading: None,
            hovered: false,
        };
        Ok(Component {
            name,
            position: config.position,
            margin: config.margin,
            offset: config.offset,
            width: config.width,
            height: config.height,
            entrance: Some(Entrance {
                duration: Duration::from_millis(config.animation.duration),
                easing: config.animation.easing,
            }),
            widget: Box::new(widget),
        })
    }

    fn read(&self, state: &State) -> Option<Reading> {
        match self.kind {
            WidgetKind::Cpu => {
                let usage = state.cpu?;
                Some(Reading {
                    percent: usage.into(),
                    fields: vec![("usage", usage.to_string())],
                })
            }
            WidgetKind::Memory => {
                let memory = state.memory?;
                let total = memory.total_mib.max(1);
                let percent = memory.used_mib as f32 * 100.0 / total as f32;
                let gib = |mib: u64| format!("{:.*}", self.decimals, mib as f64 / 1024.0);
                Some(Reading {
                    percent,
                    fields: vec![
                        ("percent", format!("{percent:.0}")),
                        ("used", gib(memory.used_mib)),
                        ("total", gib(memory.total_mib)),
                        (
                            "free",
                            gib(memory.total_mib.saturating_sub(memory.used_mib)),
                        ),
                    ],
                })
            }
        }
    }

    /// The highest level the reading reached.
    fn level(&self) -> Option<&Level> {
        let percent = self.reading.as_ref()?.percent;
        self.levels.iter().rev().find(|l| percent >= l.from)
    }

    fn interactive(&self) -> bool {
        self.on_click.is_some() || self.on_right_click.is_some() || self.on_middle_click.is_some()
    }
}

/// The text of `pieces` with each placeholder's value.
fn fill(pieces: &[Piece], values: &[(&str, impl AsRef<str>)]) -> String {
    pieces
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) => text.as_str(),
            Piece::Field(name) => values
                .iter()
                .find(|(n, _)| n == name)
                .map_or("", |(_, v)| v.as_ref()),
        })
        .collect()
}

impl Widget for SystemWidget {
    fn subscriptions(&self) -> &'static [Topic] {
        &[Topic::Resources]
    }

    fn natural_size(&self) -> Size {
        self.natural
    }

    fn update(&mut self, state: &State) -> bool {
        let reading = self.read(state);
        if reading == self.reading {
            return false;
        }
        self.reading = reading;
        true
    }

    fn render(&self, area: Rect) -> Scene {
        let level = self.level();
        let pick = |own: Option<Color>, of: fn(&Level) -> Option<Color>| level.and_then(of).or(own);
        let mut background = level.and_then(|l| l.background).unwrap_or(self.background);
        if self.hovered
            && let Some(hover) = self.hover_background
        {
            background = hover;
        }
        let foreground = level.and_then(|l| l.foreground).unwrap_or(self.foreground);
        let icon_color = pick(self.icon_color, |l| l.icon_color).unwrap_or(foreground);
        let icon = level.and_then(|l| l.icon.as_deref()).unwrap_or(&self.icon);

        let mut scene = Scene::new().rounded_rect(area, self.radius, background);
        if let Some(border) = pick(self.border, |l| l.border) {
            let width = level
                .and_then(|l| l.border_width)
                .unwrap_or(self.border_width);
            if width > 0.0 {
                scene = scene.rounded_rect_outline(area, self.radius, border, width);
            }
        }

        let content = Rect {
            x: area.x + self.padding,
            y: area.y + self.padding,
            width: (area.width - 2.0 * self.padding).max(0.0),
            height: (area.height - 2.0 * self.padding).max(0.0),
        };
        let gauge_height = self.gauge.as_ref().map_or(0.0, |g| g.gap + g.height);
        // A taller card than needed keeps the row and the gauge together, in the middle.
        let block = self.row_height + gauge_height;
        let top = content.y + ((content.height - block) / 2.0).max(0.0);
        let group = self.icon_width + self.spacing + self.text_width;
        let free = (content.width - group).max(0.0);
        let start = content.x
            + match self.align {
                Align::Left => 0.0,
                Align::Center => (free / 2.0).round(),
                Align::Right => free,
            };
        if self.icon_width > 0.0 && !icon.is_empty() {
            let rect = Rect {
                x: start,
                y: top,
                width: self.icon_width,
                height: self.row_height,
            };
            scene = scene.text(icon.to_string(), rect, self.icon_style.clone(), icon_color);
        }
        let text_x = start + self.icon_width + self.spacing;
        let text = match &self.reading {
            Some(reading) => fill(&self.pieces, &reading.fields),
            // Before the first reading: keep the layout, show nothing.
            None => String::new(),
        };
        let text_rect = Rect {
            x: text_x,
            y: top,
            // The widest text's box: a shorter value sits in it as `align` says.
            width: self
                .text_width
                .min(content.x + content.width - text_x)
                .max(0.0),
            height: self.row_height,
        };
        scene = scene.text(text, text_rect, self.text_style.clone(), foreground);

        if let Some(gauge) = &self.gauge {
            let track = Rect {
                x: content.x,
                y: top + self.row_height + gauge.gap,
                width: content.width,
                height: gauge.height,
            };
            scene = scene.rounded_rect(track, gauge.radius, gauge.track);
            let percent = self.reading.as_ref().map_or(0.0, |r| r.percent);
            let width = track.width * percent.clamp(0.0, 100.0) / 100.0;
            if width > 0.0 {
                let fill = level.and_then(|l| l.fill).unwrap_or(gauge.fill);
                let bar = Rect { width, ..track };
                scene = scene.rounded_rect(bar, gauge.radius.min(width / 2.0), fill);
            }
        }
        scene
    }

    fn interactive(&self) -> bool {
        SystemWidget::interactive(self)
    }

    fn pointer(&mut self, input: LayerInput, _area: Rect) -> Response {
        let hovered = match input.kind {
            InputKind::Move => true,
            InputKind::Leave => false,
            _ => self.hovered,
        };
        let redraw = hovered != self.hovered && self.hover_background.is_some();
        self.hovered = hovered;
        let launch = match input.kind {
            InputKind::Release(MouseButton::Left) => self.on_click.clone(),
            InputKind::Release(MouseButton::Right) => self.on_right_click.clone(),
            InputKind::Release(MouseButton::Middle) => self.on_middle_click.clone(),
            _ => None,
        };
        Response {
            redraw,
            action: launch.map(Action::Launch),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Length;
    use crate::model::{Event, Memory};

    /// Every character is 8 DIPs wide.
    struct FixedWidth;

    impl TextMeasurer for FixedWidth {
        fn measure(&self, text: &str, style: &TextStyle) -> anyhow::Result<Size> {
            Ok(Size {
                width: 8.0 * text.chars().count() as f32,
                height: style.size,
            })
        }
    }

    fn widget(config: WidgetConfig) -> Component {
        SystemWidget::component(config, 0, &FixedWidth).unwrap()
    }

    fn memory(used_mib: u64, total_mib: u64) -> State {
        let mut state = State::default();
        state.apply(&Event::Memory(Memory {
            used_mib,
            total_mib,
        }));
        state
    }

    fn cpu(usage: u8) -> State {
        let mut state = State::default();
        state.apply(&Event::Cpu(usage));
        state
    }

    fn texts(scene: &Scene) -> Vec<(&str, Color)> {
        scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::Text { text, color, .. } => Some((text.as_str(), *color)),
                _ => None,
            })
            .collect()
    }

    fn rects(scene: &Scene) -> Vec<(Rect, Color)> {
        scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::RoundedRect { rect, color, .. } => Some((*rect, *color)),
                _ => None,
            })
            .collect()
    }

    const RED: Color = Color::rgba(0xff, 0, 0, 1.0);
    const GREEN: Color = Color::rgba(0, 0xff, 0, 1.0);

    #[test]
    fn shows_the_cpu_usage_with_the_format() {
        let mut w = widget(WidgetConfig {
            format: Some("{usage} %".into()),
            ..Default::default()
        });
        assert!(w.update(&cpu(42)));
        assert_eq!(texts(&w.render())[0].0, "42 %");
        assert!(!w.update(&cpu(42)));
    }

    #[test]
    fn shows_memory_in_gib() {
        let mut w = widget(WidgetConfig {
            kind: WidgetKind::Memory,
            format: Some("{used}/{total} {free} {percent}%".into()),
            decimals: 1,
            ..Default::default()
        });
        w.update(&memory(8 * 1024, 32 * 1024));
        assert_eq!(texts(&w.render())[0].0, "8.0/32.0 24.0 25%");
    }

    #[test]
    fn nothing_shown_before_the_first_reading() {
        let w = widget(WidgetConfig::default());
        assert_eq!(texts(&w.render())[0].0, "");
    }

    #[test]
    fn an_unknown_placeholder_is_an_error() {
        let config = WidgetConfig {
            format: Some("{percent}".into()),
            ..Default::default()
        };
        assert!(SystemWidget::component(config, 0, &FixedWidth).is_err());
    }

    #[test]
    fn auto_size_fits_the_widest_value_icon_and_padding() {
        let w = widget(WidgetConfig {
            format: Some("{usage}%".into()),
            icon: "I".into(),
            spacing: 4.0,
            padding: 10.0,
            ..Default::default()
        });
        // "100%" = 4 chars, icon = 1 char.
        assert_eq!(w.size().width, 8.0 + 4.0 + 32.0 + 20.0);
        let fixed = widget(WidgetConfig {
            width: Length::Fixed(200.0),
            ..Default::default()
        });
        assert_eq!(fixed.size().width, 200.0);
    }

    #[test]
    fn the_gauge_fills_with_the_percentage() {
        let mut w = widget(WidgetConfig {
            gauge: Some(GaugeConfig {
                fill: GREEN,
                ..Default::default()
            }),
            ..Default::default()
        });
        w.update(&cpu(25));
        let rects = rects(&w.render());
        let (track, _) = rects[1];
        let (fill, color) = rects[2];
        assert_eq!(color, GREEN);
        assert_eq!(fill.width, track.width / 4.0);
        assert_eq!(fill.x, track.x);
    }

    #[test]
    fn the_highest_level_reached_applies() {
        let level = |from, color| Level {
            from,
            icon: Some(format!("{from}")),
            background: None,
            foreground: Some(color),
            icon_color: None,
            border: None,
            fill: None,
            border_width: None,
        };
        let mut w = widget(WidgetConfig {
            icon: "i".into(),
            // Given out of order on purpose.
            levels: vec![level(90.0, RED), level(50.0, GREEN)],
            ..Default::default()
        });
        w.update(&cpu(10));
        assert_eq!(texts(&w.render())[0].0, "i");
        w.update(&cpu(60));
        assert_eq!(texts(&w.render()), [("50", GREEN), ("CPU 60%", GREEN)]);
        w.update(&cpu(95));
        assert_eq!(texts(&w.render())[1].1, RED);
    }

    #[test]
    fn clicks_launch_what_is_configured() {
        let mut w = widget(WidgetConfig {
            on_click: Some("taskmgr".into()),
            ..Default::default()
        });
        assert!(w.interactive());
        let click = LayerInput {
            kind: InputKind::Release(MouseButton::Left),
            ..Default::default()
        };
        assert_eq!(
            w.pointer(click).action,
            Some(Action::Launch("taskmgr".into()))
        );
        let right = LayerInput {
            kind: InputKind::Release(MouseButton::Right),
            ..Default::default()
        };
        assert_eq!(w.pointer(right).action, None);
        assert!(!widget(WidgetConfig::default()).interactive());
    }

    #[test]
    fn hover_changes_the_background() {
        let mut w = widget(WidgetConfig {
            on_click: Some("taskmgr".into()),
            hover_background: Some(RED),
            ..Default::default()
        });
        let moved = LayerInput::default();
        assert!(w.pointer(moved).redraw);
        assert_eq!(rects(&w.render())[0].1, RED);
    }
}
