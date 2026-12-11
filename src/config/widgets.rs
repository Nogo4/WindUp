//! `[[widgets]]`: small floating cards showing one system reading each (CPU, memory...).

use serde::Deserialize;

use super::clock::{AnimationConfig, FontConfig};
use super::validate::{
    hex_color, length, non_negative, optional_hex_color, optional_non_negative, positive,
};
use super::{Length, Position};
use crate::render::Color;

/// What a widget shows. Each kind has its own placeholders for `format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetKind {
    Cpu,
    Memory,
}

impl WidgetKind {
    /// The placeholders `format` may use, with a text as wide as their widest value: an `auto`
    /// width is measured with these, so the card does not change width with every reading.
    pub fn fields(self) -> &'static [(&'static str, &'static str)] {
        match self {
            WidgetKind::Cpu => &[("usage", "100")],
            WidgetKind::Memory => &[
                ("percent", "100"),
                ("used", "000"),
                ("total", "000"),
                ("free", "000"),
            ],
        }
    }

    pub fn default_format(self) -> &'static str {
        match self {
            WidgetKind::Cpu => "CPU {usage}%",
            WidgetKind::Memory => "RAM {percent}%",
        }
    }
}

/// Where the icon and the text sit when the card is wider than they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

/// One `[[widgets]]` entry.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WidgetConfig {
    pub kind: WidgetKind,
    /// The text, with `{placeholder}`s replaced by the reading; `{{` and `}}` for braces.
    /// Missing: the kind's default.
    pub format: Option<String>,
    /// Drawn before the text with `icon_font`, e.g. a Segoe Fluent Icons glyph (`""`).
    pub icon: String,
    /// Digits after the decimal point for the values in GiB.
    pub decimals: u8,
    pub position: Position,
    /// Moves the card from where `position` puts it, in DIPs: x to the right, y down. Lets
    /// several widgets share a corner.
    pub offset: [f32; 2],
    #[serde(deserialize_with = "non_negative")]
    pub margin: f32,
    #[serde(deserialize_with = "length")]
    pub width: Length,
    #[serde(deserialize_with = "length")]
    pub height: Length,
    #[serde(deserialize_with = "non_negative")]
    pub padding: f32,
    /// Between the icon and the text.
    #[serde(deserialize_with = "non_negative")]
    pub spacing: f32,
    pub align: Align,
    #[serde(deserialize_with = "non_negative")]
    pub radius: f32,
    #[serde(deserialize_with = "hex_color")]
    pub background: Color,
    #[serde(deserialize_with = "hex_color")]
    pub foreground: Color,
    /// Missing: the foreground.
    #[serde(deserialize_with = "optional_hex_color")]
    pub icon_color: Option<Color>,
    #[serde(deserialize_with = "optional_hex_color")]
    pub border: Option<Color>,
    #[serde(deserialize_with = "non_negative")]
    pub border_width: f32,
    /// Under the pointer. Missing: no change. Only with an `on_*` action.
    #[serde(deserialize_with = "optional_hex_color")]
    pub hover_background: Option<Color>,
    /// A program, file or link opened by a click (`taskmgr`, `ms-settings:about`...).
    pub on_click: Option<String>,
    pub on_right_click: Option<String>,
    pub on_middle_click: Option<String>,
    pub font: FontConfig,
    pub icon_font: FontConfig,
    /// A bar under the text, filled with the reading's percentage.
    pub gauge: Option<GaugeConfig>,
    /// Styles that apply from a percentage on: the highest one reached wins.
    pub levels: Vec<Level>,
    pub animation: AnimationConfig,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            kind: WidgetKind::Cpu,
            format: None,
            icon: String::new(),
            decimals: 1,
            position: Position::TopRight,
            offset: [0.0, 0.0],
            margin: 12.0,
            width: Length::Auto,
            height: Length::Auto,
            padding: 10.0,
            spacing: 8.0,
            align: Align::default(),
            radius: 10.0,
            background: Color::rgba(0x1e, 0x1e, 0x2e, 0.6),
            foreground: Color::rgba(0xff, 0xff, 0xff, 1.0),
            icon_color: None,
            border: None,
            border_width: 1.0,
            hover_background: None,
            on_click: None,
            on_right_click: None,
            on_middle_click: None,
            font: FontConfig::default(),
            icon_font: FontConfig {
                family: "Segoe Fluent Icons".into(),
                ..FontConfig::default()
            },
            gauge: None,
            levels: Vec::new(),
            animation: AnimationConfig::default(),
        }
    }
}

impl WidgetConfig {
    pub fn format(&self) -> &str {
        self.format
            .as_deref()
            .unwrap_or_else(|| self.kind.default_format())
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GaugeConfig {
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    /// Between the text and the gauge.
    #[serde(deserialize_with = "non_negative")]
    pub gap: f32,
    #[serde(deserialize_with = "non_negative")]
    pub radius: f32,
    /// The empty part.
    #[serde(deserialize_with = "hex_color")]
    pub track: Color,
    #[serde(deserialize_with = "hex_color")]
    pub fill: Color,
}

impl Default for GaugeConfig {
    fn default() -> Self {
        Self {
            height: 4.0,
            gap: 6.0,
            radius: 2.0,
            track: Color::rgba(0xff, 0xff, 0xff, 0.15),
            fill: Color::rgba(0x89, 0xb4, 0xfa, 1.0),
        }
    }
}

/// `[[widgets.levels]]`: what changes once the reading reaches `from` percent. Missing keys
/// keep the widget's own value.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    #[serde(deserialize_with = "non_negative")]
    pub from: f32,
    pub icon: Option<String>,
    #[serde(default, deserialize_with = "optional_hex_color")]
    pub background: Option<Color>,
    #[serde(default, deserialize_with = "optional_hex_color")]
    pub foreground: Option<Color>,
    #[serde(default, deserialize_with = "optional_hex_color")]
    pub icon_color: Option<Color>,
    #[serde(default, deserialize_with = "optional_hex_color")]
    pub border: Option<Color>,
    #[serde(default, deserialize_with = "optional_hex_color")]
    pub fill: Option<Color>,
    #[serde(default, deserialize_with = "optional_non_negative")]
    pub border_width: Option<f32>,
}

/// A `format` string cut into text and placeholders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Field(String),
}

/// Cuts `format` into pieces, checking every placeholder is one of `fields`.
pub fn parse_format(format: &str, fields: &[&str]) -> Result<Vec<Piece>, String> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                text.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                text.push('}');
            }
            '{' => {
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => name.push(c),
                        None => return Err(format!("`{{{name}` is not closed")),
                    }
                }
                if !fields.contains(&name.as_str()) {
                    return Err(format!(
                        "unknown placeholder `{{{name}}}`, expected one of: {}",
                        fields
                            .iter()
                            .map(|f| format!("{{{f}}}"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                if !text.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut text)));
                }
                pieces.push(Piece::Field(name));
            }
            '}' => return Err("a lone `}`: write `}}` for a brace".into()),
            c => text.push(c),
        }
    }
    if !text.is_empty() {
        pieces.push(Piece::Text(text));
    }
    Ok(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    fn widgets(text: &str) -> Vec<WidgetConfig> {
        let loaded = parse(text);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        loaded.config.widgets
    }

    #[test]
    fn a_kind_alone_uses_defaults() {
        let w = widgets("[[widgets]]\nkind = \"memory\"");
        assert_eq!(
            w,
            [WidgetConfig {
                kind: WidgetKind::Memory,
                ..Default::default()
            }]
        );
        assert_eq!(w[0].format(), "RAM {percent}%");
    }

    #[test]
    fn reads_every_key() {
        let w = widgets(
            r##"
            [[widgets]]
            kind = "cpu"
            format = "{usage}"
            icon = "X"
            decimals = 0
            position = "bottom-left"
            offset = [5, -10]
            margin = 0
            width = 120
            height = 30
            padding = 4
            spacing = 2
            align = "left"
            radius = 0
            background = "#000000"
            foreground = "#111111"
            icon_color = "#222222"
            border = "#333333"
            border_width = 2
            hover_background = "#444444"
            on_click = "taskmgr"
            on_right_click = "ms-settings:about"
            on_middle_click = "resmon"
            font = { family = "Inter", size = 12, weight = 400 }
            icon_font = { family = "Icons", size = 14, weight = 400 }
            animation = { duration = 0, easing = "linear" }
            gauge = { height = 3, gap = 1, radius = 0, track = "#555555", fill = "#666666" }

            [[widgets.levels]]
            from = 80
            icon = "!"
            background = "#770000"
            foreground = "#880000"
            icon_color = "#990000"
            border = "#aa0000"
            fill = "#bb0000"
            border_width = 3
            "##,
        );
        let w = &w[0];
        assert_eq!(w.offset, [5.0, -10.0]);
        assert_eq!(
            (w.width, w.height),
            (Length::Fixed(120.0), Length::Fixed(30.0))
        );
        assert_eq!(w.align, Align::Left);
        assert_eq!(w.on_middle_click.as_deref(), Some("resmon"));
        assert_eq!(w.icon_font.family, "Icons");
        assert_eq!(w.gauge.as_ref().unwrap().height, 3.0);
        assert_eq!(w.levels[0].from, 80.0);
        assert_eq!(w.levels[0].border_width, Some(3.0));
    }

    #[test]
    fn widgets_are_kept_in_order() {
        let w = widgets("[[widgets]]\nkind = \"cpu\"\n[[widgets]]\nkind = \"memory\"");
        assert_eq!(
            w.iter().map(|w| w.kind).collect::<Vec<_>>(),
            [WidgetKind::Cpu, WidgetKind::Memory]
        );
    }

    #[test]
    fn mistakes_are_rejected() {
        for text in [
            "[[widgets]]\nkind = \"gpu-ish\"",
            "[[widgets]]\nkind = \"cpu\"\ncolour = \"#000000\"",
            "[[widgets]]\nkind = \"cpu\"\nalign = \"middle\"",
            "[[widgets]]\nkind = \"cpu\"\n[widgets.gauge]\nheight = 0",
            "[[widgets]]\nkind = \"cpu\"\n[[widgets.levels]]\nicon = \"!\"",
        ] {
            assert_eq!(parse(text).errors.len(), 1, "{text}");
        }
    }

    #[test]
    fn one_bad_widget_does_not_take_the_others_down() {
        let loaded = parse("[[widgets]]\nkind = \"cpu\"\n[[widgets]]\nkind = \"nope\"");
        assert_eq!(loaded.errors.len(), 1);
        assert_eq!(loaded.config.widgets.len(), 1);
    }

    #[test]
    fn format_is_cut_into_pieces() {
        assert_eq!(
            parse_format("{{ {a} of {b}% }}", &["a", "b"]),
            Ok(vec![
                Piece::Text("{ ".into()),
                Piece::Field("a".into()),
                Piece::Text(" of ".into()),
                Piece::Field("b".into()),
                Piece::Text("% }".into()),
            ])
        );
    }

    #[test]
    fn bad_formats_say_why() {
        assert!(parse_format("{nope}", &["a"]).unwrap_err().contains("{a}"));
        assert!(parse_format("{a", &["a"]).is_err());
        assert!(parse_format("a}", &["a"]).is_err());
    }
}
