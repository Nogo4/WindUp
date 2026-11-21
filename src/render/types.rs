//! Backend-neutral vocabulary. Coordinates are in DIPs (1/96 inch): the backend maps them to
//! physical pixels, so components never deal with screen scaling.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    /// Parses `#rrggbb` or `#rrggbbaa`.
    pub fn from_hex(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if !matches!(hex.len(), 6 | 8) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        let alpha = if hex.len() == 8 {
            byte(6)? as f32 / 255.0
        } else {
            1.0
        };
        Some(Self::rgba(byte(0)?, byte(2)?, byte(4)?, alpha))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Part of the render vocabulary; not every variant is used by a component yet.
pub enum TextAlign {
    Leading,
    Center,
    Trailing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextStyle {
    pub family: String,
    pub size: f32,
    /// 100 (thin) to 900 (black), 400 being regular.
    pub weight: u16,
    pub align: TextAlign,
}

/// A layer property the backend can animate on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Part of the render vocabulary; not every variant is used by a component yet.
pub enum AnimatedProperty {
    OffsetX,
    OffsetY,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Part of the render vocabulary; not every variant is used by a component yet.
pub enum Easing {
    Linear,
    EaseOutCubic,
}

impl Easing {
    /// Coefficients `[c0, c1, c2, c3]` of the progress `c0 + c1·u + c2·u² + c3·u³` for `u` in `[0, 1]`.
    /// Cubic polynomials are what DirectComposition evaluates natively, and any other backend can
    /// sample them itself.
    pub fn cubic(self) -> [f32; 4] {
        match self {
            Easing::Linear => [0.0, 1.0, 0.0, 0.0],
            // 1 − (1 − u)³
            Easing::EaseOutCubic => [0.0, 3.0, -3.0, 1.0],
        }
    }
}

/// An animation described without saying who runs it: DirectComposition hands it to DWM,
/// another backend could interpolate it frame by frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    pub property: AnimatedProperty,
    pub from: f32,
    pub to: f32,
    pub duration: Duration,
    pub easing: Easing,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(easing: Easing, u: f32) -> f32 {
        let [c0, c1, c2, c3] = easing.cubic();
        c0 + c1 * u + c2 * u * u + c3 * u * u * u
    }

    #[test]
    fn parses_hex_colors() {
        assert_eq!(
            Color::from_hex("#ff8000"),
            Some(Color::rgba(0xff, 0x80, 0x00, 1.0))
        );
        assert_eq!(
            Color::from_hex("#FF800080"),
            Some(Color::rgba(0xff, 0x80, 0x00, 128.0 / 255.0))
        );
    }

    #[test]
    fn rejects_malformed_hex_colors() {
        for text in [
            "ff8000",
            "#ff80",
            "#ff800",
            "#ff8000801",
            "#gg8000",
            "#ff800é",
            "",
        ] {
            assert_eq!(Color::from_hex(text), None, "{text}");
        }
    }

    #[test]
    fn easings_start_at_zero_and_end_at_one() {
        for easing in [Easing::Linear, Easing::EaseOutCubic] {
            assert_eq!(progress(easing, 0.0), 0.0, "{easing:?}");
            assert!((progress(easing, 1.0) - 1.0).abs() < 1e-6, "{easing:?}");
        }
    }

    #[test]
    fn ease_out_is_ahead_of_linear_and_monotonic() {
        let mut previous = 0.0;
        for step in 1..=10 {
            let u = step as f32 / 10.0;
            let p = progress(Easing::EaseOutCubic, u);
            assert!(p >= previous);
            assert!(p >= progress(Easing::Linear, u) - 1e-6);
            previous = p;
        }
    }
}
