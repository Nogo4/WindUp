use serde::Deserialize;

/// The `[hide]` section: which parts of Windows WindUp hides while it runs. Everything is shown
/// again when it stops.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HideConfig {
    /// The taskbar, with the Task View button and the notification and clock flyouts.
    pub taskbar: bool,
    /// The Task View (virtual desktops overview): Win+Tab is swallowed. The other virtual desktop
    /// shortcuts, like Win+Ctrl+Left/Right, keep working.
    pub task_view: bool,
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

    #[test]
    fn task_view_can_be_hidden() {
        let loaded = parse("[hide]\ntask_view = true\n");
        let hide = loaded.config.hide.unwrap();
        assert!(hide.task_view && !hide.taskbar);
    }
}
