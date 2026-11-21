//! The TOML config. Pure: reading the file is the only I/O, everything else is unit-tested.

mod time_format;

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use serde::Deserialize;
use serde::de::{self, Deserializer};

use crate::render::{Color, Easing};
pub use time_format::TimeFormat;

/// One field per component: a component exists only if its section is in the file.
#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub clock: Option<ClockConfig>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClockConfig {
    #[serde(deserialize_with = "from_str")]
    pub format: TimeFormat,
    pub position: Position,
    #[serde(deserialize_with = "non_negative")]
    pub margin: f32,
    #[serde(deserialize_with = "positive")]
    pub height: f32,
    #[serde(deserialize_with = "non_negative")]
    pub padding: f32,
    #[serde(deserialize_with = "non_negative")]
    pub radius: f32,
    #[serde(deserialize_with = "hex_color")]
    pub background: Color,
    #[serde(deserialize_with = "hex_color")]
    pub foreground: Color,
    pub font: FontConfig,
    pub animation: AnimationConfig,
}

impl Default for ClockConfig {
    fn default() -> Self {
        Self {
            format: TimeFormat::default(),
            position: Position::TopCenter,
            margin: 12.0,
            height: 40.0,
            padding: 24.0,
            radius: 10.0,
            background: Color::rgba(0x1e, 0x1e, 0x2e, 0.6),
            foreground: Color::rgba(0xff, 0xff, 0xff, 1.0),
            font: FontConfig::default(),
            animation: AnimationConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Position {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FontConfig {
    pub family: String,
    #[serde(deserialize_with = "positive")]
    pub size: f32,
    #[serde(deserialize_with = "font_weight")]
    pub weight: u16,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            family: "Segoe UI".into(),
            size: 15.0,
            weight: 600,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AnimationConfig {
    /// Milliseconds; 0 disables the animation.
    pub duration: u64,
    #[serde(deserialize_with = "easing")]
    pub easing: Easing,
}

impl Default for AnimationConfig {
    fn default() -> Self {
        Self {
            duration: 250,
            easing: Easing::EaseOutCubic,
        }
    }
}

/// The parsed config plus the problems found on the way, already worded for the log.
#[derive(Debug)]
pub struct Loaded {
    pub config: Config,
    pub errors: Vec<String>,
}

/// Parses the file, salvaging what can be: a section with a bad value still exists, with its
/// default values, so a typo does not make a component vanish.
pub fn parse(text: &str) -> Loaded {
    let error = match toml::from_str::<Config>(text) {
        Ok(config) => {
            return Loaded {
                config,
                errors: Vec::new(),
            };
        }
        Err(e) => e.to_string(),
    };
    let config = match toml::from_str::<toml::Table>(text) {
        Ok(table) => Config {
            clock: table
                .get("clock")
                .map(|v| v.clone().try_into().unwrap_or_default()),
        },
        // Not even valid TOML: nothing can be trusted.
        Err(_) => Config::default(),
    };
    Loaded {
        config,
        errors: vec![error],
    }
}

/// Reads and parses the file. A missing file is not an error: it simply means an empty desktop.
pub fn load(path: &Path) -> anyhow::Result<Option<Loaded>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(parse(&text))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// `%USERPROFILE%\.config\windup\windup.toml`
pub fn default_path() -> anyhow::Result<PathBuf> {
    let home = std::env::var_os("USERPROFILE").context("USERPROFILE is not set")?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("windup")
        .join("windup.toml"))
}

/// Reads `--config <path>` from the command line arguments (without the program name).
pub fn path_from_args(args: impl IntoIterator<Item = String>) -> anyhow::Result<Option<PathBuf>> {
    let mut args = args.into_iter();
    let mut path = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => path = Some(PathBuf::from(args.next().context("--config needs a path")?)),
            other => bail!("unknown argument `{other}` (usage: windup [--config <path>])"),
        }
    }
    Ok(path)
}

fn from_str<'de, D: Deserializer<'de>, T: std::str::FromStr<Err = String>>(
    d: D,
) -> Result<T, D::Error> {
    String::deserialize(d)?.parse().map_err(de::Error::custom)
}

fn hex_color<'de, D: Deserializer<'de>>(d: D) -> Result<Color, D::Error> {
    let text = String::deserialize(d)?;
    Color::from_hex(&text)
        .ok_or_else(|| de::Error::custom(format!("`{text}` is not a #rrggbb or #rrggbbaa color")))
}

fn easing<'de, D: Deserializer<'de>>(d: D) -> Result<Easing, D::Error> {
    const NAMES: &[&str] = &["linear", "ease-out-cubic"];
    match String::deserialize(d)?.as_str() {
        "linear" => Ok(Easing::Linear),
        "ease-out-cubic" => Ok(Easing::EaseOutCubic),
        other => Err(de::Error::unknown_variant(other, NAMES)),
    }
}

fn positive<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(d)?;
    if value > 0.0 {
        Ok(value)
    } else {
        Err(de::Error::custom(format!("{value} must be greater than 0")))
    }
}

fn non_negative<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(d)?;
    if value >= 0.0 {
        Ok(value)
    } else {
        Err(de::Error::custom(format!("{value} must not be negative")))
    }
}

fn font_weight<'de, D: Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(text: &str) -> ClockConfig {
        let loaded = parse(text);
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        loaded.config.clock.expect("clock section")
    }

    #[test]
    fn empty_file_has_no_component() {
        assert_eq!(parse("").config, Config::default());
        assert!(parse("").config.clock.is_none());
    }

    #[test]
    fn empty_section_uses_defaults() {
        assert_eq!(clock("[clock]"), ClockConfig::default());
    }

    #[test]
    fn reads_every_key() {
        let c = clock(
            r##"
            [clock]
            format = "%H:%M"
            position = "bottom-right"
            margin = 8
            height = 32.5
            padding = 16
            radius = 0
            background = "#11223344"
            foreground = "#abcdef"

            [clock.font]
            family = "JetBrains Mono"
            size = 13
            weight = 400

            [clock.animation]
            duration = 0
            easing = "linear"
            "##,
        );
        assert_eq!(c.format, "%H:%M".parse().unwrap());
        assert_eq!(c.position, Position::BottomRight);
        assert_eq!(
            (c.margin, c.height, c.padding, c.radius),
            (8.0, 32.5, 16.0, 0.0)
        );
        assert_eq!(
            c.background,
            Color::rgba(0x11, 0x22, 0x33, 0x44 as f32 / 255.0)
        );
        assert_eq!(c.foreground, Color::rgba(0xab, 0xcd, 0xef, 1.0));
        assert_eq!(
            c.font,
            FontConfig {
                family: "JetBrains Mono".into(),
                size: 13.0,
                weight: 400
            }
        );
        assert_eq!(
            c.animation,
            AnimationConfig {
                duration: 0,
                easing: Easing::Linear
            }
        );
    }

    #[test]
    fn bad_value_is_reported_with_its_line_and_section_falls_back_to_defaults() {
        let loaded = parse("[clock]\nheight = 40\nbackground = \"red\"\n");
        assert_eq!(loaded.config.clock, Some(ClockConfig::default()));
        assert_eq!(loaded.errors.len(), 1);
        assert!(loaded.errors[0].contains("line 3"), "{}", loaded.errors[0]);
        assert!(loaded.errors[0].contains("red"), "{}", loaded.errors[0]);
    }

    #[test]
    fn typos_are_rejected() {
        let loaded = parse("[clock]\nbackgroud = \"#000000\"\n");
        assert!(
            loaded.errors[0].contains("backgroud"),
            "{}",
            loaded.errors[0]
        );
        let loaded = parse("[clok]\n");
        assert!(loaded.errors[0].contains("clok"), "{}", loaded.errors[0]);
        assert!(loaded.config.clock.is_none());
    }

    #[test]
    fn out_of_range_values_are_rejected() {
        for text in [
            "[clock]\nheight = 0",
            "[clock]\nmargin = -1",
            "[clock.font]\nweight = 1000",
            "[clock.font]\nsize = 0",
            "[clock]\nformat = \"%Y\"",
            "[clock]\nposition = \"middle\"",
            "[clock.animation]\neasing = \"bounce\"",
        ] {
            assert_eq!(parse(text).errors.len(), 1, "{text}");
        }
    }

    #[test]
    fn invalid_toml_gives_nothing() {
        let loaded = parse("[clock\n");
        assert!(loaded.config.clock.is_none());
        assert_eq!(loaded.errors.len(), 1);
    }

    #[test]
    fn config_path_from_args() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(path_from_args(args(&[])).unwrap(), None);
        assert_eq!(
            path_from_args(args(&["--config", "a.toml"])).unwrap(),
            Some(PathBuf::from("a.toml"))
        );
        assert!(path_from_args(args(&["--config"])).is_err());
        assert!(path_from_args(args(&["--verbose"])).is_err());
    }
}
