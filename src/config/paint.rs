//! How colors, gradients, corners and shadows are written in the config.

use std::fmt;

use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{self, Deserializer, MapAccess, Visitor};

use super::validate::{hex_color, non_negative};
use crate::render::{Color, Corners, MAX_STOPS, Paint, Shadow, Stop, Stops};

fn color<E: de::Error>(text: &str) -> Result<Color, E> {
    Color::from_hex(text)
        .ok_or_else(|| E::custom(format!("`{text}` is not a #rrggbb or #rrggbbaa color")))
}

/// `"#89b4fa"`, or `{ gradient = ["#89b4fa", "#f5c2e7"], angle = 45 }`.
impl<'de> Deserialize<'de> for Paint {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct PaintVisitor;
        impl<'de> Visitor<'de> for PaintVisitor {
            type Value = Paint;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a color or a table with `gradient`")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Paint, E> {
                color(text).map(Paint::Solid)
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Paint, A::Error> {
                let gradient = Gradient::deserialize(MapAccessDeserializer::new(map))?;
                gradient.paint().map_err(de::Error::custom)
            }
        }
        d.deserialize_any(PaintVisitor)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Shape {
    #[default]
    Linear,
    Radial,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Gradient {
    gradient: Vec<GradientStop>,
    /// Degrees: 0 goes up, 90 to the right.
    angle: Option<f32>,
    #[serde(default)]
    shape: Shape,
}

/// `"#89b4fa"`, or `{ color = "#89b4fa", at = 30 }` to choose where it is, in percent.
struct GradientStop {
    color: Color,
    at: Option<f32>,
}

impl<'de> Deserialize<'de> for GradientStop {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Placed {
            #[serde(deserialize_with = "hex_color")]
            color: Color,
            at: f32,
        }
        struct StopVisitor;
        impl<'de> Visitor<'de> for StopVisitor {
            type Value = GradientStop;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a color or a table with `color` and `at`")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<GradientStop, E> {
                Ok(GradientStop {
                    color: color(text)?,
                    at: None,
                })
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<GradientStop, A::Error> {
                let placed = Placed::deserialize(MapAccessDeserializer::new(map))?;
                Ok(GradientStop {
                    color: placed.color,
                    at: Some(placed.at),
                })
            }
        }
        d.deserialize_any(StopVisitor)
    }
}

impl Gradient {
    fn paint(self) -> Result<Paint, String> {
        let last = self.gradient.len().saturating_sub(1).max(1) as f32;
        let mut stops = Vec::new();
        let mut previous = 0.0;
        for (i, stop) in self.gradient.iter().enumerate() {
            // Without a place of their own, colors are spread evenly.
            let at = stop.at.map_or(i as f32 / last, |percent| percent / 100.0);
            if !(0.0..=1.0).contains(&at) {
                return Err("`at` must be between 0 and 100".into());
            }
            if at < previous {
                return Err("the colors of a gradient must be in order: `at` goes back".into());
            }
            previous = at;
            stops.push(Stop {
                at,
                color: stop.color,
            });
        }
        let stops = Stops::new(&stops)
            .ok_or_else(|| format!("a gradient needs 2 to {MAX_STOPS} colors"))?;
        match (self.shape, self.angle) {
            (Shape::Linear, angle) => Ok(Paint::Linear {
                angle: angle.unwrap_or(90.0),
                stops,
            }),
            (Shape::Radial, None) => Ok(Paint::Radial { stops }),
            (Shape::Radial, Some(_)) => Err("a radial gradient has no `angle`".into()),
        }
    }
}

/// One number for every corner, or a table of the corners that are not square.
impl<'de> Deserialize<'de> for Corners {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Default, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct Table {
            #[serde(deserialize_with = "non_negative")]
            top_left: f32,
            #[serde(deserialize_with = "non_negative")]
            top_right: f32,
            #[serde(deserialize_with = "non_negative")]
            bottom_right: f32,
            #[serde(deserialize_with = "non_negative")]
            bottom_left: f32,
        }
        struct CornersVisitor;
        impl<'de> Visitor<'de> for CornersVisitor {
            type Value = Corners;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a number or a table of top_left, top_right, bottom_right, bottom_left")
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Corners, E> {
                if value >= 0.0 {
                    Ok(Corners::from(value as f32))
                } else {
                    Err(E::custom(format!("{value} must not be negative")))
                }
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Corners, E> {
                self.visit_f64(value as f64)
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Corners, A::Error> {
                let t = Table::deserialize(MapAccessDeserializer::new(map))?;
                Ok(Corners {
                    top_left: t.top_left,
                    top_right: t.top_right,
                    bottom_right: t.bottom_right,
                    bottom_left: t.bottom_left,
                })
            }
        }
        d.deserialize_any(CornersVisitor)
    }
}

/// `{ color = "#00000080", blur = 20, y = 6 }`.
impl<'de> Deserialize<'de> for Shadow {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(default, deny_unknown_fields)]
        struct Table {
            #[serde(deserialize_with = "hex_color")]
            color: Color,
            #[serde(deserialize_with = "non_negative")]
            blur: f32,
            x: f32,
            y: f32,
            spread: f32,
        }
        impl Default for Table {
            fn default() -> Self {
                Self {
                    color: Color::rgba(0, 0, 0, 0.4),
                    blur: 16.0,
                    x: 0.0,
                    y: 0.0,
                    spread: 0.0,
                }
            }
        }
        let t = Table::deserialize(d)?;
        Ok(Shadow {
            color: t.color,
            blur: t.blur,
            x: t.x,
            y: t.y,
            spread: t.spread,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;
    use crate::config::{ClockConfig, Config};

    fn clock(keys: &str) -> Result<ClockConfig, String> {
        let loaded = parse(&format!("[clock]\n{keys}"));
        match loaded.errors.first() {
            Some(error) => Err(error.clone()),
            None => Ok(loaded.config.clock.unwrap()),
        }
    }

    #[test]
    fn a_paint_is_a_color_or_a_gradient() {
        let plain = clock("background = \"#ff0000\"").unwrap();
        assert_eq!(plain.background, Color::rgba(0xff, 0, 0, 1.0));

        let c = clock(
            r##"background = { gradient = ["#ff0000", { color = "#00ff00", at = 20 }, "#0000ff"], angle = 45 }"##,
        )
        .unwrap();
        let Paint::Linear { angle, stops } = c.background else {
            panic!("{:?}", c.background);
        };
        assert_eq!(angle, 45.0);
        let places: Vec<f32> = stops.as_slice().iter().map(|s| s.at).collect();
        assert_eq!(places, [0.0, 0.2, 1.0]);

        let radial =
            clock(r##"foreground = { gradient = ["#ff0000", "#00ff00"], shape = "radial" }"##);
        assert!(matches!(radial.unwrap().foreground, Paint::Radial { .. }));
    }

    #[test]
    fn bad_gradients_say_why() {
        for (gradient, expected) in [
            (r##"["#ff0000"]"##, "2 to 8"),
            (r##"["#ff0000", "red"]"##, "`red`"),
            (
                r##"[{ color = "#ff0000", at = 50 }, { color = "#ff0000", at = 20 }]"##,
                "order",
            ),
            (
                r##"["#ff0000", { color = "#ff0000", at = 200 }]"##,
                "between 0 and 100",
            ),
        ] {
            let error = clock(&format!("background = {{ gradient = {gradient} }}")).unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert!(error.contains("line 2"), "{error}");
        }
        assert!(clock(r##"background = { gradient = ["#ff0000", "#00ff00"], shape = "radial", angle = 3 }"##).is_err());
    }

    #[test]
    fn corners_are_a_number_or_a_table() {
        assert_eq!(clock("radius = 4").unwrap().radius, Corners::from(4.0));
        let c = clock("radius = { top_left = 8, bottom_right = 2.5 }").unwrap();
        assert_eq!(
            c.radius,
            Corners {
                top_left: 8.0,
                bottom_right: 2.5,
                ..Corners::default()
            }
        );
        assert!(clock("radius = -1").is_err());
        assert!(clock("radius = { top = 1 }").is_err());
    }

    #[test]
    fn a_shadow_has_defaults_for_what_it_leaves_out() {
        let shadow = clock("shadow = { color = \"#ff0000\", y = 6 }")
            .unwrap()
            .shadow
            .unwrap();
        assert_eq!((shadow.blur, shadow.x, shadow.y), (16.0, 0.0, 6.0));
        assert_eq!(Config::default().clock, None);
        assert_eq!(clock("").unwrap().shadow, None);
        assert!(clock("shadow = { blur = -1 }").is_err());
    }
}
