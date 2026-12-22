//! `[windows]`: what WindUp does with the windows applications open.

use serde::Deserialize;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WindowsConfig {
    /// How a window comes up the first time it is on screen.
    pub open: OpenState,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OpenState {
    /// As its application and Windows decide.
    #[default]
    Normal,
    Maximized,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::load::parse;

    #[test]
    fn windows_open_as_usual_unless_asked() {
        assert!(parse("").config.windows.is_none());
        let loaded = parse("[windows]\n");
        assert!(loaded.errors.is_empty());
        assert_eq!(loaded.config.windows.unwrap().open, OpenState::Normal);
    }

    #[test]
    fn windows_can_open_maximized() {
        let loaded = parse("[windows]\nopen = \"maximized\"\n");
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        assert_eq!(loaded.config.windows.unwrap().open, OpenState::Maximized);
    }

    #[test]
    fn a_mistake_falls_back_to_normal() {
        let loaded = parse("[windows]\nopen = \"huge\"\n");
        assert!(loaded.errors[0].contains("huge"), "{}", loaded.errors[0]);
        assert_eq!(loaded.config.windows.unwrap().open, OpenState::Normal);
    }
}
