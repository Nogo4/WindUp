//! Deserializers that check values as they are read, so an invalid value is reported with its
//! position in the file.

use serde::Deserialize;
use serde::de::{self, Deserializer};

use super::{Length, Sides, Span, Width};
use crate::model::Shortcut;
use crate::render::{Color, Easing};

pub fn from_str<'de, D: Deserializer<'de>, T: std::str::FromStr<Err = String>>(
    d: D,
) -> Result<T, D::Error> {
    String::deserialize(d)?.parse().map_err(de::Error::custom)
}

pub fn shortcuts<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Shortcut>, D::Error> {
    Vec::<String>::deserialize(d)?
        .iter()
        .map(|text| text.parse().map_err(de::Error::custom))
        .collect()
}

pub fn hex_color<'de, D: Deserializer<'de>>(d: D) -> Result<Color, D::Error> {
    let text = String::deserialize(d)?;
    Color::from_hex(&text)
        .ok_or_else(|| de::Error::custom(format!("`{text}` is not a #rrggbb or #rrggbbaa color")))
}

pub fn easing<'de, D: Deserializer<'de>>(d: D) -> Result<Easing, D::Error> {
    const NAMES: &[&str] = &[
        "linear",
        "ease-in-cubic",
        "ease-out-quad",
        "ease-out-cubic",
        "ease-in-out",
    ];
    match String::deserialize(d)?.as_str() {
        "linear" => Ok(Easing::Linear),
        "ease-in-cubic" => Ok(Easing::EaseInCubic),
        "ease-out-quad" => Ok(Easing::EaseOutQuad),
        "ease-out-cubic" => Ok(Easing::EaseOutCubic),
        "ease-in-out" => Ok(Easing::EaseInOut),
        other => Err(de::Error::unknown_variant(other, NAMES)),
    }
}

/// A number of DIPs, or `"auto"`.
pub fn length<'de, D: Deserializer<'de>>(d: D) -> Result<Length, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Number(f32),
        Word(String),
    }
    match Raw::deserialize(d).map_err(|_| de::Error::custom("expected a number or \"auto\""))? {
        Raw::Word(word) if word == "auto" => Ok(Length::Auto),
        Raw::Word(word) => Err(de::Error::custom(format!(
            "`{word}` is not a size: use a number or \"auto\""
        ))),
        Raw::Number(value) if value > 0.0 => Ok(Length::Fixed(value)),
        Raw::Number(value) => Err(de::Error::custom(format!("{value} must be greater than 0"))),
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawSpan {
    Number(f32),
    Word(String),
}

fn to_span<E: de::Error>(raw: RawSpan) -> Result<Span, E> {
    match raw {
        RawSpan::Number(value) if value > 0.0 => Ok(Span::Fixed(value)),
        RawSpan::Number(value) => Err(E::custom(format!("{value} must be greater than 0"))),
        RawSpan::Word(word) => match word.strip_suffix('%').map(|n| n.trim().parse::<f32>()) {
            Some(Ok(share)) if share > 0.0 && share <= 100.0 => Ok(Span::Percent(share)),
            Some(Ok(_)) => Err(E::custom(format!(
                "`{word}` must be above 0% and at most 100%"
            ))),
            _ => Err(E::custom(format!(
                "`{word}` is not a size: use a number or \"N%\""
            ))),
        },
    }
}

/// A number of DIPs, or a share of the room like `"60%"`.
pub fn span<'de, D: Deserializer<'de>>(d: D) -> Result<Span, D::Error> {
    to_span(RawSpan::deserialize(d).map_err(|_| de::Error::custom("expected a number or \"N%\""))?)
}

pub fn optional_span<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Span>, D::Error> {
    span(d).map(Some)
}

/// Same as `span`, or `"auto"`.
pub fn width<'de, D: Deserializer<'de>>(d: D) -> Result<Width, D::Error> {
    let raw = RawSpan::deserialize(d)
        .map_err(|_| de::Error::custom("expected a number, \"N%\" or \"auto\""))?;
    match raw {
        RawSpan::Word(word) if word == "auto" => Ok(Width::Auto),
        raw => to_span(raw).map(Width::Span),
    }
}

/// One number for every side, or a table of some of `top`, `bottom`, `left`, `right` (the
/// others are 0). None may be negative.
pub fn sides<'de, D: Deserializer<'de>>(d: D) -> Result<Sides, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Table {
        #[serde(default)]
        top: f32,
        #[serde(default)]
        bottom: f32,
        #[serde(default)]
        left: f32,
        #[serde(default)]
        right: f32,
    }
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Number(f32),
        Table(Table),
    }
    // An untagged enum loses the reason each variant failed: say what is expected instead.
    let sides = match Raw::deserialize(d).map_err(|_| {
        de::Error::custom("expected a number or a table of top, bottom, left and right")
    })? {
        Raw::Number(value) => Sides::all(value),
        Raw::Table(t) => Sides {
            top: t.top,
            bottom: t.bottom,
            left: t.left,
            right: t.right,
        },
    };
    if sides.smallest() < 0.0 {
        return Err(de::Error::custom("a side must not be negative"));
    }
    Ok(sides)
}

pub fn positive<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(d)?;
    if value > 0.0 {
        Ok(value)
    } else {
        Err(de::Error::custom(format!("{value} must be greater than 0")))
    }
}

pub fn non_negative<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(d)?;
    if value >= 0.0 {
        Ok(value)
    } else {
        Err(de::Error::custom(format!("{value} must not be negative")))
    }
}

pub fn positive_count<'de, D: Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
    let value = usize::deserialize(d)?;
    if value > 0 {
        Ok(value)
    } else {
        Err(de::Error::custom("must be at least 1"))
    }
}

pub fn font_weight<'de, D: Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let value = u16::deserialize(d)?;
    // The range DirectWrite accepts, and the one CSS uses.
    if (1..=999).contains(&value) {
        Ok(value)
    } else {
        Err(de::Error::custom(format!(
            "{value} is not a font weight between 1 and 999"
        )))
    }
}

/// Same as `hex_color`, for keys whose absence means "inherit".
pub fn optional_hex_color<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Color>, D::Error> {
    hex_color(d).map(Some)
}

pub fn optional_non_negative<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f32>, D::Error> {
    non_negative(d).map(Some)
}

pub fn optional_positive<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f32>, D::Error> {
    positive(d).map(Some)
}

pub fn optional_font_weight<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u16>, D::Error> {
    font_weight(d).map(Some)
}
