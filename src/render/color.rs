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
    /// The same color with another opacity.
    pub const fn with_alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
