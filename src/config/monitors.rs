//! `monitors = …`: which monitors something is on.

use serde::Deserialize;
use serde::de::{self, Deserializer};

use crate::model::Monitor;

/// A monitor in the config, or a group of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorRef {
    /// 1 is the leftmost monitor; counted again whenever monitors change.
    Index(u32),
    /// The device name, `\\.\DISPLAY2`.
    Name(String),
    All,
    /// The main monitor of the Windows settings.
    Primary,
    /// Every monitor but the primary one.
    Others,
}

const EXPECTED: &str = "expected a monitor: its number (1 is the leftmost), \"primary\", \
                        \"others\", \"all\" or a device name";

#[derive(Deserialize)]
#[serde(untagged)]
enum Raw {
    Index(u32),
    Word(String),
}

impl TryFrom<Raw> for MonitorRef {
    type Error = String;

    fn try_from(raw: Raw) -> Result<Self, String> {
        match raw {
            Raw::Index(0) => Err("monitors are numbered from 1".into()),
            Raw::Index(number) => Ok(MonitorRef::Index(number)),
            Raw::Word(word) => match word.as_str() {
                "all" => Ok(MonitorRef::All),
                "primary" => Ok(MonitorRef::Primary),
                "others" => Ok(MonitorRef::Others),
                name if name.starts_with(r"\\.\") => Ok(MonitorRef::Name(word)),
                _ => Err(format!("`{word}` is not a monitor: {EXPECTED}")),
            },
        }
    }
}

/// One monitor or a list of them. An empty list means every monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitors(Vec<MonitorRef>);

impl Monitors {
    pub fn all() -> Self {
        Self(vec![MonitorRef::All])
    }

    pub fn primary() -> Self {
        Self(vec![MonitorRef::Primary])
    }

    /// Whether `monitor`, the `number`th from the left, is one of them.
    pub fn include(&self, number: usize, monitor: &Monitor) -> bool {
        self.0.is_empty()
            || self.0.iter().any(|wanted| match wanted {
                MonitorRef::Index(n) => *n as usize == number,
                MonitorRef::Name(name) => name.eq_ignore_ascii_case(&monitor.name),
                MonitorRef::All => true,
                MonitorRef::Primary => monitor.primary,
                MonitorRef::Others => !monitor.primary,
            })
    }
}

#[cfg(test)]
impl From<MonitorRef> for Monitors {
    fn from(monitor: MonitorRef) -> Self {
        Self(vec![monitor])
    }
}

impl<'de> Deserialize<'de> for Monitors {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum OneOrMore {
            One(Raw),
            More(Vec<Raw>),
        }
        let raw = match OneOrMore::deserialize(d).map_err(|_| de::Error::custom(EXPECTED))? {
            OneOrMore::One(raw) => vec![raw],
            OneOrMore::More(list) => list,
        };
        raw.into_iter()
            .map(MonitorRef::try_from)
            .collect::<Result<_, _>>()
            .map(Self)
            .map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;
    use crate::model::PixelRect;

    /// The numbers, from the left, of the monitors `value` names among three: the second is
    /// the primary one.
    fn on(value: &str) -> Vec<usize> {
        let loaded = parse(&format!("[clock]\nmonitors = {value}\n"));
        assert!(loaded.errors.is_empty(), "{value}: {:?}", loaded.errors);
        let monitors = loaded.config.clock.unwrap().monitors;
        let bounds = PixelRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        (1..=3)
            .filter(|&number| {
                let monitor = Monitor {
                    name: format!(r"\\.\DISPLAY{}", number * 10),
                    bounds,
                    work_area: bounds,
                    dpi: 96,
                    primary: number == 2,
                };
                monitors.include(number, &monitor)
            })
            .collect()
    }

    #[test]
    fn names_one_monitor_or_several() {
        assert_eq!(on("1"), [1]);
        assert_eq!(on("\"primary\""), [2]);
        assert_eq!(on("\"others\""), [1, 3]);
        assert_eq!(on("\"all\""), [1, 2, 3]);
        assert_eq!(on("[]"), [1, 2, 3]);
        assert_eq!(on("[3, \"primary\"]"), [2, 3]);
        assert_eq!(on(r"'\\.\display30'"), [3]);
        // Not plugged in.
        assert_eq!(on("7"), [0usize; 0]);
    }

    #[test]
    fn mistakes_are_reported() {
        for (value, expected) in [
            ("0", "from 1"),
            ("\"primry\"", "`primry`"),
            ("[1, \"second\"]", "`second`"),
            ("true", "expected a monitor"),
        ] {
            let errors = parse(&format!("[clock]\nmonitors = {value}\n")).errors;
            assert!(
                errors[0].contains("line 2") && errors[0].contains(expected),
                "{errors:?}"
            );
        }
    }
}
