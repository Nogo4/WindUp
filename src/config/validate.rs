//! Deserializers that check values as they are read, so an invalid value is reported with its
//! position in the file.

use serde::Deserialize;
use serde::de::{self, Deserializer};

use super::Length;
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
    const NAMES: &[&str] = &["linear", "ease-out-cubic"];
    match String::deserialize(d)?.as_str() {
        "linear" => Ok(Easing::Linear),
        "ease-out-cubic" => Ok(Easing::EaseOutCubic),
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
