//! `[[widgets]]`: a card showing one system reading, with an optional icon, gauge, and styles
//! that change with the reading and its state.

pub mod reading;

use std::time::Duration;

use anyhow::anyhow;

use super::slider::{Drag, Slider, SliderKind};
use super::{Action, Component, Entrance, Response, Widget, outset};
use crate::config::{
    Align, ClickAction, GaugeConfig, Piece, Sides, Style, WidgetConfig, parse_format,
};
use crate::model::{Control, MouseButton, State, Topic};
use crate::render::*;
use reading::{Options, Reading};

/// A level or a state, with its format already cut into pieces.
#[derive(Debug, Clone)]
struct Styled {
    style: Style,
    pieces: Option<Vec<Piece>>,
}

pub struct SystemWidget {
    options: Options,
    pieces: Vec<Piece>,
    icon: String,
    text_style: TextStyle,
    icon_style: TextStyle,
    /// Measured with the widest values of every format, so the layout stays put as the
    /// readings and states change.
    text_width: f32,
    icon_width: f32,
    row_height: f32,
    natural: Size,
    padding: f32,
    spacing: f32,
    align: Align,
    frame: Frame,
    foreground: Paint,
    icon_color: Option<Paint>,
    hover_background: Option<Paint>,
    gauge: Option<GaugeConfig>,
    /// Sorted by `from`.
    levels: Vec<Styled>,
    /// In the order of `WidgetKind::states`, `unavailable` last.
    states: Vec<(&'static str, Styled)>,
    on_click: Option<ClickAction>,
    on_right_click: Option<ClickAction>,
    on_middle_click: Option<ClickAction>,
    on_scroll_up: Option<ClickAction>,
    on_scroll_down: Option<ClickAction>,
    topics: &'static [Topic],
    /// What dragging the gauge changes, when it can be dragged.
    slider: Option<SliderKind>,
    drag: Option<Drag>,
    reading: Option<Reading>,
    hovered: bool,
}

/// The state shown when there is no reading.
const UNAVAILABLE: &str = "unavailable";

impl SystemWidget {
    /// `index` tells widgets apart in the logs.
    pub fn component(
        config: WidgetConfig,
        index: usize,
        measurer: &dyn TextMeasurer,
    ) -> anyhow::Result<Component> {
        let kind = config.kind;
        let name = format!("widget {} ({:?})", index + 1, kind).to_lowercase();
        let names: Vec<&str> = kind.fields().iter().map(|(n, _)| *n).collect();
        let cut = |format: &str, fields: &[&str], what: &str| {
            parse_format(format, fields).map_err(|e| anyhow!("{name}: {what}format: {e}"))
        };
        let pieces = cut(config.format(), &names, "")?;
        let options = Options::new(&config);

        let labels = kind.labels();
        if let Some(word) = config.labels.keys().find(|w| !labels.contains(&w.as_str())) {
            return Err(anyhow!(
                "{name}: labels: `{word}` is not a word this widget shows, expected one of: {}",
                if labels.is_empty() {
                    "none".to_string()
                } else {
                    labels.join(", ")
                }
            ));
        }

        let mut levels = Vec::new();
        for level in config.levels {
            let pieces = match &level.format {
                Some(format) => Some(cut(format, &names, "level: ")?),
                None => None,
            };
            levels.push(Styled {
                style: level,
                pieces,
            });
        }
        levels.sort_by(|a, b| {
            a.style
                .from
                .unwrap_or(0.0)
                .total_cmp(&b.style.from.unwrap_or(0.0))
        });

        let mut configured = config.states;
        let mut states = Vec::new();
        for state in kind.states().iter().chain([&UNAVAILABLE]) {
            let Some(style) = configured.remove(*state) else {
                continue;
            };
            // Without a reading, there is no value to put in the text.
            let fields: &[&str] = if *state == UNAVAILABLE { &[] } else { &names };
            let pieces = match &style.format {
                Some(format) => Some(cut(format, fields, &format!("state `{state}`: "))?),
                None => None,
            };
            states.push((*state, Styled { style, pieces }));
        }
        if let Some(state) = configured.keys().next() {
            let known: Vec<&str> = kind.states().iter().copied().chain([UNAVAILABLE]).collect();
            return Err(anyhow!(
                "{name}: unknown state `{state}`, expected one of: {}",
                known.join(", ")
            ));
        }

        let slider = match &config.gauge {
            Some(gauge) if gauge.drag => Some(SliderKind::of(kind).ok_or_else(|| {
                anyhow!("{name}: only the gauge of a `volume` or `media` widget can `drag`")
            })?),
            _ => None,
        };
        let mut topics = reading::topics(kind).to_vec();
        for action in [
            &config.on_click,
            &config.on_right_click,
            &config.on_middle_click,
            &config.on_scroll_up,
            &config.on_scroll_down,
        ] {
            // A control works only while its source runs.
            if let Some(ClickAction::Control(control)) = action
                && !topics.contains(&control.topic())
            {
                topics.push(control.topic());
            }
        }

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

        // Each placeholder's widest value, measured alone: a label renamed by the user can be
        // any length.
        let mut widest = Vec::new();
        for (field, sample) in kind.fields() {
            let mut best = (String::new(), -1.0);
            for candidate in options.candidates(*sample) {
                let width = measurer.measure(&candidate, &text_style)?.width;
                if width > best.1 {
                    best = (candidate, width);
                }
            }
            widest.push((*field, best.0));
        }
        let formats = std::iter::once(&pieces)
            .chain(levels.iter().filter_map(|l| l.pieces.as_ref()))
            .chain(states.iter().filter_map(|(_, s)| s.pieces.as_ref()));
        let mut text = Size::default();
        for pieces in formats {
            let size = measurer.measure(&fill(pieces, &widest), &text_style)?;
            text.width = text.width.max(size.width);
            text.height = text.height.max(size.height);
        }

        // Every icon a level or state may switch to gets the same box: the widest of them.
        let mut icon = Size::default();
        let icons = std::iter::once(&config.icon)
            .chain(levels.iter().flat_map(|l| &l.style.icon))
            .chain(states.iter().flat_map(|(_, s)| &s.style.icon));
        for glyph in icons {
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

        let frame = Frame {
            background: Some(config.background),
            border: config.border,
            border_width: config.border_width,
            corners: config.radius,
            shadow: config.shadow,
        };
        let widget = Self {
            options,
            pieces,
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
            frame,
            foreground: config.foreground,
            icon_color: config.icon_color,
            hover_background: config.hover_background,
            gauge: config.gauge,
            levels,
            states,
            on_click: config.on_click,
            on_right_click: config.on_right_click,
            on_middle_click: config.on_middle_click,
            on_scroll_up: config.on_scroll_up,
            on_scroll_down: config.on_scroll_down,
            // Built once per widget, like the cards'.
            topics: Box::leak(topics.into()),
            slider,
            drag: None,
            reading: None,
            hovered: false,
        };
        Ok(Component {
            name,
            position: config.position,
            margin: Sides::all(config.margin),
            offset: config.offset,
            outset: outset(&frame),
            width: config.width,
            height: config.height,
            entrance: Some(Entrance {
                duration: Duration::from_millis(config.animation.duration),
                easing: config.animation.easing,
            }),
            retreat: None,
            widget: Box::new(widget),
        })
    }

    /// The highest level the reading reached.
    fn level(&self) -> Option<&Styled> {
        let percent = self.reading.as_ref()?.percent;
        self.levels
            .iter()
            .rev()
            .find(|l| percent >= l.style.from.unwrap_or(0.0))
    }

    /// The first configured state that holds, in the kind's order.
    fn state(&self) -> Option<&Styled> {
        let holds: &[&str] = match &self.reading {
            Some(reading) => &reading.states,
            None => &[UNAVAILABLE],
        };
        self.states
            .iter()
            .find(|(name, _)| holds.contains(name))
            .map(|(_, styled)| styled)
    }

    fn interactive(&self) -> bool {
        self.slider.is_some()
            || [
                &self.on_click,
                &self.on_right_click,
                &self.on_middle_click,
                &self.on_scroll_up,
                &self.on_scroll_down,
            ]
            .iter()
            .any(|action| action.is_some())
    }

    /// The card without its padding, and the top of the row in it.
    fn content(&self, area: Rect) -> (Rect, f32) {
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
        (content, top)
    }

    /// Where the gauge is, full.
    fn track(&self, gauge: &GaugeConfig, area: Rect) -> Rect {
        let (content, top) = self.content(area);
        Rect {
            x: content.x,
            y: top + self.row_height + gauge.gap,
            width: content.width,
            height: gauge.height,
        }
    }

    /// The gauge, if it can be dragged and there is something to change.
    fn slider(&self, area: Rect) -> Option<Slider> {
        self.reading.as_ref()?;
        Some(Slider {
            kind: self.slider?,
            track: self.track(self.gauge.as_ref()?, area),
            vertical: false,
            max: 100.0,
        })
    }

    /// Moves the gauge. The outer `None` when the input is not about it.
    fn drag(&mut self, input: LayerInput, area: Rect) -> Option<Option<Control>> {
        if input.kind == InputKind::Press(MouseButton::Left)
            && let Some(slider) = self.slider(area).filter(|s| s.near(input.x, input.y))
        {
            let (drag, control) = Drag::start(slider, input.x, input.y);
            self.drag = Some(drag);
            return Some(control);
        }
        let drag = self.drag.as_mut()?;
        match input.kind {
            InputKind::Move => Some(drag.follow(input.x, input.y)),
            InputKind::Release(MouseButton::Left) => self.drag.take().map(Drag::end),
            // The pointer was taken away: nothing was dropped.
            InputKind::Leave => {
                self.drag = None;
                Some(None)
            }
            _ => None,
        }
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
        self.topics
    }

    fn natural_size(&self) -> Size {
        self.natural
    }

    fn update(&mut self, state: &State) -> bool {
        let reading = reading::read(state, &self.options);
        if reading == self.reading {
            return false;
        }
        self.reading = reading;
        true
    }

    fn render(&self, area: Rect) -> Scene {
        // A state wins over a level, which wins over the widget's own value.
        let layers: Vec<&Styled> = self.state().into_iter().chain(self.level()).collect();
        let pick = |of: fn(&Style) -> Option<Paint>| layers.iter().find_map(|l| of(&l.style));
        let mut background = pick(|s| s.background).or(self.frame.background);
        if self.hovered
            && let Some(hover) = self.hover_background
        {
            background = Some(hover);
        }
        let foreground = pick(|s| s.foreground).unwrap_or(self.foreground);
        let icon_color = pick(|s| s.icon_color)
            .or(self.icon_color)
            .unwrap_or(foreground);
        let icon = layers
            .iter()
            .find_map(|l| l.style.icon.as_deref())
            .unwrap_or(&self.icon);
        let pieces = layers
            .iter()
            .find_map(|l| l.pieces.as_ref())
            .unwrap_or(&self.pieces);

        let frame = Frame {
            background,
            border: pick(|s| s.border).or(self.frame.border),
            border_width: layers
                .iter()
                .find_map(|l| l.style.border_width)
                .unwrap_or(self.frame.border_width),
            ..self.frame
        };
        let mut scene = Scene::new().framed(area, &frame);

        let (content, top) = self.content(area);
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
        let no_values: &[(&str, String)] = &[];
        let text = match &self.reading {
            Some(reading) => fill(pieces, &reading.fields),
            // Before the first reading, or nothing to read: the `unavailable` format if any,
            // else nothing, keeping the layout.
            None if self.state().is_some() => fill(pieces, no_values),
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
            let track = self.track(gauge, area);
            scene = scene.rounded_rect(track, gauge.radius, gauge.track);
            let percent = self.reading.as_ref().map_or(0.0, |r| r.percent);
            let share = match self.drag {
                Some(drag) => drag.share,
                None => percent.clamp(0.0, 100.0) / 100.0,
            };
            let width = track.width * share;
            if width > 0.0 {
                let fill = pick(|s| s.fill).unwrap_or(gauge.fill);
                let bar = Rect { width, ..track };
                scene = scene.rounded_rect(bar, gauge.radius, fill);
            }
        }
        scene
    }

    fn interactive(&self) -> bool {
        SystemWidget::interactive(self)
    }

    fn pointer(&mut self, input: LayerInput, area: Rect) -> Response {
        // The layer also covers the shadow, which is not the card.
        let inside = self.frame.shadow.is_none() || area.contains(input.x, input.y);
        let hovered = match input.kind {
            InputKind::Move => inside,
            InputKind::Leave => false,
            _ => self.hovered,
        };
        let redraw = hovered != self.hovered && self.hover_background.is_some();
        self.hovered = hovered;
        if let Some(control) = self.drag(input, area) {
            return Response {
                redraw: true,
                action: control.map(Action::Control),
                ..Default::default()
            };
        }
        let action = match input.kind {
            _ if !inside => None,
            InputKind::Release(MouseButton::Left) => self.on_click.clone(),
            InputKind::Release(MouseButton::Right) => self.on_right_click.clone(),
            InputKind::Release(MouseButton::Middle) => self.on_middle_click.clone(),
            InputKind::Scroll(Wheel::Up) => self.on_scroll_up.clone(),
            InputKind::Scroll(Wheel::Down) => self.on_scroll_down.clone(),
            _ => None,
        };
        Response {
            redraw,
            action: action.map(Action::from),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Length, WidgetKind};
    use crate::model::{Event, Memory, VolumeChange};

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

    fn texts(scene: &Scene) -> Vec<(&str, Paint)> {
        scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::Text { text, paint, .. } => Some((text.as_str(), *paint)),
                _ => None,
            })
            .collect()
    }

    fn rects(scene: &Scene) -> Vec<(Rect, Paint)> {
        scene
            .commands()
            .iter()
            .filter_map(|c| match c {
                DrawCommand::RoundedRect { rect, paint, .. } => Some((*rect, *paint)),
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
                fill: GREEN.into(),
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
        let level = |from: f32, color| Style {
            from: Some(from),
            icon: Some(format!("{from}")),
            foreground: Some(Color::into(color)),
            ..Default::default()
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
        assert_eq!(
            texts(&w.render()),
            [("50", GREEN.into()), ("CPU 60%", GREEN.into())]
        );
        w.update(&cpu(95));
        assert_eq!(texts(&w.render())[1].1, RED);
    }

    fn volume(level: u8, muted: bool) -> State {
        let mut state = State::default();
        state.apply(&Event::Volume(crate::model::Volume { level, muted }));
        state
    }

    #[test]
    fn a_state_wins_over_a_level_and_changes_the_format() {
        let mut w = widget(WidgetConfig {
            kind: WidgetKind::Volume,
            format: Some("{level}".into()),
            levels: vec![Style {
                from: Some(50.0),
                foreground: Some(GREEN.into()),
                ..Default::default()
            }],
            states: [(
                "muted".to_string(),
                Style {
                    format: Some("MUTE {level}".into()),
                    foreground: Some(RED.into()),
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        });
        w.update(&volume(80, false));
        assert_eq!(texts(&w.render())[0], ("80", GREEN.into()));
        w.update(&volume(80, true));
        assert_eq!(texts(&w.render())[0], ("MUTE 80", RED.into()));
        // The card is as wide as its widest format: "MUTE 000".
        assert_eq!(w.size().width, 8.0 * 8.0 + 20.0);
    }

    #[test]
    fn unavailable_shows_its_own_text() {
        let mut w = widget(WidgetConfig {
            kind: WidgetKind::Battery,
            states: [(
                "unavailable".to_string(),
                Style {
                    format: Some("no battery".into()),
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        });
        w.update(&State::default());
        assert_eq!(texts(&w.render())[0].0, "no battery");
    }

    #[test]
    fn a_renamed_label_widens_the_card() {
        let w = widget(WidgetConfig {
            kind: WidgetKind::LockKeys,
            format: Some("{caps}".into()),
            labels: [("on".to_string(), "ACTIVATED".to_string())].into(),
            ..Default::default()
        });
        assert_eq!(w.size().width, 8.0 * 9.0 + 20.0);
    }

    #[test]
    fn config_mistakes_name_what_is_expected() {
        let error = |config: WidgetConfig| {
            SystemWidget::component(config, 0, &FixedWidth)
                .err()
                .unwrap()
                .to_string()
        };
        let unknown_state = error(WidgetConfig {
            kind: WidgetKind::Volume,
            states: [("loud".to_string(), Style::default())].into(),
            ..Default::default()
        });
        assert!(unknown_state.contains("muted"), "{unknown_state}");
        let unknown_label = error(WidgetConfig {
            kind: WidgetKind::Cpu,
            labels: [("on".to_string(), "x".to_string())].into(),
            ..Default::default()
        });
        assert!(unknown_label.contains("none"), "{unknown_label}");
        // No reading, so no value to show.
        let unavailable_field = error(WidgetConfig {
            states: [(
                "unavailable".to_string(),
                Style {
                    format: Some("{usage}".into()),
                    ..Default::default()
                },
            )]
            .into(),
            ..Default::default()
        });
        assert!(
            unavailable_field.contains("unavailable"),
            "{unavailable_field}"
        );
    }

    #[test]
    fn clicks_launch_what_is_configured() {
        let mut w = widget(WidgetConfig {
            on_click: Some(ClickAction::Launch("taskmgr".into())),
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

    fn control(text: &str) -> Option<ClickAction> {
        let text = format!("[[widgets]]\non_click = \"{text}\"");
        crate::config::load::parse(&text).config.widgets[0]
            .on_click
            .clone()
    }

    #[test]
    fn the_wheel_controls_what_is_configured() {
        let mut w = widget(WidgetConfig {
            on_scroll_up: control("volume:+5"),
            ..Default::default()
        });
        assert!(w.interactive());
        // The cpu widget does not need the sound source, its control does.
        assert!(w.subscriptions().contains(&Topic::Audio));
        let mut scroll = |wheel| {
            let input = LayerInput::at(InputKind::Scroll(wheel), 1.0, 1.0);
            w.pointer(input).action
        };
        let louder = Control::Volume(VolumeChange::By(5));
        assert_eq!(scroll(Wheel::Up), Some(Action::Control(louder)));
        assert_eq!(scroll(Wheel::Down), None);
    }

    fn slider() -> Component {
        let mut w = widget(WidgetConfig {
            kind: WidgetKind::Volume,
            position: crate::config::Position::BottomLeft,
            width: Length::Fixed(120.0),
            on_click: Some(ClickAction::Launch("sndvol".into())),
            gauge: Some(GaugeConfig {
                drag: true,
                ..Default::default()
            }),
            ..Default::default()
        });
        w.update(&volume(80, false));
        w
    }

    #[test]
    fn dragging_the_gauge_sets_the_volume() {
        let mut w = slider();
        let (track, _) = rects(&w.render())[1];
        assert_eq!((track.x, track.width), (10.0, 100.0));
        let y = track.y + 1.0;
        let set = |level| Some(Action::Control(Control::Volume(VolumeChange::Set(level))));
        let press = InputKind::Press(MouseButton::Left);
        assert_eq!(w.pointer(LayerInput::at(press, 30.0, y)).action, set(20));
        // Shown before the reading follows.
        assert_eq!(rects(&w.render())[2].0.width, 20.0);
        // Off the card too: the button is still held.
        let moved = LayerInput::at(InputKind::Move, 60.0, -50.0);
        assert_eq!(w.pointer(moved).action, set(50));
        // The end of a drag is not a click.
        let release = InputKind::Release(MouseButton::Left);
        assert_eq!(w.pointer(LayerInput::at(release, 60.0, y)).action, None);
        assert_eq!(
            w.pointer(LayerInput::at(InputKind::Move, 70.0, y)).action,
            None
        );
        assert_eq!(rects(&w.render())[2].0.width, 80.0);
    }

    #[test]
    fn a_click_off_the_gauge_still_opens() {
        let mut w = slider();
        let mut at = |kind| w.pointer(LayerInput::at(kind, 60.0, 11.0)).action;
        assert_eq!(at(InputKind::Press(MouseButton::Left)), None);
        let opened = Some(Action::Launch("sndvol".into()));
        assert_eq!(at(InputKind::Release(MouseButton::Left)), opened);
    }

    #[test]
    fn only_the_volume_and_the_track_can_be_dragged() {
        let config = WidgetConfig {
            gauge: Some(GaugeConfig {
                drag: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let error = SystemWidget::component(config, 0, &FixedWidth).err();
        assert!(error.unwrap().to_string().contains("drag"));
    }

    #[test]
    fn hover_changes_the_background() {
        let mut w = widget(WidgetConfig {
            on_click: Some(ClickAction::Launch("taskmgr".into())),
            hover_background: Some(RED.into()),
            ..Default::default()
        });
        let moved = LayerInput::default();
        assert!(w.pointer(moved).redraw);
        assert_eq!(rects(&w.render())[0].1, RED);
    }
}
