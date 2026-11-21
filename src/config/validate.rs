//! Deserializers that check values as they are read, so an invalid value is reported with its
//! position in the file.

use serde::Deserialize;
use serde::de::{self, Deserializer};

use crate::render::{Color, Easing};

pub fn from_str<'de, D: Deserializer<'de>, T: std::str::FromStr<Err = String>>(
    d: D,
) -> Result<T, D::Error> {
    String::deserialize(d)?.parse().map_err(de::Error::custom)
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
