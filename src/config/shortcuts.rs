use serde::Deserialize;

use super::validate::shortcuts;
use crate::model::Shortcut;

/// The `[shortcuts]` section.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShortcutsConfig {
    /// Windows shortcuts to turn off, like `["Win+Tab"]`: they are swallowed before Windows or any
    /// application sees them. Meant to free a combination for a WindUp bind. Exactly these
    /// modifiers: `Win+Tab` leaves `Win+Shift+Tab` alone. Never turns off a key without modifier.
    #[serde(deserialize_with = "shortcuts")]
    pub disable: Vec<Shortcut>,
}

#[cfg(test)]
mod tests {
    use crate::config::load::parse;

    #[test]
    fn lists_the_shortcuts_to_disable() {
        let loaded = parse("[shortcuts]\ndisable = [\"Win+Tab\", \"ctrl+shift+esc\"]\n");
        assert!(loaded.errors.is_empty(), "{:?}", loaded.errors);
        let disabled = loaded.config.shortcuts.unwrap().disable;
        let names: Vec<_> = disabled.iter().map(ToString::to_string).collect();
        assert_eq!(names, ["Win+Tab", "Ctrl+Shift+Escape"]);
    }

    #[test]
    fn nothing_is_disabled_by_default() {
        assert!(
            parse("[shortcuts]\n")
                .config
                .shortcuts
                .unwrap()
                .disable
                .is_empty()
        );
        assert!(parse("").config.shortcuts.is_none());
    }

    #[test]
    fn a_bad_shortcut_is_reported_with_its_line() {
        let loaded = parse("[shortcuts]\ndisable = [\"Win+Tab\", \"Tab\"]\n");
        assert_eq!(loaded.errors.len(), 1);
        assert!(loaded.errors[0].contains("line 2"), "{}", loaded.errors[0]);
        assert!(
            loaded.errors[0].contains("at least one"),
            "{}",
            loaded.errors[0]
        );
        // The section falls back to its defaults: nothing is disabled by mistake.
        assert!(loaded.config.shortcuts.unwrap().disable.is_empty());
    }
}
