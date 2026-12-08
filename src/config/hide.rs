use serde::Deserialize;

/// The `[hide]` section: which parts of Windows WindUp hides while it runs. Everything is shown
/// again when it stops.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HideConfig {
    /// The taskbar, with the Task View button and the notification and clock flyouts.
    pub taskbar: bool,
}

#[cfg(test)]
mod tests {
    use crate::config::load::parse;

    #[test]
    fn nothing_is_hidden_unless_asked() {
        let loaded = parse("[hide]\n");
        assert!(loaded.errors.is_empty());
        assert!(!loaded.config.hide.unwrap().taskbar);
        assert!(parse("").config.hide.is_none());
    }

    #[test]
    fn taskbar_can_be_hidden() {
        let loaded = parse("[hide]\ntaskbar = true\n");
        assert!(loaded.errors.is_empty());
        assert!(loaded.config.hide.unwrap().taskbar);
    }
}
