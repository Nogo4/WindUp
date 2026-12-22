//! `[[cards]]`: free layouts. A card is a box holding blocks (texts, pictures, gauges, rings,
//! other boxes), each with its own look, that can show any reading.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde::de::{self, Deserializer};

use super::bar::FontOverride;
use super::click::ClickAction;
use super::clock::AnimationConfig;
use super::validate::{
    non_negative, optional_non_negative, optional_positive, positive, positive_count, sides,
};
use super::widgets::Units;
use super::{Align, Monitors, Position, Sides};
use crate::render::{Color, Corners, Fit, Paint, Shadow};

/// How a box places its blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    #[default]
    Row,
    Column,
    /// On top of each other, the first one at the back.
    Stack,
}

/// Where blocks sit in the room their box has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Place {
    Start,
    Center,
    End,
    /// Along the row or column only: the free room goes between the blocks.
    Between,
}

/// A block's width or height.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum BlockLength {
    /// What the content needs.
    #[default]
    Auto,
    Fixed(f32),
    /// The room the other blocks leave, shared with the other `fill` blocks.
    Fill,
}

impl<'de> Deserialize<'de> for BlockLength {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Number(f32),
            Word(String),
        }
        let expected = || de::Error::custom("expected a number above 0, \"auto\" or \"fill\"");
        match Raw::deserialize(d).map_err(|_| expected())? {
            Raw::Number(value) if value > 0.0 => Ok(Self::Fixed(value)),
            Raw::Word(word) if word == "auto" => Ok(Self::Auto),
            Raw::Word(word) if word == "fill" => Ok(Self::Fill),
            _ => Err(expected()),
        }
    }
}

impl<'de> Deserialize<'de> for Fit {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        match String::deserialize(d)?.as_str() {
            "cover" => Ok(Fit::Cover),
            "contain" => Ok(Fit::Contain),
            "stretch" => Ok(Fit::Stretch),
            other => Err(de::Error::unknown_variant(
                other,
                &["cover", "contain", "stretch"],
            )),
        }
    }
}

/// One entry of `when`: what changes while its condition holds. Keys left out keep the block's
/// own value; of several entries that hold, the last one wins.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct When {
    /// `hover`, or a state: `volume.muted`, `media.playing`, `battery.unavailable`...
    pub is: Option<String>,
    /// A reading: `cpu`, `disk.D`, `time.hour`...
    pub value: Option<String>,
    /// The condition holds from this value on...
    pub from: Option<f32>,
    /// ... and under this one.
    pub below: Option<f32>,

    /// `false` hides the block, which keeps its room.
    pub visible: Option<bool>,
    pub text: Option<String>,
    pub background: Option<Paint>,
    pub foreground: Option<Paint>,
    pub border: Option<Paint>,
    #[serde(deserialize_with = "optional_non_negative")]
    pub border_width: Option<f32>,
    pub shadow: Option<Shadow>,
    pub track: Option<Paint>,
    pub fill: Option<Paint>,
}

/// Declares a struct with the keys every block has, then its own with their default value: a
/// card is a block with a place on the screen.
macro_rules! block_config {
    (
        $(#[$meta:meta])*
        $name:ident {
            $(
                $(#[$field_meta:meta])*
                $field:ident: $ty:ty = $default:expr,
            )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name {
            /// What the block shows: at most one of these five. None makes it a plain shape,
            /// or a space.
            pub text: Option<String>,
            /// `media.cover`, or the path of a picture.
            pub image: Option<String>,
            /// The reading a straight gauge follows.
            pub gauge: Option<String>,
            /// The reading a round gauge follows.
            pub ring: Option<String>,
            pub children: Vec<BlockConfig>,

            pub width: BlockLength,
            pub height: BlockLength,
            #[serde(deserialize_with = "sides")]
            pub padding: Sides,
            pub background: Option<Paint>,
            pub radius: Corners,
            pub border: Option<Paint>,
            #[serde(deserialize_with = "non_negative")]
            pub border_width: f32,
            pub shadow: Option<Shadow>,
            /// Of the texts. Left out, like the keys of `font`: the box's around it.
            pub foreground: Option<Paint>,
            pub font: FontOverride,

            /// Boxes: how the blocks are placed.
            pub layout: Layout,
            #[serde(deserialize_with = "non_negative")]
            pub gap: f32,
            /// Along the row or column (left and right in a stack).
            pub justify: Option<Place>,
            /// Across the row or column (up and down in a stack).
            pub align: Place,

            /// Texts: where the text sits in a block wider than it.
            pub text_align: Align,
            /// Pictures.
            pub fit: Fit,
            /// Gauges and rings: the value that fills them.
            #[serde(deserialize_with = "positive")]
            pub max: f32,
            pub track: Paint,
            pub fill: Paint,
            /// Gauges: fills upwards.
            pub vertical: bool,
            /// Rings: how thick the line is.
            #[serde(deserialize_with = "optional_positive")]
            pub thickness: Option<f32>,
            /// Rings: where they start, in degrees clockwise from the top, and how far they go.
            pub start: f32,
            #[serde(deserialize_with = "positive")]
            pub sweep: f32,

            /// Gauges of the volume or the player: the pointer can move them.
            pub drag: bool,

            pub on_click: Option<ClickAction>,
            pub on_right_click: Option<ClickAction>,
            pub on_middle_click: Option<ClickAction>,
            /// Once per notch of the wheel.
            pub on_scroll_up: Option<ClickAction>,
            pub on_scroll_down: Option<ClickAction>,
            pub when: Vec<When>,
            $(
                $(#[$field_meta])*
                pub $field: $ty,
            )*
        }

        impl Default for $name {
            fn default() -> Self {
                Self {
                    text: None,
                    image: None,
                    gauge: None,
                    ring: None,
                    children: Vec::new(),
                    width: BlockLength::Auto,
                    height: BlockLength::Auto,
                    padding: Sides::default(),
                    background: None,
                    radius: Corners::default(),
                    border: None,
                    border_width: 1.0,
                    shadow: None,
                    foreground: None,
                    font: FontOverride::default(),
                    layout: Layout::Row,
                    gap: 0.0,
                    justify: None,
                    align: Place::Center,
                    text_align: Align::Left,
                    fit: Fit::Cover,
                    max: 100.0,
                    track: Color::rgba(0xff, 0xff, 0xff, 0.15).into(),
                    fill: Color::rgba(0x89, 0xb4, 0xfa, 1.0).into(),
                    vertical: false,
                    thickness: None,
                    start: 0.0,
                    sweep: 360.0,
                    drag: false,
                    on_click: None,
                    on_right_click: None,
                    on_middle_click: None,
                    on_scroll_up: None,
                    on_scroll_down: None,
                    when: Vec::new(),
                    $($field: $default,)*
                }
            }
        }
    };
}

block_config! {
    /// One of the `children` of a card or of another block.
    BlockConfig {}
}

block_config! {
    /// One `[[cards]]` entry.
    CardConfig {
        /// Names the card in the logs.
        name: String = String::new(),
        /// The monitors it is on: the primary one unless told otherwise.
        monitors: Monitors = Monitors::primary(),
        position: Position = Position::TopLeft,
        /// Moves the card from where `position` puts it: x to the right, y down.
        offset: [f32; 2] = [0.0, 0.0],
        #[serde(deserialize_with = "non_negative")]
        margin: f32 = 12.0,
        animation: AnimationConfig = AnimationConfig::default(),
        /// How the readings are written, as in `[[widgets]]`.
        decimals: u8 = 1,
        #[serde(deserialize_with = "positive_count")]
        max_length: usize = 24,
        units: Units = Units::default(),
        #[serde(deserialize_with = "positive")]
        max_rate: f32 = 100.0,
        labels: BTreeMap<String, String> = BTreeMap::new(),
    }
}

impl CardConfig {
    /// The box the card is.
    pub fn block(&self) -> BlockConfig {
        let c = self.clone();
        BlockConfig {
            text: c.text,
            image: c.image,
            gauge: c.gauge,
            ring: c.ring,
            children: c.children,
            width: c.width,
            height: c.height,
            padding: c.padding,
            background: c.background,
            radius: c.radius,
            border: c.border,
            border_width: c.border_width,
            shadow: c.shadow,
            foreground: c.foreground,
            font: c.font,
            layout: c.layout,
            gap: c.gap,
            justify: c.justify,
            align: c.align,
            text_align: c.text_align,
            fit: c.fit,
            max: c.max,
            track: c.track,
            fill: c.fill,
            vertical: c.vertical,
            thickness: c.thickness,
            start: c.start,
            sweep: c.sweep,
            drag: c.drag,
            on_click: c.on_click,
            on_right_click: c.on_right_click,
            on_middle_click: c.on_middle_click,
            on_scroll_up: c.on_scroll_up,
            on_scroll_down: c.on_scroll_down,
            when: c.when,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    #[test]
    fn blocks_nest() {
        let loaded = parse(
            r##"
            [[cards]]
            position = "bottom-left"
            layout = "column"
            gap = 8
            children = [
                { text = "{time.hour}", font = { size = 40 } },
                { layout = "stack", width = "fill", children = [
                    { ring = "cpu", width = 60, height = 60, sweep = 270 },
                    { image = "media.cover", fit = "contain" },
                ] },
            ]

            [[cards]]
            gauge = "memory"
            width = 90
            when = [{ value = "memory", from = 80, fill = "#ff0000" }]
            "##,
        );
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        let cards = loaded.config.cards;
        assert_eq!(cards[0].layout, Layout::Column);
        let stack = &cards[0].children[1];
        assert_eq!(
            (stack.width, stack.layout),
            (BlockLength::Fill, Layout::Stack)
        );
        assert_eq!(stack.children[0].sweep, 270.0);
        assert_eq!(stack.children[1].fit, Fit::Contain);
        assert_eq!(cards[1].when[0].from, Some(80.0));
        assert_eq!(cards[1].block().gauge.as_deref(), Some("memory"));
    }

    #[test]
    fn mistakes_are_rejected() {
        for text in [
            "[[cards]]\ntxt = \"a\"",
            "[[cards]]\nchildren = [{ colour = \"#000000\" }]",
            "[[cards]]\nwidth = \"wide\"",
            "[[cards]]\nwidth = 0",
            "[[cards]]\nlayout = \"grid\"",
            "[[cards]]\nmax = 0",
            "[[cards]]\nfit = \"zoom\"",
            "[[cards]]\nwhen = [{ if = \"hover\" }]",
        ] {
            let loaded = parse(text);
            assert_eq!(loaded.errors.len(), 1, "{text}");
            assert!(loaded.config.cards.is_empty(), "{text}");
        }
    }
}
