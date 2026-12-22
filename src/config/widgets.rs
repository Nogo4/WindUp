//! `[[widgets]]`: small floating cards showing one system reading each (CPU, memory, wifi...).

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::{self, Deserializer};

use super::click::ClickAction;
use super::clock::{AnimationConfig, FontConfig};
use super::validate::{length, non_negative, optional_non_negative, positive, positive_count};
use super::{Length, Monitors, Position};
use crate::render::{Color, Corners, Paint, Shadow};

/// What a widget shows. Each kind has its own placeholders for `format`, and its own states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetKind {
    Cpu,
    Memory,
    Disk,
    /// Throughput over the physical network interfaces.
    Network,
    /// The connection Windows uses to reach the Internet.
    Connection,
    Wifi,
    Volume,
    Bluetooth,
    Battery,
    /// The input language of the focused window.
    Keyboard,
    LockKeys,
    /// The player Windows shows first in its media panel.
    Media,
    /// The time and the date.
    Time,
}

/// What a placeholder's widest value looks like, for an `auto` width.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sample {
    /// Always as wide as this text.
    Text(&'static str),
    /// A whole number of up to this many digits.
    Digits(usize),
    /// A number of up to this many digits before the point, then `decimals` after it.
    Decimal(usize),
    /// A throughput: a decimal number and its unit.
    Rate,
    /// One of these words, each renamed by `[widgets.labels]` if the user wants.
    Label(&'static [&'static str]),
    /// A name (network, device, track...): measured as `max_length` characters, cut beyond.
    Name,
}

const ON_OFF: &[&str] = &["on", "off"];

/// From Sunday, as Windows counts them.
pub const WEEKDAYS: &[&str] = &[
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

pub const MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

impl WidgetKind {
    /// The placeholders `format` may use.
    pub fn fields(self) -> &'static [(&'static str, Sample)] {
        use Sample::*;
        match self {
            WidgetKind::Cpu => &[("usage", Digits(3))],
            WidgetKind::Memory => &[
                ("percent", Digits(3)),
                ("used", Decimal(3)),
                ("total", Decimal(3)),
                ("free", Decimal(3)),
            ],
            WidgetKind::Disk => &[
                ("letter", Text("W")),
                ("percent", Digits(3)),
                ("used", Decimal(4)),
                ("total", Decimal(4)),
                ("free", Decimal(4)),
            ],
            WidgetKind::Network => &[("down", Rate), ("up", Rate)],
            WidgetKind::Connection => &[
                ("name", Name),
                ("type", Label(&["ethernet", "wifi", "cellular", "other"])),
                ("access", Label(&["internet", "limited", "local"])),
            ],
            WidgetKind::Wifi => &[("ssid", Name), ("signal", Digits(3))],
            WidgetKind::Volume => &[("level", Digits(3)), ("device", Name)],
            WidgetKind::Bluetooth => &[
                ("state", Label(&["on", "off", "absent"])),
                ("connected", Digits(2)),
                ("paired", Digits(2)),
                ("devices", Name),
            ],
            WidgetKind::Battery => &[
                ("percent", Digits(3)),
                ("source", Label(&["ac", "battery", "ups"])),
            ],
            WidgetKind::Keyboard => &[("language", Text("WW-WW")), ("lang", Text("WW"))],
            WidgetKind::LockKeys => &[
                ("caps", Label(ON_OFF)),
                ("num", Label(ON_OFF)),
                ("scroll", Label(ON_OFF)),
            ],
            WidgetKind::Time => &[
                ("hour", Digits(2)),
                ("hour12", Digits(2)),
                ("period", Label(&["am", "pm"])),
                ("minute", Digits(2)),
                ("second", Digits(2)),
                ("weekday", Label(WEEKDAYS)),
                ("day", Digits(2)),
                ("month", Digits(2)),
                ("month_name", Label(MONTHS)),
                ("year", Digits(4)),
            ],
            WidgetKind::Media => &[
                ("title", Name),
                ("artist", Name),
                ("album", Name),
                ("app", Name),
                (
                    "status",
                    Label(&["playing", "paused", "changing", "stopped"]),
                ),
            ],
        }
    }

    /// The states `[widgets.states.<name>]` may style, from the one that wins over the others
    /// down. Every kind also has `unavailable`: no reading (yet), or nothing to read.
    pub fn states(self) -> &'static [&'static str] {
        match self {
            WidgetKind::Cpu | WidgetKind::Memory | WidgetKind::Disk | WidgetKind::Network => &[],
            WidgetKind::Keyboard | WidgetKind::Time => &[],
            WidgetKind::Connection => &["disconnected", "local", "limited"],
            WidgetKind::Wifi => &["disconnected"],
            WidgetKind::Volume => &["no-device", "muted"],
            WidgetKind::Bluetooth => &["absent", "off", "connected"],
            WidgetKind::Battery => &["saver", "plugged"],
            WidgetKind::LockKeys => &["caps", "num", "scroll"],
            WidgetKind::Media => &["idle", "playing", "paused", "stopped"],
        }
    }

    pub fn default_format(self) -> &'static str {
        match self {
            WidgetKind::Cpu => "CPU {usage}%",
            WidgetKind::Memory => "RAM {percent}%",
            WidgetKind::Disk => "{letter}: {percent}%",
            WidgetKind::Network => "↓ {down}  ↑ {up}",
            WidgetKind::Connection => "{name}",
            WidgetKind::Wifi => "{ssid} {signal}%",
            WidgetKind::Volume => "VOL {level}%",
            WidgetKind::Bluetooth => "BT {state}",
            WidgetKind::Battery => "BAT {percent}%",
            WidgetKind::Keyboard => "{lang}",
            WidgetKind::LockKeys => "CAPS {caps}",
            WidgetKind::Media => "{artist} – {title}",
            WidgetKind::Time => "{hour}:{minute}",
        }
    }

    /// The words a `Label` placeholder of this kind can show, which `[widgets.labels]` renames.
    pub fn labels(self) -> Vec<&'static str> {
        let mut words = Vec::new();
        for (_, sample) in self.fields() {
            if let Sample::Label(list) = sample {
                for word in *list {
                    if !words.contains(word) {
                        words.push(*word);
                    }
                }
            }
        }
        words
    }
}

/// What a `Label` word shows when `[widgets.labels]` does not rename it.
pub fn default_label(word: &str) -> &str {
    match word {
        "on" => "on",
        "off" => "off",
        "absent" => "none",
        "ethernet" => "Ethernet",
        "wifi" => "Wi-Fi",
        "cellular" => "Cellular",
        "other" => "Other",
        "internet" => "Internet",
        "limited" => "Limited",
        "local" => "No Internet",
        "ac" => "plugged in",
        "battery" => "on battery",
        "ups" => "UPS",
        "playing" => "Playing",
        "paused" => "Paused",
        "changing" => "Loading",
        "stopped" => "Stopped",
        "sunday" => "Sunday",
        "monday" => "Monday",
        "tuesday" => "Tuesday",
        "wednesday" => "Wednesday",
        "thursday" => "Thursday",
        "friday" => "Friday",
        "saturday" => "Saturday",
        "january" => "January",
        "february" => "February",
        "march" => "March",
        "april" => "April",
        "may" => "May",
        "june" => "June",
        "july" => "July",
        "august" => "August",
        "september" => "September",
        "october" => "October",
        "november" => "November",
        "december" => "December",
        other => other,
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

/// The unit of a `network` widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Units {
    /// B/s, KB/s, MB/s, GB/s, in steps of 1024 like the file sizes of Windows.
    #[default]
    Bytes,
    /// b/s, Kb/s, Mb/s, Gb/s, in steps of 1000 like the speeds of network offers.
    Bits,
}

/// One `[[widgets]]` entry.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WidgetConfig {
    pub kind: WidgetKind,
    /// The text, with `{placeholder}`s replaced by the reading; `{{` and `}}` for braces.
    /// Missing: the kind's default.
    pub format: Option<String>,
    /// Drawn before the text with `icon_font`, e.g. a Segoe Fluent Icons glyph (`""`).
    pub icon: String,
    /// Digits after the decimal point for the values in GiB and the throughputs.
    pub decimals: u8,
    /// Names (network, device, track...) longer than this are cut, with `…`.
    #[serde(deserialize_with = "positive_count")]
    pub max_length: usize,
    /// `disk`: the drive letter.
    #[serde(deserialize_with = "drive")]
    pub drive: char,
    /// `network`.
    pub units: Units,
    /// `network`: the download speed that fills the gauge, in MB/s (or Mb/s with bits).
    #[serde(deserialize_with = "positive")]
    pub max_rate: f32,
    /// Renames the words WindUp shows (`on`, `wifi`, `playing`...).
    pub labels: BTreeMap<String, String>,
    /// The monitors it is on: the primary one unless told otherwise.
    pub monitors: Monitors,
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
    pub radius: Corners,
    pub background: Paint,
    pub foreground: Paint,
    /// Missing: the foreground.
    pub icon_color: Option<Paint>,
    pub border: Option<Paint>,
    #[serde(deserialize_with = "non_negative")]
    pub border_width: f32,
    pub shadow: Option<Shadow>,
    /// Under the pointer. Missing: no change. Only with an `on_*` action.
    pub hover_background: Option<Paint>,
    pub on_click: Option<ClickAction>,
    pub on_right_click: Option<ClickAction>,
    pub on_middle_click: Option<ClickAction>,
    /// Once per notch of the wheel.
    pub on_scroll_up: Option<ClickAction>,
    pub on_scroll_down: Option<ClickAction>,
    pub font: FontConfig,
    pub icon_font: FontConfig,
    /// A bar under the text, filled with the reading's percentage.
    pub gauge: Option<GaugeConfig>,
    /// Styles that apply from a percentage on: the highest one reached wins.
    #[serde(deserialize_with = "levels")]
    pub levels: Vec<Style>,
    /// Styles for the kind's states (`muted`, `disconnected`...): they win over the levels.
    #[serde(deserialize_with = "states")]
    pub states: BTreeMap<String, Style>,
    pub animation: AnimationConfig,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            kind: WidgetKind::Cpu,
            format: None,
            icon: String::new(),
            decimals: 1,
            max_length: 24,
            drive: 'C',
            units: Units::default(),
            max_rate: 100.0,
            labels: BTreeMap::new(),
            monitors: Monitors::primary(),
            position: Position::TopRight,
            offset: [0.0, 0.0],
            margin: 12.0,
            width: Length::Auto,
            height: Length::Auto,
            padding: 10.0,
            spacing: 8.0,
            align: Align::default(),
            radius: 10.0.into(),
            background: Color::rgba(0x1e, 0x1e, 0x2e, 0.6).into(),
            foreground: Color::rgba(0xff, 0xff, 0xff, 1.0).into(),
            icon_color: None,
            border: None,
            border_width: 1.0,
            shadow: None,
            hover_background: None,
            on_click: None,
            on_right_click: None,
            on_middle_click: None,
            on_scroll_up: None,
            on_scroll_down: None,
            font: FontConfig::default(),
            icon_font: FontConfig {
                family: "Segoe Fluent Icons".into(),
                ..FontConfig::default()
            },
            gauge: None,
            levels: Vec::new(),
            states: BTreeMap::new(),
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

fn drive<'de, D: Deserializer<'de>>(d: D) -> Result<char, D::Error> {
    let text = String::deserialize(d)?;
    // "C" and "C:" alike, as Windows writes both.
    let mut chars = text.trim_end_matches(':').chars();
    match (chars.next(), chars.next()) {
        (Some(letter), None) if letter.is_ascii_alphabetic() => Ok(letter.to_ascii_uppercase()),
        _ => Err(de::Error::custom(format!("`{text}` is not a drive letter"))),
    }
}

fn levels<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Style>, D::Error> {
    let levels = Vec::<Style>::deserialize(d)?;
    if levels.iter().any(|l| l.from.is_none()) {
        return Err(de::Error::custom("each level needs `from`, a percentage"));
    }
    Ok(levels)
}

fn states<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, Style>, D::Error> {
    let states = BTreeMap::<String, Style>::deserialize(d)?;
    if let Some(name) = states.keys().find(|name| states[*name].from.is_some()) {
        return Err(de::Error::custom(format!(
            "state `{name}`: `from` is for levels, a state applies whatever the percentage"
        )));
    }
    Ok(states)
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GaugeConfig {
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    /// Between the text and the gauge.
    #[serde(deserialize_with = "non_negative")]
    pub gap: f32,
    pub radius: Corners,
    /// The empty part.
    pub track: Paint,
    pub fill: Paint,
    /// `volume` and `media`: the pointer can move it, which changes the volume or the position
    /// in the track.
    pub drag: bool,
}

impl Default for GaugeConfig {
    fn default() -> Self {
        Self {
            height: 4.0,
            gap: 6.0,
            radius: 2.0.into(),
            track: Color::rgba(0xff, 0xff, 0xff, 0.15).into(),
            fill: Color::rgba(0x89, 0xb4, 0xfa, 1.0).into(),
            drag: false,
        }
    }
}

/// `[[widgets.levels]]` (what changes once the reading reaches `from` percent) and
/// `[widgets.states.<name>]` (what changes in that state). Missing keys keep the widget's own
/// value.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Style {
    /// Levels only.
    #[serde(deserialize_with = "optional_non_negative")]
    pub from: Option<f32>,
    pub format: Option<String>,
    pub icon: Option<String>,
    pub background: Option<Paint>,
    pub foreground: Option<Paint>,
    pub icon_color: Option<Paint>,
    pub border: Option<Paint>,
    /// The gauge's filled part.
    pub fill: Option<Paint>,
    #[serde(deserialize_with = "optional_non_negative")]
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
    parse_format_with(format, |name| {
        if fields.contains(&name) {
            return Ok(());
        }
        Err(format!(
            "unknown placeholder `{{{name}}}`, expected one of: {}",
            fields
                .iter()
                .map(|f| format!("{{{f}}}"))
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })
}

/// Cuts `format` into pieces, `check` saying what is wrong with a placeholder.
pub fn parse_format_with(
    format: &str,
    mut check: impl FnMut(&str) -> Result<(), String>,
) -> Result<Vec<Piece>, String> {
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
                check(&name)?;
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
            on_scroll_up = "volume:+2"
            on_scroll_down = "volume:-2"
            font = { family = "Inter", size = 12, weight = 400 }
            icon_font = { family = "Icons", size = 14, weight = 400 }
            animation = { duration = 0, easing = "linear" }
            gauge = { height = 3, gap = 1, radius = 0, track = "#555555", fill = "#666666", drag = true }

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
        assert_eq!(
            w.on_middle_click,
            Some(ClickAction::Launch("resmon".into()))
        );
        assert!(w.on_scroll_up.is_some() && w.on_scroll_down.is_some());
        assert_eq!(w.icon_font.family, "Icons");
        assert_eq!(w.gauge.as_ref().unwrap().height, 3.0);
        assert!(w.gauge.as_ref().unwrap().drag);
        assert_eq!(w.levels[0].from, Some(80.0));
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
            "[[widgets]]\nkind = \"volume\"\n[widgets.states.muted]\nfrom = 3",
            "[[widgets]]\nkind = \"disk\"\ndrive = \"CD\"",
            "[[widgets]]\nkind = \"network\"\nunits = \"octets\"",
            "[[widgets]]\nkind = \"wifi\"\nmax_length = 0",
        ] {
            assert_eq!(parse(text).errors.len(), 1, "{text}");
        }
    }

    #[test]
    fn reads_the_new_keys() {
        let w = widgets(
            r##"
            [[widgets]]
            kind = "disk"
            drive = "d:"
            units = "bits"
            max_rate = 50
            max_length = 10

            [widgets.labels]
            on = "oui"

            [widgets.states.muted]
            format = "muet"
            icon = "M"
            "##,
        );
        let w = &w[0];
        assert_eq!(w.kind, WidgetKind::Disk);
        assert_eq!((w.drive, w.units, w.max_rate), ('D', Units::Bits, 50.0));
        assert_eq!(w.max_length, 10);
        assert_eq!(w.labels["on"], "oui");
        assert_eq!(w.states["muted"].format.as_deref(), Some("muet"));
    }

    #[test]
    fn every_label_has_a_default_text() {
        for kind in [
            WidgetKind::Connection,
            WidgetKind::Bluetooth,
            WidgetKind::Battery,
            WidgetKind::LockKeys,
            WidgetKind::Media,
            WidgetKind::Time,
        ] {
            for word in kind.labels() {
                assert!(!default_label(word).is_empty(), "{word}");
            }
        }
        assert!(WidgetKind::LockKeys.labels() == ["on", "off"]);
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
